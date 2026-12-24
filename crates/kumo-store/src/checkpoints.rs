//! Rewind checkpoints, conversation truncation, and memory restore helpers.

use std::collections::BTreeMap;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Db, StoreError, StoreResult};

/// Input payload for creating the checkpoint row of a fresh turn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewCheckpoint {
    pub id: String,
    pub bot_id: String,
    pub user_message_id: String,
}

/// Persisted rewind checkpoint: snapshot lifecycle and storage pointer for one turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointRecord {
    pub id: String,
    pub bot_id: String,
    pub user_message_id: String,
    /// `"none"` | `"ready"` | `"skipped"` | `"failed"`.
    pub status: String,
    /// Relative subdir under the checkpoint root (the turn id).
    pub snapshot_dir: Option<String>,
    pub note: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Outcome of truncating a bot's conversation at a user message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewindMessagesResult {
    pub prompt: String,
    pub target_created_at: String,
    pub removed_messages: u32,
    pub attachment_rel_paths: Vec<String>,
    pub removed_checkpoints: Vec<CheckpointRecord>,
}

impl Db {
    // -------------------------------------------------------------------------
    // Rewind checkpoints
    // -------------------------------------------------------------------------

    pub async fn create_checkpoint(&self, new: NewCheckpoint) -> StoreResult<CheckpointRecord> {
        self.call(move |conn| create_checkpoint_sync(conn, new)).await
    }

    pub async fn get_checkpoint(&self, id: &str) -> StoreResult<Option<CheckpointRecord>> {
        let id = id.to_string();
        self.call(move |conn| get_checkpoint_sync(conn, &id)).await
    }

    pub async fn get_checkpoint_for_message(
        &self,
        bot_id: &str,
        user_message_id: &str,
    ) -> StoreResult<Option<CheckpointRecord>> {
        let bot_id = bot_id.to_string();
        let user_message_id = user_message_id.to_string();
        self.call(move |conn| get_checkpoint_for_message_sync(conn, &bot_id, &user_message_id))
            .await
    }

    pub async fn set_checkpoint_snapshot(
        &self,
        id: &str,
        status: &str,
        snapshot_dir: Option<&str>,
        note: Option<&str>,
    ) -> StoreResult<()> {
        let id = id.to_string();
        let status = status.to_string();
        let snapshot_dir = snapshot_dir.map(str::to_string);
        let note = note.map(str::to_string);
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            let changed = conn.execute(
                "UPDATE turn_checkpoints
                 SET status = ?1, snapshot_dir = ?2, note = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![status, snapshot_dir, note, now, id],
            )?;
            if changed == 0 {
                return Err(StoreError::NotFound(format!(
                    "checkpoint '{id}' not found"
                )));
            }
            Ok(())
        })
        .await
    }

    pub async fn earliest_ready_checkpoint_at_or_after(
        &self,
        created_at: &str,
    ) -> StoreResult<Option<CheckpointRecord>> {
        let created_at = created_at.to_string();
        self.call(move |conn| earliest_ready_checkpoint_at_or_after_sync(conn, &created_at))
            .await
    }

    pub async fn rewind_messages(
        &self,
        bot_id: &str,
        message_id: &str,
    ) -> StoreResult<RewindMessagesResult> {
        let bot_id = bot_id.to_string();
        let message_id = message_id.to_string();
        self.call(move |conn| rewind_messages_sync(conn, &bot_id, &message_id))
            .await
    }

    pub async fn delete_checkpoints_for_bot(
        &self,
        bot_id: &str,
    ) -> StoreResult<Vec<CheckpointRecord>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| delete_checkpoints_for_bot_sync(conn, &bot_id))
            .await
    }

    // -------------------------------------------------------------------------
    // Memory snapshot helpers
    // -------------------------------------------------------------------------

    pub async fn all_memory_ids_by_bot(&self) -> StoreResult<BTreeMap<String, Vec<String>>> {
        self.call(all_memory_ids_by_bot_sync).await
    }

    pub async fn prune_memories_except(
        &self,
        bot_id: &str,
        keep_ids: &[String],
    ) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        let keep_ids = keep_ids.to_vec();
        self.call(move |conn| prune_memories_except_sync(conn, &bot_id, &keep_ids))
            .await
    }
}

const CHECKPOINT_COLUMNS: &str =
    "id, bot_id, user_message_id, status, snapshot_dir, note, created_at, updated_at";

fn row_to_checkpoint(row: &rusqlite::Row<'_>) -> rusqlite::Result<CheckpointRecord> {
    Ok(CheckpointRecord {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        user_message_id: row.get(2)?,
        status: row.get(3)?,
        snapshot_dir: row.get(4)?,
        note: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn create_checkpoint_sync(conn: &mut Connection, new: NewCheckpoint) -> StoreResult<CheckpointRecord> {
    let NewCheckpoint {
        id,
        bot_id,
        user_message_id,
    } = new;
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO turn_checkpoints (
             id, bot_id, user_message_id, status, snapshot_dir, note, created_at, updated_at
         ) VALUES (?1, ?2, ?3, 'none', NULL, NULL, ?4, ?5)",
        params![id, bot_id, user_message_id, now, now],
    )?;
    get_checkpoint_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("checkpoint {id} missing after insert")))
}

fn get_checkpoint_sync(conn: &Connection, id: &str) -> StoreResult<Option<CheckpointRecord>> {
    conn.query_row(
        &format!("SELECT {CHECKPOINT_COLUMNS} FROM turn_checkpoints WHERE id = ?1"),
        params![id],
        row_to_checkpoint,
    )
    .optional()
    .map_err(StoreError::from)
}

fn get_checkpoint_for_message_sync(
    conn: &Connection,
    bot_id: &str,
    user_message_id: &str,
) -> StoreResult<Option<CheckpointRecord>> {
    conn.query_row(
        &format!(
            "SELECT {CHECKPOINT_COLUMNS} FROM turn_checkpoints
             WHERE bot_id = ?1 AND user_message_id = ?2
             ORDER BY created_at DESC, rowid DESC LIMIT 1"
        ),
        params![bot_id, user_message_id],
        row_to_checkpoint,
    )
    .optional()
    .map_err(StoreError::from)
}

fn earliest_ready_checkpoint_at_or_after_sync(
    conn: &Connection,
    created_at: &str,
) -> StoreResult<Option<CheckpointRecord>> {
    conn.query_row(
        &format!(
            "SELECT {CHECKPOINT_COLUMNS} FROM turn_checkpoints
             WHERE status = 'ready' AND snapshot_dir IS NOT NULL AND created_at >= ?1
             ORDER BY created_at ASC, rowid ASC LIMIT 1"
        ),
        params![created_at],
        row_to_checkpoint,
    )
    .optional()
    .map_err(StoreError::from)
}

/// Truncates a bot's chat at the given user message in one transaction.
///
/// Deletes the target and every message after it (by rowid, not timestamp
/// strings), collects the attachment paths of the deleted messages, removes
/// every checkpoint tied to the target or to the removed range (plus global
/// later checkpoints, since the workspace is shared), and clears the bot's
/// compaction state when its cutoff message no longer exists. The
/// append-only `computer_action_audit` trail is intentionally untouched.
fn rewind_messages_sync(
    conn: &mut Connection,
    bot_id: &str,
    message_id: &str,
) -> StoreResult<RewindMessagesResult> {
    let tx = conn.transaction()?;

    let target: Option<(i64, String, String, String)> = tx
        .query_row(
            "SELECT rowid, role, content_text, created_at
             FROM messages WHERE id = ?1 AND bot_id = ?2",
            params![message_id, bot_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((target_rowid, role, prompt, target_created_at)) = target else {
        return Err(StoreError::Validation(format!(
            "message '{message_id}' not found for bot '{bot_id}'"
        )));
    };
    if role != "user" {
        return Err(StoreError::Validation(format!(
            "message '{message_id}' is not a user message (role '{role}'); only user messages can be rewound"
        )));
    }

    let attachment_rel_paths: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT a.rel_path
             FROM attachments a
             INNER JOIN messages m ON m.id = a.message_id
             WHERE m.bot_id = ?1 AND m.rowid >= ?2
             ORDER BY a.rowid ASC",
        )?;
        let rows = stmt.query_map(params![bot_id, target_rowid], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };

    let checkpoint_predicate = "created_at > ?1
        OR user_message_id = ?2
        OR (bot_id = ?3 AND user_message_id IN (
            SELECT id FROM messages WHERE bot_id = ?3 AND rowid >= ?4
        ))";

    let removed_checkpoints: Vec<CheckpointRecord> = {
        let sql = format!(
            "SELECT {CHECKPOINT_COLUMNS} FROM turn_checkpoints
             WHERE {checkpoint_predicate}
             ORDER BY created_at ASC, rowid ASC"
        );
        let mut stmt = tx.prepare(&sql)?;
        let rows = stmt.query_map(
            params![target_created_at, message_id, bot_id, target_rowid],
            row_to_checkpoint,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };

    {
        let sql = format!("DELETE FROM turn_checkpoints WHERE {checkpoint_predicate}");
        tx.execute(
            &sql,
            params![target_created_at, message_id, bot_id, target_rowid],
        )?;
    }

    let removed = tx.execute(
        "DELETE FROM messages WHERE bot_id = ?1 AND rowid >= ?2",
        params![bot_id, target_rowid],
    )?;
    let removed_messages = u32::try_from(removed).unwrap_or(u32::MAX);

    // Compaction reconciliation: a summary whose cutoff message was just
    // removed can no longer anchor the active window, so clear both columns.
    let compacted_up_to: Option<Option<String>> = tx
        .query_row(
            "SELECT compacted_up_to_message_id FROM bots WHERE id = ?1",
            params![bot_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(Some(cutoff_id)) = compacted_up_to {
        let still_exists: i64 = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE id = ?1 AND bot_id = ?2)",
            params![cutoff_id, bot_id],
            |row| row.get(0),
        )?;
        if still_exists == 0 {
            tx.execute(
                "UPDATE bots
                 SET compaction_summary = NULL, compacted_up_to_message_id = NULL
                 WHERE id = ?1",
                params![bot_id],
            )?;
        }
    }

    tx.commit()?;

    Ok(RewindMessagesResult {
        prompt,
        target_created_at,
        removed_messages,
        attachment_rel_paths,
        removed_checkpoints,
    })
}

fn delete_checkpoints_for_bot_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Vec<CheckpointRecord>> {
    let tx = conn.transaction()?;
    let checkpoints: Vec<CheckpointRecord> = {
        let mut stmt = tx.prepare(&format!(
            "SELECT {CHECKPOINT_COLUMNS} FROM turn_checkpoints
             WHERE bot_id = ?1
             ORDER BY created_at ASC, rowid ASC"
        ))?;
        let rows = stmt.query_map(params![bot_id], row_to_checkpoint)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };
    tx.execute(
        "DELETE FROM turn_checkpoints WHERE bot_id = ?1",
        params![bot_id],
    )?;
    tx.commit()?;
    Ok(checkpoints)
}

fn all_memory_ids_by_bot_sync(conn: &mut Connection) -> StoreResult<BTreeMap<String, Vec<String>>> {
    let mut stmt =
        conn.prepare("SELECT bot_id, id FROM memories ORDER BY bot_id ASC, rowid ASC")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in rows {
        let (bot_id, id) = row?;
        map.entry(bot_id).or_default().push(id);
    }
    Ok(map)
}

fn prune_memories_except_sync(
    conn: &mut Connection,
    bot_id: &str,
    keep_ids: &[String],
) -> StoreResult<u32> {
    let mut sql = String::from("DELETE FROM memories WHERE bot_id = ?");
    if !keep_ids.is_empty() {
        let placeholders = keep_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        sql.push_str(&format!(" AND id NOT IN ({placeholders})"));
    }
    let changed = conn.execute(
        &sql,
        rusqlite::params_from_iter(
            std::iter::once(bot_id).chain(keep_ids.iter().map(String::as_str)),
        ),
    )?;
    Ok(u32::try_from(changed).unwrap_or(u32::MAX))
}
