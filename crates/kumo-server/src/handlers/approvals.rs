use axum::extract::{Path, Query, State};
use axum::Json;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest,
    DecideApprovalResponse,
};
use kumo_security::{tool_policy_identity_for_approval, ApprovalGate};
use serde::Deserialize;
use tracing::warn;

use super::ApiError;
use crate::AppState;

/// `reason` token the Rune worker sends for the "allow always" button
/// (apps/kumo-rune/src/lib/worker.rs). It is the only always signal on the
/// wire: `DecideApprovalRequest` carries no dedicated always field.
const ALWAYS_ALLOW_REASON: &str = "always-allow";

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
    let always = is_always_allow(&req);
    let resp = state.approval_gate.decide(&id, req).await?;
    // "Allow always" must become a durable bot-scoped tool policy on the
    // server, or the same action prompts again next turn. Recording happens
    // only for an approval that actually took effect (an idempotent replay
    // of an earlier approval counts: the durable grant is still the user's
    // intent); a denied/expired replay records nothing.
    if always && resp.approval.status == ApprovalStatus::Approved {
        persist_always_allow(&state.approval_gate, &resp.approval).await?;
    }
    Ok(Json(resp))
}

/// True only for an approve carrying the Rune "allow always" reason token.
/// Approve-once (no/other reason) and every deny never record a policy.
fn is_always_allow(req: &DecideApprovalRequest) -> bool {
    req.decision == ApprovalDecision::Approve
        && req
            .reason
            .as_deref()
            .is_some_and(|r| r.trim().eq_ignore_ascii_case(ALWAYS_ALLOW_REASON))
}

/// Records the durable "allow always" policy for an approved request via the
/// approval gate (bot-scoped `always`, the store's second resolution tier —
/// global and chat-scoped precedence in `find_tool_policy` is untouched).
///
/// The `(tool_name, pattern)` identity comes from
/// [`kumo_security::tool_policy_identity_for_approval`], the single pure rule
/// shared with the agent tool gate's matching check, so the recorded pattern
/// is exactly the command/path candidate future calls are matched against.
/// `ComputerAction` is a hard no-grant class in this slice: the approval
/// stands as allow-once and nothing durable is written. Requests with no bot
/// or no derivable identity (plugin permissions, ACP params, model switches)
/// record nothing and stand as allow-once. A store failure is never swallowed
/// as an always grant: it is warned and returned as an honest error to the
/// client (the approval itself already took effect and the action was
/// approved once; only durability failed), so callers must not treat a failed
/// write as a durable grant.
async fn persist_always_allow(
    gate: &ApprovalGate,
    approval: &ApprovalRequest,
) -> Result<(), ApiError> {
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
        return Ok(());
    };
    if approval.kind == ApprovalKind::ComputerAction {
        warn!(
            approval_id = %approval.id,
            bot_id,
            "always-allow for a computer action is not durable in this slice; standing as allow-once"
        );
        return Ok(());
    }
    let Some((tool_name, pattern)) = tool_policy_identity_for_approval(approval) else {
        warn!(
            approval_id = %approval.id,
            bot_id,
            kind = ?approval.kind,
            "always-allow has no derivable tool policy (no command/path candidate); standing as allow-once"
        );
        return Ok(());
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
    Ok(())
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
    use kumo_proto::{ApprovalKind, EventEnvelope};
    use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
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
        };
        TestState { state, temp_dir }
    }

    fn decide_req(decision: ApprovalDecision, reason: Option<&str>) -> DecideApprovalRequest {
        DecideApprovalRequest {
            decision,
            decided_by: "kumo-rune".to_string(),
            reason: reason.map(str::to_string),
        }
    }

    async fn decide(
        state: &AppState,
        id: &str,
        req: DecideApprovalRequest,
    ) -> Result<DecideApprovalResponse, ApiError> {
        let Json(resp) = decide_approval(
            State(state.clone()),
            Path(id.to_string()),
            Json(req),
        )
        .await?;
        Ok(resp)
    }

    async fn request_shell_approval(state: &AppState, bot_id: &str) -> ApprovalRequest {
        state
            .approval_gate
            .request_approval(
                Some(bot_id.to_string()),
                ApprovalKind::ShellExec,
                "Run shell command: cargo test".to_string(),
                json!({ "command": "cargo test" }),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn always_allow_records_durable_policy_and_next_request_skips_prompt() {
        let h = setup_state().await;
        let apr = request_shell_approval(&h.state, "bot_1").await;

        // No policy yet: the next identical request would prompt.
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows("bot_1", "shell_exec", "cargo test")
                .await
        );

        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(!resp.idempotent_replay);

        // Durable bot-scoped `always` policy for shell_exec with the approved
        // command as its pattern.
        let policy = h
            .state
            .db
            .find_tool_policy(Some("bot_1"), "shell_exec")
            .await
            .unwrap()
            .expect("always-allow must record a durable policy");
        assert_eq!(policy.scope, "always");
        assert_eq!(policy.bot_id.as_deref(), Some("bot_1"));
        assert_eq!(policy.pattern.as_deref(), Some("cargo test"));

        // The same bot+tool+command (and longer commands carrying the
        // approved prefix) now pass without a prompt; a different command
        // and a different bot still prompt.
        assert!(
            h.state
                .approval_gate
                .tool_policy_allows("bot_1", "shell_exec", "cargo test")
                .await
        );
        assert!(
            h.state
                .approval_gate
                .tool_policy_allows("bot_1", "shell_exec", "cargo test --release")
                .await
        );
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows("bot_1", "shell_exec", "cargo build")
                .await
        );
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows("bot_2", "shell_exec", "cargo test")
                .await
        );
    }

    #[tokio::test]
    async fn once_and_deny_never_record_a_policy() {
        let h = setup_state().await;

        // Approve-once (no reason): approved, but nothing durable.
        let once = request_shell_approval(&h.state, "bot_1").await;
        let resp = decide(
            &h.state,
            &once.id,
            decide_req(ApprovalDecision::Approve, None),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "approve-once must not record a policy"
        );

        // Approve with an unrelated free-text reason: still once-only.
        let noted = request_shell_approval(&h.state, "bot_1").await;
        decide(
            &h.state,
            &noted.id,
            decide_req(ApprovalDecision::Approve, Some("late click")),
        )
        .await
        .unwrap();
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "a non-always reason must not record a policy"
        );

        // Deny even when carrying the always token: never records.
        let denied = request_shell_approval(&h.state, "bot_1").await;
        let resp = decide(
            &h.state,
            &denied.id,
            decide_req(ApprovalDecision::Deny, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Denied);
        assert!(
            h.state
                .db
                .find_tool_policy(Some("bot_1"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "deny must not record a policy"
        );
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows("bot_1", "shell_exec", "cargo test")
                .await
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
            decide_req(ApprovalDecision::Deny, None),
        )
        .await
        .unwrap();
        let resp = decide(
            &h.state,
            &apr.id,
            decide_req(ApprovalDecision::Approve, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Denied);
        assert!(resp.idempotent_replay);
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
            decide_req(ApprovalDecision::Approve, Some("always-allow")),
        )
        .await
        .unwrap();
        assert_eq!(resp.approval.status, ApprovalStatus::Approved);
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
            decide_req(ApprovalDecision::Approve, Some("always-allow")),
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
            !h.state
                .approval_gate
                .tool_policy_allows("bot_1", "shell_exec", "cargo test")
                .await,
            "a failed write must not silently act as always"
        );

        // The approval itself did take effect (the user approved once); only
        // durability failed, which is why the client is told via the error.
        let stored = h.state.approval_gate.get(&apr.id).await.unwrap().unwrap();
        assert_eq!(stored.status, ApprovalStatus::Approved);
    }
}
