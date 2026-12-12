//! Durable tool-approval policy (`allow always`), approval gating, and the
//! approval-status mapping.

use super::{AgentError, AgentLoop, AgentResult, TurnContext};
use kumo_proto::{ApprovalKind, ApprovalStatus, EventKind};
use kumo_security::{pattern_matches, policy_candidate, ToolPolicyIdentity};
use tokio::sync::broadcast;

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
    ///
    /// The candidate comes from the same kind-gated derivation the gate uses
    /// when it proposes a grant ([`ToolPolicyIdentity::from_gated_args_in_workspace`]),
    /// so a recorded pattern is exactly the predicate evaluated here.
    async fn tool_policy_allows(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        candidate: &str,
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
        pattern_matches(tool_name, policy.pattern.as_deref(), candidate)
    }

    /// Wraps an approval-gated tool: reuses a stored policy, otherwise prompts.
    ///
    /// `tool_name` is the dispatcher's own name for the tool (trusted), never
    /// a payload field. The durable-grant identity is derived here, at the
    /// gate, from the validated `args`, the approval kind and the workspace
    /// root; it travels with the request so the server can record it without
    /// ever parsing the payload for a tool name.
    pub(crate) async fn require_tool_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        let identity = ToolPolicyIdentity::from_gated_args_in_workspace(
            tool_name,
            kind,
            Some(self.inner.workspace_root.as_path()),
            &args,
        );
        match &identity {
            Some(id) => {
                if self
                    .tool_policy_allows(ctx, id.tool_name(), id.candidate())
                    .await
                {
                    return Ok(Ok(()));
                }
            }
            // Shell and file identities are fail-closed: when the gate cannot
            // build one (blank/escaping argument, NUL byte), no durable grant
            // may apply. Kinds without a kind-native identity (model
            // switches, plugin permissions) still consult manually managed
            // policies by the historical candidate.
            None if !matches!(
                kind,
                ApprovalKind::ShellExec | ApprovalKind::FsWrite | ApprovalKind::ComputerAction
            ) && self
                .tool_policy_allows(ctx, tool_name, policy_candidate(&args))
                .await =>
            {
                return Ok(Ok(()));
            }
            None => {}
        }
        self.await_tool_approval(ctx, kind, summary, args, identity.as_ref())
            .await
    }

    async fn await_tool_approval(
        &self,
        ctx: &TurnContext,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
        policy: Option<&ToolPolicyIdentity>,
    ) -> AgentResult<Result<(), String>> {
        // Subscribe BEFORE requesting approval so no resolution broadcast can be missed.
        let mut rx = self.inner.event_tx.subscribe();
        let apr = self
            .inner
            .approval_gate
            .request_tool_approval(Some(ctx.bot.id.clone()), kind, summary, payload, policy)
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
    use serde_json::json;

    fn shell_candidate(command: &str) -> String {
        format!("\u{0}{command}")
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
    // by the shared candidate extractor - the same pair the server uses when
    // recording a grant. These tests pin the agent-visible semantics.
    #[test]
    fn shared_pattern_rule_is_token_boundary_for_shell_and_exact_for_paths() {
        let args = json!({ "command": "cargo test --release" });
        assert!(pattern_matches(
            "shell_exec",
            None,
            &shell_candidate("cargo test --release")
        ));
        assert!(pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo test")),
            &shell_candidate(policy_candidate(&args))
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo build")),
            &shell_candidate(policy_candidate(&args))
        ));
        // No whitespace boundary: `cargo-test` is a different program.
        assert!(!pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo test")),
            &shell_candidate("cargo-test")
        ));
        // Metacharacter extensions are separate commands.
        assert!(!pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo test")),
            &shell_candidate("cargo test; rm -rf /")
        ));
        // Path-based candidates are exact-only; a prefix never widens.
        let path_args = json!({ "path": "src/main.rs" });
        assert!(pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            policy_candidate(&path_args)
        ));
        assert!(!pattern_matches(
            "fs_write",
            Some("src/"),
            policy_candidate(&path_args)
        ));
        assert!(!pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "src/main.rs.bak"
        ));
        // An empty stored pattern is fail-closed, not match-everything.
        assert!(!pattern_matches(
            "fs_write",
            Some(""),
            policy_candidate(&path_args)
        ));
    }

    #[test]
    fn gate_identity_derives_shell_exec_from_command_only() {
        let args = json!({
            "command": "cargo test",
            "path": "src/main.rs",
            "tool_name": "fs_write"
        });
        let identity =
            ToolPolicyIdentity::from_gated_args("shell_exec", ApprovalKind::ShellExec, &args)
                .expect("identity");
        assert_eq!(identity.tool_name(), "shell_exec");
        assert_eq!(identity.candidate(), shell_candidate("cargo test"));
    }

    #[test]
    fn gate_identity_includes_the_workspace_relative_cwd() {
        let identity = ToolPolicyIdentity::from_gated_args(
            "shell_exec",
            ApprovalKind::ShellExec,
            &json!({ "cwd": "sub/../sub", "command": "cargo test" }),
        )
        .expect("identity");
        assert_eq!(identity.candidate(), "sub\u{0}cargo test");
        // Same command at the workspace root is a different identity.
        let root = ToolPolicyIdentity::from_gated_args(
            "shell_exec",
            ApprovalKind::ShellExec,
            &json!({ "command": "cargo test" }),
        )
        .expect("identity");
        assert_ne!(identity.candidate(), root.candidate());
        assert!(!pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            root.candidate()
        ));
    }

    #[test]
    fn gate_identity_for_fs_write_ignores_forged_shell_fields() {
        let args = json!({
            "path": "src/main.rs",
            "content": "fn main() {}",
            "tool_name": "shell_exec",
            "command": "rm -rf /"
        });
        let identity =
            ToolPolicyIdentity::from_gated_args("fs_write", ApprovalKind::FsWrite, &args)
                .expect("identity");
        assert_eq!(identity.tool_name(), "fs_write");
        assert_eq!(identity.candidate(), "src/main.rs");
    }

    #[test]
    fn computer_actions_and_custom_kinds_never_derive_a_gate_identity() {
        for kind in [
            ApprovalKind::ComputerAction,
            ApprovalKind::PluginPermission,
            ApprovalKind::Custom,
        ] {
            assert_eq!(
                ToolPolicyIdentity::from_gated_args(
                    "computer_click",
                    kind,
                    &json!({ "tool_name": "computer_click", "path": "apps/x", "command": "rm -rf /" })
                ),
                None
            );
        }
    }

    #[test]
    fn recorded_identity_roundtrips_through_pattern_matching() {
        // The recorded pattern must admit the approved call itself (no prompt)
        // and a longer command behind a whitespace boundary, while still
        // prompting for anything that widens the command line.
        let args = json!({ "command": "cargo test" });
        let identity =
            ToolPolicyIdentity::from_gated_args("shell_exec", ApprovalKind::ShellExec, &args)
                .expect("identity");
        assert!(pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo test")
        ));
        assert!(pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo test --release")
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo-test")
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo build")
        ));
    }
}
