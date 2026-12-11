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
    AcpPreset, ApprovalDecision, ApprovalRequest, ApprovalStatus, ArchivedBotSummary, AttachmentDto,
    BotAppearance, BotDeleteMode, BotProfile, BotRole,
    EventEnvelope, EventKind, HealthResponse, McpServerSummary, MessageDto, MessageRole, PluginLogEntry, PluginPermissions,
    PluginStatus, PluginSummary, ProviderConfig, ProviderKind, UiActionResponse, UiBadgeTone, UiBlock,
    ProviderUsageSummary, QuotaSummary, QuotaWindowSummary, TelemetrySummary, UiFormField,
    UpdateBotRequest, UiPanel, VaultKeyEntry, ProviderCatalogEntry, ProviderInstallAction,
    ProviderInstallResponse, ProviderLoginAction, ProviderLoginPhase, ProviderLoginResponse,
    ProviderModelInfo, ProviderTestResponse, WireProtocol, APPEARANCE_IMAGE_MAX_CHARS,
};
use rune::{FileHandle, TextEdit};

use crate::avatar::motion::AvatarState;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Connecting,
    Live,
    Offline,
}

impl ConnectionStatus {
    pub fn label(self) -> &'static str {
        match self {
            ConnectionStatus::Connecting => "Bağlanıyor…",
            ConnectionStatus::Live => "Bağlı",
            ConnectionStatus::Offline => "Bağlantı koptu, yeniden deneniyor…",
        }
    }
}

/// Appearance preference (SettingsView parity: system/dark/light). The
/// resolved light/dark choice is applied in main.rs view over
/// cx.system_dark(); the preference itself is session-local (no
/// persistence seam exists in the Rune slice yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

impl ThemePref {
    pub fn label(self) -> &'static str {
        match self {
            ThemePref::System => "Sistem",
            ThemePref::Light => "Açık",
            ThemePref::Dark => "Koyu",
        }
    }

    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            ThemePref::System => system_dark,
            ThemePref::Light => false,
            ThemePref::Dark => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailTab {
    Chat,
    Providers,
    Usage,
    Approvals,
    Plugins,
    Panels,
    Settings,
}

impl RailTab {
    pub const ALL: [RailTab; 7] = [
        RailTab::Chat,
        RailTab::Providers,
        RailTab::Usage,
        RailTab::Approvals,
        RailTab::Plugins,
        RailTab::Panels,
        RailTab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RailTab::Chat => "Sohbet",
            RailTab::Providers => "Sağlayıcılar",
            RailTab::Usage => "Kullanım",
            RailTab::Approvals => "Onaylar",
            RailTab::Plugins => "Eklentiler",
            RailTab::Panels => "Paneller",
            RailTab::Settings => "Ayarlar",
        }
    }

}

#[derive(Debug, Clone)]
pub struct ToolLine {
    pub name: String,
    pub target: String,
    pub output: String,
    pub is_error: bool,
    pub done: bool,
}

#[derive(Debug, Clone)]
pub struct ChatMsg {
    pub id: String,
    pub bot_id: String,
    pub role: MessageRole,
    pub text: String,
    pub streaming: bool,
    pub turn_id: Option<String>,
    pub tools: Vec<ToolLine>,
    pub worked_secs: Option<u32>,
    pub summary: Option<String>,
    pub attachments: Vec<AttachmentDto>,
    pub created_at: String,
    /// Some(error) when an optimistic send failed at the worker (HTTP
    /// error, e.g. daemon unreachable): the row renders an error chip and
    /// the retry payload lives in AppState::failed_sends.
    pub send_error: Option<String>,
}

/// Where a draft attachment's bytes come from: a platform file handle
/// (picker/drag-drop/native clipboard paths) or raw bytes (pasted image).
/// Retained with the chip so a failed upload can be retried.
#[derive(Clone)]
pub enum DraftSource {
    Handle(FileHandle),
    Bytes(Vec<u8>),
}

/// Upload lifecycle of one composer chip.
#[derive(Debug, Clone, PartialEq)]
pub enum DraftAttachStatus {
    Uploading,
    Ready,
    Failed(String),
}

/// One file riding on the composer draft, uploaded eagerly on attach.
#[derive(Clone)]
pub struct DraftAttachment {
    pub local_id: String,
    pub filename: String,
    pub size_bytes: Option<u64>,
    pub content_type: Option<String>,
    pub status: DraftAttachStatus,
    pub upload_id: Option<String>,
    pub source: DraftSource,
}

/// A queued (busy-bot) draft: text plus its already-uploaded attachments.
#[derive(Clone)]
pub struct QueuedDraft {
    pub text: String,
    pub attachments: Vec<DraftAttachment>,
}

/// A send the worker could not deliver (SendMessage HTTP error). Keeps the
/// retry payload (bot + content + attachment ids) plus the optimistic
/// local row it belongs to, mirroring retry_draft_attachment's retention.
#[derive(Debug, Clone)]
pub struct FailedSend {
    pub bot_id: String,
    pub content: String,
    pub attachment_ids: Vec<String>,
    pub error: String,
    pub message_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum TimelineItem {
    Day(String),
    User(usize),
    Assistant(usize),
    Worked(usize),
    Approval(usize),
}

impl TimelineItem {
    pub fn key(&self, s: &AppState) -> String {
        match self {
            TimelineItem::Day(d) => format!("day:{d}"),
            TimelineItem::User(i) => format!("msg:{}", s.messages[*i].id),
            TimelineItem::Assistant(i) => format!("msg:{}", s.messages[*i].id),
            TimelineItem::Worked(i) => format!("worked:{}", s.messages[*i].id),
            TimelineItem::Approval(i) => format!("approval:{}", s.approvals[*i].id),
        }
    }
}

#[derive(Debug, Clone)]
pub enum PaletteAction {
    SwitchBot(String),
    NewChat,
    ToggleRightPanel,
    OpenBotPanel,
    Reconnect,
    ClearChat(String),
    GoTab(RailTab),
    SelectModel(String, String),
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub label: String,
    pub hint: String,
    pub action: PaletteAction,
}

/// Plugin-log level filter (kumo-proto PluginLogEntry.level is a free
/// string; matching is lowercase substring: err -> Error, warn -> Warn,
/// info -> Info, anything else only shows under All).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PluginLogLevelFilter {
    #[default]
    All,
    Info,
    Warn,
    Error,
}

impl PluginLogLevelFilter {
    pub const ALL: [PluginLogLevelFilter; 4] = [
        PluginLogLevelFilter::All,
        PluginLogLevelFilter::Info,
        PluginLogLevelFilter::Warn,
        PluginLogLevelFilter::Error,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PluginLogLevelFilter::All => "Tümü",
            PluginLogLevelFilter::Info => "Info",
            PluginLogLevelFilter::Warn => "Warn",
            PluginLogLevelFilter::Error => "Error",
        }
    }

    pub fn matches(self, level: &str) -> bool {
        let l = level.to_lowercase();
        match self {
            PluginLogLevelFilter::All => true,
            PluginLogLevelFilter::Info => l.contains("info"),
            PluginLogLevelFilter::Warn => l.contains("warn"),
            PluginLogLevelFilter::Error => l.contains("err"),
        }
    }
}

/// Commands UI -> worker thread (executed against kumo-client in main.rs).
/// No `Debug`: `FileHandle` (upload sources) does not implement it.
#[derive(Clone)]
pub enum UiCommand {
    SendMessage { bot_id: String, content: String, attachment_ids: Vec<String> },
    UploadDraftFile { local_id: String, filename: String, content_type: Option<String>, source: DraftSource },
    CancelBot { bot_id: String },
    DecideApproval { id: String, decision: ApprovalDecision, always: bool },
    ClearChat { bot_id: String },
    LoadBotMessages { bot_id: String },
    LoadBots,
    RefreshUsage,
    Reconnect,
    LoadPlugins,
    ApprovePlugin { plugin_id: String },
    ReloadPlugin { plugin_id: String },
    UpdateAppearance { bot_id: String, appearance: BotAppearance },
    LoadPanels,
    PanelAction { panel_id: String, action_id: String, payload: serde_json::Value },
    // Settings screen (Phase 3, D16): Daemon / MCP / Vault, executed against
    // KumoApiClient + KumoWsClient in main.rs (get_health / list_mcp_servers /
    // list_vault_keys / set_vault_key / delete_vault_key / set_base_url).
    LoadDaemonStatus,
    SetDaemonBaseUrl { base_url: String },
    ResetDaemonCursor,
    LoadMcpServers,
    LoadVaultKeys,
    SetVaultKey { key_name: String, secret_value: String },
    DeleteVaultKey { key_name: String },
    LoadProviders,
    ProviderLogin { rail_id: String, action: ProviderLoginAction, session_id: Option<String>, auth_code: Option<String> },
    InstallProvider { rail_id: String, action: ProviderInstallAction },
    TestProvider { rail_id: String, provider: ProviderKind, acp_preset: Option<kumo_proto::AcpPreset>, base_url: Option<String>, model: Option<String> },
    LoadProviderModels { rail_id: String, provider: ProviderKind, acp_preset: Option<kumo_proto::AcpPreset>, base_url: Option<String>, bot_id: Option<String>, model: Option<String> },
    SetProviderVaultKey { rail_id: String, key_name: String, secret_value: String },
    DeleteProviderVaultKey { rail_id: String, key_name: String },
    // Bot editor autosave (right panel, no Kaydet button): single-field
    // PATCH via kumo-client update_bot; primary switch-on goes through the
    // dedicated SetPrimaryBot command (POST /api/bots/{id}/primary).
    UpdateBot { bot_id: String, request: Box<UpdateBotRequest> },
    SetPrimaryBot { bot_id: String },
    DeleteBot { bot_id: String, mode: BotDeleteMode },
    LoadArchivedBots,
    DeleteArchivedBot { bot_id: String },
}

/// Events worker thread -> UI state (drained by poll_app in main.rs).
#[derive(Debug, Clone)]
pub enum ClientEvent {
    BotsLoaded(Vec<BotProfile>),
    MessagesLoaded { bot_id: String, messages: Vec<MessageDto> },
    UploadFinished { local_id: String, result: Result<AttachmentDto, String> },
    TurnStarted { bot_id: String, turn_id: String },
    SendFailed { bot_id: String, content: String, attachment_ids: Vec<String>, error: String },
    Envelope(Box<EventEnvelope>),
    WsStatus(ConnectionStatus),
    Failed(String),
    TelemetryLoaded(TelemetrySummary),
    TelemetryFailed(String),
    PluginsLoaded(Vec<PluginSummary>),
    PluginUpdated(PluginSummary),
    PluginsFailed(String),
    BotUpdated(BotProfile),
    BotUpdateFailed { field: Option<String>, message: String },
    BotDeleted { bot_id: String },
    ArchivedBotsLoaded(Vec<ArchivedBotSummary>),
    ArchivedBotsFailed(String),
    ArchivedBotDeleted { bot_id: String },
    PanelsLoaded(Vec<UiPanel>),
    PanelActionResult { panel_id: String, response: UiActionResponse },
    PanelsFailed(String),
    DaemonStatusLoaded { health: Result<HealthResponse, String>, cursor: i64, base_url: String },
    DaemonHealth(HealthResponse),
    DaemonBaseUrlApplied(String),
    DaemonCursorReset,
    McpServersLoaded(Result<Vec<McpServerSummary>, String>),
    VaultKeysLoaded(Result<Vec<VaultKeyEntry>, String>),
    VaultKeySaved(Result<VaultKeyEntry, String>),
    VaultKeyDeleted(Result<String, String>),
    ProvidersLoaded(Vec<ProviderCatalogEntry>),
    ProvidersFailed(String),
    ProviderLoginDone { rail_id: String, response: ProviderLoginResponse },
    ProviderInstallDone { rail_id: String, response: ProviderInstallResponse },
    ProviderTestDone { rail_id: String, response: ProviderTestResponse },
    ProviderModelsLoaded { rail_id: String, models: Vec<ProviderModelInfo> },
    ProviderVaultDone { rail_id: String, key_name: String, deleted: bool },
    ProviderActionFailed { rail_id: Option<String>, message: String },
}

/// Per-bot settings autosave draft for the right-panel Bot tab (approved
/// design: no Kaydet button). Text fields are plain Strings seeded by
/// sync_bot_edit from the selected BotProfile; every edit autosaves
/// (debounced text, immediate selectors/toggles/steppers). Validation
/// failures land in field_errors and never reach the worker; server
/// failures land there too via ClientEvent::BotUpdateFailed.
///
/// bot_pending_field doubles as the last-committed field so a
/// BotUpdated/BotUpdateFailed can clear/map the right error slot;
/// bot_pending_deadline is Some only while a debounced text commit is
/// armed. bot_id tracks which profile the draft was seeded from (same
/// pattern as appearance_bot_id) so focus/delete-confirm preservation can
/// tell a bot switch from a same-bot server echo.
#[derive(Debug, Clone)]
pub struct BotEditState {
    pub name: String,
    pub role: BotRole,
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: String,
    pub system_prompt: String,
    pub enabled_plugins: Vec<String>,
    pub max_delegation_depth: u32,
    pub wire_protocol: Option<WireProtocol>,
    pub acp_preset: Option<AcpPreset>,
    pub acp_command: String,
    pub acp_args_text: String,
    pub acp_agent: String,
    pub acp_effort: String,
    pub acp_sandbox: bool,
    pub working_dir: String,
    pub advanced_open: bool,
    pub focused_field: Option<String>,
    pub field_errors: HashMap<String, String>,
    pub delete_confirm: bool,
    pub delete_complete: bool,
    pub bot_pending_field: Option<String>,
    pub bot_pending_deadline: Option<Instant>,
    pub bot_id: Option<String>,
}

impl Default for BotEditState {
    fn default() -> Self {
        Self {
            name: String::new(),
            role: BotRole::Worker,
            provider: ProviderKind::OpenAiCompat,
            model: String::new(),
            base_url: String::new(),
            system_prompt: String::new(),
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            wire_protocol: None,
            acp_preset: None,
            acp_command: String::new(),
            acp_args_text: String::new(),
            acp_agent: String::new(),
            acp_effort: String::new(),
            acp_sandbox: false,
            working_dir: String::new(),
            advanced_open: false,
            focused_field: None,
            field_errors: HashMap::new(),
            delete_confirm: false,
            delete_complete: false,
            bot_pending_field: None,
            bot_pending_deadline: None,
            bot_id: None,
        }
    }
}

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
    pub busy_bot: Option<String>,
    pub busy_turn: Option<String>,
    pub approval_mode_auto: bool,
    pub worked_open: HashSet<String>,
    pub approval_details_open: HashSet<String>,
    pub clear_confirm_bot: Option<String>,
    pub palette_open: bool,
    pub palette_edit: TextEdit,
    pub palette_query: String,
    pub palette_selected: usize,
    /// Header model pill menu: provider-grouped live model picker for the
    /// selected bot (toggle_header_model_menu / select_header_model).
    /// Search mirrors palette_edit: on_change copies into the query.
    pub header_model_menu_open: bool,
    /// Keyboard cursor (flat row index) in the header model menu;
    /// mirrors palette_selected. Reset on open/search change.
    pub header_model_selected: usize,
    /// Active capability filter in the header model menu
    /// ("vision" / "tools" / "reasoning"); None shows all.
    pub header_capability_filter: Option<String>,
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
    /// Per-provider-entry allowlist of model ids shown in the header
    /// model menu. No record for an entry means all its live models
    /// show. Persisted to header-menu-models.json (native only).
    pub header_visible_models: HashMap<String, HashSet<String>>,
    header_models_path: Option<PathBuf>,
    header_models_prefs_loaded: bool,
    pub right_panel_open: bool,
    pub right_panel_tab: usize,
    /// Side-slot width of the chat right panel (pt), as the user left it with
    /// the panel's left-edge grip (`chat::right_panel`). Kept unclamped here:
    /// `chat::panel_width` clamps it to the drag limits and to the room the
    /// chat column can spare at the current window size.
    pub right_panel_width: f32,
    /// True while the panel grip is held: the chat row drops its layout spring
    /// for the duration, otherwise every frame of the drag would be sprung and
    /// the panel would trail the pointer instead of following it.
    pub panel_resizing: bool,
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
    pub appearance_saving: bool,
    pub appearance_error: Option<String>,
    pub appearance_saved_note: Option<String>,
    // Settings screen (task-26, D16): appearance prefs are session-local;
    // Daemon/MCP/Vault data lands via the ClientEvent settings variants.
    pub theme_pref: ThemePref,
    pub mobile_preview: bool,
    pub show_compaction: bool,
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
    pub vault_secret_edit: TextEdit,
    pub vault_secret_visible: bool,
    pub vault_keys: Vec<VaultKeyEntry>,
    pub vault_error: Option<String>,
    pub vault_saved_note: Option<String>,
    pub vault_saving: bool,
    pub vault_loading: bool,
    pub vault_delete_confirm: Option<String>,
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
    pub provider_busy: HashMap<String, &'static str>,
    pub provider_errors: HashMap<String, String>,
    pub provider_test_results: HashMap<String, ProviderTestResponse>,
    pub provider_login_sessions: HashMap<String, ProviderLoginResponse>,
    pub provider_install_results: HashMap<String, ProviderInstallResponse>,
    pub provider_models: HashMap<String, Vec<ProviderModelInfo>>,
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
    /// Single-shot undo snapshot of the last bulk select/hide.
    pub bulk_restore: Option<BulkRestore>,
    // Bot editor autosave (right panel): draft seeded by sync_bot_edit on
    // bot change; archived list for the Settings archive section is loaded
    // once via ensure_settings_loaded (archived_requested guard).
    pub bot_edit: BotEditState,
    pub archived_bots: Vec<ArchivedBotSummary>,
    pub archived_requested: bool,
    pub bot_delete_inflight: bool,
    pub archived_delete_confirm: Option<String>,
    pub archived_error: Option<String>,
}

/// One provider group of the header model menu: catalog entry + its
/// cached live model list (query-filtered), selection/busy/error state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderModelGroup {
    pub entry_id: String,
    pub label: String,
    pub available: bool,
    pub status_detail: Option<String>,
    pub is_current: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub models: Vec<ProviderModelInfo>,
}

/// Dynamic effort choices for the header menu's effort row: the cached
/// supported_efforts of the selected bot's current model plus the
/// effective selection. The row renders only when this is Some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderEffort {
    pub supported: Vec<String>,
    pub selected: Option<String>,
}

/// Visibility chip of a provider card: which slice of the allowlist the
/// card shows (the card's bulk actions operate on that slice).
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderViewFilter {
    #[default]
    All,
    VisibleOnly,
    HiddenOnly,
}

/// Single-shot undo snapshot for a bulk select/hide on a provider card:
/// the card's record before the action (None = implicit all-visible).
#[derive(Debug, Clone)]
pub struct BulkRestore {
    pub entry_id: String,
    pub record: Option<HashSet<String>>,
}

fn clear_edit(e: &mut TextEdit) {
    e.text.clear();
    e.anchor = 0;
    e.focus = 0;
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
            busy_bot: None,
            busy_turn: None,
            approval_mode_auto: false,
            worked_open: HashSet::new(),
            approval_details_open: HashSet::new(),
            clear_confirm_bot: None,
            palette_open: false,
            palette_edit: TextEdit::default(),
            palette_query: String::new(),
            palette_selected: 0,
            header_model_menu_open: false,
            header_model_selected: 0,
            header_capability_filter: None,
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
            right_panel_open: false,
            bot_drawer_open: false,
            right_panel_tab: 0,
            right_panel_width: crate::chat::RIGHT_PANEL_WIDTH,
            panel_resizing: false,
            seq: 0,
            bench_note: None,
            cmd_tx: None,
            inbox_rx: None,
            client_started: false,
            live_avatars: HashMap::new(),
            live_poses: HashMap::new(),
            pointer_window: None,
            avatar_boxes: HashMap::new(),
            reduced_motion_system: false,
            avatar_done_until: HashMap::new(),
            avatar_blocked_until: HashMap::new(),
            avatar_last_state: HashMap::new(),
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
            provider_install_results: HashMap::new(),
            provider_models: HashMap::new(),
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
            bulk_restore: None,
            bot_edit: BotEditState::default(),
            archived_bots: Vec::new(),
            archived_requested: false,
            bot_delete_inflight: false,
            archived_delete_confirm: None,
            archived_error: None,
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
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
        self.selected_bot = Some(bot_id.to_string());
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

    fn find_streaming_idx(&self, turn_id: &str) -> Option<usize> {
        self.messages
            .iter()
            .position(|m| m.turn_id.as_deref() == Some(turn_id))
    }

    fn ensure_streaming_msg(&mut self, bot_id: &str, turn_id: &str) -> usize {
        if let Some(i) = self.find_streaming_idx(turn_id) {
            return i;
        }
        let id = self.next_id("local");
        self.messages.push(ChatMsg {
            id,
            bot_id: bot_id.to_string(),
            role: MessageRole::Assistant,
            text: String::new(),
            streaming: true,
            turn_id: Some(turn_id.to_string()),
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: now_stamp(),
            send_error: None,
        });
        self.messages.len() - 1
    }

    /// EventKind::TextDelta from kumo-proto.
    pub fn apply_text_delta(&mut self, bot_id: &str, turn_id: &str, delta: &str) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        self.messages[i].text.push_str(delta);
        self.messages[i].streaming = true;
        self.busy_bot = Some(bot_id.to_string());
        self.busy_turn = Some(turn_id.to_string());
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::ToolCallStart.
    pub fn apply_tool_start(&mut self, bot_id: &str, turn_id: &str, name: &str, target: &str) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        // Reasoning arrives as many tiny "thought" fragments (one tool pair
        // per word from external runtimes): fold them into a single line
        // instead of one row per fragment.
        if name == "thought" {
            let frag = thought_summary(target);
            if let Some(t) = self.messages[i]
                .tools
                .iter_mut()
                .rev()
                .find(|t| t.name == "thought")
            {
                if !t.output.is_empty()
                    && !t.output.ends_with(' ')
                    && !frag.starts_with(' ')
                {
                    t.output.push(' ');
                }
                t.output.push_str(&frag);
                t.done = false;
                t.is_error = false;
            } else {
                self.messages[i].tools.push(ToolLine {
                    name: "thought".to_string(),
                    target: String::new(),
                    output: frag,
                    is_error: false,
                    done: false,
                });
            }
            if self.selected_bot.as_deref() == Some(bot_id) {
                self.rebuild_timeline();
            }
            return;
        }
        self.messages[i].tools.push(ToolLine {
            name: name.to_string(),
            target: target.to_string(),
            output: String::new(),
            is_error: false,
            done: false,
        });
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::ToolCallResult.
    pub fn apply_tool_result(
        &mut self,
        bot_id: &str,
        turn_id: &str,
        tool_name: &str,
        output_preview: &str,
        is_error: bool,
    ) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        if let Some(t) = self.messages[i]
            .tools
            .iter_mut()
            .rev()
            .find(|t| t.name == tool_name && !t.done)
        {
            t.output = output_preview.to_string();
            t.is_error = is_error;
            t.done = true;
        } else {
            self.messages[i].tools.push(ToolLine {
                name: tool_name.to_string(),
                target: String::new(),
                output: output_preview.to_string(),
                is_error,
                done: true,
            });
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::TurnCompleted.
    pub fn apply_turn_completed(
        &mut self,
        bot_id: &str,
        turn_id: &str,
        final_text: &str,
        worked_secs: Option<u32>,
        summary: Option<String>,
    ) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        if !final_text.is_empty() {
            self.messages[i].text = final_text.to_string();
        }
        self.messages[i].streaming = false;
        self.messages[i].worked_secs = worked_secs.or(self.messages[i].worked_secs);
        self.messages[i].summary = summary;
        let turn_matches = self.busy_turn.is_none()
            || self.busy_turn.as_deref() == Some(turn_id);
        if turn_matches && self.busy_bot.as_deref() == Some(bot_id) {
            self.busy_turn = None;
            self.busy_bot = None;
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
        self.drain_queue(bot_id);
    }

    /// EventKind::TurnCancelled.
    pub fn apply_turn_cancelled(&mut self, bot_id: &str, turn_id: &str) {
        if let Some(i) = self.find_streaming_idx(turn_id) {
            self.messages[i].streaming = false;
            if !self.messages[i].text.is_empty() {
                self.messages[i].text.push_str(" _(iptal edildi)_");
            }
        }
        if self.busy_turn.as_deref() == Some(turn_id) {
            self.busy_turn = None;
            self.busy_bot = None;
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::ApprovalRequested / ApprovalResolved.
    pub fn apply_approval(&mut self, approval: ApprovalRequest) {
        if let Some(existing) = self.approvals.iter_mut().find(|a| a.id == approval.id) {
            *existing = approval;
        } else {
            self.approvals.push(approval);
        }
        self.rebuild_timeline();
    }

    pub fn draft_has_ready_attachment(&self) -> bool {
        self.draft_attachments
            .iter()
            .any(|a| a.status == DraftAttachStatus::Ready)
    }

    pub fn draft_has_pending_attachment(&self) -> bool {
        self.draft_attachments
            .iter()
            .any(|a| a.status != DraftAttachStatus::Ready)
    }

    /// Registers one picked/dropped/pasted file on the draft and starts its
    /// eager upload; the chip flips to Ready/Failed via `apply_upload_finished`.
    pub fn add_draft_attachment(
        &mut self,
        filename: String,
        content_type: Option<String>,
        size_bytes: Option<u64>,
        source: DraftSource,
    ) {
        let local_id = self.next_id("draft");
        self.draft_attachments.push(DraftAttachment {
            local_id: local_id.clone(),
            filename: filename.clone(),
            size_bytes,
            content_type: content_type.clone(),
            status: DraftAttachStatus::Uploading,
            upload_id: None,
            source: source.clone(),
        });
        self.send_command(UiCommand::UploadDraftFile {
            local_id,
            filename,
            content_type,
            source,
        });
    }

    pub fn attach_file_handles(&mut self, handles: &[FileHandle]) {
        for handle in handles {
            self.add_draft_attachment(
                handle.name().to_string(),
                handle.mime().map(str::to_string),
                handle.size(),
                DraftSource::Handle(handle.clone()),
            );
        }
    }

    pub fn attach_paths(&mut self, paths: &[std::path::PathBuf]) {
        for path in paths {
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            self.add_draft_attachment(
                filename,
                None,
                None,
                DraftSource::Handle(FileHandle::from_path(path.clone())),
            );
        }
    }

    pub fn attach_bytes(&mut self, filename: &str, content_type: Option<&str>, bytes: Vec<u8>) {
        let size = bytes.len() as u64;
        self.add_draft_attachment(
            filename.to_string(),
            content_type.map(str::to_string),
            Some(size),
            DraftSource::Bytes(bytes),
        );
    }

    pub fn remove_draft_attachment(&mut self, local_id: &str) {
        self.draft_attachments.retain(|a| a.local_id != local_id);
    }

    pub fn retry_draft_attachment(&mut self, local_id: &str) {
        let Some(att) = self.draft_attachments.iter().find(|a| a.local_id == local_id) else {
            return;
        };
        let (filename, content_type, source) = (
            att.filename.clone(),
            att.content_type.clone(),
            att.source.clone(),
        );
        if let Some(att) = self.draft_attachments.iter_mut().find(|a| a.local_id == local_id) {
            att.status = DraftAttachStatus::Uploading;
        }
        self.send_command(UiCommand::UploadDraftFile {
            local_id: local_id.to_string(),
            filename,
            content_type,
            source,
        });
    }

    pub fn apply_upload_finished(&mut self, local_id: &str, result: Result<AttachmentDto, String>) {
        let Some(att) = self.draft_attachments.iter_mut().find(|a| a.local_id == local_id) else {
            return;
        };
        match result {
            Ok(dto) => {
                att.upload_id = Some(dto.id);
                att.size_bytes = Some(dto.size_bytes);
                att.status = DraftAttachStatus::Ready;
            }
            Err(err) => att.status = DraftAttachStatus::Failed(err),
        }
    }

    /// Re-send a failed optimistic message: clears its error chip, drops
    /// the retained payload and hands SendMessage back to the worker.
    pub fn retry_failed_send(&mut self, message_id: &str) {
        let Some(pos) = self
            .failed_sends
            .iter()
            .position(|f| f.message_id.as_deref() == Some(message_id))
        else {
            return;
        };
        let failed = self.failed_sends.remove(pos);
        if let Some(msg) = self.messages.iter_mut().find(|m| m.id == message_id) {
            msg.send_error = None;
        }
        self.busy_bot = Some(failed.bot_id.clone());
        self.send_command(UiCommand::SendMessage {
            bot_id: failed.bot_id,
            content: failed.content,
            attachment_ids: failed.attachment_ids,
        });
    }

    /// Composer submit: queue when the selected bot is busy, otherwise send.
    /// The worker executes the send against kumo-client (main.rs); the local
    /// user row is optimistic and the busy flag binds on TurnStarted/TextDelta.
    pub fn send_or_queue_draft(&mut self) {
        let text = self.draft.text.trim().to_string();
        // Attachments still uploading (or failed) block the send: the chips
        // must be Ready (bound by id) or removed first.
        if self.draft_has_pending_attachment() {
            return;
        }
        let attachment_ids: Vec<String> = self
            .draft_attachments
            .iter()
            .filter_map(|a| a.upload_id.clone())
            .collect();
        if text.is_empty() && attachment_ids.is_empty() {
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        let attachments = std::mem::take(&mut self.draft_attachments);
        clear_edit(&mut self.draft);
        if self.is_bot_busy(&bot_id) {
            self.queue.push(QueuedDraft { text, attachments });
            return;
        }
        self.push_local_user_message(&bot_id, text.clone(), &attachments);
        self.busy_bot = Some(bot_id.clone());
        self.send_command(UiCommand::SendMessage {
            bot_id,
            content: text,
            attachment_ids,
        });
    }

    fn push_local_user_message(&mut self, bot_id: &str, text: String, sent: &[DraftAttachment]) {
        let id = self.next_id("local");
        let attachments = sent
            .iter()
            .filter_map(|a| {
                a.upload_id.as_ref().map(|upload_id| AttachmentDto {
                    id: upload_id.clone(),
                    bot_id: Some(bot_id.to_string()),
                    message_id: None,
                    filename: a.filename.clone(),
                    rel_path: format!("artifacts/uploads/{upload_id}/{}", a.filename),
                    content_type: a.content_type.clone(),
                    size_bytes: a.size_bytes.unwrap_or(0),
                    created_at: String::new(),
                })
            })
            .collect();
        self.messages.push(ChatMsg {
            id,
            bot_id: bot_id.to_string(),
            role: MessageRole::User,
            text,
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments,
            created_at: now_stamp(),
            send_error: None,
        });
        self.rebuild_timeline();
    }

    /// After a turn completes, promote the next queued draft (FIFO).
    fn drain_queue(&mut self, bot_id: &str) {
        if self.selected_bot.as_deref() != Some(bot_id) || self.queue.is_empty() {
            return;
        }
        let next = self.queue.remove(0);
        let attachment_ids: Vec<String> = next
            .attachments
            .iter()
            .filter_map(|a| a.upload_id.clone())
            .collect();
        self.push_local_user_message(bot_id, next.text.clone(), &next.attachments);
        self.busy_bot = Some(bot_id.to_string());
        self.send_command(UiCommand::SendMessage {
            bot_id: bot_id.to_string(),
            content: next.text,
            attachment_ids,
        });
    }

    /// Stop button: ask the worker to cancel the turn on the daemon and
    /// finalize the streaming row locally.
    pub fn stop_turn(&mut self) {
        let Some(bot) = self.busy_bot.clone() else {
            return;
        };
        self.send_command(UiCommand::CancelBot {
            bot_id: bot.clone(),
        });
        if let Some(turn) = self.busy_turn.clone() {
            self.apply_turn_cancelled(&bot, &turn);
        } else {
            self.busy_bot = None;
        }
    }

    /// Record a decision locally and hand the decide call to the worker
    /// (kumo-client decide_approval). always=true also flips the Ask/Auto
    /// segment so the standing rule is visible immediately.
    pub fn decide_approval(&mut self, id: &str, decision: ApprovalDecision, always: bool) {
        if always {
            self.approval_mode_auto = true;
        }
        // Denied decisions pulse the bot avatar Blocked for 6 s
        // (bot_avatar_state reads avatar_blocked_until against the poll clock).
        let denied_bot = if decision == ApprovalDecision::Deny {
            self.approvals
                .iter()
                .find(|a| a.id == id)
                .and_then(|a| a.bot_id.clone())
        } else {
            None
        };
        let now = now_stamp();
        if let Some(a) = self.approvals.iter_mut().find(|a| a.id == id) {
            a.status = match decision {
                ApprovalDecision::Approve => ApprovalStatus::Approved,
                ApprovalDecision::Deny => ApprovalStatus::Denied,
            };
            a.decided_at = Some(now);
            a.decided_by = Some("kumo-rune".to_string());
        }
        if let Some(bot_id) = denied_bot {
            let until = self.last_poll_secs + 6.0;
            self.avatar_blocked_until.insert(bot_id, until);
        }
        self.send_command(UiCommand::DecideApproval {
            id: id.to_string(),
            decision,
            always,
        });
        self.rebuild_timeline();
    }

    /// Clear a bot's conversation locally (archive happens server-side)
    /// and hand the clear call to the worker (kumo-client clear_bot_chat).
    pub fn clear_chat(&mut self, bot_id: &str) {
        self.send_command(UiCommand::ClearChat {
            bot_id: bot_id.to_string(),
        });
        self.messages.retain(|m| m.bot_id != bot_id);
        self.approvals.retain(|a| a.bot_id.as_deref() != Some(bot_id));
        self.queue.clear();
        if self.busy_bot.as_deref() == Some(bot_id) {
            self.busy_bot = None;
            self.busy_turn = None;
        }
        self.rebuild_timeline();
    }

    /// Plugins screen: load the plugin list once (worker calls
    /// kumo-client list_plugins). Returns true when a request was sent.
    pub fn ensure_plugins_loaded(&mut self) -> bool {
        if self.plugins_requested || self.plugins_loading {
            return false;
        }
        self.plugins_loading = true;
        self.send_command(UiCommand::LoadPlugins);
        true
    }

    pub fn refresh_plugins(&mut self) {
        self.plugins_loading = true;
        self.plugins_requested = true;
        self.plugins_error = None;
        self.send_command(UiCommand::LoadPlugins);
    }

    /// Approve a pending plugin (worker: kumo-client approve_plugin,
    /// POST /api/plugins/{id}/approve).
    pub fn approve_plugin(&mut self, plugin_id: &str) {
        self.plugin_action_busy = Some(plugin_id.to_string());
        self.send_command(UiCommand::ApprovePlugin {
            plugin_id: plugin_id.to_string(),
        });
    }

    /// Reload a plugin (worker: kumo-client reload_plugin,
    /// POST /api/plugins/{id}/reload).
    pub fn reload_plugin(&mut self, plugin_id: &str) {
        self.plugin_action_busy = Some(plugin_id.to_string());
        self.send_command(UiCommand::ReloadPlugin {
            plugin_id: plugin_id.to_string(),
        });
    }

    pub fn apply_plugin(&mut self, plugin: PluginSummary) {
        if let Some(existing) = self.plugins.iter_mut().find(|p| p.id == plugin.id) {
            *existing = plugin;
        } else {
            self.plugins.push(plugin);
        }
        self.plugin_action_busy = None;
        self.plugins_error = None;
    }

    /// WS EventKind::PluginLog / PluginReloaded land here. Logs are
    /// session-local (no list endpoint in kumo-client), capped at 500.
    pub fn apply_plugin_log(&mut self, entry: PluginLogEntry) {
        self.plugin_logs.push(entry);
        let excess = self.plugin_logs.len().saturating_sub(500);
        if excess > 0 {
            self.plugin_logs.drain(..excess);
        }
    }

    pub fn clear_plugin_search(&mut self) {
        clear_edit(&mut self.plugin_search_edit);
        self.plugin_search_query.clear();
    }

    pub fn clear_plugin_log_filters(&mut self) {
        clear_edit(&mut self.plugin_log_filter_edit);
        self.plugin_log_filter_query.clear();
        self.plugin_log_level = PluginLogLevelFilter::All;
        self.plugin_log_plugin = None;
    }

    // --- Providers screen (task-24) ---

    /// Load the provider catalog once when the Providers tab is shown
    /// (worker calls kumo-client list_providers). Returns true when a
    /// request was sent. Mirrors ensure_plugins_loaded.
    pub fn ensure_providers_loaded(&mut self) -> bool {
        if self.providers_loaded || self.providers_loading {
            return false;
        }
        self.providers_loading = true;
        self.providers_error = None;
        self.send_command(UiCommand::LoadProviders);
        true
    }

    pub fn refresh_providers(&mut self) {
        if self.providers_loading {
            return;
        }
        self.providers_loading = true;
        self.providers_error = None;
        self.send_command(UiCommand::LoadProviders);
    }

    pub fn provider_busy_label(&self, rail_id: &str) -> Option<&'static str> {
        self.provider_busy.get(rail_id).copied()
    }

    fn begin_provider_action(&mut self, rail_id: &str, label: &'static str) -> bool {
        if self.provider_busy.contains_key(rail_id) {
            return false;
        }
        self.provider_busy.insert(rail_id.to_string(), label);
        self.provider_errors.remove(rail_id);
        true
    }

    fn provider_entry(&self, rail_id: &str) -> Option<&ProviderCatalogEntry> {
        self.providers.iter().find(|p| p.id == rail_id)
    }

    /// Login flow (worker: kumo-client provider_login). Start/Status/
    /// Cancel carry the stored session id when one is pending;
    /// SubmitCode reads the pasted code from provider_code_edit.
    pub fn request_provider_login(&mut self, rail_id: &str, action: ProviderLoginAction) {
        let session_id = self
            .provider_login_sessions
            .get(rail_id)
            .and_then(|s| s.session_id.clone());
        let auth_code = if action == ProviderLoginAction::SubmitCode {
            let code = self.provider_code_edit.text.trim().to_string();
            if code.is_empty() {
                self.provider_errors
                    .insert(rail_id.to_string(), "Devam etmek için kodu yapıştırın.".to_string());
                return;
            }
            Some(code)
        } else {
            None
        };
        if !self.begin_provider_action(rail_id, "Giriş işlemi sürüyor…") {
            return;
        }
        self.send_command(UiCommand::ProviderLogin {
            rail_id: rail_id.to_string(),
            action,
            session_id,
            auth_code,
        });
    }

    /// Install/update a missing CLI (worker: kumo-client
    /// install_provider with ProviderInstallAction::Install/Update).
    pub fn request_provider_install(&mut self, rail_id: &str, action: ProviderInstallAction) {
        let label = match action {
            ProviderInstallAction::Install => "Kurulum sürüyor…",
            ProviderInstallAction::Update => "Güncelleme sürüyor…",
        };
        if !self.begin_provider_action(rail_id, label) {
            return;
        }
        self.send_command(UiCommand::InstallProvider {
            rail_id: rail_id.to_string(),
            action,
        });
    }

    /// Test a provider connection (worker: kumo-client test_provider);
    /// payload is taken from the catalog entry's defaults.
    pub fn request_provider_test(&mut self, rail_id: &str) {
        let Some(entry) = self.provider_entry(rail_id).cloned() else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Bağlantı test ediliyor…") {
            return;
        }
        self.send_command(UiCommand::TestProvider {
            rail_id: rail_id.to_string(),
            provider: entry.provider,
            acp_preset: entry.acp_preset,
            base_url: entry.default_base_url,
            model: entry.default_model,
        });
    }

    /// Load (or collapse) the model list for a provider (worker:
    /// kumo-client list_provider_models with ProviderModelsQuery).
    /// Force a fresh live model list for one entry (diff badge on load).
    pub fn refresh_provider_models(&mut self, rail_id: &str) {
        let Some(entry) = self.provider_entry(rail_id).cloned() else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Modeller yükleniyor…") {
            return;
        }
        self.provider_new_model_counts.remove(rail_id);
        self.provider_new_model_ids.remove(rail_id);
        self.send_command(UiCommand::LoadProviderModels {
            rail_id: rail_id.to_string(),
            provider: entry.provider,
            acp_preset: entry.acp_preset,
            base_url: entry.default_base_url,
            bot_id: None,
            model: entry.default_model,
        });
    }

    pub fn request_provider_models(&mut self, rail_id: &str) {
        if self.provider_models_open.contains(rail_id) {
            self.provider_models_open.remove(rail_id);
            // Closing the card drops its transient filters (search and
            // chips) so a reopen starts from the plain catalog list.
            self.provider_model_query.remove(rail_id);
            self.provider_model_edits.remove(rail_id);
            self.provider_capability_filter.remove(rail_id);
            self.provider_view_filter.remove(rail_id);
            return;
        }
        let Some(entry) = self.provider_entry(rail_id).cloned() else {
            return;
        };
        if self.provider_models.contains_key(rail_id) {
            self.provider_models_open.insert(rail_id.to_string());
            return;
        }
        if !self.begin_provider_action(rail_id, "Modeller yükleniyor…") {
            return;
        }
        self.send_command(UiCommand::LoadProviderModels {
            rail_id: rail_id.to_string(),
            provider: entry.provider,
            acp_preset: entry.acp_preset,
            base_url: entry.default_base_url,
            bot_id: None,
            model: entry.default_model,
        });
    }

    /// Whether a model shows in the header model menu for a provider
    /// entry. No recorded selection means every live model shows (the
    /// pre-selection default); a recorded set is an allowlist.
    pub fn header_model_visible(&self, entry_id: &str, model_id: &str) -> bool {
        match self.header_visible_models.get(entry_id) {
            None => true,
            Some(set) => set.contains(model_id),
        }
    }

    /// Load the persisted header-menu model selection once (native only:
    /// cursor_dir/header-menu-models.json, next to the resume cursor).
    /// Runs from poll_app; on wasm the selection stays in-memory.
    pub fn ensure_header_model_prefs_loaded(&mut self) {
        if self.header_models_prefs_loaded {
            return;
        }
        self.header_models_prefs_loaded = true;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = crate::cursor_dir().join("header-menu-models.json");
            self.header_models_path = Some(path.clone());
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(serde_json::Value::Object(map)) =
                    serde_json::from_slice::<serde_json::Value>(raw.as_bytes())
                {
                    for (entry, ids) in map {
                        if let Some(arr) = ids.as_array() {
                            let set: HashSet<String> = arr
                                .iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect();
                            self.header_visible_models.insert(entry, set);
                        }
                    }
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let prefs_path = crate::cursor_dir().join("header-model-prefs.json");
            self.header_prefs_path = Some(prefs_path.clone());
            if let Ok(raw) = std::fs::read_to_string(&prefs_path) {
                if let Ok(serde_json::Value::Object(map)) =
                    serde_json::from_slice::<serde_json::Value>(raw.as_bytes())
                {
                    let pairs = |key: &str| -> Vec<(String, String)> {
                        map.get(key)
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|pair| {
                                        let pair = pair.as_array()?;
                                        Some((
                                            pair.first()?.as_str()?.to_string(),
                                            pair.get(1)?.as_str()?.to_string(),
                                        ))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    };
                    self.header_recents = pairs("recents");
                    self.header_pinned_models = pairs("pinned");
                    if let Some(serde_json::Value::Object(efforts)) = map.get("efforts") {
                        for (key, value) in efforts {
                            if let Some(effort) = value.as_str() {
                                self.header_effort_memory
                                    .insert(key.clone(), effort.to_string());
                            }
                        }
                    }
                    if let Some(serde_json::Value::Object(custom)) = map.get("custom") {
                        for (entry, ids) in custom {
                            if let Some(arr) = ids.as_array() {
                                let models: Vec<String> = arr
                                    .iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect();
                                if !models.is_empty() {
                                    self.header_custom_models.insert(entry.clone(), models);
                                }
                            }
                        }
                    }
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = &self.header_models_path;
        #[cfg(target_arch = "wasm32")]
        let _ = &self.header_prefs_path;
    }

    fn persist_header_model_prefs(&self) {
        let _ = &self.header_models_path;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.header_models_path {
            let mut map = serde_json::Map::new();
            for (entry, set) in &self.header_visible_models {
                let mut ids: Vec<&str> = set.iter().map(String::as_str).collect();
                ids.sort();
                map.insert(
                    entry.clone(),
                    serde_json::Value::Array(
                        ids.iter()
                            .map(|id| serde_json::Value::String((*id).to_string()))
                            .collect(),
                    ),
                );
            }
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, serde_json::Value::Object(map).to_string());
        }
    }

    /// Persist recents/pinned/effort-memory/custom models next to the
    /// visible-models file (native only; wasm keeps them in-session).
    fn persist_header_extra_prefs(&self) {
        let _ = &self.header_prefs_path;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.header_prefs_path {
            let pairs = |rows: &Vec<(String, String)>| {
                serde_json::Value::Array(
                    rows.iter()
                        .map(|(entry, model)| {
                            serde_json::Value::Array(vec![
                                serde_json::Value::String(entry.clone()),
                                serde_json::Value::String(model.clone()),
                            ])
                        })
                        .collect(),
                )
            };
            let mut efforts = serde_json::Map::new();
            for (key, value) in &self.header_effort_memory {
                efforts.insert(key.clone(), serde_json::Value::String(value.clone()));
            }
            let mut custom = serde_json::Map::new();
            for (entry, ids) in &self.header_custom_models {
                custom.insert(
                    entry.clone(),
                    serde_json::Value::Array(
                        ids.iter()
                            .map(|id| serde_json::Value::String(id.clone()))
                            .collect(),
                    ),
                );
            }
            let mut root = serde_json::Map::new();
            root.insert("recents".to_string(), pairs(&self.header_recents));
            root.insert("pinned".to_string(), pairs(&self.header_pinned_models));
            root.insert("efforts".to_string(), serde_json::Value::Object(efforts));
            root.insert("custom".to_string(), serde_json::Value::Object(custom));
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, serde_json::Value::Object(root).to_string());
        }
    }

    /// Record a model pick at the front of the recents list (deduped,
    /// capped at 5) and persist. Empty keys are ignored.
    pub fn record_header_recent(&mut self, entry_id: &str, model_id: &str) {
        if entry_id.is_empty() || model_id.trim().is_empty() {
            return;
        }
        let key = (entry_id.to_string(), model_id.to_string());
        self.header_recents.retain(|existing| existing != &key);
        self.header_recents.insert(0, key);
        self.header_recents.truncate(5);
        self.persist_header_extra_prefs();
    }

    pub fn is_header_pinned(&self, entry_id: &str, model_id: &str) -> bool {
        self.header_pinned_models
            .iter()
            .any(|(e, m)| e == entry_id && m == model_id)
    }

    pub fn toggle_header_pinned_model(&mut self, entry_id: &str, model_id: &str) {
        let key = (entry_id.to_string(), model_id.to_string());
        if let Some(pos) = self.header_pinned_models.iter().position(|existing| existing == &key) {
            self.header_pinned_models.remove(pos);
        } else {
            self.header_pinned_models.push(key);
        }
        self.persist_header_extra_prefs();
    }

    /// Add a manually entered model id to a provider entry's custom list
    /// (shown in the header menu after the live models). Returns false
    /// for blank or duplicate ids.
    pub fn add_header_custom_model(&mut self, entry_id: &str, model_id: &str) -> bool {
        let model_id = model_id.trim();
        if entry_id.is_empty() || model_id.is_empty() {
            return false;
        }
        let ids = self.header_custom_models.entry(entry_id.to_string()).or_default();
        if ids.iter().any(|id| id == model_id) {
            return false;
        }
        ids.push(model_id.to_string());
        self.persist_header_extra_prefs();
        true
    }

    pub fn remove_header_custom_model(&mut self, entry_id: &str, model_id: &str) {
        if let Some(ids) = self.header_custom_models.get_mut(entry_id) {
            ids.retain(|id| id != model_id);
        }
        if self
            .header_custom_models
            .get(entry_id)
            .map(|ids| ids.is_empty())
            .unwrap_or(false)
        {
            self.header_custom_models.remove(entry_id);
        }
        self.persist_header_extra_prefs();
    }

    fn record_effort_memory(&mut self, entry_id: &str, model_id: &str, effort: &str) {
        if entry_id.is_empty() || model_id.trim().is_empty() || effort.trim().is_empty() {
            return;
        }
        self.header_effort_memory
            .insert(format!("{entry_id}:{model_id}"), effort.to_string());
        self.persist_header_extra_prefs();
    }

    /// Shortcut sections above the provider groups (pinned first, then
    /// recents not already pinned). Hidden while a search query is
    /// active so the flat keyboard rows match the render exactly.
    pub fn header_menu_sections(&self) -> Vec<(&'static str, Vec<(String, String)>)> {
        if !self.header_model_query.trim().is_empty() {
            return Vec::new();
        }
        let mut sections = Vec::new();
        if !self.header_pinned_models.is_empty() {
            sections.push(("Sabitlenenler", self.header_pinned_models.clone()));
        }
        let recents: Vec<(String, String)> = self
            .header_recents
            .iter()
            .filter(|key| !self.header_pinned_models.contains(key))
            .cloned()
            .collect();
        if !recents.is_empty() {
            sections.push(("Son kullanılanlar", recents));
        }
        sections
    }

    /// Toggle one model's header-menu visibility (providers screen).
    /// From the implicit all-visible default, hiding a model
    /// materializes the allowlist from the cached live list; selecting
    /// back to the full set drops the record (back to the default).
    pub fn toggle_header_visible_model(&mut self, entry_id: &str, model_id: &str) {
        let all: Vec<String> = self
            .provider_models
            .get(entry_id)
            .map(|ms| ms.iter().map(|m| m.id.clone()).collect())
            .unwrap_or_default();
        if all.is_empty() {
            return;
        }
        let mut set: HashSet<String> = self
            .header_visible_models
            .get(entry_id)
            .cloned()
            .unwrap_or_else(|| all.iter().cloned().collect());
        if !set.remove(model_id) {
            set.insert(model_id.to_string());
        }
        if set.len() == all.len() && all.iter().all(|id| set.contains(id)) {
            self.header_visible_models.remove(entry_id);
        } else {
            self.header_visible_models.insert(entry_id.to_string(), set);
        }
        // A single toggle invalidates the pending bulk undo strip.
        self.bulk_restore = None;
        self.persist_header_model_prefs();
    }

    /// Drop a provider's recorded selection: every live model shows again.
    pub fn show_all_header_models(&mut self, entry_id: &str) {
        self.header_visible_models.remove(entry_id);
        self.persist_header_model_prefs();
    }

    /// Provider card view: cached live models in catalog order passing
    /// the card's search query, capability chip, and visibility chip.
    /// The single filter source for the Providers screen card and its
    /// bulk actions.
    pub fn provider_card_model_ids(&self, entry_id: &str) -> Vec<String> {
        let Some(models) = self.provider_models.get(entry_id) else {
            return Vec::new();
        };
        let query = self
            .provider_model_query
            .get(entry_id)
            .map(String::as_str)
            .unwrap_or("");
        let capability = self
            .provider_capability_filter
            .get(entry_id)
            .cloned()
            .flatten();
        let view = self
            .provider_view_filter
            .get(entry_id)
            .copied()
            .unwrap_or_default();
        models
            .iter()
            .filter(|m| model_search_matches(&m.id, m.display_name.as_deref(), query))
            .filter(|m| match capability.as_deref() {
                Some("vision") => m.supports_vision == Some(true),
                Some("tools") => m.supports_tools == Some(true),
                Some("reasoning") => m.supports_reasoning || !m.supported_efforts.is_empty(),
                _ => true,
            })
            .filter(|m| match view {
                ProviderViewFilter::All => true,
                ProviderViewFilter::VisibleOnly => self.header_model_visible(entry_id, &m.id),
                ProviderViewFilter::HiddenOnly => !self.header_model_visible(entry_id, &m.id),
            })
            .map(|m| m.id.clone())
            .collect()
    }

    /// Number of models matching the card's current view.
    pub fn provider_view_count(&self, entry_id: &str) -> usize {
        self.provider_card_model_ids(entry_id).len()
    }

    /// Bulk-select availability: a non-empty view holding at least one
    /// hidden id to bring back into the menu.
    pub fn provider_select_available(&self, entry_id: &str) -> bool {
        let ids = self.provider_card_model_ids(entry_id);
        !ids.is_empty() && ids.iter().any(|id| !self.header_model_visible(entry_id, id))
    }

    /// Bulk-hide availability: at least one visible id in the view.
    pub fn provider_hide_available(&self, entry_id: &str) -> bool {
        self.provider_card_model_ids(entry_id)
            .iter()
            .any(|id| self.header_model_visible(entry_id, id))
    }

    /// Bulk-select the card's current view into the allowlist: union the
    /// view ids with the existing record (or the implicit all-visible
    /// set); the record drops when the union covers every live model
    /// (the single toggle's full-set rule). The pre-action record is
    /// snapshotted for the single-shot undo strip.
    pub fn select_view_header_models(&mut self, entry_id: &str) {
        let all: Vec<String> = self
            .provider_models
            .get(entry_id)
            .map(|ms| ms.iter().map(|m| m.id.clone()).collect())
            .unwrap_or_default();
        let view_ids = self.provider_card_model_ids(entry_id);
        if all.is_empty() || view_ids.is_empty() {
            return;
        }
        let record = self.header_visible_models.get(entry_id).cloned();
        self.bulk_restore = Some(BulkRestore {
            entry_id: entry_id.to_string(),
            record: record.clone(),
        });
        let mut set: HashSet<String> = record.unwrap_or_else(|| all.iter().cloned().collect());
        set.extend(view_ids);
        if set.len() == all.len() && all.iter().all(|id| set.contains(id)) {
            self.header_visible_models.remove(entry_id);
        } else {
            self.header_visible_models.insert(entry_id.to_string(), set);
        }
        self.persist_header_model_prefs();
    }

    /// Bulk-hide the card's current view: subtract the view ids from the
    /// record (or the implicit all-visible set) and write the record even
    /// when it becomes empty — a persistent all-hidden state, unlike the
    /// full-set drop of the select path. Snapshotted for undo.
    pub fn hide_view_header_models(&mut self, entry_id: &str) {
        let all: Vec<String> = self
            .provider_models
            .get(entry_id)
            .map(|ms| ms.iter().map(|m| m.id.clone()).collect())
            .unwrap_or_default();
        let view_ids = self.provider_card_model_ids(entry_id);
        if all.is_empty() || view_ids.is_empty() {
            return;
        }
        let record = self.header_visible_models.get(entry_id).cloned();
        self.bulk_restore = Some(BulkRestore {
            entry_id: entry_id.to_string(),
            record: record.clone(),
        });
        let mut set: HashSet<String> = record.unwrap_or_else(|| all.iter().cloned().collect());
        for id in &view_ids {
            set.remove(id);
        }
        self.header_visible_models.insert(entry_id.to_string(), set);
        self.persist_header_model_prefs();
    }

    /// Single-shot undo of the last bulk select/hide: restore the
    /// snapshotted record (rewriting it, or dropping the record when the
    /// card had none). Any single model toggle clears the snapshot.
    pub fn undo_last_bulk_header_models(&mut self) {
        let Some(restore) = self.bulk_restore.take() else {
            return;
        };
        match restore.record {
            Some(set) => {
                self.header_visible_models.insert(restore.entry_id, set);
            }
            None => {
                self.header_visible_models.remove(&restore.entry_id);
            }
        }
        self.persist_header_model_prefs();
    }

    /// Clear one card's model search: drop the query and empty the
    /// TextInput buffer (the "Aramayı temizle" button and the Escape key).
    pub fn clear_provider_card_search(&mut self, entry_id: &str) {
        self.provider_model_query.remove(entry_id);
        let edit = self
            .provider_model_edits
            .entry(entry_id.to_string())
            .or_default();
        clear_edit(edit);
    }

    /// Header model pill: toggle the provider-grouped model menu. Opening
    /// clears any previous search and starts the model loads (current
    /// provider first, then the rest of the available catalog in order);
    /// the serial worker fills each group as its list lands. Opening also
    /// loads the provider catalog when it never landed (first open from
    /// the Chat tab, before the Providers tab): the ProvidersLoaded
    /// handler then queues the model loads while the menu stays open.
    pub fn toggle_header_model_menu(&mut self) {
        if self.header_model_menu_open {
            self.header_model_menu_open = false;
            return;
        }
        if self.selected_bot_profile().is_none() {
            return;
        }
        self.header_model_menu_open = true;
        clear_edit(&mut self.header_model_edit);
        self.header_model_query.clear();
        self.ensure_providers_loaded();
        self.queue_header_model_loads();
        // Keyboard cursor starts on the bot's current model when its row
        // is already cached, else the first row (palette pattern).
        self.header_model_selected = self.header_model_current_index();
    }

    /// Queue live model loads for every uncached available catalog entry
    /// (the bot's current provider first, then the rest in catalog
    /// order; the serial worker fills each group as its list lands).
    /// Called on menu open and again when ProvidersLoaded lands while
    /// the menu is open.
    fn queue_header_model_loads(&mut self) {
        let entries: Vec<ProviderCatalogEntry> = self.providers.clone();
        let Some(profile) = self.selected_bot_profile().cloned() else {
            return;
        };
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let is_current = |e: &ProviderCatalogEntry| {
            e.provider == profile.provider && e.acp_preset == current_preset
        };
        let mut ordered: Vec<&ProviderCatalogEntry> = entries
            .iter()
            .filter(|e| e.available || is_current(e))
            .collect();
        ordered.sort_by_key(|e| !is_current(e));
        for entry in ordered {
            if self.provider_models.contains_key(&entry.id)
                || self.provider_busy_label(&entry.id).is_some()
            {
                continue;
            }
            if !self.begin_provider_action(&entry.id, "Modeller yükleniyor…") {
                continue;
            }
            self.send_command(UiCommand::LoadProviderModels {
                rail_id: entry.id.clone(),
                provider: entry.provider,
                acp_preset: entry.acp_preset,
                base_url: entry.default_base_url.clone(),
                bot_id: None,
                model: entry.default_model.clone(),
            });
        }
    }

    /// Flattened (entry_id, model_id) rows in header-menu render order
    /// (search filtering already applied by header_model_groups). The
    /// keyboard cursor indexes this list; the render walk must match.
    pub fn header_model_flat_rows(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        for (_title, section_rows) in self.header_menu_sections() {
            rows.extend(section_rows);
        }
        for group in self.header_model_groups() {
            let entry_id = group.entry_id.clone();
            for model in group.models {
                rows.push((entry_id.clone(), model.id));
            }
        }
        rows
    }

    fn header_model_current_index(&self) -> usize {
        let Some(profile) = self.selected_bot_profile() else {
            return 0;
        };
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let Some(entry) = self.providers.iter().find(|e| {
            e.provider == profile.provider && e.acp_preset == current_preset
        }) else {
            return 0;
        };
        let entry_id = entry.id.clone();
        let model_id = profile.model.clone();
        self.header_model_flat_rows()
            .iter()
            .position(|(eid, mid)| eid == &entry_id && mid == &model_id)
            .unwrap_or(0)
    }

    /// Arrow-key cursor move in the header model menu (palette_move
    /// pattern): clamped to the flattened rows, no wrap.
    pub fn header_model_move(&mut self, down: bool) {
        let n = self.header_model_flat_rows().len();
        if n == 0 {
            self.header_model_selected = 0;
            return;
        }
        self.header_model_selected = if down {
            (self.header_model_selected + 1).min(n - 1)
        } else {
            self.header_model_selected.saturating_sub(1)
        };
    }

    /// Enter in the menu search field: activate the cursor row through
    /// the same select path as a click (which closes the menu).
    pub fn header_model_activate_selected(&mut self) {
        let rows = self.header_model_flat_rows();
        if rows.is_empty() {
            return;
        }
        let idx = self.header_model_selected.min(rows.len() - 1);
        let (entry_id, model_id) = rows[idx].clone();
        self.select_header_model(&entry_id, &model_id);
    }

    pub fn close_header_model_menu(&mut self) {
        self.header_model_menu_open = false;
    }

    /// Provider-grouped projection for the header model menu: catalog
    /// order, cached live model lists, the bot's current model pinned at
    /// the top of its group even when the live list misses it (free-text
    /// models), and the search query applied across model id/display
    /// name. With a query active, groups without a match drop out.
    pub fn header_model_groups(&self) -> Vec<HeaderModelGroup> {
        let profile = self.selected_bot_profile();
        let current_preset = profile
            .and_then(|p| p.provider_config.clone())
            .unwrap_or_default()
            .acp_preset;
        let query = self.header_model_query.trim().to_lowercase();
        let mut groups = Vec::new();
        for entry in &self.providers {
            let is_current = profile
                .map(|p| p.provider == entry.provider && current_preset == entry.acp_preset)
                .unwrap_or(false);
            let mut models = self
                .provider_models
                .get(&entry.id)
                .cloned()
                .unwrap_or_default();
            // Recorded menu selection narrows the group; the
            // current-model pin below still surfaces the bot's active
            // model even when the user hid it here.
            if let Some(visible) = self.header_visible_models.get(&entry.id) {
                models.retain(|m| visible.contains(&m.id));
            }
            if is_current {
                if let Some(p) = profile {
                    if !p.model.trim().is_empty() && !models.iter().any(|m| m.id == p.model) {
                        models.insert(0, ProviderModelInfo {
                            id: p.model.clone(),
                            display_name: None,
                            is_free: false,
                            context_window: None,
                            supported_efforts: Vec::new(),
                            default_effort: None,
                            ..Default::default()
                        });
                    }
                }
            }
            // Manually added models (providers screen) ride along after
            // the live list; the filters below still apply to them.
            if let Some(customs) = self.header_custom_models.get(&entry.id).cloned() {
                for cid in customs {
                    if !models.iter().any(|m| m.id == cid) {
                        models.push(ProviderModelInfo {
                            id: cid,
                            ..Default::default()
                        });
                    }
                }
            }
            if !query.is_empty() {
                models.retain(|m| model_search_matches(&m.id, m.display_name.as_deref(), &query));
                if models.is_empty() {
                    continue;
                }
            }
            if let Some(filter) = &self.header_capability_filter {
                let profile_model = profile.map(|p| p.model.clone());
                models.retain(|m| {
                    let pinned_current = is_current
                        && profile_model.as_deref() == Some(m.id.as_str());
                    pinned_current
                        || match filter.as_str() {
                            "vision" => m.supports_vision == Some(true),
                            "tools" => m.supports_tools == Some(true),
                            "reasoning" => {
                                m.supports_reasoning || !m.supported_efforts.is_empty()
                            }
                            _ => true,
                        }
                });
                if models.is_empty() {
                    continue;
                }
            }
            groups.push(HeaderModelGroup {
                entry_id: entry.id.clone(),
                label: entry.label.clone(),
                available: entry.available,
                status_detail: entry.status_detail.clone(),
                is_current,
                busy: self.provider_busy_label(&entry.id).is_some(),
                error: self.provider_errors.get(&entry.id).cloned(),
                models,
            });
        }
        if groups.is_empty() && self.providers.is_empty() {
            if let Some(p) = profile {
                let matches = query.is_empty() || p.model.to_lowercase().contains(&query);
                groups.push(HeaderModelGroup {
                    entry_id: String::new(),
                    label: crate::bot_panel::provider_kind_label(p.provider).to_string(),
                    available: true,
                    status_detail: None,
                    is_current: true,
                    busy: self.providers_loading,
                    error: if self.providers_loading {
                        None
                    } else {
                        self.providers_error.clone()
                    },
                    models: if matches {
                        vec![ProviderModelInfo {
                            id: p.model.clone(),
                            display_name: None,
                            is_free: false,
                            context_window: None,
                            supported_efforts: Vec::new(),
                            default_effort: None,
                            ..Default::default()
                        }]
                    } else {
                        Vec::new()
                    },
                });
            }
        }
        groups
    }

    /// Effort choices for the selected bot's current model, from the
    /// cached live model list (never a static list): the entry matching
    /// the bot's provider+preset, its model info, and that info's
    /// supported efforts. None hides the row: no such entry/model in
    /// the cache (pinned synthetic current model included) or an empty
    /// effort list. The effective selection is the stored effort —
    /// the draft mirrored from provider_config.acp_effort on bot
    /// select, which is also what chip picks update while a commit is
    /// in flight — when the model still supports it; otherwise the
    /// model's default effort. That fallback matches what backends
    /// apply for an unset effort (the session/provider default), so
    /// the shown chip never contradicts the applied value.
    pub fn header_effort(&self) -> Option<HeaderEffort> {
        let profile = self.selected_bot_profile()?;
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let entry = self.providers.iter().find(|e| {
            e.provider == profile.provider && e.acp_preset == current_preset
        })?;
        let info = self
            .provider_models
            .get(&entry.id)?
            .iter()
            .find(|m| m.id == profile.model)?;
        if info.supported_efforts.is_empty() {
            return None;
        }
        let draft = self.bot_edit.acp_effort.trim();
        let stored = if !draft.is_empty() {
            draft.to_string()
        } else {
            profile
                .provider_config
                .as_ref()
                .and_then(|c| c.acp_effort.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_default()
                .to_string()
        };
        let selected = if !stored.is_empty()
            && info.supported_efforts.iter().any(|e| e == &stored)
        {
            Some(stored)
        } else {
            info.default_effort
                .clone()
                .filter(|d| info.supported_efforts.iter().any(|e| e == d))
        };
        Some(HeaderEffort {
            supported: info.supported_efforts.clone(),
            selected,
        })
    }

    /// Apply an effort chip pick: draft sync (the panel's Efor field
    /// edit kept in step) and an immediate provider-config commit.
    /// The menu stays open; unsupported levels are ignored.
    pub fn select_header_effort(&mut self, effort: &str) {
        let Some(current) = self.header_effort() else {
            return;
        };
        if !current.supported.iter().any(|e| e == effort) {
            return;
        }
        if let Some(p) = self.selected_bot_profile().cloned() {
            let preset = p.provider_config.clone().unwrap_or_default().acp_preset;
            if let Some(entry_id) = self
                .providers
                .iter()
                .find(|e| e.provider == p.provider && e.acp_preset == preset)
                .map(|e| e.id.clone())
            {
                let model = p.model.clone();
                self.record_effort_memory(&entry_id, &model, effort);
            }
        }
        self.bot_edit.acp_effort = effort.to_string();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
                edit.text = effort.to_string();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        }
        self.commit_provider_config();
    }

    /// Effort choices for the panel's drafted model (bot_edit), from
    /// the cached live list of the entry matching the draft provider:
    /// the matching catalog entry first, then the bot panel's own
    /// "bot:{id}" load cache. Same selection rule as header_effort:
    /// the draft value when supported, else the model's default.
    pub fn draft_effort_choices(&self) -> Option<HeaderEffort> {
        let entry = self.providers.iter().find(|e| {
            e.provider == self.bot_edit.provider && e.acp_preset == self.bot_edit.acp_preset
        })?;
        let model_id = self.bot_edit.model.trim();
        let info = self
            .provider_models
            .get(&entry.id)
            .and_then(|models| models.iter().find(|m| m.id == model_id))
            .or_else(|| {
                let bot_key = format!("bot:{}", self.selected_bot.as_deref()?);
                self.provider_models
                    .get(&bot_key)
                    .and_then(|models| models.iter().find(|m| m.id == model_id))
            })?;
        if info.supported_efforts.is_empty() {
            return None;
        }
        let stored = self.bot_edit.acp_effort.trim().to_string();
        let selected = if !stored.is_empty()
            && info.supported_efforts.iter().any(|e| e == &stored)
        {
            Some(stored)
        } else {
            info.default_effort
                .clone()
                .filter(|d| info.supported_efforts.iter().any(|e| e == d))
        };
        Some(HeaderEffort {
            supported: info.supported_efforts.clone(),
            selected,
        })
    }

    /// Panel effort chip pick: same contract as select_header_effort
    /// (draft sync + panel field edit in step + immediate commit),
    /// against the drafted model. Unsupported levels are ignored.
    pub fn select_draft_effort(&mut self, effort: &str) {
        let Some(current) = self.draft_effort_choices() else {
            return;
        };
        if !current.supported.iter().any(|e| e == effort) {
            return;
        }
        if let Some(entry_id) = self
            .providers
            .iter()
            .find(|e| {
                e.provider == self.bot_edit.provider
                    && e.acp_preset == self.bot_edit.acp_preset
            })
            .map(|e| e.id.clone())
        {
            let model = self.bot_edit.model.trim().to_string();
            self.record_effort_memory(&entry_id, &model, effort);
        }
        self.bot_edit.acp_effort = effort.to_string();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
                edit.text = effort.to_string();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        }
        self.commit_provider_config();
    }

    /// Effort to store for `model_id` from a cached live model list:
    /// the model's default effort (cleared when the list has no usable
    /// default) so the applied value never contradicts the menu row.
    /// None — model missing from the cache or an empty effort list —
    /// leaves the stored effort untouched.
    fn cached_model_default_effort(&self, cache_key: &str, model_id: &str) -> Option<String> {
        self.provider_models
            .get(cache_key)
            .and_then(|models| models.iter().find(|m| m.id == model_id))
            .filter(|m| !m.supported_efforts.is_empty())
            .map(|m| {
                // A previously picked effort for this exact model wins
                // over its default; unsupported memories are ignored.
                if let Some(memory) =
                    self.header_effort_memory.get(&format!("{cache_key}:{model_id}"))
                {
                    if m.supported_efforts.iter().any(|e| e == memory) {
                        return memory.clone();
                    }
                }
                m.default_effort
                    .clone()
                    .filter(|d| m.supported_efforts.iter().any(|e| e == d))
                    .unwrap_or_default()
            })
    }

    /// Same lookup against the draft's provider: the matching catalog
    /// entry's cached list first, then the bot panel's own load cache
    /// ("bot:{id}"), so a panel pick and a header pick land on the same
    /// stored effort.
    fn draft_model_default_effort(&self, model_id: &str) -> Option<String> {
        if let Some(entry) = self.providers.iter().find(|e| {
            e.provider == self.bot_edit.provider && e.acp_preset == self.bot_edit.acp_preset
        }) {
            if let Some(effort) = self.cached_model_default_effort(&entry.id, model_id) {
                return Some(effort);
            }
        }
        let bot_key = self.selected_bot.as_ref().map(|id| format!("bot:{id}"))?;
        self.cached_model_default_effort(&bot_key, model_id)
    }

    /// Apply a menu pick to the selected bot: draft sync (provider,
    /// preset, model; the panel's model field edit kept in step), a
    /// provider-config commit first when the provider/preset changes (the
    /// bot panel's select_provider order), then one UpdateBot with
    /// provider+model. Picking the already-active model only closes.
    pub fn select_header_model(&mut self, entry_id: &str, model_id: &str) {
        self.header_model_menu_open = false;
        let Some(entry) = self.providers.iter().find(|p| p.id == entry_id).cloned() else {
            return;
        };
        let Some(profile) = self.selected_bot_profile().cloned() else {
            return;
        };
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let provider_changed =
            profile.provider != entry.provider || current_preset != entry.acp_preset;
        if !provider_changed && profile.model == model_id {
            return;
        }
        self.record_header_recent(entry_id, model_id);
        // The new model's cached effort list decides the stored effort
        // (see cached_model_default_effort). A model missing from the
        // cache leaves the effort untouched, matching the bot panel,
        // which now applies the same rule on a model change.
        let effort_apply = self.cached_model_default_effort(entry_id, model_id);
        self.bot_edit.provider = entry.provider;
        self.bot_edit.acp_preset = entry.acp_preset;
        self.bot_edit.model = model_id.to_string();
        if let Some(effort) = &effort_apply {
            self.bot_edit.acp_effort = effort.clone();
        }
        let bot_id = profile.id.clone();
        if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:model")) {
            edit.text = model_id.to_string();
            let end = edit.text.len();
            edit.anchor = end;
            edit.focus = end;
        }
        if let Some(effort) = &effort_apply {
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
                edit.text = effort.clone();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        }
        if provider_changed || effort_apply.is_some() {
            self.commit_provider_config();
        }
        self.commit_bot_update(
            "model",
            UpdateBotRequest {
                provider: provider_changed.then_some(entry.provider),
                model: Some(model_id.to_string()),
                ..Default::default()
            },
        );
    }

    /// Open the OAuth-code input on one card (single-target input).
    pub fn open_provider_code_input(&mut self, rail_id: &str) {
        self.provider_code_target = Some(rail_id.to_string());
        clear_edit(&mut self.provider_code_edit);
    }

    pub fn close_provider_code_input(&mut self) {
        self.provider_code_target = None;
        clear_edit(&mut self.provider_code_edit);
    }

    /// Open the vault-token input on one card (single-target input).
    pub fn open_provider_token_input(&mut self, rail_id: &str) {
        self.provider_token_target = Some(rail_id.to_string());
        clear_edit(&mut self.provider_token_edit);
    }

    pub fn close_provider_token_input(&mut self) {
        self.provider_token_target = None;
        clear_edit(&mut self.provider_token_edit);
    }

    /// Save a vault token for a provider (worker: kumo-client
    /// set_vault_key with the entry's vault_key_name). The secret lives
    /// only in provider_token_edit until it is sent, then it is cleared.
    pub fn request_provider_vault_save(&mut self, rail_id: &str) {
        let Some(key_name) = self
            .provider_entry(rail_id)
            .and_then(|e| e.vault_key_name.clone())
        else {
            self.provider_errors.insert(
                rail_id.to_string(),
                "Bu sağlayıcı için vault anahtarı adı tanımlı değil.".to_string(),
            );
            return;
        };
        let secret_value = self.provider_token_edit.text.trim().to_string();
        if secret_value.is_empty() {
            self.provider_errors
                .insert(rail_id.to_string(), "Anahtar boş olamaz.".to_string());
            return;
        }
        if !self.begin_provider_action(rail_id, "Anahtar kaydediliyor…") {
            return;
        }
        clear_edit(&mut self.provider_token_edit);
        self.provider_token_target = None;
        self.send_command(UiCommand::SetProviderVaultKey {
            rail_id: rail_id.to_string(),
            key_name,
            secret_value,
        });
    }

    /// Delete a provider's vault key (worker: kumo-client
    /// delete_vault_key).
    pub fn request_provider_vault_delete(&mut self, rail_id: &str) {
        let Some(key_name) = self
            .provider_entry(rail_id)
            .and_then(|e| e.vault_key_name.clone())
        else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Anahtar siliniyor…") {
            return;
        }
        self.provider_vault_delete_confirm = None;
        self.send_command(UiCommand::DeleteProviderVaultKey {
            rail_id: rail_id.to_string(),
            key_name,
        });
    }

    /// Seed the appearance draft from the selected bot when the selected
    /// bot changed. Unsaved edits for the same bot are never clobbered.
    pub fn sync_appearance_draft(&mut self) {
        let Some(profile) = self.selected_bot_profile().cloned() else {
            if self.appearance_bot_id.is_some() {
                self.appearance_bot_id = None;
                self.appearance_body_id.clear();
                self.appearance_hue = None;
                self.appearance_mood = None;
                clear_edit(&mut self.appearance_image_edit);
                clear_edit(&mut self.appearance_custom_edit);
                self.appearance_error = None;
                self.appearance_saved_note = None;
                self.appearance_preview_state = None;
            }
            return;
        };
        if self.appearance_bot_id.as_deref() == Some(profile.id.as_str()) {
            return;
        }
        self.appearance_bot_id = Some(profile.id.clone());
        self.appearance_body_id = profile.appearance.body_id.clone();
        self.appearance_hue = profile.appearance.hue;
        self.appearance_mood = profile.appearance.mood.clone();
        self.appearance_image_edit.text =
            profile.appearance.image_data_url.clone().unwrap_or_default();
        let end = self.appearance_image_edit.text.len();
        self.appearance_image_edit.anchor = end;
        self.appearance_image_edit.focus = end;
        self.appearance_custom_edit.text =
            profile.appearance.custom_color.clone().unwrap_or_default();
        let cend = self.appearance_custom_edit.text.len();
        self.appearance_custom_edit.anchor = cend;
        self.appearance_custom_edit.focus = cend;
        self.appearance_saving = false;
        self.appearance_error = None;
        self.appearance_saved_note = None;
        self.appearance_preview_state = None;
    }

    /// Force the draft back to the saved profile (discards edits).
    pub fn reload_appearance_draft(&mut self) {
        self.appearance_bot_id = None;
        self.sync_appearance_draft();
    }

    /// Draft as a BotAppearance ready for UpdateBotRequest.appearance.
    pub fn appearance_draft(&self) -> BotAppearance {
        let body_id = self.appearance_body_id.trim().to_string();
        let mood = self
            .appearance_mood
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string);
        let image = self.appearance_image_edit.text.trim().to_string();
        let custom_raw = self.appearance_custom_edit.text.trim().to_ascii_lowercase();
        let custom_color = if custom_raw.is_empty() {
            None
        } else {
            Some(custom_raw)
        };
        BotAppearance {
            body_id,
            hue: self.appearance_hue,
            custom_color,
            mood,
            image_data_url: if image.is_empty() { None } else { Some(image) },
        }
    }

    /// Local validation mirroring kumo-proto BotAppearance bounds
    /// (data:image URL, at most APPEARANCE_IMAGE_MAX_CHARS chars).
    pub fn appearance_validation_error(&self) -> Option<String> {
        let img = self.appearance_image_edit.text.trim();
        if img.len() > APPEARANCE_IMAGE_MAX_CHARS {
            return Some(format!(
                "Fotoğraf çok büyük: {} karakter (üst sınır {}).",
                img.len(),
                APPEARANCE_IMAGE_MAX_CHARS
            ));
        }
        if !img.is_empty() && !img.starts_with("data:image/") {
            return Some("Fotoğraf data:image/… ile başlayan bir data URL olmalı.".to_string());
        }
        let custom = self.appearance_custom_edit.text.trim();
        if !custom.is_empty()
            && !(custom.len() == 7
                && custom.starts_with('#')
                && custom[1..].chars().all(|c| c.is_ascii_hexdigit()))
        {
            return Some("Özel renk #rrggbb biçiminde olmalı (ör. #ff6a1a).".to_string());
        }
        None
    }

    pub fn appearance_is_dirty(&self) -> bool {
        match self.selected_bot_profile() {
            Some(p) => self.appearance_draft() != p.appearance,
            None => false,
        }
    }

    /// Save the draft (worker: kumo-client update_bot with only
    /// appearance set). Invalid drafts set appearance_error locally.
    pub fn save_appearance(&mut self) {
        if let Some(err) = self.appearance_validation_error() {
            self.appearance_error = Some(err);
            self.appearance_saved_note = None;
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        // Draft must follow the selected bot even if sync was skipped.
        if self.appearance_bot_id.as_deref() != Some(bot_id.as_str()) {
            self.sync_appearance_draft();
            if let Some(err) = self.appearance_validation_error() {
                self.appearance_error = Some(err);
                return;
            }
        }
        self.appearance_saving = true;
        self.appearance_error = None;
        self.appearance_saved_note = None;
        let appearance = self.appearance_draft();
        self.send_command(UiCommand::UpdateAppearance { bot_id, appearance });
    }

    pub fn reset_appearance_to_automatic(&mut self) {
        self.appearance_body_id.clear();
        self.appearance_hue = None;
        self.appearance_mood = None;
        clear_edit(&mut self.appearance_image_edit);
        clear_edit(&mut self.appearance_custom_edit);
        self.appearance_error = None;
        self.appearance_saved_note = None;
    }

    /// Decoded photo for a bot, when its data URL decoded cleanly.
    pub fn photo_image(&self, bot_id: &str) -> Option<&rune::Image> {
        self.photo_images.get(bot_id).map(|(_, img)| img)
    }

    /// Decode (or refresh) photo avatars for every bot with a stored data
    /// URL. Runs on the poll thread: cache misses decode synchronously at
    /// avatar size; undecodable URLs simply never enter the cache and the
    /// slot falls back to the initial tile.
    pub fn sync_photo_cache(&mut self) {
        let urls: Vec<(String, String)> = self
            .bots
            .iter()
            .filter_map(|b| {
                b.appearance
                    .image_data_url
                    .as_deref()
                    .filter(|u| !u.trim().is_empty())
                    .map(|u| (b.id.clone(), u.to_string()))
            })
            .collect();
        self.photo_images.retain(|id, (len, _)| {
            urls.iter().any(|(bid, u)| bid == id && u.len() == *len)
        });
        for (bot_id, url) in urls {
            let fresh = self
                .photo_images
                .get(&bot_id)
                .map(|(len, _)| *len == url.len())
                .unwrap_or(false);
            if fresh {
                continue;
            }
            if self.photo_cache.is_none() {
                self.photo_cache = Some(crate::avatar::photo::new_cache());
            }
            if let Some(cache) = &self.photo_cache {
                if let Some(img) = crate::avatar::photo::decode_data_url(cache, &url) {
                    self.photo_images.insert(bot_id, (url.len(), img));
                }
            }
        }
    }

    /// Avatar photo picked through the file dialog: read bytes, process
    /// into the bounded data URL, store it in the draft and commit now.
    pub fn set_appearance_photo_handles(&mut self, handles: &[FileHandle]) {
        let Some(handle) = handles.first() else { return };
        if handle.size().map(|s| s > crate::avatar::photo::MAX_PICK_BYTES as u64).unwrap_or(false) {
            self.appearance_error = Some("Fotoğraf çok büyük (en fazla 32 MiB).".to_string());
            self.appearance_saved_note = None;
            return;
        }
        match handle.read_bytes() {
            Ok(bytes) => match crate::avatar::photo::process_picked_bytes(&bytes) {
                Some(url) => {
                    self.appearance_image_edit.text = url;
                    let end = self.appearance_image_edit.text.len();
                    self.appearance_image_edit.anchor = end;
                    self.appearance_image_edit.focus = end;
                    self.appearance_error = None;
                    self.commit_appearance_now();
                }
                None => {
                    self.appearance_error =
                        Some("Fotoğraf işlenemedi: desteklenmeyen veya bozuk görsel.".to_string());
                    self.appearance_saved_note = None;
                }
            },
            Err(_) => {
                self.appearance_error = Some("Fotoğraf dosyası okunamadı.".to_string());
                self.appearance_saved_note = None;
            }
        }
    }

    // Ask the worker to refresh telemetry usage (kumo-client
    // refresh_telemetry_usage, then get_telemetry). No-op while a refresh
    // is already in flight so double presses cannot stack requests.

    // -- Bot editor autosave (right panel) --
    // Text fields debounce ~700 ms (bot_edit_text arms the deadline,
    // tick_bot_edit commits when poll_app passes it); selectors, toggles
    // and steppers commit immediately via commit_bot_update. Validation
    // failures never reach the worker: they land in bot_edit.field_errors
    // under the field key and the typed value stays put for the next edit.

    fn bot_text_value(&self, field: &str) -> Option<String> {
        match field {
            "name" => Some(self.bot_edit.name.clone()),
            "model" => Some(self.bot_edit.model.clone()),
            "base_url" => Some(self.bot_edit.base_url.clone()),
            "system_prompt" => Some(self.bot_edit.system_prompt.clone()),
            "acp_command" => Some(self.bot_edit.acp_command.clone()),
            "acp_args_text" => Some(self.bot_edit.acp_args_text.clone()),
            "acp_agent" => Some(self.bot_edit.acp_agent.clone()),
            "acp_effort" => Some(self.bot_edit.acp_effort.clone()),
            "working_dir" => Some(self.bot_edit.working_dir.clone()),
            _ => None,
        }
    }

    fn bot_set_text_value(&mut self, field: &str, value: String) {
        match field {
            "name" => self.bot_edit.name = value,
            "model" => self.bot_edit.model = value,
            "base_url" => self.bot_edit.base_url = value,
            "system_prompt" => self.bot_edit.system_prompt = value,
            "acp_command" => self.bot_edit.acp_command = value,
            "acp_args_text" => self.bot_edit.acp_args_text = value,
            "acp_agent" => self.bot_edit.acp_agent = value,
            "acp_effort" => self.bot_edit.acp_effort = value,
            "working_dir" => self.bot_edit.working_dir = value,
            _ => {}
        }
    }

    fn bot_base_url_is_valid(value: &str) -> bool {
        let v = value.trim();
        if v.is_empty() {
            return true;
        }
        let Some(rest) = v
            .strip_prefix("https://")
            .or_else(|| v.strip_prefix("http://"))
        else {
            return false;
        };
        if rest.chars().any(char::is_whitespace) {
            return false;
        }
        let authority = rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        let host_port = authority.rsplit('@').next().unwrap_or(authority);
        let host = host_port.split(':').next().unwrap_or("");
        !host.is_empty()
    }

    fn bot_validation_error(&self, field: &str) -> Option<String> {
        match field {
            "name" if self.bot_edit.name.trim().is_empty() => {
                Some("İsim boş olamaz.".to_string())
            }
            "model" if self.bot_edit.model.trim().is_empty() => {
                Some("Model boş olamaz.".to_string())
            }
            "base_url" if !Self::bot_base_url_is_valid(&self.bot_edit.base_url) => Some(
                "Base URL http:// veya https:// ile başlamalı ve host içermeli.".to_string(),
            ),
            _ => None,
        }
    }

    /// Seed the autosave draft from the selected profile. On a same-bot
    /// server echo (BotUpdated) the focused text field keeps its in-progress
    /// value and delete_confirm survives; on a bot switch both reset.
    pub fn sync_bot_edit(&mut self) {
        let Some(profile) = self.selected_bot_profile().cloned() else {
            if self.bot_edit.bot_id.is_some() {
                let advanced_open = self.bot_edit.advanced_open;
                self.bot_edit = BotEditState::default();
                self.bot_edit.advanced_open = advanced_open;
            }
            return;
        };
        let old = std::mem::take(&mut self.bot_edit);
        let same_bot = old.bot_id.as_deref() == Some(profile.id.as_str());
        let focused = if same_bot { old.focused_field.clone() } else { None };
        let focused_value = focused.as_deref().and_then(|f| {
            match f {
                "name" => Some(old.name.clone()),
                "model" => Some(old.model.clone()),
                "base_url" => Some(old.base_url.clone()),
                "system_prompt" => Some(old.system_prompt.clone()),
                "acp_command" => Some(old.acp_command.clone()),
                "acp_args_text" => Some(old.acp_args_text.clone()),
                "acp_agent" => Some(old.acp_agent.clone()),
                "acp_effort" => Some(old.acp_effort.clone()),
                "working_dir" => Some(old.working_dir.clone()),
                _ => None,
            }
        });
        let cfg = profile.provider_config.clone().unwrap_or_default();
        let acp_args = cfg.acp_args.clone().unwrap_or_default();
        self.bot_edit = BotEditState {
            name: profile.name.clone(),
            role: profile.role,
            provider: profile.provider,
            model: profile.model.clone(),
            base_url: profile.base_url.clone().unwrap_or_default(),
            system_prompt: profile.system_prompt.clone(),
            enabled_plugins: profile.enabled_plugins.clone(),
            max_delegation_depth: profile.max_delegation_depth,
            wire_protocol: cfg.wire_protocol,
            acp_preset: cfg.acp_preset,
            acp_command: cfg.acp_command.clone().unwrap_or_default(),
            acp_args_text: acp_args.join(", "),
            acp_agent: cfg.acp_agent.clone().unwrap_or_default(),
            acp_effort: cfg.acp_effort.clone().unwrap_or_default(),
            acp_sandbox: cfg.acp_sandbox.unwrap_or(false),
            working_dir: cfg.working_dir.clone().unwrap_or_default(),
            advanced_open: old.advanced_open,
            focused_field: focused.clone(),
            field_errors: if same_bot { old.field_errors.clone() } else { HashMap::new() },
            delete_confirm: same_bot && old.delete_confirm,
            delete_complete: false,
            bot_pending_field: if same_bot { old.bot_pending_field.clone() } else { None },
            bot_pending_deadline: if same_bot { old.bot_pending_deadline } else { None },
            bot_id: Some(profile.id.clone()),
        };
        if let (Some(field), Some(value)) = (focused.as_deref(), focused_value) {
            self.bot_set_text_value(field, value);
        }
    }

    /// Record a text edit and (re)arm the ~700 ms debounce deadline.
    /// poll_app must call tick_bot_edit every poll for the commit to fire.
    pub fn bot_edit_text(&mut self, field: &str, value: String) {
        self.bot_set_text_value(field, value);
        self.bot_edit.focused_field = Some(field.to_string());
        self.bot_edit.bot_pending_field = Some(field.to_string());
        self.bot_edit.bot_pending_deadline =
            Some(Instant::now() + std::time::Duration::from_millis(700));
    }

    /// Immediate commit for blur/Enter: validates, then sends a
    /// single-field UpdateBotRequest (provider-config text fields go
    /// through commit_provider_config; primary switch-on uses
    /// SetPrimaryBot). Invalid values stay in the draft with the error
    /// recorded under field and no command is sent.
    pub fn bot_edit_commit(&mut self, field: &str) {
        self.bot_edit.bot_pending_deadline = None;
        self.bot_edit.bot_pending_field = Some(field.to_string());
        if let Some(err) = self.bot_validation_error(field) {
            self.bot_edit.field_errors.insert(field.to_string(), err);
            return;
        }
        match field {
            "name" => {
                let v = self.bot_edit.name.trim().to_string();
                self.commit_bot_update(field, UpdateBotRequest { name: Some(v), ..Default::default() });
            }
            "model" => {
                let v = self.bot_edit.model.trim().to_string();
                if let Some(entry_id) = self
                    .providers
                    .iter()
                    .find(|e| {
                        e.provider == self.bot_edit.provider
                            && e.acp_preset == self.bot_edit.acp_preset
                    })
                    .map(|e| e.id.clone())
                {
                    self.record_header_recent(&entry_id, &v);
                }
                // Panel/header parity: a model with a cached effort list
                // stores its default effort (provider_config commit
                // first, same order as select_header_model); a model
                // missing from the cache leaves acp_effort untouched.
                if let Some(effort) = self.draft_model_default_effort(&v) {
                    self.bot_edit.acp_effort = effort.clone();
                    if let Some(bot_id) = self.selected_bot.clone() {
                        if let Some(edit) = self
                            .form_edits
                            .get_mut(&format!("bot:{bot_id}:acp_effort"))
                        {
                            edit.text = effort;
                            let end = edit.text.len();
                            edit.anchor = end;
                            edit.focus = end;
                        }
                    }
                    self.commit_provider_config();
                }
                self.commit_bot_update(field, UpdateBotRequest { model: Some(v), ..Default::default() });
            }
            "base_url" => {
                let v = self.bot_edit.base_url.trim().to_string();
                self.commit_bot_update(field, UpdateBotRequest { base_url: Some(v), ..Default::default() });
            }
            "system_prompt" => {
                let v = self.bot_edit.system_prompt.clone();
                self.commit_bot_update(field, UpdateBotRequest { system_prompt: Some(v), ..Default::default() });
            }
            "role" => {
                let v = self.bot_edit.role;
                self.commit_bot_update(field, UpdateBotRequest { role: Some(v), ..Default::default() });
            }
            "provider" => {
                let v = self.bot_edit.provider;
                self.commit_bot_update(field, UpdateBotRequest { provider: Some(v), ..Default::default() });
            }
            "plugins" | "enabled_plugins" => {
                let v = self.bot_edit.enabled_plugins.clone();
                self.commit_bot_update(field, UpdateBotRequest { enabled_plugins: Some(v), ..Default::default() });
            }
            "delegation" | "max_delegation_depth" => {
                let v = self.bot_edit.max_delegation_depth;
                self.commit_bot_update(field, UpdateBotRequest { max_delegation_depth: Some(v), ..Default::default() });
            }
            "primary" => {
                let already = self
                    .selected_bot_profile()
                    .map(|p| p.is_primary)
                    .unwrap_or(false);
                if !already {
                    if let Some(bot_id) = self.selected_bot.clone() {
                        self.bot_edit.field_errors.remove(field);
                        self.send_command(UiCommand::SetPrimaryBot { bot_id });
                    }
                }
            }
            "appearance" => self.commit_appearance_now(),
            "provider_config" | "wire_protocol" | "acp_preset" | "acp_command"
            | "acp_args_text" | "acp_agent" | "acp_effort" | "acp_sandbox" | "working_dir" => {
                self.commit_provider_config()
            }
            _ => {}
        }
    }

    /// Immediate commit helper for selectors/toggles/steppers. A request
    /// with is_primary = Some(true) is rerouted to the dedicated
    /// SetPrimaryBot command. Name/model/base_url payloads are validated
    /// client-side first; invalid payloads record field_errors[field]
    /// and send nothing.
    pub fn commit_bot_update(&mut self, field: &str, req: UpdateBotRequest) {
        if let Some(name) = req.name.as_deref() {
            if name.trim().is_empty() {
                self.bot_edit
                    .field_errors
                    .insert(field.to_string(), "İsim boş olamaz.".to_string());
                return;
            }
        }
        if let Some(model) = req.model.as_deref() {
            if model.trim().is_empty() {
                self.bot_edit
                    .field_errors
                    .insert(field.to_string(), "Model boş olamaz.".to_string());
                return;
            }
        }
        if let Some(base_url) = req.base_url.as_deref() {
            if !Self::bot_base_url_is_valid(base_url) {
                self.bot_edit.field_errors.insert(
                    field.to_string(),
                    "Base URL http:// veya https:// ile başlamalı ve host içermeli.".to_string(),
                );
                return;
            }
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        self.bot_edit.field_errors.remove(field);
        self.bot_edit.bot_pending_field = Some(field.to_string());
        self.bot_edit.bot_pending_deadline = None;
        if req.is_primary == Some(true) {
            self.send_command(UiCommand::SetPrimaryBot { bot_id });
            return;
        }
        self.send_command(UiCommand::UpdateBot { bot_id, request: Box::new(req) });
    }

    fn provider_config_draft(&self) -> ProviderConfig {
        fn non_empty(value: &str) -> Option<String> {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        let args: Vec<String> = self
            .bot_edit
            .acp_args_text
            .split(',')
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
        ProviderConfig {
            wire_protocol: self.bot_edit.wire_protocol,
            acp_preset: self.bot_edit.acp_preset,
            acp_command: non_empty(&self.bot_edit.acp_command),
            acp_args: if args.is_empty() { None } else { Some(args) },
            acp_agent: non_empty(&self.bot_edit.acp_agent),
            acp_effort: non_empty(&self.bot_edit.acp_effort),
            acp_sandbox: Some(self.bot_edit.acp_sandbox),
            working_dir: non_empty(&self.bot_edit.working_dir),
        }
    }

    /// Build the full ProviderConfig from the draft fields and commit it
    /// under the provider_config error key.
    pub fn commit_provider_config(&mut self) {
        let cfg = self.provider_config_draft();
        self.commit_bot_update(
            "provider_config",
            UpdateBotRequest { provider_config: Some(cfg), ..Default::default() },
        );
    }

    /// Autosave the appearance draft now (existing save_appearance path);
    /// validation/server errors also mirror into field_errors["appearance"].
    pub fn commit_appearance_now(&mut self) {
        self.bot_edit.bot_pending_field = Some("appearance".to_string());
        self.bot_edit.bot_pending_deadline = None;
        self.save_appearance();
        if let Some(err) = self.appearance_error.clone() {
            self.bot_edit
                .field_errors
                .insert("appearance".to_string(), err);
        }
    }

    /// Fire the debounced commit once its deadline has passed. Must be
    /// called every poll from poll_app (lib.rs, after poll_client).
    pub fn tick_bot_edit(&mut self) {
        let Some(field) = self.bot_edit.bot_pending_field.clone() else {
            return;
        };
        let due = matches!(self.bot_edit.bot_pending_deadline.as_ref(), Some(d) if Instant::now() >= *d);
        if due {
            self.bot_edit_commit(&field);
        }
    }

    /// Load the live model list for the selected bot into the
    /// provider_models cache under rail_id ("bot:{bot_id}"), reusing the
    /// LoadProviderModels worker command with the draft provider/model.
    pub fn request_bot_models(&mut self, rail_id: &str) {
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Modeller yükleniyor…") {
            return;
        }
        let base_url = {
            let trimmed = self.bot_edit.base_url.trim().to_string();
            if trimmed.is_empty() { None } else { Some(trimmed) }
        };
        let model = {
            let trimmed = self.bot_edit.model.trim().to_string();
            if trimmed.is_empty() { None } else { Some(trimmed) }
        };
        self.send_command(UiCommand::LoadProviderModels {
            rail_id: rail_id.to_string(),
            provider: self.bot_edit.provider,
            acp_preset: self.bot_edit.acp_preset,
            base_url,
            bot_id: Some(bot_id),
            model,
        });
    }

    pub fn request_bot_delete(&mut self, mode: BotDeleteMode) {
        if self.bot_delete_inflight {
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        self.bot_delete_inflight = true;
        self.bot_edit.field_errors.remove("delete");
        self.send_command(UiCommand::DeleteBot { bot_id, mode });
    }

    pub fn request_archived_bot_delete(&mut self, bot_id: &str) {
        self.archived_delete_confirm = None;
        self.archived_error = None;
        self.send_command(UiCommand::DeleteArchivedBot {
            bot_id: bot_id.to_string(),
        });
    }

    pub fn refresh_archived_bots(&mut self) {
        self.archived_requested = true;
        self.archived_error = None;
        self.send_command(UiCommand::LoadArchivedBots);
    }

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

    /// Alias-tolerant match for model palette items: separators are
    /// ignored and a trailing "1m" context suffix ("opus 1m") matches
    /// the bare model id.
    fn palette_model_alias_matches(item: &PaletteItem, query: &str) -> bool {
        let PaletteAction::SelectModel(_, model_id) = &item.action else {
            return false;
        };
        let norm = |s: &str| {
            s.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        };
        let q = norm(query);
        if q.is_empty() {
            return false;
        }
        let core = q.strip_suffix("1m").unwrap_or(&q);
        if core.is_empty() {
            return false;
        }
        norm(model_id).contains(core)
    }

    pub fn palette_items(&self) -> Vec<PaletteItem> {
        let mut items = vec![
            PaletteItem {
                label: "Yeni sohbet".to_string(),
                hint: "Ctrl+K".to_string(),
                action: PaletteAction::NewChat,
            },
            PaletteItem {
                label: if self.right_panel_open {
                    "Sağ paneli kapat".to_string()
                } else {
                    "Sağ paneli aç".to_string()
                },
                hint: String::new(),
                action: PaletteAction::ToggleRightPanel,
            },
            PaletteItem {
                label: "Yeniden bağlan".to_string(),
                hint: self.connection.label().to_string(),
                action: PaletteAction::Reconnect,
            },
        ];
        for b in &self.bots {
            items.push(PaletteItem {
                label: format!("Bota git: {}", b.name),
                hint: b.model.clone(),
                action: PaletteAction::SwitchBot(b.id.clone()),
            });
        }
        // Model picks: recents first, then the current provider's cached
        // models (capped); alias matching below handles "opus 1m" style
        // queries that plain substring search would miss.
        let mut model_keys: Vec<(String, String)> = Vec::new();
        for (entry_id, model_id) in &self.header_recents {
            model_keys.push((entry_id.clone(), model_id.clone()));
        }
        if let Some(profile) = self.selected_bot_profile() {
            let preset = profile
                .provider_config
                .clone()
                .unwrap_or_default()
                .acp_preset;
            if let Some(entry) = self
                .providers
                .iter()
                .find(|e| e.provider == profile.provider && e.acp_preset == preset)
            {
                if let Some(models) = self.provider_models.get(&entry.id) {
                    for m in models.iter().take(12) {
                        let key = (entry.id.clone(), m.id.clone());
                        if !model_keys.contains(&key) {
                            model_keys.push(key);
                        }
                    }
                }
            }
        }
        for (entry_id, model_id) in model_keys.into_iter().take(16) {
            let hint = self
                .providers
                .iter()
                .find(|e| e.id == entry_id)
                .map(|e| e.label.clone())
                .unwrap_or_default();
            items.push(PaletteItem {
                label: format!("Model: {model_id}"),
                hint,
                action: PaletteAction::SelectModel(entry_id, model_id),
            });
        }
        if let Some(id) = self.selected_bot.clone() {
            if let Some(p) = self.selected_bot_profile() {
                items.push(PaletteItem {
                    label: format!("Botu düzenle: {}", p.name),
                    hint: "Sağ panel".to_string(),
                    action: PaletteAction::OpenBotPanel,
                });
                items.push(PaletteItem {
                    label: format!("Konuşmayı temizle: {}", p.name),
                    hint: "Onay ister".to_string(),
                    action: PaletteAction::ClearChat(id),
                });
            }
        }
        for tab in RailTab::ALL {
            items.push(PaletteItem {
                label: format!("Sekme: {}", tab.label()),
                hint: "Faz 3".to_string(),
                action: PaletteAction::GoTab(tab),
            });
        }
        let q = self.palette_query.trim().to_lowercase();
        if q.is_empty() {
            return items;
        }
        items
            .into_iter()
            .filter(|it| {
                it.label.to_lowercase().contains(&q)
                    || it.hint.to_lowercase().contains(&q)
                    || Self::palette_model_alias_matches(it, &q)
            })
            .collect()
    }

    pub fn palette_move(&mut self, down: bool) {
        let n = self.palette_items().len();
        if n == 0 {
            self.palette_selected = 0;
            return;
        }
        if down {
            self.palette_selected = (self.palette_selected + 1).min(n - 1);
        } else {
            self.palette_selected = self.palette_selected.saturating_sub(1);
        }
    }

    pub fn palette_run(&mut self, index: usize) {
        let items = self.palette_items();
        let Some(item) = items.get(index) else {
            return;
        };
        let action = item.action.clone();
        self.palette_open = false;
        clear_edit(&mut self.palette_edit);
        self.palette_query.clear();
        self.palette_selected = 0;
        match action {
            PaletteAction::SwitchBot(id) => self.select_bot(&id),
            PaletteAction::NewChat => {
                self.tab = RailTab::Chat;
                
            }
            PaletteAction::ToggleRightPanel => self.right_panel_open = !self.right_panel_open,
            PaletteAction::OpenBotPanel => {
                self.right_panel_open = true;
                self.right_panel_tab = 0;
            }
            PaletteAction::Reconnect => {
                self.connection = ConnectionStatus::Connecting;
                self.send_command(UiCommand::Reconnect);
            }
            PaletteAction::ClearChat(id) => self.clear_confirm_bot = Some(id),
            PaletteAction::GoTab(tab) => self.tab = tab,
            PaletteAction::SelectModel(entry_id, model_id) => {
                self.select_header_model(&entry_id, &model_id)
            }
        }
    }

    pub fn toggle_worked(&mut self, msg_id: &str) {
        if !self.worked_open.remove(msg_id) {
            self.worked_open.insert(msg_id.to_string());
        }
    }

    pub fn toggle_approval_details(&mut self, approval_id: &str) {
        if !self.approval_details_open.remove(approval_id) {
            self.approval_details_open.insert(approval_id.to_string());
        }
    }

    /// Synthetic demo data for headless snapshots. Not product data.
    pub fn load_demo(&mut self) {
        self.bots = vec![demo_bot("bot-1", "Araştırmacı", true), demo_bot("bot-2", "Yazıcı", false)];
        self.selected_bot = Some("bot-1".to_string());
        self.sync_appearance_draft();
        self.sync_bot_edit();
        self.connection = ConnectionStatus::Live;
        let fence = String::from_utf8(vec![96u8; 3]).unwrap_or_default();
        let md2 = format!(
            "İşte özet tablo:\n\n| Konu | Durum |\n| --- | --- |\n| ğşÜü | hazır |\n| İı | hazır |\n\n{fence}rust\nfn main() {{ println!(\"sağlam\"); }}\n{fence}"
        );
        self.messages = vec![
            ChatMsg {
                id: "m1".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::User,
                text: "ĞŞİı test mesajı: özet tablo ve kod bloğu içeren bir cevap hazırla.".to_string(),
                streaming: false,
                turn_id: None,
                tools: Vec::new(),
                worked_secs: None,
                summary: None,
                attachments: Vec::new(),
                created_at: "2026-12-09T09:12:00".to_string(),
                send_error: None,
            },
            ChatMsg {
                id: "m2".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::Assistant,
                text: md2,
                streaming: false,
                turn_id: Some("t1".to_string()),
                tools: vec![ToolLine {
                    name: "shell".to_string(),
                    target: "cargo test -p kumo-proto".to_string(),
                    output: "test result: ok".to_string(),
                    is_error: false,
                    done: true,
                }],
                worked_secs: Some(12),
                summary: Some("26 ileti arşivlendi".to_string()),
                attachments: Vec::new(),
                created_at: "2026-12-09T09:12:20".to_string(),
                send_error: None,
            },
            ChatMsg {
                id: "m3".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::Assistant,
                text: "Akış devam ediyor: ".to_string(),
                streaming: true,
                turn_id: Some("t2".to_string()),
                tools: Vec::new(),
                worked_secs: None,
                summary: None,
                attachments: Vec::new(),
                created_at: "2026-12-09T09:15:00".to_string(),
                send_error: None,
            },
        ];
        self.approvals = vec![ApprovalRequest {
            id: "a1".to_string(),
            bot_id: Some("bot-1".to_string()),
            kind: kumo_proto::ApprovalKind::ShellExec,
            summary: "Test komutu çalıştırılsın mı?".to_string(),
            payload: serde_json::Value::String("cargo test -p kumo-proto".to_string()),
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: "2026-12-09T09:14:00".to_string(),
        }];
        self.usage = Some(TelemetrySummary {
            total_prompt_tokens: 128_400,
            total_completion_tokens: 42_150,
            total_cached_tokens: 8_900,
            estimated_cost_usd: 1.84,
            cost_unknown_records: 3,
            estimated_usage_records: 1,
            quota: Some(QuotaSummary {
                remaining_percentage: Some(64.0),
                used: Some(36),
                size: Some(100),
                reset_at: Some("2026-12-16T09:00:00".to_string()),
                is_unlimited: false,
                source: "copilot".to_string(),
            }),
            providers: vec![ProviderUsageSummary {
                rail_id: "copilot_sdk".to_string(),
                windows: vec![
                    QuotaWindowSummary {
                        label: "monthly".to_string(),
                        remaining_percentage: Some(64.0),
                        used: Some(36),
                        size: Some(100),
                        reset_at: Some("2026-12-16T09:00:00".to_string()),
                        is_unlimited: false,
                    },
                    QuotaWindowSummary {
                        label: "5h".to_string(),
                        remaining_percentage: Some(18.0),
                        used: Some(82),
                        size: Some(100),
                        reset_at: Some("2026-12-09T14:00:00".to_string()),
                        is_unlimited: false,
                    },
                ],
                total_prompt_tokens: 128_400,
                total_completion_tokens: 42_150,
                total_cached_tokens: 8_900,
                estimated_cost_usd: Some(1.84),
                wallet_usd: None,
                today_requests: Some(27),
                estimated: true,
                observed_at: Some("2026-12-09T09:12:00".to_string()),
            }],
            active_bots: 2,
            active_plugins: 1,
        });
        self.busy_bot = Some("bot-1".to_string());
        self.busy_turn = Some("t2".to_string());
        self.panels = vec![demo_panel()];
        self.selected_panel = Some("demo-panel".to_string());
        self.panels_loading = false;
        self.ensure_panel_form_edits();
        self.plugins = vec![
            PluginSummary {
                id: "sample-status-panel".to_string(),
                name: "Örnek Durum Paneli".to_string(),
                version: "0.1.0".to_string(),
                description: Some("Durum paneli demosu.".to_string()),
                status: PluginStatus::Active,
                permissions: PluginPermissions::default(),
                limits: Default::default(),
                registered_tools: vec!["status.panel".to_string()],
                registered_panels: vec!["status".to_string()],
                error_message: None,
                loaded_at: Some("2026-12-09T09:00:00".to_string()),
            },
            PluginSummary {
                id: "channel-telegram".to_string(),
                name: "Telegram Kanalı".to_string(),
                version: "0.2.0".to_string(),
                description: Some("Onay bekleyen eklenti demosu.".to_string()),
                status: PluginStatus::PendingApproval,
                permissions: PluginPermissions::default(),
                limits: Default::default(),
                registered_tools: Vec::new(),
                registered_panels: Vec::new(),
                error_message: None,
                loaded_at: None,
            },
            PluginSummary {
                id: "broken-demo".to_string(),
                name: "Bozuk Örnek".to_string(),
                version: "0.1.0".to_string(),
                description: None,
                status: PluginStatus::Error,
                permissions: PluginPermissions::default(),
                limits: Default::default(),
                registered_tools: Vec::new(),
                registered_panels: Vec::new(),
                error_message: Some("demo hata iletisi".to_string()),
                loaded_at: Some("2026-12-09T09:01:00".to_string()),
            },
        ];
        self.plugins_requested = true;
        self.plugin_logs = vec![
            PluginLogEntry {
                plugin_id: "sample-status-panel".to_string(),
                level: "info".to_string(),
                message: "Panel kaydedildi.".to_string(),
                created_at: "2026-12-09T09:05:00".to_string(),
            },
            PluginLogEntry {
                plugin_id: "broken-demo".to_string(),
                level: "error".to_string(),
                message: "demo hata günlüğü".to_string(),
                created_at: "2026-12-09T09:06:00".to_string(),
            },
        ];
        self.sync_appearance_draft();
        self.rebuild_timeline();
    }

    /// Timed in-scene measurement: applies 20k lines in chunks through
    /// apply_text_delta, then records wall times in bench_note for the lead
    /// to read from --tree/--snap. Render cost is measured externally
    /// (see design/measurements.md).
    pub fn run_bench_20k(&mut self) {
        self.load_demo();
        self.messages.retain(|m| m.id != "m3");
        self.busy_bot = None;
        self.busy_turn = None;
        let mut src = String::with_capacity(20_000 * 24);
        for i in 0..20_000u32 {
            src.push_str(&format!("Satır {i}: streaming markdown gövdesi ğşİı.\n"));
        }
        let started = Instant::now();
        let mut chunks = 0u32;
        for piece in src.as_bytes().chunks(97) {
            let delta = String::from_utf8_lossy(piece);
            self.apply_text_delta("bot-1", "bench", &delta);
            chunks += 1;
        }
        let applied = started.elapsed();
        let started = Instant::now();
        self.rebuild_timeline();
        let rebuilt = started.elapsed();
        self.bench_note = Some(format!(
            "bench20k: {chunks} chunk, delta-apply {applied:?}, rebuild {rebuilt:?}"
        ));
        self.busy_bot = None;
        self.busy_turn = None;
        self.rebuild_timeline();
    }

    pub fn selected_panel(&self) -> Option<&UiPanel> {
        let id = self.selected_panel.as_deref()?;
        self.panels.iter().find(|p| p.id == id)
    }

    pub fn select_panel(&mut self, panel_id: &str) {
        if self.panels.iter().any(|p| p.id == panel_id) {
            self.selected_panel = Some(panel_id.to_string());
            self.panel_error = None;
            self.panel_notice = None;
            self.ensure_panel_form_edits();
        }
    }

    pub fn request_panels_load(&mut self) {
        if self.panels_loading {
            return;
        }
        self.panels_loading = true;
        self.panel_error = None;
        self.send_command(UiCommand::LoadPanels);
    }

    pub fn dispatch_panel_action(
        &mut self,
        panel_id: String,
        action_id: String,
        payload: serde_json::Value,
    ) {
        if self.panels_busy {
            return;
        }
        self.panels_busy = true;
        self.panel_error = None;
        self.panel_notice = None;
        self.send_command(UiCommand::PanelAction { panel_id, action_id, payload });
    }

    /// Create a TextEdit for every form field in every loaded panel that
    /// does not have one yet (seeded from UiFormField::default_value).
    /// Existing edits are never reset, so a server refresh keeps typed text.
    pub fn ensure_panel_form_edits(&mut self) {
        let mut pending: Vec<(String, String)> = Vec::new();
        for panel in &self.panels {
            collect_form_defaults(&panel.id, &panel.blocks, &mut pending);
        }
        for (key, default) in pending {
            self.form_edits.entry(key).or_insert_with(|| TextEdit::new(default));
        }
    }

    fn upsert_panel(&mut self, panel: UiPanel) {
        if let Some(i) = self.panels.iter().position(|p| p.id == panel.id) {
            self.panels[i] = panel;
        } else {
            self.panels.push(panel);
        }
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

    pub fn send_command(&self, cmd: UiCommand) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    /// Settings screen: first-entry load (Daemon health+cursor, MCP
    /// servers, Vault keys) via worker commands; later refreshes are
    /// explicit buttons in settings.rs.
    pub fn ensure_settings_loaded(&mut self) {
        if self.settings_requested {
            return;
        }
        self.settings_requested = true;
        self.daemon_loading = true;
        self.mcp_loading = true;
        self.vault_loading = true;
        self.send_command(UiCommand::LoadDaemonStatus);
        self.send_command(UiCommand::LoadMcpServers);
        self.send_command(UiCommand::LoadVaultKeys);
        if !self.archived_requested {
            self.archived_requested = true;
            self.send_command(UiCommand::LoadArchivedBots);
        }
    }

    pub fn apply_daemon_base_url(&mut self) {
        let base_url = self.daemon_base_url_edit.text.trim().to_string();
        if base_url.is_empty() {
            self.daemon_error = Some("Base URL boş olamaz.".to_string());
            return;
        }
        self.daemon_error = None;
        self.daemon_loading = true;
        self.send_command(UiCommand::SetDaemonBaseUrl { base_url });
    }

    pub fn save_vault_key(&mut self) {
        if self.vault_saving {
            return;
        }
        let key_name = self.vault_name_edit.text.trim().to_string();
        let secret_value = self.vault_secret_edit.text.clone();
        if key_name.is_empty() || secret_value.is_empty() {
            self.vault_error = Some("Anahtar adı ve gizli değer gerekli.".to_string());
            return;
        }
        self.vault_saving = true;
        self.vault_error = None;
        self.vault_saved_note = None;
        self.send_command(UiCommand::SetVaultKey { key_name, secret_value });
    }

    pub fn toggle_mcp_expanded(&mut self, id: &str) {
        if !self.mcp_expanded.remove(id) {
            self.mcp_expanded.insert(id.to_string());
        }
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
                // First header-menu open from the Chat tab: the catalog
                // just landed, so fill the open menu's groups now.
                if self.header_model_menu_open {
                    self.queue_header_model_loads();
                }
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
            }
            ClientEvent::ProviderInstallDone { rail_id, response } => {
                self.provider_busy.remove(&rail_id);
                if let Some(err) = &response.error {
                    self.provider_errors
                        .insert(rail_id.clone(), err.clone());
                }
                self.provider_install_results.insert(rail_id, response);
            }
            ClientEvent::ProviderTestDone { rail_id, response } => {
                self.provider_busy.remove(&rail_id);
                self.provider_test_status
                    .insert(rail_id.clone(), (response.ok, now_hhmm()));
                self.provider_test_results.insert(rail_id, response);
            }
            ClientEvent::ProviderModelsLoaded { rail_id, models } => {
                self.provider_busy.remove(&rail_id);
                self.provider_models_open.insert(rail_id.clone());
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
                self.provider_models.insert(rail_id, models);
            }
            ClientEvent::ProviderVaultDone { rail_id, .. } => {
                self.provider_busy.remove(&rail_id);
            }
            ClientEvent::ProviderActionFailed { rail_id, message } => {
                match rail_id {
                    Some(rail_id) => {
                        self.provider_busy.remove(&rail_id);
                        self.provider_errors.insert(rail_id, message);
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

    /// Bots ticked live each poll: the selected bot, the busy bot and
    /// every bot with a pending approval (deduped, selection first).
    fn tick_target_bot_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let push = |id: &str, out: &mut Vec<String>| {
            if !out.iter().any(|x| x == id) {
                out.push(id.to_string());
            }
        };
        if let Some(id) = &self.selected_bot {
            push(id, &mut out);
        }
        if let Some(id) = &self.busy_bot {
            push(id, &mut out);
        }
        for a in &self.approvals {
            if a.status == ApprovalStatus::Pending {
                if let Some(id) = &a.bot_id {
                    push(id, &mut out);
                }
            }
        }
        out
    }

    /// Advance live avatars one poll step. Called from poll_app only
    /// (never from view): view reads live_poses as-is. Ticks the selected
    /// bot, the busy bot and bots with pending approvals; pointer gaze
    /// applies to the selected bot only (root + slot handlers in
    /// main::view / bot_list::avatar_slot_pose store the window pointer
    /// and per-bot boxes; cleared when either is unknown). A
    /// Thinking/Working -> Idle edge stamps a 4 s Done pulse
    /// (avatar_done_until). Returns true only when a pose meaningfully
    /// changed (any field > 1e-3) or a (state, mood) spring is still
    /// blending, so an idle poll issues no view commit.
    pub fn tick_live_avatars(&mut self, now_secs: f64) -> bool {
        use crate::avatar::definition::AvatarMood;

        let dt = (now_secs - self.last_poll_secs).clamp(0.0, 0.1);
        self.last_poll_secs = now_secs;
        self.sync_reduced_motion_from_view();
        self.sync_photo_cache();
        let reduced = self.effective_reduced_motion();
        let mut any_changed = false;
        for bot_id in self.tick_target_bot_ids() {
            let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
                continue;
            };
            // Done pulse on the busy -> idle edge; re-derive so this
            // frame already renders Done.
            let computed = crate::bot_list::bot_avatar_state(&bot, self);
            let prev_state = self.avatar_last_state.get(&bot_id).copied();
            let effective_state = if avatar_done_pulse(prev_state, computed) {
                self.avatar_done_until.insert(bot_id.clone(), now_secs + 4.0);
                crate::bot_list::bot_avatar_state(&bot, self)
            } else {
                computed
            };
            self.avatar_last_state.insert(bot_id.clone(), effective_state);
            let body_id = if bot.appearance.body_id.is_empty() {
                None
            } else {
                Some(bot.appearance.body_id.as_str())
            };
            let def = crate::avatar::definition::resolve_body(body_id);
            let mood = AvatarMood::resolve(bot.appearance.mood.as_deref());
            // Take the avatar out so tick_live_avatar can read &AppState
            // facts (bot_avatar_state) without a borrow conflict, then
            // put it back. Seed is per bot+body (WP-B new_for_bot contract).
            let mut live = self.live_avatars.remove(&bot_id).unwrap_or_else(|| {
                crate::avatar::live::LiveAvatar::new_for_bot(&bot_id, &def.id, mood, now_secs)
            });
            live.reduced_motion = reduced;
            if self.selected_bot.as_deref() == Some(bot_id.as_str()) {
                match (self.pointer_window, self.avatar_boxes.get(&bot_id).copied()) {
                    (Some(pointer), Some(box_)) => {
                        let gaze = live.gaze_for_pointer(&def, pointer, box_);
                        live.set_pointer_gaze(Some(gaze));
                    }
                    _ => live.clear_pointer(),
                }
            } else {
                live.clear_pointer();
            }
            let prev_pose = self.live_poses.get(&bot_id).copied();
            let pose =
                crate::bot_list::tick_live_avatar(&mut live, &bot, self, now_secs, dt as f32);
            let changed = live.is_blending()
                || match &prev_pose {
                    None => true,
                    Some(prev) => pose_changed(prev, &pose),
                };
            self.live_poses.insert(bot_id.clone(), pose);
            self.live_avatars.insert(bot_id, live);
            any_changed = any_changed || changed;
        }
        any_changed
    }
}

/// Done pulse edge: a busy look (Thinking/Working) settling into Idle
/// stamps the 4 s Done window in tick_live_avatars.
pub fn avatar_done_pulse(prev: Option<AvatarState>, computed: AvatarState) -> bool {
    computed == AvatarState::Idle
        && matches!(prev, Some(AvatarState::Thinking) | Some(AvatarState::Working))
}

/// Pose equality at epsilon: every rendered field within 1e-3 counts as
/// unchanged (idle-stop for the poll tick).
pub fn pose_changed(a: &crate::avatar::motion::Pose, b: &crate::avatar::motion::Pose) -> bool {
    const EPS: f32 = 1e-3;
    (a.gaze_x - b.gaze_x).abs() > EPS
        || (a.gaze_y - b.gaze_y).abs() > EPS
        || (a.blink - b.blink).abs() > EPS
        || (a.squint_l - b.squint_l).abs() > EPS
        || (a.squint_r - b.squint_r).abs() > EPS
        || (a.eyes.arc - b.eyes.arc).abs() > EPS
        || (a.eyes.slit - b.eyes.slit).abs() > EPS
        || (a.dots - b.dots).abs() > EPS
        || (a.bang - b.bang).abs() > EPS
        || (a.mouth - b.mouth).abs() > EPS
        || (a.lift - b.lift).abs() > EPS
        || (a.ribbon_working - b.ribbon_working).abs() > EPS
        || (a.ribbon_done - b.ribbon_done).abs() > EPS
}

/// State key for one SDUI form field edit: `{panel_id}:{field_name}`.
pub fn panel_form_key(panel_id: &str, field_name: &str) -> String {
    format!("{panel_id}:{field_name}")
}

fn collect_form_defaults(panel_id: &str, blocks: &[UiBlock], out: &mut Vec<(String, String)>) {
    for block in blocks {
        match block {
            UiBlock::Card { children, .. } => collect_form_defaults(panel_id, children, out),
            UiBlock::Form { fields, .. } => {
                for field in fields {
                    out.push((
                        panel_form_key(panel_id, &field.name),
                        field.default_value.clone().unwrap_or_default(),
                    ));
                }
            }
            _ => {}
        }
    }
}

/// Extracts the plain reasoning text from a thought tool call's JSON
/// arguments (`{"summary": "..."}`); falls back to the raw target.
fn thought_summary(target: &str) -> String {
    serde_json::from_str::<serde_json::Value>(target)
        .ok()
        .and_then(|v| v.get("summary").and_then(|s| s.as_str()).map(str::to_string))
        .unwrap_or_else(|| target.to_string())
}

fn dto_to_msg(d: MessageDto) -> ChatMsg {
    ChatMsg {
        id: d.id.clone(),
        bot_id: d.bot_id.clone(),
        role: d.role,
        text: d.content_text.clone(),
        streaming: false,
        turn_id: None,
        tools: d
            .tool_calls
            .iter()
            .map(|t| {
                if t.name == "thought" {
                    ToolLine {
                        name: t.name.clone(),
                        target: String::new(),
                        output: thought_summary(&t.arguments.to_string()),
                        is_error: false,
                        done: true,
                    }
                } else {
                    ToolLine {
                        name: t.name.clone(),
                        target: t.arguments.to_string(),
                        output: String::new(),
                        is_error: false,
                        done: true,
                    }
                }
            })
            .collect(),
        worked_secs: None,
        summary: None,
        attachments: d.attachments.clone(),
        created_at: d.created_at.clone(),
        send_error: None,
    }
}

/// Day separator label in Turkish locale (design/spec.md:166: date formats
/// are produced with the Turkish locale, never a fixed ISO pattern).
/// "2026-12-10T16:19:00" -> "10 Aralık 2026"; unparsable input falls back
/// to the raw first 10 characters.
pub fn day_label(ts: &str) -> String {
    const AY_ADLARI: [&str; 12] = [
        "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz",
        "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık",
    ];
    let raw = ts.get(..10).unwrap_or("");
    let mut parts = raw.split('-');
    let (y, m, d) = (parts.next(), parts.next(), parts.next());
    match (y, m, d) {
        (Some(y), Some(m), Some(d)) if m.len() == 2 && d.len() == 2 => {
            // Turkish style drops the leading zero on the day: "9 Aralık 2026".
            match (m.parse::<usize>(), d.parse::<u32>()) {
                (Ok(mi), Ok(dn)) if (1..=12).contains(&mi) => {
                    format!("{dn} {} {y}", AY_ADLARI[mi - 1])
                }
                _ => raw.to_string(),
            }
        }
        _ => raw.to_string(),
    }
}

pub fn time_label(ts: &str) -> String {
    if ts.len() >= 16 {
        ts.get(11..16).unwrap_or("").to_string()
    } else {
        String::new()
    }
}

fn format_micro_price(micro: u64) -> String {
    format!("${}.{:02}", micro / 1_000_000, (micro % 1_000_000) / 10_000)
}

/// Price suffix for a model row (" · $1.50/$6.00"), empty when the
/// endpoint reported no pricing — prices are never estimated.
/// Shared model-search matcher for the header menu and the provider
/// card: id + display_name case-insensitive substring, plus an alias
/// pass where separators are ignored ("gpt5" finds "gpt-5"). An empty
/// query matches everything.
pub fn model_search_matches(model_id: &str, display_name: Option<&str>, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    if model_id.to_lowercase().contains(&query) {
        return true;
    }
    if display_name.is_some_and(|n| n.to_lowercase().contains(&query)) {
        return true;
    }
    let norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let q = norm(&query);
    !q.is_empty() && norm(model_id).contains(&q)
}

pub fn model_price_suffix(info: &ProviderModelInfo) -> String {
    match (
        info.price_input_micro_per_mtok,
        info.price_output_micro_per_mtok,
    ) {
        (Some(input), Some(output)) => {
            format!(" · {}/{}", format_micro_price(input), format_micro_price(output))
        }
        (Some(input), None) => format!(" · {}/…", format_micro_price(input)),
        (None, Some(output)) => format!(" · …/{}", format_micro_price(output)),
        (None, None) => String::new(),
    }
}

/// Capability suffix for a model row, empty when nothing is reported.
pub fn model_capability_suffix(info: &ProviderModelInfo) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if info.supports_vision == Some(true) {
        parts.push("görüntü");
    }
    if info.supports_tools == Some(true) {
        parts.push("araç");
    }
    if info.supports_reasoning || !info.supported_efforts.is_empty() {
        parts.push("düşünme");
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" · {}", parts.join(" · "))
    }
}

fn now_hhmm() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let iso = js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default();
        iso.get(11..16).unwrap_or_default().to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Local::now().format("%H:%M").to_string()
    }
}

fn now_stamp() -> String {
    // Optimistic local rows must carry a real stamp: the timeline groups
    // and sorts by `created_at`, and server history uses UTC RFC3339, so
    // mint the same shape here. The old fixed demo stamp grouped every
    // live message under the demo day.
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Utc::now().to_rfc3339()
    }
}

fn demo_bot(id: &str, name: &str, primary: bool) -> BotProfile {
    BotProfile {
        id: id.to_string(),
        name: name.to_string(),
        role: BotRole::Primary,
        provider: ProviderKind::OpenAiCompat,
        model: "demo-model".to_string(),
        base_url: None,
        provider_config: None,
        system_prompt: String::new(),
        is_primary: primary,
        enabled_plugins: Vec::new(),
        max_delegation_depth: 1,
        appearance: BotAppearance {
            body_id: "cloud".to_string(),
            hue: None,
            custom_color: None,
            mood: None,
            image_data_url: None,
        },
        created_at: "2026-12-09T09:00:00".to_string(),
        updated_at: "2026-12-09T09:12:00".to_string(),
    }
}

/// Demo SDUI panel covering all eight UiBlock variants (task-28), for
/// headless snapshots of the Panels tab. Not product data.
fn demo_panel() -> UiPanel {
    UiPanel {
        id: "demo-panel".to_string(),
        plugin_id: "demo".to_string(),
        title: "Örnek Panel".to_string(),
        updated_at: "2026-12-10T00:20:00".to_string(),
        blocks: vec![
            UiBlock::Card {
                title: "Genel Bakış".to_string(),
                subtitle: Some("SDUI demo içeriği".to_string()),
                children: vec![
                    UiBlock::Stat {
                        label: "Aktif görev".to_string(),
                        value: "12".to_string(),
                        hint: Some("bugün".to_string()),
                        tone: Some(UiBadgeTone::Success),
                    },
                    UiBlock::Badge {
                        label: "Hazır".to_string(),
                        tone: UiBadgeTone::Success,
                    },
                    UiBlock::Markdown {
                        content: "**Kalın** metin ve liste:\n\n- elma\n- armut".to_string(),
                    },
                ],
            },
            UiBlock::List {
                items: vec!["Birinci madde".to_string(), "İkinci madde".to_string()],
                ordered: true,
            },
            UiBlock::Table {
                headers: vec!["Konu".to_string(), "Durum".to_string()],
                rows: vec![
                    vec!["Rapor".to_string(), "Tamam".to_string()],
                    vec!["Yedek".to_string(), "Bekliyor".to_string()],
                ],
            },
            UiBlock::Form {
                action_id: "demo_save".to_string(),
                submit_label: "Kaydet".to_string(),
                fields: vec![
                    UiFormField {
                        name: "title".to_string(),
                        label: "Başlık".to_string(),
                        field_type: "text".to_string(),
                        placeholder: Some("Başlık yazın".to_string()),
                        default_value: Some("Demo başlık".to_string()),
                        required: true,
                        options: Vec::new(),
                    },
                    UiFormField {
                        name: "kind".to_string(),
                        label: "Tür".to_string(),
                        field_type: "select".to_string(),
                        placeholder: None,
                        default_value: None,
                        required: false,
                        options: vec!["Günlük".to_string(), "Önemli".to_string()],
                    },
                ],
            },
            UiBlock::Button {
                action_id: "demo_refresh".to_string(),
                label: "Yenile".to_string(),
                tone: Some(UiBadgeTone::Info),
                payload: Some(serde_json::json!({"src": "demo"})),
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uploaded_dto() -> AttachmentDto {
        AttachmentDto {
            id: "att-1".to_string(),
            bot_id: Some("bot-1".to_string()),
            message_id: None,
            filename: "rapor.pdf".to_string(),
            rel_path: "artifacts/uploads/att-1/rapor.pdf".to_string(),
            content_type: Some("application/pdf".to_string()),
            size_bytes: 3,
            created_at: String::new(),
        }
    }

    #[test]
    fn file_only_send_waits_for_ready_upload_then_sends() {
        let mut s = AppState::new();
        s.load_demo();
        s.busy_bot = None;
        s.busy_turn = None;
        let before = s.messages.len();

        s.attach_bytes("rapor.pdf", Some("application/pdf"), b"PDF".to_vec());
        assert!(s.draft_has_pending_attachment());
        let local_id = s.draft_attachments[0].local_id.clone();

        // Pending uploads block the send entirely.
        s.send_or_queue_draft();
        assert_eq!(s.messages.len(), before);
        assert_eq!(s.draft_attachments.len(), 1);

        s.apply_upload_finished(&local_id, Ok(uploaded_dto()));
        assert!(s.draft_has_ready_attachment());
        assert!(!s.draft_has_pending_attachment());

        // Empty text + one ready attachment sends a file-only message.
        s.send_or_queue_draft();
        assert!(s.draft_attachments.is_empty());
        assert_eq!(s.messages.len(), before + 1);
        let sent = s.messages.last().expect("sent message");
        assert!(sent.text.is_empty());
        assert_eq!(sent.attachments.len(), 1);
        assert_eq!(sent.attachments[0].id, "att-1");
    }

    #[test]
    fn failed_upload_can_be_retried_and_removed() {
        let mut s = AppState::new();
        s.load_demo();
        s.busy_bot = None;
        s.busy_turn = None;
        s.attach_bytes("x.bin", None, vec![1, 2]);
        let local_id = s.draft_attachments[0].local_id.clone();
        s.apply_upload_finished(&local_id, Err("disk dolu".to_string()));
        assert_eq!(
            s.draft_attachments[0].status,
            DraftAttachStatus::Failed("disk dolu".to_string())
        );
        s.retry_draft_attachment(&local_id);
        assert_eq!(s.draft_attachments[0].status, DraftAttachStatus::Uploading);
        s.remove_draft_attachment(&local_id);
        assert!(s.draft_attachments.is_empty());
    }
    fn catalog_entry(
        id: &str,
        label: &str,
        provider: ProviderKind,
        available: bool,
    ) -> ProviderCatalogEntry {
        use kumo_proto::{ProviderAuthKind, ProviderSetupStep};
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::Ready,
            device_sign_in_available: false,
            id: id.to_string(),
            label: label.to_string(),
            provider,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available,
            status_detail: None,
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
        }
    }

    fn header_model_info(id: &str) -> ProviderModelInfo {
        ProviderModelInfo {
            id: id.to_string(),
            display_name: None,
            is_free: false,
            context_window: None,
            supported_efforts: Vec::new(),
            default_effort: None,
            ..Default::default()
        }
    }

    fn header_model_info_with_efforts(
        id: &str,
        efforts: &[&str],
        default_effort: Option<&str>,
    ) -> ProviderModelInfo {
        ProviderModelInfo {
            id: id.to_string(),
            display_name: None,
            is_free: false,
            context_window: None,
            supported_efforts: efforts.iter().map(|e| e.to_string()).collect(),
            default_effort: default_effort.map(|d| d.to_string()),
            supports_reasoning: !efforts.is_empty(),
            ..Default::default()
        }
    }

    fn header_menu_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo(); // bot-1: OpenAiCompat / "demo-model"
        s.providers = vec![
            catalog_entry("openai-compat", "OpenAI", ProviderKind::OpenAiCompat, true),
            catalog_entry("copilot", "Copilot", ProviderKind::CopilotSdk, true),
        ];
        s.provider_models
            .insert("openai-compat".to_string(), vec![header_model_info_with_efforts("gpt-x", &["low", "high"], Some("low"))]);
        s
    }

    #[test]
    fn header_model_groups_pin_current_and_filter() {
        let mut s = header_menu_state();
        let groups = s.header_model_groups();
        assert_eq!(groups.len(), 2);
        let current = &groups[0];
        assert!(current.is_current);
        assert_eq!(current.models[0].id, "demo-model");
        assert_eq!(current.models[1].id, "gpt-x");

        s.header_model_query = "GPT".to_string();
        let groups = s.header_model_groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].models.len(), 1);
        assert_eq!(groups[0].models[0].id, "gpt-x");
    }

    #[test]
    fn header_model_toggle_loads_and_select_applies() {
        let mut s = header_menu_state();
        s.toggle_header_model_menu();
        assert!(s.header_model_menu_open);
        // Available + uncached entries start loading; cached ones skip.
        assert!(s.provider_busy_label("copilot").is_some());
        assert!(s.provider_busy_label("openai-compat").is_none());

        // Picking the already-active model only closes the menu.
        s.select_header_model("openai-compat", "demo-model");
        assert!(!s.header_model_menu_open);
        assert_eq!(s.bot_edit.model, "demo-model");

        // A different provider+model moves the draft and arms the commit.
        s.toggle_header_model_menu();
        s.provider_models.insert(
            "copilot".to_string(),
            vec![header_model_info("mai-code-2-flash")],
        );
        s.select_header_model("copilot", "mai-code-2-flash");
        assert!(!s.header_model_menu_open);
        assert_eq!(s.bot_edit.provider, ProviderKind::CopilotSdk);
        assert_eq!(s.bot_edit.model, "mai-code-2-flash");
        assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("model"));
    }
    #[test]
    fn header_visible_models_filter_and_pin_current() {
        let mut s = header_menu_state();
        s.provider_models.insert(
            "copilot".to_string(),
            vec![
                header_model_info("copilot-a"),
                header_model_info("copilot-b"),
                header_model_info("copilot-c"),
            ],
        );
        // Default: everything visible, no record.
        assert!(s.header_model_visible("copilot", "copilot-b"));
        assert!(!s.header_visible_models.contains_key("copilot"));

        // Hide one: the allowlist materializes from the live list and
        // the header group narrows to the remaining models.
        s.toggle_header_visible_model("copilot", "copilot-b");
        assert!(!s.header_model_visible("copilot", "copilot-b"));
        assert!(s.header_model_visible("copilot", "copilot-a"));
        let groups = s.header_model_groups();
        let copilot = groups.iter().find(|g| g.entry_id == "copilot").unwrap();
        let ids: Vec<&str> = copilot.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["copilot-a", "copilot-c"]);

        // Show-all drops the record (back to implicit all).
        s.show_all_header_models("copilot");
        assert!(!s.header_visible_models.contains_key("copilot"));

        // Hiding the bot's active model still surfaces it (pinned) in
        // its group, ahead of the visible live models. (The providers
        // screen only toggles live-list ids, so demo-model joins the
        // cached list first.)
        s.provider_models.insert(
            "openai-compat".to_string(),
            vec![header_model_info("demo-model"), header_model_info("gpt-x")],
        );
        s.toggle_header_visible_model("openai-compat", "demo-model");
        let groups = s.header_model_groups();
        let current = &groups[0];
        assert!(current.is_current);
        assert_eq!(current.models[0].id, "demo-model");
        assert!(!s.header_model_visible("openai-compat", "demo-model"));
    }

    #[test]
    fn header_effort_reads_current_model_list_from_cache() {
        let mut s = header_menu_state();
        // demo-model is a pinned synthetic until the live list lands it:
        // no cache entry, no effort row.
        assert!(s.header_effort().is_none());

        s.provider_models.insert(
            "openai-compat".to_string(),
            vec![
                header_model_info_with_efforts("demo-model", &["low", "high"], Some("low")),
                header_model_info("gpt-x"),
            ],
        );
        // No stored effort anywhere: the model default shows selected
        // (the value backends apply while acp_effort is unset).
        let effort = s.header_effort().expect("effort row");
        assert_eq!(effort.supported, vec!["low".to_string(), "high".to_string()]);
        assert_eq!(effort.selected.as_deref(), Some("low"));

        // Stored provider_config effort wins when still supported.
        let bot = s.bots.iter_mut().find(|b| b.id == "bot-1").unwrap();
        bot.provider_config = Some(ProviderConfig {
            acp_effort: Some("high".to_string()),
            ..Default::default()
        });
        assert_eq!(s.header_effort().unwrap().selected.as_deref(), Some("high"));

        // A stale draft effort the model no longer supports falls back
        // to the default, so shown and applied never contradict.
        s.bot_edit.acp_effort = "bogus".to_string();
        assert_eq!(s.header_effort().unwrap().selected.as_deref(), Some("low"));
    }

    #[test]
    fn header_effort_hidden_when_cached_list_empty() {
        let mut s = header_menu_state();
        s.provider_models.insert(
            "openai-compat".to_string(),
            vec![header_model_info("demo-model")],
        );
        assert!(s.header_effort().is_none());
    }

    #[test]
    fn header_model_change_applies_default_effort() {
        let mut s = header_menu_state();
        s.bot_edit.acp_effort = "high".to_string();
        s.provider_models.insert(
            "copilot".to_string(),
            vec![
                header_model_info_with_efforts(
                    "mai-code-2-flash",
                    &["low", "medium", "high"],
                    Some("medium"),
                ),
                header_model_info("plain-model"),
            ],
        );
        s.select_header_model("copilot", "mai-code-2-flash");
        assert_eq!(s.bot_edit.acp_effort, "medium");
        assert_eq!(
            s.provider_config_draft().acp_effort.as_deref(),
            Some("medium")
        );
        assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("model"));

        // A cached model with an empty effort list leaves the stored
        // effort untouched (bot panel parity).
        s.bot_edit.acp_effort = "high".to_string();
        s.select_header_model("copilot", "plain-model");
        assert_eq!(s.bot_edit.acp_effort, "high");
    }

    #[test]
    fn panel_model_change_applies_default_effort() {
        let mut s = header_menu_state();
        s.bot_edit.acp_effort = "high".to_string();
        s.bot_edit.model = "gpt-x".to_string();
        s.bot_edit_commit("model");
        assert_eq!(s.bot_edit.acp_effort, "low");
        assert_eq!(
            s.provider_config_draft().acp_effort.as_deref(),
            Some("low")
        );
        assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("model"));

        // A cached model with an empty effort list leaves it untouched.
        s.provider_models.insert(
            "openai-compat".to_string(),
            vec![header_model_info("plain-model")],
        );
        s.bot_edit.acp_effort = "high".to_string();
        s.bot_edit.model = "plain-model".to_string();
        s.bot_edit_commit("model");
        assert_eq!(s.bot_edit.acp_effort, "high");
    }

    #[test]
    fn header_menu_open_loads_catalog_then_queues_models() {
        let mut s = AppState::new();
        s.load_demo();
        s.providers = Vec::new();
        s.toggle_header_model_menu();
        assert!(s.header_model_menu_open);
        assert!(s.providers_loading);

        // Catalog lands while the menu is open: uncached available
        // entries queue their model loads immediately.
        s.apply_client_event(ClientEvent::ProvidersLoaded(vec![
            catalog_entry("openai-compat", "OpenAI", ProviderKind::OpenAiCompat, true),
            catalog_entry("copilot", "Copilot", ProviderKind::CopilotSdk, true),
        ]));
        assert!(s.providers_loaded);
        assert!(s.provider_busy_label("openai-compat").is_some());
        assert!(s.provider_busy_label("copilot").is_some());
    }

    #[test]
    fn header_keyboard_cursor_moves_and_activates() {
        let mut s = header_menu_state();
        s.toggle_header_model_menu();
        assert!(s.header_model_menu_open);
        // Cursor starts on the bot's current model (the pinned first row).
        assert_eq!(s.header_model_selected, 0);
        s.header_model_move(true);
        assert_eq!(s.header_model_selected, 1);
        // Clamped at the last row: copilot has no cached rows yet.
        s.header_model_move(true);
        assert_eq!(s.header_model_selected, 1);
        s.header_model_move(false);
        assert_eq!(s.header_model_selected, 0);
        s.header_model_move(true);
        s.header_model_activate_selected();
        assert!(!s.header_model_menu_open);
        assert_eq!(s.bot_edit.model, "gpt-x");
        assert_eq!(s.bot_edit.acp_effort, "low");
    }

    #[test]
    fn provider_vault_delete_clears_confirm() {
        let mut s = header_menu_state();
        s.providers[0].vault_key_name = Some("test-key".to_string());
        s.provider_vault_delete_confirm = Some("openai-compat".to_string());
        s.request_provider_vault_delete("openai-compat");
        assert!(s.provider_vault_delete_confirm.is_none());
    }

    #[test]
    fn panel_effort_chips_select_draft_effort() {
        let mut s = header_menu_state();
        s.bot_edit.model = "gpt-x".to_string();
        assert_eq!(
            s.draft_effort_choices().unwrap().selected.as_deref(),
            Some("low")
        );
        s.select_draft_effort("high");
        assert_eq!(s.bot_edit.acp_effort, "high");
        s.select_draft_effort("bogus");
        assert_eq!(s.bot_edit.acp_effort, "high");
    }

    #[test]
    fn header_filter_custom_and_sections() {
        let mut s = header_menu_state();
        s.provider_models.get_mut("openai-compat").unwrap()[0].supports_vision = Some(true);
        assert!(s.add_header_custom_model("openai-compat", "my-model"));
        assert!(!s.add_header_custom_model("openai-compat", "my-model"));
        s.header_capability_filter = Some("vision".to_string());
        let groups = s.header_model_groups();
        let ids: Vec<&str> = groups[0].models.iter().map(|m| m.id.as_str()).collect();
        // Pinned current row stays; the vision model stays; the custom
        // model (capability unreported) drops out under the filter.
        assert_eq!(ids, vec!["demo-model", "gpt-x"]);
        s.header_capability_filter = None;
        s.toggle_header_pinned_model("openai-compat", "gpt-x");
        s.record_header_recent("copilot", "mai-code-2-flash");
        let sections = s.header_menu_sections();
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].0, "Sabitlenenler");
        assert_eq!(sections[1].0, "Son kullanılanlar");
        let flat = s.header_model_flat_rows();
        assert_eq!(flat[0], ("openai-compat".to_string(), "gpt-x".to_string()));
        assert_eq!(flat[1].1, "mai-code-2-flash");
        let groups = s.header_model_groups();
        assert!(groups[0].models.iter().any(|m| m.id == "my-model"));
    }

    #[test]
    fn effort_memory_wins_over_default_on_revisit() {
        let mut s = header_menu_state();
        s.bot_edit.model = "gpt-x".to_string();
        s.select_draft_effort("high");
        assert_eq!(
            s.header_effort_memory
                .get("openai-compat:gpt-x")
                .map(|s| s.as_str()),
            Some("high")
        );
        // Revisit via the panel commit path: remembered high beats the
        // model's default low.
        s.bot_edit.acp_effort = "low".to_string();
        s.bot_edit_commit("model");
        assert_eq!(s.bot_edit.acp_effort, "high");
    }

    #[test]
    fn palette_includes_models_and_alias_match() {
        let mut s = header_menu_state();
        s.header_recents = vec![("copilot".to_string(), "gpt-5-opus".to_string())];
        let items = s.palette_items();
        assert!(items.iter().any(|i| i.label == "Model: gpt-5-opus"));
        assert!(items.iter().any(|i| i.label == "Model: gpt-x"));
        s.palette_query = "opus 1m".to_string();
        let items = s.palette_items();
        assert!(items.iter().any(|i| i.label == "Model: gpt-5-opus"));
        assert!(!items.iter().any(|i| i.label == "Model: gpt-x"));
    }

    #[test]
    fn model_reload_sets_diff_badge() {
        let mut s = header_menu_state();
        s.apply_client_event(ClientEvent::ProviderModelsLoaded {
            rail_id: "openai-compat".to_string(),
            models: vec![header_model_info("gpt-x"), header_model_info("gpt-y")],
        });
        assert_eq!(s.provider_new_model_counts.get("openai-compat"), Some(&1));
    }

    fn provider_card_state() -> AppState {
        let mut s = header_menu_state();
        let mut gpt5 = header_model_info("gpt-5");
        gpt5.supports_vision = Some(true);
        gpt5.supports_tools = Some(true);
        let mut mini = header_model_info_with_efforts("gpt-5-mini", &["low"], None);
        mini.display_name = Some("GPT-5 Mini".to_string());
        let plain = header_model_info("plain-chat");
        s.provider_models
            .insert("openai-compat".to_string(), vec![gpt5, mini, plain]);
        s
    }

    #[test]
    fn provider_card_ids_filter_pipeline() {
        let mut s = provider_card_state();
        let ids = |s: &AppState| s.provider_card_model_ids("openai-compat");
        // Catalog order without filters; an uncached entry is empty.
        assert_eq!(ids(&s), vec!["gpt-5", "gpt-5-mini", "plain-chat"]);
        assert!(s.provider_card_model_ids("copilot").is_empty());

        // Query by id substring.
        s.provider_model_query
            .insert("openai-compat".to_string(), "mini".to_string());
        assert_eq!(ids(&s), vec!["gpt-5-mini"]);
        // Alias pass ignores separators: "gpt5" finds both gpt ids.
        s.provider_model_query
            .insert("openai-compat".to_string(), "gpt5".to_string());
        assert_eq!(ids(&s), vec!["gpt-5", "gpt-5-mini"]);
        // Display-name match (case-insensitive; the id lacks the space).
        s.provider_model_query
            .insert("openai-compat".to_string(), "5 mini".to_string());
        assert_eq!(ids(&s), vec!["gpt-5-mini"]);

        // Capability chips: exact support flags decide.
        s.provider_model_query.remove("openai-compat");
        let cap = |s: &mut AppState, c: &str| {
            s.provider_capability_filter
                .insert("openai-compat".to_string(), Some(c.to_string()));
            s.provider_card_model_ids("openai-compat")
        };
        assert_eq!(cap(&mut s, "vision"), vec!["gpt-5"]);
        assert_eq!(cap(&mut s, "tools"), vec!["gpt-5"]);
        assert_eq!(cap(&mut s, "reasoning"), vec!["gpt-5-mini"]);
        // Unknown values pass everything (same as None).
        assert_eq!(cap(&mut s, "bogus").len(), 3);
        s.provider_capability_filter.remove("openai-compat");

        // Visibility chips over the recorded allowlist.
        s.toggle_header_visible_model("openai-compat", "plain-chat");
        s.provider_view_filter
            .insert("openai-compat".to_string(), ProviderViewFilter::VisibleOnly);
        assert_eq!(ids(&s), vec!["gpt-5", "gpt-5-mini"]);
        s.provider_view_filter
            .insert("openai-compat".to_string(), ProviderViewFilter::HiddenOnly);
        assert_eq!(ids(&s), vec!["plain-chat"]);
        // Query composes with the view chip.
        s.provider_model_query
            .insert("openai-compat".to_string(), "gpt".to_string());
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn bulk_select_and_hide_union_difference() {
        let mut s = provider_card_state();
        // Record {gpt-5, gpt-5-mini}: plain-chat hidden by a toggle.
        s.toggle_header_visible_model("openai-compat", "plain-chat");
        s.provider_view_filter
            .insert("openai-compat".to_string(), ProviderViewFilter::HiddenOnly);
        assert!(s.provider_select_available("openai-compat"));
        assert!(!s.provider_hide_available("openai-compat"));
        s.select_view_header_models("openai-compat");
        // The union covers every live id: the record drops (implicit all).
        assert!(!s.header_visible_models.contains_key("openai-compat"));
        assert!(s.header_model_visible("openai-compat", "plain-chat"));

        // Difference: with record {gpt-5-mini, plain-chat} and a
        // reasoning-filtered view [gpt-5-mini], hiding writes the
        // complement {plain-chat}.
        s.toggle_header_visible_model("openai-compat", "gpt-5");
        assert!(s.header_visible_models.contains_key("openai-compat"));
        s.provider_view_filter.remove("openai-compat");
        s.provider_capability_filter
            .insert("openai-compat".to_string(), Some("reasoning".to_string()));
        assert!(!s.provider_select_available("openai-compat"));
        assert!(s.provider_hide_available("openai-compat"));
        s.hide_view_header_models("openai-compat");
        let record = s.header_visible_models.get("openai-compat").unwrap();
        assert_eq!(record.len(), 1);
        assert!(record.contains("plain-chat"));
    }

    #[test]
    fn hide_all_view_writes_empty_record_and_undo_restores_all() {
        let mut s = provider_card_state();
        // No record: everything visible. Hiding the whole view writes an
        // EMPTY record — the persistent all-hidden state.
        assert!(s.provider_hide_available("openai-compat"));
        s.hide_view_header_models("openai-compat");
        let record = s
            .header_visible_models
            .get("openai-compat")
            .expect("empty record written");
        assert!(record.is_empty());
        assert!(!s.header_model_visible("openai-compat", "gpt-5"));
        assert!(!s.header_model_visible("openai-compat", "plain-chat"));
        // Undo: the snapshot had no record -> the record drops and every
        // model shows again.
        s.undo_last_bulk_header_models();
        assert!(!s.header_visible_models.contains_key("openai-compat"));
        assert!(s.header_model_visible("openai-compat", "gpt-5"));
        assert!(s.header_model_visible("openai-compat", "plain-chat"));
    }

    #[test]
    fn bulk_restore_tracks_snapshot_and_single_toggle_clears() {
        let mut s = provider_card_state();
        // A bulk action snapshots the pre-action record (None here).
        s.hide_view_header_models("openai-compat");
        let snapshot = s.bulk_restore.as_ref().expect("undo snapshot");
        assert_eq!(snapshot.entry_id, "openai-compat");
        assert!(snapshot.record.is_none());
        // A single toggle clears the strip.
        s.toggle_header_visible_model("openai-compat", "gpt-5");
        assert!(s.bulk_restore.is_none());
        // Bulk again with a record: undo restores the exact pre-action set.
        s.hide_view_header_models("openai-compat");
        let snapshot = s.bulk_restore.as_ref().expect("undo snapshot");
        let restored = snapshot.record.clone().expect("record snapshot");
        assert!(restored.contains("gpt-5"));
        assert!(!restored.contains("plain-chat"));
        s.undo_last_bulk_header_models();
        assert_eq!(s.header_visible_models.get("openai-compat"), Some(&restored));
        // Undo without a pending snapshot leaves the record alone.
        s.undo_last_bulk_header_models();
        assert_eq!(s.header_visible_models.get("openai-compat"), Some(&restored));
    }

    #[test]
    fn model_reload_tracks_new_model_ids() {
        let mut s = header_menu_state();
        // prev = [gpt-x]: gpt-y is new -> count and id set agree.
        s.apply_client_event(ClientEvent::ProviderModelsLoaded {
            rail_id: "openai-compat".to_string(),
            models: vec![header_model_info("gpt-x"), header_model_info("gpt-y")],
        });
        assert_eq!(s.provider_new_model_counts.get("openai-compat"), Some(&1));
        let ids = s
            .provider_new_model_ids
            .get("openai-compat")
            .expect("id set");
        assert_eq!(ids.len(), 1);
        assert!(ids.contains("gpt-y"));

        // Reload without additions clears both.
        s.apply_client_event(ClientEvent::ProviderModelsLoaded {
            rail_id: "openai-compat".to_string(),
            models: vec![header_model_info("gpt-x")],
        });
        assert!(!s.provider_new_model_counts.contains_key("openai-compat"));
        assert!(!s.provider_new_model_ids.contains_key("openai-compat"));

        // First cache (no prev): no diff state at all.
        s.apply_client_event(ClientEvent::ProviderModelsLoaded {
            rail_id: "copilot".to_string(),
            models: vec![header_model_info("mai-1")],
        });
        assert!(!s.provider_new_model_counts.contains_key("copilot"));
        assert!(!s.provider_new_model_ids.contains_key("copilot"));

        // Refresh resets the pending badge before the load starts.
        s.apply_client_event(ClientEvent::ProviderModelsLoaded {
            rail_id: "openai-compat".to_string(),
            models: vec![header_model_info("gpt-x"), header_model_info("gpt-z")],
        });
        assert!(s.provider_new_model_ids.contains_key("openai-compat"));
        s.refresh_provider_models("openai-compat");
        assert!(!s.provider_new_model_ids.contains_key("openai-compat"));
        assert!(!s.provider_new_model_counts.contains_key("openai-compat"));
    }

    #[test]
    fn card_close_and_clear_search_drop_filters() {
        let mut s = provider_card_state();
        s.provider_models_open.insert("openai-compat".to_string());
        s.provider_model_query
            .insert("openai-compat".to_string(), "gpt".to_string());
        let edit = s
            .provider_model_edits
            .entry("openai-compat".to_string())
            .or_default();
        edit.text.push_str("gpt");
        edit.anchor = 3;
        edit.focus = 3;
        s.provider_capability_filter
            .insert("openai-compat".to_string(), Some("tools".to_string()));
        s.provider_view_filter
            .insert("openai-compat".to_string(), ProviderViewFilter::HiddenOnly);
        s.provider_new_model_ids
            .insert("openai-compat".to_string(), HashSet::new());

        // Closing the card drops its transient filters; the diff state
        // stays (it belongs to the reload, not the card filters).
        s.request_provider_models("openai-compat");
        assert!(!s.provider_models_open.contains("openai-compat"));
        assert!(!s.provider_model_query.contains_key("openai-compat"));
        assert!(!s.provider_model_edits.contains_key("openai-compat"));
        assert!(!s.provider_capability_filter.contains_key("openai-compat"));
        assert!(!s.provider_view_filter.contains_key("openai-compat"));
        assert!(s.provider_new_model_ids.contains_key("openai-compat"));

        // clear_provider_card_search empties the kept buffer entry and
        // creates an empty one when absent.
        s.provider_model_query
            .insert("openai-compat".to_string(), "gpt".to_string());
        let edit = s
            .provider_model_edits
            .entry("openai-compat".to_string())
            .or_default();
        edit.text.push_str("gpt");
        s.clear_provider_card_search("openai-compat");
        assert!(!s.provider_model_query.contains_key("openai-compat"));
        let edit = &s.provider_model_edits["openai-compat"];
        assert!(edit.text.is_empty() && edit.anchor == 0 && edit.focus == 0);
        s.clear_provider_card_search("copilot");
        let edit = &s.provider_model_edits["copilot"];
        assert!(edit.text.is_empty() && edit.anchor == 0 && edit.focus == 0);
    }

    #[test]
    fn header_menu_search_uses_shared_alias_matcher() {
        let mut s = header_menu_state();
        // The shared matcher's alias pass: "gptx" (no separator) finds
        // "gpt-x" in the header menu too.
        s.header_model_query = "gptx".to_string();
        let groups = s.header_model_groups();
        let openai = groups
            .iter()
            .find(|g| g.entry_id == "openai-compat")
            .expect("openai group");
        assert_eq!(openai.models.len(), 1);
        assert_eq!(openai.models[0].id, "gpt-x");
    }

    #[test]
    fn header_effort_pick_saves_and_keeps_menu_open() {
        let mut s = header_menu_state();
        s.provider_models.insert(
            "openai-compat".to_string(),
            vec![header_model_info_with_efforts(
                "demo-model",
                &["low", "high"],
                Some("low"),
            )],
        );
        s.toggle_header_model_menu();
        assert!(s.header_model_menu_open);
        s.select_header_effort("high");
        assert!(s.header_model_menu_open);
        assert_eq!(s.bot_edit.acp_effort, "high");
        assert_eq!(
            s.provider_config_draft().acp_effort.as_deref(),
            Some("high")
        );
        assert_eq!(s.header_effort().unwrap().selected.as_deref(), Some("high"));

        // Unsupported levels are ignored.
        s.select_header_effort("bogus");
        assert_eq!(s.bot_edit.acp_effort, "high");
    }

    #[test]
    fn roster_update_selects_new_bot_and_stamps_sync() {
        let mut s = AppState::new();
        assert!(s.last_sync_hhmm.is_none());
        s.apply_envelope(EventEnvelope {
            event_id: 1,
            bot_id: None,
            kind: EventKind::BotRosterUpdated {
                bots: vec![demo_bot("bot-9", "Yeni", true)],
            },
            created_at: String::new(),
        });
        assert_eq!(s.selected_bot.as_deref(), Some("bot-9"));
        assert!(s.last_sync_hhmm.as_deref().is_some_and(|v| v.len() == 5));
    }

    #[test]
    fn send_failed_marks_message_and_retry_clears() {
        let mut s = AppState::new();
        s.load_demo();
        s.messages.push(ChatMsg {
            id: "local-1".to_string(),
            bot_id: "bot-1".to_string(),
            role: MessageRole::User,
            text: "merhaba".to_string(),
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: String::new(),
            send_error: None,
        });
        s.busy_bot = Some("bot-1".to_string());
        s.apply_client_event(ClientEvent::SendFailed {
            bot_id: "bot-1".to_string(),
            content: "merhaba".to_string(),
            attachment_ids: vec!["a1".to_string()],
            error: "daemon kapalı".to_string(),
        });
        let msg = s.messages.iter().find(|m| m.id == "local-1").unwrap();
        assert_eq!(msg.send_error.as_deref(), Some("daemon kapalı"));
        assert_eq!(s.busy_bot, None);
        assert_eq!(s.failed_sends.len(), 1);
        assert_eq!(s.failed_sends[0].attachment_ids, vec!["a1".to_string()]);
        s.retry_failed_send("local-1");
        assert!(s.failed_sends.is_empty());
        let msg = s.messages.iter().find(|m| m.id == "local-1").unwrap();
        assert_eq!(msg.send_error, None);
        assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
    }

    #[test]
    fn daemon_health_event_stores_health() {
        let mut s = AppState::new();
        s.apply_client_event(ClientEvent::DaemonHealth(HealthResponse {
            status: "ok".to_string(),
            version: "0.1.0".to_string(),
            uptime_secs: 42,
            active_bots: 1,
            active_plugins: 0,
        }));
        assert_eq!(s.daemon_health.as_ref().map(|h| h.uptime_secs), Some(42));
        assert_eq!(s.daemon_health_error, None);
    }

    fn avatar_test_state() -> AppState {
        let mut s = AppState::new();
        s.bots.push(demo_bot("bot-1", "Alpha", true));
        s.bots.push(demo_bot("bot-2", "Beta", false));
        s.selected_bot = Some("bot-1".to_string());
        s
    }

    fn push_test_msg(s: &mut AppState, bot_id: &str, streaming: bool) {
        s.messages.push(ChatMsg {
            id: format!("m-{}", s.messages.len()),
            bot_id: bot_id.to_string(),
            role: MessageRole::Assistant,
            text: "x".to_string(),
            streaming,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: String::new(),
            send_error: None,
        });
    }

    fn push_test_approval(s: &mut AppState, id: &str, bot_id: &str, status: ApprovalStatus) {
        s.approvals.push(ApprovalRequest {
            id: id.to_string(),
            bot_id: Some(bot_id.to_string()),
            kind: kumo_proto::ApprovalKind::Custom,
            summary: "test".to_string(),
            payload: serde_json::Value::Null,
            status,
            decided_by: None,
            decided_at: None,
            created_at: String::new(),
        });
    }

    #[test]
    fn bot_avatar_state_table_all_six() {
        let mut s = avatar_test_state();
        s.last_poll_secs = 100.0;
        let bot1 = s.bots[0].clone();
        let state_of = |s: &AppState| crate::bot_list::bot_avatar_state(&bot1, s);
        // Idle baseline.
        assert_eq!(state_of(&s), AvatarState::Idle);
        // Busy without streaming text -> Thinking; with -> Working.
        s.busy_bot = Some("bot-1".to_string());
        assert_eq!(state_of(&s), AvatarState::Thinking);
        push_test_msg(&mut s, "bot-1", true);
        assert_eq!(state_of(&s), AvatarState::Working);
        s.busy_bot = None;
        // Done pulse window beats Idle/busy fallthrough.
        s.avatar_done_until.insert("bot-1".to_string(), 104.0);
        assert_eq!(state_of(&s), AvatarState::Done);
        // Blocked beats Done.
        s.avatar_blocked_until.insert("bot-1".to_string(), 106.0);
        assert_eq!(state_of(&s), AvatarState::Blocked);
        // Waiting (pending approval) beats everything.
        push_test_approval(&mut s, "a1", "bot-1", ApprovalStatus::Pending);
        assert_eq!(state_of(&s), AvatarState::Waiting);
        // Other bot's approval does not leak.
        s.approvals[0].bot_id = Some("bot-2".to_string());
        assert_eq!(state_of(&s), AvatarState::Blocked);
        // Expired windows fall back to Idle.
        s.last_poll_secs = 200.0;
        assert_eq!(state_of(&s), AvatarState::Idle);
    }

    #[test]
    fn tick_idle_stop_same_time_second_call_false() {
        let mut s = avatar_test_state();
        assert!(s.tick_live_avatars(10.0), "first tick produces a pose");
        let pose1 = s.live_poses["bot-1"];
        let second = s.tick_live_avatars(10.0);
        assert!(!second, "same-time tick must idle-stop");
        assert_eq!(s.live_poses["bot-1"], pose1);
    }

    #[test]
    fn done_pulse_on_busy_to_idle_edge() {
        let mut s = avatar_test_state();
        s.busy_bot = Some("bot-1".to_string());
        s.tick_live_avatars(20.0);
        assert_eq!(s.avatar_last_state["bot-1"], AvatarState::Thinking);
        s.busy_bot = None;
        s.tick_live_avatars(21.0);
        assert_eq!(s.avatar_done_until["bot-1"], 25.0);
        let bot1 = s.bots[0].clone();
        assert_eq!(crate::bot_list::bot_avatar_state(&bot1, &s), AvatarState::Done);
        // After expiry the bot is Idle and the stamp is not refreshed.
        s.tick_live_avatars(26.0);
        assert_eq!(crate::bot_list::bot_avatar_state(&bot1, &s), AvatarState::Idle);
        s.tick_live_avatars(27.0);
        assert_eq!(s.avatar_done_until["bot-1"], 25.0);
        // Pure edge helper.
        assert!(avatar_done_pulse(Some(AvatarState::Working), AvatarState::Idle));
        assert!(!avatar_done_pulse(Some(AvatarState::Idle), AvatarState::Idle));
        assert!(!avatar_done_pulse(None, AvatarState::Idle));
        assert!(!avatar_done_pulse(Some(AvatarState::Thinking), AvatarState::Done));
    }

    #[test]
    fn tick_reduced_flag_reaches_live_avatar() {
        let mut s = avatar_test_state();
        // Field set directly (no view-note bridge in tests).
        s.reduced_motion_system = true;
        s.tick_live_avatars(30.0);
        assert!(s.live_avatars["bot-1"].reduced_motion);
        assert!(s.effective_reduced_motion());
    }

    #[test]
    fn tick_covers_busy_and_approval_bots() {
        let mut s = avatar_test_state();
        s.busy_bot = Some("bot-2".to_string());
        s.tick_live_avatars(40.0);
        assert!(s.live_poses.contains_key("bot-1"), "selected ticked");
        assert!(s.live_poses.contains_key("bot-2"), "busy bot ticked");
        s.busy_bot = None;
        s.live_poses.clear();
        push_test_approval(&mut s, "a9", "bot-2", ApprovalStatus::Pending);
        s.tick_live_avatars(41.0);
        assert!(s.live_poses.contains_key("bot-2"), "approval bot ticked");
    }

    #[test]
    fn denied_approval_stamps_blocked_six_seconds() {
        let mut s = avatar_test_state();
        s.last_poll_secs = 50.0;
        push_test_approval(&mut s, "a1", "bot-1", ApprovalStatus::Pending);
        s.decide_approval("a1", ApprovalDecision::Deny, false);
        assert_eq!(s.avatar_blocked_until["bot-1"], 56.0);
        let bot1 = s.bots[0].clone();
        assert_eq!(crate::bot_list::bot_avatar_state(&bot1, &s), AvatarState::Blocked);
        // Approve path stamps nothing.
        push_test_approval(&mut s, "a2", "bot-1", ApprovalStatus::Pending);
        s.decide_approval("a2", ApprovalDecision::Approve, false);
        assert_eq!(s.avatar_blocked_until.len(), 1);
    }

    #[test]
    fn appearance_preview_resets_on_draft_reseed() {
        let mut s = avatar_test_state();
        s.appearance_preview_state = Some(AvatarState::Done);
        s.appearance_bot_id = Some("other".to_string());
        s.sync_appearance_draft();
        assert_eq!(s.appearance_preview_state, None);
        assert_eq!(s.appearance_bot_id.as_deref(), Some("bot-1"));
    }

    #[test]
    fn pose_changed_epsilon_covers_new_fields() {
        use crate::avatar::motion::Pose;
        let a = Pose::default();
        assert!(!pose_changed(&a, &a));
        let mut b = a;
        b.mouth = 0.0005;
        assert!(!pose_changed(&a, &b), "5e-4 below epsilon");
        b.mouth = 0.01;
        assert!(pose_changed(&a, &b));
        let mut c = a;
        c.ribbon_done = 0.01;
        assert!(pose_changed(&a, &c), "WP-B ribbon fields participate");
        let mut d = a;
        d.lift = 0.01;
        assert!(pose_changed(&a, &d));
    }
}


