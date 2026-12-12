use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::get;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalStatus, BotProfile, BotRole, CreateBotRequest,
    DecideApprovalRequest, DecideApprovalResponse, EventEnvelope, EventKind,
    ProviderCatalogEntry, ProviderInstallKind, ProviderKind, ProviderSetupStep,
    SendMessageRequest, SendMessageResponse, SetVaultKeyRequest, VaultKeyEntry,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::broadcast;
use tower::ServiceExt;
use uuid::Uuid;

use kumo_agent::{AgentConfig, AgentLoop};
use kumo_bots::BotManager;
use kumo_hooks::PluginManager;
use kumo_mcp::McpManager;
use kumo_memory::{MemoryConfig, MemoryEngine};
use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
use kumo_provider::{MockProvider, MockTurn};
use kumo_security::{ApprovalGate, Vault};
use kumo_store::Db;

use super::*;
use axum::error_handling::HandleErrorLayer;
use axum::Router;
use kumo_external::ExternalAgentManager;
use tower::timeout::TimeoutLayer;

mod approvals_providers_tests;
mod limits_tests;
mod static_ui_tests;
mod ws_tests;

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

async fn setup_test_app() -> TestHarness {
    setup_test_app_with_limits(ServerLimits::default()).await
}

async fn setup_test_app_with_limits(server_limits: ServerLimits) -> TestHarness {
    let temp_dir =
        std::env::temp_dir().join(format!("kumo_server_test_{}", Uuid::new_v4().simple()));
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
    let primary = bot_manager
        .create_bot(CreateBotRequest {
                computer: None,
            name: "Kumo Prime".to_string(),
            role: Some(BotRole::Primary),
            provider: ProviderKind::OpenAiCompat,
            model: "test-v1".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: "You are Kumo Prime, the primary assistant.".to_string(),
            is_primary: Some(true),
            enabled_plugins: Some(Vec::new()),
            max_delegation_depth: Some(3),
            appearance: None,
        })
        .await
        .unwrap();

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
    agent_loop.register_provider(
        &primary.id,
        Arc::new(MockProvider::from_turns(vec![MockTurn::text(
            "hello from test double",
        )])),
    );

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
        server_limits,
    };
    // Exercise the API-only variant explicitly so existing tests
    // (including the non-API 404 case) are independent of any ambient
    // KUMO_UI_DIR in the test environment.
    let router = build_router_with_static_dir(state.clone(), None);
    TestHarness {
        router,
        state,
        temp_dir,
    }
}

async fn read_json<T: serde::de::DeserializeOwned>(resp: axum::response::Response) -> T {
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn get_with_router(router: &Router, uri: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn body_text(resp: axum::response::Response) -> String {
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[tokio::test]
async fn telemetry_refresh_without_prober_returns_current_telemetry() {
    let h = setup_test_app().await;

    // Empty-body and rail-scoped refresh both degrade to a plain
    // telemetry read when no prober is wired (test AppState has none).
    for (label, body, content_type) in [
        ("empty body", "", None),
        ("empty json", "{}", Some("application/json")),
        (
            "rail scoped",
            "{\"rail_id\":\"copilot_sdk\"}",
            Some("application/json"),
        ),
    ] {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri("/api/telemetry/refresh");
        if let Some(ct) = content_type {
            builder = builder.header("content-type", ct);
        }
        let resp = h
            .router
            .clone()
            .oneshot(builder.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{label} refresh must be 200");
        let telemetry: kumo_proto::TelemetrySummary = read_json(resp).await;
        assert_eq!(telemetry.total_prompt_tokens, 0, "{label}");
        assert!(telemetry.providers.is_empty(), "{label}");
    }
}
#[tokio::test]
async fn health_bots_and_api_routes_work() {
    let h = setup_test_app().await;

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
    let health: kumo_proto::HealthResponse = read_json(resp).await;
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
                computer: None,
        name: "Reviewer".into(),
        role: Some(BotRole::Worker),
        provider: ProviderKind::OpenAiCompat,
        model: "test-v1".into(),
        base_url: None,
        provider_config: None,
        system_prompt: "Review carefully.".into(),
        is_primary: Some(false),
        enabled_plugins: None,
        max_delegation_depth: Some(2),
        appearance: None,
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

    // Route the promoted worker bot to the test double provider.
    h.state.agent_loop.register_provider(
        &promoted.id,
        Arc::new(MockProvider::from_turns(vec![MockTurn::text(
            "hello from test double",
        )])),
    );

    // POST /api/bots/{id}/messages -> starts turn cleanly (the bot is the chat)
    let send_req = SendMessageRequest {
        content: "Hello KumoBot".into(),
        attachment_ids: Vec::new(),
    };
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/bots/{}/messages", promoted.id))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&send_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let ack: SendMessageResponse = read_json(resp).await;
    assert!(ack.accepted);
    assert_eq!(ack.bot_id, promoted.id);

    // The deleted /api/sessions routes stay gone.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/sessions")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    // Wait briefly for the test-double turn to finish and check events + messages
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

    // Unknown /api route stays 404 JSON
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

    // Non-API route is 404: static UI hosting was removed (plan 11, sec. 3.5)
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
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bot_delete_archive_complete_and_primary_guard_routes_work() {
    let h = setup_test_app().await;

    // Default primary bot from setup.
    let resp = get_with_router(&h.router, "/api/bots").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let bots: Vec<BotProfile> = read_json(resp).await;
    assert_eq!(bots.len(), 1);
    let primary = bots[0].clone();
    assert!(primary.is_primary);

    // Create a worker bot and give it one stored message.
    let create_worker = CreateBotRequest {
                computer: None,
        name: "Delete Me".into(),
        role: Some(BotRole::Worker),
        provider: ProviderKind::OpenAiCompat,
        model: "test-v1".into(),
        base_url: None,
        provider_config: None,
        system_prompt: "Short-lived worker.".into(),
        is_primary: Some(false),
        enabled_plugins: None,
        max_delegation_depth: Some(2),
        appearance: None,
    };
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/bots")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&create_worker).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let worker: BotProfile = read_json(resp).await;
    h.state
        .db
        .append_message(kumo_store::NewMessage {
            id: None,
            bot_id: worker.id.clone(),
            role: kumo_proto::MessageRole::User,
            content_text: "archive me".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 1,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    // Primary bot cannot be deleted in either mode.
    for mode in ["archive", "complete"] {
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/bots/{}/delete", primary.id))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({ "mode": mode })).unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT, "primary delete mode={mode}");
    }

    // Archive-delete the worker.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/bots/{}/delete", worker.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "mode": "archive" })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let deleted: kumo_proto::DeleteBotResponse = read_json(resp).await;
    assert_eq!(deleted.bot_id, worker.id);
    assert_eq!(deleted.mode, kumo_proto::BotDeleteMode::Archive);
    assert!(deleted.archived_messages >= 1);

    // Archived bot leaves the active roster and appears in /archived.
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    assert!(!bots.iter().any(|b| b.id == worker.id));
    let resp = get_with_router(&h.router, "/api/bots/archived").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let archived: Vec<kumo_proto::ArchivedBotSummary> = read_json(resp).await;
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].id, worker.id);
    assert!(archived[0].archived_messages >= 1);
    assert!(!archived[0].deleted_at.is_empty());

    // Permanent delete of the archived bot removes it everywhere.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/bots/archived/{}", worker.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let gone: kumo_proto::DeleteBotResponse = read_json(resp).await;
    assert_eq!(gone.bot_id, worker.id);
    assert_eq!(gone.mode, kumo_proto::BotDeleteMode::Complete);
    let resp = get_with_router(&h.router, "/api/bots/archived").await;
    let archived: Vec<kumo_proto::ArchivedBotSummary> = read_json(resp).await;
    assert!(archived.is_empty());
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    assert!(!bots.iter().any(|b| b.id == worker.id));
    assert!(bots.iter().any(|b| b.id == primary.id));
}
