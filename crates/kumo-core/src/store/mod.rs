//! SQLite persistence, migrations, FTS5, and event cursor log.

mod schema;

use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use kumo_proto::{
    ApprovalKind, ApprovalRequest, ApprovalStatus, BotProfile, BotRole, CreateBotRequest,
    CreateSessionRequest, EventEnvelope, EventKind, MemoryItemDto, MessageDto, MessageRole,
    ProviderConfig, ProviderKind, SessionSummary, ToolCallDto, UpdateBotRequest,
};
pub use rusqlite;
use rusqlite::{Connection, OptionalExtension, params};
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
}

pub type StoreResult<T> = Result<T, StoreError>;

/// Input payload for appending a chat message to a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMessage {
    pub id: Option<String>,
    pub session_id: String,
    pub role: MessageRole,
    pub content_text: String,
    pub tool_calls: Vec<ToolCallDto>,
    pub tool_call_id: Option<String>,
    pub token_count: u32,
    pub raw_artifact_path: Option<String>,
}

/// Input payload for creating a long-term memory entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMemory {
    pub id: Option<String>,
    pub bot_id: String,
    pub scope: String,
    pub kind: String,
    pub content: String,
    pub source_session_id: Option<String>,
}

/// Persisted token/cost usage record for telemetry aggregation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageRecord {
    pub session_id: Option<String>,
    pub bot_id: Option<String>,
    pub provider: String,
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    pub estimated_cost_usd: f64,
}

/// Aggregated token/cost totals returned from `usage_records`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageTotals {
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cached_tokens: u64,
    pub estimated_cost_usd: f64,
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

    pub async fn update_bot(&self, id: &str, req: UpdateBotRequest) -> StoreResult<Option<BotProfile>> {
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
            let changed = conn.execute("DELETE FROM bots WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Sessions CRUD
    // -------------------------------------------------------------------------

    pub async fn create_session(&self, req: CreateSessionRequest) -> StoreResult<SessionSummary> {
        self.call(move |conn| create_session_sync(conn, req)).await
    }

    pub async fn get_session(&self, id: &str) -> StoreResult<Option<SessionSummary>> {
        let id = id.to_string();
        self.call(move |conn| get_session_sync(conn, &id)).await
    }

    pub async fn list_sessions(&self, bot_id: Option<&str>) -> StoreResult<Vec<SessionSummary>> {
        let bot_id = bot_id.map(str::to_string);
        self.call(move |conn| list_sessions_sync(conn, bot_id.as_deref()))
            .await
    }

    pub async fn update_session_compaction(
        &self,
        session_id: &str,
        summary_markdown: &str,
        compacted_up_to_msg_id: &str,
    ) -> StoreResult<Option<SessionSummary>> {
        let session_id = session_id.to_string();
        let summary_markdown = summary_markdown.to_string();
        let compacted_up_to_msg_id = compacted_up_to_msg_id.to_string();
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            let changed = conn.execute(
                "UPDATE sessions SET summary_markdown = ?1, compacted_up_to_msg_id = ?2, updated_at = ?3 WHERE id = ?4",
                params![summary_markdown, compacted_up_to_msg_id, now, session_id],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            get_session_sync(conn, &session_id)
        })
        .await
    }

    pub async fn update_session_title(
        &self,
        session_id: &str,
        title: &str,
    ) -> StoreResult<Option<SessionSummary>> {
        let session_id = session_id.to_string();
        let title = title.to_string();
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            let changed = conn.execute(
                "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
                params![title, now, session_id],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            get_session_sync(conn, &session_id)
        })
        .await
    }

    pub async fn delete_session(&self, id: &str) -> StoreResult<bool> {
        let id = id.to_string();
        self.call(move |conn| {
            let changed = conn.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
        .await
    }

    pub async fn count_sessions(&self) -> StoreResult<u32> {
        self.call(|conn| {
            let count: i64 =
                conn.query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))?;
            Ok(count.max(0) as u32)
        })
        .await
    }

    // -------------------------------------------------------------------------
    // Messages CRUD + Pruning + FTS5 Search
    // -------------------------------------------------------------------------

    pub async fn append_message(&self, msg: NewMessage) -> StoreResult<MessageDto> {
        self.call(move |conn| append_message_sync(conn, msg)).await
    }

    pub async fn get_message(&self, id: &str) -> StoreResult<Option<MessageDto>> {
        let id = id.to_string();
        self.call(move |conn| get_message_sync(conn, &id)).await
    }

    pub async fn list_messages(&self, session_id: &str) -> StoreResult<Vec<MessageDto>> {
        let session_id = session_id.to_string();
        self.call(move |conn| list_messages_sync(conn, &session_id))
            .await
    }

    /// Returns only messages after `sessions.compacted_up_to_msg_id` (or all if uncompacted).
    pub async fn list_active_messages(&self, session_id: &str) -> StoreResult<Vec<MessageDto>> {
        let session_id = session_id.to_string();
        self.call(move |conn| list_active_messages_sync(conn, &session_id))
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

    /// FTS5 full-text search across messages within a session.
    pub async fn search_messages(
        &self,
        session_id: &str,
        query: &str,
        limit: usize,
    ) -> StoreResult<Vec<MessageDto>> {
        let session_id = session_id.to_string();
        let query = query.to_string();
        self.call(move |conn| search_messages_sync(conn, &session_id, &query, limit))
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

    pub async fn kv_list(
        &self,
        plugin_id: &str,
    ) -> StoreResult<Vec<(String, serde_json::Value)>> {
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
        session_id: Option<&str>,
        kind: &EventKind,
    ) -> StoreResult<EventEnvelope> {
        let session_id = session_id.map(str::to_string);
        let kind = kind.clone();
        self.call(move |conn| append_event_sync(conn, session_id.as_deref(), &kind))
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
            let id: i64 = conn.query_row(
                "SELECT COALESCE(MAX(event_id), 0) FROM events",
                [],
                |row| row.get(0),
            )?;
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
        self.call(move |conn| list_approvals_sync(conn, status)).await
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
                    session_id, bot_id, provider, model,
                    prompt_tokens, completion_tokens, cached_tokens, estimated_cost_usd, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                "#,
                params![
                    usage.session_id,
                    usage.bot_id,
                    usage.provider,
                    usage.model,
                    usage.prompt_tokens as i64,
                    usage.completion_tokens as i64,
                    usage.cached_tokens as i64,
                    usage.estimated_cost_usd,
                    now
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn get_usage_totals(&self) -> StoreResult<UsageTotals> {
        self.call(|conn| {
            conn.query_row(
                r#"
                SELECT
                    COALESCE(SUM(prompt_tokens), 0),
                    COALESCE(SUM(completion_tokens), 0),
                    COALESCE(SUM(cached_tokens), 0),
                    COALESCE(SUM(estimated_cost_usd), 0.0)
                FROM usage_records
                "#,
                [],
                |row| {
                    let p: i64 = row.get(0)?;
                    let c: i64 = row.get(1)?;
                    let cached: i64 = row.get(2)?;
                    let cost: f64 = row.get(3)?;
                    Ok(UsageTotals {
                        total_prompt_tokens: p.max(0) as u64,
                        total_completion_tokens: c.max(0) as u64,
                        total_cached_tokens: cached.max(0) as u64,
                        estimated_cost_usd: cost,
                    })
                },
            )
            .map_err(StoreError::from)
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

    tx.execute(
        r#"
        INSERT INTO bots (
            id, name, role, provider, model, base_url, provider_config_json, system_prompt,
            is_primary, enabled_plugins_json, max_delegation_depth, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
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

    let role: BotRole = serde_json::from_value(serde_json::Value::String(role_str))
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e)))?;
    let provider: ProviderKind = serde_json::from_value(serde_json::Value::String(provider_str))
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e)))?;
    let provider_config = deserialize_provider_config(&provider_config_json)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e)))?;
    let enabled_plugins: Vec<String> = serde_json::from_str(&plugins_json)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(9, rusqlite::types::Type::Text, Box::new(e)))?;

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
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn get_bot_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<BotProfile>> {
    conn.query_row(
        r#"
        SELECT id, name, role, provider, model, base_url, provider_config_json, system_prompt,
               is_primary, enabled_plugins_json, max_delegation_depth, created_at, updated_at
        FROM bots WHERE id = ?1
        "#,
        params![id],
        row_to_bot,
    )
    .optional()
    .map_err(StoreError::from)
}

fn get_primary_bot_sync(conn: &mut Connection) -> StoreResult<Option<BotProfile>> {
    conn.query_row(
        r#"
        SELECT id, name, role, provider, model, base_url, provider_config_json, system_prompt,
               is_primary, enabled_plugins_json, max_delegation_depth, created_at, updated_at
        FROM bots WHERE is_primary = 1
        ORDER BY created_at ASC
        LIMIT 1
        "#,
        [],
        row_to_bot,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_bots_sync(conn: &mut Connection) -> StoreResult<Vec<BotProfile>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, name, role, provider, model, base_url, provider_config_json, system_prompt,
               is_primary, enabled_plugins_json, max_delegation_depth, created_at, updated_at
        FROM bots
        ORDER BY is_primary DESC, created_at ASC
        "#,
    )?;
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
    bot.updated_at = Utc::now().to_rfc3339();

    let role_str = enum_to_str(&bot.role)?;
    let provider_str = enum_to_str(&bot.provider)?;
    let plugins_json = serde_json::to_string(&bot.enabled_plugins)?;
    let provider_config_json = serialize_provider_config(&bot.provider_config)?;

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
            updated_at = ?11
        WHERE id = ?12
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
            bot.updated_at,
            id
        ],
    )?;
    tx.commit()?;

    get_bot_sync(conn, id)
}

fn create_session_sync(
    conn: &mut Connection,
    req: CreateSessionRequest,
) -> StoreResult<SessionSummary> {
    let id = format!("sess_{}", Uuid::new_v4().simple());
    let now = Utc::now().to_rfc3339();
    let title = req
        .title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "New Session".to_string());

    conn.execute(
        r#"
        INSERT INTO sessions (
            id, bot_id, title, summary_markdown, compacted_up_to_msg_id, created_at, updated_at
        ) VALUES (?1, ?2, ?3, NULL, NULL, ?4, ?5)
        "#,
        params![id, req.bot_id, title, now, now],
    )?;

    get_session_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("session {id} missing after insert")))
}

fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionSummary> {
    let msg_count: i64 = row.get(5)?;
    Ok(SessionSummary {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        title: row.get(2)?,
        summary_markdown: row.get(3)?,
        compacted_up_to_msg_id: row.get(4)?,
        message_count: msg_count.max(0) as u64,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn get_session_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<SessionSummary>> {
    conn.query_row(
        r#"
        SELECT s.id, s.bot_id, s.title, s.summary_markdown, s.compacted_up_to_msg_id,
               (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id),
               s.created_at, s.updated_at
        FROM sessions s
        WHERE s.id = ?1
        "#,
        params![id],
        row_to_session,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_sessions_sync(
    conn: &mut Connection,
    bot_id: Option<&str>,
) -> StoreResult<Vec<SessionSummary>> {
    let mut out = Vec::new();
    match bot_id {
        Some(bid) => {
            let mut stmt = conn.prepare(
                r#"
                SELECT s.id, s.bot_id, s.title, s.summary_markdown, s.compacted_up_to_msg_id,
                       (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id),
                       s.created_at, s.updated_at
                FROM sessions s
                WHERE s.bot_id = ?1
                ORDER BY s.updated_at DESC, s.rowid DESC
                "#,
            )?;
            let rows = stmt.query_map(params![bid], row_to_session)?;
            for r in rows {
                out.push(r?);
            }
        }
        None => {
            let mut stmt = conn.prepare(
                r#"
                SELECT s.id, s.bot_id, s.title, s.summary_markdown, s.compacted_up_to_msg_id,
                       (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id),
                       s.created_at, s.updated_at
                FROM sessions s
                ORDER BY s.updated_at DESC, s.rowid DESC
                "#,
            )?;
            let rows = stmt.query_map([], row_to_session)?;
            for r in rows {
                out.push(r?);
            }
        }
    }
    Ok(out)
}

fn append_message_sync(conn: &mut Connection, msg: NewMessage) -> StoreResult<MessageDto> {
    let id = msg
        .id
        .unwrap_or_else(|| format!("msg_{}", Uuid::new_v4().simple()));
    let now = Utc::now().to_rfc3339();
    let role_str = enum_to_str(&msg.role)?;
    let tool_calls_json = serde_json::to_string(&msg.tool_calls)?;

    let tx = conn.transaction()?;
    tx.execute(
        r#"
        INSERT INTO messages (
            id, session_id, role, content_text, tool_calls_json,
            tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)
        "#,
        params![
            id,
            msg.session_id,
            role_str,
            msg.content_text,
            tool_calls_json,
            msg.tool_call_id,
            msg.token_count as i64,
            msg.raw_artifact_path,
            now
        ],
    )?;
    tx.execute(
        "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
        params![now, msg.session_id],
    )?;
    tx.commit()?;

    get_message_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("message {id} missing after insert")))
}

fn row_to_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageDto> {
    let role_str: String = row.get(2)?;
    let tool_calls_json: String = row.get(4)?;
    let token_count: i64 = row.get(6)?;
    let is_pruned_int: i64 = row.get(7)?;

    let role: MessageRole = serde_json::from_value(serde_json::Value::String(role_str))
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e)))?;
    let tool_calls: Vec<ToolCallDto> = serde_json::from_str(&tool_calls_json)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e)))?;

    Ok(MessageDto {
        id: row.get(0)?,
        session_id: row.get(1)?,
        role,
        content_text: row.get(3)?,
        tool_calls,
        tool_call_id: row.get(5)?,
        token_count: token_count.max(0) as u32,
        is_pruned: is_pruned_int != 0,
        raw_artifact_path: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn get_message_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<MessageDto>> {
    conn.query_row(
        r#"
        SELECT id, session_id, role, content_text, tool_calls_json,
               tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
        FROM messages WHERE id = ?1
        "#,
        params![id],
        row_to_message,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_messages_sync(conn: &mut Connection, session_id: &str) -> StoreResult<Vec<MessageDto>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, session_id, role, content_text, tool_calls_json,
               tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
        FROM messages
        WHERE session_id = ?1
        ORDER BY rowid ASC
        "#,
    )?;
    let rows = stmt.query_map(params![session_id], row_to_message)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn list_active_messages_sync(
    conn: &mut Connection,
    session_id: &str,
) -> StoreResult<Vec<MessageDto>> {
    let cutoff_rowid: Option<i64> = conn
        .query_row(
            r#"
            SELECT m.rowid
            FROM sessions s
            INNER JOIN messages m ON m.id = s.compacted_up_to_msg_id AND m.session_id = s.id
            WHERE s.id = ?1
            "#,
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;

    let mut out = Vec::new();
    match cutoff_rowid {
        Some(cutoff) => {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, session_id, role, content_text, tool_calls_json,
                       tool_call_id, token_count, is_pruned, raw_artifact_path, created_at
                FROM messages
                WHERE session_id = ?1 AND rowid > ?2
                ORDER BY rowid ASC
                "#,
            )?;
            let rows = stmt.query_map(params![session_id, cutoff], row_to_message)?;
            for r in rows {
                out.push(r?);
            }
        }
        None => {
            out = list_messages_sync(conn, session_id)?;
        }
    }
    Ok(out)
}

/// Sanitizes arbitrary user search input into safe quoted FTS5 terms.
fn build_fts5_query(raw: &str) -> Option<String> {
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
    Some(formatted.join(" "))
}

fn search_messages_sync(
    conn: &mut Connection,
    session_id: &str,
    query: &str,
    limit: usize,
) -> StoreResult<Vec<MessageDto>> {
    let Some(fts_query) = build_fts5_query(query) else {
        return Ok(Vec::new());
    };
    let limit = limit.clamp(1, 500) as i64;
    let mut stmt = conn.prepare(
        r#"
        SELECT m.id, m.session_id, m.role, m.content_text, m.tool_calls_json,
               m.tool_call_id, m.token_count, m.is_pruned, m.raw_artifact_path, m.created_at
        FROM messages_fts
        INNER JOIN messages m ON m.id = messages_fts.message_id
        WHERE messages_fts MATCH ?1 AND m.session_id = ?2
        ORDER BY bm25(messages_fts), m.rowid DESC
        LIMIT ?3
        "#,
    )?;
    let rows = stmt.query_map(params![fts_query, session_id, limit], row_to_message)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn add_memory_sync(conn: &mut Connection, item: NewMemory) -> StoreResult<MemoryItemDto> {
    let id = item
        .id
        .unwrap_or_else(|| format!("mem_{}", Uuid::new_v4().simple()));
    let now = Utc::now().to_rfc3339();
    conn.execute(
        r#"
        INSERT INTO memories (id, bot_id, scope, kind, content, source_session_id, created_at, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        "#,
        params![
            id,
            item.bot_id,
            item.scope,
            item.kind,
            item.content,
            item.source_session_id,
            now,
            now
        ],
    )?;

    get_memory_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("memory {id} missing after insert")))
}

fn row_to_memory(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryItemDto> {
    Ok(MemoryItemDto {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        scope: row.get(2)?,
        kind: row.get(3)?,
        content: row.get(4)?,
        source_session_id: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn get_memory_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<MemoryItemDto>> {
    conn.query_row(
        r#"
        SELECT id, bot_id, scope, kind, content, source_session_id, created_at, updated_at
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
                SELECT id, bot_id, scope, kind, content, source_session_id, created_at, updated_at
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
                SELECT id, bot_id, scope, kind, content, source_session_id, created_at, updated_at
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
    let Some(fts_query) = build_fts5_query(query) else {
        return Ok(Vec::new());
    };
    let limit = limit.clamp(1, 500) as i64;
    let mut stmt = conn.prepare(
        r#"
        SELECT m.id, m.bot_id, m.scope, m.kind, m.content, m.source_session_id, m.created_at, m.updated_at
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
    Ok(out)
}

fn append_event_sync(
    conn: &mut Connection,
    session_id: Option<&str>,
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
        INSERT INTO events (session_id, kind, payload_json, created_at)
        VALUES (?1, ?2, ?3, ?4)
        "#,
        params![session_id, kind_tag, payload_json, now],
    )?;
    let event_id = conn.last_insert_rowid();

    Ok(EventEnvelope {
        event_id,
        session_id: session_id.map(str::to_string),
        kind: kind.clone(),
        created_at: now,
    })
}

fn row_to_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventEnvelope> {
    let payload_json: String = row.get(2)?;
    let kind: EventKind = serde_json::from_str(&payload_json)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e)))?;
    Ok(EventEnvelope {
        event_id: row.get(0)?,
        session_id: row.get(1)?,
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
        SELECT event_id, session_id, payload_json, created_at
        FROM events
        WHERE event_id > ?1
        ORDER BY event_id ASC
        LIMIT ?2
        "#,
    )?;
    let rows = stmt.query_map(params![since_event_id, limit], row_to_event)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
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
            id, session_id, bot_id, kind, summary, payload_json,
            status, decided_by, decided_at, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
        "#,
        params![
            approval.id,
            approval.session_id,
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
    let kind_str: String = row.get(3)?;
    let payload_json: String = row.get(5)?;
    let status_str: String = row.get(6)?;

    let kind: ApprovalKind = serde_json::from_value(serde_json::Value::String(kind_str))
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e)))?;
    let payload: serde_json::Value = serde_json::from_str(&payload_json)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e)))?;
    let status: ApprovalStatus = serde_json::from_value(serde_json::Value::String(status_str))
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e)))?;

    Ok(ApprovalRequest {
        id: row.get(0)?,
        session_id: row.get(1)?,
        bot_id: row.get(2)?,
        kind,
        summary: row.get(4)?,
        payload,
        status,
        decided_by: row.get(7)?,
        decided_at: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn get_approval_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<ApprovalRequest>> {
    conn.query_row(
        r#"
        SELECT id, session_id, bot_id, kind, summary, payload_json,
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
                SELECT id, session_id, bot_id, kind, summary, payload_json,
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
                SELECT id, session_id, bot_id, kind, summary, payload_json,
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
            SELECT id, session_id, bot_id, kind, summary, payload_json,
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

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup_bot_and_session(db: &Db) -> (BotProfile, SessionSummary) {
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
            })
            .await
            .unwrap();

        let session = db
            .create_session(CreateSessionRequest {
                bot_id: bot.id.clone(),
                title: Some("Test Session".into()),
            })
            .await
            .unwrap();

        (bot, session)
    }

    #[tokio::test]
    async fn wal_mode_and_foreign_keys_enabled_on_file_db() {
        let temp_dir = std::env::temp_dir().join(format!("kumo_store_wal_{}", Uuid::new_v4().simple()));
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
            })
            .await
            .unwrap();

        let b2 = db
            .create_bot(CreateBotRequest {
                name: "Bot B".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::Mock,
                model: "mock-1".into(),
                base_url: Some("http://localhost:11434/v1".into()),
                provider_config: None,
                system_prompt: "B".into(),
                is_primary: Some(true),
                enabled_plugins: None,
                max_delegation_depth: Some(2),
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
        let (_bot, session) = setup_bot_and_session(&db).await;

        let m1 = db
            .append_message(NewMessage {
                id: None,
                session_id: session.id.clone(),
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
                session_id: session.id.clone(),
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
                session_id: session.id.clone(),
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
        assert!(
            db.mark_message_pruned(&m2.id, Some("artifacts/m2.txt"))
                .await
                .unwrap()
        );
        let m2_pruned = db.get_message(&m2.id).await.unwrap().unwrap();
        assert!(m2_pruned.is_pruned);
        assert_eq!(
            m2_pruned.raw_artifact_path.as_deref(),
            Some("artifacts/m2.txt")
        );
        assert!(m2_pruned.content_text.contains("secret_marker_991"));

        // FTS5 search finds pruned message raw content & punctuation queries safely
        let hits = db
            .search_messages(&session.id, "alpha-7", 10)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, m1.id);

        let pruned_hits = db
            .search_messages(&session.id, "secret_marker_991", 10)
            .await
            .unwrap();
        assert_eq!(pruned_hits.len(), 1);
        assert_eq!(pruned_hits[0].id, m2.id);

        // Compaction moves active window forward without deleting raw messages
        db.update_session_compaction(&session.id, "## Summary\nDeployed alpha-7.", &m2.id)
            .await
            .unwrap();
        let active = db.list_active_messages(&session.id).await.unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, m3.id);
        assert_eq!(db.list_messages(&session.id).await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn memories_crud_and_fts5_after_update() {
        let db = Db::open_in_memory().unwrap();
        let (bot, session) = setup_bot_and_session(&db).await;

        let mem = db
            .add_memory(NewMemory {
                id: None,
                bot_id: bot.id.clone(),
                scope: "global".into(),
                kind: "preference".into(),
                content: "User prefers Rust and Windows PowerShell 5.1".into(),
                source_session_id: Some(session.id.clone()),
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
                Some("sess_1"),
                &EventKind::TextDelta {
                    turn_id: "t1".into(),
                    delta: "Hello".into(),
                },
            )
            .await
            .unwrap();
        let e2 = db
            .append_event(
                Some("sess_1"),
                &EventKind::TextDelta {
                    turn_id: "t1".into(),
                    delta: " world".into(),
                },
            )
            .await
            .unwrap();

        assert_eq!(e1.event_id, 1);
        assert_eq!(e2.event_id, 2);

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
            })
            .await
            .unwrap();

        assert_eq!(created.base_url.as_deref(), Some("https://tokenharbor.ai/v1"));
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
                },
            )
            .await
            .unwrap()
            .unwrap();

        assert_eq!(switched_acp.provider, ProviderKind::AcpExternal);
        assert_eq!(switched_acp.base_url, None);
        assert_eq!(
            switched_acp.provider_config.as_ref().and_then(|c| c.acp_preset),
            Some(kumo_proto::AcpPreset::OpenCode)
        );
    }
}
