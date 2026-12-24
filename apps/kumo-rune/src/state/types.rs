//! Shared state types: connection/theme/rail enums, chat & draft rows,
//! UiCommand/ClientEvent wire enums and the bot-edit draft. Pure data;
//! behaviour lives in the sibling `state::*` impl modules.

use super::*;

use kumo_proto::{
    ComputerConfig, ComputerSessionDto, ComputerStopRequest, ComputerTakeoverRequest,
};
use kumo_client::ComputerAuditEntry;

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
/// cx.system_dark(); the preference itself persists natively to
/// cursor_dir/rune-prefs.json (Wave-2A; wasm keeps it in-session).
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
    Usage,
    Plugins,
    Panels,
    Settings,
}

impl RailTab {
    pub const ALL: [RailTab; 5] = [
        RailTab::Chat,
        RailTab::Usage,
        RailTab::Plugins,
        RailTab::Panels,
        RailTab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RailTab::Chat => "Sohbet",
            RailTab::Usage => "Kullanım",
            RailTab::Plugins => "Eklentiler",
            RailTab::Panels => "Paneller",
            RailTab::Settings => "Ayarlar",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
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
    /// the retry payload lives in AppState::failed_sends. Assistant rows
    /// reuse this slot for a turn error (see `set_turn_error`): the row
    /// renders it as a separate danger-semantics line, never pasted into
    /// the message text, and there is no retry payload for it.
    pub send_error: Option<String>,
    /// Ordered segments (thinking / text / tool in arrival order); the
    /// timeline renders these so the turn reads thinking -> text -> thinking
    /// -> text with tool calls inside the thinking block that precedes them.
    /// 'text' and 'tools' above are compatibility summaries kept in sync
    /// by the append_* / push_tool / complete_tool helpers below (and by
    /// dto_to_msg at construction): 'text' is the concatenation of the Text
    /// segments, 'tools' the Tool segments plus one folded 'thought'
    /// ToolLine per Thinking segment (the shape older consumers read).
    /// Mutating 'text'/'tools' directly does NOT update segments; new
    /// code must go through the helpers (or set both consistently).
    pub segments: Vec<MsgSegment>,
}

/// One ordered piece of an assistant turn, recorded at arrival time so the
/// render order is the event order instead of a reconstruction.
#[derive(Debug, Clone, PartialEq)]
pub enum MsgSegment {
    /// Reasoning text, already folded from its fragments (a new segment
    /// starts whenever a tool call or text intervenes).
    Thinking(String),
    /// Visible assistant text (markdown), folded from its deltas.
    Text(String),
    /// One tool call; start creates it, result completes it in place.
    Tool(ToolLine),
}

/// Joins one streamed fragment onto 'cur' with a single separating space,
/// matching the folding the thought rows always did (never a double space,
/// never a glued word).
fn join_fragment(cur: &mut String, frag: &str) {
    if !cur.is_empty() && !cur.ends_with(' ') && !frag.starts_with(' ') {
        cur.push(' ');
    }
    cur.push_str(frag);
}

impl ChatMsg {
    /// Appends a text delta: folds into the trailing Text segment when the
    /// last segment is text, otherwise opens a new one (so text after a tool
    /// call renders as its own block, in place).
    pub fn append_text_delta(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        match self.segments.last_mut() {
            Some(MsgSegment::Text(cur)) => cur.push_str(delta),
            _ => self.segments.push(MsgSegment::Text(delta.to_string())),
        }
        self.text.push_str(delta);
    }

    /// Appends one reasoning fragment. Folds ONLY into a trailing Thinking
    /// segment: once a tool call or text has intervened, the next fragment
    /// opens a new Thinking segment. (The old code searched backwards for
    /// any thought line and merged every fragment of the turn into the
    /// first one, which is what scrambled the order.)
    pub fn append_thinking(&mut self, frag: &str) {
        match self.segments.last_mut() {
            Some(MsgSegment::Thinking(cur)) => {
                join_fragment(cur, frag);
                // Mirror into the folded compat thought line.
                if let Some(t) = self.tools.iter_mut().rev().find(|t| t.name == "thought") {
                    join_fragment(&mut t.output, frag);
                    t.done = false;
                    t.is_error = false;
                } else {
                    self.tools.push(ToolLine {
                        name: "thought".to_string(),
                        target: String::new(),
                        output: frag.to_string(),
                        is_error: false,
                        done: false,
                    });
                }
            }
            _ => {
                self.segments.push(MsgSegment::Thinking(frag.to_string()));
                self.tools.push(ToolLine {
                    name: "thought".to_string(),
                    target: String::new(),
                    output: frag.to_string(),
                    is_error: false,
                    done: false,
                });
            }
        }
    }

    /// Records a tool-call start (or a result with no matching start).
    pub fn push_tool(&mut self, tool: ToolLine) {
        self.tools.push(tool.clone());
        self.segments.push(MsgSegment::Tool(tool));
    }

    /// Completes the most recent still-running call of 'name' in place
    /// (segment and compat summary). Returns false when nothing matched,
    /// so the caller can record the result as its own call. A 'thought'
    /// result has no Tool segment to complete (thinking is plain text
    /// here); it only settles the compat thought line.
    pub fn complete_tool(&mut self, name: &str, output: &str, is_error: bool) -> bool {
        let mut completed = false;
        for seg in self.segments.iter_mut().rev() {
            if let MsgSegment::Tool(t) = seg {
                if t.name == name && !t.done {
                    t.output = output.to_string();
                    t.is_error = is_error;
                    t.done = true;
                    completed = true;
                    break;
                }
            }
        }
        for t in self.tools.iter_mut().rev() {
            if t.name == name && !t.done {
                t.output = output.to_string();
                t.is_error = is_error;
                t.done = true;
                completed = true;
                break;
            }
        }
        completed
    }

    /// Applies the authoritative final text of a finished turn without
    /// disturbing segment order: identical text is a no-op, a longer text
    /// extending what streamed appends only the suffix, anything else
    /// replaces the Text segments' content in place (first Text segment
    /// wins, the rest drop; no Text segment means one is appended last).
    pub fn set_final_text(&mut self, final_text: &str) {
        if final_text.is_empty() || self.text == final_text {
            return;
        }
        if !self.text.is_empty() && final_text.starts_with(&self.text) {
            let suffix = final_text[self.text.len()..].to_string();
            self.append_text_delta(&suffix);
            return;
        }
        let mut replaced = false;
        let mut segments: Vec<MsgSegment> = Vec::with_capacity(self.segments.len() + 1);
        for seg in self.segments.drain(..) {
            match seg {
                MsgSegment::Text(_) => {
                    if !replaced {
                        segments.push(MsgSegment::Text(final_text.to_string()));
                        replaced = true;
                    }
                }
                other => segments.push(other),
            }
        }
        if !replaced {
            segments.push(MsgSegment::Text(final_text.to_string()));
        }
        self.segments = segments;
        self.text = final_text.to_string();
    }

    /// Records a turn error on this assistant row without touching
    /// `text`/`tools` (the segments-are-the-source rule above): the
    /// error rides in `send_error` and the timeline renders it as its
    /// own danger-semantics line. The stored line always carries the
    /// problem and the fix on one line (design/spec.md §6); an empty or
    /// whitespace-only error falls back to a generic Turkish sentence.
    /// Finalizes the row (streaming ends here).
    pub fn set_turn_error(&mut self, error: &str) {
        let trimmed = error.trim();
        self.send_error = Some(if trimmed.is_empty() {
            "Yanıt alınamadı; tekrar dene.".to_string()
        } else {
            format!("{trimmed} — tekrar dene.")
        });
        self.streaming = false;
    }

    /// Notes an empty completed turn in place: when neither streamed
    /// nor final text exists, a "(boş yanıt)" text segment records
    /// that the turn produced no visible answer. Goes through
    /// `append_text_delta`, so `text` and `segments` stay in sync; a
    /// tools-only turn gains the note after its tool segments, and a
    /// turn with real streamed text is left untouched.
    pub fn note_empty_response(&mut self) {
        if self.text.trim().is_empty() {
            self.append_text_delta("(boş yanıt)");
        }
    }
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
    /// Opens the in-chat search card (Ctrl+F); the palette row exists so a
    /// mouse-only user reaches search without knowing the chord.
    SearchChat,
    ToggleRightPanel,
    OpenBotPanel,
    Reconnect,
    ClearChat(String),
    GoTab(RailTab),
    SelectModel(String, String),
}

/// Bot-row context menu (right-click): the row's bot plus the press point
/// in window points. The overlay anchors there (clamped to the window);
/// picking its single item starts the clear-confirm flow for this bot.
#[derive(Debug, Clone)]
pub struct BotContextMenu {
    pub bot_id: String,
    pub x: f32,
    pub y: f32,
}

/// Load state of the rewind dialog's "what will be removed" preview
/// (`UiCommand::PreviewRewind` → `ClientEvent::RewindPreviewReady`):
/// Loading while the request is in flight, Ready with the daemon's file
/// diff, Failed with the Turkish error line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewindPreviewState {
    Loading,
    Ready(kumo_proto::RewindPreviewResponse),
    Failed(String),
}

/// Open "Buraya geri dön" confirmation dialog: the clicked user message
/// it targets, whether the rewind request is in flight, the last error
/// (the dialog stays open on failure so the user can retry or cancel),
/// and the preview of what the rewind would remove/restore. Behaviour
/// lives in `state/rewind.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewindDialog {
    pub bot_id: String,
    pub message_id: String,
    pub in_flight: bool,
    pub error: Option<String>,
    pub preview: RewindPreviewState,
}

/// One in-chat search result row: the persisted message id, its role, the
/// quoted fragment around the match, the full message text (the focus
/// view's Copy reads it) and the daemon timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub id: String,
    pub role: MessageRole,
    pub snippet: String,
    pub text: String,
    pub created_at: String,
}

/// Status line of the search card, one Turkish line each: nothing asked
/// yet (empty query), a request in flight, the landed result count, a
/// failure, and the stale-hit case where the picked message is no longer
/// in the loaded transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchStatus {
    Idle,
    Searching,
    Done(usize),
    Failed(String),
    Missing,
}

/// In-chat search card + the narrowed focus view it opens (behaviour in
/// `state/search.rs`): the input buffer, the bot and query the last
/// request was sent for (a late answer for another query is dropped by
/// comparing these), the result rows, the keyboard cursor, the status
/// line and the focused hit's index in `hits`.
// TextEdit carries no Debug, so neither does this (same as BotEditState).
#[derive(Clone)]
pub struct ChatSearch {
    pub open: bool,
    pub edit: TextEdit,
    pub bot_id: Option<String>,
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub selected: usize,
    pub status: SearchStatus,
    pub focus: Option<usize>,
    /// Bumped whenever the rows or their text change, so the card's
    /// virtualized list rebuilds instead of serving the previous query's
    /// mounted rows.
    pub revision: u32,
    /// Query armed by the last keystroke, sent by `tick_chat_search` once
    /// `pending_due` (poll clock) has passed.
    pub pending_query: Option<String>,
    pub pending_due: f64,
}

impl Default for ChatSearch {
    fn default() -> Self {
        Self {
            open: false,
            edit: TextEdit::default(),
            bot_id: None,
            query: String::new(),
            hits: Vec::new(),
            selected: 0,
            status: SearchStatus::Idle,
            focus: None,
            revision: 0,
            pending_query: None,
            pending_due: 0.0,
        }
    }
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
    SendMessage {
        bot_id: String,
        content: String,
        attachment_ids: Vec<String>,
    },
    UploadDraftFile {
        local_id: String,
        filename: String,
        content_type: Option<String>,
        source: DraftSource,
    },
    CancelBot {
        bot_id: String,
    },
    DecideApproval {
        id: String,
        decision: ApprovalDecision,
        always: bool,
    },
    ClearChat {
        bot_id: String,
    },
    /// Rewind `bot_id` to the user message `message_id` in `mode`: the
    /// worker calls `KumoApiClient::rewind_bot` and answers with
    /// `ClientEvent::RewindFinished`.
    RewindMessage {
        bot_id: String,
        message_id: String,
        mode: kumo_proto::RewindMode,
    },
    /// Dry-run preview for the rewind dialog ("what will be removed"):
    /// the worker calls `KumoApiClient::rewind_preview` and answers with
    /// `ClientEvent::RewindPreviewReady`. Read-only; sent once when the
    /// dialog opens.
    PreviewRewind {
        bot_id: String,
        message_id: String,
    },
    LoadBotMessages {
        bot_id: String,
    },
    /// In-chat search over the selected bot's transcript (FTS on the
    /// daemon): the worker calls `KumoApiClient::search_messages` and
    /// answers with `ClientEvent::SearchDone`, echoing bot + query so a
    /// stale answer for an older keystroke is dropped instead of landing.
    SearchMessages {
        bot_id: String,
        query: String,
    },
    LoadBots,
    RefreshUsage,
    Reconnect,
    LoadPlugins,
    ApprovePlugin {
        plugin_id: String,
    },
    ReloadPlugin {
        plugin_id: String,
    },
    UpdateAppearance {
        bot_id: String,
        appearance: BotAppearance,
    },
    LoadPanels,
    PanelAction {
        panel_id: String,
        action_id: String,
        payload: serde_json::Value,
    },
    // Settings screen (Phase 3, D16): Daemon / MCP / Vault, executed against
    // KumoApiClient + KumoWsClient in main.rs (get_health / list_mcp_servers /
    // list_vault_keys / set_vault_key / delete_vault_key / set_base_url).
    LoadDaemonStatus,
    SetDaemonBaseUrl {
        base_url: String,
    },
    ResetDaemonCursor,
    LoadMcpServers,
    LoadVaultKeys,
    SetVaultKey {
        key_name: String,
        secret_value: String,
    },
    DeleteVaultKey {
        key_name: String,
    },
    // Settings > İzinler: durable tool policies per bot (`GET|DELETE
    // /api/bots/{id}/tool-policies`); the worker answers
    // ToolPoliciesLoaded / ToolPolicyRevoked.
    LoadToolPolicies {
        bot_id: String,
    },
    RevokeToolPolicy {
        bot_id: String,
        tool: String,
        pattern: Option<String>,
    },
    LoadProviders,
    ProviderLogin {
        rail_id: String,
        action: ProviderLoginAction,
        session_id: Option<String>,
        auth_code: Option<String>,
    },
    ProviderLogout {
        rail_id: String,
    },
    InstallProvider {
        rail_id: String,
        action: ProviderInstallAction,
    },
    CancelProviderInstall {
        rail_id: String,
    },
    LoadUiModelPrefs,
    SaveUiModelPrefs {
        prefs: UiModelPrefs,
    },
    TestProvider {
        rail_id: String,
        provider: ProviderKind,
        acp_preset: Option<kumo_proto::AcpPreset>,
        base_url: Option<String>,
        model: Option<String>,
    },
    LoadProviderModels {
        rail_id: String,
        provider: ProviderKind,
        acp_preset: Option<kumo_proto::AcpPreset>,
        base_url: Option<String>,
        bot_id: Option<String>,
        model: Option<String>,
        open_models: bool,
    },
    SetProviderVaultKey {
        rail_id: String,
        key_name: String,
        secret_value: String,
    },
    DeleteProviderVaultKey {
        rail_id: String,
        key_name: String,
    },
    // Bot editor autosave (right panel, no Kaydet button): single-field
    // PATCH via kumo-client update_bot; primary switch-on goes through the
    // dedicated SetPrimaryBot command (POST /api/bots/{id}/primary).
    UpdateBot {
        bot_id: String,
        request: Box<UpdateBotRequest>,
    },
    // Bot list "Yeni Bot" form (bot_create.rs): one-shot create via
    // kumo-client create_bot; the worker answers BotCreated/BotCreateFailed.
    CreateBot {
        request: Box<CreateBotRequest>,
    },
    SetPrimaryBot {
        bot_id: String,
    },
    DeleteBot {
        bot_id: String,
        mode: BotDeleteMode,
    },
    LoadArchivedBots,
    DeleteArchivedBot {
        bot_id: String,
    },
    // Computer session (Faz C §3 endpoints, state/computer.rs): session
    // snapshot, the takeover/stop state seam (its controls are the
    // desktop overlay's, not the app's), stop
    // (tur iptali + oturum kapatma sunucuda), and the 500 ms frame poll.
    // The worker answers ComputerSessionLoaded / ComputerTakeoverSettled /
    // ComputerStopSettled / ComputerSessionFailed and
    // ComputerFrameLoaded/Failed; frame bytes ride the Loaded variant
    // only (never a DTO field, never an event envelope).
    LoadComputerSession {
        bot_id: String,
    },
    ComputerTakeover {
        bot_id: String,
        request: ComputerTakeoverRequest,
    },
    StopComputerSession {
        bot_id: String,
        request: ComputerStopRequest,
    },
    PollComputerFrame {
        bot_id: String,
    },
    // Bot panel > Bilgisayar > Denetim kaydı: the bot's newest durable
    // computer-action decisions (`GET /api/bots/{id}/computer-audit`).
    // The worker answers ComputerAuditLoaded with the rows or the error
    // text; the server clamps `limit` to 1..=1000.
    LoadComputerAudit {
        bot_id: String,
        limit: u32,
    },
}

/// Which computer-session command a `ComputerSessionFailed` answers.
/// The failure arm must tell a queued GET poll apart from the
/// takeover flight itself: only the takeover's own failure may
/// clear `computer_pending_takeover` (state/events.rs), or a GET
/// failure landing after the toggle press would re-arm it mid-flight
/// and a second press could send a second Take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputerSessionOp {
    Load,
    Takeover,
    Stop,
}

/// Events worker thread -> UI state (drained by poll_app in main.rs).
#[derive(Debug, Clone)]
pub enum ClientEvent {
    BotsLoaded(Vec<BotProfile>),
    MessagesLoaded {
        bot_id: String,
        messages: Vec<MessageDto>,
    },
    /// Result of a `UiCommand::RewindMessage`: Ok carries the daemon's
    /// `RewindResponse`, Err the Turkish error line shown in the dialog.
    RewindFinished {
        bot_id: String,
        message_id: String,
        mode: kumo_proto::RewindMode,
        result: Result<kumo_proto::RewindResponse, String>,
    },
    /// Result of a `UiCommand::PreviewRewind`: Ok carries the daemon's
    /// dry-run `RewindPreviewResponse`, Err the Turkish error line shown
    /// in the dialog's preview box. Stale answers (dialog closed or
    /// retargeted) are ignored by the state handler.
    RewindPreviewReady {
        bot_id: String,
        message_id: String,
        result: Result<kumo_proto::RewindPreviewResponse, String>,
    },
    /// Result of a `UiCommand::SearchMessages`: Ok carries the daemon's
    /// `MessageDto` rows in the store's ranking order, Err the Turkish
    /// error line the card's status row shows. The handler drops an
    /// answer whose bot/query no longer match the card's live query.
    SearchDone {
        bot_id: String,
        query: String,
        result: Result<Vec<MessageDto>, String>,
    },
    UploadFinished {
        local_id: String,
        result: Result<AttachmentDto, String>,
    },
    TurnStarted {
        bot_id: String,
        turn_id: String,
        /// Server id of the user message that opened this turn
        /// (`SendMessageResponse::user_message_id`): the optimistic
        /// `local-N` user row is renamed to it on arrival, so rewind and
        /// history reloads name the persisted message. Empty when unknown.
        user_message_id: String,
    },
    SendFailed {
        bot_id: String,
        content: String,
        attachment_ids: Vec<String>,
        error: String,
    },
    Envelope(Box<EventEnvelope>),
    /// The decide response's honest `policy_recorded` outcome, sent ahead of
    /// the ApprovalResolved envelope (which clears the pending marker): false
    /// means the always click stood as allow-once, never a standing rule.
    ApprovalPolicyOutcome {
        id: String,
        policy_recorded: bool,
    },
    WsStatus(ConnectionStatus),
    Failed(String),
    TelemetryLoaded(TelemetrySummary),
    TelemetryFailed(String),
    PluginsLoaded(Vec<PluginSummary>),
    PluginUpdated(PluginSummary),
    PluginsFailed(String),
    BotUpdated(BotProfile),
    BotCreated(BotProfile),
    BotCreateFailed(String),
    BotUpdateFailed {
        field: Option<String>,
        message: String,
    },
    BotDeleted {
        bot_id: String,
    },
    ArchivedBotsLoaded(Vec<ArchivedBotSummary>),
    ArchivedBotsFailed(String),
    ArchivedBotDeleted {
        bot_id: String,
    },
    PanelsLoaded(Vec<UiPanel>),
    PanelActionResult {
        panel_id: String,
        response: UiActionResponse,
    },
    PanelsFailed(String),
    DaemonStatusLoaded {
        health: Result<HealthResponse, String>,
        cursor: i64,
        base_url: String,
    },
    DaemonHealth(HealthResponse),
    DaemonBaseUrlApplied(String),
    DaemonCursorReset,
    McpServersLoaded(Result<Vec<McpServerSummary>, String>),
    VaultKeysLoaded(Result<Vec<VaultKeyEntry>, String>),
    VaultKeySaved(Result<VaultKeyEntry, String>),
    VaultKeyDeleted(Result<String, String>),
    ToolPoliciesLoaded {
        bot_id: String,
        result: Result<Vec<ToolPolicyDto>, String>,
    },
    /// Result of a revoke: `Ok(removed)` keeps "already gone" (0) apart
    /// from a real revoke; the worker always follows with a list reload.
    ToolPolicyRevoked(Result<usize, String>),
    ProvidersLoaded(Vec<ProviderCatalogEntry>),
    ProvidersFailed(String),
    ProviderLoginDone {
        rail_id: String,
        response: ProviderLoginResponse,
    },
    ProviderLogoutDone {
        rail_id: String,
        response: ProviderLogoutResponse,
    },
    ProviderInstallProgress {
        rail_id: String,
        session_id: String,
        phase: ProviderInstallPhase,
        tail: String,
    },
    ProviderInstallDone {
        rail_id: String,
        response: ProviderInstallResponse,
    },
    /// Server header-model prefs load result: Some(prefs) on success
    /// (possibly the empty default), None when the load failed and the
    /// local prefs simply stay in charge (silent, best-effort sync).
    UiModelPrefsLoaded(Option<UiModelPrefs>),
    ProviderTestDone {
        rail_id: String,
        response: ProviderTestResponse,
    },
    ProviderModelsLoaded {
        rail_id: String,
        models: Vec<ProviderModelInfo>,
        open_models: bool,
    },
    ProviderVaultDone {
        rail_id: String,
        key_name: String,
        deleted: bool,
    },
    ProviderActionFailed {
        rail_id: Option<String>,
        message: String,
    },
    /// A computer session snapshot landed (GET responses and the
    /// ComputerSessionChanged envelope funnel here through
    /// `apply_computer_session`).
    ComputerSessionLoaded(ComputerSessionDto),
    /// A `POST .../computer/takeover` flight settled with `200 OK`
    /// (including `applied: false` when another surface already flipped
    /// the holder). Always clears `computer_pending_takeover` for `bot_id`.
    ComputerTakeoverSettled {
        bot_id: String,
        session: ComputerSessionDto,
    },
    /// A `POST .../computer/stop` flight settled with `200 OK`. Always
    /// clears `computer_stopping` for `bot_id`.
    ComputerStopSettled {
        bot_id: String,
        session: ComputerSessionDto,
    },
    ComputerSessionFailed {
        bot_id: String,
        message: String,
        /// HTTP status when the daemon answered (409 driver-token
        /// family included); None for transport/decode failures. The
        /// events arm uses it to pick the Turkish token mapping.
        status: Option<u16>,
        op: ComputerSessionOp,
    },
    /// One frame poll answer: bytes on 200, empty bytes on 204 (no
    /// frame yet / cache age only), `driver_reason` from the header
    /// when the server sent one. `seq` dedupes re-decodes.
    ComputerFrameLoaded {
        bot_id: String,
        seq: u64,
        age_ms: u64,
        width: u32,
        height: u32,
        bytes: Vec<u8>,
        driver_reason: Option<String>,
    },
    ComputerFrameFailed {
        bot_id: String,
        message: String,
    },
    /// The bot panel's audit list landed (or failed) for `bot_id`. A stale
    /// answer for another bot is dropped whole by the event arm.
    ComputerAuditLoaded {
        bot_id: String,
        result: Result<Vec<ComputerAuditEntry>, String>,
    },
}

/// Draft for the "Yeni Bot" create form (bot_create view + state).
/// Text values mirror into `form_edits` under `bot-create:<field>`
/// keys, like the bot editor's per-bot keys.
#[derive(Debug, Clone)]
pub struct BotCreateState {
    pub open: bool,
    pub name: String,
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: String,
    pub system_prompt: String,
    pub submitting: bool,
    pub error: Option<String>,
    pub field_errors: HashMap<String, String>,
}

impl Default for BotCreateState {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            provider: ProviderKind::OpenAiCompat,
            model: String::new(),
            base_url: String::new(),
            system_prompt: "Yardımcı bir asistansın.".to_string(),
            submitting: false,
            error: None,
            field_errors: HashMap::new(),
        }
    }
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
    /// Tri-state on purpose (capability defaults live server-side):
    /// `None` = unset, "provider default applies" — it must round-trip
    /// as `None`, never persist as `Some(false)`. For Codex a persisted
    /// `Some(false)` would be read as an explicit sandbox-off choice
    /// (danger-full-access) instead of the workspace-write default; a
    /// full-access posture only ever follows an explicit user toggle.
    pub acp_sandbox: Option<bool>,
    /// Tri-state on purpose, same rule as `acp_sandbox`: `None` =
    /// unset (the shared machine-wide CLI profile applies), `Some(true)`
    /// = this bot's isolated profile directory.
    pub acp_isolated_profile: Option<bool>,
    pub working_dir: String,
    pub advanced_open: bool,
    pub provider_open: bool,
    pub computer_open: bool,
    pub gorunum_open: bool,
    pub plugins_open: bool,
    pub focused_field: Option<String>,
    pub field_errors: HashMap<String, String>,
    pub delete_confirm: bool,
    pub delete_complete: bool,
    pub bot_pending_field: Option<String>,
    pub bot_pending_deadline: Option<Instant>,
    pub bot_id: Option<String>,
    /// Computer ("Bilgisayar") draft: the section's chips/switches read
    /// this copy, never the profile, so a server echo cannot rewind an
    /// in-flight pick (same role the provider_config draft has). Seeded
    /// by sync_bot_edit; every pick commits immediately (no text field,
    /// so nothing debounces).
    pub computer: ComputerConfig,
    /// Pre-commit ComputerConfig snapshot. Commit_computer_config stores
    /// the draft value here, and a BotUpdateFailed for the "computer"
    /// key restores it: a rejected pick must not keep looking saved.
    /// Survives same-bot syncs while the commit is pending and is
    /// dropped by the next sync once it is not.
    pub computer_rollback: Option<ComputerConfig>,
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
            acp_sandbox: None,
            acp_isolated_profile: None,
            working_dir: String::new(),
            advanced_open: false,
            provider_open: false,
            computer_open: false,
            gorunum_open: false,
            plugins_open: false,
            focused_field: None,
            field_errors: HashMap::new(),
            delete_confirm: false,
            delete_complete: false,
            bot_pending_field: None,
            bot_pending_deadline: None,
            bot_id: None,
            computer: ComputerConfig::default(),
            computer_rollback: None,
        }
    }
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

/// One row of the model picker's provider rail: the pinned pane, the
/// cross-provider result pane, or one provider. The rail is the picker's left
/// column and the thing Tab/Alt+arrows step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderRailEntry {
    /// `#pinned`, `""` (all results) or the provider's catalog entry id.
    pub id: String,
    pub label: String,
    /// Rows this entry currently lists (search and allowlist applied).
    pub count: usize,
    /// The bot's own provider: the rail marks it.
    pub is_current: bool,
    pub is_pinned: bool,
}

/// Dynamic effort choices for the header menu's effort row: the cached
/// supported_efforts of the selected bot's current model plus the
/// effective selection. The row renders only when this is Some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderEffort {
    pub supported: Vec<String>,
    pub selected: Option<String>,
    /// True when no effort is stored and the model reports no usable
    /// default: the provider/session default applies, shown as the
    /// selected "Varsayılan" chip (e.g. Copilot models whose live list
    /// carries supported levels but no default_reasoning_effort).
    pub uses_default: bool,
}

/// Live view of one background CLI install (providers screen): the
/// daemon job session, its phase, and the installer's recent output.
/// Created when the install is requested (session id still empty),
/// updated by ProviderInstallProgress events, removed on the terminal
/// ProviderInstallDone. `started_at` drives the honest elapsed clock;
/// there is no percentage, because the daemon reports none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderInstallJobView {
    pub session_id: String,
    pub phase: ProviderInstallPhase,
    pub tail: String,
    pub action: ProviderInstallAction,
    pub started_at: Instant,
}

/// Last reported token usage of one bot's most recent turn, stored per
/// bot in `AppState::last_turn_usage` and read by the composer token
/// chip. `input` is the UNCACHED input bucket, not total prompt tokens:
/// the provider layer splits a payload into `uncached_input` /
/// `cache_read` / `cache_write` / `output` exactly once (Anthropic's
/// `input_tokens` excludes cache, so uncached is the raw count;
/// OpenAI-compatible `prompt_tokens` includes cache reads, so uncached
/// is `prompt_tokens - cached_tokens`). Total input is therefore
/// `input + cache_read + cache_write` when both cache axes are known —
/// feeding a total into `input` alongside cache figures would
/// double-count on the chip. `cache_read` / `cache_write` are each
/// `Option` because that axis can be genuinely unknown (e.g.
/// OpenAI-compatible APIs report no separate cache writes): unknown
/// renders as "—", never as a fabricated 0. `estimated` mirrors the
/// usage meter: true means the counts were derived locally rather than
/// provider-reported.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastTurnUsage {
    pub input: u64,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    pub estimated: bool,
    pub output: u64,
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

/// Providers-screen rail filter chips (§3.1): every provider, ready
/// ones only, or those still waiting on a step (install/login/key).
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProvidersStatusFilter {
    #[default]
    All,
    Ready,
    NeedsStep,
}
