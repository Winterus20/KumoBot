//! Long-term memories and their FTS5 search.

use chrono::Utc;
use kumo_proto::MemoryItemDto;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::messages::{build_fts5_or_query, build_fts5_query};
use super::{Db, StoreError, StoreResult};

/// Input payload for creating a long-term memory entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMemory {
    pub id: Option<String>,
    pub bot_id: String,
    pub scope: String,
    pub kind: String,
    pub content: String,
}

impl Db {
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
