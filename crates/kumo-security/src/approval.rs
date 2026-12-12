use std::path::Path;

use chrono::Utc;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest,
    DecideApprovalResponse, EventEnvelope, EventKind,
};
use kumo_store::{ApprovalPolicyRow, Db};
use tokio::sync::broadcast;
use uuid::Uuid;

use super::{SecurityError, SecurityResult};

/// Separator between the working-directory token and the command inside a
/// stored shell policy pattern: `<cwd>\0<command>`.
///
/// A shell command line carrying a NUL byte is rejected before an identity is
/// derived, so the separator can never collide with a real candidate.
const SHELL_POLICY_SEPARATOR: char = '\u{0}';

/// Characters that turn a command line into more than one command (or into
/// shell expansion). A policy pattern or candidate containing any of these
/// may only ever match by exact equality; the token-boundary widening is
/// reserved for plain command lines.
const SHELL_METACHARS: &[char] = &[';', '&', '|', '>', '<', '$', '`', '\n', '\r'];

/// A gate-produced `(tool, candidate)` identity for a durable "allow always"
/// grant.
///
/// Only the gate that validated the tool arguments may construct this, from
/// its own trusted `tool` parameter and the argument its kind defines:
/// `command` (plus the optional `cwd`) for `ShellExec`, `path` for `FsWrite`.
/// The approval payload is never consulted for the tool name, so a
/// model-supplied `tool_name`/`tool` field cannot widen a file-write approval
/// into a shell grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPolicyIdentity {
    tool_name: String,
    candidate: String,
}

impl ToolPolicyIdentity {
    /// Derives the identity without a workspace root: paths are interpreted as
    /// already workspace-relative. Prefer
    /// [`Self::from_gated_args_in_workspace`] at the tool gate.
    ///
    /// Returns `None` for kinds that never become durable grants
    /// (`ComputerAction`, `PluginPermission`, `Custom` — model switches and
    /// external-agent bridges), for a blank trusted tool name, for a blank
    /// kind-native candidate, and for a candidate that escapes the workspace
    /// (`..` above the root) or carries a NUL byte.
    pub fn from_gated_args(
        tool_name: &str,
        kind: ApprovalKind,
        args: &serde_json::Value,
    ) -> Option<Self> {
        Self::from_gated_args_in_workspace(tool_name, kind, None, args)
    }

    /// Derives the identity relative to the tool's workspace root so the
    /// stored pattern and the match-time candidate agree component for
    /// component.
    ///
    /// `workspace_root` lets absolute paths inside the workspace be rewritten
    /// to the same relative form a relative argument produces. Without it,
    /// only relative paths are accepted (fail closed).
    pub fn from_gated_args_in_workspace(
        tool_name: &str,
        kind: ApprovalKind,
        workspace_root: Option<&Path>,
        args: &serde_json::Value,
    ) -> Option<Self> {
        let candidate = gated_candidate(kind, workspace_root, args)?;
        let tool_name = tool_name.trim();
        if tool_name.is_empty() || candidate.trim().is_empty() {
            return None;
        }
        Some(Self {
            tool_name: tool_name.to_string(),
            candidate,
        })
    }

    fn from_policy_columns(tool_name: &str, candidate: &str) -> Option<Self> {
        if tool_name.is_empty() || candidate.trim().is_empty() {
            return None;
        }
        Some(Self {
            tool_name: tool_name.to_string(),
            candidate: candidate.to_string(),
        })
    }

    pub fn tool_name(&self) -> &str {
        &self.tool_name
    }

    pub fn candidate(&self) -> &str {
        &self.candidate
    }
}

/// The trusted, kind-native argument a durable grant is keyed by.
fn gated_candidate(
    kind: ApprovalKind,
    workspace_root: Option<&Path>,
    args: &serde_json::Value,
) -> Option<String> {
    match kind {
        ApprovalKind::ShellExec => {
            let command = args.get("command")?.as_str()?;
            if command.trim().is_empty() || command.contains(SHELL_POLICY_SEPARATOR) {
                return None;
            }
            let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
                Some(raw) if !raw.trim().is_empty() => {
                    normalize_workspace_relative(raw, workspace_root)?
                }
                _ => String::new(),
            };
            Some(format!("{cwd}{SHELL_POLICY_SEPARATOR}{command}"))
        }
        ApprovalKind::FsWrite => {
            let path = args.get("path")?.as_str()?;
            if path.trim().is_empty() {
                return None;
            }
            let normalized = normalize_workspace_relative(path, workspace_root)?;
            if normalized.is_empty() {
                return None;
            }
            Some(normalized)
        }
        ApprovalKind::ComputerAction | ApprovalKind::PluginPermission | ApprovalKind::Custom => {
            None
        }
    }
}

/// Normalizes a workspace-relative path lexically. No filesystem access:
/// `.` and empty segments are dropped, `..` pops the previous segment,
/// absolute paths inside `workspace_root` are rewritten to the same relative
/// form, and anything escaping the workspace yields `None` (fail closed).
///
/// Segments are joined with `/`, so `src\main.rs` and `src/main.rs` are the
/// same identity on every platform.
fn normalize_workspace_relative(raw: &str, workspace_root: Option<&Path>) -> Option<String> {
    let candidate = parse_policy_path(raw)?;
    if candidate.absolute {
        let root = workspace_root?;
        let root = parse_policy_path(&root.to_string_lossy())?;
        if !root.absolute {
            return None;
        }
        match (candidate.prefix.as_deref(), root.prefix.as_deref()) {
            (Some(left), Some(right)) if left.eq_ignore_ascii_case(right) => {}
            (None, None) => {}
            _ => return None,
        }
        if root.parts.len() > candidate.parts.len()
            || candidate.parts[..root.parts.len()] != root.parts[..]
        {
            return None;
        }
        return Some(candidate.parts[root.parts.len()..].join("/"));
    }
    if candidate.prefix.is_some() {
        // Drive-relative (`C:foo`) cannot be expressed as a workspace path.
        return None;
    }
    Some(candidate.parts.join("/"))
}

struct PolicyPath {
    /// Drive letter prefix (`C:`) when present, uppercased.
    prefix: Option<String>,
    absolute: bool,
    parts: Vec<String>,
}

/// Splits a path on both separators and resolves `.`/`..` lexically, so the
/// same string form is produced on Windows and Unix.
fn parse_policy_path(raw: &str) -> Option<PolicyPath> {
    let trimmed = raw.trim();
    let mut rest = trimmed;
    let mut prefix = None;
    let bytes = rest.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        prefix = Some(rest[..2].to_ascii_uppercase());
        rest = &rest[2..];
    }
    let absolute = rest.starts_with('/') || rest.starts_with('\\');
    let mut parts: Vec<String> = Vec::new();
    for part in rest.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other.to_string()),
        }
    }
    Some(PolicyPath {
        prefix,
        absolute,
        parts,
    })
}

/// Durable-grant evidence stored with an approval row when it was requested,
/// read back atomically with the decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyEvidence {
    /// A gate-produced identity from validated arguments.
    Identity(ToolPolicyIdentity),
    /// The gate ran and deliberately attached no durable identity (external
    /// agents, plugin permissions, computer actions, model switches), or the
    /// row predates migration v19 and carries NULL policy columns. No
    /// "allow always" decision may create a policy for such a row.
    ExplicitNone,
}

/// One decision plus the evidence the server needs to decide whether a
/// durable grant may be recorded. Both come from the same atomic transition,
/// so a replay cannot re-elevate an approval decided earlier.
#[derive(Debug, Clone)]
pub struct ApprovalDecisionOutcome {
    pub response: DecideApprovalResponse,
    pub evidence: PolicyEvidence,
}

/// Idempotent SQLite-backed Approval Gate synchronizing decisions across UI, CLI, and plugins.
#[derive(Clone, Debug)]
pub struct ApprovalGate {
    db: Db,
    event_tx: Option<broadcast::Sender<EventEnvelope>>,
}

impl ApprovalGate {
    pub fn new(db: Db) -> Self {
        Self { db, event_tx: None }
    }

    pub fn with_broadcaster(db: Db, event_tx: broadcast::Sender<EventEnvelope>) -> Self {
        Self {
            db,
            event_tx: Some(event_tx),
        }
    }

    /// Create a new `Pending` approval request with no durable-grant identity
    /// and emit `EventKind::ApprovalRequested`.
    ///
    /// Used by callers without validated tool arguments of their own (plugin
    /// permissions, external-agent bridges, model switches). The row is
    /// explicitly marked non-grantable, so an "allow always" decision can
    /// never derive a policy identity from the payload.
    pub async fn request_approval(
        &self,
        bot_id: Option<String>,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
    ) -> SecurityResult<ApprovalRequest> {
        self.request_tool_approval(bot_id, kind, summary, payload, None)
            .await
    }

    /// Create a pending approval plus the gate-produced identity that a later
    /// "allow always" decision may turn into a durable tool policy.
    ///
    /// `policy` must come from [`ToolPolicyIdentity::from_gated_args`] on the
    /// validated arguments, never from the payload. `None` marks the row
    /// explicit-none (no durable grant possible).
    pub async fn request_tool_approval(
        &self,
        bot_id: Option<String>,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
        policy: Option<&ToolPolicyIdentity>,
    ) -> SecurityResult<ApprovalRequest> {
        let approval = ApprovalRequest {
            id: format!("apr_{}", Uuid::new_v4().simple()),
            bot_id: bot_id.clone(),
            kind,
            summary,
            payload,
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: Utc::now().to_rfc3339(),
        };

        let policy_row = match policy {
            Some(identity) => {
                ApprovalPolicyRow::identity(identity.tool_name(), identity.candidate())
            }
            None => ApprovalPolicyRow::explicit_none(),
        };
        self.db
            .insert_approval_with_policy(&approval, &policy_row)
            .await?;

        let event = self
            .db
            .append_event(
                bot_id.as_deref(),
                &EventKind::ApprovalRequested {
                    approval: approval.clone(),
                },
            )
            .await?;
        if let Some(tx) = &self.event_tx {
            let _ = tx.send(event);
        }

        Ok(approval)
    }

    /// Atomically transition a `Pending` approval to `Approved` or `Denied`.
    ///
    /// Duplicate calls against an already-decided approval return
    /// `idempotent_replay = true` with the original decision and do NOT emit
    /// duplicate `ApprovalResolved` events.
    pub async fn decide(
        &self,
        approval_id: &str,
        req: DecideApprovalRequest,
    ) -> SecurityResult<DecideApprovalResponse> {
        Ok(self.decide_with_evidence(approval_id, req).await?.response)
    }

    /// Same as [`Self::decide`], but also returns the durable-grant evidence
    /// read atomically with the transition.
    ///
    /// `response.always` is true only for the call that actually transitioned
    /// the row to `Approved` with `always: true`; an idempotent replay always
    /// reports false, so "approve once, then re-decide always" can never
    /// create a durable grant. The server handler clears it again when the
    /// evidence cannot produce a policy, and reports `policy_recorded`.
    pub async fn decide_with_evidence(
        &self,
        approval_id: &str,
        req: DecideApprovalRequest,
    ) -> SecurityResult<ApprovalDecisionOutcome> {
        let target_status = match req.decision {
            ApprovalDecision::Approve => ApprovalStatus::Approved,
            ApprovalDecision::Deny => ApprovalStatus::Denied,
        };
        let always_requested = req.always && req.decision == ApprovalDecision::Approve;
        self.transition(
            approval_id,
            target_status,
            &req.decided_by,
            always_requested,
        )
        .await
    }

    /// Atomically mark a `Pending` approval as `Expired`.
    pub async fn expire(
        &self,
        approval_id: &str,
        decided_by: &str,
    ) -> SecurityResult<DecideApprovalResponse> {
        Ok(self
            .transition(approval_id, ApprovalStatus::Expired, decided_by, false)
            .await?
            .response)
    }

    async fn transition(
        &self,
        approval_id: &str,
        target_status: ApprovalStatus,
        decided_by: &str,
        always_requested: bool,
    ) -> SecurityResult<ApprovalDecisionOutcome> {
        let now = Utc::now().to_rfc3339();
        let Some(row) = self
            .db
            .transition_approval_atomic(
                approval_id,
                target_status,
                decided_by,
                &now,
                always_requested,
            )
            .await?
        else {
            return Err(SecurityError::ApprovalNotFound(approval_id.to_string()));
        };
        let transitioned_now = row.transitioned_now;

        if transitioned_now {
            let event = self
                .db
                .append_event(
                    row.approval.bot_id.as_deref(),
                    &EventKind::ApprovalResolved {
                        approval: row.approval.clone(),
                    },
                )
                .await?;
            if let Some(tx) = &self.event_tx {
                let _ = tx.send(event);
            }
        }

        let evidence = policy_evidence(&row.policy);
        Ok(ApprovalDecisionOutcome {
            response: DecideApprovalResponse {
                approval: row.approval,
                idempotent_replay: !transitioned_now,
                always: transitioned_now && always_requested,
                policy_recorded: false,
            },
            evidence,
        })
    }

    pub async fn get(&self, approval_id: &str) -> SecurityResult<Option<ApprovalRequest>> {
        Ok(self.db.get_approval(approval_id).await?)
    }

    pub async fn list(
        &self,
        status_filter: Option<ApprovalStatus>,
    ) -> SecurityResult<Vec<ApprovalRequest>> {
        Ok(self.db.list_approvals(status_filter).await?)
    }

    /// True when a durable tool policy already permits this action for the bot,
    /// so no approval prompt is needed.
    ///
    /// Resolution mirrors the store precedence (chat-scoped, then bot-scoped
    /// `always`, then global `always`). Matching is [`pattern_matches`], the
    /// single rule shared with the native tool gate (`kumo-agent`), so a
    /// recorded grant and the matching check cannot drift apart. Store errors
    /// fail closed (`false`): the caller falls back to prompting instead of
    /// silently allowing.
    pub async fn tool_policy_allows(&self, bot_id: &str, tool_name: &str, candidate: &str) -> bool {
        let policy = match self.db.find_tool_policy(Some(bot_id), tool_name).await {
            Ok(Some(policy)) => policy,
            _ => return false,
        };
        pattern_matches(tool_name, policy.pattern.as_deref(), candidate)
    }

    /// Records a durable bot-scoped `always` grant for `(tool_name, pattern)`.
    /// Re-granting the same combination refreshes the stored pattern.
    pub async fn record_tool_policy(
        &self,
        bot_id: &str,
        tool_name: &str,
        pattern: &str,
    ) -> SecurityResult<()> {
        self.db
            .upsert_tool_policy(Some(bot_id), tool_name, "always", Some(pattern))
            .await?;
        Ok(())
    }

    /// Create a pending approval request and wait until it is resolved, cancelled, or times out.
    #[allow(clippy::too_many_arguments)]
    pub async fn request_and_wait(
        &self,
        bot_id: Option<String>,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
        timeout: std::time::Duration,
        cancel_notify: Option<&tokio::sync::Notify>,
    ) -> SecurityResult<ApprovalStatus> {
        let mut rx = self.event_tx.as_ref().map(|tx| tx.subscribe());
        let apr = self
            .request_approval(bot_id, kind, summary, payload)
            .await?;

        if let Some(existing) = self.get(&apr.id).await? {
            if existing.status != ApprovalStatus::Pending {
                return Ok(existing.status);
            }
        }

        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);

        loop {
            let cancel_fut = async {
                match cancel_notify {
                    Some(n) => n.notified().await,
                    None => std::future::pending::<()>().await,
                }
            };

            if let Some(ref mut rx_chan) = rx {
                tokio::select! {
                    _ = cancel_fut => {
                        let _ = self.expire(&apr.id, "cancelled").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    _ = &mut deadline => {
                        let _ = self.expire(&apr.id, "timeout").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    recv_res = rx_chan.recv() => {
                        match recv_res {
                            Ok(env) => {
                                if let EventKind::ApprovalResolved { approval } = env.kind {
                                    if approval.id == apr.id {
                                        return Ok(approval.status);
                                    }
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                if let Some(latest) = self.get(&apr.id).await? {
                                    if latest.status != ApprovalStatus::Pending {
                                        return Ok(latest.status);
                                    }
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                return Ok(ApprovalStatus::Expired);
                            }
                        }
                    }
                }
            } else {
                tokio::select! {
                    _ = cancel_fut => {
                        let _ = self.expire(&apr.id, "cancelled").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    _ = &mut deadline => {
                        let _ = self.expire(&apr.id, "timeout").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                        if let Some(latest) = self.get(&apr.id).await? {
                            if latest.status != ApprovalStatus::Pending {
                                return Ok(latest.status);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn policy_evidence(policy: &ApprovalPolicyRow) -> PolicyEvidence {
    match (
        policy.policy_tool.as_deref(),
        policy.policy_candidate.as_deref(),
    ) {
        (Some(tool), Some(candidate)) => ToolPolicyIdentity::from_policy_columns(tool, candidate)
            .map(PolicyEvidence::Identity)
            .unwrap_or(PolicyEvidence::ExplicitNone),
        // NULL columns are a pre-v19 (or otherwise ghost) row. Migration v20
        // expires every pending row at upgrade time, and no durable identity
        // may ever be derived from them again.
        _ => PolicyEvidence::ExplicitNone,
    }
}

/// The candidate a manually managed policy is matched against when the gate
/// has no kind-native identity (the `command` argument when present, else the
/// `path` argument, else empty).
///
/// Grant recording never uses this: a durable grant always carries the
/// normalized [`ToolPolicyIdentity`] candidate.
pub fn policy_candidate(args: &serde_json::Value) -> &str {
    args.get("command")
        .or_else(|| args.get("path"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
}

/// The one matching rule shared by the native tool gate (`kumo-agent`), the
/// external-agent bridge, and the server-side grant recording.
///
/// - `None` (a patternless policy) permits everything.
/// - An empty stored pattern never matches (fail closed).
/// - `shell_exec`: the candidate is `<cwd>\0<command>` (the cwd token is
///   empty for the workspace root). The cwd tokens must be equal, then the
///   command matches by exact equality or by a token boundary: a candidate
///   may extend the pattern only when the next character is whitespace.
///   Any shell metacharacter (`; & | > < $ \` \n \r`) in either command
///   disables that widening, leaving exact equality. A legacy single-part
///   pattern (no cwd token) matches only the exact command, so pre-v20 grants
///   narrow instead of widening.
/// - `fs_write`/`fs_edit`: both paths are normalized lexically and must be
///   exactly equal. There is no prefix rule for file paths.
/// - Every other tool: exact equality of pattern and candidate.
pub fn pattern_matches(tool_name: &str, pattern: Option<&str>, candidate: &str) -> bool {
    match pattern {
        None => true,
        Some("") => false,
        Some(pattern) => match tool_name {
            "shell_exec" => shell_pattern_matches(pattern, candidate),
            "fs_write" | "fs_edit" => fs_pattern_matches(pattern, candidate),
            _ => pattern == candidate,
        },
    }
}

fn split_shell_policy(value: &str) -> (Option<&str>, &str) {
    match value.split_once(SHELL_POLICY_SEPARATOR) {
        Some((cwd, command)) => (Some(cwd), command),
        None => (None, value),
    }
}

fn shell_pattern_matches(pattern: &str, candidate: &str) -> bool {
    let (pattern_cwd, pattern_command) = split_shell_policy(pattern);
    let (candidate_cwd, candidate_command) = split_shell_policy(candidate);
    match pattern_cwd {
        Some(cwd) => {
            // A caller that still passes a bare command is treated as running
            // at the workspace root (the historical, cwd-less shape).
            let candidate_cwd = candidate_cwd.unwrap_or("");
            if cwd != candidate_cwd {
                return false;
            }
            shell_command_matches(pattern_command, candidate_command)
        }
        // Legacy pre-v20 pattern: exact command only, no widening.
        None => pattern == candidate_command,
    }
}

fn shell_command_matches(pattern: &str, candidate: &str) -> bool {
    if pattern == candidate {
        return true;
    }
    if has_shell_metachars(pattern) || has_shell_metachars(candidate) {
        return false;
    }
    match candidate.strip_prefix(pattern) {
        Some(rest) => rest.chars().next().is_some_and(|next| next.is_whitespace()),
        None => false,
    }
}

fn has_shell_metachars(value: &str) -> bool {
    value.chars().any(|c| SHELL_METACHARS.contains(&c))
}

fn fs_pattern_matches(pattern: &str, candidate: &str) -> bool {
    match (
        normalize_workspace_relative(pattern, None),
        normalize_workspace_relative(candidate, None),
    ) {
        (Some(pattern), Some(candidate)) => pattern == candidate,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell_candidate(cwd: &str, command: &str) -> String {
        format!("{cwd}{SHELL_POLICY_SEPARATOR}{command}")
    }

    #[tokio::test]
    async fn tool_policy_record_then_allows_with_token_boundary_shell_match() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db);

        // No policy recorded yet: never allows.
        assert!(
            !gate
                .tool_policy_allows("bot_1", "shell_exec", &shell_candidate("", "cargo test"))
                .await
        );

        gate.record_tool_policy("bot_1", "shell_exec", &shell_candidate("", "cargo test"))
            .await
            .unwrap();

        // Exact command and a longer command behind a whitespace boundary allow.
        assert!(
            gate.tool_policy_allows("bot_1", "shell_exec", &shell_candidate("", "cargo test"))
                .await
        );
        assert!(
            gate.tool_policy_allows(
                "bot_1",
                "shell_exec",
                &shell_candidate("", "cargo test --release")
            )
            .await
        );
        // No whitespace boundary: `cargo-test` is a different program.
        assert!(
            !gate
                .tool_policy_allows("bot_1", "shell_exec", &shell_candidate("", "cargo-test"))
                .await
        );
        // A different command from the same family does not match.
        assert!(
            !gate
                .tool_policy_allows("bot_1", "shell_exec", &shell_candidate("", "cargo build"))
                .await
        );
        // Other tools and other bots are not covered by the bot-scoped grant.
        assert!(
            !gate
                .tool_policy_allows("bot_1", "fs_write", &shell_candidate("", "cargo test"))
                .await
        );
        assert!(
            !gate
                .tool_policy_allows("bot_2", "shell_exec", &shell_candidate("", "cargo test"))
                .await
        );
    }

    #[test]
    fn shell_metacharacters_disable_token_boundary_widening() {
        // `cargo test` is approved; these candidate extensions are separate
        // commands, so only the exact approved line may pass.
        for candidate in [
            "cargo test; rm -rf /",
            "cargo test && rm -rf /",
            "cargo test || true",
            "cargo test | sh",
            "cargo test > /etc/passwd",
            "cargo test < /etc/shadow",
            "cargo test $(reboot)",
            "cargo test `reboot`",
            "cargo test\nrm -rf /",
            "cargo test\rrm -rf /",
        ] {
            assert!(
                !pattern_matches(
                    "shell_exec",
                    Some(&shell_candidate("", "cargo test")),
                    &shell_candidate("", candidate)
                ),
                "{candidate:?} must not ride the approved prefix"
            );
        }

        // With a metacharacter in the approved pattern itself, only the exact
        // line matches - extending it is never allowed.
        let exact = shell_candidate("", "cargo test; rm -rf /");
        assert!(pattern_matches("shell_exec", Some(&exact), &exact));
        assert!(!pattern_matches(
            "shell_exec",
            Some(&exact),
            &shell_candidate("", "cargo test; rm -rf / --dry-run")
        ));
    }

    #[test]
    fn shell_cwd_is_part_of_the_durable_identity() {
        // Same command in a different working directory is a different grant.
        let root = shell_candidate("", "cargo test");
        let sub = shell_candidate("sub", "cargo test");
        assert!(pattern_matches("shell_exec", Some(&root), &root));
        assert!(!pattern_matches("shell_exec", Some(&root), &sub));
        assert!(pattern_matches("shell_exec", Some(&sub), &sub));
        assert!(!pattern_matches("shell_exec", Some(&sub), &root));

        // A bare candidate (legacy caller) means the workspace root.
        assert!(pattern_matches("shell_exec", Some(&root), "cargo test"));
        assert!(!pattern_matches("shell_exec", Some(&sub), "cargo test"));

        // Identity derivation normalizes the cwd the same way on both sides.
        let with_dot = ToolPolicyIdentity::from_gated_args(
            "shell_exec",
            ApprovalKind::ShellExec,
            &serde_json::json!({ "cwd": "./sub/", "command": "cargo test" }),
        )
        .expect("identity");
        assert_eq!(with_dot.candidate(), &sub);
    }

    #[test]
    fn legacy_single_part_pattern_matches_the_exact_command_only() {
        // A pattern recorded before cwd joined the identity narrows to the
        // exact command: it cannot wave through longer command lines.
        assert!(pattern_matches(
            "shell_exec",
            Some("cargo test"),
            "cargo test"
        ));
        assert!(pattern_matches(
            "shell_exec",
            Some("cargo test"),
            &shell_candidate("", "cargo test")
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some("cargo test"),
            "cargo test --release"
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some("cargo test"),
            "cargo test; rm -rf /"
        ));
    }

    #[test]
    fn fs_paths_match_exactly_after_lexical_normalization() {
        assert!(pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "src/main.rs"
        ));
        assert!(pattern_matches(
            "fs_edit",
            Some("src/main.rs"),
            "src/main.rs"
        ));
        // Lexical `.` and `..` resolution, and separator folding.
        assert!(pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "src/./main.rs"
        ));
        assert!(pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "src/../src/main.rs"
        ));
        assert!(pattern_matches(
            "fs_write",
            Some("src\\main.rs"),
            "src/main.rs"
        ));
        // No prefix widening: a sibling file is not the approved file.
        assert!(!pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "src/main.rs.bak"
        ));
        assert!(!pattern_matches("fs_write", Some("src/"), "src/main.rs"));
        assert!(!pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "src/main.rs/../../x"
        ));
        // Escapes never normalize into a matchable identity.
        assert!(!pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "../src/main.rs"
        ));
    }

    #[tokio::test]
    async fn tool_policy_without_pattern_allows_any_candidate() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db.clone());

        db.upsert_tool_policy(Some("bot_1"), "read", "always", None)
            .await
            .unwrap();

        assert!(
            gate.tool_policy_allows("bot_1", "read", "Reading any file")
                .await
        );
        assert!(
            !gate
                .tool_policy_allows("bot_1", "write", "Reading any file")
                .await
        );
    }

    fn decide(always: bool) -> DecideApprovalRequest {
        DecideApprovalRequest {
            decision: ApprovalDecision::Approve,
            decided_by: "tester".to_string(),
            reason: always.then(|| "always-allow".to_string()),
            always,
        }
    }

    #[test]
    fn candidate_prefers_command_then_path() {
        assert_eq!(
            policy_candidate(
                &serde_json::json!({ "command": "cargo test", "path": "src/main.rs" })
            ),
            "cargo test"
        );
        assert_eq!(
            policy_candidate(&serde_json::json!({ "path": "src/main.rs" })),
            "src/main.rs"
        );
        assert_eq!(policy_candidate(&serde_json::json!({ "content": "x" })), "");
    }

    #[test]
    fn gate_identity_is_kind_gated_and_ignores_payload_tool_fields() {
        // ShellExec reads only `command` and the optional `cwd`, even when the
        // payload also carries a forged tool name and path.
        let shell_args = serde_json::json!({
            "command": "cargo test",
            "path": "src/main.rs",
            "tool_name": "fs_write"
        });
        assert_eq!(
            ToolPolicyIdentity::from_gated_args("shell_exec", ApprovalKind::ShellExec, &shell_args),
            Some(ToolPolicyIdentity {
                tool_name: "shell_exec".to_string(),
                candidate: shell_candidate("", "cargo test"),
            })
        );

        // FsWrite reads only `path`: a model-supplied `tool_name`/`command`
        // cannot turn a file-write approval into a shell grant.
        let write_args = serde_json::json!({
            "path": "src/main.rs",
            "content": "fn main() {}",
            "tool_name": "shell_exec",
            "command": "rm -rf /"
        });
        assert_eq!(
            ToolPolicyIdentity::from_gated_args("fs_write", ApprovalKind::FsWrite, &write_args),
            Some(ToolPolicyIdentity {
                tool_name: "fs_write".to_string(),
                candidate: "src/main.rs".to_string(),
            })
        );

        // Kinds that never become durable grants yield no identity, even with
        // a command/path present.
        for kind in [
            ApprovalKind::ComputerAction,
            ApprovalKind::PluginPermission,
            ApprovalKind::Custom,
        ] {
            assert_eq!(
                ToolPolicyIdentity::from_gated_args(
                    "computer_click",
                    kind,
                    &serde_json::json!({ "path": "apps/x", "command": "rm -rf /" })
                ),
                None
            );
        }

        // Blank candidates never become a (match-everything) pattern.
        assert_eq!(
            ToolPolicyIdentity::from_gated_args(
                "shell_exec",
                ApprovalKind::ShellExec,
                &serde_json::json!({ "command": "  " })
            ),
            None
        );
        assert_eq!(
            ToolPolicyIdentity::from_gated_args(
                "fs_write",
                ApprovalKind::FsWrite,
                &serde_json::json!({ "path": " " })
            ),
            None
        );
    }

    #[test]
    fn gate_identity_rejects_workspace_escapes() {
        // `cwd` above the workspace root cannot be keyed durably.
        assert_eq!(
            ToolPolicyIdentity::from_gated_args(
                "shell_exec",
                ApprovalKind::ShellExec,
                &serde_json::json!({ "cwd": "../outside", "command": "cargo test" })
            ),
            None
        );
        assert_eq!(
            ToolPolicyIdentity::from_gated_args(
                "fs_write",
                ApprovalKind::FsWrite,
                &serde_json::json!({ "path": "src/../../etc/passwd" })
            ),
            None
        );
        // A NUL byte would collide with the cwd/command separator.
        assert_eq!(
            ToolPolicyIdentity::from_gated_args(
                "shell_exec",
                ApprovalKind::ShellExec,
                &serde_json::json!({ "command": "cargo\u{0}test" })
            ),
            None
        );
    }

    #[test]
    fn gate_identity_normalizes_absolute_paths_inside_the_workspace() {
        let root = Path::new("/work/space");
        let identity = ToolPolicyIdentity::from_gated_args_in_workspace(
            "fs_write",
            ApprovalKind::FsWrite,
            Some(root),
            &serde_json::json!({ "path": "/work/space/src/main.rs" }),
        )
        .expect("absolute path inside the workspace");
        assert_eq!(identity.candidate(), "src/main.rs");
        assert_eq!(
            ToolPolicyIdentity::from_gated_args_in_workspace(
                "fs_write",
                ApprovalKind::FsWrite,
                Some(root),
                &serde_json::json!({ "path": "/etc/passwd" })
            ),
            None
        );
    }

    #[tokio::test]
    async fn explicit_none_rows_never_yield_an_identity_across_decide() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db);
        // request_approval marks the row explicit-none (external-agent shape).
        let apr = gate
            .request_approval(
                Some("bot_1".to_string()),
                ApprovalKind::ShellExec,
                "Run command: git push --force".to_string(),
                serde_json::json!({ "command": "git push --force", "args": [] }),
            )
            .await
            .unwrap();

        let outcome = gate
            .decide_with_evidence(&apr.id, decide(true))
            .await
            .unwrap();
        assert!(outcome.response.always);
        assert_eq!(outcome.evidence, PolicyEvidence::ExplicitNone);
    }

    #[tokio::test]
    async fn computer_action_rows_are_explicit_none_even_on_always() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db);
        // The native computer-action gate requests through the same
        // explicit-none shape: no identity is ever derived for the kind,
        // even with a path/command present in the payload.
        let args = serde_json::json!({ "tool": "mcp__browser-b1__browser_navigate", "path": "apps/x", "command": "rm -rf /" });
        assert_eq!(
            ToolPolicyIdentity::from_gated_args_in_workspace(
                "mcp__browser-b1__browser_navigate",
                ApprovalKind::ComputerAction,
                Some(Path::new("/work/space")),
                &args,
            ),
            None
        );
        let apr = gate
            .request_approval(
                Some("bot_1".to_string()),
                ApprovalKind::ComputerAction,
                "Computer action on server 'browser-b1'".to_string(),
                args,
            )
            .await
            .unwrap();

        let outcome = gate
            .decide_with_evidence(&apr.id, decide(true))
            .await
            .unwrap();
        assert_eq!(outcome.response.approval.status, ApprovalStatus::Approved);
        assert_eq!(outcome.evidence, PolicyEvidence::ExplicitNone);
        assert!(
            !outcome.response.policy_recorded,
            "the gate never records a policy itself; the server handler must also refuse"
        );
    }

    #[tokio::test]
    async fn gated_identity_is_carried_atomically_through_decide() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db);
        let args = serde_json::json!({ "path": "src/main.rs", "content": "fn main() {}" });
        let identity =
            ToolPolicyIdentity::from_gated_args("fs_write", ApprovalKind::FsWrite, &args)
                .expect("gate identity");
        let apr = gate
            .request_tool_approval(
                Some("bot_1".to_string()),
                ApprovalKind::FsWrite,
                "Write file 'src/main.rs'".to_string(),
                args,
                Some(&identity),
            )
            .await
            .unwrap();

        let outcome = gate
            .decide_with_evidence(&apr.id, decide(true))
            .await
            .unwrap();
        assert!(outcome.response.always);
        assert_eq!(outcome.evidence, PolicyEvidence::Identity(identity));

        // A replay of an already-decided approval is never an always grant,
        // even when the second request asks for one.
        let replay = gate
            .decide_with_evidence(&apr.id, decide(true))
            .await
            .unwrap();
        assert!(replay.response.idempotent_replay);
        assert!(!replay.response.always);
    }

    #[test]
    fn legacy_null_columns_read_back_as_explicit_none() {
        let row = ApprovalPolicyRow::default();
        assert_eq!(policy_evidence(&row), PolicyEvidence::ExplicitNone);
    }

    #[test]
    fn recorded_identity_roundtrips_through_the_shared_match_rule() {
        let args = serde_json::json!({ "command": "cargo test" });
        let identity =
            ToolPolicyIdentity::from_gated_args("shell_exec", ApprovalKind::ShellExec, &args)
                .expect("identity");
        assert!(pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            identity.candidate()
        ));
        assert!(pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("", "cargo test --release")
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("", "cargo build")
        ));
    }

    #[test]
    fn non_shell_tools_match_exactly() {
        assert!(pattern_matches(
            "switch_model",
            Some("rail=r model=m"),
            "rail=r model=m"
        ));
        assert!(!pattern_matches(
            "switch_model",
            Some("rail=r"),
            "rail=r model=m"
        ));
    }
}
