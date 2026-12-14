//! Durable audit for computer-surface decisions taken by an external agent.
//!
//! The native gate (`kumo-agent/src/policy.rs`) writes one
//! `computer_action_audit` row per decision, including the ones that never
//! asked anyone. The external agent bridges (ACP `session/request_permission`
//! and the Copilot SDK permission handler) auto-allow a detected
//! computer-surface call at `Açık` (open) level without reaching the gate, so
//! they used to leave only a `tracing` line — "the bot did something without
//! prompting me" had no stored answer on those surfaces.
//!
//! This module is the one place that writes the row for them. Both bridges
//! call [`record_open_mode_auto_allow`], so the field set, the tokens and the
//! failure rule cannot drift between the two surfaces.
//!
//! The failure rule is the important half: a row that could not be written
//! means the decision has no evidence behind it, so the caller must **deny**
//! the action (fail closed) instead of running it silently. The native gate
//! already behaves that way (`audit_unavailable_denial`); this is the
//! external-surface parity of that rule.

use kumo_store::{ComputerAuditGateKind, Db, NewComputerActionAudit};

/// `decision` token for a computer action that ran without asking anyone.
pub(crate) const OPEN_MODE_DECISION: &str = "auto_allow";

/// `reason` token for "the open permission level allowed it".
pub(crate) const OPEN_MODE_REASON: &str = "open_mode";

/// `permission_level` token for the open level (the serde name the mode
/// persists as; hand-matched so the audit column stays stable across
/// incidental formatting changes in `kumo-proto`).
pub(crate) const OPEN_MODE_LEVEL: &str = "open";

/// `risk` token for an action whose surface states no risk claim. The
/// external adapters carry no trustworthy model claim (their payload is
/// runtime-owned text), so "no claim" is the honest value, never `low`.
pub(crate) const NO_RISK_CLAIM: &str = "none";

/// `profile_kind` token for a surface that owns no browser profile of its
/// own: the external agent runs its own process, so neither the isolated nor
/// the real Kumo profile describes it. Stored instead of claiming one.
pub(crate) const PROFILE_KIND_UNKNOWN: &str = "unknown";

/// `turn_id` fallback when the surface names no session (the column is
/// `NOT NULL`, and "no session" must still be readable in the trail).
const TURN_ID_FALLBACK: &str = "external_session";

/// One computer-surface action an external agent asked for, as the audit
/// row needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExternalComputerAction<'a> {
    pub bot_id: &'a str,
    /// ACP session id / Copilot session id: the closest thing this surface
    /// has to a turn identity, and what the audit trail groups repeats by.
    pub session_id: &'a str,
    /// `browser-b1`, `computer-y`, or empty when no candidate in the request
    /// named the surface server.
    pub server_id: &'a str,
    /// The request's explicit tool name; request arguments never enter it.
    pub tool_name: &'a str,
}

impl ExternalComputerAction<'_> {
    /// The audit row for this action at the open level.
    fn audit_row(self) -> NewComputerActionAudit {
        let turn_id = {
            let session = self.session_id.trim();
            if session.is_empty() {
                TURN_ID_FALLBACK.to_string()
            } else {
                session.to_string()
            }
        };
        NewComputerActionAudit {
            bot_id: self.bot_id.to_string(),
            turn_id,
            server_id: self.server_id.to_string(),
            tool_name: self.tool_name.to_string(),
            permission_level: OPEN_MODE_LEVEL.to_string(),
            decision: OPEN_MODE_DECISION.to_string(),
            reason: OPEN_MODE_REASON.to_string(),
            risk: NO_RISK_CLAIM.to_string(),
            // No trusted hard-class claim reaches this layer: the class table
            // (`kumo-agent::policy::hard_class_for_tool`) is the single source
            // and lives behind the native gate, so writing `None` is honest
            // and beats a second, drifting copy of the table here.
            hard_class: None,
            profile_kind: PROFILE_KIND_UNKNOWN.to_string(),
        }
    }
}

/// Writes the open-level auto-allow audit row for one external computer
/// action.
///
/// Always `gate_kind = mcp`: this surface only ever proxies MCP tools. The
/// kind is stated explicitly rather than derived from `server_id`, because an
/// unattributed provider (empty server id) is still an MCP tool here — it is
/// not the builtin gate.
///
/// `Err` is the store's error text, never swallowed: the caller fails closed
/// on it.
pub(crate) async fn record_open_mode_auto_allow(
    db: &Db,
    action: ExternalComputerAction<'_>,
) -> Result<(), String> {
    let audit = action.audit_row();
    db.insert_computer_action_audit_with_gate_kind(&audit, Some(ComputerAuditGateKind::Mcp))
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action<'a>(
        bot_id: &'a str,
        session_id: &'a str,
        server_id: &'a str,
        tool_name: &'a str,
    ) -> ExternalComputerAction<'a> {
        ExternalComputerAction {
            bot_id,
            session_id,
            server_id,
            tool_name,
        }
    }

    #[tokio::test]
    async fn the_row_states_open_mode_auto_allow_and_never_a_risk_or_profile_claim() {
        let db = Db::open_in_memory().unwrap();
        record_open_mode_auto_allow(
            &db,
            action(
                "bot_ext",
                "sess_1",
                "browser-b1",
                "mcp__browser-b1__browser_navigate",
            ),
        )
        .await
        .expect("the row is written");
        let row = db
            .list_computer_action_audit(Some("bot_ext"), 10)
            .await
            .unwrap()
            .pop()
            .expect("one row was stored");

        assert_eq!(row.bot_id, "bot_ext");
        assert_eq!(row.turn_id, "sess_1", "the session id is the turn identity");
        assert_eq!(row.server_id, "browser-b1");
        assert_eq!(row.tool_name, "mcp__browser-b1__browser_navigate");
        assert_eq!(row.permission_level, OPEN_MODE_LEVEL);
        assert_eq!(row.decision, OPEN_MODE_DECISION);
        assert_eq!(row.reason, OPEN_MODE_REASON);
        assert_eq!(row.risk, NO_RISK_CLAIM, "no model claim is invented");
        assert_eq!(row.hard_class, None, "no second hard-class table here");
        assert_eq!(row.profile_kind, PROFILE_KIND_UNKNOWN);
        assert_eq!(row.gate_kind, "mcp");
        assert!(!row.created_at.is_empty());
    }

    #[tokio::test]
    async fn an_unattributed_server_is_still_an_mcp_tool_not_the_builtin_gate() {
        let db = Db::open_in_memory().unwrap();
        record_open_mode_auto_allow(&db, action("bot_ext", "sess_2", "", "browser_type"))
            .await
            .expect("the row is written");
        let rows = db
            .list_computer_action_audit(Some("bot_ext"), 10)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].server_id, "", "an unattributed server stays honest");
        assert_eq!(
            rows[0].gate_kind, "mcp",
            "the external surface proxies MCP tools even when it cannot name the server"
        );
    }

    #[tokio::test]
    async fn an_empty_session_is_stamped_with_a_readable_fallback() {
        let db = Db::open_in_memory().unwrap();
        record_open_mode_auto_allow(&db, action("bot_ext", "  ", "computer-y", "computer_click"))
            .await
            .expect("the row is written");
        let rows = db
            .list_computer_action_audit(Some("bot_ext"), 10)
            .await
            .unwrap();
        assert_eq!(rows[0].turn_id, TURN_ID_FALLBACK);
    }

    #[tokio::test]
    async fn an_unwritable_audit_returns_the_store_error_to_the_caller() {
        let db = Db::open_in_memory().unwrap();
        // Force the write to fail the way a broken store would: the caller's
        // contract is "no row -> no allow", so the error must travel, not be
        // swallowed here.
        db.call(|conn| {
            conn.execute("DROP TABLE computer_action_audit", [])?;
            Ok(())
        })
        .await
        .unwrap();
        let err = record_open_mode_auto_allow(
            &db,
            action("bot_ext", "sess_3", "browser-b1", "browser_navigate"),
        )
        .await
        .expect_err("a missing table cannot be written");
        assert!(
            !err.is_empty(),
            "the store's own message travels to the caller: {err:?}"
        );
    }
}
