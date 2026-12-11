//! Approval requests and their atomic decision transitions.

use kumo_proto::{ApprovalKind, ApprovalRequest, ApprovalStatus};
use rusqlite::{params, Connection, OptionalExtension};

use super::{enum_to_str, Db, StoreError, StoreResult};

impl Db {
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
