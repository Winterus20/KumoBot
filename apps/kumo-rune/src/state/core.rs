//! AppState construction, bot selection, timeline rebuild and the
//! UI->worker command sender (`send_command`).

use super::*;

/// Last reduced-motion value reported by view (`Cx::is_reduced_motion`).
/// Rune's poll hook receives no `Cx` and view receives `&AppState`, so the
/// OS preference reaches poll state through this bridge: view stores it
/// (`note_reduced_motion`), the poll tick copies it into
/// `AppState::reduced_motion_system` (`sync_reduced_motion_from_view`).
/// `SEEN` guards the copy so tests that set the field directly are never
/// overwritten by a stale default.
static REDUCED_MOTION_SEEN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static REDUCED_MOTION_VALUE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// On-disk shape of the avatar-motion pref (the header-prefs pattern: a
/// `serde_json::Value` object written verbatim to
/// cursor_dir/avatar-motion-prefs.json).
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn avatar_motion_pref_value(enabled: bool) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert(
        "avatar_motion_enabled".to_string(),
        serde_json::Value::Bool(enabled),
    );
    serde_json::Value::Object(map)
}

/// Parse the avatar-motion pref file body; None keeps the default (on).
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn parse_avatar_motion_pref(raw: &str) -> Option<bool> {
    match serde_json::from_slice::<serde_json::Value>(raw.as_bytes()) {
        Ok(serde_json::Value::Object(map)) => {
            map.get("avatar_motion_enabled").and_then(|v| v.as_bool())
        }
        _ => None,
    }
}

impl AppState {
    pub fn new() -> Self {
        AppState {
            bots: Vec::new(),
            selected_bot: None,
            search_edit: TextEdit::default(),
            search_query: String::new(),
            messages: Vec::new(),
            approvals: Vec::new(),
            timeline: Vec::new(),
            timeline_version: 0,
            connection: ConnectionStatus::Connecting,
            last_sync_hhmm: None,
            tab: RailTab::Chat,
            draft: TextEdit::default(),
            queue: Vec::new(),
            failed_sends: Vec::new(),
            draft_attachments: Vec::new(),
            parked_drafts: HashMap::new(),
            parked_attachments: HashMap::new(),
            preview_cache: HashMap::new(),
            preview_stamp: (0, String::new(), 0),
            busy_bot: None,
            busy_turn: None,
            approval_mode_auto: false,
            worked_open: HashSet::new(),
            approval_details_open: HashSet::new(),
            clear_confirm_bot: None,
            bot_context_menu: None,
            palette_open: false,
            palette_edit: TextEdit::default(),
            palette_query: String::new(),
            palette_selected: 0,
            header_model_menu_open: false,
            header_model_selected: 0,
            header_rail_focus: None,
            header_model_effort_probe: None,
            header_model_effort_probe_sent: false,
            header_model_effort_probe_since_ms: 0,
            header_recents: Vec::new(),
            header_pinned_models: Vec::new(),
            header_effort_memory: HashMap::new(),
            header_custom_models: HashMap::new(),
            header_prefs_path: None,
            header_model_edit: TextEdit::default(),
            header_model_query: String::new(),
            header_visible_models: HashMap::new(),
            header_models_path: None,
            header_models_prefs_loaded: false,
            header_prefs_server_requested: false,
            header_prefs_server_loaded: false,
            right_panel_open: false,
            bot_drawer_open: false,
            right_panel_tab: 0,
            right_panel_width: crate::chat::RIGHT_PANEL_WIDTH,
            panel_resizing: false,
            sidebar_width: crate::rail::SIDEBAR_MIN_W,
            sidebar_resizing: false,
            seq: 0,
            bench_note: None,
            cmd_tx: None,
            inbox_rx: None,
            client_started: false,
            live_avatars: HashMap::new(),
            live_poses: HashMap::new(),
            pointer_window: None,
            avatar_boxes: HashMap::new(),
            avatar_hover_bot: None,
            reduced_motion_system: false,
            avatar_done_until: HashMap::new(),
            avatar_blocked_until: HashMap::new(),
            avatar_last_state: HashMap::new(),
            avatar_pop_at: HashMap::new(),
            appearance_preview_state: None,
            last_poll_secs: 0.0,
            usage: None,
            usage_loading: false,
            usage_error: None,
            panels: Vec::new(),
            selected_panel: None,
            panels_loading: true,
            panels_busy: false,
            panel_error: None,
            panel_notice: None,
            panels_version: 0,
            form_edits: HashMap::new(),
            plugins: Vec::new(),
            plugins_loading: false,
            plugins_requested: false,
            plugins_error: None,
            plugin_search_edit: TextEdit::default(),
            plugin_search_query: String::new(),
            plugin_action_busy: None,
            plugin_logs: Vec::new(),
            plugin_log_filter_edit: TextEdit::default(),
            plugin_log_filter_query: String::new(),
            plugin_log_level: PluginLogLevelFilter::All,
            plugin_log_plugin: None,
            appearance_bot_id: None,
            appearance_body_id: String::new(),
            appearance_hue: None,
            appearance_mood: None,
            appearance_image_edit: TextEdit::default(),
            appearance_custom_edit: TextEdit::default(),
            photo_cache: None,
            photo_images: HashMap::new(),
            appearance_saving: false,
            appearance_error: None,
            appearance_saved_note: None,
            theme_pref: ThemePref::System,
            mobile_preview: false,
            show_compaction: true,
            avatar_motion_enabled: true,
            avatar_motion_path: None,
            avatar_motion_loaded: false,
            settings_requested: false,
            daemon_base_url_edit: edit_with(&crate::base_url()),
            daemon_base_url: crate::base_url(),
            daemon_health: None,
            daemon_health_error: None,
            daemon_error: None,
            daemon_cursor: 0,
            daemon_loading: false,
            mcp_servers: Vec::new(),
            mcp_error: None,
            mcp_loading: false,
            mcp_expanded: HashSet::new(),
            vault_name_edit: TextEdit::default(),
            vault_secret_edit: TextEdit::default(),
            vault_secret_visible: false,
            vault_keys: Vec::new(),
            vault_error: None,
            vault_saved_note: None,
            vault_saving: false,
            vault_loading: false,
            vault_delete_confirm: None,
            provider_vault_delete_confirm: None,
            providers: Vec::new(),
            providers_loading: false,
            providers_loaded: false,
            providers_error: None,
            provider_busy: HashMap::new(),
            provider_errors: HashMap::new(),
            provider_test_results: HashMap::new(),
            provider_login_sessions: HashMap::new(),
            copied_login_code: None,
            provider_logout_results: HashMap::new(),
            provider_install_jobs: HashMap::new(),
            provider_login_poll_at: HashMap::new(),
            provider_install_results: HashMap::new(),
            provider_models: HashMap::new(),
            provider_models_fetched_ms: HashMap::new(),
            model_cache_path: None,
            model_cache_loaded: false,
            model_cache_last_write_ms: 0,
            model_cache_dirty: false,
            provider_models_open: HashSet::new(),
            provider_code_edit: TextEdit::default(),
            provider_code_target: None,
            provider_token_edit: TextEdit::default(),
            provider_token_target: None,
            provider_token_visible: false,
            provider_test_status: HashMap::new(),
            provider_new_model_counts: HashMap::new(),
            manual_model_edit: TextEdit::default(),
            manual_model_target: None,
            provider_code_visible: false,
            provider_model_query: HashMap::new(),
            provider_model_edits: HashMap::new(),
            provider_capability_filter: HashMap::new(),
            provider_view_filter: HashMap::new(),
            provider_new_model_ids: HashMap::new(),
            bulk_restore: HashMap::new(),
            bot_edit: BotEditState::default(),
            bot_create: BotCreateState::default(),
            archived_bots: Vec::new(),
            archived_requested: false,
            bot_delete_inflight: false,
            archived_delete_confirm: None,
            archived_error: None,
        }
    }

    pub(super) fn next_id(&mut self, prefix: &str) -> String {
        self.seq += 1;
        format!("{prefix}-{}", self.seq)
    }

    pub fn selected_bot_profile(&self) -> Option<&BotProfile> {
        let id = self.selected_bot.as_deref()?;
        self.bots.iter().find(|b| b.id == id)
    }

    pub fn pending_approval_count(&self, bot_id: Option<&str>) -> usize {
        self.approvals
            .iter()
            .filter(|a| {
                a.status == ApprovalStatus::Pending
                    && (bot_id.is_none() || a.bot_id.as_deref() == bot_id)
            })
            .count()
    }

    pub fn is_bot_busy(&self, bot_id: &str) -> bool {
        self.busy_bot.as_deref() == Some(bot_id)
    }

    /// Record the OS reduced-motion preference seen by view
    /// (`Cx::is_reduced_motion`). View only has `&AppState`, so this stores
    /// into the module bridge the poll tick reads back.
    pub fn note_reduced_motion(&self, reduced: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        REDUCED_MOTION_VALUE.store(reduced, Relaxed);
        REDUCED_MOTION_SEEN.store(true, Relaxed);
    }

    /// Effective reduced-motion: the view-reported OS value once seen,
    /// otherwise the directly-set field (tests / pre-first-view polls).
    pub fn effective_reduced_motion(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        if REDUCED_MOTION_SEEN.load(Relaxed) {
            REDUCED_MOTION_VALUE.load(Relaxed)
        } else {
            self.reduced_motion_system
        }
    }

    /// Copy the view-reported preference into the plain field WP-D/preview
    /// code reads. Called from poll (via the avatar tick).
    pub fn sync_reduced_motion_from_view(&mut self) {
        use std::sync::atomic::Ordering::Relaxed;
        if REDUCED_MOTION_SEEN.load(Relaxed) {
            self.reduced_motion_system = REDUCED_MOTION_VALUE.load(Relaxed);
        }
    }

    /// Combined avatar-motion stop flag: the OS reduced-motion preference
    /// or the user's "Avatar hareketi" switch-off. Every live surface
    /// (tick, slot still branch, editor preview, working dot) reads this
    /// one flag.
    pub fn avatar_motion_off(&self) -> bool {
        self.effective_reduced_motion() || !self.avatar_motion_enabled
    }

    /// Set the persisted avatar-motion pref (Settings switch handler).
    pub fn set_avatar_motion_enabled(&mut self, enabled: bool) {
        self.avatar_motion_enabled = enabled;
        self.persist_avatar_motion_pref();
    }

    /// Flip the avatar-motion pref and persist the new value.
    pub fn toggle_avatar_motion(&mut self) {
        let next = !self.avatar_motion_enabled;
        self.set_avatar_motion_enabled(next);
    }

    /// Load the persisted avatar-motion pref once (native only:
    /// cursor_dir/avatar-motion-prefs.json, next to the header prefs).
    /// Runs from poll_app; on wasm the pref stays in-memory (default on).
    pub fn ensure_avatar_motion_pref_loaded(&mut self) {
        if self.avatar_motion_loaded {
            return;
        }
        self.avatar_motion_loaded = true;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = crate::cursor_dir().join("avatar-motion-prefs.json");
            self.avatar_motion_path = Some(path.clone());
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Some(enabled) = parse_avatar_motion_pref(&raw) {
                    self.avatar_motion_enabled = enabled;
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = &self.avatar_motion_path;
    }

    /// Persist the avatar-motion pref next to the header prefs (native
    /// only; wasm keeps it in-session).
    fn persist_avatar_motion_pref(&self) {
        let _ = &self.avatar_motion_path;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.avatar_motion_path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(
                path,
                avatar_motion_pref_value(self.avatar_motion_enabled).to_string(),
            );
        }
    }

    /// Rebuild the per-bot preview/time cache when the message tail
    /// fingerprint moved. Called from the poll tick (never from view):
    /// renders read O(1) entries instead of rescanning per bot.
    pub fn refresh_preview_cache(&mut self) {
        let (len, last_id, last_len) = match self.messages.last() {
            Some(m) => (self.messages.len(), m.id.as_str(), m.text.len()),
            None => (0, "", 0),
        };
        if len == self.preview_stamp.0
            && last_id == self.preview_stamp.1.as_str()
            && last_len == self.preview_stamp.2
        {
            return;
        }
        self.preview_stamp = (len, last_id.to_string(), last_len);
        let ids: Vec<String> = self.bots.iter().map(|b| b.id.clone()).collect();
        self.preview_cache.clear();
        for id in ids {
            let preview = self.last_preview(&id);
            let time_label = self.last_time_label(&id);
            self.preview_cache.insert(id, (preview, time_label));
        }
    }

    /// Cached preview (tick-refreshed); falls back to the scan when the
    /// cache has no entry yet (tests render without a poll tick).
    pub fn cached_preview(&self, bot_id: &str) -> String {
        match self.preview_cache.get(bot_id) {
            Some((preview, _)) => preview.clone(),
            None => self.last_preview(bot_id),
        }
    }

    pub fn cached_time_label(&self, bot_id: &str) -> String {
        match self.preview_cache.get(bot_id) {
            Some((_, time_label)) => time_label.clone(),
            None => self.last_time_label(bot_id),
        }
    }

    pub fn last_preview(&self, bot_id: &str) -> String {
        self.messages
            .iter()
            .rev()
            .find(|m| m.bot_id == bot_id)
            .map(|m| {
                let one_line = m.text.split_whitespace().collect::<Vec<_>>().join(" ");
                if one_line.chars().count() > 48 {
                    let cut: String = one_line.chars().take(47).collect();
                    format!("{cut}…")
                } else {
                    one_line
                }
            })
            .unwrap_or_default()
    }

    pub fn last_time_label(&self, bot_id: &str) -> String {
        self.messages
            .iter()
            .rev()
            .find(|m| m.bot_id == bot_id)
            .map(|m| time_label(&m.created_at))
            .unwrap_or_default()
    }

    /// Rebuild the flat timeline for the selected bot: day separators,
    /// worked-for rows, messages and approvals merged by created_at.
    pub fn rebuild_timeline(&mut self) {
        self.timeline_version = self.timeline_version.wrapping_add(1);
        let Some(bot_id) = self.selected_bot.clone() else {
            self.timeline.clear();
            return;
        };
        let mut items: Vec<(String, TimelineItem)> = Vec::new();
        for (i, m) in self.messages.iter().enumerate() {
            if m.bot_id != bot_id {
                continue;
            }
            if m.role == MessageRole::Assistant && !m.tools.is_empty() {
                items.push((m.created_at.clone(), TimelineItem::Worked(i)));
            }
            let item = match m.role {
                MessageRole::User => TimelineItem::User(i),
                _ => TimelineItem::Assistant(i),
            };
            items.push((m.created_at.clone(), item));
        }
        for (i, a) in self.approvals.iter().enumerate() {
            if a.bot_id.as_deref() == Some(bot_id.as_str()) {
                items.push((a.created_at.clone(), TimelineItem::Approval(i)));
            }
        }
        items.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out: Vec<TimelineItem> = Vec::with_capacity(items.len() + 2);
        let mut last_day: Option<String> = None;
        for (ts, item) in items {
            let day = day_label(&ts);
            if !day.is_empty() && last_day.as_deref() != Some(day.as_str()) {
                out.push(TimelineItem::Day(day.clone()));
                last_day = Some(day);
            }
            out.push(item);
        }
        self.timeline = out;
    }

    pub fn select_bot(&mut self, bot_id: &str) {
        self.close_header_model_menu();
        // Park the outgoing bot's composer draft (text + attachments) and
        // restore the incoming bot's: each bot owns its conversation,
        // draft included, so unsent text can never be sent to the wrong bot.
        if let Some(prev) = self.selected_bot.clone() {
            if prev != bot_id {
                let parked_text = std::mem::take(&mut self.draft);
                let parked_atts = std::mem::take(&mut self.draft_attachments);
                self.parked_drafts.insert(prev.clone(), parked_text);
                self.parked_attachments.insert(prev, parked_atts);
            }
        }
        self.selected_bot = Some(bot_id.to_string());
        if let Some(d) = self.parked_drafts.remove(bot_id) {
            self.draft = d;
        }
        if let Some(a) = self.parked_attachments.remove(bot_id) {
            self.draft_attachments = a;
        }
        self.avatar_pop_at.insert(bot_id.to_string(), self.last_poll_secs);
        self.sync_appearance_draft();
        self.sync_bot_edit();
        self.rebuild_timeline();
        self.send_command(UiCommand::LoadBotMessages {
            bot_id: bot_id.to_string(),
        });
    }

    /// Re-fetch the bot roster: the worker forwards BotsLoaded.
    pub fn load_bots(&self) {
        self.send_command(UiCommand::LoadBots);
    }

    pub fn send_command(&self, cmd: UiCommand) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }
}
