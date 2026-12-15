use axum::extract::{Path, State};
use axum::Json;
use kumo_proto::{DeleteToolPolicyRequest, DeleteToolPolicyResponse, ToolPolicyDto};

use super::ApiError;
use crate::AppState;

fn to_dto(policy: kumo_store::ToolPolicy) -> ToolPolicyDto {
    ToolPolicyDto {
        tool: policy.tool_name,
        pattern: policy.pattern,
        scope: policy.scope,
        created_at: policy.created_at,
    }
}

/// `GET /api/bots/{id}/tool-policies`: the bot's durable "allow always"
/// grants, newest first. Only bot-scoped rows are listed (the global
/// `bot_id IS NULL` tier is not revocable from one bot's settings).
pub async fn list_tool_policies(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<ToolPolicyDto>>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let rows = state.db.list_tool_policies(&id).await?;
    Ok(Json(rows.into_iter().map(to_dto).collect()))
}

/// `DELETE /api/bots/{id}/tool-policies` with a
/// [`DeleteToolPolicyRequest`] body: revokes exactly the
/// `(tool, pattern)` grant. `removed: 0` is an honest "nothing matched"
/// (the grant was already gone), never a silent success.
///
/// Revocation is deliberately not scoped to a `scope` value: the same
/// tool+pattern pair has at most one live grant per bot in practice, and
/// a stale legacy `session` row with the same matcher must not keep
/// answering after the user revoked it.
pub async fn delete_tool_policy(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DeleteToolPolicyRequest>,
) -> Result<Json<DeleteToolPolicyResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let tool = req.tool.trim();
    if tool.is_empty() {
        return Err(ApiError::bad_request("tool must not be empty"));
    }
    let removed = state
        .db
        .delete_tool_policy(&id, tool, req.pattern.as_deref())
        .await?;
    Ok(Json(DeleteToolPolicyResponse { removed }))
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
    use kumo_proto::{ApprovalKind, ApprovalStatus, EventEnvelope};
    use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
    use kumo_security::{ApprovalGate, ToolPolicyIdentity, Vault};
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

    // Mirrors the approvals-handler harness: the real gate + agent loop
    // over one in-memory store, so the revoke chain runs against the
    // same resolution tiers the agent loop reads.
    async fn setup_state() -> TestState {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_policies_test_{}", Uuid::new_v4().simple()));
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

    async fn create_bot(state: &AppState, name: &str) -> String {
        let bot = state
            .bot_manager
            .create_bot(kumo_proto::CreateBotRequest {
                name: name.to_string(),
                role: Some(kumo_proto::BotRole::Worker),
                provider: kumo_proto::ProviderKind::OpenAiCompat,
                model: "test-v1".to_string(),
                base_url: None,
                provider_config: None,
                system_prompt: "test bot".to_string(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(2),
                appearance: None,
                computer: None,
            })
            .await
            .unwrap();
        bot.id
    }

    async fn create_initial_bot(state: &AppState) -> String {
        create_bot(state, "Izin botu").await
    }

    async fn list(state: &AppState, bot_id: &str) -> Vec<ToolPolicyDto> {
        let Json(rows) = list_tool_policies(State(state.clone()), Path(bot_id.to_string()))
            .await
            .unwrap();
        rows
    }

    async fn revoke(
        state: &AppState,
        bot_id: &str,
        tool: &str,
        pattern: Option<&str>,
    ) -> DeleteToolPolicyResponse {
        let Json(resp) = delete_tool_policy(
            State(state.clone()),
            Path(bot_id.to_string()),
            Json(DeleteToolPolicyRequest {
                tool: tool.to_string(),
                pattern: pattern.map(str::to_string),
            }),
        )
        .await
        .unwrap();
        resp
    }

    /// Requests the same shell approval the gate would ask for on the
    /// next turn; a pending row proves the agent asks again.
    async fn request_shell_approval(state: &AppState, bot_id: &str) -> ApprovalStatus {
        let identity = ToolPolicyIdentity::from_gated_args(
            "shell_exec",
            ApprovalKind::ShellExec,
            &json!({ "command": "cargo test" }),
        )
        .expect("gate identity");
        state
            .approval_gate
            .request_tool_approval(
                Some(bot_id.to_string()),
                ApprovalKind::ShellExec,
                "Run shell command: cargo test".to_string(),
                json!({ "command": "cargo test" }),
                Some(&identity),
            )
            .await
            .unwrap()
            .status
    }

    #[tokio::test]
    async fn always_grant_lists_then_revoke_makes_the_next_turn_prompt_again() {
        let h = setup_state().await;
        let bot_id = create_initial_bot(&h.state).await;

        // The daemon records the durable grant at "Her zaman izin ver" time.
        h.state
            .approval_gate
            .record_tool_policy(&bot_id, "shell_exec", "cargo test")
            .await
            .unwrap();
        assert!(
            h.state
                .approval_gate
                .tool_policy_allows(&bot_id, "shell_exec", "cargo test")
                .await,
            "the recorded grant is in force"
        );

        // GET lists exactly that grant.
        let rows = list(&h.state, &bot_id).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].tool, "shell_exec");
        assert_eq!(rows[0].pattern.as_deref(), Some("cargo test"));
        assert_eq!(rows[0].scope, "always");
        assert!(!rows[0].created_at.is_empty());

        // Another bot's list stays empty (no cross-bot leakage).
        let other = create_bot(&h.state, "Başka bot").await;
        assert!(list(&h.state, &other).await.is_empty());

        // DELETE revokes the exact pair.
        assert_eq!(
            revoke(&h.state, &bot_id, "shell_exec", Some("cargo test"))
                .await
                .removed,
            1
        );
        assert!(list(&h.state, &bot_id).await.is_empty());
        assert!(
            !h.state
                .approval_gate
                .tool_policy_allows(&bot_id, "shell_exec", "cargo test")
                .await,
            "a revoked grant no longer allows the call"
        );

        // The next identical request reaches the gate as a fresh prompt.
        assert_eq!(
            request_shell_approval(&h.state, &bot_id).await,
            ApprovalStatus::Pending,
            "the next turn must ask again after revocation"
        );
    }

    #[tokio::test]
    async fn revoke_with_a_wrong_pattern_removes_nothing_and_replays_honestly() {
        let h = setup_state().await;
        let bot_id = create_initial_bot(&h.state).await;
        h.state
            .approval_gate
            .record_tool_policy(&bot_id, "shell_exec", "cargo test")
            .await
            .unwrap();

        let resp = revoke(&h.state, &bot_id, "shell_exec", Some("cargo build")).await;
        assert_eq!(resp.removed, 0, "a different pattern must not match");
        let rows = list(&h.state, &bot_id).await;
        assert_eq!(rows.len(), 1, "the original grant survives");

        // A second revoke of the same (now gone) grant reports zero instead
        // of pretending success.
        revoke(&h.state, &bot_id, "shell_exec", Some("cargo test")).await;
        let replay = revoke(&h.state, &bot_id, "shell_exec", Some("cargo test")).await;
        assert_eq!(replay.removed, 0);
    }

    #[tokio::test]
    async fn unknown_bot_is_404_and_blank_tool_is_400() {
        let h = setup_state().await;
        let err = list_tool_policies(State(h.state.clone()), Path("bot_missing".to_string()))
            .await
            .expect_err("unknown bot must 404");
        assert_eq!(err.status, axum::http::StatusCode::NOT_FOUND);

        let bot_id = create_bot(&h.state, "Silme botu").await;
        let err = delete_tool_policy(
            State(h.state.clone()),
            Path(bot_id),
            Json(DeleteToolPolicyRequest {
                tool: "   ".to_string(),
                pattern: None,
            }),
        )
        .await
        .expect_err("a blank tool must never delete");
        assert_eq!(err.status, axum::http::StatusCode::BAD_REQUEST);
    }
}
