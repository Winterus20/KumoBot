//! App state and event-application methods for the Phase 1 vertical slice.
//!
//! Transport (HTTP/WS) lives in crates/kumo-client (client line). This module
//! owns the UI-side state those events land in: apply_* methods are the exact
//! seam the lead wires to kumo-client responses and EventEnvelope kinds
//! (TextDelta / ToolCallStart / ToolCallResult / TurnCompleted /
//! ApprovalRequested / ApprovalResolved). Send-side calls (send_message,
//! cancel_bot, decide_approval, clear_bot_chat) are marked TODO at each site
//! so integration never has to guess where the call belongs.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
// rune::time::Instant is std::time::Instant natively and a page-clock
// instant on wasm32 (rune WEB.md); the bench timing below must not panic
// on the web.
use rune::time::Instant;

use kumo_proto::{
    AcpPreset, ApprovalDecision, ApprovalRequest, ApprovalStatus, ArchivedBotSummary,
    AttachmentDto, BotAppearance, BotDeleteMode, BotProfile, BotRole, ComputerSessionDto,
    ComputerStopRequest, ComputerTakeoverAction, ComputerTakeoverRequest, CreateBotRequest,
    EventEnvelope, EventKind, HealthResponse, McpServerSummary, MessageDto, MessageRole, ModelRef,
    PluginLogEntry, PluginPermissions, PluginStatus, PluginSummary, ProviderAuthKind,
    ProviderCatalogEntry, ProviderConfig, ProviderInstallAction, ProviderInstallKind,
    ProviderInstallPhase, ProviderInstallResponse, ProviderInstallState, ProviderKind,
    ProviderLoginAction, ProviderLoginPhase, ProviderLoginResponse, ProviderLogoutResponse,
    ProviderModelInfo, ProviderSetupStep, ProviderTestResponse, ProviderUsageSummary, QuotaSummary,
    QuotaWindowSummary, TelemetrySummary, ToolPolicyDto, UiActionResponse, UiBadgeTone, UiBlock,
    UiFormField, UiModelPrefs, UiPanel, UpdateBotRequest, VaultKeyEntry, WireProtocol,
    APPEARANCE_IMAGE_MAX_CHARS,
};
use rune::{FileHandle, TextEdit};

use kumo_client::ComputerAuditEntry;

use crate::avatar::motion::AvatarState;
use tokio::sync::mpsc::UnboundedSender;

mod appearance;
mod bot_create;

pub(crate) use bot_create::bot_create_key;
mod bot_edit;
mod catalog;
mod chat;
mod computer;
mod core;
mod demo;
mod draft;
mod events;
mod header;
mod helpers;
mod models_cache;
mod palette;
mod rewind;
mod screens;
// `pub(crate)` so the timeline's focus view tests can name the window
// radius the production code uses (one constant, no drift by copy).
pub(crate) mod search;
#[cfg(test)]
mod tests;
mod tick;
mod types;

pub use header::{PickerRow, PickerStateKind};
pub use search::SEARCH_LIMIT;
#[cfg(test)]
pub use computer::COMPUTER_AUDIT_LIMIT;
pub use helpers::{
    avatar_done_pulse, day_label, fold_tr, human_model_label, human_model_name,
    model_capability_label, model_capability_suffix, model_context_label, model_context_suffix,
    model_price_label, model_price_suffix, model_row_meta, model_row_primary, model_search_matches,
    model_search_matches_folded, normalized_search_text, panel_form_key, pose_changed, time_label,
};
pub use types::{
    BotContextMenu, BotCreateState, BotEditState, ChatMsg, ChatSearch, ClientEvent, ComputerSessionOp,
    ConnectionStatus, DraftAttachStatus, DraftAttachment, DraftSource, FailedSend, HeaderEffort,
    HeaderModelGroup, HeaderRailEntry, LastTurnUsage, MsgSegment, PaletteAction, PaletteItem,
    PluginLogLevelFilter, ProviderInstallJobView, ProviderViewFilter, ProvidersStatusFilter,
    QueuedDraft, RailTab, RewindDialog, RewindPreviewState, SearchHit, SearchStatus, ThemePref,
    TimelineItem, ToolLine, UiCommand,
};
// Private helpers shared by the impl submodules (via their `super::*` glob).
use helpers::{
    collect_form_defaults, demo_bot, demo_panel, dto_to_msg, now_hhmm, now_stamp, thought_summary,
};

/// Locally persisted Rune behaviour/display prefs (native:
/// cursor_dir/rune-prefs.json next to the avatar-motion pref; wasm
/// keeps them in-session). Wave-2B binds the timeline/tick/composer
/// readers to these fields; this wave owns the fields + persistence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunePrefs {
    pub default_open_thinking: bool,    // default false
    pub default_open_approval: bool,    // default false
    pub avatar_gaze_enabled: bool,      // default true
    pub chat_stick_bottom: bool,        // default true
    pub send_shortcut_ctrl_enter: bool, // default false (Enter sends)
    /// Which version of the computer privacy sheet the user has already
    /// been shown once (`privacy::SHEET_VERSION`). 0 = never shown, so
    /// every prefs file written before this field existed parses and
    /// still counts as "not shown yet". This is a device-local UI fact,
    /// not a contract: no proto type carries it.
    pub privacy_ack_version: u8, // default 0
}

impl Default for RunePrefs {
    fn default() -> Self {
        Self {
            default_open_thinking: false,
            default_open_approval: false,
            avatar_gaze_enabled: true,
            chat_stick_bottom: true,
            send_shortcut_ctrl_enter: false,
            privacy_ack_version: 0,
        }
    }
}

/// Settings screen left-nav section (default Appearance). Every
/// section renders as an inline pane — Providers embeds the
/// providers body inside the Settings pane rather than pushing a
/// full-screen providers screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    Appearance,
    Shortcuts,
    Providers,
    Bot,
    Computer,
    Connection,
    Mcp,
    Vault,
    Permissions,
    Archive,
}

impl SettingsSection {
    pub const ALL: [SettingsSection; 10] = [
        SettingsSection::Appearance,
        SettingsSection::Shortcuts,
        SettingsSection::Providers,
        SettingsSection::Bot,
        SettingsSection::Computer,
        SettingsSection::Connection,
        SettingsSection::Mcp,
        SettingsSection::Vault,
        SettingsSection::Permissions,
        SettingsSection::Archive,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Görünüm",
            Self::Shortcuts => "Kısayollar",
            Self::Providers => "Sağlayıcılar",
            Self::Bot => "Bot",
            Self::Computer => "Bilgisayar",
            Self::Connection => "Bağlantı",
            Self::Mcp => "MCP",
            Self::Vault => "Vault",
            Self::Permissions => "İzinler",
            Self::Archive => "Arşiv",
        }
    }

    /// Stable ASCII key for element keys (`settings-nav-<key>`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Appearance => "gorunum",
            Self::Shortcuts => "kisayollar",
            Self::Providers => "saglayicilar",
            Self::Bot => "bot",
            Self::Computer => "bilgisayar",
            Self::Connection => "baglanti",
            Self::Mcp => "mcp",
            Self::Vault => "vault",
            Self::Permissions => "izinler",
            Self::Archive => "arsiv",
        }
    }
}

/// Last-persisted rune-prefs snapshot, in file order:
/// (prefs, theme_pref, base_url, right_panel_width, sidebar_width,
/// approval_mode_auto). The poll tick rewrites the file only when
/// the live snapshot differs (and no panel drag is in flight), so
/// drag-end / keyboard-step / composer-toggle writes land once.
type RunePrefsSnapshot = (RunePrefs, ThemePref, String, f32, f32, bool);

pub struct AppState {
    pub bots: Vec<BotProfile>,
    pub selected_bot: Option<String>,
    pub search_edit: TextEdit,
    pub search_query: String,
    pub messages: Vec<ChatMsg>,
    pub approvals: Vec<ApprovalRequest>,
    pub timeline: Vec<TimelineItem>,
    pub timeline_version: u64,
    pub connection: ConnectionStatus,
    /// "HH:MM" of the last envelope applied in apply_envelope (refresh /
    /// resync staleness hint for the header; None until the first event).
    pub last_sync_hhmm: Option<String>,
    pub tab: RailTab,
    pub draft: TextEdit,
    pub queue: Vec<QueuedDraft>,
    pub failed_sends: Vec<FailedSend>,
    pub draft_attachments: Vec<DraftAttachment>,
    /// Per-bot parked composer drafts: switching bots stashes the
    /// outgoing bot's text + attachments here and restores the incoming
    /// bot's (select_bot). Each bot owns its conversation, draft
    /// included — unsent text never lands in another bot's chat.
    pub parked_drafts: HashMap<String, TextEdit>,
    pub parked_attachments: HashMap<String, Vec<DraftAttachment>>,
    /// Per-bot last-message preview + time cache, rebuilt in tick when
    /// the message fingerprint changes: rail rows read it per rebuild
    /// instead of rescanning the whole timeline per bot per frame.
    pub preview_cache: HashMap<String, (String, String)>,
    pub preview_stamp: (usize, String, usize),
    pub busy_bot: Option<String>,
    pub busy_turn: Option<String>,
    /// Busy-turn stamp keyed by bot: `(bot_id, turn_id, poll-clock
    /// seconds)` (`last_poll_secs` basis, wasm-safe — never `Instant`)
    /// when that bot's current turn started. `turn_id` is None between
    /// send/drain and the first envelope that names the turn; a later
    /// `TurnStarted`/delta for the same bot adopts that turn into the
    /// stamp without moving the start second. Stamped on send /
    /// `TurnStarted` / queue drain, cleared on complete/cancel/error —
    /// each path only ever touches the stamp its own bot (and, once
    /// bound, its own turn) owns: a second bot, or a second turn on the
    /// same bot, restamps for itself, and one bot's (or turn's)
    /// completion never feeds or clears another's clock. Drives the
    /// presence row's elapsed label and the `worked_secs` fed into
    /// turn completion.
    pub busy_since: Option<(String, Option<String>, f64)>,
    pub approval_mode_auto: bool,
    pub worked_open: HashSet<String>,
    /// Thinking blocks the user closed by hand while their turn was
    /// still streaming (live-open would otherwise reopen them every
    /// frame). Tri-state with `worked_open`: closed > open > live.
    pub worked_closed: HashSet<String>,
    pub approval_details_open: HashSet<String>,
    pub clear_confirm_bot: Option<String>,
    /// Bot-row context menu (right-click on a bot row): bot + window-space
    /// anchor point. None when closed; picking the item sets
    /// `clear_confirm_bot` for that bot and closes the menu.
    pub bot_context_menu: Option<BotContextMenu>,
    pub palette_open: bool,
    pub palette_edit: TextEdit,
    pub palette_query: String,
    pub palette_selected: usize,
    /// In-chat search card + narrowed focus view (state/search.rs): the
    /// query buffer, the result rows, the keyboard cursor and the focused
    /// hit. Ctrl+F opens it; Enter on a row narrows the conversation.
    pub chat_search: ChatSearch,
    /// Open "Buraya geri dön" confirmation dialog for one user message
    /// (state/rewind.rs); None when closed.
    pub rewind_dialog: Option<RewindDialog>,
    /// Outcome line of the last successful rewind ("{n} mesaj silindi."),
    /// shown as a dismissible strip at the top of the chat column.
    pub rewind_notice: Option<String>,
    /// Id of the message whose copy button last ran: its action row swaps
    /// to the check glyph + "Kopyalandı" note while it is the last copied.
    pub copied_msg: Option<String>,
    /// Set when a landed rewind put its prompt back into the composer;
    /// poll/event handlers carry no Tx, so the root view mounts a one-shot
    /// hand-off node whose on_mount asks the runtime to focus the composer.
    pub focus_composer_pending: bool,
    /// Header model pill menu: provider-grouped live model picker for the
    /// selected bot (toggle_header_model_menu / select_header_model).
    /// Search mirrors palette_edit: on_change copies into the query.
    pub header_model_menu_open: bool,
    /// Keyboard cursor (flat row index) in the header model menu;
    /// mirrors palette_selected. Reset on open/search change.
    pub header_model_selected: usize,
    /// Which rail row the header model menu shows: None resolves to the bot's
    /// own provider (or the first row), a value is the provider entry id,
    /// "#pinned" or "" (all search results).
    pub header_rail_focus: Option<String>,
    /// (entry_id, model_id) whose reasoning levels are being probed after a
    /// pick: ACP lists only carry levels for the probed model, so a fresh
    /// pick asks the daemon for its own before the menu may close.
    pub header_model_effort_probe: Option<(String, String)>,
    /// Whether the targeted probe load was actually sent for the pending
    /// pick (an in-flight prefetch landing first forces the retry).
    pub header_model_effort_probe_sent: bool,
    /// Epoch ms when the pending probe was created (poll timeout guard).
    pub header_model_effort_probe_since_ms: u64,
    /// Most-recent header/panel model picks, (entry_id, model_id),
    /// newest first (max 5): shortcut section in the header menu.
    pub header_recents: Vec<(String, String)>,
    /// User-pinned models (providers screen pin button), shown as a
    /// shortcut section above recents in the header menu.
    pub header_pinned_models: Vec<(String, String)>,
    /// "{entry_id}:{model_id}" -> last explicitly picked effort;
    /// reused on later visits to that model instead of its default.
    pub header_effort_memory: HashMap<String, String>,
    /// Manually added model ids per catalog entry (providers screen).
    pub header_custom_models: HashMap<String, Vec<String>>,
    header_prefs_path: Option<PathBuf>,
    pub header_model_edit: TextEdit,
    pub header_model_query: String,
    /// Debounced search text: typed into the menu search field, it
    /// becomes the applied query only after ~200 ms of poll time with no
    /// further keystroke (header_effective_model_query in state/header.rs).
    pub header_model_pending_query: Option<String>,
    /// Poll-clock seconds (`last_poll_secs` basis) when the pending
    /// query was last written by the search field's on_change.
    pub header_model_pending_since_poll: f64,
    /// Cached header-model projection (groups, rail, counts, flat rows,
    /// pinned set) built once per content change instead of per call.
    /// RefCell because the view path borrows `&AppState`: one projection
    /// serves the whole frame. Keyed by a content stamp (HeaderProjectionKey).
    pub header_projection:
        std::cell::RefCell<Option<(u64, std::sync::Arc<header::HeaderProjection>)>>,
    /// Version of the cached projection (timeline_version pattern),
    /// bumped on every rebuild and mirrored here by mutating header calls.
    pub header_projection_version: u64,
    /// Per-provider-entry allowlist of model ids shown in the header
    /// model menu. No record for an entry means all its live models
    /// show. Persisted to header-menu-models.json (native only).
    pub header_visible_models: HashMap<String, HashSet<String>>,
    header_models_path: Option<PathBuf>,
    header_models_prefs_loaded: bool,
    /// Server prefs sync (GET/PUT /api/ui/model-prefs): the load is
    /// requested once after the local files land; saves are gated on
    /// `header_prefs_server_loaded` (load returned) so an early toggle
    /// cannot clobber the server with a not-yet-synced local set.
    header_prefs_server_requested: bool,
    pub header_prefs_server_loaded: bool,
    pub right_panel_open: bool,
    pub right_panel_tab: usize,
    pub panel_activity_expanded: bool,
    /// Side-slot width of the chat right panel (pt), as the user left it with
    /// the panel's left-edge grip (`chat::right_panel`). Kept unclamped here:
    /// `chat::panel_width` clamps it to the drag limits and to the room the
    /// chat column can spare at the current window size. Persisted to
    /// rune-prefs.json when the drag ends (poll snapshot check).
    pub right_panel_width: f32,
    /// True while the panel grip is held: the chat row drops its layout spring
    /// for the duration, otherwise every frame of the drag would be sprung and
    /// the panel would trail the pointer instead of following it.
    pub panel_resizing: bool,
    /// Left rail width (pt) as left by the rail's right-edge grip
    /// (`rail::resize_handle`): 80 collapsed (avatar stack), at/above
    /// the 260pt threshold expanded at the exact dragged width
    /// (selected-bot card + bot rows + search field). While a drag is in
    /// flight the stored value passes through 80..480 raw; the drawn width
    /// is always snapped (below 260 draws the 80pt collapsed rail), so the
    /// in-between band never stretches on screen. Kept unclamped here;
    /// `rail::sidebar_width` clamps and snaps every frame and
    /// `rail::snap_sidebar_width` snaps on release. Persisted to
    /// rune-prefs.json when the drag ends (poll snapshot check),
    /// like the right panel width.
    pub sidebar_width: f32,
    /// True while the rail grip is held: the root row drops its layout
    /// spring for the duration so the rail follows the pointer.
    pub sidebar_resizing: bool,
    /// Narrow-mode bot drawer (overlay replacing the inline bot list under
    /// 600pt): opened from the header bot pill, closed by scrim tap, the
    /// drawer close button, or a bot selection. Wide layouts never read it.
    pub bot_drawer_open: bool,
    pub seq: u32,
    pub bench_note: Option<String>,
    pub cmd_tx: Option<UnboundedSender<UiCommand>>,
    pub inbox_rx: Option<std::sync::mpsc::Receiver<ClientEvent>>,
    pub client_started: bool,
    pub live_avatars: HashMap<String, crate::avatar::live::LiveAvatar>,
    pub live_poses: HashMap<String, crate::avatar::motion::Pose>,
    /// Last pointer position in window points, fed by the root
    /// on_pointer_move_local handler in main::view; None while the pointer
    /// is outside the window (root on_hover_change(false) clears it).
    pub pointer_window: Option<(f32, f32)>,
    /// Last laid-out avatar slot box (left, top, width, height) in window
    /// points per bot, fed by avatar_slot_pose's on_pointer_move_local.
    pub avatar_boxes: HashMap<String, (f32, f32, f32, f32)>,
    /// Bot whose avatar slot the pointer currently hovers (fed by
    /// avatar_slot_pose's on_pointer_move_local alongside the box);
    /// cleared by tick_live_avatars once the pointer leaves the slot
    /// box expanded by 2x its size, or leaves the window.
    pub avatar_hover_bot: Option<String>,
    /// OS reduced-motion preference as last seen by view
    /// (`Cx::is_reduced_motion`); synced from the view note each poll tick.
    pub reduced_motion_system: bool,
    /// Bot id -> poll-seconds until which the bot shows Done (4 s pulse
    /// after a Thinking/Working -> Idle transition).
    pub avatar_done_until: HashMap<String, f64>,
    /// Bot id -> poll-seconds until which the bot shows Blocked (6 s after
    /// a denied approval decision).
    pub avatar_blocked_until: HashMap<String, f64>,
    /// Bot id -> last tick-computed avatar state (Done pulse edge detect).
    pub avatar_last_state: HashMap<String, AvatarState>,
    /// Bot id -> poll-seconds of the last selection (avatar pop stamp).
    pub avatar_pop_at: HashMap<String, f64>,
    /// Editor preview state override (WP-D); reset to None whenever the
    /// appearance draft re-seeds for another bot.
    pub appearance_preview_state: Option<AvatarState>,
    pub last_poll_secs: f64,
    // Usage screen (task-25): last telemetry summary from kumod, refresh
    // in flight, and the last refresh error (kept separate from the global
    // connection status so a failed refresh never fakes a disconnect).
    pub usage: Option<TelemetrySummary>,
    pub usage_loading: bool,
    pub usage_error: Option<String>,
    // SDUI panels (task-28): daemon panels via list_ui_panels, actions via
    // dispatch_ui_action; form edits keyed by panel_form_key.
    pub panels: Vec<UiPanel>,
    pub selected_panel: Option<String>,
    pub panels_loading: bool,
    pub panels_busy: bool,
    pub panel_error: Option<String>,
    pub panel_notice: Option<String>,
    pub panels_version: u64,
    pub form_edits: HashMap<String, TextEdit>,
    // Plugins screen (task-27): list via kumo-client list_plugins,
    // approve/reload via approve_plugin/reload_plugin, logs via WS
    // EventKind::PluginLog (capped in apply_plugin_log).
    pub plugins: Vec<PluginSummary>,
    pub plugins_loading: bool,
    pub plugins_requested: bool,
    pub plugins_error: Option<String>,
    pub plugin_search_edit: TextEdit,
    pub plugin_search_query: String,
    pub plugin_action_busy: Option<String>,
    pub plugin_logs: Vec<PluginLogEntry>,
    pub plugin_log_filter_edit: TextEdit,
    pub plugin_log_filter_query: String,
    pub plugin_log_level: PluginLogLevelFilter,
    pub plugin_log_plugin: Option<String>,
    // Appearance editor (task-27): draft mirrors the selected bot's
    // BotAppearance; sync_appearance_draft re-seeds it on bot change.
    pub appearance_bot_id: Option<String>,
    pub appearance_body_id: String,
    pub appearance_hue: Option<u16>,
    pub appearance_mood: Option<String>,
    pub appearance_image_edit: TextEdit,
    pub appearance_custom_edit: TextEdit,
    /// Decoded photo avatars by bot id (WP-F); filled by sync_photo_cache
    /// on the poll thread, read immutably by slot rendering.
    pub photo_cache: Option<rune::ImageCache>,
    pub photo_images: HashMap<String, (usize, rune::Image)>,
    /// Decoded thumbnails for image attachments, keyed by attachment id
    /// (the upload id that becomes `AttachmentDto::id`); filled at send
    /// time from the draft source bytes. Misses (server-loaded history,
    /// undecodable files) fall back to the name+size label in the row.
    pub attachment_thumbs: HashMap<String, rune::Image>,
    pub appearance_saving: bool,
    pub appearance_error: Option<String>,
    pub appearance_saved_note: Option<String>,
    // Settings screen (task-26, D16): theme_pref and the rune_prefs
    // behaviour switches persist natively to cursor_dir/rune-prefs.json
    // (loaded once by ensure_rune_prefs_loaded in poll, the
    // avatar-motion pattern; wasm keeps them in-session).
    // avatar_motion_enabled below persists the same way.
    // Daemon/MCP/Vault data lands via the ClientEvent settings variants.
    pub theme_pref: ThemePref,
    pub rune_prefs: RunePrefs,
    pub rune_prefs_loaded: bool,
    rune_prefs_path: Option<PathBuf>,
    rune_prefs_saved: Option<RunePrefsSnapshot>,
    /// Computer privacy/egress sheet (privacy.rs), opened from the chat
    /// header pill and shown once per `privacy::SHEET_VERSION`; the ack
    /// itself rides `RunePrefs::privacy_ack_version` in rune-prefs.json.
    pub privacy_sheet_open: bool,
    /// Left-nav section of the Settings screen (default Görünüm).
    pub settings_section: SettingsSection,
    /// Narrow (<600pt) nav drawer: the section list collapses behind
    /// the header "Bölümler" toggle instead of the wide side column.
    pub settings_nav_open: bool,
    /// Settings search buffer + landed query (same edit/on_change
    /// pattern as the bot search; Escape is not bound here).
    pub settings_search_edit: TextEdit,
    pub settings_search_query: String,
    /// Avatar motion on/off (Settings > Appearance). Default on; persisted
    /// natively to cursor_dir/avatar-motion-prefs.json (the header-prefs
    /// pattern; wasm keeps it in-session), so `false` survives restarts.
    pub avatar_motion_enabled: bool,
    avatar_motion_path: Option<PathBuf>,
    avatar_motion_loaded: bool,
    pub settings_requested: bool,
    pub daemon_base_url_edit: TextEdit,
    pub daemon_base_url: String,
    pub daemon_health: Option<HealthResponse>,
    pub daemon_health_error: Option<String>,
    pub daemon_error: Option<String>,
    pub daemon_cursor: i64,
    pub daemon_loading: bool,
    pub mcp_servers: Vec<McpServerSummary>,
    pub mcp_error: Option<String>,
    pub mcp_loading: bool,
    pub mcp_expanded: HashSet<String>,
    pub vault_name_edit: TextEdit,
    /// Vault list name-search buffer + landed query (filters
    /// vault_keys by key name / provider hint in settings/vault.rs).
    pub vault_query_edit: TextEdit,
    pub vault_query: String,
    pub vault_secret_edit: TextEdit,
    pub vault_secret_visible: bool,
    pub vault_keys: Vec<VaultKeyEntry>,
    pub vault_error: Option<String>,
    pub vault_saved_note: Option<String>,
    pub vault_saving: bool,
    pub vault_loading: bool,
    /// The Vault list has landed at least once this run. `vault_keys`
    /// being empty is not the same fact as "no key exists": a surface
    /// that has never asked (the bot panel's decision block before its
    /// first open) must not claim a key is missing, so it reads this
    /// flag before it says anything.
    pub vault_keys_loaded: bool,
    pub vault_delete_confirm: Option<String>,
    /// Settings > İzinler: durable `allow always` grants of the bot the
    /// list belongs to (`tool_policies_bot` is the bot the rows were
    /// fetched for, so a stale response for another bot never lands).
    pub tool_policies: Vec<ToolPolicyDto>,
    pub tool_policies_bot: Option<String>,
    pub tool_policies_loading: bool,
    pub tool_policies_error: Option<String>,
    /// Transient success/info line of the last revoke ("İzin geri alındı."
    /// / "İzin zaten kaldırılmış.").
    pub tool_policies_note: Option<String>,
    /// Row key of the revoke request in flight (single-flight like the
    /// vault delete confirm so double presses cannot duplicate the call).
    pub tool_policies_revoking: Option<String>,
    /// Rail id whose provider vault-key delete awaits confirmation
    /// (two-step pattern from the Settings vault list).
    pub provider_vault_delete_confirm: Option<String>,
    // Providers screen (task-24, plan 11 D16 first Phase-3 screen):
    // catalog from kumo-client list_providers; per-rail busy/error/result
    // maps keyed by catalog entry id (rail_id). Code/token inputs are
    // single-target (one card's input open at a time) so render(&AppState)
    // can borrow the TextEdit directly.
    pub providers: Vec<ProviderCatalogEntry>,
    pub providers_loading: bool,
    pub providers_loaded: bool,
    pub providers_error: Option<String>,
    /// Providers-screen search buffer + landed query (same edit/on_change
    /// pattern as the per-card model search; Escape clears).
    pub providers_query_edit: TextEdit,
    pub providers_query: String,
    /// Rail status chips (Tümü/Hazır/Adım bekliyor).
    pub providers_status_filter: ProvidersStatusFilter,
    /// Selected rail entry id; None until the user picks one, so the
    /// render-time default rule (in-progress first, else first ready)
    /// keeps applying across catalog refreshes.
    pub providers_selected: Option<String>,
    /// Install jobs whose live output tail is unfolded (default folded).
    pub providers_install_output_open: HashSet<String>,
    /// Rail whose sign-out awaits the two-step confirmation row.
    pub provider_logout_confirm: Option<String>,
    /// Rail whose CLI removal awaits the two-step confirmation block
    /// (providers screen, same arm/confirm pattern as sign-out).
    pub provider_uninstall_confirm: Option<String>,
    /// Last reported per-turn token usage per bot (fed by
    /// TurnCompleted.usage in state/events.rs): bots with no reported
    /// turn have no entry, and the composer token chip stays hidden.
    pub last_turn_usage: HashMap<String, LastTurnUsage>,
    pub provider_busy: HashMap<String, &'static str>,
    pub provider_errors: HashMap<String, String>,
    pub provider_test_results: HashMap<String, ProviderTestResponse>,
    pub provider_login_sessions: HashMap<String, ProviderLoginResponse>,
    /// Last login user-code copied to the clipboard (its copy button
    /// shows the check state while the same code is on screen).
    pub copied_login_code: Option<String>,
    /// Last sign-out outcome per rail (rendered under the Ready card's
    /// action row until the next provider action clears it).
    pub provider_logout_results: HashMap<String, ProviderLogoutResponse>,
    /// In-flight background CLI installs per rail: created at request
    /// time (session still empty), filled by progress events from the
    /// worker's install-status poll, cleared on the terminal result.
    pub provider_install_jobs: HashMap<String, ProviderInstallJobView>,
    /// Last auto-poll stamp (poll seconds) per pending login session;
    /// the poll tick re-requests Status when a session is ~4 s stale.
    pub provider_login_poll_at: HashMap<String, f64>,
    pub provider_install_results: HashMap<String, ProviderInstallResponse>,
    pub provider_models: HashMap<String, Vec<ProviderModelInfo>>,
    /// When each cached list was fetched (epoch ms): the prefetch refreshes
    /// only the lists that are missing or older than the cache TTL.
    pub provider_models_fetched_ms: HashMap<String, u64>,
    /// On-disk model-list cache (native only); None on wasm and until the
    /// first poll arms it.
    model_cache_path: Option<PathBuf>,
    model_cache_loaded: bool,
    model_cache_last_write_ms: u64,
    model_cache_dirty: bool,
    pub provider_models_open: HashSet<String>,
    pub provider_code_edit: TextEdit,
    pub provider_code_target: Option<String>,
    pub provider_token_edit: TextEdit,
    pub provider_token_target: Option<String>,
    /// Reveal toggles for the masked provider token / OAuth code inputs
    /// (same pattern as vault_secret_visible in Settings).
    pub provider_token_visible: bool,
    /// Session test outcomes per rail: (ok, "HH:MM" label).
    pub provider_test_status: HashMap<String, (bool, String)>,
    /// Models added by the latest reload per rail (diff badge).
    pub provider_new_model_counts: HashMap<String, usize>,
    /// Manual-model input on provider cards (single-target pattern like the token input).
    pub manual_model_edit: TextEdit,
    pub manual_model_target: Option<String>,
    pub provider_code_visible: bool,
    /// Per-card model search query (Providers screen; cleared on close).
    pub provider_model_query: HashMap<String, String>,
    /// Per-card TextInput buffers backing provider_model_query.
    pub provider_model_edits: HashMap<String, TextEdit>,
    /// Per-card capability chip: None = all, else "vision"/"tools"/"reasoning".
    pub provider_capability_filter: HashMap<String, Option<String>>,
    /// Per-card visibility chip over the recorded allowlist.
    pub provider_view_filter: HashMap<String, ProviderViewFilter>,
    /// Models the latest reload added per rail (id set for row badges).
    pub provider_new_model_ids: HashMap<String, HashSet<String>>,
    /// Single-shot undo snapshots of bulk select/hide, one per card:
    /// entry id -> the card's record before the action (None =
    /// implicit all-visible). Per-card so bulk work on one provider
    /// never clobbers another card's undo strip.
    pub bulk_restore: HashMap<String, Option<HashSet<String>>>,
    // Bot editor autosave (right panel): draft seeded by sync_bot_edit on
    // bot change; archived list for the Settings archive section is loaded
    // once via ensure_settings_loaded (archived_requested guard).
    pub bot_edit: BotEditState,
    /// "Yeni Bot" create-form draft (bot list header button opens it;
    /// the form replaces the chat pane while open).
    pub bot_create: BotCreateState,
    pub archived_bots: Vec<ArchivedBotSummary>,
    pub archived_requested: bool,
    pub bot_delete_inflight: bool,
    pub archived_delete_confirm: Option<String>,
    pub archived_error: Option<String>,
    // Computer session (Faz C, state/computer.rs): the latest proto
    // snapshot per bot (GET poll + ComputerSessionChanged envelopes),
    // the decoded live frame per bot (RAM only, never persisted), its
    // (seq, age_ms, width, height) meta, and the poll bookkeeping the
    // tick gates on. A frame older than the 10 s contract window or a
    // session that stops showing frames drops the image here, so the
    // card can never draw a picture the server no longer backs.
    pub computer_sessions: HashMap<String, ComputerSessionDto>,
    pub computer_loading: HashSet<String>,
    pub computer_stopping: HashSet<String>,
    pub computer_action_error: HashMap<String, String>,
    pub computer_pending_takeover: HashMap<String, ComputerTakeoverAction>,
    pub computer_frames: HashMap<String, rune::Image>,
    pub computer_frame_meta: HashMap<String, (u64, u64, u32, u32)>,
    pub computer_frame_errors: HashMap<String, u32>,
    /// Last 204 frame reason per bot (raw server token, mapped to
    /// Turkish at render from `computer_labels`), so an endless
    /// Waiting row can say why no frame arrives.
    pub computer_driver_reason: HashMap<String, String>,
    pub computer_frame_poll_stopped: HashSet<String>,
    pub computer_last_session_poll: HashMap<String, f64>,
    pub computer_last_frame_poll: HashMap<String, f64>,
    /// Bots with a frame poll in flight (single-flight, the session
    /// poll's `computer_loading` pattern): no new poll is produced
    /// until the answer lands, so a slow server cannot build an
    /// unbounded command tail at 2 polls a second.
    pub computer_frame_in_flight: HashSet<String>,
    /// Bot panel > Bilgisayar > Denetim kaydı: the newest durable
    /// computer-action decisions of the bot the list belongs to
    /// (`computer_audit_bot`, so an answer for another bot never lands).
    /// Reloaded by the poll tick while the Bot tab is open and by the
    /// list's own Yenile button.
    pub computer_audit: Vec<ComputerAuditEntry>,
    pub computer_audit_bot: Option<String>,
    pub computer_audit_loading: bool,
    pub computer_audit_error: Option<String>,
    pub computer_audit_last_poll: f64,
    computer_image_cache: Option<rune::ImageCache>,
}

fn clear_edit(e: &mut TextEdit) {
    e.text.clear();
    e.anchor = 0;
    e.focus = 0;
}

/// Stable row key of one listed grant: `(tool, pattern)`. The unit
/// separator keeps a tool name and a matcher containing `|` apart; a NULL
/// pattern (grant covers every candidate) maps to the empty tail.
pub fn tool_policy_key(tool: &str, pattern: Option<&str>) -> String {
    format!("{tool}\u{1f}{}", pattern.unwrap_or(""))
}

fn edit_with(text: &str) -> TextEdit {
    let mut e = TextEdit::default();
    e.text = text.to_string();
    e.anchor = e.text.len();
    e.focus = e.text.len();
    e
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
