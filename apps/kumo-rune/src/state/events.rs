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
            }
            ClientEvent::MessagesLoaded { bot_id, messages } => {
                self.messages.retain(|m| m.bot_id != bot_id);
                for d in messages {
                    self.messages.push(dto_to_msg(d));
                }
                if self.selected_bot.as_deref() == Some(bot_id.as_str()) {
                    self.rebuild_timeline();
                }
            }
            ClientEvent::UploadFinished { local_id, result } => {
                self.apply_upload_finished(&local_id, result);
            }
            ClientEvent::TurnStarted { bot_id, turn_id } => {
                self.busy_bot = Some(bot_id);
                self.busy_turn = Some(turn_id);
            }
            ClientEvent::SendFailed { bot_id, content, attachment_ids, error } => {
                // Mark the optimistic row, unstick the busy flag the send
                // set, and retain the payload for retry_failed_send.
                let mut message_id = None;
                if let Some(msg) = self.messages.iter_mut().rev().find(|m| {
                    m.bot_id == bot_id
                        && m.role == MessageRole::User
                        && m.text == content
                        && m.send_error.is_none()
                }) {
                    msg.send_error = Some(error.clone());
                    message_id = Some(msg.id.clone());
                }
                if self.busy_bot.as_deref() == Some(bot_id.as_str()) {
                    self.busy_bot = None;
                    self.busy_turn = None;
                }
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
            }
            ClientEvent::DaemonHealth(health) => {
                self.daemon_health = Some(health);
                self.daemon_health_error = None;
            }
            ClientEvent::Envelope(env) => self.apply_envelope(*env),
            ClientEvent::WsStatus(status) => {
                #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 state wsstatus applied"));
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
                            .unwrap_or_else(|| "Panel eylemi başarısız oldu.".to_string()),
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
                    self.provider_errors
                        .insert(rail_id.clone(), err.clone());
                }
                if matches!(response.phase, ProviderLoginPhase::Completed | ProviderLoginPhase::Cancelled)
                {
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
            ClientEvent::ProviderInstallProgress { rail_id, session_id, phase, tail } => {
                // Worker poll of the daemon job: refresh the live job
                // view in place (creating it if a failure cleared it
                // and the poll is still running).
                let job = self.provider_install_jobs.entry(rail_id.clone()).or_insert_with(|| {
                    ProviderInstallJobView {
                        session_id: String::new(),
                        phase: ProviderInstallPhase::Pending,
                        tail: String::new(),
                        action: ProviderInstallAction::Install,
                        started_at: Instant::now(),
                    }
                });
                if !session_id.is_empty() {
                    job.session_id = session_id;
                }
                job.phase = phase;
                job.tail = tail;
            }
            ClientEvent::ProviderInstallDone { rail_id, response } => {
                self.provider_busy.remove(&rail_id);
                self.provider_install_jobs.remove(&rail_id);
                if let Some(err) = &response.error {
                    self.provider_errors
                        .insert(rail_id.clone(), err.clone());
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
                self.provider_logout_results.insert(rail_id.clone(), response);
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
                if !deleted && self.provider_token_target.as_deref() == Some(rail_id.as_str())
                {
                    self.provider_token_target = None;
                    clear_edit(&mut self.provider_token_edit);
                }
            }
            ClientEvent::ProviderActionFailed { rail_id, message } => {
                match rail_id {
                    Some(rail_id) => {
                        self.provider_busy.remove(&rail_id);
                        self.provider_install_jobs.remove(&rail_id);
                        // A failed targeted probe leaves nothing to pick:
                        // drop it and close. A deferred probe (the targeted
                        // load never went out because this prefetch held the
                        // rail) re-queues now that the rail is free.
                        if self
                            .header_model_effort_probe
                            .as_ref()
                            .is_some_and(|(e, _)| e == &rail_id)
                        {
                            if self.header_model_effort_probe_sent {
                                self.clear_header_effort_probe();
                                self.header_model_menu_open = false;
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
            ClientEvent::Failed(_) => {
                self.connection = ConnectionStatus::Offline;
                if self.header_model_effort_probe.is_some() {
                    self.close_header_model_menu();
                }
            }
            ClientEvent::DaemonStatusLoaded { health, cursor, base_url } => {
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
                    }
                    Err(e) => self.vault_error = Some(e),
                }
            }
            ClientEvent::VaultKeySaved(result) => {
                self.vault_saving = false;
                match result {
                    Ok(entry) => {
                        let name = entry.key_name.clone();
                        self.vault_saved_note = Some(format!("Kaydedildi: {}", name));
                        self.vault_error = None;
                        clear_edit(&mut self.vault_secret_edit);
                    }
                    Err(e) => {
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
                    let appearance_saved = was_appearance_saving
                        || committed_field.as_deref() == Some("appearance");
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
            EventKind::TurnCompleted { turn_id, message } => {
                let b = message.bot_id.clone();
                if self.find_streaming_idx(&turn_id).is_some() {
                    self.apply_turn_completed(&b, &turn_id, &message.content_text, None, None);
                } else {
                    self.messages.push(dto_to_msg(message));
                    if self.busy_bot.as_deref() == Some(b.as_str()) {
                        self.busy_bot = None;
                        self.busy_turn = None;
                    }
                    if self.selected_bot.as_deref() == Some(b.as_str()) {
                        self.rebuild_timeline();
                    }
                    self.drain_queue(&b);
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
            EventKind::TurnModelResolved { .. } => {
                // Resolved model is informational; the header pill keeps
                // showing the requested model from the bot profile.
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
            EventKind::PluginReloaded { plugin } => self.apply_plugin(plugin),
            EventKind::PluginLog { entry } => self.apply_plugin_log(entry),
            EventKind::UiPanelUpdated { panel } => {
                self.upsert_panel(panel);
            }
            EventKind::BotCompacted { .. } => {
                // No surface for this kind yet.
            }
        }
        self.last_sync_hhmm = Some(now_hhmm());
    }

    fn apply_turn_error(&mut self, bot_id: &str, turn_id: &str, error: &str) {
        if let Some(i) = self.find_streaming_idx(turn_id) {
            self.messages[i].streaming = false;
            self.messages[i]
                .text
                .push_str(&format!(" _(hata: {error})_"));
        }
        let turn_matches = self.busy_turn.is_none()
            || self.busy_turn.as_deref() == Some(turn_id);
        if turn_matches && self.busy_bot.as_deref() == Some(bot_id) {
            self.busy_turn = None;
            self.busy_bot = None;
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }
}
