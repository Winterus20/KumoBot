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
use std::time::Instant;

use kumo_proto::{
    ApprovalDecision, ApprovalRequest, ApprovalStatus, BotAppearance, BotProfile, BotRole,
    EventEnvelope, EventKind, HealthResponse, McpServerSummary, MessageDto, MessageRole, PluginLogEntry, PluginPermissions,
    PluginStatus, PluginSummary, ProviderKind, UiActionResponse, UiBadgeTone, UiBlock,
    ProviderUsageSummary, QuotaSummary, QuotaWindowSummary, TelemetrySummary, UiFormField,
    UiPanel, VaultKeyEntry, ProviderCatalogEntry, ProviderInstallAction,
    ProviderInstallResponse, ProviderLoginAction, ProviderLoginPhase, ProviderLoginResponse,
    ProviderModelInfo, ProviderTestResponse, APPEARANCE_IMAGE_MAX_CHARS,
};
use rune::TextEdit;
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
    Appearance,
    Settings,
}

impl RailTab {
    pub const ALL: [RailTab; 8] = [
        RailTab::Chat,
        RailTab::Providers,
        RailTab::Usage,
        RailTab::Approvals,
        RailTab::Plugins,
        RailTab::Panels,
        RailTab::Appearance,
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
            RailTab::Appearance => "Görünüm",
            RailTab::Settings => "Ayarlar",
        }
    }

    /// Short monogram shown in the rail until an icon set is adopted.
    pub fn short(self) -> &'static str {
        match self {
            RailTab::Chat => "Soh",
            RailTab::Providers => "Prv",
            RailTab::Usage => "%",
            RailTab::Approvals => "On",
            RailTab::Plugins => "Ek",
            RailTab::Panels => "Pn",
            RailTab::Appearance => "Gr",
            RailTab::Settings => "Ay",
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
    pub created_at: String,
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
    Reconnect,
    ClearChat(String),
    GoTab(RailTab),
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
#[derive(Debug, Clone)]
pub enum UiCommand {
    SendMessage { bot_id: String, content: String },
    CancelBot { bot_id: String },
    DecideApproval { id: String, decision: ApprovalDecision, always: bool },
    ClearChat { bot_id: String },
    LoadBotMessages { bot_id: String },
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
}

/// Events worker thread -> UI state (drained by poll_app in main.rs).
#[derive(Debug, Clone)]
pub enum ClientEvent {
    BotsLoaded(Vec<BotProfile>),
    MessagesLoaded { bot_id: String, messages: Vec<MessageDto> },
    TurnStarted { bot_id: String, turn_id: String },
    Envelope(Box<EventEnvelope>),
    WsStatus(ConnectionStatus),
    Failed(String),
    TelemetryLoaded(TelemetrySummary),
    TelemetryFailed(String),
    PluginsLoaded(Vec<PluginSummary>),
    PluginUpdated(PluginSummary),
    PluginsFailed(String),
    BotUpdated(BotProfile),
    BotUpdateFailed(String),
    PanelsLoaded(Vec<UiPanel>),
    PanelActionResult { panel_id: String, response: UiActionResponse },
    PanelsFailed(String),
    DaemonStatusLoaded { health: Result<HealthResponse, String>, cursor: i64, base_url: String },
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
    pub tab: RailTab,
    pub draft: TextEdit,
    pub queue: Vec<String>,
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
    pub right_panel_open: bool,
    pub right_panel_tab: usize,
    pub threads: Vec<String>,
    pub selected_thread: usize,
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
            tab: RailTab::Chat,
            draft: TextEdit::default(),
            queue: Vec::new(),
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
            right_panel_open: false,
            right_panel_tab: 0,
            threads: vec!["Ana".to_string()],
            selected_thread: 0,
            seq: 0,
            bench_note: None,
            cmd_tx: None,
            inbox_rx: None,
            client_started: false,
            live_avatars: HashMap::new(),
            live_poses: HashMap::new(),
            pointer_window: None,
            avatar_boxes: HashMap::new(),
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
            let day = ts.get(..10).unwrap_or("").to_string();
            if !day.is_empty() && last_day.as_deref() != Some(day.as_str()) {
                out.push(TimelineItem::Day(day.clone()));
                last_day = Some(day);
            }
            out.push(item);
        }
        self.timeline = out;
    }

    pub fn select_bot(&mut self, bot_id: &str) {
        self.selected_bot = Some(bot_id.to_string());
        self.selected_thread = 0;
        self.sync_appearance_draft();
        self.rebuild_timeline();
        self.send_command(UiCommand::LoadBotMessages {
            bot_id: bot_id.to_string(),
        });
    }

    pub fn new_thread(&mut self) {
        let n = self.threads.len() + 1;
        self.threads.push(format!("Yan sohbet {n}"));
        self.selected_thread = self.threads.len() - 1;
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
            created_at: now_stamp(),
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

    /// Composer submit: queue when the selected bot is busy, otherwise send.
    /// The worker executes the send against kumo-client (main.rs); the local
    /// user row is optimistic and the busy flag binds on TurnStarted/TextDelta.
    pub fn send_or_queue_draft(&mut self) {
        let text = self.draft.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        clear_edit(&mut self.draft);
        if self.is_bot_busy(&bot_id) {
            self.queue.push(text);
            return;
        }
        self.push_local_user_message(&bot_id, text.clone());
        self.busy_bot = Some(bot_id.clone());
        self.send_command(UiCommand::SendMessage {
            bot_id,
            content: text,
        });
    }

    fn push_local_user_message(&mut self, bot_id: &str, text: String) {
        let id = self.next_id("local");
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
            created_at: now_stamp(),
        });
        self.rebuild_timeline();
    }

    /// After a turn completes, promote the next queued draft (FIFO).
    fn drain_queue(&mut self, bot_id: &str) {
        if self.selected_bot.as_deref() != Some(bot_id) || self.queue.is_empty() {
            return;
        }
        let next = self.queue.remove(0);
        self.push_local_user_message(bot_id, next.clone());
        self.busy_bot = Some(bot_id.to_string());
        self.send_command(UiCommand::SendMessage {
            bot_id: bot_id.to_string(),
            content: next,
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
        let now = now_stamp();
        if let Some(a) = self.approvals.iter_mut().find(|a| a.id == id) {
            a.status = match decision {
                ApprovalDecision::Approve => ApprovalStatus::Approved,
                ApprovalDecision::Deny => ApprovalStatus::Denied,
            };
            a.decided_at = Some(now);
            a.decided_by = Some("kumo-rune".to_string());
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
    pub fn request_provider_models(&mut self, rail_id: &str) {
        if self.provider_models_open.contains(rail_id) {
            self.provider_models_open.remove(rail_id);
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
                self.appearance_error = None;
                self.appearance_saved_note = None;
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
        self.appearance_saving = false;
        self.appearance_error = None;
        self.appearance_saved_note = None;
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
        BotAppearance {
            body_id,
            hue: self.appearance_hue,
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
        self.appearance_error = None;
        self.appearance_saved_note = None;
    }

    /// Ask the worker to refresh telemetry usage (kumo-client
    /// refresh_telemetry_usage, then get_telemetry). No-op while a refresh
    /// is already in flight so double presses cannot stack requests.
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
        if let Some(id) = self.selected_bot.clone() {
            if let Some(p) = self.selected_bot_profile() {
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
                it.label.to_lowercase().contains(&q) || it.hint.to_lowercase().contains(&q)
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
                self.new_thread();
            }
            PaletteAction::ToggleRightPanel => self.right_panel_open = !self.right_panel_open,
            PaletteAction::Reconnect => {
                self.connection = ConnectionStatus::Connecting;
                self.send_command(UiCommand::Reconnect);
            }
            PaletteAction::ClearChat(id) => self.clear_confirm_bot = Some(id),
            PaletteAction::GoTab(tab) => self.tab = tab,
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
                created_at: "2026-12-09T09:12:00".to_string(),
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
                created_at: "2026-12-09T09:12:20".to_string(),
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
                created_at: "2026-12-09T09:15:00".to_string(),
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
                let had_selection = self.selected_bot.is_some();
                self.bots = bots;
                if !had_selection {
                    let chosen = self
                        .bots
                        .iter()
                        .find(|b| b.is_primary)
                        .or_else(|| self.bots.first())
                        .map(|b| b.id.clone());
                    if let Some(id) = chosen {
                        self.select_bot(&id);
                    }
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
            ClientEvent::TurnStarted { bot_id, turn_id } => {
                self.busy_bot = Some(bot_id);
                self.busy_turn = Some(turn_id);
            }
            ClientEvent::Envelope(env) => self.apply_envelope(*env),
            ClientEvent::WsStatus(status) => {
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
                self.provider_test_results.insert(rail_id, response);
            }
            ClientEvent::ProviderModelsLoaded { rail_id, models } => {
                self.provider_busy.remove(&rail_id);
                self.provider_models_open.insert(rail_id.clone());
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
                if let Some(existing) = self.bots.iter_mut().find(|b| b.id == profile.id) {
                    *existing = profile;
                } else {
                    self.bots.push(profile);
                }
                self.appearance_saving = false;
                self.appearance_error = None;
                if is_selected {
                    self.appearance_saved_note = Some("Görünüm kaydedildi.".to_string());
                    self.reload_appearance_draft();
                    // reload clears the note via sync; restore it.
                    self.appearance_saved_note = Some("Görünüm kaydedildi.".to_string());
                }
            }
            ClientEvent::BotUpdateFailed(message) => {
                self.appearance_saving = false;
                self.appearance_error = Some(message);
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
                    self.selected_bot = self.bots.first().map(|b| b.id.clone());
                }
                self.sync_appearance_draft();
                self.rebuild_timeline();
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

    /// Advance the selected bot's live avatar one poll step. Called from
    /// poll_app only (never from view): view reads live_poses as-is.
    /// Pointer gaze: the root and avatar-slot on_pointer_move_local
    /// handlers (main::view, bot_list::avatar_slot_pose) store the window
    /// pointer and per-bot avatar boxes in AppState; this step turns them
    /// into a LiveAvatar gaze before stepping, and clears it when either
    /// is unknown (pointer outside the window, or box never reported).
    pub fn tick_live_avatars(&mut self, now_secs: f64) -> bool {
        use crate::avatar::definition::AvatarMood;

        let dt = (now_secs - self.last_poll_secs).clamp(0.0, 0.1);
        self.last_poll_secs = now_secs;
        let Some(bot) = self.selected_bot_profile().cloned() else {
            return false;
        };
        let body_id = if bot.appearance.body_id.is_empty() {
            None
        } else {
            Some(bot.appearance.body_id.as_str())
        };
        let def = crate::avatar::definition::resolve_body(body_id);
        let mood = AvatarMood::resolve(bot.appearance.mood.as_deref());
        let bot_id = bot.id.clone();
        // Take the avatar out so tick_live_avatar can read &AppState facts
        // (bot_avatar_state) without a borrow conflict, then put it back.
        let mut live = self
            .live_avatars
            .remove(&bot_id)
            .unwrap_or_else(|| crate::avatar::live::LiveAvatar::new(&def.id, mood, now_secs));
        match (self.pointer_window, self.avatar_boxes.get(&bot_id).copied()) {
            (Some(pointer), Some(box_)) => {
                let gaze = live.gaze_for_pointer(&def, pointer, box_);
                live.set_pointer_gaze(Some(gaze));
            }
            _ => live.clear_pointer(),
        }
        let pose =
            crate::bot_list::tick_live_avatar(&mut live, &bot, self, now_secs, dt as f32);
        self.live_poses.insert(bot_id.clone(), pose);
        self.live_avatars.insert(bot_id, live);
        true
    }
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
            .map(|t| ToolLine {
                name: t.name.clone(),
                target: t.arguments.to_string(),
                output: String::new(),
                is_error: false,
                done: true,
            })
            .collect(),
        worked_secs: None,
        summary: None,
        created_at: d.created_at.clone(),
    }
}

pub fn time_label(ts: &str) -> String {
    if ts.len() >= 16 {
        ts.get(11..16).unwrap_or("").to_string()
    } else {
        String::new()
    }
}

fn now_stamp() -> String {
    // Only ordering within a session matters for the timeline merge;
    // the client supplies real timestamps.
    "2026-12-09T00:00:00".to_string()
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

