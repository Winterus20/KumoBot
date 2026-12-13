//! Durable tool-approval policy (`allow always`), approval gating, and the
//! approval-status mapping.

use super::{AgentError, AgentLoop, AgentResult, TurnContext};
use kumo_proto::{
    is_computer_surface_server, mask_approval_payload_value, mcp_server_id_from_tool_name,
    ApprovalDecision, ApprovalKind, ApprovalStatus, BrowserProfileKind, ComputerPermissionLevel,
    DecideApprovalRequest, EventKind,
};
use kumo_security::{pattern_matches, policy_candidate, ToolPolicyIdentity};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::sync::broadcast;

/// Gate verdict for one MCP tool call under a bot's computer permission level.
///
/// `ComputerPermissionLevel` is documented in `kumo-proto` as how readily a
/// bot must ask before a computer action, and `Rahat` is the default level:
/// it means the bot works without asking, so a computer-surface call is
/// auto-allowed (and audited by the caller). Every other level (`Sor`,
/// `Siki`) asks first. There is deliberately no read-only exemption: no
/// tool-risk classification exists in the proto contracts, and inventing
/// one here would let a misclassified mutating tool through ungated, so
/// reads such as `browser_snapshot` prompt at `Sor`/`Siki` too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComputerActionGate {
    /// Not an attributable computer-surface call (general MCP server or a
    /// name the strict parser cannot attribute). The forbidden/allowlist
    /// gate owns unattributable surface-claiming names before this runs;
    /// general servers are never gated here.
    NotComputerSurface,
    /// `Rahat`: run without prompting; the caller records an audit line.
    AutoAllowAudited,
    /// `Sor`/`Siki`: a `ComputerAction` approval must be granted first.
    RequireApproval,
}

/// The [`ComputerActionGate`] verdict for `tool_name` (an exposed MCP name,
/// `mcp__<server_id>__<tool>`) at `level`.
pub(crate) fn computer_action_gate(
    level: ComputerPermissionLevel,
    tool_name: &str,
) -> ComputerActionGate {
    let Some(server_id) = mcp_server_id_from_tool_name(tool_name) else {
        return ComputerActionGate::NotComputerSurface;
    };
    if !is_computer_surface_server(server_id) {
        return ComputerActionGate::NotComputerSurface;
    }
    match level {
        ComputerPermissionLevel::Rahat => ComputerActionGate::AutoAllowAudited,
        ComputerPermissionLevel::Sor | ComputerPermissionLevel::Siki => {
            ComputerActionGate::RequireApproval
        }
    }
}

/// The persisted `ComputerAction` payload copy with every sensitive
/// argument value masked, recursively through nested objects and arrays.
///
/// The approval row is durable and broadcast to clients, and it is
/// written BEFORE the computer gate's form rule runs — so without this
/// mask, a value the form gate would refuse anyway (e.g. a password
/// typed into a sensitive field) is still stored verbatim from the
/// model's arguments. Only the payload copy is masked; the caller
/// keeps the original arguments for dispatch. The mask itself and its
/// key sets are the shared `kumo-proto` SEC-MASK rule
/// ([`mask_approval_payload_value`]); this wrapper keeps the native
/// call-site name.
fn mask_computer_action_arguments(args: &serde_json::Value) -> serde_json::Value {
    mask_approval_payload_value(args)
}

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
        self.require_tool_approval_core(ctx, tool_name, kind, summary, args, false)
            .await
    }

    /// Same gate, but no stored `allow always` grant may short-circuit it: the
    /// prompt is raised every time.
    ///
    /// Used when the model's own arguments carry a gate-override flag
    /// (`allow_test_weakening` / `allow_protected_write` on `fs_edit` and
    /// `fs_write`). A durable grant for a path is a permission to write that
    /// file; it is never a permission to switch off the test-weakening gate or
    /// the operator-managed `.kumo/` protection. Without this variant the
    /// model could set the flag itself and, on a path it already holds a grant
    /// for, weaken tests or write into `.kumo/` with no human in the loop.
    ///
    /// The identity still travels to the gate, so a human "allow always" click
    /// on a flagged prompt records the path grant for the ordinary,
    /// flag-free calls that follow.
    pub(crate) async fn require_tool_approval_without_grant(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        self.require_tool_approval_core(ctx, tool_name, kind, summary, args, true)
            .await
    }

    /// `force_prompt` skips the durable-grant lookup entirely; every other
    /// step (identity derivation, prompt, wait, denial text) is shared.
    async fn require_tool_approval_core(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
        force_prompt: bool,
    ) -> AgentResult<Result<(), String>> {
        let identity = ToolPolicyIdentity::from_gated_args_in_workspace(
            tool_name,
            kind,
            Some(self.inner.workspace_root.as_path()),
            &args,
        );
        if !force_prompt {
            match &identity {
                Some(id) => {
                    if self
                        .tool_policy_allows(ctx, id.tool_name(), id.candidate())
                        .await
                    {
                        return Ok(Ok(()));
                    }
                }
                // Shell and file identities are fail-closed: when the gate
                // cannot build one (blank/escaping argument, NUL byte), no
                // durable grant may apply. Kinds without a kind-native
                // identity (model switches, plugin permissions) still consult
                // manually managed policies by the historical candidate.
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
        }
        self.await_tool_approval(ctx, kind, summary, args, identity.as_ref())
            .await
    }

    /// The computer-action gate for one exposed MCP tool call.
    ///
    /// General-purpose servers pass through untouched. At `Rahat` the call
    /// is auto-allowed and one structured audit line is recorded (the
    /// `tracing` decision record: bot, server, tool, level, decision,
    /// profile kind). At
    /// `Sor`/`Siki` a `ComputerAction` approval is requested first; a denial
    /// or expiry comes back as the single-line rejection text from
    /// [`map_approval_status`] and the caller must not dispatch the call.
    ///
    /// `ComputerAction` is a hard no-grant class: the identity derived in
    /// [`Self::require_tool_approval`] is always `None` for this kind and
    /// stored policies are never consulted, so an "always" decision can
    /// never skip a later prompt (the server handler enforces the same
    /// rule a second time).
    ///
    /// The wait itself obeys the bot's `approval_timeout_secs` (O4):
    /// `None` (the default) waits until the user decides; a finite
    /// value auto-denies on expiry (see [`approval_wait_deadline`]).
    pub(crate) async fn require_computer_action_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        let level = ctx.bot.computer.permission_level;
        let server_id = mcp_server_id_from_tool_name(tool_name);
        match computer_action_gate(level, tool_name) {
            ComputerActionGate::NotComputerSurface => Ok(Ok(())),
            ComputerActionGate::AutoAllowAudited => {
                // Tracing-only audit record (no DB row; durable decision
                // log is a later-phase decision). `profile_kind` rides
                // along so a Real-profile auto-allow stays distinguishable
                // from an Isolated one in the log alone.
                tracing::info!(
                    bot_id = %ctx.bot.id,
                    server_id = server_id.unwrap_or_default(),
                    tool_name,
                    permission_level = "rahat",
                    decision = "auto_allow",
                    profile_kind = match ctx.bot.computer.browser_profile {
                        BrowserProfileKind::Real => "real",
                        BrowserProfileKind::Isolated => "isolated",
                    },
                    "computer action auto-allowed at Rahat permission level (audit)"
                );
                Ok(Ok(()))
            }
            ComputerActionGate::RequireApproval => {
                // `server_id` is `Some` here by construction of the verdict.
                let server_id = server_id.unwrap_or_default();
                // F2: the payload is persisted on the durable approval row
                // and broadcast, before the form gate ever runs — sensitive
                // argument values are masked here so the stored row never
                // carries raw model-typed text (keys/lengths stay visible
                // on the approval card).
                let payload = serde_json::json!({
                    "tool": tool_name,
                    "server": server_id,
                    "arguments": mask_computer_action_arguments(&args),
                });
                self.require_tool_approval(
                    ctx,
                    tool_name,
                    ApprovalKind::ComputerAction,
                    format!(
                        "Computer action '{tool_name}' on computer-surface server '{server_id}'"
                    ),
                    payload,
                )
                .await
            }
        }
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

        // Wait deadline (O4): a `ComputerAction` prompt obeys the bot's
        // own `approval_timeout_secs` from this turn's config snapshot
        // (`ctx.bot` is frozen at turn start, so a mid-turn settings
        // edit cannot move a wait already in flight) — `None` waits
        // until the user decides or the turn is cancelled, a finite
        // value auto-denies on expiry (deadline arm below). Every
        // other kind keeps the loop-wide `approval_wait_timeout`.
        let computer_timeout_secs = match kind {
            ApprovalKind::ComputerAction => ctx.bot.computer.approval_timeout_secs,
            _ => None,
        };
        let wait_deadline = approval_wait_deadline(
            kind,
            computer_timeout_secs,
            self.inner.config.approval_wait_timeout,
        );
        let deadline: Pin<Box<dyn Future<Output = ()> + Send>> = match wait_deadline {
            Some(d) => Box::pin(tokio::time::sleep(d)),
            None => Box::pin(std::future::pending()),
        };
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "cancelled").await;
                    return Err(AgentError::Cancelled(ctx.turn_id.clone()));
                }
                _ = &mut deadline => {
                    // O4 finite computer timeout: expiry is a denial,
                    // recorded through the same atomic `decide` the
                    // user path uses. If the user decided first (same
                    // instant), this call comes back as an idempotent
                    // replay and their decision stands — first winner
                    // keeps the row, and a replay can never mint a
                    // durable grant.
                    if let Some(secs) = computer_timeout_secs {
                        let denial = approval_timeout_denial(secs, &apr.id);
                        match self.inner.approval_gate.decide(&apr.id, DecideApprovalRequest {
                            decision: ApprovalDecision::Deny,
                            decided_by: "approval_timeout".to_string(),
                            reason: Some(format!("approval timed out after {secs} sn")),
                            always: false,
                        }).await {
                            Ok(resp) if resp.idempotent_replay => {
                                return Ok(map_approval_status(resp.approval.status, &apr.id));
                            }
                            _ => return Ok(Err(denial)),
                        }
                    }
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

/// Effective wait deadline for one approval (O4). `None` means the
/// wait has no deadline: it ends only on a user decision or turn
/// cancellation. A `ComputerAction` prompt takes the bot's
/// `approval_timeout_secs` snapshot (`None` = indefinite); every
/// other kind keeps the loop-wide fallback unchanged, so shell/file
/// approval behaviour cannot drift when a bot edits its computer
/// settings.
fn approval_wait_deadline(
    kind: ApprovalKind,
    computer_timeout_secs: Option<u64>,
    fallback: Duration,
) -> Option<Duration> {
    match kind {
        ApprovalKind::ComputerAction => computer_timeout_secs.map(Duration::from_secs),
        _ => Some(fallback),
    }
}

/// Model-visible one-liner when a finite computer-action approval
/// wait expires: the action was denied, honestly and in one line
/// like every other rejection text here.
fn approval_timeout_denial(secs: u64, approval_id: &str) -> String {
    format!("onay zaman aşımı ({secs} sn) — işlem reddedildi (approval_id={approval_id})")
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
    use crate::AgentConfig;
    use kumo_proto::{
        BotRole, ComputerConfig, ComputerMode, CreateBotRequest, DecideApprovalRequest,
        ProviderKind, ToolCallDto,
    };
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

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

    #[test]
    fn computer_action_gate_decides_by_surface_and_level() {
        let navigate = "mcp__browser-b1__browser_navigate";
        // Rahat (the default level) auto-allows, for writes and reads alike.
        for name in [navigate, "mcp__browser-b1__browser_snapshot"] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::Rahat, name),
                ComputerActionGate::AutoAllowAudited,
                "{name} at Rahat"
            );
        }
        // Sor and Siki ask first — including read tools such as
        // `browser_snapshot`: no read-only classification exists in the
        // proto contract, so none is invented here.
        for level in [ComputerPermissionLevel::Sor, ComputerPermissionLevel::Siki] {
            for name in [
                navigate,
                "mcp__browser-b1__browser_snapshot",
                "mcp__computer-y__computer_click",
            ] {
                assert_eq!(
                    computer_action_gate(level, name),
                    ComputerActionGate::RequireApproval,
                    "{name} at {level:?}"
                );
            }
        }
        // General-purpose servers are never gated at any level, and a name
        // the strict parser cannot attribute is left to the
        // forbidden/allowlist gate that runs before this one.
        for level in [
            ComputerPermissionLevel::Rahat,
            ComputerPermissionLevel::Sor,
            ComputerPermissionLevel::Siki,
        ] {
            assert_eq!(
                computer_action_gate(level, "mcp__github__create_issue"),
                ComputerActionGate::NotComputerSurface,
                "github at {level:?}"
            );
            assert_eq!(
                computer_action_gate(level, "mcp__browser-a__evil__navigate"),
                ComputerActionGate::NotComputerSurface,
                "unattributable names belong to the earlier gate"
            );
            assert_eq!(
                computer_action_gate(level, "fs_read"),
                ComputerActionGate::NotComputerSurface
            );
        }
    }

    #[test]
    fn computer_action_payload_masks_sensitive_values_but_keeps_labels() {
        // F2: the payload copy stored on the durable approval row must
        // never carry the raw model-typed text, at any depth — while the
        // keys (card labels) and non-sensitive arguments stay intact.
        let args = json!({
            "element_token": "s1:0",
            "x": 10,
            "url": "https://example.invalid/form",
            "text": "hunter2-secret",
            "value": "typed-value-123",
            "input": "raw-input-456",
            "Password": "parola-gizli-789",
            "nested": { "text": "nested-secret", "label": "keep-me" },
            "steps": [{ "value": "array-secret" }],
            "secret": "shared-mask-secret",
            "token": "shared-mask-token",
        });

        let masked = mask_computer_action_arguments(&args);
        let rendered = masked.to_string();
        for secret in [
            "hunter2-secret",
            "typed-value-123",
            "raw-input-456",
            "parola-gizli-789",
            "nested-secret",
            "array-secret",
            // SEC-MASK: the shared proto rule also masks the widened
            // `secret`/`token` segments natively — delegation, not a copy.
            "shared-mask-secret",
            "shared-mask-token",
        ] {
            assert!(
                !rendered.contains(secret),
                "raw value must be masked: {secret}"
            );
        }
        assert!(
            rendered.contains("•••"),
            "mask replaces the values: {rendered}"
        );

        // Labels and lengths stay visible; the mask carries the length.
        assert_eq!(masked["text"], json!("••• (masked length=14)"));
        assert!(masked.as_object().unwrap().contains_key("Password"));
        assert_eq!(masked["nested"]["label"], json!("keep-me"));
        // Non-sensitive arguments pass through untouched.
        assert_eq!(masked["element_token"], json!("s1:0"));
        assert_eq!(masked["x"], json!(10));
        assert_eq!(masked["url"], json!("https://example.invalid/form"));

        // Non-string sensitive values are masked without echoing them.
        let masked_number = mask_computer_action_arguments(&json!({ "password": 12345678 }));
        assert!(
            !masked_number.to_string().contains("12345678"),
            "numeric secret never echoes: {masked_number}"
        );

        // The caller's original arguments are untouched (dispatch keeps them).
        assert_eq!(args["text"], json!("hunter2-secret"));
    }

    #[tokio::test]
    async fn computer_action_approval_row_never_stores_raw_typed_text() {
        // F2 end to end: at Sor the approval is requested (and denied by
        // the harness approver) — the durable row the gate persists must
        // contain the mask, never the typed text, even though the form
        // gate would only refuse it later, after this row exists.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("masked_payload", approve).await;
        let ctx = env.ctx(ComputerPermissionLevel::Sor);

        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b1__browser_navigate",
                json!({
                    "text": "hunter2-secret",
                    "url": "https://example.invalid/form",
                    "element_token": "s1:0",
                }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "harness approver denies: {result:?}"
        );

        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, ApprovalKind::ComputerAction);
        let rendered = stored[0].payload.to_string();
        assert!(
            !rendered.contains("hunter2-secret"),
            "durable row must not store the raw text: {rendered}"
        );
        assert!(
            rendered.contains("•••"),
            "the mask is stored instead: {rendered}"
        );
        assert!(
            rendered.contains("text"),
            "the label stays on the card payload: {rendered}"
        );
        assert!(
            rendered.contains("https://example.invalid/form"),
            "non-sensitive arguments stay readable: {rendered}"
        );
    }

    struct RecordingTools {
        calls: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl kumo_provider::ExternalToolProvider for RecordingTools {
        async fn list_tools(&self) -> Vec<kumo_provider::ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(&self, name: &str, _args: serde_json::Value) -> anyhow::Result<String> {
            self.calls.lock().unwrap().push(name.to_string());
            Ok(format!("surface:{name}"))
        }
    }

    struct ComputerGateEnv {
        dir: PathBuf,
        gate: kumo_security::ApprovalGate,
        agent: AgentLoop,
        bot: kumo_proto::BotProfile,
        prompted: Arc<AtomicUsize>,
        approver: tokio::task::JoinHandle<()>,
    }

    impl ComputerGateEnv {
        async fn new(label: &str, approve: Arc<AtomicBool>) -> Self {
            Self::build(label, approve, true).await
        }

        /// Same harness, but the approver only counts prompts and
        /// never decides — the prompt stands until the gate's own
        /// deadline (or the test) resolves it. The O4 timeout tests
        /// need expiry, not a user click, to end the wait.
        async fn new_silent(label: &str) -> Self {
            Self::build(label, Arc::new(AtomicBool::new(false)), false).await
        }

        async fn build(label: &str, approve: Arc<AtomicBool>, respond: bool) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "kumo_agent_computer_gate_{label}_{}",
                uuid::Uuid::new_v4().simple()
            ));
            let workspace = dir.join("workspace");
            std::fs::create_dir_all(&workspace).unwrap();
            std::fs::create_dir_all(dir.join("plugins")).unwrap();

            let db = kumo_store::Db::open_in_memory().unwrap();
            let vault =
                kumo_security::Vault::open(dir.join("vault.json"), Some("test-key")).unwrap();
            let (event_tx, _) = broadcast::channel::<kumo_proto::EventEnvelope>(128);
            let gate = kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
            let plugins = kumo_hooks::PluginManager::new(
                dir.join("plugins"),
                db.clone(),
                vault.clone(),
                gate.clone(),
                event_tx.clone(),
            );
            let memory = kumo_memory::MemoryEngine::new(
                db.clone(),
                plugins.clone(),
                event_tx.clone(),
                kumo_memory::MemoryConfig::default(),
            );
            let bots = kumo_bots::BotManager::new(db.clone(), event_tx.clone());
            let bot = bots
                .create_bot(CreateBotRequest {
                    name: "Gate Bot".into(),
                    role: Some(BotRole::Primary),
                    provider: ProviderKind::OpenAiCompat,
                    model: "test-model".into(),
                    base_url: Some("http://localhost:11434/v1".into()),
                    provider_config: None,
                    system_prompt: "test".into(),
                    is_primary: Some(true),
                    enabled_plugins: Some(Vec::new()),
                    max_delegation_depth: Some(3),
                    appearance: None,
                    computer: None,
                })
                .await
                .unwrap();

            let agent = AgentLoop::new(
                db,
                vault,
                gate.clone(),
                plugins,
                memory,
                bots,
                event_tx.clone(),
                workspace,
                AgentConfig {
                    approval_wait_timeout: Duration::from_secs(10),
                    ..Default::default()
                },
            );

            let prompted = Arc::new(AtomicUsize::new(0));
            let mut rx = event_tx.subscribe();
            let approver_gate = gate.clone();
            let approver_prompted = prompted.clone();
            let approver = tokio::spawn(async move {
                while let Ok(env) = rx.recv().await {
                    if let EventKind::ApprovalRequested { approval } = env.kind {
                        if approval.kind == ApprovalKind::ComputerAction {
                            approver_prompted.fetch_add(1, Ordering::SeqCst);
                            if !respond {
                                continue;
                            }
                            let _ = approver_gate
                                .decide(
                                    &approval.id,
                                    DecideApprovalRequest {
                                        decision: if approve.load(Ordering::SeqCst) {
                                            kumo_proto::ApprovalDecision::Approve
                                        } else {
                                            kumo_proto::ApprovalDecision::Deny
                                        },
                                        decided_by: "tester".into(),
                                        reason: None,
                                        always: false,
                                    },
                                )
                                .await;
                        }
                    }
                }
            });

            Self {
                dir,
                gate,
                agent,
                bot,
                prompted,
                approver,
            }
        }

        fn ctx(&self, level: ComputerPermissionLevel) -> TurnContext {
            let mut bot = self.bot.clone();
            bot.computer = ComputerConfig {
                mode: ComputerMode::Browser,
                permission_level: level,
                mcp_servers: vec!["browser-b1".to_string()],
                ..Default::default()
            };
            TurnContext {
                bot_id: bot.id.clone(),
                bot,
                turn_id: "turn_computer_gate".into(),
                delegation_depth: 0,
                cancel: crate::CancelToken::default(),
                route_switches: Arc::new(Mutex::new(0)),
            }
        }

        async fn call(&self, ctx: &TurnContext, name: &str) -> (String, bool) {
            let outcome = self
                .agent
                .execute_single_tool(
                    ctx,
                    &ToolCallDto {
                        id: "c1".into(),
                        name: name.into(),
                        arguments: json!({}),
                    },
                )
                .await
                .expect("dispatch must not fail as an agent error");
            (outcome.text, outcome.is_error)
        }
    }

    impl Drop for ComputerGateEnv {
        fn drop(&mut self) {
            self.approver.abort();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn computer_action_gate_prompts_at_sor_and_siki_but_not_at_rahat() {
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("main", approve.clone()).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));

        let navigate = "mcp__browser-b1__browser_navigate";
        let snapshot = "mcp__browser-b1__browser_snapshot";

        // (a) Sor + deny: prompted as ComputerAction, provider never called.
        let ctx = env.ctx(ComputerPermissionLevel::Sor);
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(is_error, "denied call is a tool error: {out}");
        assert!(out.contains("denied"), "one-line denial: {out}");
        assert!(!out.contains('\n'), "one line: {out}");
        assert!(calls.lock().unwrap().is_empty(), "provider must not run");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, ApprovalKind::ComputerAction);

        // (b) Sor + approve: the call reaches the provider.
        approve.store(true, Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(!is_error, "approved call runs: {out}");
        assert_eq!(calls.lock().unwrap().as_slice(), [navigate]);
        assert_eq!(env.prompted.load(Ordering::SeqCst), 2);

        // (f) Read tools ask too at Sor: snapshot is denied before dispatch.
        approve.store(false, Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, snapshot).await;
        assert!(is_error && out.contains("denied"), "snapshot denied: {out}");
        assert_eq!(calls.lock().unwrap().len(), 1, "snapshot must not run");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 3);

        // Siki asks exactly like Sor (no invented read/write split).
        let ctx_siki = env.ctx(ComputerPermissionLevel::Siki);
        let (out, is_error) = env.call(&ctx_siki, navigate).await;
        assert!(is_error && out.contains("denied"), "siki denied: {out}");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 4);

        // (d) Forbidden tools are rejected before any approval is asked,
        // even with the approver set to approve.
        approve.store(true, Ordering::SeqCst);
        let (out, is_error) = env
            .call(&ctx, "mcp__browser-b1__browser_run_code_unsafe")
            .await;
        assert!(
            is_error && out.contains("forbidden"),
            "forbidden first: {out}"
        );
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            4,
            "a forbidden tool must never prompt"
        );

        // (e) Rahat: auto-allowed with no prompt row (the audit line's
        // fields, including `profile_kind`, are pinned by
        // `rahat_auto_allow_audit_line_carries_profile_kind` below).
        approve.store(false, Ordering::SeqCst);
        let ctx_rahat = env.ctx(ComputerPermissionLevel::Rahat);
        let (out, is_error) = env.call(&ctx_rahat, navigate).await;
        assert!(!is_error, "rahat auto-allows: {out}");
        assert_eq!(calls.lock().unwrap().len(), 2);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            4,
            "Rahat must not create an approval"
        );

        // (f) General MCP is untouched at Sor: no prompt, provider runs.
        let (out, is_error) = env.call(&ctx, "mcp__github__create_issue").await;
        assert!(!is_error, "github runs ungated: {out}");
        assert_eq!(calls.lock().unwrap().len(), 3);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            4,
            "general servers must not prompt"
        );

        // (g) Unattributable surface-claiming name end to end: the
        // surface gate rejects it before dispatch — the provider never
        // runs and no approval is asked (the pure verdict is pinned by
        // `computer_action_gate_decides_by_surface_and_level` above and
        // the rejection text by the `mcp_surface` unit tests).
        let calls_before = calls.lock().unwrap().len();
        let prompted_before = env.prompted.load(Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, "mcp__browser-a__evil__navigate").await;
        assert!(is_error, "unattributable name is rejected: {out}");
        assert!(
            out.contains("malformed"),
            "honest malformed-name rejection: {out}"
        );
        assert_eq!(
            calls.lock().unwrap().len(),
            calls_before,
            "provider must not run for an unattributable name"
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            prompted_before,
            "an unattributable name must never prompt"
        );
    }

    /// `Visit` sink collecting every recorded field as `name=value` —
    /// the same capture shape as `kumo-mcp`'s `resolution` tests.
    struct CaptureVisitor(Vec<String>);

    impl tracing::field::Visit for CaptureVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push(format!("{}={value}", field.name()));
        }
    }

    /// Minimal subscriber capturing every event, for audit-line assertions
    /// without a `tracing-subscriber` dependency or process-env mutation.
    struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for CaptureSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = CaptureVisitor(Vec::new());
            event.record(&mut visitor);
            if let Ok(mut events) = self.0.lock() {
                events.extend(visitor.0);
            }
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    #[tokio::test]
    async fn rahat_auto_allow_audit_line_carries_profile_kind() {
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("audit", approve).await;
        let navigate = "mcp__browser-b1__browser_navigate";
        let mut ctx = env.ctx(ComputerPermissionLevel::Rahat);
        ctx.bot.computer.browser_profile = BrowserProfileKind::Real;

        let events = Arc::new(Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(CaptureSubscriber(events.clone()));
        let result = env
            .agent
            .require_computer_action_approval(&ctx, navigate, json!({}))
            .await;
        drop(guard);

        assert!(
            matches!(result, Ok(Ok(()))),
            "Rahat auto-allows: {result:?}"
        );
        let captured = events.lock().unwrap().clone();
        let joined = captured.join(" ");
        for expected in [
            ctx.bot.id.as_str(),
            "server_id=browser-b1",
            "tool_name=mcp__browser-b1__browser_navigate",
            "permission_level=rahat",
            "decision=auto_allow",
            "profile_kind=real",
        ] {
            assert!(
                joined.contains(expected),
                "audit capture must contain {expected:?}: {captured:?}"
            );
        }
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            0,
            "the audited auto-allow must not create an approval"
        );
    }

    #[tokio::test]
    async fn seeded_stored_policy_never_skips_the_computer_action_prompt() {
        let approve = Arc::new(AtomicBool::new(true));
        let env = ComputerGateEnv::new("seeded_policy", approve.clone()).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));

        let navigate = "mcp__browser-b1__browser_navigate";
        let ctx = env.ctx(ComputerPermissionLevel::Sor);

        // Seed a patternless (permits-everything) durable policy for the
        // exact tool. First prove the seed is live — the same candidate
        // the manual-policy consult would use (`policy_candidate` of the
        // computer payload is empty) — so a skip would be visible if the
        // ComputerAction exclusion at the gate regressed.
        env.agent
            .set_tool_policy(Some(&ctx.bot.id), navigate, "always", None)
            .await
            .unwrap();
        assert!(
            env.agent.tool_policy_allows(&ctx, navigate, "").await,
            "seeded patternless policy must be live for this bot/tool"
        );

        // Approved at the gate: the call still prompts (prompted=1) and
        // only then reaches the provider.
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(!is_error, "approved call runs: {out}");
        assert_eq!(calls.lock().unwrap().as_slice(), [navigate]);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            1,
            "a stored policy must not skip the first prompt"
        );

        // Second identical call asks again — an "always" outcome on the
        // first can never skip a later ComputerAction prompt.
        approve.store(false, Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(
            is_error && out.contains("denied"),
            "second call denied: {out}"
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "every ComputerAction call re-asks despite the seeded policy"
        );
        assert_eq!(
            calls.lock().unwrap().len(),
            1,
            "the denied second call must not reach the provider"
        );
    }

    #[test]
    fn approval_wait_deadline_maps_kinds_and_timeouts() {
        let fallback = Duration::from_secs(300);
        // ComputerAction: the bot's own snapshot rules — `None` is an
        // indefinite wait (no deadline at all), a value is that many
        // seconds.
        assert_eq!(
            approval_wait_deadline(ApprovalKind::ComputerAction, None, fallback),
            None,
            "indefinite computer wait has no deadline"
        );
        assert_eq!(
            approval_wait_deadline(ApprovalKind::ComputerAction, Some(60), fallback),
            Some(Duration::from_secs(60))
        );
        // Every other kind keeps the loop-wide fallback untouched,
        // whatever the computer setting says.
        for kind in [
            ApprovalKind::ShellExec,
            ApprovalKind::FsWrite,
            ApprovalKind::PluginPermission,
            ApprovalKind::Custom,
        ] {
            for secs in [None, Some(60)] {
                assert_eq!(
                    approval_wait_deadline(kind, secs, fallback),
                    Some(fallback),
                    "{kind:?} with computer timeout {secs:?} keeps the fallback"
                );
            }
        }
    }

    #[test]
    fn approval_timeout_denial_line_is_honest_and_single_line() {
        let line = approval_timeout_denial(60, "apr_x");
        assert_eq!(
            line,
            "onay zaman aşımı (60 sn) — işlem reddedildi (approval_id=apr_x)"
        );
        assert!(!line.contains('\n'), "one line, like every denial: {line}");
    }

    #[tokio::test]
    async fn computer_action_approval_timeout_denies_and_records_the_decision() {
        // O4 end to end: nobody answers the prompt, so the bot's own
        // finite timeout ends the wait as a recorded denial — the
        // caller gets the honest one-liner, never a dispatch.
        let env = ComputerGateEnv::new_silent("timeout").await;
        let mut ctx = env.ctx(ComputerPermissionLevel::Sor);
        // 1 sn instead of the store minimum (5 sn): the gate takes the
        // config snapshot as-is; range validation is the store's job.
        ctx.bot.computer.approval_timeout_secs = Some(1);

        let result = env
            .agent
            .require_computer_action_approval(&ctx, "mcp__browser-b1__browser_navigate", json!({}))
            .await;
        match &result {
            Ok(Err(text)) => {
                assert!(text.contains("zaman aşımı"), "honest timeout text: {text}");
                assert!(text.contains("1 sn"), "the waited span is named: {text}");
                assert!(text.contains("reddedildi"), "denied, not expired: {text}");
                assert!(!text.contains('\n'), "one line: {text}");
            }
            other => panic!("timeout must resolve as a denial, got {other:?}"),
        }
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);

        // The audit trail: one row, Denied (not Expired), decided by
        // the timeout itself.
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, ApprovalKind::ComputerAction);
        assert_eq!(
            stored[0].status,
            ApprovalStatus::Denied,
            "expiry records a denial through decide, not an expire"
        );
        assert_eq!(
            stored[0].decided_by.as_deref(),
            Some("approval_timeout"),
            "the row names what denied it"
        );
    }

    #[tokio::test]
    async fn late_decision_after_approval_timeout_replays_the_denial() {
        // First winner keeps the row: a user decision landing after
        // the timeout is an idempotent replay of the denial — it can
        // neither flip the outcome nor mint a durable grant.
        let env = ComputerGateEnv::new_silent("timeout_replay").await;
        let mut ctx = env.ctx(ComputerPermissionLevel::Sor);
        ctx.bot.computer.approval_timeout_secs = Some(1);

        let result = env
            .agent
            .require_computer_action_approval(&ctx, "mcp__browser-b1__browser_navigate", json!({}))
            .await;
        assert!(
            matches!(&result, Ok(Err(text)) if text.contains("zaman aşımı")),
            "the wait ended by timeout: {result:?}"
        );

        let stored = env.gate.list(None).await.unwrap();
        let resp = env
            .gate
            .decide(
                &stored[0].id,
                DecideApprovalRequest {
                    decision: kumo_proto::ApprovalDecision::Approve,
                    decided_by: "late-user".into(),
                    reason: None,
                    always: true,
                },
            )
            .await
            .unwrap();
        assert!(
            resp.idempotent_replay,
            "late decide replays the timeout denial"
        );
        assert_eq!(resp.approval.status, ApprovalStatus::Denied);
        assert!(!resp.always, "a replay never creates a durable grant");
        assert_eq!(
            resp.approval.decided_by.as_deref(),
            Some("approval_timeout")
        );
    }

    #[tokio::test]
    async fn finite_approval_timeout_still_allows_a_prompt_approval() {
        // A finite timeout only bounds the wait; a decision inside
        // the window resolves exactly as before.
        let env = ComputerGateEnv::new("finite_ok", Arc::new(AtomicBool::new(true))).await;
        let mut ctx = env.ctx(ComputerPermissionLevel::Sor);
        ctx.bot.computer.approval_timeout_secs = Some(60);

        let result = env
            .agent
            .require_computer_action_approval(&ctx, "mcp__browser-b1__browser_navigate", json!({}))
            .await;
        assert!(
            matches!(result, Ok(Ok(()))),
            "prompt approval runs: {result:?}"
        );
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
    }
}
