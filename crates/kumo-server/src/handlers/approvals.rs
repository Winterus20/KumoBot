use axum::extract::{Path, Query, State};
use axum::Json;
use kumo_proto::{
    ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest, DecideApprovalResponse,
};
use kumo_security::{ApprovalGate, PolicyEvidence};
use serde::Deserialize;
use tracing::warn;

use super::ApiError;
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct ApprovalsQuery {
    pub status: Option<ApprovalStatus>,
}

pub async fn list_approvals(
    State(state): State<AppState>,
    Query(query): Query<ApprovalsQuery>,
) -> Result<Json<Vec<ApprovalRequest>>, ApiError> {
    Ok(Json(state.approval_gate.list(query.status).await?))
}

pub async fn decide_approval(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DecideApprovalRequest>,
) -> Result<Json<DecideApprovalResponse>, ApiError> {
    // The evidence (gate-produced identity vs explicit-none) is read atomically
    // with the transition. `response.always` is true only when this call both
    // transitioned the request to Approved with `always: true` and actually
    // wrote the durable policy; a replay can never elevate an earlier
    // approve-once. `policy_recorded` tells the client the truth either way.
    let mut outcome = state.approval_gate.decide_with_evidence(&id, req).await?;
    let mut policy_recorded = false;
    if outcome.response.always && outcome.response.approval.status == ApprovalStatus::Approved {
        policy_recorded = persist_always_allow(
            &state.approval_gate,
            &outcome.response.approval,
            &outcome.evidence,
        )
        .await?;
    }
    outcome.response.policy_recorded = policy_recorded;
    if !policy_recorded {
        outcome.response.always = false;
    }
    Ok(Json(outcome.response))
}

/// Records the durable "allow always" policy for an approved request via the
/// approval gate (bot-scoped `always`, the store's second resolution tier —
/// global and chat-scoped precedence in `find_tool_policy` is untouched).
///
/// The `(tool_name, pattern)` identity is the one the gate produced from
/// validated tool arguments at request time; the payload is never consulted
/// for a tool name. `ComputerAction` remains a hard no-grant class.
/// Explicit-none requests (external agents, plugin permissions, model
/// switches) record nothing and stand as allow-once.
///
/// Returns `true` only when a policy row was actually written. The
/// `(tool_name, pattern)` identity is the one the gate produced from
/// validated tool arguments at request time; the payload is never consulted
/// for a tool name. `ComputerAction` remains a hard no-grant class.
/// Explicit-none requests (external agents, plugin permissions, model
/// switches) and rows without a bot record nothing and stand as allow-once.
/// NULL-column rows from before v19 are explicit-none too: migration v20
/// expired them and the old kind-native fallback no longer exists.
///
/// A store failure is never swallowed as an always grant: it is warned and
/// returned as an honest error to the client (the approval itself already
/// took effect; only durability failed).
async fn persist_always_allow(
    gate: &ApprovalGate,
    approval: &ApprovalRequest,
    evidence: &PolicyEvidence,
) -> Result<bool, ApiError> {
    let bot_id = approval
        .bot_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(bot_id) = bot_id else {
        warn!(
            approval_id = %approval.id,
            kind = ?approval.kind,
            "always-allow without a bot_id; no durable tool policy recorded"
        );
        return Ok(false);
    };
    if approval.kind == ApprovalKind::ComputerAction {
        warn!(
            approval_id = %approval.id,
            bot_id,
            "always-allow for a computer action is not durable in this slice; standing as allow-once"
        );
        return Ok(false);
    }
    let (tool_name, pattern) = match evidence {
        PolicyEvidence::Identity(identity) => (
            identity.tool_name().to_string(),
            identity.candidate().to_string(),
        ),
        PolicyEvidence::ExplicitNone => {
            warn!(
                approval_id = %approval.id,
                bot_id,
                kind = ?approval.kind,
                "always-allow on a request with no durable identity (external agent/plugin/model switch/expired legacy row); standing as allow-once"
            );
            return Ok(false);
        }
    };
    gate.record_tool_policy(bot_id, &tool_name, &pattern)
        .await
        .map_err(|err| {
            warn!(
                error = %err,
                approval_id = %approval.id,
                bot_id,
                tool_name = %tool_name,
                "failed to record always-allow tool policy"
            );
            ApiError::from(err)
        })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Instant;

    use kumo_agent::{AgentConfig, AgentLoop};
    use kumo_bots::BotManager;
    use kumo_external::ExternalAgentManager;
    use kumo_hooks::PluginManager;
    use kumo_mcp::McpManager;
    use kumo_memory::{MemoryConfig, MemoryEngine};
    use kumo_proto::{ApprovalDecision, EventEnvelope};
    use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
    use kumo_security::ToolPolicyIdentity;
    use kumo_security::Vault;
    use kumo_store::Db;
    use serde_json::json;
    use tokio::sync::broadcast;
    use uuid::Uuid;

    use crate::ServerLimits;

    struct TestState {
        state: AppState,
        temp_dir: PathBuf,
    }

    impl Drop for TestState {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.temp_dir);
        }
    }

    // Mirrors the handlers/tests.rs harness, trimmed to what decide needs:
    // the real gate + agent loop over one in-memory store.
    async fn setup_state() -> TestState {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_approvals_test_{}", Uuid::new_v4().simple()));
        let plugins_dir = temp_dir.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();

        let db = Db::open_in_memory().unwrap();
        let vault = Vault::open(temp_dir.join("vault.json"), Some("test-master-key")).unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
        let approval_gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let plugin_manager = PluginManager::new(
            &plugins_dir,
            db.clone(),
            vault.clone(),
            approval_gate.clone(),
            event_tx.clone(),
        );
        let memory = MemoryEngine::new(
            db.clone(),
            plugin_manager.clone(),
            event_tx.clone(),
            MemoryConfig::default(),
        );
        let bot_manager = BotManager::new(db.clone(), event_tx.clone());
        let mcp_manager = McpManager::new();
        let external_agents =
            ExternalAgentManager::new(vault.clone(), approval_gate.clone(), &temp_dir, db.clone());
        let agent_loop = AgentLoop::new(
            db.clone(),
            vault.clone(),
            approval_gate.clone(),
            plugin_manager.clone(),
            memory.clone(),
            bot_manager.clone(),
            event_tx.clone(),
            &temp_dir,
            AgentConfig::default(),
        );
        agent_loop.set_external_tools(Arc::new(mcp_manager.clone()));
        agent_loop.set_external_agents(external_agents.clone());

        let state = AppState {
            db,
            vault: vault.clone(),
            approval_gate,
            plugin_manager,
            memory,
            bot_manager,
            agent_loop,
            mcp_manager,
            external_agents,
            quota_prober: None,
            provider_login: ProviderLoginManager::new(vault),
            provider_install: ProviderInstallManager::new(),
            event_tx,
            started_at: Instant::now(),
            server_limits: ServerLimits::default(),
            computer_control: None,
            computer_sessions: crate::computer::ComputerSessionManager::new(None),
            clocks_sink: Arc::new(kumo_computer::clocks::SixClocksSink::new(
                temp_dir.join("clocks"),
            )),
        };
        TestState { state, temp_dir }
    }

    fn decide_req(
        decision: ApprovalDecision,
        always: bool,
        reason: Option<&str>,
    ) -> DecideApprovalRequest {
        DecideApprovalRequest {
            decision,
            decided_by: "kumo-rune".to_string(),
            reason: reason.map(str::to_string),
            always,
        }
    }

    async fn decide(
        state: &AppState,
        id: &str,
        req: DecideApprovalRequest,
    ) -> Result<DecideApprovalResponse, ApiError> {
        let Json(resp) =
            decide_approval(State(state.clone()), Path(id.to_string()), Json(req)).await?;
        Ok(resp)
    }

    /// Creates the approval exactly like the agent gate does: the identity
    /// comes from the trusted tool name plus the kind-defined argument.
    async fn request_gated_approval(
        state: &AppState,
        bot_id: &str,
        tool_name: &str,
        kind: ApprovalKind,
        summary: &str,
        args: serde_json::Value,
    ) -> ApprovalRequest {
        let identity =
            ToolPolicyIdentity::from_gated_args(tool_name, kind, &args).expect("gate identity");
        state
            .approval_gate
            .request_tool_approval(
                Some(bot_id.to_string()),
                kind,
                summary.to_string(),
                args,
                Some(&identity),
            )
            .await
            .unwrap()
    }

    async fn request_shell_approval(state: &AppState, bot_id: &str) -> ApprovalRequest {
        request_gated_approval(
            state,
            bot_id,
            "shell_exec",
            ApprovalKind::ShellExec,
            "Run shell command: cargo test",
            json!({ "command": "cargo test" }),
        )
        .await
    }

    async fn find_policy(state: &AppState, bot_id: &str, tool: &str) -> Option<String> {
        state
            .db
            .find_tool_policy(Some(bot_id), tool)
            .await
            .unwrap()
            .and_then(|p| p.pattern)
    }

    /// Stored shell pattern/candidate shape: `<cwd>\0<command>`; no cwd means
    /// the workspace root (empty first token).
    fn shell_candidate(command: &str) -> String {
        format!("\u{0}{command}")
    }

    async fn shell_policy_allows(state: &AppState, bot_id: &str, command: &str) -> bool {
        state
            .approval_gate
            .tool_policy_allows(bot_id, "shell_exec", &shell_candidate(command))
            .await
    }

    #[tokio::test]
    async fn always_allow_records_durable_policy_and_next_request_skips_prompt() {
        let h = setup_state().await;
        let apr = request_shell_approval(&h.state, "bot_1").await;

        // No policy yet: the next identical request would prompt.
        assert!(!shell_policy_allows(&h.state, "bot_1", "cargo test").await);

        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(!resp.idempotent_replay);
        assert!(
            resp.always,
            "the transition that granted always must say so"
        );
        assert!(
            resp.policy_recorded,
            "a real grant must report policy_recorded"
        );

        // Durable bot-scoped `always` policy for shell_exec with the approved
        // command (workspace-root cwd token) as its pattern.
        let policy = h
            .state
            .db
            .find_tool_policy(Some("bot_1"), "shell_exec")
            .await
            .unwrap()
            .expect("always-allow must record a durable policy");
        assert_eq!(policy.scope, "always");
        assert_eq!(policy.bot_id.as_deref(), Some("bot_1"));
        assert_eq!(
            policy.pattern.as_deref(),
            Some(shell_candidate("cargo test").as_str())
        );

        // The same bot+tool+command (and longer commands behind a whitespace
        // boundary) now pass without a prompt; a different command, an
        // unboundary extension and a metacharacter extension still prompt.
        assert!(shell_policy_allows(&h.state, "bot_1", "cargo test").await);
        assert!(shell_policy_allows(&h.state, "bot_1", "cargo test --release").await);
        assert!(!shell_policy_allows(&h.state, "bot_1", "cargo build").await);
        assert!(!shell_policy_allows(&h.state, "bot_1", "cargo-test").await);
        assert!(!shell_policy_allows(&h.state, "bot_1", "cargo test; rm -rf /").await);
        assert!(!shell_policy_allows(&h.state, "bot_1", "cargo test && rm -rf /").await);
        assert!(!shell_policy_allows(&h.state, "bot_2", "cargo test").await);
    }

    #[tokio::test]
    async fn once_and_deny_never_record_a_policy() {
        let h = setup_state().await;

        // Approve-once (no always): approved, but nothing durable.
        let once = request_shell_approval(&h.state, "bot_1").await;
        let resp = decide(
            &h.state,
            &once.id,
            decide_req(ApprovalDecision::Approve, false, None),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(!resp.always);
        assert!(!resp.policy_recorded);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "approve-once must not record a policy"
        );

        // The old Rune sent only `reason: "always-allow"`; that string is
        // audit text now and must not authorize a durable grant.
        let reason_only = request_shell_approval(&h.state, "bot_1").await;
        let resp = decide(
            &h.state,
            &reason_only.id,
            decide_req(ApprovalDecision::Approve, false, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(!resp.always);
        assert!(!resp.policy_recorded);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "the free-text reason must never be an always grant"
        );

        // Deny even when carrying the always flag: never records.
        let denied = request_shell_approval(&h.state, "bot_1").await;
        let resp = decide(
            &h.state,
            &denied.id,
            decide_req(ApprovalDecision::Deny, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Denied);
        assert!(!resp.always);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "deny must not record a policy"
        );
    }

    #[tokio::test]
    async fn always_allow_replay_after_deny_records_nothing() {
        let h = setup_state().await;
        let apr = request_shell_approval(&h.state, "bot_1").await;

        // First decision denies; a later always-allow replay must not
        // resurrect a durable grant behind the denial.
        decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Deny, false, None),
        )
        .await
        .unwrap();
        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Denied);
        assert!(resp.idempotent_replay);
        assert!(!resp.always);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "an always-allow replay of a denied approval must not record"
        );
    }

    #[tokio::test]
    async fn approve_once_then_always_replay_records_no_policy() {
        let h = setup_state().await;
        let apr = request_shell_approval(&h.state, "bot_1").await;

        // First click is approve-once and wins the transition.
        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, false, None),
        )
        .await
        .unwrap();
        assert!(!resp.always);
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);

        // A second client re-sends the same request with always=true: it is an
        // idempotent replay and must not upgrade the earlier decision into a
        // durable grant.
        let replay = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert!(replay.idempotent_replay);
        assert!(!replay.always);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "an always replay must not elevate an approve-once decision"
        );
    }

    #[tokio::test]
    async fn forged_payload_tool_fields_cannot_widen_a_file_write_grant() {
        let h = setup_state().await;
        // The model echoes an fs_write call but smuggles a shell identity into
        // the payload. With the closed schema this never reaches the gate, and
        // even if a rewritten payload did, the gate identity is kind-gated to
        // ("fs_write", path) and never reads `tool_name`/`command`.
        let apr = request_gated_approval(
            &h.state,
            "bot_1",
            "fs_write",
            ApprovalKind::FsWrite,
            "Write file 'src/main.rs'",
            json!({
                "path": "src/main.rs",
                "content": "fn main() {}",
                "tool_name": "shell_exec",
                "command": "rm -rf /"
            }),
        )
        .await;

        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert!(resp.always);
        assert!(resp.policy_recorded);
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);

        // Only the file-write identity was recorded.
        assert_eq!(
            find_policy(&h.state, "bot_1", "fs_write").await.as_deref(),
            Some("src/main.rs"),
            "always-allow must record exactly the gated (fs_write, path) identity"
        );
        // File paths match exactly: a sibling name or a traversal-shaped
        // extension is not the approved file.
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows("bot_1", "fs_write", "src/main.rs.bak")
                .await
        );
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows("bot_1", "fs_write", "src/main.rs/../../x")
                .await
        );
        assert!(
            h.state
                .approval_gate
                .tool_policy_allows("bot_1", "fs_write", "src/main.rs")
                .await
        );
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "the payload's forged tool_name/command must never create a shell grant"
        );
        assert!(
            !shell_policy_allows(&h.state, "bot_1", "rm -rf /").await,
            "shell_exec must still prompt"
        );
    }

    #[tokio::test]
    async fn computer_action_always_allow_records_no_policy() {
        let h = setup_state().await;
        // Shaped exactly like a computer tool call a later phase would gate:
        // explicit tool name plus a path candidate would otherwise derive a
        // durable identity. ComputerAction is a hard no-grant class here.
        let apr = h
            .state
            .approval_gate
            .request_approval(
                Some("bot_1".to_string()),
                ApprovalKind::ComputerAction,
                "Click on the browser window".to_string(),
                json!({ "tool_name": "computer_click", "path": "apps/x" }),
            )
            .await
            .unwrap();

        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(
            !resp.always,
            "an always click on a computer action must not claim a durable grant"
        );
        assert!(!resp.policy_recorded);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "computer_click")
                .await
                .unwrap()
                .is_none(),
            "computer actions must never become a durable always grant"
        );
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows("bot_1", "computer_click", "apps/x")
                .await,
            "the next computer action must still prompt"
        );
    }

    #[tokio::test]
    async fn computer_action_kind_guard_precedes_forged_evidence() {
        let h = setup_state().await;
        // Strongest shape: a caller forges a real FsWrite identity and hands
        // it to a ComputerAction row. The kind guard in `persist_always_allow`
        // runs before the evidence is consulted, so even a well-formed
        // identity cannot become a durable grant for a computer action.
        let identity = ToolPolicyIdentity::from_gated_args(
            "fs_write",
            ApprovalKind::FsWrite,
            &json!({ "path": "src/main.rs" }),
        )
        .expect("forged fs_write identity");
        let apr = h
            .state
            .approval_gate
            .request_tool_approval(
                Some("bot_1".to_string()),
                ApprovalKind::ComputerAction,
                "Computer action on server 'browser-b1'".to_string(),
                json!({ "tool": "mcp__browser-b1__browser_navigate", "path": "src/main.rs" }),
                Some(&identity),
            )
            .await
            .unwrap();

        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(
            !resp.always,
            "ComputerAction always must stand as allow-once"
        );
        assert!(!resp.policy_recorded);
        assert!(
            find_policy(&h.state, "bot_1", "fs_write").await.is_none(),
            "the forged identity must not be recorded under any tool"
        );
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "mcp__browser-b1__browser_navigate")
                .await
                .unwrap()
                .is_none(),
            "computer actions must never become a durable always grant"
        );
    }

    #[tokio::test]
    async fn external_agent_shaped_approval_never_records_a_policy() {
        let h = setup_state().await;
        // request_approval is the external-agent/plugin entry point: it marks
        // the row explicit-none, so a terminal-shaped payload cannot become a
        // durable shell grant even on an always decision.
        let apr = h
            .state
            .approval_gate
            .request_approval(
                Some("bot_1".to_string()),
                ApprovalKind::ShellExec,
                "Run command: git push --force".to_string(),
                json!({ "command": "git", "args": ["push", "--force"] }),
            )
            .await
            .unwrap();

        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(
            !resp.always,
            "an explicit-none always request must answer honestly"
        );
        assert!(!resp.policy_recorded);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "external-agent approvals have no durable identity and must not grant"
        );
    }

    #[tokio::test]
    async fn legacy_null_row_is_explicit_none_and_never_grants() {
        let h = setup_state().await;
        // Simulate a ghost row with NULL policy columns (pre-v19 shape; the
        // migration expires such rows, but a manually recreated row must still
        // not resolve an identity). ACP-shaped payload on purpose.
        h.state
            .db
            .call(|conn| {
                conn.execute(
                    "INSERT INTO approvals (id, bot_id, kind, summary, payload_json, \
                     status, created_at) VALUES ('apr_legacy', 'bot_1', 'shell_exec', \
                     'Running cargo test', \
                     '{\"toolCall\":{\"title\":\"Running cargo test\",\"kind\":\"execute\"}}', \
                     'pending', '2026-12-12T00:00:00Z')",
                    [],
                )?;
                Ok(())
            })
            .await
            .unwrap();

        let resp = decide(
            &h.state,
            "apr_legacy",
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(
            !resp.always,
            "the removed legacy fallback must not grant from a NULL-column row"
        );
        assert!(!resp.policy_recorded);
        assert!(
            find_policy(&h.state, "bot_1", "shell_exec").await.is_none(),
            "a pre-v19/ghost row must never record a durable shell grant"
        );
    }

    #[tokio::test]
    async fn policy_write_failure_returns_honest_error_and_records_nothing() {
        let h = setup_state().await;

        // Force every tool-policy insert to abort, leaving the rest of the
        // store (approvals, bots) usable, and then always-approve one shell
        // request.
        h.state
            .db
            .call(|conn| {
                conn.execute(
                    "CREATE TRIGGER fail_tool_policy_insert BEFORE INSERT ON tool_policies \
                     BEGIN SELECT RAISE(ABORT, 'policy store unavailable'); END",
                    [],
                )?;
                Ok(())
            })
            .await
            .unwrap();

        let apr = request_shell_approval(&h.state, "bot_1").await;
        let err = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, true, Some("always-allow")),
        )
        .await
        .expect_err("a failed policy write must surface as an error, not an always grant");
        assert_eq!(err.status, axum::http::StatusCode::INTERNAL_SERVER_ERROR);

        // Fail-closed: no durable grant, so the same bot+tool+command would
        // prompt again next turn.
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "a failed write must leave no policy behind"
        );
        assert!(
            !shell_policy_allows(&h.state, "bot_1", "cargo test").await,
            "a failed write must not silently act as always"
        );

        // The approval itself did take effect (the user approved once); only
        // durability failed, which is why the client is told via the error.
        let stored = h.state.approval_gate.get(&apr.id).await.unwrap().unwrap();
        assert_eq!(stored.status, ApprovalStatus::Approved);
    }
}
