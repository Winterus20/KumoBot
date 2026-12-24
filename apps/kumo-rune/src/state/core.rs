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

/// Minimum age of a busy stamp before an idle daemon may clear it: a
/// younger stamp is a turn that may still be starting, not a missed one.
const BUSY_RECONCILE_MIN_SECS: f64 = 3.0;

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

/// Stable file string for a theme pref. `ThemePref` carries no serde
/// derive (state/types.rs), so the rune-prefs file maps it by hand.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn theme_pref_key(pref: ThemePref) -> &'static str {
    match pref {
        ThemePref::System => "system",
        ThemePref::Light => "light",
        ThemePref::Dark => "dark",
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn parse_theme_pref_key(raw: &str) -> Option<ThemePref> {
    match raw {
        "system" => Some(ThemePref::System),
        "light" => Some(ThemePref::Light),
        "dark" => Some(ThemePref::Dark),
        _ => None,
    }
}

/// Parsed rune-prefs.json body: every field optional so a missing or
/// mistyped key keeps the live value instead of dropping the file.
/// `prefs` fields fall back to `RunePrefs::default()` individually.
#[cfg(any(not(target_arch = "wasm32"), test))]
#[derive(Debug, PartialEq)]
pub(super) struct ParsedRunePrefs {
    pub prefs: RunePrefs,
    pub theme_pref: Option<ThemePref>,
    pub base_url: Option<String>,
    pub right_panel_width: Option<f32>,
    pub sidebar_width: Option<f32>,
    pub approval_mode_auto: Option<bool>,
}

/// On-disk shape of rune-prefs.json (cursor_dir, next to the
/// avatar-motion pref): the RunePrefs switches plus theme, base URL,
/// panel widths and the approval-mode choice. One small object,
/// written verbatim on every change (no debounce).
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn rune_prefs_value(
    prefs: &RunePrefs,
    theme_pref: ThemePref,
    base_url: &str,
    right_panel_width: f32,
    sidebar_width: f32,
    approval_mode_auto: bool,
) -> serde_json::Value {
    use serde_json::Value;
    let mut map = serde_json::Map::new();
    map.insert("version".to_string(), Value::from(1));
    map.insert(
        "default_open_thinking".to_string(),
        Value::Bool(prefs.default_open_thinking),
    );
    map.insert(
        "default_open_approval".to_string(),
        Value::Bool(prefs.default_open_approval),
    );
    map.insert(
        "avatar_gaze_enabled".to_string(),
        Value::Bool(prefs.avatar_gaze_enabled),
    );
    map.insert(
        "chat_stick_bottom".to_string(),
        Value::Bool(prefs.chat_stick_bottom),
    );
    map.insert(
        "send_shortcut_ctrl_enter".to_string(),
        Value::Bool(prefs.send_shortcut_ctrl_enter),
    );
    map.insert(
        "theme_pref".to_string(),
        Value::String(theme_pref_key(theme_pref).to_string()),
    );
    map.insert("base_url".to_string(), Value::String(base_url.to_string()));
    map.insert(
        "right_panel_width".to_string(),
        serde_json::Number::from_f64(f64::from(right_panel_width))
            .map_or(Value::Null, Value::Number),
    );
    map.insert(
        "sidebar_width".to_string(),
        serde_json::Number::from_f64(f64::from(sidebar_width)).map_or(Value::Null, Value::Number),
    );
    map.insert(
        "approval_mode_auto".to_string(),
        Value::Bool(approval_mode_auto),
    );
    // Which privacy sheet version the user was already shown once; a
    // pre-field file simply lacks the key and parses to 0 ("never shown").
    map.insert(
        "privacy_ack_version".to_string(),
        Value::from(prefs.privacy_ack_version),
    );
    Value::Object(map)
}

/// Parse a rune-prefs.json body; None when the body is not a JSON
/// object (the caller then keeps every live value).
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn parse_rune_prefs(raw: &str) -> Option<ParsedRunePrefs> {
    let serde_json::Value::Object(map) =
        serde_json::from_slice::<serde_json::Value>(raw.as_bytes()).ok()?
    else {
        return None;
    };
    let bool_or =
        |key: &str, fallback: bool| map.get(key).and_then(|v| v.as_bool()).unwrap_or(fallback);
    let defaults = RunePrefs::default();
    let width_or = |key: &str| {
        map.get(key)
            .and_then(|v| v.as_f64())
            .map(|w| w as f32)
            .filter(|w| w.is_finite() && *w > 0.0)
    };
    Some(ParsedRunePrefs {
        prefs: RunePrefs {
            default_open_thinking: bool_or("default_open_thinking", defaults.default_open_thinking),
            default_open_approval: bool_or("default_open_approval", defaults.default_open_approval),
            avatar_gaze_enabled: bool_or("avatar_gaze_enabled", defaults.avatar_gaze_enabled),
            chat_stick_bottom: bool_or("chat_stick_bottom", defaults.chat_stick_bottom),
            send_shortcut_ctrl_enter: bool_or(
                "send_shortcut_ctrl_enter",
                defaults.send_shortcut_ctrl_enter,
            ),
            // A missing/mistyped key keeps the default (never shown): the
            // ack can only come from a file this writer produced.
            privacy_ack_version: map
                .get("privacy_ack_version")
                .and_then(|v| v.as_u64())
                .map(|v| v.min(u64::from(u8::MAX)) as u8)
                .unwrap_or(defaults.privacy_ack_version),
        },
        theme_pref: map
            .get("theme_pref")
            .and_then(|v| v.as_str())
            .and_then(parse_theme_pref_key),
        base_url: map
            .get("base_url")
            .and_then(|v| v.as_str())
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty()),
        right_panel_width: width_or("right_panel_width"),
        sidebar_width: width_or("sidebar_width"),
        approval_mode_auto: map.get("approval_mode_auto").and_then(|v| v.as_bool()),
    })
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
            busy_since: None,
            approval_mode_auto: false,
            worked_open: HashSet::new(),
            worked_closed: HashSet::new(),
            approval_details_open: HashSet::new(),
            clear_confirm_bot: None,
            bot_context_menu: None,
            palette_open: false,
            palette_edit: TextEdit::default(),
            palette_query: String::new(),
            palette_selected: 0,
            chat_search: ChatSearch::default(),
            rewind_dialog: None,
            rewind_notice: None,
            copied_msg: None,
            focus_composer_pending: false,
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
            header_model_pending_query: None,
            header_model_pending_since_poll: 0.0,
            header_projection: std::cell::RefCell::new(None),
            header_projection_version: 0,
            header_visible_models: HashMap::new(),
            header_models_path: None,
            header_models_prefs_loaded: false,
            header_prefs_server_requested: false,
            header_prefs_server_loaded: false,
            right_panel_open: false,
            bot_drawer_open: false,
            right_panel_tab: 0,
            panel_activity_expanded: false,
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
            attachment_thumbs: HashMap::new(),
            appearance_saving: false,
            appearance_error: None,
            appearance_saved_note: None,
            theme_pref: ThemePref::System,
            rune_prefs: RunePrefs::default(),
            rune_prefs_loaded: false,
            rune_prefs_path: None,
            rune_prefs_saved: None,
            privacy_sheet_open: false,
            settings_section: SettingsSection::Appearance,
            settings_nav_open: false,
            settings_search_edit: TextEdit::default(),
            settings_search_query: String::new(),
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
            vault_query_edit: TextEdit::default(),
            vault_query: String::new(),
            vault_secret_edit: TextEdit::default(),
            vault_secret_visible: false,
            vault_keys: Vec::new(),
            vault_error: None,
            vault_saved_note: None,
            vault_saving: false,
            vault_loading: false,
            vault_keys_loaded: false,
            vault_delete_confirm: None,
            tool_policies: Vec::new(),
            tool_policies_bot: None,
            tool_policies_loading: false,
            tool_policies_error: None,
            tool_policies_note: None,
            tool_policies_revoking: None,
            provider_vault_delete_confirm: None,
            providers: Vec::new(),
            providers_loading: false,
            providers_loaded: false,
            providers_error: None,
            providers_query_edit: TextEdit::default(),
            providers_query: String::new(),
            providers_status_filter: ProvidersStatusFilter::All,
            providers_selected: None,
            providers_install_output_open: HashSet::new(),
            provider_logout_confirm: None,
            provider_uninstall_confirm: None,
            last_turn_usage: HashMap::new(),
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
            computer_sessions: HashMap::new(),
            computer_loading: HashSet::new(),
            computer_stopping: HashSet::new(),
            computer_action_error: HashMap::new(),
            computer_pending_takeover: HashMap::new(),
            computer_frames: HashMap::new(),
            computer_frame_meta: HashMap::new(),
            computer_frame_errors: HashMap::new(),
            computer_driver_reason: HashMap::new(),
            computer_frame_poll_stopped: HashSet::new(),
            computer_last_session_poll: HashMap::new(),
            computer_last_frame_poll: HashMap::new(),
            computer_frame_in_flight: HashSet::new(),
            computer_audit: Vec::new(),
            computer_audit_bot: None,
            computer_audit_loading: false,
            computer_audit_error: None,
            computer_audit_last_poll: 0.0,
            computer_image_cache: None,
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

    /// Seconds since `bot_id`'s busy turn started, on the poll clock;
    /// None when that bot has no turn being timed (no stamp, or the
    /// stamp belongs to a different bot). Never negative.
    pub fn busy_elapsed_secs(&self, bot_id: &str) -> Option<f64> {
        match &self.busy_since {
            Some((id, _, since)) if id == bot_id => Some((self.last_poll_secs - *since).max(0.0)),
            _ => None,
        }
    }

    /// The whole elapsed second currently shown for the busy stamp, if
    /// any. The poll tick compares this across a tick so a frozen
    /// (reduced-motion) frame loop still commits when the displayed
    /// counter rolls over to the next whole second.
    pub fn busy_displayed_second(&self) -> Option<u64> {
        self.busy_since
            .as_ref()
            .map(|(_, _, since)| (self.last_poll_secs - *since).max(0.0) as u64)
    }

    /// Stamp `bot_id`'s busy-turn clock at the current poll second with
    /// no turn bound yet (send / retry / queue drain). An anonymous
    /// stamp already running for the same bot keeps its start second
    /// (send stamps first; the turn binds later). A stamp owned by a
    /// different bot, or one already bound to a turn, is replaced: the
    /// new send starts its own anonymous clock instead of inheriting
    /// the other bot's (or the old turn's) start.
    pub(super) fn stamp_busy_since(&mut self, bot_id: &str) {
        let keep = matches!(&self.busy_since, Some((id, None, _)) if id == bot_id);
        if !keep {
            self.busy_since = Some((bot_id.to_string(), None, self.last_poll_secs));
        }
    }

    /// Bind `turn_id` into `bot_id`'s busy stamp (`TurnStarted` and
    /// the delta/tool fallback paths). Same bot + still-anonymous
    /// stamp: the turn is adopted and the start second is kept (send
    /// stamped first, the clock already runs). Same bot + same turn:
    /// kept as-is. Anything else (no stamp, another bot's stamp, or a
    /// stamp bound to a different turn) restamps at the current poll
    /// second for this bot/turn.
    pub(super) fn stamp_busy_since_for_turn(&mut self, bot_id: &str, turn_id: &str) {
        let adopt_or_keep = matches!(
            &self.busy_since,
            Some((id, stamped, _))
                if id == bot_id
                    && (stamped.is_none() || stamped.as_deref() == Some(turn_id))
        );
        if adopt_or_keep {
            if let Some((_, stamped, _)) = &mut self.busy_since {
                if stamped.is_none() {
                    *stamped = Some(turn_id.to_string());
                }
            }
        } else {
            self.busy_since = Some((
                bot_id.to_string(),
                Some(turn_id.to_string()),
                self.last_poll_secs,
            ));
        }
    }

    /// Whether a delta/tool envelope for `turn_id` may bind the busy
    /// triple: its turn is the bound `busy_turn`, or no turn is bound
    /// yet and the stamp is still anonymous (or already names this
    /// turn). A stale turn's delta therefore never overwrites the
    /// current turn's stamp — and never rebinds `busy_turn` to itself.
    pub(super) fn turn_is_current_for_delta(&self, turn_id: &str) -> bool {
        match self.busy_turn.as_deref() {
            Some(current) => current == turn_id,
            None => match &self.busy_since {
                Some((_, Some(stamped), _)) => stamped.as_str() == turn_id,
                _ => true,
            },
        }
    }

    /// Clear the busy-turn clock, but only when the stamp belongs to
    /// `bot_id` and (when both sides name a turn) the turns agree: an
    /// anonymous stamp (turn not bound yet) counts as a match for any
    /// `turn_id`, `None` clears regardless of turn. Returns whether
    /// the stamp was actually cleared. One bot finishing never clears
    /// another bot's running clock, and a stale turn never clears the
    /// current turn's stamp.
    pub(super) fn clear_busy_since(&mut self, bot_id: &str, turn_id: Option<&str>) -> bool {
        let matches = match &self.busy_since {
            Some((id, stamped, _)) => {
                id == bot_id
                    && (turn_id.is_none() || stamped.is_none() || stamped.as_deref() == turn_id)
            }
            None => false,
        };
        if matches {
            self.busy_since = None;
        }
        matches
    }

    /// Terminal busy clear (complete/cancel/error): empties the whole
    /// busy triple only when this terminal really is the busy turn —
    /// `busy_bot` is this bot, the bound `busy_turn` (when bound)
    /// names this turn, and the stamp (when present) belongs to this
    /// bot and does not name a different turn. An unbound stamp
    /// (`busy_turn` None + anonymous stamp) matches the pending turn;
    /// a stamp already bound to a newer turn makes a stale cancel /
    /// completion a no-op even while `busy_turn` is still None.
    /// Returns true only when the busy triple was actually emptied —
    /// callers drain the queue exclusively on that result, so a stale
    /// terminal can neither kill nor prematurely promote past the
    /// live turn.
    pub(super) fn clear_busy_for_terminal(&mut self, bot_id: &str, turn_id: &str) -> bool {
        if self.busy_bot.as_deref() != Some(bot_id) {
            return false;
        }
        if let Some(current) = self.busy_turn.as_deref() {
            if current != turn_id {
                return false;
            }
        }
        if let Some((id, stamped, _)) = &self.busy_since {
            if id != bot_id {
                return false;
            }
            if let Some(stamped_turn) = stamped.as_deref() {
                if stamped_turn != turn_id {
                    return false;
                }
            }
        }
        self.busy_bot = None;
        self.busy_turn = None;
        let _ = self.clear_busy_since(bot_id, Some(turn_id));
        true
    }

    /// Idle-daemon reconciliation: the daemon reports no live turn (its
    /// `active_bots` counter counts turns holding a cancellation token), so
    /// a busy triple the UI still shows is a missed terminal — a completion
    /// frame dropped while the socket was down, or a resume cursor that
    /// silenced persisted events. The stamp must have run at least
    /// `BUSY_RECONCILE_MIN_SECS` so a just-sent message (whose health sample
    /// predates the send) is never mistaken for a stuck one. Returns whether
    /// the busy triple was cleared.
    pub(super) fn reconcile_idle_busy(&mut self, health: &HealthResponse) -> bool {
        if health.status != "ok" || health.active_bots != 0 || self.busy_bot.is_none() {
            return false;
        }
        let stamp_age = match &self.busy_since {
            Some((_, _, since)) => (self.last_poll_secs - *since).max(0.0),
            None => 0.0,
        };
        if stamp_age < BUSY_RECONCILE_MIN_SECS {
            return false;
        }
        let bot = self.busy_bot.clone();
        self.busy_bot = None;
        self.busy_turn = None;
        self.busy_since = None;
        self.rebuild_timeline();
        if let Some(bot_id) = bot {
            self.drain_queue(&bot_id);
        }
        true
    }

    /// Effective open state of one thinking block: an explicit user
    /// close (`worked_closed`) wins, then an explicit open
    /// (`worked_open`), then the live-streaming default.
    pub fn worked_block_open(&self, key: &str, live_open: bool) -> bool {
        if self.worked_closed.contains(key) {
            false
        } else if self.worked_open.contains(key) {
            true
        } else {
            live_open
        }
    }

    /// Thinking-header press: flips the effective state and records the
    /// user's choice in the matching set, so closing a still-streaming
    /// block sticks across frames (`worked_closed`) and reopening a
    /// finished one sticks too (`worked_open`).
    pub fn toggle_thinking_block(&mut self, key: &str, live_open: bool) {
        if self.worked_block_open(key, live_open) {
            self.worked_open.remove(key);
            if live_open {
                self.worked_closed.insert(key.to_string());
            }
        } else {
            self.worked_closed.remove(key);
            self.worked_open.insert(key.to_string());
        }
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

    /// The persisted-set snapshot of the live values (see
    /// `RunePrefsSnapshot`): compared against the last write so the
    /// poll tick only rewrites rune-prefs.json on a real change.
    fn rune_prefs_snapshot(&self) -> RunePrefsSnapshot {
        (
            self.rune_prefs,
            self.theme_pref,
            self.daemon_base_url.clone(),
            self.right_panel_width,
            self.sidebar_width,
            self.approval_mode_auto,
        )
    }

    /// Load rune-prefs.json once (native only:
    /// cursor_dir/rune-prefs.json, next to the avatar-motion pref).
    /// Runs from poll_app before the client worker spawns, so a
    /// saved base URL is the one the worker starts with; on wasm the
    /// prefs stay in-session at their defaults.
    pub fn ensure_rune_prefs_loaded(&mut self) {
        if self.rune_prefs_loaded {
            return;
        }
        self.rune_prefs_loaded = true;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = crate::cursor_dir().join("rune-prefs.json");
            self.rune_prefs_path = Some(path.clone());
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Some(parsed) = parse_rune_prefs(&raw) {
                    self.rune_prefs = parsed.prefs;
                    if let Some(pref) = parsed.theme_pref {
                        self.theme_pref = pref;
                    }
                    if let Some(url) = parsed.base_url {
                        self.daemon_base_url_edit = edit_with(&url);
                        self.daemon_base_url = url;
                    }
                    if let Some(w) = parsed.right_panel_width {
                        self.right_panel_width = w;
                    }
                    if let Some(w) = parsed.sidebar_width {
                        self.sidebar_width = w;
                    }
                    if let Some(auto) = parsed.approval_mode_auto {
                        self.approval_mode_auto = auto;
                    }
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = &self.rune_prefs_path;
        self.rune_prefs_saved = Some(self.rune_prefs_snapshot());
    }

    /// Write rune-prefs.json now (native only; wasm/no-path keeps it
    /// in-session) and remember the written snapshot. Every change
    /// point calls this directly — the file is tiny, no debounce.
    pub fn persist_rune_prefs(&mut self) {
        self.rune_prefs_saved = Some(self.rune_prefs_snapshot());
        let _ = &self.rune_prefs_path;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = self.rune_prefs_path.clone() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(
                &path,
                rune_prefs_value(
                    &self.rune_prefs,
                    self.theme_pref,
                    &self.daemon_base_url,
                    self.right_panel_width,
                    self.sidebar_width,
                    self.approval_mode_auto,
                )
                .to_string(),
            );
        }
    }

    /// Poll-tick safety net for change points outside this lane's
    /// files (panel/rail drag release and keyboard steps in
    /// rail.rs / chat/right_panel.rs, the approval-mode segment in
    /// composer.rs, base-url echoes in state/events.rs): once no
    /// drag is in flight, a snapshot drift from the last write
    /// persists exactly once. Returns true when it wrote.
    pub fn persist_rune_prefs_if_changed(&mut self) -> bool {
        if !self.rune_prefs_loaded || self.panel_resizing || self.sidebar_resizing {
            return false;
        }
        if self.rune_prefs_saved.as_ref() == Some(&self.rune_prefs_snapshot()) {
            return false;
        }
        self.persist_rune_prefs();
        true
    }

    /// Set the persisted theme pref (Settings segment handler).
    pub fn set_theme_pref(&mut self, pref: ThemePref) {
        self.theme_pref = pref;
        self.persist_rune_prefs();
    }

    pub fn set_default_open_thinking(&mut self, value: bool) {
        self.rune_prefs.default_open_thinking = value;
        self.persist_rune_prefs();
    }

    pub fn set_default_open_approval(&mut self, value: bool) {
        self.rune_prefs.default_open_approval = value;
        self.persist_rune_prefs();
    }

    pub fn set_avatar_gaze_enabled(&mut self, value: bool) {
        self.rune_prefs.avatar_gaze_enabled = value;
        self.persist_rune_prefs();
    }

    pub fn set_chat_stick_bottom(&mut self, value: bool) {
        self.rune_prefs.chat_stick_bottom = value;
        self.persist_rune_prefs();
    }

    pub fn set_send_shortcut_ctrl_enter(&mut self, value: bool) {
        self.rune_prefs.send_shortcut_ctrl_enter = value;
        self.persist_rune_prefs();
    }

    /// Open the computer privacy/egress sheet. Opening it is also the
    /// "shown once" fact: the ack version is written through the same
    /// rune-prefs writer, so a later launch does not show it again. The
    /// sheet is still reachable from the header pill at any time.
    pub fn open_privacy_sheet(&mut self) {
        self.privacy_sheet_open = true;
        if self.rune_prefs.privacy_ack_version != crate::privacy::SHEET_VERSION {
            self.rune_prefs.privacy_ack_version = crate::privacy::SHEET_VERSION;
            self.persist_rune_prefs();
        }
    }

    pub fn close_privacy_sheet(&mut self) {
        self.privacy_sheet_open = false;
    }

    /// Whether this install was never shown the current privacy sheet.
    /// The Bilgisayar section reads it on its first open (never at
    /// startup): a live daemon in a headless scene would otherwise put
    /// an overlay over the first measured frame.
    pub fn privacy_ack_pending(&self) -> bool {
        self.rune_prefs.privacy_ack_version < crate::privacy::SHEET_VERSION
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
        // A focused hit whose message left the transcript (rewind/clear
        // while the focus view stood) would keep a search surface alive
        // that no longer draws: drop it here, once, after the rebuild.
        if self.chat_search.focus.is_some() && self.search_focus_target_index().is_none() {
            self.chat_search.focus = None;
        }
    }

    pub fn select_bot(&mut self, bot_id: &str) {
        self.close_header_model_menu();
        // Rewind surfaces belong to the conversation on screen: switching
        // bots drops an idle confirmation dialog (an in-flight rewind keeps
        // it so its answer still lands) and the transient outcome strip.
        if self
            .rewind_dialog
            .as_ref()
            .is_some_and(|d| !d.in_flight)
        {
            self.rewind_dialog = None;
        }
        self.rewind_notice = None;
        // Search surfaces belong to the conversation on screen: leaving it
        // drops the card, the rows and any narrowed focus view, so a hit of
        // the outgoing bot's transcript can never be focused under the new
        // bot's timeline.
        if self.selected_bot.as_deref() != Some(bot_id) {
            self.reset_chat_search();
        }
        // Per-bot panel surfaces reset on a switch: the expanded
        // activity feed and the avatar appearance popover belong to the
        // outgoing bot's panel, never the incoming one's.
        self.panel_activity_expanded = false;
        self.bot_edit.gorunum_open = false;
        // Park the outgoing bot's composer draft (text + attachments) and
        // restore the incoming bot's: each bot owns its conversation,
        // draft included, so unsent text can never be sent to the wrong bot.
        if let Some(prev) = self.selected_bot.clone() {
            if prev != bot_id {
                let parked_text = std::mem::take(&mut self.draft);
                let parked_atts = std::mem::take(&mut self.draft_attachments);
                self.parked_drafts.insert(prev.clone(), parked_text);
                self.parked_attachments.insert(prev.clone(), parked_atts);
                self.selected_bot = Some(bot_id.to_string());
                self.evict_non_selected_computer_frames(Some(&prev));
            } else {
                self.selected_bot = Some(bot_id.to_string());
            }
        } else {
            self.selected_bot = Some(bot_id.to_string());
            self.evict_non_selected_computer_frames(None);
        }
        if let Some(d) = self.parked_drafts.remove(bot_id) {
            self.draft = d;
        }
        if let Some(a) = self.parked_attachments.remove(bot_id) {
            self.draft_attachments = a;
        }
        self.avatar_pop_at
            .insert(bot_id.to_string(), self.last_poll_secs);
        self.sync_appearance_draft();
        self.sync_bot_edit();
        self.rebuild_timeline();
        // Settings > İzinler lists the selected bot's grants: switching bots
        // while that pane is open re-fetches instead of showing the old
        // bot's rows under the new name.
        if self.settings_section == SettingsSection::Permissions {
            let force = self.tool_policies_bot.as_deref() != Some(bot_id);
            self.request_tool_policies_load(force);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_prefs() -> RunePrefs {
        RunePrefs {
            default_open_thinking: true,
            default_open_approval: true,
            avatar_gaze_enabled: false,
            chat_stick_bottom: false,
            send_shortcut_ctrl_enter: true,
            privacy_ack_version: crate::privacy::SHEET_VERSION,
        }
    }

    #[test]
    fn rune_prefs_json_roundtrip() {
        let raw = rune_prefs_value(
            &sample_prefs(),
            ThemePref::Dark,
            "http://127.0.0.1:9999",
            400.0,
            300.0,
            true,
        )
        .to_string();
        let parsed = parse_rune_prefs(&raw).expect("written body parses");
        assert_eq!(parsed.prefs, sample_prefs());
        assert_eq!(parsed.theme_pref, Some(ThemePref::Dark));
        assert_eq!(parsed.base_url.as_deref(), Some("http://127.0.0.1:9999"));
        assert_eq!(parsed.right_panel_width, Some(400.0));
        assert_eq!(parsed.sidebar_width, Some(300.0));
        assert_eq!(parsed.approval_mode_auto, Some(true));
    }

    #[test]
    fn privacy_ack_rides_the_prefs_round_trip_and_old_files_still_parse() {
        // The ack is written and read back: once per sheet version, and
        // only from a file this writer produced.
        let raw = rune_prefs_value(
            &RunePrefs {
                privacy_ack_version: crate::privacy::SHEET_VERSION,
                ..RunePrefs::default()
            },
            ThemePref::System,
            "",
            344.0,
            80.0,
            false,
        )
        .to_string();
        assert!(raw.contains("\"privacy_ack_version\":1"), "{raw}");
        let parsed = parse_rune_prefs(&raw).expect("ack body parses");
        assert_eq!(
            parsed.prefs.privacy_ack_version,
            crate::privacy::SHEET_VERSION
        );
        // A pre-field file (no key at all) parses to "never shown".
        let old = parse_rune_prefs(r#"{"version":1,"chat_stick_bottom":true}"#)
            .expect("pre-field body parses");
        assert_eq!(old.prefs.privacy_ack_version, 0);
        // A mistyped value keeps the default instead of inventing an ack.
        let mistyped = parse_rune_prefs(r#"{"privacy_ack_version":"evet"}"#)
            .expect("mistyped body parses");
        assert_eq!(mistyped.prefs.privacy_ack_version, 0);
    }

    #[test]
    fn opening_the_privacy_sheet_acks_it_once() {
        let mut s = AppState::new();
        assert!(s.privacy_ack_pending(), "a fresh install was shown nothing");
        s.open_privacy_sheet();
        assert!(s.privacy_sheet_open);
        assert!(!s.privacy_ack_pending(), "opening is the shown-once fact");
        s.close_privacy_sheet();
        assert!(!s.privacy_sheet_open);
        // Re-opening on demand does not disturb the ack.
        s.open_privacy_sheet();
        assert!(!s.privacy_ack_pending());
        assert_eq!(
            s.rune_prefs.privacy_ack_version,
            crate::privacy::SHEET_VERSION,
            "the ack names the sheet version that was shown"
        );
    }

    #[test]
    fn rune_prefs_file_roundtrip_via_temp_file() {
        let path =
            std::env::temp_dir().join(format!("kumo-rune-prefs-test-{}.json", std::process::id()));
        let body = rune_prefs_value(
            &RunePrefs::default(),
            ThemePref::Light,
            "http://localhost:8787",
            344.0,
            80.0,
            false,
        )
        .to_string();
        std::fs::write(&path, &body).expect("temp write");
        let raw = std::fs::read_to_string(&path).expect("temp read");
        let _ = std::fs::remove_file(&path);
        let parsed = parse_rune_prefs(&raw).expect("temp body parses");
        assert_eq!(parsed.prefs, RunePrefs::default());
        assert_eq!(parsed.theme_pref, Some(ThemePref::Light));
        assert_eq!(parsed.approval_mode_auto, Some(false));
    }

    #[test]
    fn rune_prefs_parse_keeps_defaults_on_garbage() {
        assert!(parse_rune_prefs("not json").is_none());
        assert!(parse_rune_prefs("[1,2]").is_none());
        // Empty object: switches take their defaults, options stay None.
        let parsed = parse_rune_prefs("{}").expect("object parses");
        assert_eq!(parsed.prefs, RunePrefs::default());
        assert_eq!(parsed.theme_pref, None);
        assert_eq!(parsed.base_url, None);
        assert_eq!(parsed.right_panel_width, None);
        // Mistyped values fall back per field, never panic.
        let parsed = parse_rune_prefs(
            "{\"default_open_thinking\":\"yes\",\"theme_pref\":\"neon\",\
             \"right_panel_width\":-5,\"base_url\":\"  \"}",
        )
        .expect("mistyped object still parses");
        assert!(!parsed.prefs.default_open_thinking);
        assert_eq!(parsed.theme_pref, None);
        assert_eq!(parsed.right_panel_width, None);
        assert_eq!(parsed.base_url, None);
    }

    #[test]
    fn rune_prefs_setters_update_snapshot() {
        let mut s = AppState::new();
        // Point persistence at a temp file first: ensure_* would
        // otherwise read (and setters would write) the real
        // cursor_dir/rune-prefs.json of the developer machine.
        let dir = std::env::temp_dir().join(format!("kumo-rune-prefs-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        s.rune_prefs_path = Some(dir.join("rune-prefs.json"));
        s.rune_prefs_loaded = true;
        s.persist_rune_prefs();
        assert!(s.rune_prefs_loaded);
        assert!(!s.persist_rune_prefs_if_changed(), "clean after load");
        s.set_chat_stick_bottom(false);
        assert!(!s.rune_prefs.chat_stick_bottom);
        assert!(
            !s.persist_rune_prefs_if_changed(),
            "setter already persisted"
        );
        // A drift that bypassed the setters (composer segment, panel
        // keyboard step) is caught by the poll safety net — but not
        // while a drag is in flight.
        s.approval_mode_auto = true;
        s.panel_resizing = true;
        assert!(!s.persist_rune_prefs_if_changed(), "drag defers the write");
        s.panel_resizing = false;
        assert!(s.persist_rune_prefs_if_changed(), "release writes once");
        assert!(!s.persist_rune_prefs_if_changed(), "snapshot now matches");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
