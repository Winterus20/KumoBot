//! Turn journal for crash/cancel recovery of the agent loop.

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Db, StoreError, StoreResult};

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

impl Db {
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
