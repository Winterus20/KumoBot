use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::get;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalStatus, BotProfile, BotRole, CreateBotRequest,
    DecideApprovalRequest, DecideApprovalResponse, EventEnvelope, EventKind, ProviderCatalogEntry,
    ProviderInstallKind, ProviderKind, ProviderSetupStep, SendMessageRequest, SendMessageResponse,
    SetVaultKeyRequest, VaultKeyEntry,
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
use kumo_provider::{MockProvider, MockTurn};
use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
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

    let computer_control = Arc::new(kumo_security::ComputerControl::new());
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
        computer_control: Some(computer_control.clone()),
        computer_sessions: ComputerSessionManager::new(Some(computer_control)),
        clocks_sink: Arc::new(kumo_computer::clocks::SixClocksSink::new(
            temp_dir.join("clocks"),
        )),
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
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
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
async fn message_search_returns_hits_for_query_and_clamps_limit() {
    let h = setup_test_app().await;
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    let bot = bots[0].clone();

    for text in ["deploy the alpha-7 build", "unrelated chatter"] {
        h.state
            .db
            .append_message(kumo_store::NewMessage {
                id: None,
                bot_id: bot.id.clone(),
                role: kumo_proto::MessageRole::User,
                content_text: text.into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }

    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=alpha-7", bot.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let hits: Vec<kumo_proto::MessageDto> = read_json(resp).await;
    assert_eq!(hits.len(), 1, "only the matching message must come back");
    assert!(hits[0].content_text.contains("alpha-7"));
    assert_eq!(hits[0].bot_id, bot.id);

    // limit=0 clamps up to 1 instead of returning nothing.
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=chatter&limit=0", bot.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let hits: Vec<kumo_proto::MessageDto> = read_json(resp).await;
    assert_eq!(hits.len(), 1, "limit=0 must clamp to one hit");

    // A query with no matches is an empty list, not an error.
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=zzzznope", bot.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let hits: Vec<kumo_proto::MessageDto> = read_json(resp).await;
    assert!(hits.is_empty());
}

#[tokio::test]
async fn message_search_rejects_blank_query_and_unknown_bot() {
    let h = setup_test_app().await;
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    let primary = bots[0].clone();

    // Whitespace-only terms are trimmed away -> 400.
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=%20%20", primary.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let text = body_text(resp).await;
    assert!(text.contains("search query cannot be empty"), "{text}");

    // Missing q behaves the same: an empty string trims to nothing.
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search", primary.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Unknown bot without any q: the bot check runs first, so this is a 404
    // and not the blank-query 400 the caller would otherwise get.
    let resp = get_with_router(&h.router, "/api/bots/nope/messages/search").await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let text = body_text(resp).await;
    // Not just "not found": the fallback route answers that too, so the
    // message must name the bot the handler looked up.
    assert!(text.contains("bot 'nope' not found"), "{text}");

    // An over-long query is refused instead of becoming unbounded FTS work.
    let long = "x".repeat(257);
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q={long}", primary.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let text = body_text(resp).await;
    assert!(text.contains("search query is too long"), "{text}");
}

/// A cleared conversation must not resurface in in-chat search: `clear`
/// archives the messages (`archived_at`), the FTS row survives, and only the
/// store query's archive filter keeps the hit out.
#[tokio::test]
async fn message_search_never_returns_archived_messages() {
    let h = setup_test_app().await;
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    let bot = bots[0].clone();

    h.state
        .db
        .append_message(kumo_store::NewMessage {
            id: None,
            bot_id: bot.id.clone(),
            role: kumo_proto::MessageRole::User,
            content_text: "archived_marker_77 lives here".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 1,
            raw_artifact_path: None,
        })
        .await
        .unwrap();
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=archived_marker_77", bot.id),
    )
    .await;
    let hits: Vec<kumo_proto::MessageDto> = read_json(resp).await;
    assert_eq!(hits.len(), 1, "the live message is searchable");

    h.state
        .db
        .archive_bot_messages(&bot.id)
        .await
        .expect("clear path archives every message");
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=archived_marker_77", bot.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let hits: Vec<kumo_proto::MessageDto> = read_json(resp).await;
    assert!(
        hits.is_empty(),
        "archived (cleared) messages must not come back: {hits:?}"
    );
}

/// `limit` is clamped, not trusted: 55 matching messages with `limit=1000`
/// must come back as at most the server's 50-row ceiling.
#[tokio::test]
async fn message_search_clamps_an_oversized_limit() {
    let h = setup_test_app().await;
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    let bot = bots[0].clone();

    for i in 0..55 {
        h.state
            .db
            .append_message(kumo_store::NewMessage {
                id: None,
                bot_id: bot.id.clone(),
                role: kumo_proto::MessageRole::User,
                content_text: format!("clampmarker row {i}"),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }

    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=clampmarker&limit=1000", bot.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let hits: Vec<kumo_proto::MessageDto> = read_json(resp).await;
    assert_eq!(hits.len(), 50, "ceiling is 50 rows, not 1000");

    // A negative limit clamps to one row instead of failing serde.
    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/messages/search?q=clampmarker&limit=-3", bot.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let hits: Vec<kumo_proto::MessageDto> = read_json(resp).await;
    assert_eq!(hits.len(), 1, "negative limit clamps up to one");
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
        assert_eq!(
            resp.status(),
            StatusCode::CONFLICT,
            "primary delete mode={mode}"
        );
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

// ---------------------------------------------------------------------------
// Computer session routes (contract §10.2)
// ---------------------------------------------------------------------------

/// RAII guard for `KUMO_COMPUTER_DRIVER_BIN`: points the driver resolver
/// at a nonexistent absolute path (authoritative override -> MissingBinary)
/// and restores the prior value on drop.
struct DriverBinGuard {
    prior: Option<std::ffi::OsString>,
}

impl DriverBinGuard {
    fn set_to_nonexistent() -> Self {
        let prior = std::env::var_os(kumo_mcp::computer_registration::COMPUTER_DRIVER_BIN_ENV);
        let bogus = std::env::temp_dir().join("kumo-no-such-cua-driver.exe");
        std::env::set_var(
            kumo_mcp::computer_registration::COMPUTER_DRIVER_BIN_ENV,
            bogus.as_os_str(),
        );
        Self { prior }
    }
}

impl Drop for DriverBinGuard {
    fn drop(&mut self) {
        match &self.prior {
            Some(value) => std::env::set_var(
                kumo_mcp::computer_registration::COMPUTER_DRIVER_BIN_ENV,
                value,
            ),
            None => std::env::remove_var(kumo_mcp::computer_registration::COMPUTER_DRIVER_BIN_ENV),
        }
    }
}

async fn create_computer_bot(h: &TestHarness, name: &str) -> BotProfile {
    let req = CreateBotRequest {
        computer: Some(kumo_proto::ComputerConfig {
            mode: kumo_proto::ComputerMode::Computer,
            ..Default::default()
        }),
        name: name.to_string(),
        role: Some(BotRole::Worker),
        provider: ProviderKind::OpenAiCompat,
        model: "test-v1".to_string(),
        base_url: None,
        provider_config: None,
        system_prompt: "test bot".to_string(),
        is_primary: Some(false),
        enabled_plugins: Some(Vec::new()),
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
                .body(Body::from(serde_json::to_vec(&req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    read_json(resp).await
}

async fn post_json(
    h: &TestHarness,
    uri: String,
    body: serde_json::Value,
) -> axum::response::Response {
    h.router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn unknown_bot_is_404_on_every_route() {
    let h = setup_test_app().await;
    let base = "/api/bots/no_such_bot/computer";
    let cases: Vec<(&str, Method, String, serde_json::Value)> = vec![
        ("get", Method::GET, base.to_string(), json!(null)),
        ("start", Method::POST, format!("{base}/start"), json!({})),
        (
            "takeover",
            Method::POST,
            format!("{base}/takeover"),
            json!({"action": "take", "request_id": "r1"}),
        ),
        ("stop", Method::POST, format!("{base}/stop"), json!({})),
        (
            "target",
            Method::POST,
            format!("{base}/target"),
            json!({"pid": 1, "window_id": 2}),
        ),
    ];
    for (label, method, uri, body) in cases {
        let mut builder = Request::builder().method(method).uri(uri);
        let payload = if body.is_null() {
            Body::empty()
        } else {
            builder = builder.header("content-type", "application/json");
            Body::from(serde_json::to_vec(&body).unwrap())
        };
        let resp = h
            .router
            .clone()
            .oneshot(builder.body(payload).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{label} must 404");
    }
    let resp = get_with_router(
        &h.router,
        "/api/bots/no_such_bot/computer/frame?target=window",
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND, "frame must 404");
}

#[tokio::test]
async fn start_with_mode_off_is_409() {
    let h = setup_test_app().await;
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    let primary = &bots[0];
    // The shared fixture's primary now carries the Computer default;
    // switch it Off explicitly — this test pins the Off → 409 path.
    h.state
        .bot_manager
        .update_bot(
            &primary.id,
            kumo_proto::UpdateBotRequest {
                computer: Some(kumo_proto::ComputerConfig {
                    mode: kumo_proto::ComputerMode::Off,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let stored = h
        .state
        .bot_manager
        .get_bot(&primary.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.computer.mode, kumo_proto::ComputerMode::Off);

    let resp = post_json(
        &h,
        format!("/api/bots/{}/computer/start", primary.id),
        json!({}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let text = body_text(resp).await;
    assert!(
        text.contains("off"),
        "body must say the mode is off: {text}"
    );
}

#[tokio::test]
async fn start_without_driver_is_409_and_get_reports_reason() {
    let _guard = DriverBinGuard::set_to_nonexistent();
    let h = setup_test_app().await;
    let bot = create_computer_bot(&h, "No Driver Bot").await;

    let resp = post_json(
        &h,
        format!("/api/bots/{}/computer/start", bot.id),
        json!({}),
    )
    .await;
    assert_eq!(
        resp.status(),
        StatusCode::CONFLICT,
        "missing driver must 409"
    );
    let text = body_text(resp).await;
    assert!(text.contains("driver unavailable"), "{text}");

    let resp = get_with_router(&h.router, &format!("/api/bots/{}/computer", bot.id)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let dto: kumo_proto::ComputerSessionDto = read_json(resp).await;
    assert_eq!(dto.state, kumo_proto::ComputerSessionState::NoDriver);
    assert!(!dto.driver.available);
    assert_eq!(
        dto.driver.reason,
        Some(kumo_proto::ComputerDriverUnavailableReason::MissingBinary)
    );
}

#[tokio::test]
async fn stop_is_idempotent() {
    let h = setup_test_app().await;
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    let primary = &bots[0];

    for attempt in 1..=2 {
        let resp = post_json(
            &h,
            format!("/api/bots/{}/computer/stop", primary.id),
            json!({}),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK, "attempt {attempt}");
        let resp_body: kumo_proto::ComputerStopResponse = read_json(resp).await;
        assert!(!resp_body.stopped, "attempt {attempt}: nothing was running");
        assert!(!resp_body.cancelled_turn, "attempt {attempt}");
    }
}

#[tokio::test]
async fn stop_cancels_running_turn() {
    let h = setup_test_app().await;
    let bot = create_computer_bot(&h, "Busy Bot").await;

    // A shell_exec tool call parks the turn in the approval wait (300 s
    // default), which makes "turn active" deterministic to observe.
    h.state.agent_loop.register_provider(
        &bot.id,
        Arc::new(MockProvider::from_turns(vec![MockTurn::tool_call(
            "call_1",
            "shell_exec",
            json!({"command": "echo hi"}),
        )])),
    );
    let send = SendMessageRequest {
        content: "run it".into(),
        attachment_ids: Vec::new(),
    };
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/bots/{}/messages", bot.id))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&send).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let mut active = false;
    for _ in 0..100 {
        if h.state.agent_loop.is_turn_active(&bot.id) {
            active = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(active, "turn must be parked/active before stop");

    let resp = post_json(&h, format!("/api/bots/{}/computer/stop", bot.id), json!({})).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: kumo_proto::ComputerStopResponse = read_json(resp).await;
    assert!(body.cancelled_turn, "stop must cancel the running turn");
}

#[tokio::test]
async fn frame_without_session_is_204_with_age() {
    let h = setup_test_app().await;
    let resp = get_with_router(&h.router, "/api/bots").await;
    let bots: Vec<BotProfile> = read_json(resp).await;
    let primary = &bots[0];

    let resp = get_with_router(
        &h.router,
        &format!("/api/bots/{}/computer/frame?target=window", primary.id),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert!(
        resp.headers().contains_key("x-kumo-frame-age-ms"),
        "204 must carry the last-frame age header"
    );
    assert!(resp.headers().contains_key("x-kumo-driver-reason"));
    let bytes = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
    assert!(bytes.is_empty(), "204 body must be empty");
}

#[tokio::test]
async fn mode_off_patch_tears_down_session() {
    let _guard = DriverBinGuard::set_to_nonexistent();
    let h = setup_test_app().await;
    let bot = create_computer_bot(&h, "Toggle Bot").await;

    // Start fails (no driver) and lands the session on NoDriver.
    let resp = post_json(
        &h,
        format!("/api/bots/{}/computer/start", bot.id),
        json!({}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let resp = get_with_router(&h.router, &format!("/api/bots/{}/computer", bot.id)).await;
    let dto: kumo_proto::ComputerSessionDto = read_json(resp).await;
    assert_eq!(dto.state, kumo_proto::ComputerSessionState::NoDriver);

    // PATCH mode Off -> synchronous teardown -> state Off (not NoDriver).
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/bots/{}", bot.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({"computer": {"mode": "off"}})).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let updated: BotProfile = read_json(resp).await;
    assert_eq!(updated.computer.mode, kumo_proto::ComputerMode::Off);

    let resp = get_with_router(&h.router, &format!("/api/bots/{}/computer", bot.id)).await;
    let dto: kumo_proto::ComputerSessionDto = read_json(resp).await;
    assert_eq!(dto.state, kumo_proto::ComputerSessionState::Off);

    // And start is refused again while the mode is off.
    let resp = post_json(
        &h,
        format!("/api/bots/{}/computer/start", bot.id),
        json!({}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let text = body_text(resp).await;
    assert!(text.contains("off"), "{text}");
}

#[tokio::test]
async fn mode_browser_patch_tears_down_session_and_start_is_409() {
    // ORTA #2: PATCH Computer -> Browser must tear the computer session
    // down like Off does; a live session must not keep living in a mode
    // where the driver surface does not exist.
    let _guard = DriverBinGuard::set_to_nonexistent();
    let h = setup_test_app().await;
    let bot = create_computer_bot(&h, "Browser Toggle Bot").await;

    // Land the session on NoDriver first (failed start, no driver binary).
    let resp = post_json(
        &h,
        format!("/api/bots/{}/computer/start", bot.id),
        json!({}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let resp = get_with_router(&h.router, &format!("/api/bots/{}/computer", bot.id)).await;
    let dto: kumo_proto::ComputerSessionDto = read_json(resp).await;
    assert_eq!(dto.state, kumo_proto::ComputerSessionState::NoDriver);

    // PATCH mode Browser -> synchronous computer teardown -> state Off.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/bots/{}", bot.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({"computer": {"mode": "browser"}})).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let updated: BotProfile = read_json(resp).await;
    assert_eq!(updated.computer.mode, kumo_proto::ComputerMode::Browser);

    let resp = get_with_router(&h.router, &format!("/api/bots/{}/computer", bot.id)).await;
    let dto: kumo_proto::ComputerSessionDto = read_json(resp).await;
    assert_eq!(
        dto.state,
        kumo_proto::ComputerSessionState::Off,
        "Browser switch must not leave a live/NoDriver computer session behind"
    );

    // Start is refused in Browser mode (real HTTP start path).
    let resp = post_json(
        &h,
        format!("/api/bots/{}/computer/start", bot.id),
        json!({}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let text = body_text(resp).await;
    assert!(text.contains("browser"), "{text}");
}

#[tokio::test]
async fn stop_preserves_no_driver_state() {
    // Small fix: an explicit stop on a NoDriver session reports
    // `stopped: false` and must not overwrite the NoDriver verdict
    // (which carries the unavailable reason) with `Stopped`.
    let _guard = DriverBinGuard::set_to_nonexistent();
    let h = setup_test_app().await;
    let bot = create_computer_bot(&h, "NoDriver Stop Bot").await;

    let resp = post_json(
        &h,
        format!("/api/bots/{}/computer/start", bot.id),
        json!({}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);

    let resp = post_json(&h, format!("/api/bots/{}/computer/stop", bot.id), json!({})).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: kumo_proto::ComputerStopResponse = read_json(resp).await;
    assert!(!body.stopped, "nothing was running");
    assert_eq!(
        body.session.state,
        kumo_proto::ComputerSessionState::NoDriver,
        "stop must not erase the NoDriver reason"
    );

    let resp = get_with_router(&h.router, &format!("/api/bots/{}/computer", bot.id)).await;
    let dto: kumo_proto::ComputerSessionDto = read_json(resp).await;
    assert_eq!(dto.state, kumo_proto::ComputerSessionState::NoDriver);
    assert_eq!(
        dto.driver.reason,
        Some(kumo_proto::ComputerDriverUnavailableReason::MissingBinary)
    );
}

#[tokio::test]
async fn computer_audit_trail_route_answers_a_deleted_bot_and_registers_globally() {
    let h = setup_test_app().await;
    // A bot that is not in `bots` at all: exactly the "deleted bot" the
    // trail is designed to answer for (the store keeps no foreign key).
    let ghost = "bot_deleted_ghost";
    for (decision, hard) in [("auto_allow", None), ("asked_denied", Some("send"))] {
        h.state
            .db
            .insert_computer_action_audit(&kumo_store::NewComputerActionAudit {
                bot_id: ghost.to_string(),
                turn_id: "turn_ghost".to_string(),
                server_id: "browser-b1".to_string(),
                tool_name: "mcp__browser-b1__browser_click".to_string(),
                permission_level: "open".to_string(),
                decision: decision.to_string(),
                reason: "open_mode".to_string(),
                risk: "none".to_string(),
                hard_class: hard.map(str::to_string),
                profile_kind: "isolated".to_string(),
            })
            .await
            .unwrap();
    }

    // The global route exists at the top level (not under /bots) and answers
    // the deleted bot's decisions instead of a 404.
    let resp = get_with_router(&h.router, &format!("/api/computer-audit?bot_id={ghost}")).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let rows: Vec<serde_json::Value> = read_json(resp).await;
    assert_eq!(rows.len(), 2, "the deleted bot's trail comes back: {rows:?}");
    assert!(rows.iter().all(|row| row["bot_id"] == json!(ghost)));
    assert_eq!(rows[0]["decision"], json!("asked_denied"), "newest first");
    assert_eq!(rows[0]["gate_kind"], json!("mcp"), "v22 column is on the wire");
    assert_eq!(rows[1]["permission_level"], json!("open"));

    // Unfiltered: the whole trail, the deleted bot included.
    let resp = get_with_router(&h.router, "/api/computer-audit").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let all: Vec<serde_json::Value> = read_json(resp).await;
    assert_eq!(all.len(), 2);

    // The bot-scoped endpoint keeps its own contract: an unknown bot is a
    // 404 there, which is exactly why the trail route had to exist.
    let resp = get_with_router(&h.router, &format!("/api/bots/{ghost}/computer-audit")).await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}
