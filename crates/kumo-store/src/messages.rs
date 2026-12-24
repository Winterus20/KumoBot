//! Chat messages, attachments, FTS5 search, and pruning.

use chrono::Utc;
use kumo_proto::{AttachmentDto, MessageDto, MessageRole, ToolCallDto};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{enum_to_str, Db, StoreError, StoreResult};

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

impl Db {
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
        self.call(move |conn| create_attachment_sync(conn, att))
            .await
    }

    /// Fetches attachments by id, in input order; unknown ids are skipped.
    pub async fn get_attachments(&self, ids: &[String]) -> StoreResult<Vec<AttachmentDto>> {
        let ids = ids.to_vec();
        self.call(move |conn| get_attachments_sync(conn, &ids))
            .await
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
        self.call(move |conn| bind_attachments_sync(conn, &ids, &bot_id, &message_id))
            .await
    }

    /// Uploads that were never sent (drafts abandoned before sending).
    pub async fn list_unbound_attachments(&self) -> StoreResult<Vec<AttachmentDto>> {
        self.call(|conn| list_unbound_attachments_sync(conn)).await
    }

    /// Deletes one attachment row, returning it so the caller can remove
    /// the file it pointed at. `Ok(None)` when the id is unknown.
    pub async fn delete_attachment(&self, id: &str) -> StoreResult<Option<AttachmentDto>> {
        let id = id.to_string();
        self.call(move |conn| delete_attachment_sync(conn, &id))
            .await
    }

    /// All attachments bound to a bot (for file cleanup before the bot's
    /// rows are permanently deleted).
    pub async fn list_attachments_for_bot(&self, bot_id: &str) -> StoreResult<Vec<AttachmentDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_attachments_for_bot_sync(conn, &bot_id))
            .await
    }

    /// Attachments whose message is archived (for file cleanup before the
    /// archived messages are permanently deleted).
    pub async fn list_attachments_for_archived_messages(
        &self,
        bot_id: &str,
    ) -> StoreResult<Vec<AttachmentDto>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_attachments_for_archived_messages_sync(conn, &bot_id))
            .await
    }

    /// Atomically appends an assistant message together with every tool result it declared.
    ///
    /// The assistant row and all tool rows commit in a single SQLite transaction;
    /// `bots.updated_at` does not move here. So a cancelled/errored turn can never leave an
    /// assistant message whose `tool_calls` have no matching `tool` rows (which providers
    /// reject with HTTP 400).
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

    /// FTS5 full-text search across a bot's **active** chat: archived
    /// messages (the vault, see [`Self::search_messages_for_bot`]) never
    /// come back here, so a cleared conversation does not resurface in the
    /// in-chat search card.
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
    let mut by_message: std::collections::HashMap<String, Vec<AttachmentDto>> =
        std::collections::HashMap::new();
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
    let mut by_id: std::collections::HashMap<String, AttachmentDto> =
        std::collections::HashMap::new();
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
    for r in rows {
        out.push(r?);
    }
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

fn list_attachments_for_bot_sync(
    conn: &Connection,
    bot_id: &str,
) -> StoreResult<Vec<AttachmentDto>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM attachments WHERE bot_id = ?1 ORDER BY rowid ASC"
    ))?;
    let rows = stmt.query_map(params![bot_id], row_to_attachment)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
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
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn get_message_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<MessageDto>> {
    let mut found = conn
        .query_row(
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

pub(crate) fn build_fts5_query(raw: &str) -> Option<String> {
    build_fts5_query_with(raw, " ")
}

/// Same terms joined with OR, for the recall path where requiring every term of a
/// natural-language question would match nothing.
pub(crate) fn build_fts5_or_query(raw: &str) -> Option<String> {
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
            WHERE messages_fts MATCH ?1 AND m.bot_id = ?2 AND m.archived_at IS NULL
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
