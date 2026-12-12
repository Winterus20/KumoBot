//! Durable tool-approval policy (`allow always`), approval gating, and the
//! approval-status mapping.

use kumo_proto::{ApprovalKind, ApprovalStatus, EventKind};
use kumo_security::{pattern_matches, policy_candidate};
use tokio::sync::broadcast;
use super::{AgentError, AgentLoop, AgentResult, TurnContext};

impl AgentLoop {
    /// Records a durable "allow always" policy so the same action stops prompting.
    pub async fn set_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
        scope: &str,
        pattern: Option<&str>,
    ) -> AgentResult<()> {
        self.inner
            .db
            .upsert_tool_policy(bot_id, tool_name, scope, pattern)
            .await?;
        Ok(())
    }

    /// True when a stored policy already permits this action, so no prompt is needed.
    async fn tool_policy_allows(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        args: &serde_json::Value,
    ) -> bool {
        let policy = match self
            .inner
            .db
            .find_tool_policy(Some(&ctx.bot.id), tool_name)
            .await
        {
            Ok(Some(p)) => p,
            _ => return false,
        };

        // Matching is the shared `kumo-security` rule (also used by the
        // server-side grant recording), so a policy the server writes for an
        // "allow always" is exactly the predicate evaluated here.
        pattern_matches(policy.pattern.as_deref(), policy_candidate(args))
    }

    /// Wraps an approval-gated tool: reuses a stored policy, otherwise prompts.
    pub(crate) async fn require_tool_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        if self.tool_policy_allows(ctx, tool_name, &args).await {
            return Ok(Ok(()));
        }
        self.await_tool_approval(ctx, kind, summary, args).await
    }

    async fn await_tool_approval(
        &self,
        ctx: &TurnContext,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        // Subscribe BEFORE requesting approval so no resolution broadcast can be missed.
        let mut rx = self.inner.event_tx.subscribe();
        let apr = self
            .inner
            .approval_gate
            .request_approval(Some(ctx.bot.id.clone()), kind, summary, payload)
            .await?;

        // Check immediately in case an external handler resolved synchronously.
        if let Some(existing) = self.inner.approval_gate.get(&apr.id).await? {
            if existing.status != ApprovalStatus::Pending {
                return Ok(map_approval_status(existing.status, &apr.id));
            }
        }

        let deadline = tokio::time::sleep(self.inner.config.approval_wait_timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "cancelled").await;
                    return Err(AgentError::Cancelled(ctx.turn_id.clone()));
                }
                _ = &mut deadline => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "timeout").await;
                    return Ok(Err(format!("pending_approval:{} (timed out waiting for decision)", apr.id)));
                }
                recv_res = rx.recv() => {
                    match recv_res {
                        Ok(env) => {
                            if let EventKind::ApprovalResolved { approval } = env.kind {
                                if approval.id == apr.id {
                                    return Ok(map_approval_status(approval.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            if let Some(latest) = self.inner.approval_gate.get(&apr.id).await? {
                                if latest.status != ApprovalStatus::Pending {
                                    return Ok(map_approval_status(latest.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            return Ok(Err(format!("pending_approval:{} (event channel closed)", apr.id)));
                        }
                    }
                }
            }
        }
    }
}

fn map_approval_status(status: ApprovalStatus, approval_id: &str) -> Result<(), String> {
    match status {
        ApprovalStatus::Approved => Ok(()),
        ApprovalStatus::Denied => Err(format!("Action denied by user (approval_id={approval_id})")),
        ApprovalStatus::Expired => Err(format!("Approval expired (approval_id={approval_id})")),
        ApprovalStatus::Pending => Err(format!("pending_approval:{approval_id}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::ApprovalRequest;
    use kumo_security::tool_policy_identity_for_approval;
    use serde_json::json;

    fn approval(
        kind: ApprovalKind,
        summary: &str,
        payload: serde_json::Value,
    ) -> ApprovalRequest {
        ApprovalRequest {
            id: "apr_test".to_string(),
            bot_id: Some("bot_1".to_string()),
            kind,
            summary: summary.to_string(),
            payload,
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: "2026-12-12T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn candidate_prefers_command_then_path() {
        assert_eq!(
            policy_candidate(&json!({ "command": "cargo test", "path": "src/main.rs" })),
            "cargo test"
        );
        assert_eq!(
            policy_candidate(&json!({ "path": "src/main.rs" })),
            "src/main.rs"
        );
        assert_eq!(policy_candidate(&json!({ "content": "x" })), "");
        assert_eq!(policy_candidate(&json!({ "command": 42 })), "");
    }

    // The gate's matching predicate is the shared `kumo-security` rule, fed
    // by the shared candidate extractor — the same pair the server uses when
    // recording a grant. These tests pin the agent-visible semantics.
    #[test]
    fn shared_pattern_rule_matches_command_and_path_candidates() {
        let args = json!({ "command": "cargo test --release" });
        assert!(pattern_matches(None, policy_candidate(&args)));
        assert!(pattern_matches(Some("cargo test"), policy_candidate(&args)));
        assert!(!pattern_matches(Some("cargo build"), policy_candidate(&args)));
        // Path-based candidates follow the same prefix rule.
        let path_args = json!({ "path": "src/main.rs" });
        assert!(pattern_matches(Some("src/"), policy_candidate(&path_args)));
        let other_path = json!({ "path": "crates/kumo-agent/src/lib.rs" });
        assert!(!pattern_matches(Some("src/"), policy_candidate(&other_path)));
        // An empty stored pattern is fail-closed, not match-everything.
        assert!(!pattern_matches(Some(""), policy_candidate(&path_args)));
    }

    #[test]
    fn identity_derives_shell_exec_from_command() {
        let apr = approval(
            ApprovalKind::ShellExec,
            "Run shell command: cargo test",
            json!({ "command": "cargo test" }),
        );
        assert_eq!(
            tool_policy_identity_for_approval(&apr),
            Some(("shell_exec".to_string(), "cargo test".to_string()))
        );
    }

    #[test]
    fn identity_splits_fs_write_and_fs_edit_by_summary() {
        let write = approval(
            ApprovalKind::FsWrite,
            "Write file 'src/main.rs'",
            json!({ "path": "src/main.rs", "content": "fn main() {}" }),
        );
        assert_eq!(
            tool_policy_identity_for_approval(&write),
            Some(("fs_write".to_string(), "src/main.rs".to_string()))
        );

        let edit = approval(
            ApprovalKind::FsWrite,
            "Edit file 'src/main.rs'",
            json!({ "path": "src/main.rs", "old_text": "a", "new_text": "b" }),
        );
        assert_eq!(
            tool_policy_identity_for_approval(&edit),
            Some(("fs_edit".to_string(), "src/main.rs".to_string()))
        );
    }

    #[test]
    fn identity_prefers_explicit_payload_tool_name() {
        let apr = approval(
            ApprovalKind::Custom,
            "anything",
            json!({ "tool_name": "mcp_tool", "path": "apps/x" }),
        );
        assert_eq!(
            tool_policy_identity_for_approval(&apr),
            Some(("mcp_tool".to_string(), "apps/x".to_string()))
        );
    }

    #[test]
    fn computer_actions_never_derive_an_identity() {
        // Hard no-grant class, even with an explicit tool name and a path:
        // the handed-over computer action must keep prompting.
        let apr = approval(
            ApprovalKind::ComputerAction,
            "Click on the browser window",
            json!({ "tool_name": "computer_click", "path": "apps/x" }),
        );
        assert_eq!(tool_policy_identity_for_approval(&apr), None);
    }

    #[test]
    fn identity_is_none_without_a_candidate_or_tool_source() {
        // switch_model-style payload: neither command nor path.
        let custom = approval(
            ApprovalKind::Custom,
            "Switch model route to rail=r model=m",
            json!({ "rail_id": "r", "model": "m" }),
        );
        assert_eq!(tool_policy_identity_for_approval(&custom), None);

        // ACP-shaped payload: the ACP bridge owns its title-scoped recording;
        // the server handler must not derive a competing policy from it.
        let acp = approval(
            ApprovalKind::ShellExec,
            "Running cargo test",
            json!({ "toolCall": { "title": "Running cargo test", "kind": "execute" } }),
        );
        assert_eq!(tool_policy_identity_for_approval(&acp), None);

        // Empty/whitespace candidates never become a (match-everything) pattern.
        let blank = approval(
            ApprovalKind::ShellExec,
            "Run shell command: ",
            json!({ "command": "  " }),
        );
        assert_eq!(tool_policy_identity_for_approval(&blank), None);
    }

    #[test]
    fn recorded_identity_roundtrips_through_pattern_matching() {
        // The recorded pattern must admit the approved call itself (no prompt)
        // while still prompting for a different command from the same family.
        let apr = approval(
            ApprovalKind::ShellExec,
            "Run shell command: cargo test",
            json!({ "command": "cargo test" }),
        );
        let (_tool, pattern) =
            tool_policy_identity_for_approval(&apr).expect("identity");
        assert!(pattern_matches(
            Some(&pattern),
            policy_candidate(&json!({ "command": "cargo test" }))
        ));
        assert!(pattern_matches(
            Some(&pattern),
            policy_candidate(&json!({ "command": "cargo test --release" }))
        ));
        assert!(!pattern_matches(
            Some(&pattern),
            policy_candidate(&json!({ "command": "cargo build" }))
        ));
    }
}

