//! Axum HTTP + WebSocket/SSE server and static `kumo-ui` hosting.

mod handlers;
mod ws;

use std::future::Future;
use std::path::PathBuf;
use std::time::Instant;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use kumo_proto::EventEnvelope;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tower::ServiceExt;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::agent::AgentLoop;
use crate::bots::BotManager;
use crate::external::ExternalAgentManager;
use crate::hooks::PluginManager;
use crate::mcp::McpManager;
use crate::memory::MemoryEngine;
use crate::security::{ApprovalGate, Vault};
use crate::store::Db;

pub use handlers::{ApiError, CancelSessionResponse, DeleteVaultKeyResponse};

/// Shared runtime state injected into all Axum HTTP and WebSocket handlers.
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub vault: Vault,
    pub approval_gate: ApprovalGate,
    pub plugin_manager: PluginManager,
    pub memory: MemoryEngine,
    pub bot_manager: BotManager,
    pub agent_loop: AgentLoop,
    pub mcp_manager: McpManager,
    pub external_agents: ExternalAgentManager,
    pub event_tx: broadcast::Sender<EventEnvelope>,
    pub started_at: Instant,
    pub ui_dist_dir: Option<PathBuf>,
}

/// Build the complete Axum router for `kumod` (API routes, `/ws`, and optional SPA static UI).
pub fn build_router(state: AppState) -> Router {
    let api_router = Router::new()
        .route("/health", get(handlers::get_health))
        .route("/bots", get(handlers::list_bots).post(handlers::create_bot))
        .route("/bots/{id}", patch(handlers::update_bot))
        .route("/bots/{id}/primary", post(handlers::set_primary_bot))
        .route(
            "/sessions",
            get(handlers::list_sessions).post(handlers::create_session),
        )
        .route(
            "/sessions/{id}/messages",
            get(handlers::list_messages).post(handlers::send_message),
        )
        .route("/sessions/{id}/cancel", post(handlers::cancel_session))
        .route("/events", get(handlers::list_events))
        .route("/approvals", get(handlers::list_approvals))
        .route("/approvals/{id}/decide", post(handlers::decide_approval))
        .route("/plugins", get(handlers::list_plugins))
        .route("/plugins/{id}/reload", post(handlers::reload_plugin))
        .route("/plugins/{id}/approve", post(handlers::approve_plugin))
        .route("/plugins/logs", get(handlers::list_plugin_logs))
        .route("/ui/panels", get(handlers::list_ui_panels))
        .route(
            "/ui/panels/{id}/action",
            post(handlers::dispatch_ui_action),
        )
        .route(
            "/vault/keys",
            get(handlers::list_vault_keys).post(handlers::set_vault_key),
        )
        .route(
            "/vault/keys/{key_name}",
            delete(handlers::delete_vault_key),
        )
        .route(
            "/mcp/servers",
            get(handlers::list_mcp_servers).post(handlers::upsert_mcp_server),
        )
        .route("/telemetry", get(handlers::get_telemetry))
        .route("/providers", get(handlers::list_providers))
        .route("/providers/models", get(handlers::list_provider_models))
        .route("/providers/test", post(handlers::test_provider))
        .fallback(handlers::api_not_found);

    let mut router = Router::new()
        .nest("/api", api_router)
        .route("/ws", get(ws::ws_handler));

    if let Some(dist_dir) = state.ui_dist_dir.clone() {
        if dist_dir.is_dir() {
            router = router.fallback(move |req: Request<Body>| {
                let dist_dir = dist_dir.clone();
                async move { serve_ui_or_spa_fallback(dist_dir, req).await }
            });
        }
    }

    router
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Serve the Axum router on `listener` until `shutdown` resolves.
pub async fn serve_with_shutdown<F>(
    listener: TcpListener,
    state: AppState,
    shutdown: F,
) -> std::io::Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let app = build_router(state);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
}

async fn serve_ui_or_spa_fallback(dist_dir: PathBuf, req: Request<Body>) -> Response {
    let is_get_or_head = matches!(*req.method(), Method::GET | Method::HEAD);
    let resp = ServeDir::new(&dist_dir).oneshot(req).await;
    match resp {
        Ok(res) if res.status() != StatusCode::NOT_FOUND => res.into_response(),
        _ if is_get_or_head => {
            let index_path = dist_dir.join("index.html");
            match tokio::fs::read(&index_path).await {
                Ok(bytes) => (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    bytes,
                )
                    .into_response(),
                Err(_) => (StatusCode::NOT_FOUND, "UI index.html not found").into_response(),
            }
        }
        Ok(res) => res.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode};
    use kumo_proto::{
        ApprovalDecision, ApprovalKind, ApprovalStatus, BotProfile, BotRole, CreateBotRequest,
        CreateSessionRequest, DecideApprovalRequest, DecideApprovalResponse, EventEnvelope,
        HealthResponse, ProviderKind, SendMessageRequest, SendMessageResponse, SessionSummary,
        SetVaultKeyRequest, VaultKeyEntry,
    };
    use serde_json::json;
    use tokio::sync::broadcast;
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::agent::{AgentConfig, AgentLoop};
    use crate::bots::BotManager;
    use crate::hooks::PluginManager;
    use crate::mcp::McpManager;
    use crate::memory::{MemoryConfig, MemoryEngine};
    use crate::provider::{MockProvider, MockTurn};
    use crate::security::{ApprovalGate, Vault};
    use crate::store::Db;

    use super::*;

    struct TestHarness {
        router: Router,
        state: AppState,
        temp_dir: PathBuf,
    }

    impl Drop for TestHarness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.temp_dir);
        }
    }

    async fn setup_test_app(with_ui_dist: bool) -> TestHarness {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_server_test_{}", Uuid::new_v4().simple()));
        let plugins_dir = temp_dir.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();

        let ui_dist_dir = if with_ui_dist {
            let dist = temp_dir.join("ui-dist");
            std::fs::create_dir_all(&dist).unwrap();
            std::fs::write(dist.join("index.html"), "<html><body>KumoUI</body></html>").unwrap();
            Some(dist)
        } else {
            None
        };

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
        bot_manager.ensure_default_primary().await.unwrap();

        let mcp_manager = McpManager::new();
        let external_agents = ExternalAgentManager::new(
            vault.clone(),
            approval_gate.clone(),
            &temp_dir,
        );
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
        agent_loop.register_provider(
            "mock",
            Arc::new(MockProvider::from_turns(vec![MockTurn::text(
                "hello from mock",
            )])),
        );

        let state = AppState {
            db,
            vault,
            approval_gate,
            plugin_manager,
            memory,
            bot_manager,
            agent_loop,
            mcp_manager,
            external_agents,
            event_tx,
            started_at: Instant::now(),
            ui_dist_dir,
        };
        let router = build_router(state.clone());
        TestHarness {
            router,
            state,
            temp_dir,
        }
    }

    async fn read_json<T: serde::de::DeserializeOwned>(resp: axum::response::Response) -> T {
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn health_bots_sessions_and_spa_fallback_work() {
        let h = setup_test_app(true).await;

        // GET /api/health
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let health: HealthResponse = read_json(resp).await;
        assert_eq!(health.status, "ok");

        // GET /api/bots -> default Kumo Prime
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/bots")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bots: Vec<BotProfile> = read_json(resp).await;
        assert_eq!(bots.len(), 1);
        assert!(bots[0].is_primary);

        // POST /api/bots -> create worker
        let create_bot = CreateBotRequest {
            name: "Reviewer".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::Mock,
            model: "mock-v1".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "Review carefully.".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(2),
        };
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/bots")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&create_bot).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let worker: BotProfile = read_json(resp).await;
        assert_eq!(worker.name, "Reviewer");

        // POST /api/bots/{id}/primary -> promote worker
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/bots/{}/primary", worker.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let promoted: BotProfile = read_json(resp).await;
        assert!(promoted.is_primary);

        // POST /api/sessions -> create session
        let create_sess = CreateSessionRequest {
            bot_id: promoted.id.clone(),
            title: Some("Wave 2 Session".into()),
        };
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/sessions")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&create_sess).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let sess: SessionSummary = read_json(resp).await;

        // POST /api/sessions/{id}/messages -> starts turn cleanly
        let send_req = SendMessageRequest {
            content: "Hello KumoBot".into(),
            bot_id: None,
        };
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/sessions/{}/messages", sess.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&send_req).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ack: SendMessageResponse = read_json(resp).await;
        assert!(ack.accepted);

        // Wait briefly for mock turn to finish and check events + messages
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/events?since=0")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let events: Vec<EventEnvelope> = read_json(resp).await;
        assert!(!events.is_empty());

        // Unknown /api route stays 404 JSON (does not fall back to index.html)
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/nonexistent")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        // Non-API route falls back to SPA index.html
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/approvals/view")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let html = String::from_utf8(
            axum::body::to_bytes(resp.into_body(), 64 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains("KumoUI"));
    }

    #[tokio::test]
    async fn approval_decide_endpoint_is_idempotent_and_vault_masks_secrets() {
        let h = setup_test_app(false).await;

        let apr = h
            .state
            .approval_gate
            .request_approval(
                None,
                None,
                ApprovalKind::ShellExec,
                "Run cargo test".into(),
                json!({ "command": "cargo test" }),
            )
            .await
            .unwrap();

        let decide_req = DecideApprovalRequest {
            decision: ApprovalDecision::Approve,
            decided_by: "tester".into(),
            reason: None,
        };

        let resp1 = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/approvals/{}/decide", apr.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&decide_req).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp1.status(), StatusCode::OK);
        let d1: DecideApprovalResponse = read_json(resp1).await;
        assert_eq!(d1.approval.status, ApprovalStatus::Approved);
        assert!(!d1.idempotent_replay);

        // Second call with Deny must replay Approved idempotently!
        let deny_req = DecideApprovalRequest {
            decision: ApprovalDecision::Deny,
            decided_by: "second-client".into(),
            reason: None,
        };
        let resp2 = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/approvals/{}/decide", apr.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&deny_req).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp2.status(), StatusCode::OK);
        let d2: DecideApprovalResponse = read_json(resp2).await;
        assert_eq!(d2.approval.status, ApprovalStatus::Approved);
        assert!(d2.idempotent_replay);

        // Vault set + list masks secret value
        let vault_req = SetVaultKeyRequest {
            key_name: "openai_api_key".into(),
            secret_value: "sk-super-secret-value-12345".into(),
            provider_hint: Some("openai".into()),
        };
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/vault/keys")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&vault_req).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let entry: VaultKeyEntry = read_json(resp).await;
        assert!(!entry.masked_preview.contains("super-secret"));
    }

    #[tokio::test]
    async fn providers_catalog_test_and_bot_provider_config_roundtrip() {
        use kumo_proto::{
            AcpPreset, ProviderCatalogEntry, ProviderConfig, ProviderTestRequest,
            ProviderTestResponse, WireProtocol,
        };

        let h = setup_test_app(false).await;

        // GET /api/providers
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/providers")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let catalog: Vec<ProviderCatalogEntry> = read_json(resp).await;
        assert!(catalog.iter().any(|c| c.id == "token_harbor"));
        assert!(catalog.iter().any(|c| c.id == "acp_opencode"));
        assert!(catalog.iter().any(|c| c.id == "acp_antigravity"));
        assert!(catalog.iter().any(|c| c.id == "copilot_sdk"));

        // POST /api/bots with TokenHarbor provider_config
        let create_th = CreateBotRequest {
            name: "TokenHarbor Prime".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::TokenHarbor,
            model: "deepseek-v4.1-flash:free".into(),
            base_url: Some("https://tokenharbor.ai/v1".into()),
            provider_config: Some(ProviderConfig {
                wire_protocol: Some(WireProtocol::Anthropic),
                ..Default::default()
            }),
            system_prompt: "TokenHarbor bot".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(2),
        };
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/bots")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&create_th).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let created_bot: BotProfile = read_json(resp).await;
        assert_eq!(created_bot.provider, ProviderKind::TokenHarbor);
        assert_eq!(
            created_bot.provider_config.as_ref().and_then(|c| c.wire_protocol),
            Some(WireProtocol::Anthropic)
        );

        // POST /api/providers/test without Vault key returns ok=false cleanly
        let test_req = ProviderTestRequest {
            provider: ProviderKind::TokenHarbor,
            acp_preset: None,
            base_url: None,
            model: None,
            provider_config: None,
            bot_id: None,
        };
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/providers/test")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&test_req).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let test_res: ProviderTestResponse = read_json(resp).await;
        assert!(!test_res.ok);
        assert!(
            test_res
                .error
                .as_deref()
                .unwrap_or("")
                .contains("tokenharbor_api_key")
        );

        // Mock test succeeds
        let mock_req = ProviderTestRequest {
            provider: ProviderKind::Mock,
            acp_preset: Some(AcpPreset::OpenCode),
            base_url: None,
            model: None,
            provider_config: None,
            bot_id: None,
        };
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/providers/test")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&mock_req).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let mock_res: ProviderTestResponse = read_json(resp).await;
        assert!(mock_res.ok);
    }
}
