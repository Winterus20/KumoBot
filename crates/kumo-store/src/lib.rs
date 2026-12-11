//! SQLite persistence, migrations, FTS5, and event cursor log.

mod schema;

use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use kumo_proto::{
    ApprovalKind, ApprovalRequest, ApprovalStatus, ArchivedBotSummary, AttachmentDto,
    BotAppearance, BotProfile,
    BotRole,
    CreateBotRequest, EventEnvelope, EventKind, MemoryItemDto, MessageDto, MessageRole,
    ProviderConfig, ProviderKind, ToolCallDto, UpdateBotRequest, APPEARANCE_BODY_IDS,
    APPEARANCE_HUE_PRESETS, APPEARANCE_IMAGE_MAX_CHARS,
};
pub use rusqlite;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Errors returned by the SQLite persistence layer.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("blocking task join error: {0}")]
    Join(#[from] tokio::task::JoinError),
    #[error("database lock poisoned")]
    LockPoisoned,
    #[error("invalid enum value '{value}' for {kind}")]
    InvalidEnum { kind: &'static str, value: String },
    #[error("entity not found: {0}")]
    NotFound(String),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("cannot delete primary bot '{0}'")]
    CannotDeletePrimary(String),
}

pub type StoreResult<T> = Result<T, StoreError>;

/// Input payload for appending a chat message to a bot's chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMessage {
    pub id: Option<String>,
    pub bot_id: String,
    pub role: MessageRole,
    pub content_text: String,
    pub tool_calls: Vec<ToolCallDto>,
    pub tool_call_id: Option<String>,
    pub token_count: u32,
    pub raw_artifact_path: Option<String>,
}

/// Input payload for registering a freshly uploaded file. The row starts
/// unbound (`bot_id`/`message_id` NULL) and is bound by the send that
/// references its id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewAttachment {
    pub id: Option<String>,
    pub filename: String,
    /// Workspace-relative disk path (`artifacts/uploads/<id>/<filename>`).
    pub rel_path: String,
    pub content_type: Option<String>,
    pub size_bytes: u64,
}

/// Input payload for creating a long-term memory entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMemory {
    pub id: Option<String>,
    pub bot_id: String,
    pub scope: String,
    pub kind: String,
    pub content: String,
}

/// Persisted token/cost usage record for telemetry aggregation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageRecord {
    pub bot_id: Option<String>,
    pub provider: String,
    pub model: String,
    /// Uncached input tokens (prompt cache reads and writes excluded).
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// Prompt-cache read tokens, billed at the cache-read rate.
    pub cached_tokens: u64,
    /// Prompt-cache write tokens, billed above the base input rate (1.25x for the 5m TTL).
    ///
    /// Recorded separately because a cache write is usually more expensive than the
    /// uncached input it replaces: dropping the column silently undercounts every
    /// Anthropic turn that warms a cache.
    #[serde(default)]
    pub cache_creation_tokens: u64,
    pub estimated_cost_usd: f64,
    /// `false` when no verified price existed, so `estimated_cost_usd` carries no meaning.
    pub cost_known: bool,
    /// `true` when the token counts were derived locally because the provider reported none.
    pub usage_estimated: bool,
    /// Where the numbers came from: `api_priced`, `agent_reported` or `unpriced`.
    pub meter_source: String,
}

/// Aggregated token/cost totals returned from `usage_records`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageTotals {
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cached_tokens: u64,
    /// Sum of recorded cache-write tokens. Pre-v3 rows contribute 0 because the value was
    /// never stored, so this total is a lower bound across a migrated database.
    pub total_cache_creation_tokens: u64,
    pub estimated_cost_usd: f64,
    /// Number of usage rows aggregated (one per model call), surfaced as `calls=N`.
    pub records: u64,
    /// Rows whose price was unknown (including locally estimated rows). Their
    /// contribution to `estimated_cost_usd` is zero, so that total is a lower bound
    /// whenever this is non-zero.
    pub cost_unknown_records: u64,
    /// Rows whose token counts were locally estimated rather than provider-reported.
    pub estimated_records: u64,
}

/// Compaction state of a bot's chat, stored on the bots row itself
/// (compaction_summary / compacted_up_to_message_id columns).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotCompactionState {
    pub bot_id: String,
    pub summary_markdown: Option<String>,
    pub compacted_up_to_message_id: Option<String>,
}

/// Default window label for observations recorded before per-window quotas existed.
fn default_quota_window_label() -> String {
    "quota".to_string()
}

/// One observed subscription-quota snapshot (never a charge, never converted to USD).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct QuotaObservation {
    pub bot_id: String,
    pub provider: String,
    /// Who reported it: `copilot` or `acp`.
    pub source: String,
    /// Which quota window this describes: `plan`, `free`, `wallet`, `5h`,
    /// `weekly`, `monthly`, `credits`, `session_credits`, `requests`, the legacy
    /// `quota`, or a model-group label such as `<group> 5h`.
    #[serde(default = "default_quota_window_label")]
    pub window_label: String,
    pub remaining_percentage: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub is_unlimited: bool,
    /// Wallet balance in USD when the provider reported one. A balance, not a
    /// charge: never folded into token spend totals.
    #[serde(default)]
    pub wallet_usd: Option<f64>,
    pub raw_json: String,
    pub observed_at: String,
}

/// Subscription quota as a separate axis from token spend.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuotaView {
    pub remaining_pct: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub unlimited: bool,
    /// Provider the observation was recorded for, as stored (for example
    /// `CopilotSdk` or a rail id such as `copilot_sdk`).
    pub provider: String,
    /// Window the observation describes; `quota` for pre-v8 rows.
    pub window_label: String,
    /// Wallet balance in USD when the provider reported one.
    pub wallet_usd: Option<f64>,
}

impl From<&QuotaObservation> for QuotaView {
    fn from(obs: &QuotaObservation) -> Self {
        Self {
            remaining_pct: obs.remaining_percentage,
            used: obs.used,
            size: obs.size,
            reset_at: obs.reset_at.clone(),
            unlimited: obs.is_unlimited,
            provider: obs.provider.clone(),
            window_label: if obs.window_label.trim().is_empty() {
                default_quota_window_label()
            } else {
                obs.window_label.clone()
            },
            wallet_usd: obs.wallet_usd,
        }
    }
}

/// Maps a stored provider value to its wire rail id.
///
/// Usage and quota rows store the provider kind's Debug name (for example
/// `CopilotSdk`), while the telemetry DTO and the UI speak in rail ids, so the
/// breakdown layer translates through this helper. A value that already is a rail
/// id maps to itself; anything unknown stays unmapped rather than guessed.
pub fn rail_id_for_provider(provider: &str) -> Option<&'static str> {
    match provider {
        "CopilotSdk" | "copilot_sdk" => Some("copilot_sdk"),
        "AcpExternal" | "acp_opencode" => Some("acp_opencode"),
        "TokenHarbor" | "token_harbor" => Some("token_harbor"),
        "acp_antigravity" => Some("acp_antigravity"),
        _ => None,
    }
}

/// One append-only step in a turn journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub turn_id: String,
    pub bot_id: String,
    pub step_index: i64,
    pub kind: String,
    pub payload_json: String,
    pub created_at: String,
}

/// Durable tool permission policy (`allow always` / `allow for chat`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolPolicy {
    pub id: String,
    pub bot_id: Option<String>,
    pub tool_name: String,
    pub scope: String,
    pub pattern: Option<String>,
    pub created_at: String,
}

/// Durable record of one background shell job (`shell_exec` with `on_timeout="background"`).
///
/// The row outlives the tool call and the daemon: `boot_id` + `proc_starttime` let a later boot
/// prove a recorded PID is still the same live process instead of a recycled PID, and
/// `sentinel_path` points at the exit-status file the wrapper writes when the child ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShellJobRecord {
    pub job_id: String,
    pub bot_id: Option<String>,
    pub turn_id: Option<String>,
    pub command: String,
    pub cwd: String,
    pub pid: Option<i64>,
    pub pgid: Option<i64>,
    pub boot_id: Option<String>,
    pub proc_starttime: Option<i64>,
    pub status: ShellJobStatus,
    pub exit_code: Option<i32>,
    pub output_path: String,
    pub sentinel_path: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub last_seen_at: Option<String>,
}

/// Lifecycle of a background shell job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellJobStatus {
    Running,
    Exited,
    Killed,
    Lost,
}

impl ShellJobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ShellJobStatus::Running => "running",
            ShellJobStatus::Exited => "exited",
            ShellJobStatus::Killed => "killed",
            ShellJobStatus::Lost => "lost",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "running" => Some(ShellJobStatus::Running),
            "exited" => Some(ShellJobStatus::Exited),
            "killed" => Some(ShellJobStatus::Killed),
            "lost" => Some(ShellJobStatus::Lost),
            _ => None,
        }
    }
}

/// Thread-safe, clonable SQLite database handle backed by `tokio::task::spawn_blocking`.
#[derive(Clone, Debug)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    /// Open (or create) a file-backed SQLite database in WAL mode and run migrations.
    pub fn open(path: impl AsRef<Path>) -> StoreResult<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut conn = Connection::open(path)?;
        schema::configure_pragmas(&conn, false)?;
        schema::run_migrations(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Open an isolated in-memory SQLite database and run migrations (primarily for tests).
    pub fn open_in_memory() -> StoreResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        schema::configure_pragmas(&conn, true)?;
        schema::run_migrations(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Run a blocking closure with exclusive access to the SQLite connection on Tokio's blocking pool.
    pub async fn call<F, T>(&self, f: F) -> StoreResult<T>
    where
        F: FnOnce(&mut Connection) -> StoreResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock().map_err(|_| StoreError::LockPoisoned)?;
            f(&mut guard)
        })
        .await?
    }

    /// Run a synchronous closure on the SQLite connection (for non-async contexts or unit setup).
    pub fn with_conn_sync<F, T>(&self, f: F) -> StoreResult<T>
    where
        F: FnOnce(&mut Connection) -> StoreResult<T>,
    {
        let mut guard = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        f(&mut guard)
    }

    // -------------------------------------------------------------------------
    // Bots CRUD
    // -------------------------------------------------------------------------

    pub async fn create_bot(&self, req: CreateBotRequest) -> StoreResult<BotProfile> {
        self.call(move |conn| create_bot_sync(conn, req)).await
    }

    pub async fn get_bot(&self, id: &str) -> StoreResult<Option<BotProfile>> {
        let id = id.to_string();
        self.call(move |conn| get_bot_sync(conn, &id)).await
    }

    pub async fn get_primary_bot(&self) -> StoreResult<Option<BotProfile>> {
        self.call(get_primary_bot_sync).await
    }

    pub async fn list_bots(&self) -> StoreResult<Vec<BotProfile>> {
        self.call(list_bots_sync).await
    }

    pub async fn update_bot(
        &self,
        id: &str,
        req: UpdateBotRequest,
    ) -> StoreResult<Option<BotProfile>> {
        let id = id.to_string();
        self.call(move |conn| update_bot_sync(conn, &id, req)).await
    }

    pub async fn set_primary_bot(&self, id: &str) -> StoreResult<Option<BotProfile>> {
        let id = id.to_string();
        self.call(move |conn| {
            update_bot_sync(
                conn,
                &id,
                UpdateBotRequest {
                    is_primary: Some(true),
                    ..Default::default()
                },
            )
        })
        .await
    }

    pub async fn delete_bot(&self, id: &str) -> StoreResult<bool> {
        let id = id.to_string();
        self.call(move |conn| {
            let primary: Option<i64> = conn
                .query_row(
                    "SELECT is_primary FROM bots WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(is_primary) = primary else {
                return Ok(false);
            };
            if is_primary != 0 {
                return Err(StoreError::CannotDeletePrimary(id));
            }
            let changed = conn.execute("DELETE FROM bots WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
        .await
    }

    /// Soft-deletes a bot: stamps deleted_at, archives its unarchived
    /// messages, returns how many messages were archived by this call.
    /// Primary bots are refused.
    pub async fn archive_bot(&self, bot_id: &str) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| archive_bot_sync(conn, &bot_id)).await
    }

    /// Permanently deletes a bot: all of its messages, its memories, and
    /// the bot row. Returns the archived-message count measured before
    /// deletion (for the delete response). Primary bots are refused.
    pub async fn hard_delete_bot(&self, bot_id: &str) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| hard_delete_bot_sync(conn, &bot_id)).await
    }

    /// Lists soft-deleted bots with their archived-message counts,
    /// most recently deleted first.
    pub async fn list_archived_bots(&self) -> StoreResult<Vec<ArchivedBotSummary>> {
        self.call(list_archived_bots_sync).await
    }

    // -------------------------------------------------------------------------
    // Bot compaction state (stored on the bots row)
    // -------------------------------------------------------------------------

    /// Returns the compaction state of a bot's chat (summary + cutoff message),
    /// or None when no such bot exists. A bot that was never compacted returns
    /// a state whose fields are both None.
    pub async fn get_bot_compaction_state(
        &self,
        bot_id: &str,
    ) -> StoreResult<Option<BotCompactionState>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| get_bot_compaction_state_sync(conn, &bot_id))
            .await
    }

    /// Replaces a bot's compaction state. Passing None for both fields resets
    /// compaction (the clear flow calls this after archiving messages);
    /// passing Some values records a fresh compaction. Returns the new state,
    /// or None when no such bot exists.
    pub async fn update_bot_compaction(
        &self,
        bot_id: &str,
        summary_markdown: Option<&str>,
        compacted_up_to_message_id: Option<&str>,
    ) -> StoreResult<Option<BotCompactionState>> {
        let bot_id = bot_id.to_string();
        let summary_markdown = summary_markdown.map(str::to_string);
        let compacted_up_to_message_id = compacted_up_to_message_id.map(str::to_string);
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            let changed = conn.execute(
                "UPDATE bots SET compaction_summary = ?1, compacted_up_to_message_id = ?2, updated_at = ?3 WHERE id = ?4",
                params![summary_markdown, compacted_up_to_message_id, now, bot_id],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            get_bot_compaction_state_sync(conn, &bot_id)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Messages CRUD + Pruning + FTS5 Search
    // -------------------------------------------------------------------------

    pub async fn append_message(&self, msg: NewMessage) -> StoreResult<MessageDto> {
        self.call(move |conn| append_message_sync(conn, msg)).await
    }

    /// Registers a freshly uploaded file as an unbound attachment. The
    /// caller writes the bytes to `rel_path` first (or removes them again
    /// when this fails) so rows never point at missing files.
    pub async fn create_attachment(&self, att: NewAttachment) -> StoreResult<AttachmentDto> {
        self.call(move |conn| create_attachment_sync(conn, att)).await
    }

    /// Fetches attachments by id, in input order; unknown ids are skipped.
    pub async fn get_attachments(&self, ids: &[String]) -> StoreResult<Vec<AttachmentDto>> {
        let ids = ids.to_vec();
        self.call(move |conn| get_attachments_sync(conn, &ids)).await
    }

    /// Binds unbound uploads to the persisted user message, atomically.
    /// Unknown or already-bound-to-another-message ids fail the whole bind.
    pub async fn bind_attachments(
        &self,
        ids: &[String],
        bot_id: &str,
        message_id: &str,
    ) -> StoreResult<Vec<AttachmentDto>> {
        let ids = ids.to_vec();
        let bot_id = bot_id.to_string();
        let message_id = message_id.to_string();
        self.call(move |conn| bind_attachments_sync(conn, &ids, &bot_id, &message_id)).await
    }

    /// Uploads that were never sent (drafts abandoned before sending).
    pub async fn list_unbound_attachments(&self) -> StoreResult<Vec<AttachmentDto>> {
        self.call(|conn| list_unbound_attachments_sync(conn)).await
    }

    /// Deletes one attachment row, returning it so the caller can remove
    /// the file it pointed at. `Ok(None)` when the id is unknown.
    pub async fn delete_attachment(&self, id: &str) -> StoreResult<Option<AttachmentDto>> {
        let id = id.to_string();
        self.call(move |conn| delete_attachment_sync(conn, &id)).await
    }

    /// All attachments bound to a bot (for file cleanup before the bot's
    /// rows are permanently deleted).
    pub async fn list_attachments_for_bot(&self, bot_id: &str) -> StoreResult<Vec<AttachmentDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_attachments_for_bot_sync(conn, &bot_id)).await
    }

    /// Attachments whose message is archived (for file cleanup before the
    /// archived messages are permanently deleted).
    pub async fn list_attachments_for_archived_messages(
        &self,
        bot_id: &str,
    ) -> StoreResult<Vec<AttachmentDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_attachments_for_archived_messages_sync(conn, &bot_id)).await
    }

    /// Atomically appends an assistant message together with every tool result it declared.
    ///
    /// The assistant row, all tool rows, and the `bots.updated_at` bump commit in a single
    /// SQLite transaction, so a cancelled/errored turn can never leave an assistant message whose
    /// `tool_calls` have no matching `tool` rows (which providers reject with HTTP 400).
    ///
    /// Every tool result must name one of `assistant.tool_calls` by `tool_call_id`, and callers
    /// must supply one result (a stub is fine) per declared call. Either violation is rejected
    /// before any row is written.
    pub async fn append_assistant_tool_turn(
        &self,
        assistant: NewMessage,
        tool_results: Vec<NewMessage>,
    ) -> StoreResult<(MessageDto, Vec<MessageDto>)> {
        self.call(move |conn| append_assistant_tool_turn_sync(conn, assistant, tool_results))
            .await
    }

    pub async fn get_message(&self, id: &str) -> StoreResult<Option<MessageDto>> {
        let id = id.to_string();
        self.call(move |conn| get_message_sync(conn, &id)).await
    }

    pub async fn list_messages(&self, bot_id: &str) -> StoreResult<Vec<MessageDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_messages_sync(conn, &bot_id))
            .await
    }

    /// Returns only messages after `bots.compacted_up_to_message_id` (or all if uncompacted).
    pub async fn list_active_messages(&self, bot_id: &str) -> StoreResult<Vec<MessageDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_active_messages_sync(conn, &bot_id))
            .await
    }

    /// Marks `is_pruned = 1` without deleting or mutating raw `content_text`.
    pub async fn mark_message_pruned(
        &self,
        id: &str,
        raw_artifact_path: Option<&str>,
    ) -> StoreResult<bool> {
        let id = id.to_string();
        let raw_artifact_path = raw_artifact_path.map(str::to_string);
        self.call(move |conn| {
            let changed = match raw_artifact_path {
                Some(path) => conn.execute(
                    "UPDATE messages SET is_pruned = 1, raw_artifact_path = ?1 WHERE id = ?2",
                    params![path, id],
                )?,
                None => conn.execute(
                    "UPDATE messages SET is_pruned = 1 WHERE id = ?1",
                    params![id],
                )?,
            };
            Ok(changed > 0)
        })
        .await
    }

    /// FTS5 full-text search across messages within a bot's chat.
    pub async fn search_messages(
        &self,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> StoreResult<Vec<MessageDto>> {
        let bot_id = bot_id.to_string();
        let query = query.to_string();
        self.call(move |conn| search_messages_sync(conn, &bot_id, &query, limit))
            .await
    }

    /// Latest page of a bot's non-archived messages in ascending order.
    /// `before` is an exclusive cursor message id: the page ends just
    /// above it. Rowid-based, so archived rows cannot shift the window.
    pub async fn list_messages_paged(
        &self,
        bot_id: &str,
        before: Option<String>,
        limit: usize,
    ) -> StoreResult<Vec<MessageDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_messages_paged_sync(conn, &bot_id, before, limit))
            .await
    }

    /// FTS5 search across a bot's messages, including archived
    /// messages (the vault), newest first.
    pub async fn search_messages_for_bot(
        &self,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> StoreResult<Vec<MessageDto>> {
        let bot_id = bot_id.to_string();
        let query = query.to_string();
        self.call(move |conn| search_messages_for_bot_sync(conn, &bot_id, &query, limit))
            .await
    }

    /// Archives every not-yet-archived message of a bot.
    pub async fn archive_bot_messages(&self, bot_id: &str) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| archive_bot_messages_sync(conn, &bot_id))
            .await
    }

    /// Permanently deletes a bot's archived messages (memories untouched).
    pub async fn delete_archived_messages(&self, bot_id: &str) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| delete_archived_messages_sync(conn, &bot_id))
            .await
    }

    // -------------------------------------------------------------------------
    // Memories CRUD + FTS5 Search
    // -------------------------------------------------------------------------

    pub async fn add_memory(&self, item: NewMemory) -> StoreResult<MemoryItemDto> {
        self.call(move |conn| add_memory_sync(conn, item)).await
    }

    pub async fn get_memory(&self, id: &str) -> StoreResult<Option<MemoryItemDto>> {
        let id = id.to_string();
        self.call(move |conn| get_memory_sync(conn, &id)).await
    }

    pub async fn list_memories(
        &self,
        bot_id: &str,
        scope: Option<&str>,
        limit: usize,
    ) -> StoreResult<Vec<MemoryItemDto>> {
        let bot_id = bot_id.to_string();
        let scope = scope.map(str::to_string);
        self.call(move |conn| list_memories_sync(conn, &bot_id, scope.as_deref(), limit))
            .await
    }

    pub async fn update_memory(
        &self,
        id: &str,
        content: &str,
    ) -> StoreResult<Option<MemoryItemDto>> {
        let id = id.to_string();
        let content = content.to_string();
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            let changed = conn.execute(
                "UPDATE memories SET content = ?1, updated_at = ?2 WHERE id = ?3",
                params![content, now, id],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            get_memory_sync(conn, &id)
        })
        .await
    }

    pub async fn delete_memory(&self, id: &str) -> StoreResult<bool> {
        let id = id.to_string();
        self.call(move |conn| {
            let changed = conn.execute("DELETE FROM memories WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
        .await
    }

    /// FTS5 full-text search across long-term memories for a bot.
    pub async fn search_memories(
        &self,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> StoreResult<Vec<MemoryItemDto>> {
        let bot_id = bot_id.to_string();
        let query = query.to_string();
        self.call(move |conn| search_memories_sync(conn, &bot_id, &query, limit))
            .await
    }

    /// A bot's pinned memories, newest first.
    pub async fn list_pinned_memories(&self, bot_id: &str) -> StoreResult<Vec<MemoryItemDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_pinned_memories_sync(conn, &bot_id))
            .await
    }

    /// Pins or unpins one memory entry.
    pub async fn set_memory_pinned(
        &self,
        id: &str,
        pinned: bool,
    ) -> StoreResult<Option<MemoryItemDto>> {
        let id = id.to_string();
        self.call(move |conn| set_memory_pinned_sync(conn, &id, pinned))
            .await
    }

    // -------------------------------------------------------------------------
    // Plugin KV
    // -------------------------------------------------------------------------

    pub async fn kv_get(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> StoreResult<Option<serde_json::Value>> {
        let plugin_id = plugin_id.to_string();
        let key = key.to_string();
        self.call(move |conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT value_json FROM plugin_kv WHERE plugin_id = ?1 AND key = ?2",
                    params![plugin_id, key],
                    |row| row.get(0),
                )
                .optional()?;
            match raw {
                Some(s) => Ok(Some(serde_json::from_str(&s)?)),
                None => Ok(None),
            }
        })
        .await
    }

    pub async fn kv_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: &serde_json::Value,
    ) -> StoreResult<()> {
        let plugin_id = plugin_id.to_string();
        let key = key.to_string();
        let value_json = serde_json::to_string(value)?;
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                r#"
                INSERT INTO plugin_kv (plugin_id, key, value_json, updated_at)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(plugin_id, key) DO UPDATE SET
                    value_json = excluded.value_json,
                    updated_at = excluded.updated_at
                "#,
                params![plugin_id, key, value_json, now],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn kv_delete(&self, plugin_id: &str, key: &str) -> StoreResult<bool> {
        let plugin_id = plugin_id.to_string();
        let key = key.to_string();
        self.call(move |conn| {
            let changed = conn.execute(
                "DELETE FROM plugin_kv WHERE plugin_id = ?1 AND key = ?2",
                params![plugin_id, key],
            )?;
            Ok(changed > 0)
        })
        .await
    }

    pub async fn kv_list(&self, plugin_id: &str) -> StoreResult<Vec<(String, serde_json::Value)>> {
        let plugin_id = plugin_id.to_string();
        self.call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT key, value_json FROM plugin_kv WHERE plugin_id = ?1 ORDER BY key ASC",
            )?;
            let mut rows = stmt.query(params![plugin_id])?;
            let mut out = Vec::new();
            while let Some(row) = rows.next()? {
                let k: String = row.get(0)?;
                let v_str: String = row.get(1)?;
                out.push((k, serde_json::from_str(&v_str)?));
            }
            Ok(out)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Events Log (cursor-based sync)
    // -------------------------------------------------------------------------

    pub async fn append_event(
        &self,
        bot_id: Option<&str>,
        kind: &EventKind,
    ) -> StoreResult<EventEnvelope> {
        let bot_id = bot_id.map(str::to_string);
        let kind = kind.clone();
        self.call(move |conn| append_event_sync(conn, bot_id.as_deref(), &kind))
            .await
    }

    pub async fn events_since(
        &self,
        since_event_id: i64,
        limit: Option<usize>,
    ) -> StoreResult<Vec<EventEnvelope>> {
        self.call(move |conn| events_since_sync(conn, since_event_id, limit))
            .await
    }

    pub async fn latest_event_id(&self) -> StoreResult<i64> {
        self.call(|conn| {
            let id: i64 =
                conn.query_row("SELECT COALESCE(MAX(event_id), 0) FROM events", [], |row| {
                    row.get(0)
                })?;
            Ok(id)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Approvals persistence (atomic transition for ApprovalGate)
    // -------------------------------------------------------------------------

    pub async fn insert_approval(&self, approval: &ApprovalRequest) -> StoreResult<()> {
        let approval = approval.clone();
        self.call(move |conn| insert_approval_sync(conn, &approval))
            .await
    }

    pub async fn get_approval(&self, id: &str) -> StoreResult<Option<ApprovalRequest>> {
        let id = id.to_string();
        self.call(move |conn| get_approval_sync(conn, &id)).await
    }

    pub async fn list_approvals(
        &self,
        status: Option<ApprovalStatus>,
    ) -> StoreResult<Vec<ApprovalRequest>> {
        self.call(move |conn| list_approvals_sync(conn, status))
            .await
    }

    /// Atomically transitions `pending -> new_status`.
    /// Returns `Some((row, true))` if this call performed the transition,
    /// `Some((existing_row, false))` if it had already been decided, or `None` if id doesn't exist.
    pub async fn transition_approval_atomic(
        &self,
        id: &str,
        new_status: ApprovalStatus,
        decided_by: &str,
        decided_at: &str,
    ) -> StoreResult<Option<(ApprovalRequest, bool)>> {
        let id = id.to_string();
        let decided_by = decided_by.to_string();
        let decided_at = decided_at.to_string();
        self.call(move |conn| {
            transition_approval_atomic_sync(conn, &id, new_status, &decided_by, &decided_at)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Telemetry Usage Records
    // -------------------------------------------------------------------------

    pub async fn record_usage(&self, usage: UsageRecord) -> StoreResult<()> {
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                r#"
                INSERT INTO usage_records (
                    bot_id, provider, model,
                    prompt_tokens, completion_tokens, cached_tokens, cache_creation_tokens,
                    estimated_cost_usd, cost_known, usage_estimated, meter_source, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                "#,
                params![
                    usage.bot_id,
                    usage.provider,
                    usage.model,
                    usage.prompt_tokens as i64,
                    usage.completion_tokens as i64,
                    usage.cached_tokens as i64,
                    usage.cache_creation_tokens as i64,
                    usage.estimated_cost_usd,
                    if usage.cost_known { 1 } else { 0 },
                    if usage.usage_estimated { 1 } else { 0 },
                    usage.meter_source,
                    now
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn get_usage_totals(&self) -> StoreResult<UsageTotals> {
        self.call(|conn| usage_totals_for(conn, None)).await
    }

    /// Totals for one bot (served by `idx_usage_records_bot_id`), used by the
    /// per-turn usage meter so the model sees only its own conversation's spend.
    pub async fn get_usage_totals_for_bot(&self, bot_id: &str) -> StoreResult<UsageTotals> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| usage_totals_for(conn, Some(&bot_id)))
            .await
    }

    /// Per-provider token/cost totals (one entry per stored provider value).
    ///
    /// Same aggregation as get_usage_totals, grouped by provider, so the
    /// telemetry breakdown can attribute spend to a rail without re-deriving the
    /// cost rules. Providers the caller cannot map to a rail are still returned;
    /// mapping stays the caller's job via rail_id_for_provider.
    pub async fn get_usage_totals_by_provider(&self) -> StoreResult<Vec<(String, UsageTotals)>> {
        self.call(|conn| usage_totals_by_provider(conn)).await
    }

    /// Number of usage rows recorded today (UTC) per provider.
    ///
    /// One row is one model call, so this is the per-provider request count for
    /// the current UTC day - the counter the OpenCode free-tier fallback limits on.
    pub async fn get_today_request_counts(&self) -> StoreResult<Vec<(String, u64)>> {
        self.call(|conn| today_request_counts(conn)).await
    }

    /// Appends a subscription-quota observation. Observations are append-only history:
    /// they are never summed with token charges and never converted into dollars.
    pub async fn record_quota_observation(&self, obs: QuotaObservation) -> StoreResult<()> {
        self.call(move |conn| {
            let observed_at = if obs.observed_at.trim().is_empty() {
                Utc::now().to_rfc3339()
            } else {
                obs.observed_at
            };
            // An empty label means the caller predates per-window quotas; store the
            // legacy label rather than an empty window that would never group.
            let window_label = if obs.window_label.trim().is_empty() {
                default_quota_window_label()
            } else {
                obs.window_label
            };
            conn.execute(
                r#"
                INSERT INTO usage_quota_observations (
                    bot_id, provider, source, remaining_percentage, used, size,
                    reset_at, is_unlimited, raw_json, observed_at,
                    window_label, wallet_usd
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                "#,
                params![
                    obs.bot_id,
                    obs.provider,
                    obs.source,
                    obs.remaining_percentage,
                    obs.used.map(|v| v as i64),
                    obs.size.map(|v| v as i64),
                    obs.reset_at,
                    if obs.is_unlimited { 1 } else { 0 },
                    obs.raw_json,
                    observed_at,
                    window_label,
                    obs.wallet_usd
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn latest_quota_observation(
        &self,
        bot_id: &str,
    ) -> StoreResult<Option<QuotaObservation>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| latest_quota_observation_sync(conn, &bot_id))
            .await
    }

    /// Most recent quota observation across every bot for `provider`, so telemetry
    /// can show the quota axis even when no bot is actively streaming.
    pub async fn latest_quota_observation_for_provider(
        &self,
        provider: &str,
    ) -> StoreResult<Option<QuotaObservation>> {
        let provider = provider.to_string();
        self.call(move |conn| {
            conn.query_row(
                r#"
                SELECT bot_id, provider, source, remaining_percentage, used, size,
                       reset_at, is_unlimited, raw_json, observed_at,
                       COALESCE(window_label, 'quota'), wallet_usd
                FROM usage_quota_observations
                WHERE provider = ?1
                ORDER BY observed_at DESC, id DESC
                LIMIT 1
                "#,
                params![provider],
                row_to_quota_observation,
            )
            .optional()
            .map_err(StoreError::from)
        })
        .await
    }

    /// Newest quota observation per window label for the provider.
    ///
    /// A provider can report several windows at once (5h, weekly, wallet), so this
    /// returns the latest row of each window instead of only the single newest row
    /// latest_quota_observation_for_provider returns. Rows written before
    /// migration v8 group under the legacy quota label.
    pub async fn latest_quota_observations_for_provider(
        &self,
        provider: &str,
    ) -> StoreResult<Vec<QuotaObservation>> {
        let provider = provider.to_string();
        self.call(move |conn| {
            let mut stmt = conn.prepare(
                r#"
                SELECT bot_id, provider, source, remaining_percentage, used, size,
                       reset_at, is_unlimited, raw_json, observed_at,
                       COALESCE(window_label, 'quota'), wallet_usd
                FROM (
                    SELECT *,
                           ROW_NUMBER() OVER (
                               PARTITION BY COALESCE(window_label, 'quota')
                               ORDER BY observed_at DESC, id DESC
                           ) AS rn
                    FROM usage_quota_observations
                    WHERE provider = ?1
                )
                WHERE rn = 1
                ORDER BY observed_at DESC, id DESC
                "#,
            )?;
            let rows = stmt.query_map(params![provider], row_to_quota_observation)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(StoreError::from)
        })
        .await
    }

    /// Most recent quota observation in the whole database (any bot, any provider).
    ///
    /// Telemetry is a global dashboard rather than a bot view, so it shows the newest
    /// snapshot there is; the per-bot meter uses [`Self::latest_quota_observation`].
    pub async fn latest_quota_observation_any(&self) -> StoreResult<Option<QuotaObservation>> {
        self.call(|conn| {
            conn.query_row(
                r#"
                SELECT bot_id, provider, source, remaining_percentage, used, size,
                       reset_at, is_unlimited, raw_json, observed_at,
                       COALESCE(window_label, 'quota'), wallet_usd
                FROM usage_quota_observations
                ORDER BY observed_at DESC, id DESC
                LIMIT 1
                "#,
                [],
                row_to_quota_observation,
            )
            .optional()
            .map_err(StoreError::from)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Turn journal (crash/cancel recovery for the agent loop)
    // -------------------------------------------------------------------------

    /// Registers a turn as `running`. Idempotent: re-beginning a known turn is a no-op.
    pub async fn begin_turn(&self, turn_id: &str, bot_id: &str) -> StoreResult<()> {
        let turn_id = turn_id.to_string();
        let bot_id = bot_id.to_string();
        self.call(move |conn| begin_turn_sync(conn, &turn_id, &bot_id))
            .await
    }

    /// Appends one journal step. Idempotent on `(turn_id, step_index)`.
    pub async fn journal_step(
        &self,
        turn_id: &str,
        bot_id: &str,
        step_index: i64,
        kind: &str,
        payload: &serde_json::Value,
    ) -> StoreResult<()> {
        let turn_id = turn_id.to_string();
        let bot_id = bot_id.to_string();
        let kind = kind.to_string();
        let payload = payload.clone();
        self.call(move |conn| {
            journal_step_sync(conn, &turn_id, &bot_id, step_index, &kind, &payload)
        })
        .await
    }

    /// Returns every journaled step for a turn in ascending `step_index` order.
    pub async fn journal_entries(&self, turn_id: &str) -> StoreResult<Vec<JournalEntry>> {
        let turn_id = turn_id.to_string();
        self.call(move |conn| journal_entries_sync(conn, &turn_id))
            .await
    }

    pub async fn finish_turn(
        &self,
        turn_id: &str,
        status: &str,
        stop_reason: Option<&str>,
    ) -> StoreResult<()> {
        let turn_id = turn_id.to_string();
        let status = status.to_string();
        let stop_reason = stop_reason.map(str::to_string);
        self.call(move |conn| finish_turn_sync(conn, &turn_id, &status, stop_reason.as_deref()))
            .await
    }

    /// Returns the recorded status for a turn, or `None` if it was never begun.
    pub async fn get_turn_status(&self, turn_id: &str) -> StoreResult<Option<String>> {
        let turn_id = turn_id.to_string();
        self.call(move |conn| {
            conn.query_row(
                "SELECT status FROM turns WHERE turn_id = ?1",
                params![turn_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(StoreError::from)
        })
        .await
    }

    /// Returns `(turn_id, bot_id)` for every turn still marked `running`.
    pub async fn unfinished_turns(&self) -> StoreResult<Vec<(String, String)>> {
        self.call(unfinished_turns_sync).await
    }

    /// Closes every turn left `running` by a previous process, returning how many were closed.
    ///
    /// A turn that was in flight when the daemon stopped can never resume: its `TurnContext`
    /// died with the process. Leaving the row `running` would make `/api/health` report a
    /// phantom turn forever and make "did this turn ever finish?" unanswerable, so boot marks
    /// them failed with an explicit reason instead of inventing a completion.
    pub async fn reconcile_interrupted_turns(&self) -> StoreResult<usize> {
        self.call(|conn| {
            let closed = conn.execute(
                r#"
                UPDATE turns
                SET status = 'failed',
                    stop_reason = 'interrupted_by_restart',
                    ended_at = ?1
                WHERE status = 'running'
                "#,
                params![Utc::now().to_rfc3339()],
            )?;
            Ok(closed)
        })
        .await
    }

    /// Deletes journal rows created strictly before `created_at` (RFC 3339). Returns rows deleted.
    pub async fn prune_journal_before(&self, created_at: &str) -> StoreResult<usize> {
        let created_at = created_at.to_string();
        self.call(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM turn_journal WHERE created_at < ?1",
                params![created_at],
            )?;
            Ok(deleted)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Durable tool permission policies ("allow always" / "allow for chat")
    // -------------------------------------------------------------------------

    /// Inserts (or replaces in place) the policy matching `(tool_name, bot_id, scope)`.
    pub async fn upsert_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
        scope: &str,
        pattern: Option<&str>,
    ) -> StoreResult<()> {
        let bot_id = bot_id.map(str::to_string);
        let tool_name = tool_name.to_string();
        let scope = scope.to_string();
        let pattern = pattern.map(str::to_string);
        self.call(move |conn| {
            upsert_tool_policy_sync(
                conn,
                bot_id.as_deref(),
                &tool_name,
                &scope,
                pattern.as_deref(),
            )
        })
        .await
    }

    /// Resolves the applicable policy: bot-chat-scoped exact match, then bot-scoped `always`,
    /// then global `always` (`bot_id IS NULL`).
    pub async fn find_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
    ) -> StoreResult<Option<ToolPolicy>> {
        let bot_id = bot_id.map(str::to_string);
        let tool_name = tool_name.to_string();
        self.call(move |conn| find_tool_policy_sync(conn, bot_id.as_deref(), &tool_name))
            .await
    }

    /// Deletes policies for one tool (or all tools when `None`). Returns rows deleted.
    pub async fn clear_tool_policies(&self, tool_name: Option<&str>) -> StoreResult<usize> {
        let tool_name = tool_name.map(str::to_string);
        self.call(move |conn| {
            let deleted = match tool_name.as_deref() {
                Some(name) => conn.execute(
                    "DELETE FROM tool_policies WHERE tool_name = ?1",
                    params![name],
                )?,
                None => conn.execute("DELETE FROM tool_policies", [])?,
            };
            Ok(deleted)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Background shell jobs (durable record; process supervision lives elsewhere)
    // -------------------------------------------------------------------------

    /// Persists a newly spawned background job. Fails if `job.job_id` already exists.
    pub async fn insert_shell_job(&self, job: ShellJobRecord) -> StoreResult<()> {
        self.call(move |conn| insert_shell_job_sync(conn, &job))
            .await
    }

    pub async fn get_shell_job(&self, job_id: &str) -> StoreResult<Option<ShellJobRecord>> {
        let job_id = job_id.to_string();
        self.call(move |conn| get_shell_job_sync(conn, &job_id))
            .await
    }

    /// Lists jobs newest first, optionally restricted to one status.
    pub async fn list_shell_jobs(
        &self,
        status: Option<ShellJobStatus>,
    ) -> StoreResult<Vec<ShellJobRecord>> {
        self.call(move |conn| list_shell_jobs_sync(conn, status))
            .await
    }

    /// Lists one bot's jobs newest first.
    pub async fn list_shell_jobs_for_bot(&self, bot_id: &str) -> StoreResult<Vec<ShellJobRecord>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_shell_jobs_for_bot_sync(conn, &bot_id))
            .await
    }

    /// Marks a job terminal, recording `exit_code`. Returns `true` only if this call performed
    /// the `running -> terminal` transition; a job that is already terminal is left untouched,
    /// so a duplicate observation can never overwrite a real exit code with a fabricated one.
    /// Passing `Running` is rejected with `false`: "finishing" into a non-terminal state would
    /// leave a half-closed row no reattach pass could interpret.
    pub async fn finish_shell_job(
        &self,
        job_id: &str,
        status: ShellJobStatus,
        exit_code: Option<i32>,
    ) -> StoreResult<bool> {
        let job_id = job_id.to_string();
        self.call(move |conn| finish_shell_job_sync(conn, &job_id, status, exit_code))
            .await
    }

    /// Bumps `last_seen_at` so a long-running job can be proven alive. Terminal jobs are left
    /// alone: their `last_seen_at` already records the moment they ended.
    pub async fn touch_shell_job(&self, job_id: &str) -> StoreResult<()> {
        let job_id = job_id.to_string();
        self.call(move |conn| {
            conn.execute(
                "UPDATE shell_jobs SET last_seen_at = ?1 WHERE job_id = ?2 AND status = 'running'",
                params![Utc::now().to_rfc3339(), job_id],
            )?;
            Ok(())
        })
        .await
    }

    /// Jobs still marked `running` — the boot-reattach candidate set.
    pub async fn running_shell_jobs(&self) -> StoreResult<Vec<ShellJobRecord>> {
        self.call(|conn| list_shell_jobs_sync(conn, Some(ShellJobStatus::Running)))
            .await
    }

    /// Deletes terminal job rows that became terminal before `created_at` (RFC 3339),
    /// falling back to `started_at` when `ended_at` is unset. Running jobs are never pruned,
    /// however old: they may still own a live process. Returns rows deleted.
    pub async fn prune_shell_jobs_before(&self, created_at: &str) -> StoreResult<usize> {
        let created_at = created_at.to_string();
        self.call(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM shell_jobs \
                 WHERE status <> 'running' AND COALESCE(ended_at, started_at) < ?1",
                params![created_at],
            )?;
            Ok(deleted)
        })
        .await
    }
}

// =============================================================================
// Synchronous SQLite Implementations
// =============================================================================

fn enum_to_str<T: Serialize>(value: &T) -> StoreResult<String> {
    let val = serde_json::to_value(value)?;
    match val {
        serde_json::Value::String(s) => Ok(s),
        other => Ok(other.to_string()),
    }
}

fn serialize_provider_config(cfg: &Option<ProviderConfig>) -> StoreResult<String> {
    match cfg {
        Some(c) => Ok(serde_json::to_string(c)?),
        None => Ok("{}".to_string()),
    }
}

fn deserialize_provider_config(raw: &str) -> Result<Option<ProviderConfig>, serde_json::Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "null" {
        return Ok(None);
    }
    let cfg: ProviderConfig = serde_json::from_str(trimmed)?;
    if cfg == ProviderConfig::default() {
        Ok(None)
    } else {
        Ok(Some(cfg))
    }
}

fn serialize_appearance(appearance: &BotAppearance) -> StoreResult<String> {
    Ok(serde_json::to_string(appearance)?)
}

fn deserialize_appearance(raw: &str) -> Result<BotAppearance, serde_json::Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "null" {
        return Ok(BotAppearance::default());
    }
    serde_json::from_str(trimmed)
}

/// Validate and normalize a bot appearance payload before persistence.
fn validate_appearance(mut appearance: BotAppearance) -> StoreResult<BotAppearance> {
    let body = appearance.body_id.trim().to_string();
    if body.is_empty() {
        appearance.body_id = String::new();
    } else if APPEARANCE_BODY_IDS.contains(&body.as_str()) {
        appearance.body_id = body;
    } else {
        return Err(StoreError::Validation(format!(
            "unknown appearance body_id '{body}'"
        )));
    }

    if let Some(hue) = appearance.hue {
        if !APPEARANCE_HUE_PRESETS.contains(&hue) {
            return Err(StoreError::Validation(format!(
                "appearance hue {hue} is not in the preset whitelist"
            )));
        }
    }

    if let Some(color) = appearance.custom_color.as_mut() {
        let normalized = color.trim().to_ascii_lowercase();
        if normalized.is_empty() {
            appearance.custom_color = None;
        } else {
            let hex_ok = normalized.len() == 7
                && normalized.starts_with('#')
                && normalized[1..].chars().all(|c| c.is_ascii_hexdigit());
            if !hex_ok {
                return Err(StoreError::Validation(format!(
                    "appearance custom_color must be lowercase #rrggbb, got '{color}'"
                )));
            }
            *color = normalized;
        }
    }

    if let Some(mood) = appearance.mood.as_mut() {
        let normalized = mood.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "" => appearance.mood = None,
            "neutral" | "happy" => *mood = normalized,
            other => {
                return Err(StoreError::Validation(format!(
                    "appearance mood must be 'neutral' or 'happy', got '{other}'"
                )));
            }
        }
    }

    if let Some(url) = appearance.image_data_url.as_mut() {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            appearance.image_data_url = None;
        } else {
            if trimmed.len() > APPEARANCE_IMAGE_MAX_CHARS {
                return Err(StoreError::Validation(format!(
                    "appearance image_data_url exceeds {APPEARANCE_IMAGE_MAX_CHARS} characters"
                )));
            }
            let ok_mime = trimmed.starts_with("data:image/png;base64,")
                || trimmed.starts_with("data:image/jpeg;base64,")
                || trimmed.starts_with("data:image/jpg;base64,")
                || trimmed.starts_with("data:image/webp;base64,")
                || trimmed.starts_with("data:image/gif;base64,");
            if !ok_mime {
                return Err(StoreError::Validation(
                    "appearance image_data_url must be a raster data URL (png/jpeg/webp/gif)"
                        .into(),
                ));
            }
            *url = trimmed.to_string();
        }
    }

    Ok(appearance)
}

fn create_bot_sync(conn: &mut Connection, req: CreateBotRequest) -> StoreResult<BotProfile> {
    let tx = conn.transaction()?;
    let id = format!("bot_{}", Uuid::new_v4().simple());
    let now = Utc::now().to_rfc3339();
    let role = req.role.unwrap_or(BotRole::Worker);
    let is_primary = req.is_primary.unwrap_or(role == BotRole::Primary);
    let enabled_plugins = req.enabled_plugins.unwrap_or_default();
    let max_delegation_depth = req.max_delegation_depth.unwrap_or(3);

    if is_primary {
        tx.execute("UPDATE bots SET is_primary = 0 WHERE is_primary = 1", [])?;
    }

    let role_str = enum_to_str(&role)?;
    let provider_str = enum_to_str(&req.provider)?;
    let plugins_json = serde_json::to_string(&enabled_plugins)?;
    let provider_config_json = serialize_provider_config(&req.provider_config)?;
    let appearance = validate_appearance(req.appearance.unwrap_or_default())?;
    let appearance_json = serialize_appearance(&appearance)?;

    tx.execute(
        r#"
        INSERT INTO bots (
            id, name, role, provider, model, base_url, provider_config_json, system_prompt,
            is_primary, enabled_plugins_json, max_delegation_depth, appearance_json,
            created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
        "#,
        params![
            id,
            req.name,
            role_str,
            provider_str,
            req.model,
            req.base_url,
            provider_config_json,
            req.system_prompt,
            if is_primary { 1 } else { 0 },
            plugins_json,
            max_delegation_depth as i64,
            appearance_json,
            now,
            now
        ],
    )?;
    tx.commit()?;

    get_bot_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("bot {id} missing after insert")))
}

fn row_to_bot(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotProfile> {
    let role_str: String = row.get(2)?;
    let provider_str: String = row.get(3)?;
    let provider_config_json: String = row.get(6)?;
    let is_primary_int: i64 = row.get(8)?;
    let plugins_json: String = row.get(9)?;
    let max_depth: i64 = row.get(10)?;
    let appearance_json: String = row.get(11)?;

    let role: BotRole =
        serde_json::from_value(serde_json::Value::String(role_str)).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?;
    let provider: ProviderKind = serde_json::from_value(serde_json::Value::String(provider_str))
        .map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?;
    let provider_config = deserialize_provider_config(&provider_config_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let enabled_plugins: Vec<String> = serde_json::from_str(&plugins_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(9, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let appearance = deserialize_appearance(&appearance_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(11, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(BotProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        role,
        provider,
        model: row.get(4)?,
        base_url: row.get(5)?,
        provider_config,
        system_prompt: row.get(7)?,
        is_primary: is_primary_int != 0,
        enabled_plugins,
        max_delegation_depth: max_depth.max(0) as u32,
        appearance,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

const BOT_SELECT_COLUMNS: &str = r#"
    id, name, role, provider, model, base_url, provider_config_json, system_prompt,
    is_primary, enabled_plugins_json, max_delegation_depth, appearance_json,
    created_at, updated_at
"#;

fn get_bot_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<BotProfile>> {
    conn.query_row(
        &format!(
            "SELECT {BOT_SELECT_COLUMNS} FROM bots WHERE id = ?1 AND deleted_at IS NULL"
        ),
        params![id],
        row_to_bot,
    )
    .optional()
    .map_err(StoreError::from)
}

fn get_primary_bot_sync(conn: &mut Connection) -> StoreResult<Option<BotProfile>> {
    conn.query_row(
        &format!(
            "SELECT {BOT_SELECT_COLUMNS} FROM bots WHERE is_primary = 1 AND deleted_at IS NULL
             ORDER BY created_at ASC LIMIT 1"
        ),
        [],
        row_to_bot,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_bots_sync(conn: &mut Connection) -> StoreResult<Vec<BotProfile>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {BOT_SELECT_COLUMNS} FROM bots WHERE deleted_at IS NULL
         ORDER BY is_primary DESC, created_at ASC"
    ))?;
    let rows = stmt.query_map([], row_to_bot)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn update_bot_sync(
    conn: &mut Connection,
    id: &str,
    req: UpdateBotRequest,
) -> StoreResult<Option<BotProfile>> {
    let Some(mut bot) = get_bot_sync(conn, id)? else {
        return Ok(None);
    };

    let provider_changed = req.provider.is_some_and(|p| p != bot.provider);
    if provider_changed {
        if req.base_url.is_none() {
            bot.base_url = None;
        }
        if req.provider_config.is_none() {
            bot.provider_config = None;
        }
    }

    if let Some(name) = req.name {
        bot.name = name;
    }
    if let Some(role) = req.role {
        bot.role = role;
    }
    if let Some(provider) = req.provider {
        bot.provider = provider;
    }
    if let Some(model) = req.model {
        bot.model = model;
    }
    if let Some(base_url) = req.base_url {
        let trimmed = base_url.trim();
        bot.base_url = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(provider_config) = req.provider_config {
        bot.provider_config = if provider_config == ProviderConfig::default() {
            None
        } else {
            Some(provider_config)
        };
    }
    if let Some(system_prompt) = req.system_prompt {
        bot.system_prompt = system_prompt;
    }
    if let Some(is_primary) = req.is_primary {
        bot.is_primary = is_primary;
    }
    if let Some(enabled_plugins) = req.enabled_plugins {
        bot.enabled_plugins = enabled_plugins;
    }
    if let Some(max_depth) = req.max_delegation_depth {
        bot.max_delegation_depth = max_depth;
    }
    if let Some(appearance) = req.appearance {
        bot.appearance = validate_appearance(appearance)?;
    }
    bot.updated_at = Utc::now().to_rfc3339();

    let role_str = enum_to_str(&bot.role)?;
    let provider_str = enum_to_str(&bot.provider)?;
    let plugins_json = serde_json::to_string(&bot.enabled_plugins)?;
    let provider_config_json = serialize_provider_config(&bot.provider_config)?;
    let appearance_json = serialize_appearance(&bot.appearance)?;

    let tx = conn.transaction()?;
    if bot.is_primary {
        tx.execute(
            "UPDATE bots SET is_primary = 0 WHERE is_primary = 1 AND id != ?1",
            params![id],
        )?;
    }
    tx.execute(
        r#"
        UPDATE bots SET
            name = ?1,
            role = ?2,
            provider = ?3,
            model = ?4,
            base_url = ?5,
            provider_config_json = ?6,
            system_prompt = ?7,
            is_primary = ?8,
            enabled_plugins_json = ?9,
            max_delegation_depth = ?10,
            appearance_json = ?11,
            updated_at = ?12
        WHERE id = ?13
        "#,
        params![
            bot.name,
            role_str,
            provider_str,
            bot.model,
            bot.base_url,
            provider_config_json,
            bot.system_prompt,
            if bot.is_primary { 1 } else { 0 },
            plugins_json,
            bot.max_delegation_depth as i64,
            appearance_json,
            bot.updated_at,
            id
        ],
    )?;
    tx.commit()?;

    get_bot_sync(conn, id)
}

fn get_bot_compaction_state_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Option<BotCompactionState>> {
    conn.query_row(
        "SELECT id, compaction_summary, compacted_up_to_message_id FROM bots WHERE id = ?1 AND deleted_at IS NULL",
        params![bot_id],
        |row| {
            Ok(BotCompactionState {
                bot_id: row.get(0)?,
                summary_markdown: row.get(1)?,
                compacted_up_to_message_id: row.get(2)?,
            })
        },
    )
    .optional()
    .map_err(StoreError::from)
}

fn resolve_message_id(msg: &NewMessage) -> String {
    msg.id
        .clone()
        .unwrap_or_else(|| format!("msg_{}", Uuid::new_v4().simple()))
}

/// Shared single-row insert used by `append_message` and `append_assistant_tool_turn`.
fn insert_message_row(
    tx: &rusqlite::Transaction<'_>,
    msg: &NewMessage,
    id: &str,
    now: &str,
) -> StoreResult<()> {
    let role_str = enum_to_str(&msg.role)?;
    let tool_calls_json = serde_json::to_string(&msg.tool_calls)?;

    tx.execute(
        r#"
        INSERT INTO messages (
            id, bot_id, role, content_text, tool_calls_json,
            tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)
        "#,
        params![
            id,
            msg.bot_id,
            role_str,
            msg.content_text,
            tool_calls_json,
            msg.tool_call_id,
            msg.token_count as i64,
            msg.raw_artifact_path,
            now
        ],
    )?;
    Ok(())
}

fn append_message_sync(conn: &mut Connection, msg: NewMessage) -> StoreResult<MessageDto> {
    let id = resolve_message_id(&msg);
    let now = Utc::now().to_rfc3339();

    let tx = conn.transaction()?;
    insert_message_row(&tx, &msg, &id, &now)?;
    tx.commit()?;

    get_message_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("message {id} missing after insert")))
}

fn append_assistant_tool_turn_sync(
    conn: &mut Connection,
    assistant: NewMessage,
    tool_results: Vec<NewMessage>,
) -> StoreResult<(MessageDto, Vec<MessageDto>)> {
    // Plain assistant text (no tool calls, no results) keeps `append_message` semantics exactly.
    if assistant.tool_calls.is_empty() && tool_results.is_empty() {
        let dto = append_message_sync(conn, assistant)?;
        return Ok((dto, Vec::new()));
    }

    if tool_results.len() < assistant.tool_calls.len() {
        return Err(StoreError::Validation(format!(
            "assistant message declares {} tool call(s) but only {} tool result(s) were supplied; \
             every tool call needs a result (a stub is enough)",
            assistant.tool_calls.len(),
            tool_results.len()
        )));
    }

    let declared: Vec<&str> = assistant
        .tool_calls
        .iter()
        .map(|tc| tc.id.as_str())
        .collect();
    for result in &tool_results {
        let Some(call_id) = result.tool_call_id.as_deref() else {
            return Err(StoreError::Validation(
                "tool result message is missing tool_call_id".to_string(),
            ));
        };
        if !declared.contains(&call_id) {
            return Err(StoreError::Validation(format!(
                "tool result tool_call_id '{call_id}' does not match any id in the assistant \
                 message's tool_calls"
            )));
        }
        if result.bot_id != assistant.bot_id {
            return Err(StoreError::Validation(format!(
                "tool result for '{call_id}' belongs to bot '{}' but the assistant message \
                 belongs to bot '{}'",
                result.bot_id, assistant.bot_id
            )));
        }
    }

    let mut seen = std::collections::HashSet::with_capacity(tool_results.len());
    for result in &tool_results {
        let call_id = result.tool_call_id.as_deref().unwrap_or_default();
        if !seen.insert(call_id) {
            return Err(StoreError::Validation(format!(
                "duplicate tool result for tool_call_id '{call_id}'; each call needs exactly one \
                 result"
            )));
        }
    }

    let now = Utc::now().to_rfc3339();
    let assistant_id = resolve_message_id(&assistant);
    let mut tool_ids = Vec::with_capacity(tool_results.len());

    let tx = conn.transaction()?;
    insert_message_row(&tx, &assistant, &assistant_id, &now)?;
    for result in &tool_results {
        let tool_id = resolve_message_id(result);
        insert_message_row(&tx, result, &tool_id, &now)?;
        tool_ids.push(tool_id);
    }
    tx.commit()?;

    let assistant_dto = get_message_sync(conn, &assistant_id)?.ok_or_else(|| {
        StoreError::NotFound(format!("message {assistant_id} missing after insert"))
    })?;
    let mut tool_dtos = Vec::with_capacity(tool_ids.len());
    for tool_id in tool_ids {
        tool_dtos.push(get_message_sync(conn, &tool_id)?.ok_or_else(|| {
            StoreError::NotFound(format!("message {tool_id} missing after insert"))
        })?);
    }
    Ok((assistant_dto, tool_dtos))
}

fn row_to_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageDto> {
    let role_str: String = row.get(2)?;
    let tool_calls_json: String = row.get(4)?;
    let token_count: i64 = row.get(6)?;
    let is_pruned_int: i64 = row.get(7)?;

    let role: MessageRole =
        serde_json::from_value(serde_json::Value::String(role_str)).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?;
    let tool_calls: Vec<ToolCallDto> = serde_json::from_str(&tool_calls_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(MessageDto {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        role,
        content_text: row.get(3)?,
        tool_calls,
        tool_call_id: row.get(5)?,
        token_count: token_count.max(0) as u32,
        is_pruned: is_pruned_int != 0,
        raw_artifact_path: row.get(8)?,
        attachments: Vec::new(),
        created_at: row.get(9)?,
    })
}

fn row_to_attachment(row: &rusqlite::Row<'_>) -> rusqlite::Result<AttachmentDto> {
    Ok(AttachmentDto {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        message_id: row.get(2)?,
        filename: row.get(3)?,
        rel_path: row.get(4)?,
        content_type: row.get(5)?,
        size_bytes: row.get::<_, i64>(6)?.max(0) as u64,
        created_at: row.get(7)?,
    })
}

const ATTACHMENT_COLUMNS: &str =
    "id, bot_id, message_id, filename, rel_path, content_type, size_bytes, created_at";

/// Fills `attachments` on every message in one batch query (idempotent:
/// existing entries are cleared first, so delegating list functions that
/// already attached do not duplicate).
fn attach_attachments(conn: &Connection, messages: &mut [MessageDto]) -> StoreResult<()> {
    for m in messages.iter_mut() {
        m.attachments.clear();
    }
    if messages.is_empty() {
        return Ok(());
    }
    let placeholders = messages.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE message_id IN ({placeholders}) ORDER BY rowid ASC");
    let mut stmt = conn.prepare(&sql)?;
    let ids: Vec<&str> = messages.iter().map(|m| m.id.as_str()).collect();
    let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), row_to_attachment)?;
    let mut by_message: std::collections::HashMap<String, Vec<AttachmentDto>> = std::collections::HashMap::new();
    for r in rows {
        let att = r?;
        if let Some(mid) = &att.message_id {
            by_message.entry(mid.clone()).or_default().push(att);
        }
    }
    for m in messages.iter_mut() {
        if let Some(atts) = by_message.remove(&m.id) {
            m.attachments = atts;
        }
    }
    Ok(())
}


fn create_attachment_sync(conn: &mut Connection, att: NewAttachment) -> StoreResult<AttachmentDto> {
    let id = att.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO attachments (id, bot_id, message_id, filename, rel_path, content_type, size_bytes, created_at) VALUES (?1, NULL, NULL, ?2, ?3, ?4, ?5, ?6)",
        params![id, att.filename, att.rel_path, att.content_type, att.size_bytes as i64, now],
    )?;
    Ok(AttachmentDto {
        id,
        bot_id: None,
        message_id: None,
        filename: att.filename,
        rel_path: att.rel_path,
        content_type: att.content_type,
        size_bytes: att.size_bytes,
        created_at: now,
    })
}

fn get_attachments_sync(conn: &Connection, ids: &[String]) -> StoreResult<Vec<AttachmentDto>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE id IN ({placeholders})");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), row_to_attachment)?;
    let mut by_id: std::collections::HashMap<String, AttachmentDto> = std::collections::HashMap::new();
    for r in rows {
        let att = r?;
        by_id.insert(att.id.clone(), att);
    }
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

fn bind_attachments_sync(
    conn: &mut Connection,
    ids: &[String],
    bot_id: &str,
    message_id: &str,
) -> StoreResult<Vec<AttachmentDto>> {
    let tx = conn.transaction()?;
    let mut out = Vec::new();
    for id in ids {
        let existing: Option<AttachmentDto> = tx
            .query_row(
                &format!("SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE id = ?1"),
                params![id],
                row_to_attachment,
            )
            .optional()?;
        let Some(mut existing) = existing else {
            return Err(StoreError::NotFound(format!("attachment '{id}' not found")));
        };
        if let Some(bound) = &existing.message_id {
            if bound != message_id {
                return Err(StoreError::Validation(format!(
                    "attachment '{id}' is already bound to message '{bound}'"
                )));
            }
        }
        tx.execute(
            "UPDATE attachments SET bot_id = ?1, message_id = ?2 WHERE id = ?3",
            params![bot_id, message_id, id],
        )?;
        existing.bot_id = Some(bot_id.to_string());
        existing.message_id = Some(message_id.to_string());
        out.push(existing);
    }
    tx.commit()?;
    Ok(out)
}

fn list_unbound_attachments_sync(conn: &Connection) -> StoreResult<Vec<AttachmentDto>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE message_id IS NULL ORDER BY rowid ASC"
    ))?;
    let rows = stmt.query_map([], row_to_attachment)?;
    let mut out = Vec::new();
    for r in rows { out.push(r?); }
    Ok(out)
}

fn delete_attachment_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<AttachmentDto>> {
    let existing: Option<AttachmentDto> = conn
        .query_row(
            &format!("SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE id = ?1"),
            params![id],
            row_to_attachment,
        )
        .optional()?;
    if existing.is_some() {
        conn.execute("DELETE FROM attachments WHERE id = ?1", params![id])?;
    }
    Ok(existing)
}

fn list_attachments_for_bot_sync(conn: &Connection, bot_id: &str) -> StoreResult<Vec<AttachmentDto>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE bot_id = ?1 ORDER BY rowid ASC"
    ))?;
    let rows = stmt.query_map(params![bot_id], row_to_attachment)?;
    let mut out = Vec::new();
    for r in rows { out.push(r?); }
    Ok(out)
}

fn list_attachments_for_archived_messages_sync(
    conn: &Connection,
    bot_id: &str,
) -> StoreResult<Vec<AttachmentDto>> {
    let sql = "SELECT a.id, a.bot_id, a.message_id, a.filename, a.rel_path, a.content_type, a.size_bytes, a.created_at FROM attachments a INNER JOIN messages m ON m.id = a.message_id WHERE a.bot_id = ?1 AND m.archived_at IS NOT NULL ORDER BY a.rowid ASC";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![bot_id], row_to_attachment)?;
    let mut out = Vec::new();
    for r in rows { out.push(r?); }
    Ok(out)
}

fn get_message_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<MessageDto>> {
    let mut found = conn.query_row(
        r#"
        SELECT id, bot_id, role, content_text, tool_calls_json,
               tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
        FROM messages WHERE id = ?1
        "#,
        params![id],
        row_to_message,
    )
    .optional()
    .map_err(StoreError::from)?;
    if let Some(msg) = found.as_mut() {
        attach_attachments(conn, std::slice::from_mut(msg))?;
    }
    Ok(found)
}

fn list_messages_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<Vec<MessageDto>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, bot_id, role, content_text, tool_calls_json,
               tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
        FROM messages
        WHERE bot_id = ?1 AND archived_at IS NULL
        ORDER BY rowid ASC
        "#,
    )?;
    let rows = stmt.query_map(params![bot_id], row_to_message)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    attach_attachments(conn, &mut out)?;
    Ok(out)
}

fn list_active_messages_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<Vec<MessageDto>> {
    let cutoff_rowid: Option<i64> = conn
        .query_row(
            r#"
            SELECT m.rowid
            FROM bots b
            INNER JOIN messages m ON m.id = b.compacted_up_to_message_id AND m.bot_id = b.id
            WHERE b.id = ?1
            "#,
            params![bot_id],
            |row| row.get(0),
        )
        .optional()?;

    let mut out = Vec::new();
    match cutoff_rowid {
        Some(cutoff) => {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, bot_id, role, content_text, tool_calls_json,
                       tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
                FROM messages
                WHERE bot_id = ?1 AND rowid > ?2 AND archived_at IS NULL
                ORDER BY rowid ASC
                "#,
            )?;
            let rows = stmt.query_map(params![bot_id, cutoff], row_to_message)?;
            for r in rows {
                out.push(r?);
            }
        }
        None => {
            out = list_messages_sync(conn, bot_id)?;
        }
    }
    attach_attachments(conn, &mut out)?;
    Ok(out)
}

fn list_messages_paged_sync(
    conn: &mut Connection,
    bot_id: &str,
    before: Option<String>,
    limit: usize,
) -> StoreResult<Vec<MessageDto>> {
    let limit = limit.clamp(1, 500) as i64;
    // Rowid-based paging: SQL returns the newest-first page ending just
    // above the cursor row (or the latest page when there is no cursor),
    // and the result is reversed into ascending timeline order. Archived
    // rows never enter a page, and the cursor is resolved by rowid so a
    // since-archived cursor message still anchors the window correctly.
    let mut out = Vec::new();
    match before {
        Some(cursor_id) => {
            let cursor_rowid: Option<i64> = conn
                .query_row(
                    "SELECT rowid FROM messages WHERE id = ?1 AND bot_id = ?2",
                    params![cursor_id, bot_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(cursor_rowid) = cursor_rowid else {
                return Ok(Vec::new());
            };
            let mut stmt = conn.prepare(
                r#"
                SELECT id, bot_id, role, content_text, tool_calls_json,
                       tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
                FROM messages
                WHERE bot_id = ?1 AND archived_at IS NULL AND rowid < ?2
                ORDER BY rowid DESC
                LIMIT ?3
                "#,
            )?;
            let rows = stmt.query_map(params![bot_id, cursor_rowid, limit], row_to_message)?;
            for r in rows {
                out.push(r?);
            }
        }
        None => {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, bot_id, role, content_text, tool_calls_json,
                       tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
                FROM messages
                WHERE bot_id = ?1 AND archived_at IS NULL
                ORDER BY rowid DESC
                LIMIT ?2
                "#,
            )?;
            let rows = stmt.query_map(params![bot_id, limit], row_to_message)?;
            for r in rows {
                out.push(r?);
            }
        }
    }
    out.reverse();
    attach_attachments(conn, &mut out)?;
    Ok(out)
}

/// Sanitizes arbitrary user search input into safe quoted FTS5 terms.
/// Sanitizes arbitrary user search input into safe quoted FTS5 terms.
///
/// `join_with` is `" "` for implicit AND (precise, but a natural-language query
/// rarely matches every term) and `" OR "` for recall.
fn build_fts5_query_with(raw: &str, join_with: &str) -> Option<String> {
    let mut terms = Vec::new();
    let mut current = String::new();

    for ch in raw.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            current.push(ch);
        } else if !current.is_empty() {
            terms.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }

    if terms.is_empty() {
        return None;
    }

    let formatted: Vec<String> = terms
        .into_iter()
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect();
    Some(formatted.join(join_with))
}

fn build_fts5_query(raw: &str) -> Option<String> {
    build_fts5_query_with(raw, " ")
}

/// Same terms joined with OR, for the recall path where requiring every term of a
/// natural-language question would match nothing.
fn build_fts5_or_query(raw: &str) -> Option<String> {
    build_fts5_query_with(raw, " OR ")
}

fn search_messages_sync(
    conn: &mut Connection,
    bot_id: &str,
    query: &str,
    limit: usize,
) -> StoreResult<Vec<MessageDto>> {
    // Try the precise AND form first; a natural-language question rarely satisfies every
    // term, so fall back to OR which at least lets bm25 rank the partial matches.
    for join_or in [false, true] {
        let fts_query = if join_or {
            build_fts5_or_query(query)
        } else {
            build_fts5_query(query)
        };
        let Some(fts_query) = fts_query else {
            return Ok(Vec::new());
        };
        let limit = limit.clamp(1, 500) as i64;
        let mut stmt = conn.prepare(
            r#"
            SELECT m.id, m.bot_id, m.role, m.content_text, m.tool_calls_json,
                   m.tool_call_id, m.token_count, m.is_pruned, m.raw_artifact_path, m.created_at
            FROM messages_fts
            INNER JOIN messages m ON m.id = messages_fts.message_id
            WHERE messages_fts MATCH ?1 AND m.bot_id = ?2
            ORDER BY bm25(messages_fts), m.rowid DESC
            LIMIT ?3
            "#,
        )?;
        let rows = stmt.query_map(params![fts_query, bot_id, limit], row_to_message)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        if !out.is_empty() {
            attach_attachments(conn, &mut out)?;
            return Ok(out);
        }
    }
    Ok(Vec::new())
}

fn archive_bot_messages_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<u32> {
    let now = Utc::now().to_rfc3339();
    let changed = conn.execute(
        "UPDATE messages SET archived_at = ?1 WHERE bot_id = ?2 AND archived_at IS NULL",
        params![now, bot_id],
    )?;
    Ok(u32::try_from(changed).unwrap_or(u32::MAX))
}

fn delete_archived_messages_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<u32> {
    let changed = conn.execute(
        r#"
        DELETE FROM messages
        WHERE archived_at IS NOT NULL AND bot_id = ?1
        "#,
        params![bot_id],
    )?;
    Ok(u32::try_from(changed).unwrap_or(u32::MAX))
}

/// Loads a bot row regardless of soft-delete state, with its deleted_at.
/// row_to_bot reads the BOT_SELECT_COLUMNS prefix (indices 0..=13); the
/// deleted_at value rides along at index 14.
fn get_bot_including_deleted_sync(
    conn: &Connection,
    bot_id: &str,
) -> StoreResult<Option<(BotProfile, Option<String>)>> {
    conn.query_row(
        &format!(
            "SELECT {BOT_SELECT_COLUMNS}, deleted_at FROM bots WHERE id = ?1"
        ),
        params![bot_id],
        |row| {
            let bot = row_to_bot(row)?;
            let deleted_at: Option<String> = row.get(14)?;
            Ok((bot, deleted_at))
        },
    )
    .optional()
    .map_err(StoreError::from)
}

fn archive_bot_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<u32> {
    let Some((bot, deleted_at)) = get_bot_including_deleted_sync(conn, bot_id)? else {
        return Err(StoreError::NotFound(format!("bot {bot_id} not found")));
    };
    if bot.is_primary || bot.role == BotRole::Primary {
        return Err(StoreError::CannotDeletePrimary(bot_id.to_string()));
    }
    if deleted_at.is_some() {
        return Err(StoreError::NotFound(format!("bot {bot_id} not found")));
    }
    let now = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE bots SET deleted_at = ?1 WHERE id = ?2",
        params![now, bot_id],
    )?;
    let archived = tx.execute(
        "UPDATE messages SET archived_at = ?1 WHERE bot_id = ?2 AND archived_at IS NULL",
        params![now, bot_id],
    )?;
    tx.commit()?;
    Ok(u32::try_from(archived).unwrap_or(u32::MAX))
}

fn hard_delete_bot_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<u32> {
    let Some((bot, _deleted_at)) = get_bot_including_deleted_sync(conn, bot_id)? else {
        return Err(StoreError::NotFound(format!("bot {bot_id} not found")));
    };
    if bot.is_primary || bot.role == BotRole::Primary {
        return Err(StoreError::CannotDeletePrimary(bot_id.to_string()));
    }
    let tx = conn.transaction()?;
    let archived_messages: i64 = tx.query_row(
        "SELECT COUNT(*) FROM messages WHERE bot_id = ?1 AND archived_at IS NOT NULL",
        params![bot_id],
        |row| row.get(0),
    )?;
    tx.execute("DELETE FROM messages WHERE bot_id = ?1", params![bot_id])?;
    tx.execute("DELETE FROM memories WHERE bot_id = ?1", params![bot_id])?;
    tx.execute("DELETE FROM bots WHERE id = ?1", params![bot_id])?;
    tx.commit()?;
    Ok(u32::try_from(archived_messages).unwrap_or(u32::MAX))
}

fn list_archived_bots_sync(conn: &mut Connection) -> StoreResult<Vec<ArchivedBotSummary>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT b.id, b.name, b.deleted_at,
               (SELECT COUNT(*) FROM messages m
                WHERE m.bot_id = b.id AND m.archived_at IS NOT NULL)
        FROM bots b
        WHERE b.deleted_at IS NOT NULL
        ORDER BY b.deleted_at DESC
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        let archived_raw: i64 = row.get(3)?;
        Ok(ArchivedBotSummary {
            id: row.get(0)?,
            name: row.get(1)?,
            deleted_at: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            archived_messages: u32::try_from(archived_raw).unwrap_or(u32::MAX),
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn search_messages_for_bot_sync(
    conn: &mut Connection,
    bot_id: &str,
    query: &str,
    limit: usize,
) -> StoreResult<Vec<MessageDto>> {
    // The vault: every message of the bot, archived messages included,
    // newest first. Same AND-then-OR ladder as the per-bot search.
    for join_or in [false, true] {
        let fts_query = if join_or {
            build_fts5_or_query(query)
        } else {
            build_fts5_query(query)
        };
        let Some(fts_query) = fts_query else {
            return Ok(Vec::new());
        };
        let limit = limit.clamp(1, 500) as i64;
        let mut stmt = conn.prepare(
            r#"
            SELECT m.id, m.bot_id, m.role, m.content_text, m.tool_calls_json,
                   m.tool_call_id, m.token_count, m.is_pruned, m.raw_artifact_path, m.created_at
            FROM messages_fts
            INNER JOIN messages m ON m.id = messages_fts.message_id
            WHERE messages_fts MATCH ?1 AND m.bot_id = ?2
            ORDER BY m.rowid DESC
            LIMIT ?3
            "#,
        )?;
        let rows = stmt.query_map(params![fts_query, bot_id, limit], row_to_message)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        if !out.is_empty() {
            attach_attachments(conn, &mut out)?;
            return Ok(out);
        }
    }
    Ok(Vec::new())
}

fn add_memory_sync(conn: &mut Connection, item: NewMemory) -> StoreResult<MemoryItemDto> {
    let id = item
        .id
        .unwrap_or_else(|| format!("mem_{}", Uuid::new_v4().simple()));
    let now = Utc::now().to_rfc3339();
    conn.execute(
        r#"
        INSERT INTO memories (id, bot_id, scope, kind, content, created_at, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#,
        params![
            id,
            item.bot_id,
            item.scope,
            item.kind,
            item.content,
            now,
            now
        ],
    )?;

    get_memory_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("memory {id} missing after insert")))
}

fn row_to_memory(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryItemDto> {
    let pinned_raw: i64 = row.get(7)?;
    Ok(MemoryItemDto {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        scope: row.get(2)?,
        kind: row.get(3)?,
        content: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        pinned: pinned_raw != 0,
    })
}

fn get_memory_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<MemoryItemDto>> {
    conn.query_row(
        r#"
        SELECT id, bot_id, scope, kind, content, created_at, updated_at, pinned
        FROM memories WHERE id = ?1
        "#,
        params![id],
        row_to_memory,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_memories_sync(
    conn: &mut Connection,
    bot_id: &str,
    scope: Option<&str>,
    limit: usize,
) -> StoreResult<Vec<MemoryItemDto>> {
    let limit = limit.clamp(1, 500) as i64;
    let mut out = Vec::new();
    match scope {
        Some(sc) => {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, bot_id, scope, kind, content, created_at, updated_at, pinned
                FROM memories
                WHERE bot_id = ?1 AND scope = ?2
                ORDER BY updated_at DESC, rowid DESC
                LIMIT ?3
                "#,
            )?;
            let rows = stmt.query_map(params![bot_id, sc, limit], row_to_memory)?;
            for r in rows {
                out.push(r?);
            }
        }
        None => {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, bot_id, scope, kind, content, created_at, updated_at, pinned
                FROM memories
                WHERE bot_id = ?1
                ORDER BY updated_at DESC, rowid DESC
                LIMIT ?2
                "#,
            )?;
            let rows = stmt.query_map(params![bot_id, limit], row_to_memory)?;
            for r in rows {
                out.push(r?);
            }
        }
    }
    Ok(out)
}

fn search_memories_sync(
    conn: &mut Connection,
    bot_id: &str,
    query: &str,
    limit: usize,
) -> StoreResult<Vec<MemoryItemDto>> {
    // Same AND-then-OR ladder as message search: an all-terms match is the better
    // answer, but a natural-language query usually needs the broader pass.
    for join_or in [false, true] {
        let fts_query = if join_or {
            build_fts5_or_query(query)
        } else {
            build_fts5_query(query)
        };
        let Some(fts_query) = fts_query else {
            return Ok(Vec::new());
        };
        let limit = limit.clamp(1, 500) as i64;
        let mut stmt = conn.prepare(
            r#"
            SELECT m.id, m.bot_id, m.scope, m.kind, m.content, m.created_at, m.updated_at, m.pinned
            FROM memories_fts
            INNER JOIN memories m ON m.id = memories_fts.memory_id
            WHERE memories_fts MATCH ?1 AND m.bot_id = ?2
            ORDER BY bm25(memories_fts), m.rowid DESC
            LIMIT ?3
            "#,
        )?;
        let rows = stmt.query_map(params![fts_query, bot_id, limit], row_to_memory)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }
    Ok(Vec::new())
}

fn list_pinned_memories_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Vec<MemoryItemDto>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, bot_id, scope, kind, content, created_at, updated_at, pinned
        FROM memories
        WHERE bot_id = ?1 AND pinned = 1
        ORDER BY updated_at DESC, rowid DESC
        "#,
    )?;
    let rows = stmt.query_map(params![bot_id], row_to_memory)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn set_memory_pinned_sync(
    conn: &mut Connection,
    id: &str,
    pinned: bool,
) -> StoreResult<Option<MemoryItemDto>> {
    let now = Utc::now().to_rfc3339();
    let changed = conn.execute(
        "UPDATE memories SET pinned = ?1, updated_at = ?2 WHERE id = ?3",
        params![if pinned { 1 } else { 0 }, now, id],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    get_memory_sync(conn, id)
}

fn append_event_sync(
    conn: &mut Connection,
    bot_id: Option<&str>,
    kind: &EventKind,
) -> StoreResult<EventEnvelope> {
    let now = Utc::now().to_rfc3339();
    let payload_val = serde_json::to_value(kind)?;
    let kind_tag = payload_val
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let payload_json = serde_json::to_string(&payload_val)?;

    conn.execute(
        r#"
        INSERT INTO events (bot_id, kind, payload_json, created_at)
        VALUES (?1, ?2, ?3, ?4)
        "#,
        params![bot_id, kind_tag, payload_json, now],
    )?;
    let event_id = conn.last_insert_rowid();

    Ok(EventEnvelope {
        event_id,
        bot_id: bot_id.map(str::to_string),
        kind: kind.clone(),
        created_at: now,
    })
}

fn row_to_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventEnvelope> {
    let payload_json: String = row.get(2)?;
    let kind: EventKind = serde_json::from_str(&payload_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(EventEnvelope {
        event_id: row.get(0)?,
        bot_id: row.get(1)?,
        kind,
        created_at: row.get(3)?,
    })
}

fn events_since_sync(
    conn: &mut Connection,
    since_event_id: i64,
    limit: Option<usize>,
) -> StoreResult<Vec<EventEnvelope>> {
    let limit = limit.unwrap_or(1000).clamp(1, 10_000) as i64;
    let mut stmt = conn.prepare(
        r#"
        SELECT event_id, bot_id, payload_json, created_at
        FROM events
        WHERE event_id > ?1
        ORDER BY event_id ASC
        LIMIT ?2
        "#,
    )?;
    let rows = stmt.query_map(params![since_event_id, limit], row_to_event)?;
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for r in rows {
        match r {
            Ok(ev) => out.push(ev),
            // A single legacy/corrupt row must not poison the whole replay:
            // older payloads (e.g. the removed mock provider variant) can
            // fail to deserialize long after they were written. Skip them and
            // keep the rest of the history flowing — but count them, so the
            // loss is visible instead of silent.
            Err(_err) => skipped += 1,
        }
    }
    if skipped > 0 {
        tracing::warn!(
            skipped,
            since_event_id,
            "event replay skipped undecodable rows"
        );
    }
    Ok(out)
}

fn insert_approval_sync(conn: &mut Connection, approval: &ApprovalRequest) -> StoreResult<()> {
    let kind_str = enum_to_str(&approval.kind)?;
    let status_str = enum_to_str(&approval.status)?;
    let payload_json = serde_json::to_string(&approval.payload)?;

    conn.execute(
        r#"
        INSERT INTO approvals (
            id, bot_id, kind, summary, payload_json,
            status, decided_by, decided_at, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        "#,
        params![
            approval.id,
            approval.bot_id,
            kind_str,
            approval.summary,
            payload_json,
            status_str,
            approval.decided_by,
            approval.decided_at,
            approval.created_at
        ],
    )?;
    Ok(())
}

fn row_to_approval(row: &rusqlite::Row<'_>) -> rusqlite::Result<ApprovalRequest> {
    let kind_str: String = row.get(2)?;
    let payload_json: String = row.get(4)?;
    let status_str: String = row.get(5)?;

    let kind: ApprovalKind =
        serde_json::from_value(serde_json::Value::String(kind_str)).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?;
    let payload: serde_json::Value = serde_json::from_str(&payload_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let status: ApprovalStatus = serde_json::from_value(serde_json::Value::String(status_str))
        .map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?;

    Ok(ApprovalRequest {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        kind,
        summary: row.get(3)?,
        payload,
        status,
        decided_by: row.get(6)?,
        decided_at: row.get(7)?,
        created_at: row.get(8)?,
    })
}

fn get_approval_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<ApprovalRequest>> {
    conn.query_row(
        r#"
        SELECT id, bot_id, kind, summary, payload_json,
               status, decided_by, decided_at, created_at
        FROM approvals WHERE id = ?1
        "#,
        params![id],
        row_to_approval,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_approvals_sync(
    conn: &mut Connection,
    status: Option<ApprovalStatus>,
) -> StoreResult<Vec<ApprovalRequest>> {
    let mut out = Vec::new();
    match status {
        Some(st) => {
            let status_str = enum_to_str(&st)?;
            let mut stmt = conn.prepare(
                r#"
                SELECT id, bot_id, kind, summary, payload_json,
                       status, decided_by, decided_at, created_at
                FROM approvals
                WHERE status = ?1
                ORDER BY created_at DESC, rowid DESC
                "#,
            )?;
            let rows = stmt.query_map(params![status_str], row_to_approval)?;
            for r in rows {
                out.push(r?);
            }
        }
        None => {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, bot_id, kind, summary, payload_json,
                       status, decided_by, decided_at, created_at
                FROM approvals
                ORDER BY created_at DESC, rowid DESC
                "#,
            )?;
            let rows = stmt.query_map([], row_to_approval)?;
            for r in rows {
                out.push(r?);
            }
        }
    }
    Ok(out)
}

fn transition_approval_atomic_sync(
    conn: &mut Connection,
    id: &str,
    new_status: ApprovalStatus,
    decided_by: &str,
    decided_at: &str,
) -> StoreResult<Option<(ApprovalRequest, bool)>> {
    let new_status_str = enum_to_str(&new_status)?;
    let pending_str = enum_to_str(&ApprovalStatus::Pending)?;

    let tx = conn.transaction()?;
    let changes = tx.execute(
        r#"
        UPDATE approvals
        SET status = ?1, decided_by = ?2, decided_at = ?3
        WHERE id = ?4 AND status = ?5
        "#,
        params![new_status_str, decided_by, decided_at, id, pending_str],
    )?;

    let existing: Option<ApprovalRequest> = tx
        .query_row(
            r#"
            SELECT id, bot_id, kind, summary, payload_json,
                   status, decided_by, decided_at, created_at
            FROM approvals WHERE id = ?1
            "#,
            params![id],
            row_to_approval,
        )
        .optional()?;
    tx.commit()?;

    Ok(existing.map(|row| (row, changes > 0)))
}

fn begin_turn_sync(conn: &mut Connection, turn_id: &str, bot_id: &str) -> StoreResult<()> {
    conn.execute(
        r#"
        INSERT OR IGNORE INTO turns (turn_id, bot_id, status, stop_reason, started_at, ended_at)
        VALUES (?1, ?2, 'running', NULL, ?3, NULL)
        "#,
        params![turn_id, bot_id, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

fn journal_step_sync(
    conn: &mut Connection,
    turn_id: &str,
    bot_id: &str,
    step_index: i64,
    kind: &str,
    payload: &serde_json::Value,
) -> StoreResult<()> {
    let payload_json = serde_json::to_string(payload)?;
    conn.execute(
        r#"
        INSERT OR IGNORE INTO turn_journal (
            turn_id, bot_id, step_index, kind, payload_json, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        "#,
        params![
            turn_id,
            bot_id,
            step_index,
            kind,
            payload_json,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

fn row_to_journal_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<JournalEntry> {
    Ok(JournalEntry {
        turn_id: row.get(0)?,
        bot_id: row.get(1)?,
        step_index: row.get(2)?,
        kind: row.get(3)?,
        payload_json: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn journal_entries_sync(conn: &mut Connection, turn_id: &str) -> StoreResult<Vec<JournalEntry>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT turn_id, bot_id, step_index, kind, payload_json, created_at
        FROM turn_journal
        WHERE turn_id = ?1
        ORDER BY step_index ASC
        "#,
    )?;
    let rows = stmt.query_map(params![turn_id], row_to_journal_entry)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn finish_turn_sync(
    conn: &mut Connection,
    turn_id: &str,
    status: &str,
    stop_reason: Option<&str>,
) -> StoreResult<()> {
    // Every turn is registered by `begin_turn` before any step runs, so a turn that was never
    // begun has nothing to close and the no-op update is correct.
    conn.execute(
        r#"
        UPDATE turns
        SET status = ?1, stop_reason = ?2, ended_at = ?3
        WHERE turn_id = ?4
        "#,
        params![status, stop_reason, Utc::now().to_rfc3339(), turn_id],
    )?;
    Ok(())
}

fn unfinished_turns_sync(conn: &mut Connection) -> StoreResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT turn_id, bot_id FROM turns WHERE status = 'running' ORDER BY started_at ASC",
    )?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn upsert_tool_policy_sync(
    conn: &mut Connection,
    bot_id: Option<&str>,
    tool_name: &str,
    scope: &str,
    pattern: Option<&str>,
) -> StoreResult<()> {
    // A policy is identified by (tool_name, bot_id, scope); re-granting the same
    // combination refreshes the matcher instead of piling up duplicate grants.
    let existing: Option<String> = conn
        .query_row(
            r#"
            SELECT id FROM tool_policies
            WHERE tool_name = ?1
              AND bot_id IS ?2
              AND scope = ?3
            LIMIT 1
            "#,
            params![tool_name, bot_id, scope],
            |row| row.get(0),
        )
        .optional()?;

    match existing {
        Some(id) => {
            conn.execute(
                "UPDATE tool_policies SET pattern = ?1 WHERE id = ?2",
                params![pattern, id],
            )?;
        }
        None => {
            conn.execute(
                r#"
                INSERT INTO tool_policies (
                    id, bot_id, tool_name, scope, pattern, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                "#,
                params![
                    format!("pol_{}", Uuid::new_v4().simple()),
                    bot_id,
                    tool_name,
                    scope,
                    pattern,
                    Utc::now().to_rfc3339()
                ],
            )?;
        }
    }
    Ok(())
}

fn row_to_tool_policy(row: &rusqlite::Row<'_>) -> rusqlite::Result<ToolPolicy> {
    Ok(ToolPolicy {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        tool_name: row.get(2)?,
        scope: row.get(3)?,
        pattern: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn find_tool_policy_sync(
    conn: &mut Connection,
    bot_id: Option<&str>,
    tool_name: &str,
) -> StoreResult<Option<ToolPolicy>> {
    const SELECT: &str = r#"
        SELECT id, bot_id, tool_name, scope, pattern, created_at
        FROM tool_policies
        WHERE tool_name = ?1
    "#;

    // 1. Chat-scoped grant for this bot wins. The scope value is the legacy
    //    'session'; with one chat per bot it is simply bot-scoped now, and
    //    rows preserved by migration v13 keep working under it.
    if let Some(bid) = bot_id {
        let found = conn
            .query_row(
                &format!("{SELECT} AND bot_id = ?2 AND scope = 'session' ORDER BY created_at DESC LIMIT 1"),
                params![tool_name, bid],
                row_to_tool_policy,
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }

    // 2. Bot-scoped "always" grant.
    if let Some(bid) = bot_id {
        let found = conn
            .query_row(
                &format!("{SELECT} AND bot_id = ?2 AND scope = 'always' ORDER BY created_at DESC LIMIT 1"),
                params![tool_name, bid],
                row_to_tool_policy,
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }

    // 3. Global "always" grant (bot_id IS NULL).
    let found = conn
        .query_row(
            &format!(
                "{SELECT} AND bot_id IS NULL AND scope = 'always' ORDER BY created_at DESC LIMIT 1"
            ),
            params![tool_name],
            row_to_tool_policy,
        )
        .optional()?;
    Ok(found)
}

const SHELL_JOB_COLUMNS: &str = r#"
    job_id, bot_id, turn_id, command, cwd, pid, pgid, boot_id, proc_starttime,
    status, exit_code, output_path, sentinel_path, started_at, ended_at, last_seen_at
"#;

fn row_to_shell_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<ShellJobRecord> {
    let status_raw: String = row.get(9)?;
    let status = ShellJobStatus::parse(&status_raw).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            9,
            rusqlite::types::Type::Text,
            Box::new(StoreError::InvalidEnum {
                kind: "shell_job_status",
                value: status_raw,
            }),
        )
    })?;
    Ok(ShellJobRecord {
        job_id: row.get(0)?,
        bot_id: row.get(1)?,
        turn_id: row.get(2)?,
        command: row.get(3)?,
        cwd: row.get(4)?,
        pid: row.get(5)?,
        pgid: row.get(6)?,
        boot_id: row.get(7)?,
        proc_starttime: row.get(8)?,
        status,
        exit_code: row.get(10)?,
        output_path: row.get(11)?,
        sentinel_path: row.get(12)?,
        started_at: row.get(13)?,
        ended_at: row.get(14)?,
        last_seen_at: row.get(15)?,
    })
}

fn collect_shell_jobs<P: rusqlite::Params>(
    stmt: &mut rusqlite::Statement<'_>,
    params: P,
) -> StoreResult<Vec<ShellJobRecord>> {
    let rows = stmt.query_map(params, row_to_shell_job)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn insert_shell_job_sync(conn: &mut Connection, job: &ShellJobRecord) -> StoreResult<()> {
    conn.execute(
        r#"
        INSERT INTO shell_jobs (
            job_id, bot_id, turn_id, command, cwd, pid, pgid, boot_id,
            proc_starttime, status, exit_code, output_path, sentinel_path, started_at,
            ended_at, last_seen_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
        "#,
        params![
            job.job_id,
            job.bot_id,
            job.turn_id,
            job.command,
            job.cwd,
            job.pid,
            job.pgid,
            job.boot_id,
            job.proc_starttime,
            job.status.as_str(),
            job.exit_code,
            job.output_path,
            job.sentinel_path,
            job.started_at,
            job.ended_at,
            job.last_seen_at,
        ],
    )?;
    Ok(())
}

fn get_shell_job_sync(conn: &mut Connection, job_id: &str) -> StoreResult<Option<ShellJobRecord>> {
    conn.query_row(
        &format!("SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs WHERE job_id = ?1"),
        params![job_id],
        row_to_shell_job,
    )
    .optional()
    .map_err(StoreError::from)
}

/// Aggregates `usage_records`, optionally restricted to one bot.
///
/// `estimated_cost_usd` sums only rows whose price was verified (`cost_known = 1`), so
/// it is never inflated by guessed token counts. Unknown-price and estimated rows are
/// counted separately instead: their cost is absent from the sum, which makes the total
/// a documented lower bound whenever either counter is non-zero.
///
/// `cache_creation_tokens` is summed straight from the v3 column. Rows written before v3
/// carry the column's `DEFAULT 0` because the value was never recorded, so this sum is
/// also a lower bound on a migrated database.
fn usage_totals_for(conn: &Connection, bot_id: Option<&str>) -> StoreResult<UsageTotals> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            COALESCE(SUM(prompt_tokens), 0),
            COALESCE(SUM(completion_tokens), 0),
            COALESCE(SUM(cached_tokens), 0),
            COALESCE(SUM(cache_creation_tokens), 0),
            COALESCE(SUM(CASE WHEN cost_known = 1 THEN estimated_cost_usd ELSE 0.0 END), 0.0),
            COUNT(*),
            COALESCE(SUM(CASE WHEN cost_known = 0 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN usage_estimated = 1 THEN 1 ELSE 0 END), 0)
        FROM usage_records
        WHERE (?1 IS NULL OR bot_id = ?1)
        "#,
    )?;
    let totals = stmt.query_row(params![bot_id], |row| {
        let p: i64 = row.get(0)?;
        let c: i64 = row.get(1)?;
        let cached: i64 = row.get(2)?;
        let created: i64 = row.get(3)?;
        let cost: f64 = row.get(4)?;
        let records: i64 = row.get(5)?;
        let unknown: i64 = row.get(6)?;
        let estimated: i64 = row.get(7)?;
        Ok(UsageTotals {
            total_prompt_tokens: p.max(0) as u64,
            total_completion_tokens: c.max(0) as u64,
            total_cached_tokens: cached.max(0) as u64,
            total_cache_creation_tokens: created.max(0) as u64,
            estimated_cost_usd: cost,
            records: records.max(0) as u64,
            cost_unknown_records: unknown.max(0) as u64,
            estimated_records: estimated.max(0) as u64,
        })
    })?;
    Ok(totals)
}

/// Aggregates usage_records grouped by provider.
///
/// Mirrors usage_totals_for exactly - including the cost_known CASE that keeps
/// guessed prices out of the dollar sum - so the per-provider breakdown and the
/// global total are two views of the same numbers, never two different formulas.
fn usage_totals_by_provider(conn: &Connection) -> StoreResult<Vec<(String, UsageTotals)>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            provider,
            COALESCE(SUM(prompt_tokens), 0),
            COALESCE(SUM(completion_tokens), 0),
            COALESCE(SUM(cached_tokens), 0),
            COALESCE(SUM(cache_creation_tokens), 0),
            COALESCE(SUM(CASE WHEN cost_known = 1 THEN estimated_cost_usd ELSE 0.0 END), 0.0),
            COUNT(*),
            COALESCE(SUM(CASE WHEN cost_known = 0 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN usage_estimated = 1 THEN 1 ELSE 0 END), 0)
        FROM usage_records
        GROUP BY provider
        ORDER BY provider
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        let provider: String = row.get(0)?;
        let p: i64 = row.get(1)?;
        let c: i64 = row.get(2)?;
        let cached: i64 = row.get(3)?;
        let created: i64 = row.get(4)?;
        let cost: f64 = row.get(5)?;
        let records: i64 = row.get(6)?;
        let unknown: i64 = row.get(7)?;
        let estimated: i64 = row.get(8)?;
        Ok((
            provider,
            UsageTotals {
                total_prompt_tokens: p.max(0) as u64,
                total_completion_tokens: c.max(0) as u64,
                total_cached_tokens: cached.max(0) as u64,
                total_cache_creation_tokens: created.max(0) as u64,
                estimated_cost_usd: cost,
                records: records.max(0) as u64,
                cost_unknown_records: unknown.max(0) as u64,
                estimated_records: estimated.max(0) as u64,
            },
        ))
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(StoreError::from)
}

/// Counts usage rows recorded today (UTC) per provider.
///
/// created_at is stored as an RFC3339 UTC timestamp, and date('now') is UTC in
/// SQLite, so the plain date comparison is the UTC-day boundary with no
/// application-side timezone conversion to drift.
fn today_request_counts(conn: &Connection) -> StoreResult<Vec<(String, u64)>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT provider, COUNT(*)
        FROM usage_records
        WHERE date(created_at) = date('now')
        GROUP BY provider
        ORDER BY provider
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        let provider: String = row.get(0)?;
        let count: i64 = row.get(1)?;
        Ok((provider, count.max(0) as u64))
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(StoreError::from)
}

fn row_to_quota_observation(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuotaObservation> {
    let used: Option<i64> = row.get(4)?;
    let size: Option<i64> = row.get(5)?;
    let is_unlimited: i64 = row.get(7)?;
    // The SELECTs COALESCE the label, but stay defensive: a NULL or empty value
    // (a hand-written row, an older backup) reads as the legacy quota window.
    let window_label: Option<String> = row.get(10)?;
    Ok(QuotaObservation {
        bot_id: row.get(0)?,
        provider: row.get(1)?,
        source: row.get(2)?,
        window_label: match window_label {
            Some(label) if !label.trim().is_empty() => label,
            _ => default_quota_window_label(),
        },
        remaining_percentage: row.get(3)?,
        used: used.map(|v| v.max(0) as u64),
        size: size.map(|v| v.max(0) as u64),
        reset_at: row.get(6)?,
        is_unlimited: is_unlimited != 0,
        wallet_usd: row.get(11)?,
        raw_json: row.get(8)?,
        observed_at: row.get(9)?,
    })
}

fn latest_quota_observation_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Option<QuotaObservation>> {
    conn.query_row(
        r#"
        SELECT bot_id, provider, source, remaining_percentage, used, size,
               reset_at, is_unlimited, raw_json, observed_at,
               COALESCE(window_label, 'quota'), wallet_usd
        FROM usage_quota_observations
        WHERE bot_id = ?1
        ORDER BY observed_at DESC, id DESC
        LIMIT 1
        "#,
        params![bot_id],
        row_to_quota_observation,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_shell_jobs_sync(
    conn: &mut Connection,
    status: Option<ShellJobStatus>,
) -> StoreResult<Vec<ShellJobRecord>> {
    // Newest first; rowid breaks ties so jobs sharing a whole-second timestamp stay stable.
    match status {
        Some(status) => {
            let mut stmt = conn.prepare(&format!(
                "SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs WHERE status = ?1 \
                 ORDER BY started_at DESC, rowid DESC"
            ))?;
            collect_shell_jobs(&mut stmt, params![status.as_str()])
        }
        None => {
            let mut stmt = conn.prepare(&format!(
                "SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs ORDER BY started_at DESC, rowid DESC"
            ))?;
            collect_shell_jobs(&mut stmt, [])
        }
    }
}

fn list_shell_jobs_for_bot_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Vec<ShellJobRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs WHERE bot_id = ?1 \
         ORDER BY started_at DESC, rowid DESC"
    ))?;
    collect_shell_jobs(&mut stmt, params![bot_id])
}

fn finish_shell_job_sync(
    conn: &mut Connection,
    job_id: &str,
    status: ShellJobStatus,
    exit_code: Option<i32>,
) -> StoreResult<bool> {
    // Refuse to "finish" a job into a non-terminal state: that would stamp `ended_at` on a row
    // that `running_shell_jobs` still returns, which no reattach pass could interpret.
    if matches!(status, ShellJobStatus::Running) {
        return Ok(false);
    }
    // The `status = 'running'` guard makes the transition write-once: whoever observes the
    // process first wins, and a late duplicate cannot clobber a real exit code.
    let changed = conn.execute(
        r#"
        UPDATE shell_jobs
        SET status = ?1, exit_code = ?2, ended_at = ?3, last_seen_at = ?3
        WHERE job_id = ?4 AND status = 'running'
        "#,
        params![status.as_str(), exit_code, Utc::now().to_rfc3339(), job_id],
    )?;
    Ok(changed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup_bot(db: &Db) -> BotProfile {
        let bot = db
            .create_bot(CreateBotRequest {
                name: "Kumo Prime".into(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::Anthropic,
                model: "claude-sonnet-4-20250514".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are Kumo.".into(),
                is_primary: Some(true),
                enabled_plugins: Some(vec!["channel-telegram".into()]),
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();

        // Creating a bot must not create any chat row: a fresh bot
        // has empty compaction state on its own bots row.
        let state = db
            .get_bot_compaction_state(&bot.id)
            .await
            .unwrap()
            .expect("fresh bot exists");
        assert_eq!(state.bot_id, bot.id);
        assert_eq!(state.summary_markdown, None);
        assert_eq!(state.compacted_up_to_message_id, None);

        bot
    }

    #[tokio::test]
    async fn attachments_bind_to_message_and_list_with_it() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;
        let att = db
            .create_attachment(NewAttachment {
                id: Some("att-1".into()),
                filename: "rapor.pdf".into(),
                rel_path: "artifacts/uploads/att-1/rapor.pdf".into(),
                content_type: Some("application/pdf".into()),
                size_bytes: 2048,
            })
            .await
            .unwrap();
        assert!(att.message_id.is_none() && att.bot_id.is_none());
        assert_eq!(db.list_unbound_attachments().await.unwrap().len(), 1);

        let mk_user = |id: &str, text: &str| NewMessage {
            id: Some(id.into()),
            bot_id: bot.id.clone(),
            role: MessageRole::User,
            content_text: text.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            token_count: 0,
            raw_artifact_path: None,
        };
        let msg = db.append_message(mk_user("msg-1", "buna bak")).await.unwrap();
        let bound = db
            .bind_attachments(&["att-1".into()], &bot.id, &msg.id)
            .await
            .unwrap();
        assert_eq!(bound.len(), 1);
        assert_eq!(bound[0].bot_id.as_deref(), Some(bot.id.as_str()));
        assert_eq!(bound[0].message_id.as_deref(), Some(msg.id.as_str()));
        assert!(db.list_unbound_attachments().await.unwrap().is_empty());

        let listed = db.list_active_messages(&bot.id).await.unwrap();
        let found = listed.iter().find(|m| m.id == msg.id).expect("message");
        assert_eq!(found.attachments.len(), 1);
        assert_eq!(found.attachments[0].filename, "rapor.pdf");
        assert_eq!(found.attachments[0].size_bytes, 2048);

        // Already bound elsewhere, and unknown ids, both fail the bind.
        let other = db.append_message(mk_user("msg-2", "diger")).await.unwrap();
        assert!(matches!(
            db.bind_attachments(&["att-1".into()], &bot.id, &other.id).await.unwrap_err(),
            StoreError::Validation(_)
        ));
        assert!(matches!(
            db.bind_attachments(&["yok".into()], &bot.id, &other.id).await.unwrap_err(),
            StoreError::NotFound(_)
        ));

        let removed = db.delete_attachment("att-1").await.unwrap().expect("removed");
        assert_eq!(removed.id, "att-1");
        assert!(db.delete_attachment("att-1").await.unwrap().is_none());
        let listed = db.list_active_messages(&bot.id).await.unwrap();
        let found = listed.iter().find(|m| m.id == msg.id).expect("message");
        assert!(found.attachments.is_empty());
    }

    #[tokio::test]
    async fn usage_records_are_bot_isolated_and_track_unknown_and_estimated_rows() {
        let db = Db::open_in_memory().unwrap();
        let bot_a = setup_bot(&db).await;
        let bot_b = db
            .create_bot(CreateBotRequest {
                name: "Second Bot".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::Anthropic,
                model: "claude-sonnet-4-20250514".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are the second bot.".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();

        let mk = |bot_id: &str, prompt: u64, cost: f64, known: bool, estimated: bool| UsageRecord {
            bot_id: Some(bot_id.to_string()),
            provider: "Anthropic".into(),
            model: "claude-sonnet-4-6".into(),
            prompt_tokens: prompt,
            completion_tokens: 10,
            cached_tokens: 5,
            cache_creation_tokens: 2,
            estimated_cost_usd: cost,
            cost_known: known,
            usage_estimated: estimated,
            meter_source: if known { "api_priced" } else { "unpriced" }.into(),
        };

        db.record_usage(mk(&bot_a.id, 100, 0.5, true, false))
            .await
            .unwrap();
        db.record_usage(mk(&bot_a.id, 40, 0.0, false, false))
            .await
            .unwrap();
        db.record_usage(mk(&bot_a.id, 7, 0.0, false, true))
            .await
            .unwrap();
        db.record_usage(mk(&bot_b.id, 900, 2.0, true, false))
            .await
            .unwrap();

        let a = db.get_usage_totals_for_bot(&bot_a.id).await.unwrap();
        assert_eq!(a.total_prompt_tokens, 147);
        assert_eq!(a.total_completion_tokens, 30);
        assert_eq!(a.total_cached_tokens, 15);
        // Each of the three rows records 2 cache-write tokens.
        assert_eq!(a.total_cache_creation_tokens, 6);
        assert_eq!(a.records, 3);
        assert_eq!(a.cost_unknown_records, 2);
        assert_eq!(a.estimated_records, 1);
        // Unknown-price rows contribute no dollars, so only the priced row is summed.
        assert!((a.estimated_cost_usd - 0.5).abs() < 1e-9);

        let b = db.get_usage_totals_for_bot(&bot_b.id).await.unwrap();
        assert_eq!(b.total_prompt_tokens, 900);
        assert_eq!(b.total_cache_creation_tokens, 2);
        assert_eq!(b.records, 1);
        assert_eq!(b.cost_unknown_records, 0);

        let all = db.get_usage_totals().await.unwrap();
        assert_eq!(all.total_prompt_tokens, 1047);
        assert_eq!(all.total_cache_creation_tokens, 8);
        assert_eq!(all.records, 4);
        assert_eq!(all.cost_unknown_records, 2);
        assert_eq!(all.estimated_records, 1);
        assert!((all.estimated_cost_usd - 2.5).abs() < 1e-9);

        // A bot with no usage yet reports zeros rather than failing.
        let empty = db.get_usage_totals_for_bot("bot_missing").await.unwrap();
        assert_eq!(empty, UsageTotals::default());
    }

    #[tokio::test]
    async fn cache_creation_tokens_round_trip_through_bot_and_global_totals() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;
        let other_bot = db
            .create_bot(CreateBotRequest {
                name: "Other Bot".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::Anthropic,
                model: "claude-sonnet-4-20250514".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are the second bot.".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();

        let mk = |bot_id: &str, cache_write: u64| UsageRecord {
            bot_id: Some(bot_id.to_string()),
            provider: "Anthropic".into(),
            model: "claude-sonnet-4-6".into(),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            cache_creation_tokens: cache_write,
            estimated_cost_usd: 0.001,
            cost_known: true,
            usage_estimated: false,
            meter_source: "api_priced".into(),
        };

        db.record_usage(mk(&bot.id, 500)).await.unwrap();

        let bot_totals = db.get_usage_totals_for_bot(&bot.id).await.unwrap();
        assert_eq!(bot_totals.total_cache_creation_tokens, 500);
        let global = db.get_usage_totals().await.unwrap();
        assert_eq!(global.total_cache_creation_tokens, 500);

        // A second bot's writes stay isolated from the first bot's total...
        db.record_usage(mk(&other_bot.id, 40)).await.unwrap();
        assert_eq!(
            db.get_usage_totals_for_bot(&bot.id)
                .await
                .unwrap()
                .total_cache_creation_tokens,
            500
        );
        // ...but both are visible in the global aggregate.
        assert_eq!(
            db.get_usage_totals()
                .await
                .unwrap()
                .total_cache_creation_tokens,
            540
        );

        // The stored column itself must hold the value, not just the derived sum.
        let stored: i64 = db
            .call(move |conn| {
                conn.query_row(
                    "SELECT cache_creation_tokens FROM usage_records WHERE bot_id = ?1",
                    params![bot.id.clone()],
                    |r| r.get(0),
                )
                .map_err(StoreError::from)
            })
            .await
            .unwrap();
        assert_eq!(stored, 500);
    }

    #[tokio::test]
    async fn quota_observations_are_latest_per_bot_and_never_mix_into_usage_totals() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        assert!(db
            .latest_quota_observation(&bot.id)
            .await
            .unwrap()
            .is_none());

        let obs = |pct: f64, used: u64, at: &str| QuotaObservation {
            bot_id: bot.id.clone(),
            provider: "CopilotSdk".into(),
            source: "copilot".into(),
            window_label: "quota".into(),
            remaining_percentage: Some(pct),
            used: Some(used),
            size: Some(100_000),
            reset_at: Some("2027-01-01T00:00:00Z".into()),
            is_unlimited: false,
            wallet_usd: None,
            raw_json: "{}".into(),
            observed_at: at.to_string(),
        };

        db.record_quota_observation(obs(80.0, 100, "2026-12-01T00:00:00Z"))
            .await
            .unwrap();
        db.record_quota_observation(obs(62.5, 375, "2026-12-02T00:00:00Z"))
            .await
            .unwrap();

        let latest = db
            .latest_quota_observation(&bot.id)
            .await
            .unwrap()
            .expect("latest quota observation");
        assert_eq!(latest.remaining_percentage, Some(62.5));
        assert_eq!(latest.used, Some(375));
        assert_eq!(latest.size, Some(100_000));
        assert!(!latest.is_unlimited);

        // Observations are a separate table: they must not appear as token spend.
        let totals = db.get_usage_totals_for_bot(&bot.id).await.unwrap();
        assert_eq!(totals, UsageTotals::default());
        assert_eq!(db.get_usage_totals().await.unwrap().records, 0);

        // A different bot has no observation of its own.
        assert!(db
            .latest_quota_observation("bot_other")
            .await
            .unwrap()
            .is_none());

        // Unlimited entitlements carry no meaningful percentage.
        db.record_quota_observation(QuotaObservation {
            bot_id: bot.id.clone(),
            provider: "CopilotSdk".into(),
            source: "copilot".into(),
            window_label: "quota".into(),
            remaining_percentage: None,
            used: Some(1),
            size: None,
            reset_at: None,
            is_unlimited: true,
            wallet_usd: None,
            raw_json: "{}".into(),
            observed_at: "2026-12-03T00:00:00Z".into(),
        })
        .await
        .unwrap();
        let unlimited = db.latest_quota_observation(&bot.id).await.unwrap().unwrap();
        assert!(unlimited.is_unlimited);
        assert_eq!(unlimited.remaining_percentage, None);

        // Provider/global lookups share the same newest row.
        let by_provider = db
            .latest_quota_observation_for_provider("CopilotSdk")
            .await
            .unwrap()
            .unwrap();
        assert!(by_provider.is_unlimited);
        assert!(db
            .latest_quota_observation_for_provider("Anthropic")
            .await
            .unwrap()
            .is_none());
        assert!(db.latest_quota_observation_any().await.unwrap().is_some());

        // Rows written before migration v3 keep `cost_known = 1` by default.
        db.call(|conn| {
            conn.execute(
                "INSERT INTO usage_records (bot_id, provider, model, prompt_tokens, completion_tokens, cached_tokens, estimated_cost_usd, created_at)
                 VALUES ('bot_legacy', 'OpenAiCompat', 'legacy', 10, 5, 0, 0.001, '2026-01-01T00:00:00Z')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        let (legacy_flag, legacy_cache_write): (i64, i64) = db
            .call(|conn| {
                conn.query_row(
                    "SELECT cost_known, cache_creation_tokens FROM usage_records WHERE bot_id = 'bot_legacy'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(StoreError::from)
            })
            .await
            .unwrap();
        assert_eq!(legacy_flag, 1);
        // Pre-v3 rows never recorded a cache write, so the column's DEFAULT 0 applies.
        assert_eq!(legacy_cache_write, 0);
    }

    #[tokio::test]
    async fn quota_windows_and_wallet_round_trip_latest_per_window() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let obs = |provider: &str, label: &str, wallet: Option<f64>, pct: Option<f64>, at: &str| {
            QuotaObservation {
                bot_id: bot.id.clone(),
                provider: provider.to_string(),
                source: "probe".into(),
                window_label: label.to_string(),
                remaining_percentage: pct,
                used: None,
                size: None,
                reset_at: None,
                is_unlimited: false,
                wallet_usd: wallet,
                raw_json: "{}".into(),
                observed_at: at.to_string(),
            }
        };

        db.record_quota_observation(obs(
            "TokenHarbor",
            "wallet",
            Some(4.25),
            None,
            "2026-12-01T00:00:00Z",
        ))
        .await
        .unwrap();
        db.record_quota_observation(obs(
            "TokenHarbor",
            "plan",
            None,
            Some(80.0),
            "2026-12-01T01:00:00Z",
        ))
        .await
        .unwrap();
        // A newer plan observation supersedes the older one for that window only.
        db.record_quota_observation(obs(
            "TokenHarbor",
            "plan",
            None,
            Some(62.5),
            "2026-12-02T00:00:00Z",
        ))
        .await
        .unwrap();
        db.record_quota_observation(obs(
            "TokenHarbor",
            "wallet",
            Some(3.50),
            None,
            "2026-12-03T00:00:00Z",
        ))
        .await
        .unwrap();

        let windows = db
            .latest_quota_observations_for_provider("TokenHarbor")
            .await
            .unwrap();
        assert_eq!(windows.len(), 2);
        let plan = windows
            .iter()
            .find(|o| o.window_label == "plan")
            .expect("plan window");
        assert_eq!(plan.remaining_percentage, Some(62.5));
        assert_eq!(plan.wallet_usd, None);
        let wallet = windows
            .iter()
            .find(|o| o.window_label == "wallet")
            .expect("wallet window");
        assert_eq!(wallet.wallet_usd, Some(3.50));

        // The singular lookup still returns the single newest row overall.
        let newest = db
            .latest_quota_observation_for_provider("TokenHarbor")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(newest.window_label, "wallet");

        // QuotaView carries provider, window and wallet through From.
        let view = QuotaView::from(wallet);
        assert_eq!(view.provider, "TokenHarbor");
        assert_eq!(view.window_label, "wallet");
        assert_eq!(view.wallet_usd, Some(3.50));

        // A row written without the new columns (the pre-v8 shape, inserted raw)
        // reads back under the legacy quota label through the column default.
        db.call(|conn| {
            conn.execute(
                "INSERT INTO usage_quota_observations (bot_id, provider, source, remaining_percentage, used, size, reset_at, is_unlimited, raw_json, observed_at) VALUES ('bot_legacy', 'LegacyProv', 'copilot', 50.0, 5, 10, NULL, 0, '{}', '2026-12-01T00:00:00Z')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        let legacy = db
            .latest_quota_observations_for_provider("LegacyProv")
            .await
            .unwrap();
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].window_label, "quota");
        assert_eq!(legacy[0].wallet_usd, None);
    }

    #[tokio::test]
    async fn usage_totals_by_provider_and_today_request_counts() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let mk = |provider: &str,
                  prompt: u64,
                  completion: u64,
                  cache_creation: u64,
                  cost: f64,
                  cost_known: bool,
                  estimated: bool| UsageRecord {
            bot_id: Some(bot.id.clone()),
            provider: provider.to_string(),
            model: "m1".into(),
            prompt_tokens: prompt,
            completion_tokens: completion,
            cached_tokens: 0,
            cache_creation_tokens: cache_creation,
            estimated_cost_usd: cost,
            cost_known,
            usage_estimated: estimated,
            meter_source: "api_priced".into(),
        };

        db.record_usage(mk("CopilotSdk", 100, 50, 7, 0.01, true, false))
            .await
            .unwrap();
        db.record_usage(mk("CopilotSdk", 200, 60, 0, 0.0, false, true))
            .await
            .unwrap();
        db.record_usage(mk("TokenHarbor", 1000, 500, 0, 0.5, true, false))
            .await
            .unwrap();

        let today = db.get_today_request_counts().await.unwrap();
        assert_eq!(
            today
                .iter()
                .find(|(p, _)| p == "CopilotSdk")
                .map(|(_, n)| *n),
            Some(2)
        );
        assert_eq!(
            today
                .iter()
                .find(|(p, _)| p == "TokenHarbor")
                .map(|(_, n)| *n),
            Some(1)
        );

        // An old row counts toward lifetime totals but not toward today.
        db.call(|conn| {
            conn.execute(
                "INSERT INTO usage_records (bot_id, provider, model, prompt_tokens, completion_tokens, cached_tokens, estimated_cost_usd, created_at) VALUES ('bot_old', 'CopilotSdk', 'legacy', 5, 5, 0, 0.001, '2020-01-01T00:00:00Z')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        let today_after = db.get_today_request_counts().await.unwrap();
        assert_eq!(
            today_after
                .iter()
                .find(|(p, _)| p == "CopilotSdk")
                .map(|(_, n)| *n),
            Some(2)
        );

        let by_provider = db.get_usage_totals_by_provider().await.unwrap();
        let copilot = &by_provider
            .iter()
            .find(|(p, _)| p == "CopilotSdk")
            .expect("CopilotSdk totals")
            .1;
        assert_eq!(copilot.total_prompt_tokens, 305);
        assert_eq!(copilot.total_completion_tokens, 115);
        assert_eq!(copilot.total_cache_creation_tokens, 7);
        assert_eq!(copilot.records, 3);
        assert_eq!(copilot.cost_unknown_records, 1);
        assert_eq!(copilot.estimated_records, 1);
        assert!((copilot.estimated_cost_usd - 0.011).abs() < 1e-9);

        let harbor = &by_provider
            .iter()
            .find(|(p, _)| p == "TokenHarbor")
            .expect("TokenHarbor totals")
            .1;
        assert_eq!(harbor.total_prompt_tokens, 1000);
        assert_eq!(harbor.total_completion_tokens, 500);
        assert_eq!(harbor.records, 1);
        assert_eq!(harbor.cost_unknown_records, 0);
        assert!((harbor.estimated_cost_usd - 0.5).abs() < 1e-9);

        // The grouped view and the global total are the same numbers.
        let global = db.get_usage_totals().await.unwrap();
        assert_eq!(
            by_provider
                .iter()
                .map(|(_, t)| t.total_prompt_tokens)
                .sum::<u64>(),
            global.total_prompt_tokens
        );
        assert_eq!(
            by_provider.iter().map(|(_, t)| t.records).sum::<u64>(),
            global.records
        );
    }

    #[test]
    fn rail_id_for_provider_maps_debug_names_and_rail_ids() {
        assert_eq!(rail_id_for_provider("CopilotSdk"), Some("copilot_sdk"));
        assert_eq!(rail_id_for_provider("AcpExternal"), Some("acp_opencode"));
        assert_eq!(rail_id_for_provider("TokenHarbor"), Some("token_harbor"));
        // Values that already are rail ids map to themselves.
        assert_eq!(rail_id_for_provider("copilot_sdk"), Some("copilot_sdk"));
        assert_eq!(rail_id_for_provider("acp_opencode"), Some("acp_opencode"));
        assert_eq!(
            rail_id_for_provider("acp_antigravity"),
            Some("acp_antigravity")
        );
        assert_eq!(rail_id_for_provider("token_harbor"), Some("token_harbor"));
        // Everything else stays unmapped rather than guessed.
        assert_eq!(rail_id_for_provider("Anthropic"), None);
        assert_eq!(rail_id_for_provider("OpenAiCompat"), None);
        assert_eq!(rail_id_for_provider(""), None);
    }

    #[tokio::test]
    async fn wal_mode_and_foreign_keys_enabled_on_file_db() {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_store_wal_{}", Uuid::new_v4().simple()));
        let db_path = temp_dir.join("kumo.db");
        let db = Db::open(&db_path).unwrap();

        let (journal_mode, fk): (String, i64) = db
            .call(|conn| {
                let jm: String = conn.query_row("PRAGMA journal_mode;", [], |r| r.get(0))?;
                let fk: i64 = conn.query_row("PRAGMA foreign_keys;", [], |r| r.get(0))?;
                Ok((jm, fk))
            })
            .await
            .unwrap();

        assert_eq!(journal_mode.to_lowercase(), "wal");
        assert_eq!(fk, 1);

        drop(db);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn bots_and_primary_switching_crud() {
        let db = Db::open_in_memory().unwrap();
        let b1 = db
            .create_bot(CreateBotRequest {
                name: "Bot A".into(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::OpenAiCompat,
                model: "gpt-4o".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "A".into(),
                is_primary: Some(true),
                enabled_plugins: None,
                max_delegation_depth: None,
                appearance: None,
            })
            .await
            .unwrap();

        let b2 = db
            .create_bot(CreateBotRequest {
                name: "Bot B".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-1".into(),
                base_url: Some("http://localhost:11434/v1".into()),
                provider_config: None,
                system_prompt: "B".into(),
                is_primary: Some(true),
                enabled_plugins: None,
                max_delegation_depth: Some(2),
                appearance: None,
            })
            .await
            .unwrap();

        let primary = db.get_primary_bot().await.unwrap().unwrap();
        assert_eq!(primary.id, b2.id);

        let b1_after = db.get_bot(&b1.id).await.unwrap().unwrap();
        assert!(!b1_after.is_primary);

        let back = db.set_primary_bot(&b1.id).await.unwrap().unwrap();
        assert!(back.is_primary);
        assert!(!db.get_bot(&b2.id).await.unwrap().unwrap().is_primary);
        assert_eq!(db.list_bots().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn messages_compaction_pruning_and_fts5_search() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let m1 = db
            .append_message(NewMessage {
                id: None,
                bot_id: bot.id.clone(),
                role: MessageRole::User,
                content_text: "Deploy the quantum flux capacitor on server alpha-7".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 12,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        let m2 = db
            .append_message(NewMessage {
                id: None,
                bot_id: bot.id.clone(),
                role: MessageRole::Tool,
                content_text: "Huge build log containing secret_marker_991 and diagnostics".into(),
                tool_calls: vec![],
                tool_call_id: Some("call_1".into()),
                token_count: 1500,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        let m3 = db
            .append_message(NewMessage {
                id: None,
                bot_id: bot.id.clone(),
                role: MessageRole::Assistant,
                content_text: "All tests passed cleanly.".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 8,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        // Prune m2: is_pruned must become true while raw content_text & FTS5 remain intact!
        assert!(db
            .mark_message_pruned(&m2.id, Some("artifacts/m2.txt"))
            .await
            .unwrap());
        let m2_pruned = db.get_message(&m2.id).await.unwrap().unwrap();
        assert!(m2_pruned.is_pruned);
        assert_eq!(
            m2_pruned.raw_artifact_path.as_deref(),
            Some("artifacts/m2.txt")
        );
        assert!(m2_pruned.content_text.contains("secret_marker_991"));

        // FTS5 search finds pruned message raw content & punctuation queries safely
        let hits = db.search_messages(&bot.id, "alpha-7", 10).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, m1.id);

        let pruned_hits = db
            .search_messages(&bot.id, "secret_marker_991", 10)
            .await
            .unwrap();
        assert_eq!(pruned_hits.len(), 1);
        assert_eq!(pruned_hits[0].id, m2.id);

        // Compaction moves active window forward without deleting raw messages
        db.update_bot_compaction(&bot.id, Some("## Summary\nDeployed alpha-7."), Some(&m2.id))
            .await
            .unwrap();
        let active = db.list_active_messages(&bot.id).await.unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, m3.id);
        assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 3);
    }

    /// A natural-language question rarely satisfies every FTS term at once. The AND pass
    /// finds nothing, so search must fall back to OR or recall degrades to "most recent".
    #[tokio::test]
    async fn message_search_falls_back_to_or_when_no_term_matches_all() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        db.append_message(NewMessage {
            id: None,
            bot_id: bot.id.clone(),
            role: MessageRole::User,
            content_text: "The deployment pipeline failed on the staging cluster".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 12,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

        // No single message contains every one of these words.
        let hits = db
            .search_messages(&bot.id, "how did the deployment fail yesterday", 10)
            .await
            .unwrap();
        assert_eq!(
            hits.len(),
            1,
            "OR fallback should surface the partial match"
        );
        assert!(hits[0].content_text.contains("deployment"));

        // A query that matches nothing at all must still return empty, not everything.
        let none = db
            .search_messages(&bot.id, "zzzznope qqqqnothere", 10)
            .await
            .unwrap();
        assert!(none.is_empty());
    }

    #[tokio::test]
    async fn memories_crud_and_fts5_after_update() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let mem = db
            .add_memory(NewMemory {
                id: None,
                bot_id: bot.id.clone(),
                scope: "global".into(),
                kind: "preference".into(),
                content: "User prefers Rust and Windows PowerShell 5.1".into(),
            })
            .await
            .unwrap();

        let found = db.search_memories(&bot.id, "PowerShell", 10).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, mem.id);

        db.update_memory(&mem.id, "User prefers TypeScript and Vite")
            .await
            .unwrap();
        assert!(db
            .search_memories(&bot.id, "PowerShell", 10)
            .await
            .unwrap()
            .is_empty());
        let updated_hits = db.search_memories(&bot.id, "Vite", 10).await.unwrap();
        assert_eq!(updated_hits.len(), 1);

        assert!(db.delete_memory(&mem.id).await.unwrap());
        assert!(db
            .search_memories(&bot.id, "Vite", 10)
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn plugin_kv_and_events_cursor_sync() {
        let db = Db::open_in_memory().unwrap();
        db.kv_set("channel-telegram", "offset", &serde_json::json!(12345))
            .await
            .unwrap();
        assert_eq!(
            db.kv_get("channel-telegram", "offset").await.unwrap(),
            Some(serde_json::json!(12345))
        );
        assert_eq!(db.kv_list("channel-telegram").await.unwrap().len(), 1);
        assert!(db.kv_delete("channel-telegram", "offset").await.unwrap());
        assert_eq!(db.kv_get("channel-telegram", "offset").await.unwrap(), None);

        let e1 = db
            .append_event(
                Some("bot_1"),
                &EventKind::TextDelta {
                    turn_id: "t1".into(),
                    delta: "Hello".into(),
                },
            )
            .await
            .unwrap();
        let e2 = db
            .append_event(
                Some("bot_1"),
                &EventKind::TextDelta {
                    turn_id: "t1".into(),
                    delta: " world".into(),
                },
            )
            .await
            .unwrap();

        assert_eq!(e1.event_id, 1);
        assert_eq!(e2.event_id, 2);
        assert_eq!(e1.bot_id.as_deref(), Some("bot_1"));
        assert_eq!(e2.bot_id.as_deref(), Some("bot_1"));

        let since_1 = db.events_since(1, None).await.unwrap();
        assert_eq!(since_1.len(), 1);
        assert_eq!(since_1[0].event_id, 2);
        assert_eq!(db.latest_event_id().await.unwrap(), 2);
    }

    #[tokio::test]
    async fn update_bot_switches_provider_and_clears_stale_fields() {
        let db = Db::open_in_memory().unwrap();
        let created = db
            .create_bot(CreateBotRequest {
                name: "Switcher".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::TokenHarbor,
                model: "deepseek-v4.1-flash:free".into(),
                base_url: Some("https://tokenharbor.ai/v1".into()),
                provider_config: Some(ProviderConfig {
                    wire_protocol: Some(kumo_proto::WireProtocol::OpenAi),
                    ..Default::default()
                }),
                system_prompt: "Switch cleanly.".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(1),
                appearance: None,
            })
            .await
            .unwrap();

        assert_eq!(
            created.base_url.as_deref(),
            Some("https://tokenharbor.ai/v1")
        );
        assert!(created.provider_config.is_some());

        // Switching provider without explicit base_url / provider_config clears stale values.
        let switched_anthropic = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    name: None,
                    role: None,
                    provider: Some(ProviderKind::Anthropic),
                    model: Some("claude-sonnet-4-20250514".into()),
                    base_url: None,
                    provider_config: None,
                    system_prompt: None,
                    is_primary: None,
                    enabled_plugins: None,
                    max_delegation_depth: None,
                    appearance: None,
                },
            )
            .await
            .unwrap()
            .unwrap();

        assert_eq!(switched_anthropic.provider, ProviderKind::Anthropic);
        assert_eq!(switched_anthropic.base_url, None);
        assert_eq!(switched_anthropic.provider_config, None);

        // Switching to ACP with explicit provider_config and blank base_url stores clean ACP state.
        let switched_acp = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    name: None,
                    role: None,
                    provider: Some(ProviderKind::AcpExternal),
                    model: Some("auto".into()),
                    base_url: Some("   ".into()),
                    provider_config: Some(ProviderConfig {
                        acp_preset: Some(kumo_proto::AcpPreset::OpenCode),
                        ..Default::default()
                    }),
                    system_prompt: None,
                    is_primary: None,
                    enabled_plugins: None,
                    max_delegation_depth: None,
                    appearance: None,
                },
            )
            .await
            .unwrap()
            .unwrap();

        assert_eq!(switched_acp.provider, ProviderKind::AcpExternal);
        assert_eq!(switched_acp.base_url, None);
        assert_eq!(
            switched_acp
                .provider_config
                .as_ref()
                .and_then(|c| c.acp_preset),
            Some(kumo_proto::AcpPreset::OpenCode)
        );
    }

    fn tool_call(id: &str, name: &str) -> ToolCallDto {
        ToolCallDto {
            id: id.to_string(),
            name: name.to_string(),
            arguments: serde_json::json!({ "path": "src/main.rs" }),
        }
    }

    fn assistant_turn_msg(bot_id: &str, tool_calls: Vec<ToolCallDto>) -> NewMessage {
        NewMessage {
            id: None,
            bot_id: bot_id.to_string(),
            role: MessageRole::Assistant,
            content_text: "Let me check those files.".into(),
            tool_calls,
            tool_call_id: None,
            token_count: 20,
            raw_artifact_path: None,
        }
    }

    fn tool_result_msg(bot_id: &str, call_id: &str, text: &str) -> NewMessage {
        NewMessage {
            id: None,
            bot_id: bot_id.to_string(),
            role: MessageRole::Tool,
            content_text: text.to_string(),
            tool_calls: vec![],
            tool_call_id: Some(call_id.to_string()),
            token_count: 5,
            raw_artifact_path: None,
        }
    }

    #[tokio::test]
    async fn append_assistant_tool_turn_writes_all_rows_in_one_transaction() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let (assistant, tools) = db
            .append_assistant_tool_turn(
                assistant_turn_msg(
                    &bot.id,
                    vec![
                        tool_call("call_a", "read_file"),
                        tool_call("call_b", "list_dir"),
                    ],
                ),
                vec![
                    tool_result_msg(&bot.id, "call_a", "fn main() {}"),
                    tool_result_msg(&bot.id, "call_b", "src/main.rs"),
                ],
            )
            .await
            .unwrap();

        assert_eq!(assistant.role, MessageRole::Assistant);
        assert_eq!(assistant.tool_calls.len(), 2);
        assert_eq!(assistant.tool_call_id, None);
        assert_eq!(tools.len(), 2);
        assert!(tools.iter().all(|t| t.role == MessageRole::Tool));

        let active = db.list_active_messages(&bot.id).await.unwrap();
        assert_eq!(active.len(), 3);
        assert_eq!(active[0].id, assistant.id);
        assert_eq!(active[0].role, MessageRole::Assistant);
        assert_eq!(active[1].id, tools[0].id);
        assert_eq!(active[1].role, MessageRole::Tool);
        assert_eq!(active[1].tool_call_id.as_deref(), Some("call_a"));
        assert_eq!(active[2].id, tools[1].id);
        assert_eq!(active[2].role, MessageRole::Tool);
        assert_eq!(active[2].tool_call_id.as_deref(), Some("call_b"));

        // Every declared call id has exactly one matching tool row.
        let declared: Vec<&str> = active[0].tool_calls.iter().map(|c| c.id.as_str()).collect();
        for call_id in declared {
            assert_eq!(
                active
                    .iter()
                    .filter(|m| m.tool_call_id.as_deref() == Some(call_id))
                    .count(),
                1
            );
        }
    }

    #[tokio::test]
    async fn append_assistant_tool_turn_without_tool_calls_matches_append_message() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let (assistant, tools) = db
            .append_assistant_tool_turn(
                NewMessage {
                    content_text: "Done.".into(),
                    ..assistant_turn_msg(&bot.id, vec![])
                },
                vec![],
            )
            .await
            .unwrap();

        assert_eq!(assistant.content_text, "Done.");
        assert!(tools.is_empty());
        assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn append_assistant_tool_turn_rejects_unknown_tool_call_id_and_writes_nothing() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let err = db
            .append_assistant_tool_turn(
                assistant_turn_msg(&bot.id, vec![tool_call("call_a", "read_file")]),
                vec![tool_result_msg(&bot.id, "call_zzz", "nope")],
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

        assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 0);
        assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 0);

        // A stray extra result is rejected too, even when the declared calls are all covered.
        let err = db
            .append_assistant_tool_turn(
                assistant_turn_msg(&bot.id, vec![tool_call("call_a", "read_file")]),
                vec![
                    tool_result_msg(&bot.id, "call_a", "ok"),
                    tool_result_msg(&bot.id, "call_extra", "surprise"),
                ],
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");
        assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn append_assistant_tool_turn_rejects_fewer_results_than_calls() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let err = db
            .append_assistant_tool_turn(
                assistant_turn_msg(
                    &bot.id,
                    vec![
                        tool_call("call_a", "read_file"),
                        tool_call("call_b", "list_dir"),
                    ],
                ),
                vec![tool_result_msg(&bot.id, "call_a", "only one")],
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");
        assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn journal_round_trip_and_turn_completion() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        db.begin_turn("turn_1", &bot.id).await.unwrap();
        for (idx, kind) in ["turn_start", "model_request", "tool_call_pending"]
            .iter()
            .enumerate()
        {
            db.journal_step(
                "turn_1",
                &bot.id,
                idx as i64,
                kind,
                &serde_json::json!({ "step": idx }),
            )
            .await
            .unwrap();
        }

        // In-flight turn shows up as unfinished before it is closed out.
        let open = db.unfinished_turns().await.unwrap();
        assert_eq!(open, vec![("turn_1".to_string(), bot.id.clone())]);

        db.finish_turn("turn_1", "completed", Some("end_turn"))
            .await
            .unwrap();

        let entries = db.journal_entries("turn_1").await.unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries.iter().map(|e| e.step_index).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        assert_eq!(entries[0].bot_id, bot.id);
        assert_eq!(entries[0].kind, "turn_start");
        assert_eq!(entries[2].kind, "tool_call_pending");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&entries[2].payload_json).unwrap(),
            serde_json::json!({ "step": 2 })
        );
        assert!(db.unfinished_turns().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn journal_step_is_idempotent_on_step_index() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        db.begin_turn("turn_dup", &bot.id).await.unwrap();
        db.begin_turn("turn_dup", &bot.id).await.unwrap();
        for _ in 0..2 {
            db.journal_step(
                "turn_dup",
                &bot.id,
                0,
                "model_request",
                &serde_json::json!({ "attempt": 1 }),
            )
            .await
            .unwrap();
        }

        let entries = db.journal_entries("turn_dup").await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].step_index, 0);
        assert_eq!(db.unfinished_turns().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn unfinished_turns_surfaces_unclosed_turn() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        db.begin_turn("turn_open", &bot.id).await.unwrap();
        db.begin_turn("turn_done", &bot.id).await.unwrap();
        db.finish_turn("turn_done", "cancelled", Some("user"))
            .await
            .unwrap();

        let open = db.unfinished_turns().await.unwrap();
        assert_eq!(open, vec![("turn_open".to_string(), bot.id.clone())]);
    }

    /// A turn that was in flight when the process died can never resume, so boot must close
    /// it rather than leave `/api/health` reporting a phantom turn forever.
    #[tokio::test]
    async fn boot_reconciliation_closes_turns_interrupted_by_a_restart() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        db.begin_turn("turn_killed", &bot.id).await.unwrap();
        db.begin_turn("turn_finished", &bot.id).await.unwrap();
        db.finish_turn("turn_finished", "completed", None)
            .await
            .unwrap();

        let closed = db.reconcile_interrupted_turns().await.unwrap();
        assert_eq!(closed, 1, "only the running turn should be closed");
        assert!(
            db.unfinished_turns().await.unwrap().is_empty(),
            "no turn may stay running after reconciliation"
        );
        assert_eq!(
            db.get_turn_status("turn_killed").await.unwrap().as_deref(),
            Some("failed")
        );
        assert_eq!(
            db.get_turn_status("turn_finished")
                .await
                .unwrap()
                .as_deref(),
            Some("completed"),
            "a finished turn must not be rewritten"
        );

        // Idempotent: a second boot has nothing left to close.
        assert_eq!(db.reconcile_interrupted_turns().await.unwrap(), 0);
    }

    #[tokio::test]
    async fn prune_journal_before_removes_old_steps_only() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        db.begin_turn("turn_old", &bot.id).await.unwrap();
        db.journal_step("turn_old", &bot.id, 0, "turn_start", &serde_json::json!({}))
            .await
            .unwrap();
        db.begin_turn("turn_new", &bot.id).await.unwrap();
        db.journal_step("turn_new", &bot.id, 0, "turn_start", &serde_json::json!({}))
            .await
            .unwrap();

        // Pin timestamps so the boundary is deterministic regardless of clock resolution.
        db.with_conn_sync(|conn| {
            conn.execute(
                "UPDATE turn_journal SET created_at = '2020-01-01T00:00:00Z' WHERE turn_id = 'turn_old'",
                [],
            )?;
            conn.execute(
                "UPDATE turn_journal SET created_at = '2026-06-01T00:00:00Z' WHERE turn_id = 'turn_new'",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        assert_eq!(
            db.prune_journal_before("2026-01-01T00:00:00Z")
                .await
                .unwrap(),
            1
        );
        assert!(db.journal_entries("turn_old").await.unwrap().is_empty());
        assert_eq!(db.journal_entries("turn_new").await.unwrap().len(), 1);
        assert_eq!(
            db.prune_journal_before("2026-01-01T00:00:00Z")
                .await
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn tool_policy_lookup_precedence_chat_then_bot_then_global() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        assert_eq!(
            db.find_tool_policy(Some(&bot.id), "shell").await.unwrap(),
            None
        );

        db.upsert_tool_policy(None, "shell", "always", None)
            .await
            .unwrap();
        let global = db
            .find_tool_policy(Some(&bot.id), "shell")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(global.scope, "always");
        assert_eq!(global.bot_id, None);

        db.upsert_tool_policy(Some(&bot.id), "shell", "always", Some("cargo "))
            .await
            .unwrap();
        let bot_scoped = db
            .find_tool_policy(Some(&bot.id), "shell")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(bot_scoped.bot_id.as_deref(), Some(bot.id.as_str()));
        assert_eq!(bot_scoped.pattern.as_deref(), Some("cargo "));

        // A different bot still falls through to the global grant.
        let other = db
            .find_tool_policy(Some("bot_other"), "shell")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(other.bot_id, None);

        // Legacy chat scope (rows preserved by migration v13 keep the
        // 'session' scope value) wins over the bot-scoped always grant.
        db.upsert_tool_policy(Some(&bot.id), "shell", "session", None)
            .await
            .unwrap();
        let chat_scoped = db
            .find_tool_policy(Some(&bot.id), "shell")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(chat_scoped.scope, "session");
        assert_eq!(chat_scoped.bot_id.as_deref(), Some(bot.id.as_str()));

        // Re-granting the same identity updates in place instead of duplicating.
        db.upsert_tool_policy(Some(&bot.id), "git_tool", "always", Some("cargo "))
            .await
            .unwrap();
        let first = db
            .find_tool_policy(Some(&bot.id), "git_tool")
            .await
            .unwrap()
            .unwrap();
        db.upsert_tool_policy(Some(&bot.id), "git_tool", "always", Some("git "))
            .await
            .unwrap();
        let refreshed = db
            .find_tool_policy(Some(&bot.id), "git_tool")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(refreshed.id, first.id);
        assert_eq!(refreshed.pattern.as_deref(), Some("git "));
        let _ = bot_scoped;

        assert_eq!(db.clear_tool_policies(Some("shell")).await.unwrap(), 3);
        assert_eq!(db.clear_tool_policies(Some("git_tool")).await.unwrap(), 1);
        assert_eq!(
            db.find_tool_policy(Some(&bot.id), "shell").await.unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn usage_records_persist_cache_creation_tokens() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        db.record_usage(UsageRecord {
            bot_id: Some(bot.id.clone()),
            provider: "Anthropic".into(),
            model: "claude-sonnet-4".into(),
            prompt_tokens: 100,
            completion_tokens: 50,
            cached_tokens: 30,
            cache_creation_tokens: 70,
            estimated_cost_usd: 0.25,
            cost_known: true,
            usage_estimated: false,
            meter_source: "api_priced".into(),
        })
        .await
        .unwrap();

        let totals = db.get_usage_totals().await.unwrap();
        assert_eq!(totals.total_prompt_tokens, 100);
        assert_eq!(totals.total_completion_tokens, 50);
        assert_eq!(totals.total_cached_tokens, 30);
        assert_eq!(totals.total_cache_creation_tokens, 70);
        assert!((totals.estimated_cost_usd - 0.25).abs() < f64::EPSILON);
    }

    // -------------------------------------------------------------------------
    // Background shell jobs
    // -------------------------------------------------------------------------

    fn sample_shell_job(job_id: &str, bot_id: &str, status: ShellJobStatus) -> ShellJobRecord {
        ShellJobRecord {
            job_id: job_id.into(),
            bot_id: Some(bot_id.into()),
            turn_id: Some(format!("turn_{job_id}")),
            command: "cargo build --release".into(),
            cwd: "/srv/work".into(),
            pid: Some(4242),
            pgid: Some(4242),
            boot_id: Some("11111111-2222-3333-4444-555555555555".into()),
            proc_starttime: Some(987_654_321),
            status,
            exit_code: None,
            output_path: format!("/tmp/kumo/{job_id}.log"),
            sentinel_path: format!("/tmp/kumo/{job_id}.log.exit"),
            started_at: "2026-12-01T00:00:00Z".into(),
            ended_at: None,
            last_seen_at: Some("2026-12-01T00:00:05Z".into()),
        }
    }

    #[tokio::test]
    async fn shell_job_insert_and_get_round_trip_every_field() {
        let db = Db::open_in_memory().unwrap();
        let job = sample_shell_job("job_rt", "bot_rt", ShellJobStatus::Running);

        db.insert_shell_job(job.clone()).await.unwrap();
        let loaded = db.get_shell_job("job_rt").await.unwrap().unwrap();
        assert_eq!(loaded, job);

        assert_eq!(db.get_shell_job("job_missing").await.unwrap(), None);

        // job_id is the identity of a live process: a second row for the same id would make
        // "which PID do I signal?" ambiguous, so the insert must fail loudly.
        assert!(matches!(
            db.insert_shell_job(job).await.unwrap_err(),
            StoreError::Sqlite(_)
        ));
    }

    #[tokio::test]
    async fn shell_jobs_list_filters_by_status() {
        let db = Db::open_in_memory().unwrap();
        db.insert_shell_job(sample_shell_job(
            "job_running",
            "bot_a",
            ShellJobStatus::Running,
        ))
        .await
        .unwrap();
        db.insert_shell_job(sample_shell_job(
            "job_exited",
            "bot_a",
            ShellJobStatus::Exited,
        ))
        .await
        .unwrap();
        db.insert_shell_job(sample_shell_job(
            "job_killed",
            "bot_a",
            ShellJobStatus::Killed,
        ))
        .await
        .unwrap();

        let running = db
            .list_shell_jobs(Some(ShellJobStatus::Running))
            .await
            .unwrap();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].job_id, "job_running");

        let killed = db
            .list_shell_jobs(Some(ShellJobStatus::Killed))
            .await
            .unwrap();
        assert_eq!(killed.len(), 1);
        assert_eq!(killed[0].job_id, "job_killed");

        assert!(db
            .list_shell_jobs(Some(ShellJobStatus::Lost))
            .await
            .unwrap()
            .is_empty());
        assert_eq!(db.list_shell_jobs(None).await.unwrap().len(), 3);
    }

    /// The `status = 'running'` guard makes completion write-once: whoever sees the process
    /// exit first records the truth, and a later duplicate cannot fabricate a different code.
    #[tokio::test]
    async fn finish_shell_job_transitions_once_and_keeps_the_first_exit_code() {
        let db = Db::open_in_memory().unwrap();
        db.insert_shell_job(sample_shell_job(
            "job_fin",
            "bot_fin",
            ShellJobStatus::Running,
        ))
        .await
        .unwrap();

        assert!(
            db.finish_shell_job("job_fin", ShellJobStatus::Exited, Some(0))
                .await
                .unwrap(),
            "first completion must win"
        );
        let done = db.get_shell_job("job_fin").await.unwrap().unwrap();
        assert_eq!(done.status, ShellJobStatus::Exited);
        assert_eq!(done.exit_code, Some(0));
        assert!(
            done.ended_at.is_some(),
            "terminal jobs must record ended_at"
        );

        assert!(
            !db.finish_shell_job("job_fin", ShellJobStatus::Killed, Some(137))
                .await
                .unwrap(),
            "a second completion must be a no-op"
        );
        let again = db.get_shell_job("job_fin").await.unwrap().unwrap();
        assert_eq!(again.status, ShellJobStatus::Exited);
        assert_eq!(
            again.exit_code,
            Some(0),
            "exit code must not be overwritten"
        );
        assert_eq!(again.ended_at, done.ended_at);

        assert!(!db
            .finish_shell_job("job_unknown", ShellJobStatus::Exited, Some(0))
            .await
            .unwrap());

        // "Finishing" into a non-terminal state would stamp `ended_at` on a row that
        // `running_shell_jobs` still returns, so it must be rejected outright.
        db.insert_shell_job(sample_shell_job(
            "job_open",
            "bot_fin",
            ShellJobStatus::Running,
        ))
        .await
        .unwrap();
        assert!(!db
            .finish_shell_job("job_open", ShellJobStatus::Running, None)
            .await
            .unwrap());
        let still_open = db.get_shell_job("job_open").await.unwrap().unwrap();
        assert_eq!(still_open.status, ShellJobStatus::Running);
        assert_eq!(still_open.ended_at, None);
    }

    #[tokio::test]
    async fn running_shell_jobs_excludes_already_terminal_jobs() {
        let db = Db::open_in_memory().unwrap();
        db.insert_shell_job(sample_shell_job(
            "job_live",
            "bot_x",
            ShellJobStatus::Running,
        ))
        .await
        .unwrap();
        db.insert_shell_job(sample_shell_job(
            "job_done",
            "bot_x",
            ShellJobStatus::Exited,
        ))
        .await
        .unwrap();

        let running = db.running_shell_jobs().await.unwrap();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].job_id, "job_live");

        db.touch_shell_job("job_live").await.unwrap();
        let touched = db.get_shell_job("job_live").await.unwrap().unwrap();
        assert_ne!(
            touched.last_seen_at.as_deref(),
            Some("2026-12-01T00:00:05Z"),
            "touch must bump last_seen_at"
        );

        db.touch_shell_job("job_done").await.unwrap();
        let done = db.get_shell_job("job_done").await.unwrap().unwrap();
        assert_eq!(
            done.last_seen_at.as_deref(),
            Some("2026-12-01T00:00:05Z"),
            "a terminal job's last_seen_at is history, not liveness"
        );
    }

    #[tokio::test]
    async fn prune_shell_jobs_before_keeps_running_jobs_and_recent_terminals() {
        let db = Db::open_in_memory().unwrap();

        let mut old_exited = sample_shell_job("job_old_exited", "bot_p", ShellJobStatus::Exited);
        old_exited.started_at = "2020-01-01T00:00:00Z".into();
        let mut old_killed = sample_shell_job("job_old_killed", "bot_p", ShellJobStatus::Killed);
        old_killed.started_at = "2020-02-01T00:00:00Z".into();
        old_killed.ended_at = Some("2020-02-01T00:05:00Z".into());
        let mut old_running = sample_shell_job("job_old_running", "bot_p", ShellJobStatus::Running);
        old_running.started_at = "2020-01-01T00:00:00Z".into();
        let mut new_exited = sample_shell_job("job_new_exited", "bot_p", ShellJobStatus::Exited);
        new_exited.started_at = "2026-06-01T00:00:00Z".into();
        // Retention follows completion, so a job that ran for years but just ended is kept:
        // its output is still the fresh thing the operator would want to inspect.
        let mut long_lived = sample_shell_job("job_long_lived", "bot_p", ShellJobStatus::Exited);
        long_lived.started_at = "2020-01-01T00:00:00Z".into();
        long_lived.ended_at = Some("2026-06-01T00:00:00Z".into());

        for job in [old_exited, old_killed, old_running, new_exited, long_lived] {
            db.insert_shell_job(job).await.unwrap();
        }

        assert_eq!(
            db.prune_shell_jobs_before("2026-01-01T00:00:00Z")
                .await
                .unwrap(),
            2,
            "only the two old terminal rows are prunable"
        );
        assert!(db.get_shell_job("job_old_exited").await.unwrap().is_none());
        assert!(db.get_shell_job("job_old_killed").await.unwrap().is_none());
        assert!(
            db.get_shell_job("job_old_running").await.unwrap().is_some(),
            "a running job may still own a live process and must survive any cutoff"
        );
        assert!(db.get_shell_job("job_new_exited").await.unwrap().is_some());
        assert!(db.get_shell_job("job_long_lived").await.unwrap().is_some());

        assert_eq!(
            db.prune_shell_jobs_before("2026-01-01T00:00:00Z")
                .await
                .unwrap(),
            0,
            "pruning is idempotent"
        );
    }

    #[tokio::test]
    async fn list_shell_jobs_for_bot_is_scoped_and_newest_first() {
        let db = Db::open_in_memory().unwrap();

        let mut a_old = sample_shell_job("job_a_old", "bot_a", ShellJobStatus::Exited);
        a_old.started_at = "2026-01-01T00:00:00Z".into();
        let mut a_new = sample_shell_job("job_a_new", "bot_a", ShellJobStatus::Running);
        a_new.started_at = "2026-05-01T00:00:00Z".into();
        let mut b = sample_shell_job("job_b", "bot_b", ShellJobStatus::Running);
        b.started_at = "2026-03-01T00:00:00Z".into();

        for job in [a_old, a_new, b] {
            db.insert_shell_job(job).await.unwrap();
        }

        let for_a = db.list_shell_jobs_for_bot("bot_a").await.unwrap();
        assert_eq!(
            for_a.iter().map(|j| j.job_id.as_str()).collect::<Vec<_>>(),
            vec!["job_a_new", "job_a_old"]
        );
        assert!(for_a.iter().all(|j| j.bot_id.as_deref() == Some("bot_a")));

        let for_missing = db.list_shell_jobs_for_bot("bot_missing").await.unwrap();
        assert!(for_missing.is_empty());
    }

    /// A shipped v3 install must pick up the `shell_jobs` table on the next daemon start
    /// without disturbing existing rows.
    #[tokio::test]
    async fn migration_v4_applies_on_top_of_an_existing_v3_database() {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_store_v4_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let db_path = temp_dir.join("kumo.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            super::schema::configure_pragmas(&conn, false).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .unwrap();
            for migration in super::schema::MIGRATIONS.iter().filter(|m| m.version <= 3) {
                conn.execute_batch(migration.sql).unwrap();
                conn.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    params![migration.version, migration.name, Utc::now().to_rfc3339()],
                )
                .unwrap();
            }
        }

        let db = Db::open(&db_path).unwrap();
        let (version, has_shell_jobs): (i64, i64) = db
            .with_conn_sync(|conn| {
                let version: i64 =
                    conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))?;
                let has_shell_jobs: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'shell_jobs'",
                    [],
                    |r| r.get(0),
                )?;
                Ok((version, has_shell_jobs))
            })
            .unwrap();
        assert_eq!(version, super::schema::MIGRATIONS.last().unwrap().version);
        assert_eq!(has_shell_jobs, 1);

        let job = sample_shell_job("job_v4", "bot_v4", ShellJobStatus::Running);
        db.insert_shell_job(job.clone()).await.unwrap();
        assert_eq!(db.get_shell_job("job_v4").await.unwrap(), Some(job));

        drop(db);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn migration_v3_upgrades_an_existing_v2_database() {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_store_v3_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let db_path = temp_dir.join("kumo.db");

        // Build a database that looks like a shipped v2 install: migrations 1 and 2 only.
        {
            let conn = Connection::open(&db_path).unwrap();
            super::schema::configure_pragmas(&conn, false).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .unwrap();
            for migration in super::schema::MIGRATIONS.iter().filter(|m| m.version <= 2) {
                conn.execute_batch(migration.sql).unwrap();
                conn.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    params![migration.version, migration.name, Utc::now().to_rfc3339()],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO usage_records (provider, model, prompt_tokens, created_at)
                 VALUES ('Anthropic', 'claude-sonnet-4', 42, '2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
        }

        // Opening runs v3 (and every later migration) over the pre-existing data.
        let db = Db::open(&db_path).unwrap();
        let (version, rows): (i64, i64) = db
            .with_conn_sync(|conn| {
                let version: i64 =
                    conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                        r.get(0)
                    })?;
                let rows: i64 =
                    conn.query_row("SELECT COUNT(*) FROM turn_journal", [], |r| r.get(0))?;
                Ok((version, rows))
            })
            .unwrap();
        assert_eq!(version, super::schema::MIGRATIONS.last().unwrap().version);
        assert_eq!(rows, 0);

        // Migration v13 wipes usage_records, so the pre-existing v2 row does
        // not survive the full upgrade; totals restart from zero.
        let totals = db.get_usage_totals().await.unwrap();
        assert_eq!(totals.total_prompt_tokens, 0);
        assert_eq!(totals.total_cache_creation_tokens, 0);

        drop(db);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn bot_appearance_defaults_to_empty_and_round_trips() {
        let db = Db::open_in_memory().unwrap();
        let created = db
            .create_bot(CreateBotRequest {
                name: "Looker".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "hi".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(1),
                appearance: None,
            })
            .await
            .unwrap();
        assert_eq!(created.appearance, BotAppearance::default());

        let updated = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    appearance: Some(BotAppearance {
                        body_id: "cloud".into(),
                        hue: Some(145),
                        custom_color: None,
                        mood: Some("happy".into()),
                        image_data_url: None,
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.appearance.body_id, "cloud");
        assert_eq!(updated.appearance.hue, Some(145));
        assert_eq!(updated.appearance.mood.as_deref(), Some("happy"));

        let fetched = db.get_bot(&created.id).await.unwrap().unwrap();
        assert_eq!(fetched.appearance, updated.appearance);
    }

    #[tokio::test]
    async fn bot_appearance_rejects_unknown_body_hue_mood_and_oversized_image() {
        let db = Db::open_in_memory().unwrap();
        let created = db
            .create_bot(CreateBotRequest {
                name: "Guard".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "hi".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(1),
                appearance: None,
            })
            .await
            .unwrap();

        let err = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    appearance: Some(BotAppearance {
                        body_id: "not-a-body".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

        let err = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    appearance: Some(BotAppearance {
                        body_id: "cloud".into(),
                        hue: Some(7),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

        let err = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    appearance: Some(BotAppearance {
                        body_id: "cloud".into(),
                        mood: Some("angry".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

        let huge = format!(
            "data:image/png;base64,{}",
            "A".repeat(APPEARANCE_IMAGE_MAX_CHARS)
        );
        let err = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    appearance: Some(BotAppearance {
                        body_id: "cloud".into(),
                        image_data_url: Some(huge),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

        let ok = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    appearance: Some(BotAppearance {
                        body_id: "rocket".into(),
                        hue: Some(15),
                        custom_color: Some("#A1B2C3".into()),
                        mood: Some("neutral".into()),
                        image_data_url: Some("data:image/png;base64,aaa".into()),
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ok.appearance.body_id, "rocket");
        assert_eq!(
            ok.appearance.image_data_url.as_deref(),
            Some("data:image/png;base64,aaa")
        );
        assert_eq!(ok.appearance.custom_color.as_deref(), Some("#a1b2c3"));
    }

    #[tokio::test]
    async fn bot_appearance_rejects_invalid_custom_color() {
        let db = Db::open_in_memory().unwrap();
        let created = db
            .create_bot(CreateBotRequest {
                name: "Tint".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "hi".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(1),
                appearance: None,
            })
            .await
            .unwrap();
        for bad in ["red", "#12345", "#1234567", "123456", "#gggggg"] {
            let err = db
                .update_bot(
                    &created.id,
                    UpdateBotRequest {
                        appearance: Some(BotAppearance {
                            custom_color: Some(bad.into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                )
                .await
                .unwrap_err();
            assert!(matches!(err, StoreError::Validation(_)), "{bad}: got {err:?}");
        }
        let ok = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    appearance: Some(BotAppearance {
                        custom_color: Some("  #00FF7F ".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ok.appearance.custom_color.as_deref(), Some("#00ff7f"));
    }

    #[tokio::test]
    async fn migration_v3_applies_once_and_reruns_are_noops() {
        let db = Db::open_in_memory().unwrap();

        let (max_version, applied, has_cache_creation_col): (i64, i64, i64) = db
            .with_conn_sync(|conn| {
                let max_version: i64 = conn.query_row(
                    "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                    [],
                    |r| r.get(0),
                )?;
                let applied: i64 =
                    conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))?;
                let has_cache_creation_col: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('usage_records') WHERE name = 'cache_creation_tokens'",
                    [],
                    |r| r.get(0),
                )?;
                Ok((max_version, applied, has_cache_creation_col))
            })
            .unwrap();

        assert_eq!(
            max_version,
            super::schema::MIGRATIONS.last().unwrap().version
        );
        assert_eq!(applied, super::schema::MIGRATIONS.len() as i64);
        assert_eq!(has_cache_creation_col, 1);

        // Re-running the runner must not re-apply v3 (which contains a non-idempotent ALTER).
        db.with_conn_sync(super::schema::run_migrations).unwrap();
        let applied_after: i64 = db
            .with_conn_sync(|conn| {
                conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
                    .map_err(StoreError::from)
            })
            .unwrap();
        assert_eq!(applied_after, super::schema::MIGRATIONS.len() as i64);
    }

    async fn append_text(
        db: &Db,
        bot_id: &str,
        role: MessageRole,
        content: &str,
        token_count: u32,
    ) -> MessageDto {
        db.append_message(NewMessage {
            id: None,
            bot_id: bot_id.to_string(),
            role,
            content_text: content.to_string(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count,
            raw_artifact_path: None,
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn archive_hides_from_lists_but_vault_search_still_finds() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let first = append_text(
            &db,
            &bot.id,
            MessageRole::User,
            "kuzey ruzgari esti bugun",
            4,
        )
        .await;
        append_text(&db, &bot.id, MessageRole::Assistant, "kuzey gelen cevap", 6).await;
        db.update_bot_compaction(&bot.id, Some("ozet"), Some(&first.id))
            .await
            .unwrap();
        assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 1);

        assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 2);
        assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 0);
        assert!(db.list_messages(&bot.id).await.unwrap().is_empty());
        assert!(db.list_active_messages(&bot.id).await.unwrap().is_empty());

        let vault = db
            .search_messages_for_bot(&bot.id, "kuzey", 10)
            .await
            .unwrap();
        assert_eq!(vault.len(), 2);
        assert_eq!(vault[0].content_text, "kuzey gelen cevap");
        assert_eq!(vault[1].content_text, "kuzey ruzgari esti bugun");
        assert!(db
            .search_messages_for_bot("bot_missing", "kuzey", 10)
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn archive_bot_excludes_from_list_and_hard_delete_removes_everything() {
        let db = Db::open_in_memory().unwrap();
        let primary = setup_bot(&db).await;
        let worker = db
            .create_bot(CreateBotRequest {
                name: "Archived Worker".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::Anthropic,
                model: "claude-sonnet-4-20250514".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are a worker.".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();
        let first = append_text(&db, &worker.id, MessageRole::User, "arsiv mesaj bir", 3).await;
        append_text(&db, &worker.id, MessageRole::Assistant, "arsiv mesaj iki", 3).await;
        let memory = db
            .add_memory(NewMemory {
                id: None,
                bot_id: worker.id.clone(),
                scope: "user".into(),
                kind: "fact".into(),
                content: "silinecek hafiza".into(),
            })
            .await
            .unwrap();

        // Primary bot cannot be archived or hard-deleted.
        assert!(matches!(
            db.archive_bot(&primary.id).await.unwrap_err(),
            StoreError::CannotDeletePrimary(_)
        ));
        assert!(matches!(
            db.hard_delete_bot(&primary.id).await.unwrap_err(),
            StoreError::CannotDeletePrimary(_)
        ));
        assert!(db.get_bot(&primary.id).await.unwrap().is_some());

        // Archiving stamps deleted_at, archives both messages, and hides
        // the bot from the active roster while keeping the archived row.
        assert_eq!(db.archive_bot(&worker.id).await.unwrap(), 2);
        assert!(db.get_bot(&worker.id).await.unwrap().is_none());
        assert!(!db.list_bots().await.unwrap().iter().any(|b| b.id == worker.id));
        let archived = db.list_archived_bots().await.unwrap();
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].id, worker.id);
        assert_eq!(archived[0].name, "Archived Worker");
        assert_eq!(archived[0].archived_messages, 2);
        assert!(!archived[0].deleted_at.is_empty());

        // Hard delete removes messages, memories, and the bot row, and
        // reports the archived count measured before deletion.
        assert_eq!(db.hard_delete_bot(&worker.id).await.unwrap(), 2);
        assert!(db.get_bot(&worker.id).await.unwrap().is_none());
        assert!(db.list_archived_bots().await.unwrap().is_empty());
        assert_eq!(db.get_message(&first.id).await.unwrap(), None);
        assert!(db.list_memories(&worker.id, None, 10).await.unwrap().is_empty());
        assert_eq!(db.get_memory(&memory.id).await.unwrap(), None);
        assert!(db
            .search_messages_for_bot(&worker.id, "arsiv", 10)
            .await
            .unwrap()
            .is_empty());
        assert!(matches!(
            db.hard_delete_bot(&worker.id).await.unwrap_err(),
            StoreError::NotFound(_)
        ));
    }

    #[tokio::test]
    async fn bot_compaction_state_get_update_and_reset() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;
        let msg = append_text(&db, &bot.id, MessageRole::User, "merhaba", 2).await;

        // A fresh bot exists and reports empty (null) compaction state.
        let initial = db
            .get_bot_compaction_state(&bot.id)
            .await
            .unwrap()
            .expect("bot exists");
        assert_eq!(initial.bot_id, bot.id);
        assert_eq!(initial.summary_markdown, None);
        assert_eq!(initial.compacted_up_to_message_id, None);

        let updated = db
            .update_bot_compaction(&bot.id, Some("ozet markdown"), Some(&msg.id))
            .await
            .unwrap()
            .expect("bot exists");
        assert_eq!(updated.bot_id, bot.id);
        assert_eq!(updated.summary_markdown, Some("ozet markdown".into()));
        assert_eq!(updated.compacted_up_to_message_id, Some(msg.id.clone()));
        assert!(db.list_active_messages(&bot.id).await.unwrap().is_empty());

        // Reset (the clear-flow primitive): both fields back to None and the
        // compacted message is active again.
        let reset = db
            .update_bot_compaction(&bot.id, None, None)
            .await
            .unwrap()
            .expect("bot exists");
        assert_eq!(reset.summary_markdown, None);
        assert_eq!(reset.compacted_up_to_message_id, None);
        assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 1);

        assert_eq!(
            db.get_bot_compaction_state("bot_missing").await.unwrap(),
            None
        );
        assert_eq!(
            db.update_bot_compaction("bot_missing", Some("x"), Some("y"))
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn delete_archived_removes_only_archived_and_keeps_memories() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let first = append_text(&db, &bot.id, MessageRole::User, "arsivlenecek ilk mesaj", 3).await;
        append_text(
            &db,
            &bot.id,
            MessageRole::Assistant,
            "arsivlenecek ikinci mesaj",
            3,
        )
        .await;
        let other_bot = db
            .create_bot(CreateBotRequest {
                name: "Other Bot".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::Anthropic,
                model: "claude-sonnet-4-20250514".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are the second bot.".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();
        append_text(&db, &other_bot.id, MessageRole::User, "arsiv disi mesaj", 1).await;

        let memory = db
            .add_memory(NewMemory {
                id: None,
                bot_id: bot.id.clone(),
                scope: "user".into(),
                kind: "fact".into(),
                content: "hatirlanacak bilgi".into(),
            })
            .await
            .unwrap();

        assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 2);
        assert_eq!(db.delete_archived_messages(&bot.id).await.unwrap(), 2);
        assert_eq!(db.delete_archived_messages(&bot.id).await.unwrap(), 0);

        assert_eq!(db.get_message(&first.id).await.unwrap(), None);
        assert!(db.list_messages(&bot.id).await.unwrap().is_empty());
        assert!(db
            .search_messages_for_bot(&bot.id, "arsivlenecek", 10)
            .await
            .unwrap()
            .is_empty());

        // The non-archived bot chat and the memory survive untouched.
        assert_eq!(db.list_messages(&other_bot.id).await.unwrap().len(), 1);
        let kept = db.get_memory(&memory.id).await.unwrap().unwrap();
        assert_eq!(kept.content, "hatirlanacak bilgi");
        assert!(!kept.pinned);
    }

    #[tokio::test]
    async fn list_messages_paged_pages_newest_first_then_ascends() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let mut ids = Vec::new();
        for content in [
            "sayfa bir",
            "sayfa iki",
            "sayfa uc",
            "sayfa dort",
            "sayfa bes",
        ] {
            let msg = append_text(&db, &bot.id, MessageRole::User, content, 1).await;
            ids.push(msg.id);
        }
        let contents = |page: &[MessageDto]| -> Vec<String> {
            page.iter().map(|m| m.content_text.clone()).collect()
        };

        let latest = db.list_messages_paged(&bot.id, None, 3).await.unwrap();
        assert_eq!(
            contents(&latest),
            vec![
                "sayfa uc".to_string(),
                "sayfa dort".to_string(),
                "sayfa bes".to_string()
            ]
        );

        let older = db
            .list_messages_paged(&bot.id, Some(ids[2].clone()), 2)
            .await
            .unwrap();
        assert_eq!(
            contents(&older),
            vec!["sayfa bir".to_string(), "sayfa iki".to_string()]
        );

        let before_first = db
            .list_messages_paged(&bot.id, Some(ids[0].clone()), 100)
            .await
            .unwrap();
        assert!(before_first.is_empty());

        let all = db.list_messages_paged(&bot.id, None, 100).await.unwrap();
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].content_text, "sayfa bir");

        assert!(db
            .list_messages_paged(&bot.id, Some("msg_yok".into()), 10)
            .await
            .unwrap()
            .is_empty());

        // Archived rows never enter a page.
        assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 5);
        assert!(db
            .list_messages_paged(&bot.id, None, 100)
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn pinned_memories_set_list_and_unpin() {
        let db = Db::open_in_memory().unwrap();
        let bot = setup_bot(&db).await;

        let mk = |content: &str| NewMemory {
            id: None,
            bot_id: bot.id.clone(),
            scope: "user".into(),
            kind: "fact".into(),
            content: content.into(),
        };
        let a = db.add_memory(mk("birinci bilgi")).await.unwrap();
        let b = db.add_memory(mk("ikinci bilgi")).await.unwrap();
        assert!(!a.pinned && !b.pinned);
        assert!(db.list_pinned_memories(&bot.id).await.unwrap().is_empty());

        let pinned_a = db.set_memory_pinned(&a.id, true).await.unwrap().unwrap();
        assert!(pinned_a.pinned);

        db.set_memory_pinned(&b.id, true).await.unwrap().unwrap();
        let pinned = db.list_pinned_memories(&bot.id).await.unwrap();
        assert_eq!(pinned.len(), 2);
        assert_eq!(pinned[0].id, b.id);
        assert_eq!(pinned[1].id, a.id);
        assert!(pinned.iter().all(|m| m.pinned));

        // The regular listing carries the same flag.
        let all = db.list_memories(&bot.id, None, 10).await.unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|m| m.pinned));

        let unpinned = db.set_memory_pinned(&a.id, false).await.unwrap().unwrap();
        assert!(!unpinned.pinned);
        let pinned = db.list_pinned_memories(&bot.id).await.unwrap();
        assert_eq!(pinned.len(), 1);
        assert_eq!(pinned[0].id, b.id);

        assert_eq!(
            db.set_memory_pinned("mem_missing", true).await.unwrap(),
            None
        );
        assert!(db
            .list_pinned_memories("bot_missing")
            .await
            .unwrap()
            .is_empty());
    }
}
