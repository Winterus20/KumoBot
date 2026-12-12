use chrono::Utc;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest,
    DecideApprovalResponse, EventEnvelope, EventKind,
};
use tokio::sync::broadcast;
use uuid::Uuid;

use kumo_store::Db;

use super::{SecurityError, SecurityResult};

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

    /// Create a new `Pending` approval request and emit `EventKind::ApprovalRequested`.
    pub async fn request_approval(
        &self,
        bot_id: Option<String>,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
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

        self.db.insert_approval(&approval).await?;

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
    /// Duplicate calls against an already-decided approval return `idempotent_replay = true`
    /// with the original decision and do NOT emit duplicate `ApprovalResolved` events.
    pub async fn decide(
        &self,
        approval_id: &str,
        req: DecideApprovalRequest,
    ) -> SecurityResult<DecideApprovalResponse> {
        let target_status = match req.decision {
            ApprovalDecision::Approve => ApprovalStatus::Approved,
            ApprovalDecision::Deny => ApprovalStatus::Denied,
        };
        self.transition(approval_id, target_status, &req.decided_by)
            .await
    }

    /// Atomically mark a `Pending` approval as `Expired`.
    pub async fn expire(
        &self,
        approval_id: &str,
        decided_by: &str,
    ) -> SecurityResult<DecideApprovalResponse> {
        self.transition(approval_id, ApprovalStatus::Expired, decided_by)
            .await
    }

    async fn transition(
        &self,
        approval_id: &str,
        target_status: ApprovalStatus,
        decided_by: &str,
    ) -> SecurityResult<DecideApprovalResponse> {
        let now = Utc::now().to_rfc3339();
        let Some((approval, transitioned_now)) = self
            .db
            .transition_approval_atomic(approval_id, target_status, decided_by, &now)
            .await?
        else {
            return Err(SecurityError::ApprovalNotFound(approval_id.to_string()));
        };

        if transitioned_now {
            let event = self
                .db
                .append_event(
                    approval.bot_id.as_deref(),
                    &EventKind::ApprovalResolved {
                        approval: approval.clone(),
                    },
                )
                .await?;
            if let Some(tx) = &self.event_tx {
                let _ = tx.send(event);
            }
        }

        Ok(DecideApprovalResponse {
            approval,
            idempotent_replay: !transitioned_now,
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
    /// single prefix rule shared with the native tool gate (`kumo-agent`), so
    /// a recorded grant and the matching check cannot drift apart. Store
    /// errors fail closed (`false`): the caller falls back to prompting
    /// instead of silently allowing.
    pub async fn tool_policy_allows(&self, bot_id: &str, tool_name: &str, pattern: &str) -> bool {
        let policy = match self.db.find_tool_policy(Some(bot_id), tool_name).await {
            Ok(Some(policy)) => policy,
            _ => return false,
        };
        pattern_matches(policy.pattern.as_deref(), pattern)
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

/// The candidate a stored policy pattern is matched against: the `command`
/// argument when present (shell tools), else the `path` argument (file
/// tools), else empty. Recording derives the pattern from this same
/// candidate, so a grant and the matching check can never disagree about
/// which argument carries the prefix.
pub fn policy_candidate(args: &serde_json::Value) -> &str {
    args.get("command")
        .or_else(|| args.get("path"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
}

/// The one prefix rule shared by the native tool gate (`kumo-agent`) and the
/// server-side grant recording: a patternless policy permits everything, an
/// empty stored pattern never matches (fail closed), and a patterned policy
/// permits only candidates carrying its prefix.
pub fn pattern_matches(pattern: Option<&str>, candidate: &str) -> bool {
    match pattern {
        None => true,
        Some("") => false,
        Some(needle) => candidate.starts_with(needle),
    }
}

/// Derives the durable `(tool_name, pattern)` identity for an approval
/// request: the single source of the "allow always" recording rule, shared by
/// the server decide handler and the agent tool gate so the recorded pattern
/// is exactly the candidate [`pattern_matches`] checks future calls against.
///
/// The pattern is the approved `command` (else `path`) argument, stored
/// verbatim: prefix matching then admits only future candidates carrying that
/// approved string as a prefix. The tool name comes from an explicit
/// `tool_name`/`tool` payload field when present (generic payloads), else from
/// the approval kind — `ShellExec` prompts are `shell_exec`, and `FsWrite`
/// prompts split into `fs_write`/`fs_edit` by the summary prefix the tool
/// dispatcher produces ("Write file '…'" / "Edit file '…'").
///
/// `ComputerAction` is a hard no-grant class in this slice: screen control
/// never becomes "always" here (a later phase owns that gate), even when its
/// payload carries an explicit tool name and a path/command candidate.
/// Payloads without a `command`/`path` candidate (e.g. ACP permission params,
/// whose bridge records its own title-scoped policy) yield `None`.
pub fn tool_policy_identity_for_approval(
    approval: &ApprovalRequest,
) -> Option<(String, String)> {
    if approval.kind == ApprovalKind::ComputerAction {
        return None;
    }
    let candidate = policy_candidate(&approval.payload);
    if candidate.trim().is_empty() {
        return None;
    }
    let tool_name = approval
        .payload
        .get("tool_name")
        .or_else(|| approval.payload.get("tool"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| match approval.kind {
            ApprovalKind::ShellExec => Some("shell_exec".to_string()),
            ApprovalKind::FsWrite => Some(
                if approval.summary.starts_with("Edit file '") {
                    "fs_edit"
                } else {
                    "fs_write"
                }
                .to_string(),
            ),
            // No kind-level tool name: these kinds derive only from an
            // explicit payload tool field (handled above), never guessed.
            ApprovalKind::PluginPermission
            | ApprovalKind::Custom
            | ApprovalKind::ComputerAction => None,
        })?;
    Some((tool_name, candidate.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tool_policy_record_then_allows_with_prefix_match() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db);

        // No policy recorded yet: never allows.
        assert!(!gate.tool_policy_allows("bot_1", "execute", "Running cargo test").await);

        gate.record_tool_policy("bot_1", "execute", "Running cargo test")
            .await
            .unwrap();

        // Exact title and longer candidates carrying the stored prefix allow.
        assert!(gate.tool_policy_allows("bot_1", "execute", "Running cargo test").await);
        assert!(gate
            .tool_policy_allows("bot_1", "execute", "Running cargo test --release")
            .await);
        // A different command from the same family does not match the prefix.
        assert!(!gate.tool_policy_allows("bot_1", "execute", "Running cargo build").await);
        // Other tools and other bots are not covered by the bot-scoped grant.
        assert!(!gate.tool_policy_allows("bot_1", "edit", "Running cargo test").await);
        assert!(!gate.tool_policy_allows("bot_2", "execute", "Running cargo test").await);
    }

    #[tokio::test]
    async fn tool_policy_without_pattern_allows_any_candidate() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db.clone());

        db.upsert_tool_policy(Some("bot_1"), "read", "always", None)
            .await
            .unwrap();

        assert!(gate.tool_policy_allows("bot_1", "read", "Reading any file").await);
        assert!(!gate.tool_policy_allows("bot_1", "write", "Reading any file").await);
    }

    fn approval_request(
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
            policy_candidate(&serde_json::json!({ "command": "cargo test", "path": "src/main.rs" })),
            "cargo test"
        );
        assert_eq!(
            policy_candidate(&serde_json::json!({ "path": "src/main.rs" })),
            "src/main.rs"
        );
        assert_eq!(policy_candidate(&serde_json::json!({ "content": "x" })), "");
    }

    #[test]
    fn shared_pattern_rule_is_prefix_and_fails_closed_on_empty() {
        // A patternless policy permits everything; an empty stored pattern
        // never becomes a match-everything shortcut.
        assert!(pattern_matches(None, "cargo test"));
        assert!(!pattern_matches(Some(""), "cargo test"));
        assert!(pattern_matches(Some("cargo test"), "cargo test --release"));
        assert!(!pattern_matches(Some("cargo build"), "cargo test"));
    }

    #[test]
    fn identity_maps_shell_and_file_tools_to_the_agent_tool_names() {
        let shell = approval_request(
            ApprovalKind::ShellExec,
            "Run shell command: cargo test",
            serde_json::json!({ "command": "cargo test" }),
        );
        assert_eq!(
            tool_policy_identity_for_approval(&shell),
            Some(("shell_exec".to_string(), "cargo test".to_string()))
        );

        let write = approval_request(
            ApprovalKind::FsWrite,
            "Write file 'src/main.rs'",
            serde_json::json!({ "path": "src/main.rs", "content": "fn main() {}" }),
        );
        assert_eq!(
            tool_policy_identity_for_approval(&write),
            Some(("fs_write".to_string(), "src/main.rs".to_string()))
        );

        let edit = approval_request(
            ApprovalKind::FsWrite,
            "Edit file 'src/main.rs'",
            serde_json::json!({ "path": "src/main.rs", "old_text": "a", "new_text": "b" }),
        );
        assert_eq!(
            tool_policy_identity_for_approval(&edit),
            Some(("fs_edit".to_string(), "src/main.rs".to_string()))
        );
    }

    #[test]
    fn computer_actions_never_derive_a_durable_identity() {
        // Hard no-grant class: even an explicit tool name plus a path
        // candidate must not become a durable "always" policy.
        let apr = approval_request(
            ApprovalKind::ComputerAction,
            "Click on the browser window",
            serde_json::json!({ "tool_name": "computer_click", "path": "apps/x" }),
        );
        assert_eq!(tool_policy_identity_for_approval(&apr), None);
    }

    #[test]
    fn identity_is_none_without_a_usable_candidate_or_tool_source() {
        // switch_model-style payload: neither command nor path.
        let custom = approval_request(
            ApprovalKind::Custom,
            "Switch model route",
            serde_json::json!({ "rail_id": "r", "model": "m" }),
        );
        assert_eq!(tool_policy_identity_for_approval(&custom), None);

        // Blank candidates never become a (match-everything) pattern.
        let blank = approval_request(
            ApprovalKind::ShellExec,
            "Run shell command: ",
            serde_json::json!({ "command": "  " }),
        );
        assert_eq!(tool_policy_identity_for_approval(&blank), None);
    }

    #[test]
    fn recorded_identity_roundtrips_through_the_shared_match_rule() {
        let apr = approval_request(
            ApprovalKind::ShellExec,
            "Run shell command: cargo test",
            serde_json::json!({ "command": "cargo test" }),
        );
        let (_tool, pattern) =
            tool_policy_identity_for_approval(&apr).expect("identity");
        assert!(pattern_matches(Some(&pattern), "cargo test"));
        assert!(pattern_matches(Some(&pattern), "cargo test --release"));
        assert!(!pattern_matches(Some(&pattern), "cargo build"));
    }
}

