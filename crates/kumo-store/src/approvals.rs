//! Approval requests and their atomic decision transitions.

use kumo_proto::{ApprovalKind, ApprovalRequest, ApprovalStatus};
use rusqlite::{params, Connection, OptionalExtension};

use super::{enum_to_str, Db, StoreError, StoreResult};

/// Raw policy-identity evidence persisted with an approval row (migration
/// v19). The approval gate writes it at request time; the server only reads it
/// back to decide whether a durable "allow always" grant may be recorded.
///
/// - `Some(tool)` + `Some(candidate)` — a gate-produced identity derived from
///   validated tool arguments;
/// - both `Some("")` — the gate ran and there is deliberately no durable
///   identity (external agents, plugins, computer actions, model switches);
/// - both `None` — NULL columns, i.e. a row written before v19 or a ghost row
///   recreated after migration v20. NULL never yields an identity: migration
///   v20 expired every pending row at upgrade time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApprovalPolicyRow {
    pub policy_tool: Option<String>,
    pub policy_candidate: Option<String>,
}

impl ApprovalPolicyRow {
    /// Trusted identity produced by the gate from validated arguments.
    pub fn identity(tool: &str, candidate: &str) -> Self {
        Self {
            policy_tool: Some(tool.to_string()),
            policy_candidate: Some(candidate.to_string()),
        }
    }

    /// Explicit "no durable identity": written as empty strings so it is
    /// distinguishable from a pre-v19 row whose columns are NULL.
    pub fn explicit_none() -> Self {
        Self {
            policy_tool: Some(String::new()),
            policy_candidate: Some(String::new()),
        }
    }
}

/// Result of one atomic decision transition, carrying the evidence the server
/// needs in the same round trip (no second read, no TOCTOU window).
#[derive(Debug, Clone)]
pub struct ApprovalTransition {
    pub approval: ApprovalRequest,
    /// True when this call performed the `pending -> decided` transition.
    pub transitioned_now: bool,
    /// Raw policy-identity columns as stored on the row.
    pub policy: ApprovalPolicyRow,
    /// Audit echo of the row's `always` column: set only by the transition
    /// that actually took effect as an approved always decision. A replay
    /// returns the original value but never rewrites it.
    pub always: bool,
}

impl Db {
    // -------------------------------------------------------------------------
    // Approvals persistence (atomic transition for ApprovalGate)
    // -------------------------------------------------------------------------

    /// Inserts a pending approval together with the gate-produced policy
    /// evidence. Callers must pass [`ApprovalPolicyRow::explicit_none`] when
    /// the request has no durable identity, so post-v19 rows never look like
    /// legacy rows.
    pub async fn insert_approval_with_policy(
        &self,
        approval: &ApprovalRequest,
        policy: &ApprovalPolicyRow,
    ) -> StoreResult<()> {
        let approval = approval.clone();
        let policy = policy.clone();
        self.call(move |conn| insert_approval_sync(conn, &approval, &policy))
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
    ///
    /// Returns `Some(transition)` if the row exists. `transitioned_now` is
    /// `true` only for the call that performed the transition; a duplicate
    /// call returns the existing row with `transitioned_now = false` and
    /// leaves the stored `always` audit flag untouched. `always_requested`
    /// is recorded in the audit column only for an approved transition.
    pub async fn transition_approval_atomic(
        &self,
        id: &str,
        new_status: ApprovalStatus,
        decided_by: &str,
        decided_at: &str,
        always_requested: bool,
    ) -> StoreResult<Option<ApprovalTransition>> {
        let id = id.to_string();
        let decided_by = decided_by.to_string();
        let decided_at = decided_at.to_string();
        self.call(move |conn| {
            transition_approval_atomic_sync(
                conn,
                &id,
                new_status,
                &decided_by,
                &decided_at,
                always_requested,
            )
        })
        .await
    }
}

fn insert_approval_sync(
    conn: &mut Connection,
    approval: &ApprovalRequest,
    policy: &ApprovalPolicyRow,
) -> StoreResult<()> {
    let kind_str = enum_to_str(&approval.kind)?;
    let status_str = enum_to_str(&approval.status)?;
    let payload_json = serde_json::to_string(&approval.payload)?;

    conn.execute(
        r#"
        INSERT INTO approvals (
            id, bot_id, kind, summary, payload_json,
            status, decided_by, decided_at, created_at,
            policy_tool, policy_candidate, always
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0)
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
            approval.created_at,
            policy.policy_tool,
            policy.policy_candidate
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

fn row_to_transition(row: &rusqlite::Row<'_>) -> rusqlite::Result<ApprovalTransition> {
    let approval = row_to_approval(row)?;
    let policy = ApprovalPolicyRow {
        policy_tool: row.get(9)?,
        policy_candidate: row.get(10)?,
    };
    let always: i64 = row.get(11)?;
    Ok(ApprovalTransition {
        approval,
        transitioned_now: false,
        policy,
        always: always != 0,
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
    always_requested: bool,
) -> StoreResult<Option<ApprovalTransition>> {
    let new_status_str = enum_to_str(&new_status)?;
    let pending_str = enum_to_str(&ApprovalStatus::Pending)?;
    // The audit column records only a decision that actually took effect as
    // an approved always request; a deny/expire never carries the flag.
    let always_flag = i64::from(always_requested && new_status == ApprovalStatus::Approved);

    let tx = conn.transaction()?;
    let changes = tx.execute(
        r#"
        UPDATE approvals
        SET status = ?1, decided_by = ?2, decided_at = ?3, always = ?4
        WHERE id = ?5 AND status = ?6
        "#,
        params![
            new_status_str,
            decided_by,
            decided_at,
            always_flag,
            id,
            pending_str
        ],
    )?;

    let existing: Option<ApprovalTransition> = tx
        .query_row(
            r#"
            SELECT id, bot_id, kind, summary, payload_json,
                   status, decided_by, decided_at, created_at,
                   policy_tool, policy_candidate, always
            FROM approvals WHERE id = ?1
            "#,
            params![id],
            row_to_transition,
        )
        .optional()?;
    tx.commit()?;

    Ok(existing.map(|mut row| {
        row.transitioned_now = changes > 0;
        row
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approval(id: &str, kind: ApprovalKind, payload: serde_json::Value) -> ApprovalRequest {
        ApprovalRequest {
            id: id.to_string(),
            bot_id: Some("bot_1".to_string()),
            kind,
            summary: "test approval".to_string(),
            payload,
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: "2026-12-12T00:00:00Z".to_string(),
        }
    }

    async fn policy_columns(db: &Db, id: &str) -> (Option<String>, Option<String>, i64) {
        let id = id.to_string();
        db.call(move |conn| {
            conn.query_row(
                "SELECT policy_tool, policy_candidate, always FROM approvals WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(StoreError::from)
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn identity_and_explicit_none_rows_round_trip_and_audit_always_once() {
        let db = Db::open_in_memory().unwrap();

        db.insert_approval_with_policy(
            &approval(
                "apr_id",
                ApprovalKind::ShellExec,
                serde_json::json!({ "command": "cargo test" }),
            ),
            &ApprovalPolicyRow::identity("shell_exec", "cargo test"),
        )
        .await
        .unwrap();
        db.insert_approval_with_policy(
            &approval(
                "apr_none",
                ApprovalKind::ShellExec,
                serde_json::json!({ "command": "git push --force" }),
            ),
            &ApprovalPolicyRow::explicit_none(),
        )
        .await
        .unwrap();

        let identity_row = db
            .transition_approval_atomic(
                "apr_id",
                ApprovalStatus::Approved,
                "tester",
                "2026-12-12T00:00:01Z",
                true,
            )
            .await
            .unwrap()
            .expect("row exists");
        assert!(identity_row.transitioned_now);
        assert!(identity_row.always);
        assert_eq!(
            identity_row.policy.policy_tool.as_deref(),
            Some("shell_exec")
        );
        assert_eq!(
            identity_row.policy.policy_candidate.as_deref(),
            Some("cargo test")
        );

        // A replay with always requested must not rewrite the audit flag or
        // the policy columns.
        let replay = db
            .transition_approval_atomic(
                "apr_id",
                ApprovalStatus::Denied,
                "second",
                "2026-12-12T00:00:02Z",
                false,
            )
            .await
            .unwrap()
            .expect("row exists");
        assert!(!replay.transitioned_now);
        assert!(replay.always);

        let keyed = policy_columns(&db, "apr_id").await;
        assert_eq!(keyed.0.as_deref(), Some("shell_exec"));
        assert_eq!(keyed.1.as_deref(), Some("cargo test"));
        assert_eq!(keyed.2, 1);

        // Explicit-none rows carry empty identity strings, never NULL.
        let none_row = db
            .transition_approval_atomic(
                "apr_none",
                ApprovalStatus::Approved,
                "tester",
                "2026-12-12T00:00:01Z",
                true,
            )
            .await
            .unwrap()
            .expect("row exists");
        assert_eq!(none_row.policy.policy_tool.as_deref(), Some(""));
        assert_eq!(none_row.policy.policy_candidate.as_deref(), Some(""));
        assert!(db.get_approval("apr_missing").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn legacy_null_columns_read_back_without_an_identity() {
        let db = Db::open_in_memory().unwrap();
        let id = "apr_legacy";
        let id_owned = id.to_string();
        db.call(move |conn| {
            conn.execute(
                "INSERT INTO approvals (id, bot_id, kind, summary, payload_json, \
                 status, created_at) VALUES (?1, 'bot_1', 'shell_exec', 'test', \
                 '{\"command\":\"cargo test\"}', 'pending', '2026-12-12T00:00:00Z')",
                params![id_owned],
            )?;
            Ok(())
        })
        .await
        .unwrap();

        let transition = db
            .transition_approval_atomic(
                id,
                ApprovalStatus::Approved,
                "tester",
                "2026-12-12T00:00:01Z",
                true,
            )
            .await
            .unwrap()
            .expect("legacy row exists");
        assert_eq!(transition.policy.policy_tool, None);
        assert_eq!(transition.policy.policy_candidate, None);
        assert!(transition.transitioned_now);
        assert!(transition.always);
    }
}
