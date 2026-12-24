//! Worker-event application: poll drain, ClientEvent matching and
//! kumo-proto EventEnvelope mapping onto the apply_* seam.

use super::*;

impl AppState {
    pub fn request_usage_refresh(&mut self) {
        if self.usage_loading {
            return;
        }
        self.usage_loading = true;
        self.usage_error = None;
        self.send_command(UiCommand::RefreshUsage);
    }

    pub fn apply_telemetry_loaded(&mut self, summary: TelemetrySummary) {
        self.usage = Some(summary);
        self.usage_loading = false;
        self.usage_error = None;
    }

    /// A failed refresh keeps any previously loaded summary visible; the
    /// usage screen shows this message as an error banner over the stale
    /// data instead of dropping to an empty state.
    pub fn apply_telemetry_failed(&mut self, message: String) {
        self.usage_loading = false;
        self.usage_error = Some(message);
    }

    /// Drain finished worker events. Returns true when state changed
    /// (poll_app forwards this to rune's poll return value).
    pub fn poll_client(&mut self) -> bool {
        // Collect first, apply second: apply_client_event needs &mut self,
        // which conflicts with borrowing inbox_rx across the loop (E0502).
        let mut events = Vec::new();
        if let Some(rx) = &self.inbox_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        let changed = !events.is_empty();
        for ev in events {
            self.apply_client_event(ev);
        }
        changed
    }

    pub fn apply_client_event(&mut self, ev: ClientEvent) {
        match ev {
            ClientEvent::BotsLoaded(bots) => {
                self.bots = bots;
                let selection_valid = self
                    .selected_bot
                    .as_ref()
                    .is_some_and(|id| self.bots.iter().any(|b| &b.id == id));
                if !selection_valid {
                    let chosen = self
                        .bots
                        .iter()
                        .find(|b| b.is_primary)
                        .or_else(|| self.bots.first())
                        .map(|b| b.id.clone());
                    match chosen {
                        Some(id) => self.select_bot(&id),
                        None => {
                            self.selected_bot = None;
                            self.close_header_model_menu();
                            self.sync_appearance_draft();
                            self.sync_bot_edit();
                        }
                    }
                } else {
                    self.sync_appearance_draft();
                    self.sync_bot_edit();
                }
                self.rebuild_timeline();
                // A landed roster snapshot proves the transport: the
                // connection returns to Live here instead of waiting
                // for a WsStatus transition that may never come.
                self.note_transport_success();
            }
            ClientEvent::MessagesLoaded { bot_id, messages } => {
                self.messages.retain(|m| m.bot_id != bot_id);
                for d in messages {
                    self.messages.push(dto_to_msg(d));
                }
                // Deliberately no busy/stamp reconciliation here: a
                // reload cannot prove the turn ended. The DTOs carry
                // no turn/streaming information, so a live turn whose
                // history this reload raced looks exactly like a
                // finished one ("nothing streaming anymore" after the
                // replace) — clearing the stamp would lose the
                // original start, and the next delta would re-stamp
                // from the reload second instead. A missed terminal
                // envelope is not lost either: it arrives via event
                // replay and clears through the normal terminal path.
                // So during a live turn the busy triple and stamp are
                // preserved untouched, and a later delta continues the
                // original clock.
                // Worked-toggle keys name messages by `msg_id:seg`;
                // keys whose message the reload replaced can never be
                // pressed again, so prune both sets to live ids.
                let live_ids: HashSet<String> =
                    self.messages.iter().map(|m| m.id.clone()).collect();
                let prune = |set: &mut HashSet<String>| {
                    set.retain(|key| {
                        let msg_id = key.rsplit_once(':').map(|(id, _)| id).unwrap_or(key);
                        live_ids.contains(msg_id)
                    });
                };
                prune(&mut self.worked_open);
                prune(&mut self.worked_closed);
                if self.selected_bot.as_deref() == Some(bot_id.as_str()) {
                    self.rebuild_timeline();
                }
                self.note_transport_success();
            }
            ClientEvent::UploadFinished { local_id, result } => {
                self.apply_upload_finished(&local_id, result);
            }
            ClientEvent::TurnStarted {
                bot_id,
                turn_id,
                user_message_id,
            } => {
                // The optimistic send row is minted client-side as `local-N`
                // until the daemon answers; TurnStarted carries the persisted
                // `user_message_id`, so rename that row before binding busy:
                // the rewind button (hidden on `local-` ids) appears and any
                // request names the real message. Failed rows keep their
                // `local-N` id: SendFailed never renames.
                if !user_message_id.is_empty() {
                    self.adopt_turn_user_message(&bot_id, &user_message_id);
                }
                self.stamp_busy_since_for_turn(&bot_id, &turn_id);
                self.busy_bot = Some(bot_id);
                self.busy_turn = Some(turn_id);
            }
            ClientEvent::SendFailed {
                bot_id,
                content,
                attachment_ids,
                error,
            } => {
                // Mark the optimistic row, unstick the busy flag the send
                // set, retain the payload for retry_failed_send, and
                // drain the queue (TurnError parity): the failed send
                // freed the bot, so the next queued draft starts now
                // instead of stranding behind a turn that never began.
                let message_id = if let Some(msg) = self.messages.iter_mut().rev().find(|m| {
                    m.bot_id == bot_id
                        && m.role == MessageRole::User
                        && m.text == content
                        && m.send_error.is_none()
                }) {
                    msg.send_error = Some(error.clone());
                    Some(msg.id.clone())
                } else {
                    // No matching row (optimistic row replaced by a
                    // reload, or the send raced history): mint the
                    // local row from the retained payload so the
                    // failure — and its retry — stay visible instead
                    // of becoming an invisible orphan. Attachment
                    // objects are unknown here; only their ids ride
                    // the retry payload.
                    let id = self.next_id("local");
                    self.messages.push(ChatMsg {
                        id: id.clone(),
                        bot_id: bot_id.clone(),
                        role: MessageRole::User,
                        text: content.clone(),
                        segments: if content.is_empty() {
                            Vec::new()
                        } else {
                            vec![MsgSegment::Text(content.clone())]
                        },
                        streaming: false,
                        turn_id: None,
                        tools: Vec::new(),
                        worked_secs: None,
                        summary: None,
                        attachments: Vec::new(),
                        created_at: now_stamp(),
                        send_error: Some(error.clone()),
                    });
                    Some(id)
                };
                let cleared = if self.busy_bot.as_deref() == Some(bot_id.as_str()) {
                    self.busy_bot = None;
                    self.busy_turn = None;
                    let _ = self.clear_busy_since(&bot_id, None);
                    true
                } else {
                    false
                };
                self.failed_sends.push(FailedSend {
                    bot_id: bot_id.clone(),
                    content,
                    attachment_ids,
                    error,
                    message_id,
                });
                if self.selected_bot.as_deref() == Some(bot_id.as_str()) {
                    self.rebuild_timeline();
                }
                if cleared {
                    self.drain_queue(&bot_id);
                }
            }
            ClientEvent::DaemonHealth(health) => {
                // The health sample is also the idle-daemon safety net: a
                // busy triple older than BUSY_RECONCILE_MIN_SECS while the
                // daemon reports no live turn is a missed terminal, cleared
                // before the value moves into state (HealthResponse derives
                // Clone, not Default).
                self.reconcile_idle_busy(&health);
                self.daemon_health = Some(health);
                self.daemon_health_error = None;
            }
            ClientEvent::Envelope(env) => self.apply_envelope(*env),
            // The decide response's policy outcome lands before the resolved
            // envelope; reconcile now, while the pending marker still exists
            // (apply_approval clears it, taking the rollback evidence with it).
            ClientEvent::ApprovalPolicyOutcome {
                id,
                policy_recorded,
            } => {
                self.reconcile_always_outcome(&id, policy_recorded);
                self.rebuild_timeline();
            }
            ClientEvent::WsStatus(status) => {
                #[cfg(target_arch = "wasm32")]
                web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(
                    "WSDBG2 state wsstatus applied",
                ));
                self.connection = status;
            }
            ClientEvent::PanelsLoaded(panels) => {
                self.panels = panels;
                self.panels_loading = false;
                self.panel_error = None;
                let selection_valid = self
                    .selected_panel
                    .as_ref()
                    .is_some_and(|id| self.panels.iter().any(|p| &p.id == id));
                if !selection_valid {
                    self.selected_panel = self.panels.first().map(|p| p.id.clone());
                }
                self.ensure_panel_form_edits();
                self.panels_version += 1;
            }
            ClientEvent::PanelActionResult { response, .. } => {
                self.panels_busy = false;
                if let Some(panel) = response.panel {
                    self.upsert_panel(panel);
                }
                if response.ok {
                    if let Some(message) = response.message {
                        self.panel_notice = Some(message);
                    }
                } else {
                    self.panel_error = Some(
                        response
                            .message
                            .unwrap_or_else(|| "Panel eylemi başarısız.".to_string()),
                    );
                }
            }
            ClientEvent::PanelsFailed(message) => {
                self.panels_loading = false;
                self.panels_busy = false;
                self.panel_error = Some(message);
            }
            ClientEvent::ProvidersLoaded(list) => {
                self.providers = list;
                self.providers_loading = false;
                self.providers_loaded = true;
                self.providers_error = None;
                // Start the background model prefetch as soon as the catalog
                // is known: by the time the picker opens, its providers have
                // rows instead of a spinner. Fresh on-disk cache entries are
                // skipped by the queue's staleness gate.
                self.queue_header_model_loads();
            }
            ClientEvent::ProvidersFailed(message) => {
                // Provider endpoint failure is screen-local: it must not
                // flip the global connection to Offline (unlike Failed).
                self.providers_loading = false;
                self.providers_error = Some(message);
            }
            ClientEvent::ProviderLoginDone { rail_id, response } => {
                self.provider_busy.remove(&rail_id);
                if let Some(err) = &response.error {
                    self.provider_errors.insert(rail_id.clone(), err.clone());
                }
                if matches!(
                    response.phase,
                    ProviderLoginPhase::Completed | ProviderLoginPhase::Cancelled
                ) {
                    self.provider_login_sessions.remove(&rail_id);
                    if self.provider_code_target.as_deref() == Some(rail_id.as_str()) {
                        self.provider_code_target = None;
                        clear_edit(&mut self.provider_code_edit);
                    }
                } else {
                    self.provider_login_sessions.insert(rail_id, response);
                }
                // A rail busy during menu open may have been skipped;
                // requeue now that this action released it.
                if self.header_model_menu_open {
                    self.queue_header_model_loads();
                }
            }
            ClientEvent::ProviderInstallProgress {
                rail_id,
                session_id,
                phase,
                tail,
            } => {
                // Worker poll of the daemon job: refresh the live job
                // view in place (creating it if a failure cleared it
                // and the poll is still running).
                let job = self
                    .provider_install_jobs
                    .entry(rail_id.clone())
                    .or_insert_with(|| ProviderInstallJobView {
                        session_id: String::new(),
                        phase: ProviderInstallPhase::Pending,
                        tail: String::new(),
                        action: ProviderInstallAction::Install,
                        started_at: Instant::now(),
                    });
                if !session_id.is_empty() {
                    job.session_id = session_id;
                }
                job.phase = phase;
                job.tail = tail;
            }
            ClientEvent::ProviderInstallDone { rail_id, response } => {
                self.provider_busy.remove(&rail_id);
                // The terminal response carries no action, so read the
                // job view before dropping it: a finished removal (the
                // CLI is gone) must not leave the old account's cached
                // models pickable, logout parity. Install/update keep
                // their cache.
                let was_uninstall = self
                    .provider_install_jobs
                    .get(&rail_id)
                    .is_some_and(|job| job.action == ProviderInstallAction::Uninstall);
                self.provider_install_jobs.remove(&rail_id);
                // Cached models belong to the CLI account that just went
                // away. Drop them when the removal landed, or whenever the
                // terminal job reports the CLI is gone even though it
                // failed/partially succeeded.
                if !response.installed || (was_uninstall && response.ok) {
                    self.invalidate_provider_models(&rail_id);
                }
                if let Some(err) = &response.error {
                    self.provider_errors.insert(rail_id.clone(), err.clone());
                }
                self.provider_install_results.insert(rail_id, response);
                if self.header_model_menu_open {
                    self.queue_header_model_loads();
                }
            }
            ClientEvent::UiModelPrefsLoaded(prefs) => {
                self.apply_ui_model_prefs_loaded(prefs);
            }
            ClientEvent::ProviderLogoutDone { rail_id, response } => {
                self.provider_busy.remove(&rail_id);
                let signed_out = response.ok;
                self.provider_logout_results
                    .insert(rail_id.clone(), response);
                if signed_out {
                    // The catalog reload (worker-side on success) flips
                    // the card to its login state; drop any stale
                    // pending-login panel with it.
                    self.provider_login_sessions.remove(&rail_id);
                    // The old account's rows must not survive anywhere: the
                    // bot's own provider stays listed, but with no cached
                    // models to pick from a dead account.
                    self.invalidate_provider_models(&rail_id);
                }
            }
            ClientEvent::ProviderTestDone { rail_id, response } => {
                self.provider_busy.remove(&rail_id);
                // A live auth failure means the cached catalog probe lied
                // (signed out behind the daemon's back); reload the
                // catalog so the card drops back to its login state.
                let auth_failed = response.error.as_deref().is_some_and(|e| {
                    let lower = e.to_ascii_lowercase();
                    lower.contains("authenticat")
                        || lower.contains("not signed in")
                        || lower.contains("please sign in")
                });
                self.provider_test_status
                    .insert(rail_id.clone(), (response.ok, now_hhmm()));
                self.provider_test_results.insert(rail_id, response);
                if auth_failed {
                    self.refresh_providers();
                }
                // The test held the rail busy while the header menu
                // queued its loads; retry the queue now.
                if self.header_model_menu_open {
                    self.queue_header_model_loads();
                }
            }
            ClientEvent::ProviderModelsLoaded {
                rail_id,
                models,
                open_models,
            } => {
                self.provider_busy.remove(&rail_id);
                // Only card/panel-initiated loads unfold the models
                // area; a header-menu load must not open the card
                // behind the user's back.
                if open_models {
                    self.provider_models_open.insert(rail_id.clone());
                }
                // Diff badge: models the previous cached list lacked; the
                // id set mirrors the count for row-level "new" badges.
                if let Some(prev) = self.provider_models.get(&rail_id) {
                    let added: Vec<String> = models
                        .iter()
                        .filter(|m| !prev.iter().any(|p| p.id == m.id))
                        .map(|m| m.id.clone())
                        .collect();
                    if added.is_empty() {
                        self.provider_new_model_counts.remove(&rail_id);
                        self.provider_new_model_ids.remove(&rail_id);
                    } else {
                        self.provider_new_model_counts
                            .insert(rail_id.clone(), added.len());
                        self.provider_new_model_ids
                            .insert(rail_id.clone(), added.into_iter().collect());
                    }
                }
                // An empty landing earns no stamp: it must not suppress the
                // retry for a whole TTL (provider_models_stale agrees).
                if !models.is_empty() {
                    self.stamp_provider_models_fetched(&rail_id);
                }
                self.provider_models.insert(rail_id.clone(), models);
                self.persist_provider_model_cache();
                // A pending effort probe for this rail resolves against the
                // list that just landed (levels -> stay open on the chips,
                // none after the targeted probe -> close).
                self.resolve_header_effort_probe(&rail_id);
            }
            ClientEvent::ProviderVaultDone {
                rail_id, deleted, ..
            } => {
                self.provider_busy.remove(&rail_id);
                // A landed save (deleted == false) clears the token
                // input; a failed save never reaches this event, so
                // the typed secret survives for a retry.
                if !deleted && self.provider_token_target.as_deref() == Some(rail_id.as_str()) {
                    self.provider_token_target = None;
                    clear_edit(&mut self.provider_token_edit);
                }
            }
            ClientEvent::ProviderActionFailed { rail_id, message } => {
                match rail_id {
                    Some(rail_id) => {
                        self.provider_busy.remove(&rail_id);
                        self.provider_install_jobs.remove(&rail_id);
                        // A failed targeted probe follows the timeout path:
                        // mark the probe failed (clock back at its zero
                        // sentinel, the state `header_effort_probe_failed`
                        // reads) and keep the menu open on its failure line,
                        // whose retry re-arms the probe. A deferred probe
                        // (the targeted load never went out because this
                        // prefetch held the rail) re-queues now that the
                        // rail is free.
                        if self
                            .header_model_effort_probe
                            .as_ref()
                            .is_some_and(|(e, _)| e == &rail_id)
                        {
                            if self.header_model_effort_probe_sent {
                                self.header_model_effort_probe_since_ms = 0;
                            } else if let Some((entry_id, model_id)) =
                                self.header_model_effort_probe.clone()
                            {
                                self.queue_header_effort_probe(&entry_id, &model_id);
                            }
                        }
                        // Models/test auth failures surface here too: the
                        // daemon clears its probe cache on them, so reload
                        // the catalog and let the card fall back to its
                        // login state (with the sign-in button).
                        let lower = message.to_ascii_lowercase();
                        let auth_failed = lower.contains("authenticat")
                            || lower.contains("not signed in")
                            || lower.contains("please sign in");
                        self.provider_errors.insert(rail_id, message);
                        if auth_failed {
                            self.refresh_providers();
                        }
                    }
                    None => {
                        self.providers_loading = false;
                        self.providers_error = Some(message);
                    }
                }
            }
            ClientEvent::TelemetryLoaded(summary) => self.apply_telemetry_loaded(summary),
            ClientEvent::TelemetryFailed(message) => self.apply_telemetry_failed(message),
            ClientEvent::Failed(message) => {
                self.connection = ConnectionStatus::Offline;
                // The message itself stays visible (composer-zone note
                // above the pill, problem + fix on one line) instead
                // of being discarded behind the Offline flip. The
                // next successful envelope/snapshot clears it and
                // returns the connection to Live (note_transport_success).
                self.bench_note = Some(format!("Hata: {message} — yeniden bağlan."));
                // A failed decide call surfaces only as this generic
                // failure: roll its optimistic card back to Pending
                // (and the approval mode it flipped) so the decision
                // can be made again instead of looking recorded.
                self.rollback_pending_approval_decisions();
                if self.header_model_effort_probe.is_some() {
                    self.close_header_model_menu();
                }
                self.rebuild_timeline();
            }
            ClientEvent::DaemonStatusLoaded {
                health,
                cursor,
                base_url,
            } => {
                self.daemon_loading = false;
                self.daemon_base_url = base_url;
                self.daemon_cursor = cursor;
                match health {
                    Ok(h) => {
                        self.daemon_health = Some(h);
                        self.daemon_health_error = None;
                    }
                    Err(e) => {
                        self.daemon_health = None;
                        self.daemon_health_error = Some(e);
                    }
                }
            }
            ClientEvent::DaemonBaseUrlApplied(url) => {
                self.daemon_base_url = url;
                self.daemon_error = None;
                self.daemon_loading = true;
                self.send_command(UiCommand::LoadDaemonStatus);
            }
            ClientEvent::DaemonCursorReset => {
                self.daemon_cursor = 0;
            }
            ClientEvent::McpServersLoaded(result) => {
                self.mcp_loading = false;
                match result {
                    Ok(list) => {
                        self.mcp_servers = list;
                        self.mcp_error = None;
                    }
                    Err(e) => self.mcp_error = Some(e),
                }
            }
            ClientEvent::VaultKeysLoaded(result) => {
                self.vault_loading = false;
                match result {
                    Ok(list) => {
                        self.vault_keys = list;
                        self.vault_error = None;
                        self.vault_keys_loaded = true;
                    }
                    Err(e) => self.vault_error = Some(e),
                }
            }
            ClientEvent::VaultKeySaved(result) => {
                match result {
                    Ok(entry) => {
                        self.vault_saving = false;
                        self.vault_error = None;
                        clear_edit(&mut self.vault_secret_edit);
                        self.vault_saved_note =
                            Some(format!("Kaydedildi: {}", entry.key_name));
                    }
                    Err(e) => {
                        self.vault_saving = false;
                        self.vault_saved_note = None;
                        self.vault_error = Some(e);
                    }
                }
            }
            ClientEvent::VaultKeyDeleted(result) => {
                self.vault_delete_confirm = None;
                match result {
                    Ok(name) => {
                        self.vault_keys.retain(|k| k.key_name != name);
                        self.vault_saved_note = Some(format!("Silindi: {}", name));
                    }
                    Err(e) => self.vault_error = Some(e),
                }
            }
            ClientEvent::ToolPoliciesLoaded { bot_id, result } => {
                // A response for a bot the pane no longer lists is stale
                // (the user switched bots before it landed): drop it whole,
                // including its loading flag, so the newer request keeps
                // owning the pane.
                if self.tool_policies_bot.as_deref() != Some(bot_id.as_str()) {
                    return;
                }
                self.tool_policies_loading = false;
                self.tool_policies_revoking = None;
                match result {
                    Ok(list) => {
                        self.tool_policies = list;
                        self.tool_policies_error = None;
                    }
                    Err(e) => self.tool_policies_error = Some(e),
                }
            }
            ClientEvent::ToolPolicyRevoked(result) => {
                self.tool_policies_revoking = None;
                match result {
                    Ok(removed) => {
                        self.tool_policies_note = Some(if removed > 0 {
                            "İzin geri alındı.".to_string()
                        } else {
                            "İzin zaten kaldırılmış.".to_string()
                        });
                        self.tool_policies_error = None;
                    }
                    Err(e) => {
                        self.tool_policies_note = None;
                        self.tool_policies_error = Some(e);
                    }
                }
            }
            // A finished rewind: success closes the dialog, puts the prompt
            // back into the composer and queues the history reload; failure
            // keeps the dialog open with the error line. The composer focus
            // hand-off rides `focus_composer_pending`: event application has
            // no Tx, so the root view's on_mount node asks the runtime
            // (`tx.focus_when_shown("composer-input", false)`).
            ClientEvent::RewindFinished {
                bot_id,
                message_id,
                mode,
                result,
            } => {
                self.apply_rewind_finished(&bot_id, &message_id, mode, result);
            }
            // In-chat search answer: lands only while the card still asks
            // the same query for the same bot (state/search.rs).
            ClientEvent::SearchDone {
                bot_id,
                query,
                result,
            } => {
                self.apply_search_hits(&bot_id, &query, result);
            }
            // Dry-run preview for the open rewind dialog: stored only when
            // the answer matches the dialog's bot + message; a stale answer
            // (dismissed or retargeted dialog) is dropped.
            ClientEvent::RewindPreviewReady {
                bot_id,
                message_id,
                result,
            } => {
                self.apply_rewind_preview_ready(&bot_id, &message_id, result);
            }
            ClientEvent::PluginsLoaded(list) => {
                self.plugins = list;
                self.plugins_loading = false;
                self.plugins_requested = true;
                self.plugins_error = None;
                self.plugin_action_busy = None;
            }
            ClientEvent::PluginUpdated(plugin) => self.apply_plugin(plugin),
            ClientEvent::PluginsFailed(message) => {
                self.plugins_loading = false;
                self.plugins_requested = false;
                self.plugin_action_busy = None;
                self.plugins_error = Some(message);
            }
            ClientEvent::BotUpdated(profile) => {
                let is_selected = self.selected_bot.as_deref() == Some(profile.id.as_str());
                let was_appearance_saving = self.appearance_saving;
                let committed_field = if is_selected {
                    self.bot_edit.bot_pending_field.clone()
                } else {
                    None
                };
                if let Some(existing) = self.bots.iter_mut().find(|b| b.id == profile.id) {
                    *existing = profile;
                } else {
                    self.bots.push(profile);
                }
                self.appearance_saving = false;
                self.appearance_error = None;
                if is_selected {
                    self.sync_bot_edit();
                    if let Some(field) = committed_field.as_deref() {
                        self.bot_edit.field_errors.remove(field);
                    }
                    if self.bot_edit.bot_pending_deadline.is_none() {
                        self.bot_edit.bot_pending_field = None;
                    }
                    let appearance_saved =
                        was_appearance_saving || committed_field.as_deref() == Some("appearance");
                    if appearance_saved {
                        self.appearance_saved_note = Some("Görünüm kaydedildi.".to_string());
                    }
                    self.reload_appearance_draft();
                    // reload clears the note via sync; restore it.
                    if appearance_saved {
                        self.appearance_saved_note = Some("Görünüm kaydedildi.".to_string());
                    }
                }
            }
            ClientEvent::BotCreated(profile) => {
                self.bot_create_succeeded(profile);
            }
            ClientEvent::BotCreateFailed(message) => {
                self.bot_create_failed(message);
            }
            ClientEvent::BotUpdateFailed { field, message } => {
                let was_appearance_saving = self.appearance_saving;
                self.appearance_saving = false;
                self.bot_delete_inflight = false;
                let key = field.unwrap_or_else(|| {
                    if was_appearance_saving {
                        "appearance".to_string()
                    } else {
                        "provider_config".to_string()
                    }
                });
                if key == "computer" {
                    // The computer draft shows the pick before the server
                    // confirms it; a rejected commit restores the
                    // pre-commit snapshot taken by commit_computer_config
                    // so the chips stop looking saved. The profile was
                    // never written optimistically, so the draft is the
                    // only copy that needs the rollback. Clearing the
                    // pending marker lets the next echo seed the draft
                    // from the server's confirmed copy again.
                    if self.bot_edit.bot_pending_field.as_deref() == Some("computer") {
                        self.bot_edit.bot_pending_field = None;
                        self.bot_edit.bot_pending_deadline = None;
                    }
                    if let Some(prev) = self.bot_edit.computer_rollback.take() {
                        self.bot_edit.computer = prev;
                    }
                }
                if key == "appearance" {
                    self.appearance_error = Some(message.clone());
                }
                self.bot_edit.field_errors.insert(key, message);
            }
            ClientEvent::BotDeleted { bot_id } => {
                self.bot_delete_inflight = false;
                self.bots.retain(|b| b.id != bot_id);
                if self.clear_confirm_bot.as_deref() == Some(bot_id.as_str()) {
                    self.clear_confirm_bot = None;
                }
                let was_selected = self.selected_bot.as_deref() == Some(bot_id.as_str());
                if was_selected {
                    let chosen = self
                        .bots
                        .iter()
                        .find(|b| b.is_primary)
                        .or_else(|| self.bots.first())
                        .map(|b| b.id.clone());
                    match chosen {
                        Some(id) => self.select_bot(&id),
                        None => {
                            self.selected_bot = None;
                            self.close_header_model_menu();
                            self.sync_appearance_draft();
                            self.sync_bot_edit();
                        }
                    }
                    self.rebuild_timeline();
                }
                self.bot_edit.delete_confirm = false;
                self.bot_edit.bot_pending_field = None;
                self.bot_edit.bot_pending_deadline = None;
                self.bot_edit.field_errors.remove("delete");
                // delete_complete only when the roster is now empty: with a
                // fallback bot selected the draft already belongs to it.
                if was_selected && self.selected_bot.is_none() {
                    self.bot_edit.delete_complete = true;
                }
            }
            ClientEvent::ArchivedBotsLoaded(list) => {
                self.archived_bots = list;
                self.archived_requested = true;
                self.archived_error = None;
            }
            ClientEvent::ArchivedBotsFailed(message) => {
                self.archived_requested = false;
                self.archived_error = Some(message);
            }
            ClientEvent::ComputerSessionLoaded(session) => {
                self.computer_loading.remove(&session.bot_id);
                self.apply_computer_session(session);
            }
            ClientEvent::ComputerTakeoverSettled { bot_id, session } => {
                self.computer_pending_takeover.remove(&bot_id);
                self.apply_computer_session(session);
            }
            ClientEvent::ComputerStopSettled { bot_id, session } => {
                self.computer_stopping.remove(&bot_id);
                self.apply_computer_session(session);
            }
            ClientEvent::ComputerSessionFailed {
                bot_id,
                message,
                status,
                op,
            } => {
                match op {
                    ComputerSessionOp::Load => {
                        self.computer_loading.remove(&bot_id);
                    }
                    ComputerSessionOp::Takeover => {
                        self.computer_pending_takeover.remove(&bot_id);
                    }
                    ComputerSessionOp::Stop => {
                        self.computer_stopping.remove(&bot_id);
                    }
                }
                // Raw server tokens ("driver unavailable:
                // missing_binary") land as their Turkish line, so the
                // error row and the NoDriver DTO reason never disagree
                // in language. The next landed snapshot clears the
                // line again (apply_computer_session).
                let line = crate::computer_labels::computer_action_error_label(&message, status);
                self.computer_action_error.insert(bot_id, line);
            }
            ClientEvent::ComputerFrameLoaded {
                bot_id,
                seq,
                age_ms,
                width,
                height,
                bytes,
                driver_reason,
            } => {
                self.apply_computer_frame_loaded(
                    bot_id,
                    seq,
                    age_ms,
                    width,
                    height,
                    bytes,
                    driver_reason,
                );
            }
            ClientEvent::ComputerFrameFailed { bot_id, .. } => {
                self.note_computer_frame_failed(&bot_id);
            }
            ClientEvent::ComputerAuditLoaded { bot_id, result } => {
                // An answer for a bot the list no longer shows is stale
                // (the user switched bots before it landed): dropped whole,
                // including its loading flag, so the newer request keeps
                // owning the panel.
                if self.computer_audit_bot.as_deref() != Some(bot_id.as_str()) {
                    return;
                }
                self.computer_audit_loading = false;
                match result {
                    Ok(rows) => {
                        self.computer_audit = rows;
                        self.computer_audit_error = None;
                    }
                    Err(e) => {
                        self.computer_audit_error = Some(e);
                    }
                }
            }
            ClientEvent::ArchivedBotDeleted { bot_id } => {
                self.archived_bots.retain(|b| b.id != bot_id);
                if self.archived_delete_confirm.as_deref() == Some(bot_id.as_str()) {
                    self.archived_delete_confirm = None;
                }
                self.send_command(UiCommand::LoadArchivedBots);
            }
        }
    }

    /// Map one kumo-proto EventEnvelope onto the apply_* methods. Event kinds
    /// without a Phase 1 surface (plugins, panels, compaction, model
    /// resolution) are acknowledged and skipped, never fabricated.
    pub fn apply_envelope(&mut self, env: EventEnvelope) {
        let env_bot = env.bot_id.clone();
        match env.kind {
            EventKind::TextDelta { turn_id, delta } => {
                if let Some(b) = env_bot {
                    self.apply_text_delta(&b, &turn_id, &delta);
                }
            }
            EventKind::ToolCallStart { turn_id, tool_call } => {
                if let Some(b) = env_bot {
                    self.apply_tool_start(
                        &b,
                        &turn_id,
                        &tool_call.name,
                        &tool_call.arguments.to_string(),
                    );
                }
            }
            EventKind::ToolCallResult {
                turn_id,
                tool_name,
                output_preview,
                is_error,
                ..
            } => {
                if let Some(b) = env_bot {
                    self.apply_tool_result(&b, &turn_id, &tool_name, &output_preview, is_error);
                }
            }
            EventKind::TurnCompleted {
                turn_id,
                message,
                usage,
            } => {
                let b = message.bot_id.clone();
                // Per-turn usage feeds the composer token chip for this
                // bot (uncached bucket + cache axes as reported); a
                // turn without a report leaves the last reported usage
                // untouched instead of fabricating a zero.
                if let Some(u) = &usage {
                    self.last_turn_usage.insert(
                        b.clone(),
                        LastTurnUsage {
                            input: u.uncached_input,
                            cache_read: u.cache_read,
                            cache_write: u.cache_write,
                            output: u.output,
                            estimated: u.estimated,
                        },
                    );
                }
                if self.find_turn_idx(&turn_id).is_some() {
                    // Live path: feed this bot's poll-clock turn
                    // duration into the worked-for line (the stamp
                    // apply_turn_completed clears right after). A stamp
                    // owned by another bot feeds nothing.
                    let worked_secs = self.busy_elapsed_secs(&b).map(|s| s as u32);
                    self.apply_turn_completed(
                        &b,
                        &turn_id,
                        &message.content_text,
                        worked_secs,
                        None,
                    );
                } else {
                    let mut msg = dto_to_msg(message);
                    // Same empty-turn honesty as the live path: a
                    // stored completion with no text (or tools only)
                    // gains the "(boş yanıt)" note instead of landing
                    // as a silent blank row.
                    msg.note_empty_response();
                    // Event replay after a cursor repair walks the whole
                    // log: a completion whose row the message snapshot
                    // already delivered must not mint a second copy of
                    // the same message (the id is the persisted row id
                    // on both paths). The terminal gate below still runs
                    // so the replay can close its busy triple.
                    if !self.messages.iter().any(|m| m.id == msg.id) {
                        self.messages.push(msg);
                    }
                    // Same terminal gate as the live path: only a
                    // completion that really empties the busy triple
                    // (bot + turn match) drains. A replayed/stale
                    // completion for an older turn leaves the live
                    // turn — and the queue behind it — untouched. The
                    // gate also requires `busy_turn` to be None or
                    // this turn when it is bound.
                    let cleared = self.clear_busy_for_terminal(&b, &turn_id);
                    if self.selected_bot.as_deref() == Some(b.as_str()) {
                        self.rebuild_timeline();
                    }
                    if cleared {
                        self.drain_queue(&b);
                    }
                }
            }
            EventKind::TurnCancelled { turn_id, .. } => {
                if let Some(b) = env_bot {
                    self.apply_turn_cancelled(&b, &turn_id);
                }
            }
            EventKind::TurnError { turn_id, error } => {
                if let Some(b) = env_bot {
                    self.apply_turn_error(&b, &turn_id, &error);
                }
            }
            EventKind::TurnModelResolved {
                turn_id,
                requested_model,
                resolved_model,
            } => {
                if let Some(b) = env_bot {
                    self.apply_turn_model_resolved(&b, &turn_id, &requested_model, &resolved_model);
                }
            }
            EventKind::ApprovalRequested { approval }
            | EventKind::ApprovalResolved { approval } => {
                self.apply_approval(approval);
            }
            EventKind::BotRosterUpdated { bots } => {
                self.bots = bots;
                let still_there = self
                    .selected_bot
                    .as_ref()
                    .is_some_and(|id| self.bots.iter().any(|b| &b.id == id));
                if !still_there {
                    // A new selection must load its history: select_bot
                    // sends LoadBotMessages (and syncs drafts/timeline).
                    // Message loading never emits BotRosterUpdated, so
                    // this cannot loop.
                    match self.bots.first().map(|b| b.id.clone()) {
                        Some(id) => self.select_bot(&id),
                        None => {
                            self.selected_bot = None;
                            self.close_header_model_menu();
                            self.sync_appearance_draft();
                            self.sync_bot_edit();
                            self.rebuild_timeline();
                        }
                    }
                } else {
                    self.sync_appearance_draft();
                    self.sync_bot_edit();
                    self.rebuild_timeline();
                }
            }
            EventKind::PluginReloaded { plugin } => self.apply_plugin(*plugin),
            EventKind::PluginLog { entry } => self.apply_plugin_log(entry),
            EventKind::UiPanelUpdated { panel } => {
                self.upsert_panel(panel);
            }
            EventKind::BotCompacted { .. } => {
                // No surface for this kind yet.
            }
            EventKind::ComputerSessionChanged { session } => {
                // Faz C §2.3: low-frequency state transitions only
                // (start/stop/devral/iade/NoDriver/Disconnected);
                // frames never ride this envelope.
                self.apply_computer_session(*session);
            }
        }
        self.last_sync_hhmm = Some(now_hhmm());
        // A delivered envelope proves the transport: return to Live
        // here instead of waiting for a WsStatus transition.
        self.note_transport_success();
    }

    /// Renames the optimistic user row of a just-started turn (`local-N`)
    /// to the server's `user_message_id`. Only the newest local user row of
    /// that bot without a send error is adopted: a failed send stays
    /// `local-N` (retried rows clear their error first, so a retried send
    /// that succeeds is adopted too), and a server id that already names a
    /// row is never duplicated (timeline keys are `msg:{id}`). Id-keyed UI
    /// state that pointed at the local id follows the rename.
    fn adopt_turn_user_message(&mut self, bot_id: &str, server_id: &str) {
        if self.messages.iter().any(|m| m.id == server_id) {
            return;
        }
        let Some(idx) = self.messages.iter().rposition(|m| {
            m.bot_id == bot_id
                && m.role == MessageRole::User
                && m.id.starts_with("local-")
                && m.send_error.is_none()
        }) else {
            return;
        };
        let local_id = std::mem::replace(&mut self.messages[idx].id, server_id.to_string());
        if self.copied_msg.as_deref() == Some(local_id.as_str()) {
            self.copied_msg = Some(server_id.to_string());
        }
        for failed in &mut self.failed_sends {
            if failed.message_id.as_deref() == Some(local_id.as_str()) {
                failed.message_id = Some(server_id.to_string());
            }
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// A successful envelope or snapshot landed: the connection is
    /// Live again and any generic-failure note ("Hata: …") clears.
    /// Bench/demo notes never carry that prefix and stay untouched.
    fn note_transport_success(&mut self) {
        self.connection = ConnectionStatus::Live;
        if self
            .bench_note
            .as_deref()
            .is_some_and(|n| n.starts_with("Hata:"))
        {
            self.bench_note = None;
        }
    }

    /// EventKind::TurnModelResolved: the provider reports which model
    /// actually served the turn. When that differs from what the user
    /// selected (Copilot/Codex/ACP substitution, or an opaque `auto`
    /// selection resolving to a concrete model), the turn row carries
    /// a one-line note in its summary slot ("Seçilen X yerine Y
    /// kullanıldı") so the substitution is visible in the transcript
    /// instead of silently absorbed. The header pill keeps showing
    /// the requested model from the bot profile (header strip is a
    /// separate lane). A pinned model resolving to itself notes
    /// nothing (the server already filters, this is defensive), and
    /// the note survives completion: apply_turn_completed only
    /// overwrites `summary` when a caller supplies one.
    fn apply_turn_model_resolved(
        &mut self,
        bot_id: &str,
        turn_id: &str,
        requested_model: &str,
        resolved_model: &str,
    ) {
        let requested = requested_model.trim();
        let resolved = resolved_model.trim();
        if resolved.is_empty() {
            return;
        }
        let opaque = requested.is_empty()
            || requested.eq_ignore_ascii_case("auto")
            || requested.eq_ignore_ascii_case("default");
        if !opaque && requested.eq_ignore_ascii_case(resolved) {
            return;
        }
        let note = if opaque {
            format!("Otomatik seçim {resolved} modeline çözümlendi")
        } else {
            format!("Seçilen {requested} yerine {resolved} kullanıldı")
        };
        let idx = match self
            .find_streaming_idx(turn_id)
            .or_else(|| self.find_turn_idx(turn_id))
        {
            Some(i) => i,
            None => self.ensure_streaming_msg(bot_id, turn_id),
        };
        self.messages[idx].summary = Some(note);
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    fn apply_turn_error(&mut self, bot_id: &str, turn_id: &str, error: &str) {
        // The error always lands on a visible assistant row: the
        // streaming row when one exists, else the finished row for
        // this turn, else a fresh row minted for the turn — a
        // pre-first-token error must never vanish just because no
        // delta created a row yet. `set_turn_error` records it via
        // the segment-safe helper instead of pasting into `text`.
        let idx = match self
            .find_streaming_idx(turn_id)
            .or_else(|| self.find_turn_idx(turn_id))
        {
            Some(i) => i,
            None => self.ensure_streaming_msg(bot_id, turn_id),
        };
        self.messages[idx].set_turn_error(error);
        let cleared = self.clear_busy_for_terminal(bot_id, turn_id);
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
        // Completion parity: the failed turn is over, so the next
        // queued draft for this bot starts now instead of stranding
        // behind a turn that will never complete — but only when this
        // error really emptied the busy triple (a stale error for an
        // older turn must not drain past the live one).
        if cleared {
            self.drain_queue(bot_id);
        }
    }
}

#[cfg(test)]
mod usage_and_uninstall_tests {
    use super::*;
    use kumo_proto::{ProviderInstallResponse, TurnUsageDto};

    fn completed_envelope(usage: Option<TurnUsageDto>) -> EventEnvelope {
        EventEnvelope {
            event_id: 1,
            bot_id: Some("bot-1".to_string()),
            kind: EventKind::TurnCompleted {
                turn_id: "turn-1".to_string(),
                message: MessageDto {
                    id: "msg-1".to_string(),
                    bot_id: "bot-1".to_string(),
                    role: MessageRole::Assistant,
                    content_text: "cevap".to_string(),
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                    token_count: 0,
                    is_pruned: false,
                    raw_artifact_path: None,
                    attachments: Vec::new(),
                    created_at: "2026-12-12T09:00:00".to_string(),
                },
                usage,
            },
            created_at: "2026-12-12T09:00:00".to_string(),
        }
    }

    #[test]
    fn turn_completed_with_usage_stores_last_turn_usage_for_the_bot() {
        let mut s = AppState::new();
        s.apply_envelope(completed_envelope(Some(TurnUsageDto {
            uncached_input: 12_400,
            cache_read: Some(128_400),
            cache_write: None,
            output: 3_210,
            estimated: true,
        })));
        assert_eq!(
            s.last_turn_usage.get("bot-1"),
            Some(&LastTurnUsage {
                input: 12_400,
                cache_read: Some(128_400),
                cache_write: None,
                estimated: true,
                output: 3_210,
            }),
            "the composer chip reads this bot's last reported turn"
        );
    }

    #[test]
    fn turn_completed_without_usage_stores_nothing() {
        let mut s = AppState::new();
        s.apply_envelope(completed_envelope(None));
        assert!(
            s.last_turn_usage.is_empty(),
            "no report means the chip stays hidden, never a fabricated zero"
        );
    }

    fn install_done_event(ok: bool) -> ClientEvent {
        ClientEvent::ProviderInstallDone {
            rail_id: "acp_opencode".to_string(),
            response: ProviderInstallResponse {
                ok,
                session_id: None,
                installed: ok,
                command: None,
                output: None,
                detail: None,
                error: if ok {
                    None
                } else {
                    Some("başarısız".to_string())
                },
                next_step: ProviderSetupStep::Ready,
            },
        }
    }

    #[test]
    fn uninstall_done_invalidates_cached_models_install_done_keeps_them() {
        let cached = vec![ProviderModelInfo {
            id: "demo-model".to_string(),
            display_name: None,
            is_free: false,
            context_window: None,
            supported_efforts: Vec::new(),
            default_effort: None,
            price_input_micro_per_mtok: None,
            price_output_micro_per_mtok: None,
            supports_vision: None,
            supports_tools: None,
            supports_reasoning: false,
        }];

        // Uninstall success: the removed CLI's cached models drop
        // everywhere, like a sign-out.
        let mut s = AppState::new();
        s.provider_models
            .insert("acp_opencode".to_string(), cached.clone());
        s.provider_install_jobs.insert(
            "acp_opencode".to_string(),
            ProviderInstallJobView {
                session_id: "job-1".to_string(),
                phase: ProviderInstallPhase::Completed,
                tail: String::new(),
                action: ProviderInstallAction::Uninstall,
                started_at: Instant::now(),
            },
        );
        s.apply_client_event(install_done_event(true));
        assert!(
            !s.provider_models.contains_key("acp_opencode"),
            "a removed CLI leaves no pickable cached models"
        );
        assert!(!s.provider_install_jobs.contains_key("acp_opencode"));

        // Install success: the decision differs only by action, and
        // the refreshed cache survives.
        let mut s = AppState::new();
        s.provider_models.insert("acp_opencode".to_string(), cached);
        s.provider_install_jobs.insert(
            "acp_opencode".to_string(),
            ProviderInstallJobView {
                session_id: "job-1".to_string(),
                phase: ProviderInstallPhase::Completed,
                tail: String::new(),
                action: ProviderInstallAction::Install,
                started_at: Instant::now(),
            },
        );
        s.apply_client_event(install_done_event(true));
        assert!(
            s.provider_models.contains_key("acp_opencode"),
            "an install keeps the model cache"
        );
    }
}
