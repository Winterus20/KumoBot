//! Axum HTTP + WebSocket/SSE server.
//!
//! The native Rune client talks to `/api` and `/ws` only; static UI hosting
//! stays off by default (plan 11 §3.5) and is re-enabled opt-in by setting
//! the `KUMO_UI_DIR` environment variable (see [`UI_DIR_ENV_VAR`]).

mod handlers;
mod ws;

pub use handlers::cleanup_unbound_uploads;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::error_handling::HandleErrorLayer;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::Extension;
use axum::Json;
use axum::Router;
use kumo_proto::EventEnvelope;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, Semaphore};
use tower::timeout::TimeoutLayer;
use tower::{ServiceBuilder, ServiceExt};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing::warn;

use kumo_agent::AgentLoop;
use kumo_bots::BotManager;
use kumo_external::ExternalAgentManager;
use kumo_hooks::PluginManager;
use kumo_mcp::McpManager;
use kumo_memory::MemoryEngine;
use kumo_provider::ProviderLoginManager;
use kumo_security::{ApprovalGate, Vault};
use kumo_store::Db;

pub use handlers::{ApiError, CancelBotResponse, DeleteVaultKeyResponse};

/// Hard cap on any request body accepted by the API (1 MiB).
///
/// The daemon can `shell_exec` and write files, so a single unreasonably large
/// `POST` must not be able to pin memory before authorization even runs.
pub const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;

/// Environment variable enabling opt-in static UI hosting.
///
/// When set to a directory path, `build_router` also serves that directory
/// with `ServeDir` (unknown non-API GETs fall back to its `index.html`).
/// Unset, empty, or whitespace-only keeps the API-only behavior that plan
/// 11 §3.5 settled on. Read once per router build.
pub const UI_DIR_ENV_VAR: &str = "KUMO_UI_DIR";

/// Transport-level resource limits for the HTTP server.
#[derive(Debug, Clone)]
pub struct ServerLimits {
    /// Max concurrent in-flight `/api` requests. `0` means unlimited.
    ///
    /// WebSocket connections do not consume a permit, so open UIs can never
    /// starve the request path.
    pub concurrency_limit: usize,
    /// Upper bound for a single `/api` request once it holds a permit.
    ///
    /// `/ws` is outside this deadline (see `build_router`).
    /// Waiting for a permit is bounded by the same value, so a saturated server
    /// rejects a request with 503 instead of queueing it forever.
    pub request_timeout: Duration,
    /// Extra origins allowed by CORS on top of the built-in loopback/Tauri set.
    pub allowed_origins: Vec<String>,
}

impl Default for ServerLimits {
    fn default() -> Self {
        Self {
            concurrency_limit: 64,
            // Comfortably above the provider HTTP timeouts (120 s), so a slow
            // upstream never looks like a dead daemon.
            request_timeout: Duration::from_secs(180),
            allowed_origins: Vec::new(),
        }
    }
}

/// Out-of-band quota prober injected by kumod (wraps
/// ExternalAgentManager::probe_rail_quota / probe_all_rails).
///
/// The server owns no probe logic of its own: POST /api/telemetry/refresh
/// asks this trait for fresh windows and persists them as quota
/// observations. None in AppState means refresh is a no-op that still
/// returns current telemetry. Boxed futures keep the trait dyn-compatible
/// without a helper crate.
pub trait QuotaRefresher: Send + Sync {
    fn refresh_rail(
        &self,
        rail_id: &str,
    ) -> Pin<Box<dyn Future<Output = Vec<kumo_external::QuotaProbeResult>> + Send + '_>>;
    fn refresh_all(
        &self,
    ) -> Pin<Box<dyn Future<Output = Vec<kumo_external::QuotaProbeResult>> + Send + '_>>;
}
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
    /// Quota prober for POST /api/telemetry/refresh; None in tests and
    /// any embedding that does not wire probes (refresh then just re-reads).
    pub quota_prober: Option<Arc<dyn QuotaRefresher>>,
    pub provider_login: ProviderLoginManager,
    pub event_tx: broadcast::Sender<EventEnvelope>,
    pub started_at: Instant,
    pub server_limits: ServerLimits,
}

/// Build the complete Axum router for `kumod` (API routes and `/ws`).
///
/// When the [`UI_DIR_ENV_VAR`] environment variable names a directory,
/// that directory is also served as static files; with the variable unset
/// the router stays API-only, exactly as before.
pub fn build_router(state: AppState) -> Router {
    build_router_with_static_dir(state, static_ui_dir_from_env())
}

/// Router construction with an explicit static UI directory: `Some`
/// enables opt-in static hosting, `None` keeps the API-only behavior.
/// Production entry points go through [`build_router`], which resolves the
/// directory from the environment once per call; tests call this helper
/// directly so they never depend on (or mutate) the ambient environment.
fn build_router_with_static_dir(state: AppState, static_ui_dir: Option<PathBuf>) -> Router {
    let limits = state.server_limits.clone();

    let api_router = Router::new()
        .route("/health", get(handlers::get_health))
        .route("/bots", get(handlers::list_bots).post(handlers::create_bot))
        .route("/bots/{id}", patch(handlers::update_bot))
        .route("/bots/{id}/primary", post(handlers::set_primary_bot))
        .route("/bots/{id}/delete", post(handlers::delete_bot))
        .route("/bots/archived", get(handlers::list_archived_bots))
        .route("/bots/archived/{id}", delete(handlers::delete_archived_bot))
        .route("/bots/{id}/memories", get(handlers::list_bot_memories))
        .route(
            "/bots/{id}/archived-messages",
            delete(handlers::delete_archived_messages),
        )
        .route("/memories/{id}", patch(handlers::update_memory_pin))
        .route(
            "/bots/{id}/messages",
            get(handlers::list_messages).post(handlers::send_message),
        )
        .route("/uploads", post(handlers::upload_attachment))
        .route("/bots/{id}/cancel", post(handlers::cancel_bot))
        .route("/bots/{id}/clear", post(handlers::clear_bot))
        .route("/events", get(handlers::list_events))
        .route("/approvals", get(handlers::list_approvals))
        .route("/approvals/{id}/decide", post(handlers::decide_approval))
        .route("/plugins", get(handlers::list_plugins))
        .route("/plugins/{id}/reload", post(handlers::reload_plugin))
        .route("/plugins/{id}/approve", post(handlers::approve_plugin))
        .route("/plugins/logs", get(handlers::list_plugin_logs))
        .route("/ui/panels", get(handlers::list_ui_panels))
        .route("/ui/panels/{id}/action", post(handlers::dispatch_ui_action))
        .route(
            "/vault/keys",
            get(handlers::list_vault_keys).post(handlers::set_vault_key),
        )
        .route("/vault/keys/{key_name}", delete(handlers::delete_vault_key))
        .route(
            "/mcp/servers",
            get(handlers::list_mcp_servers).post(handlers::upsert_mcp_server),
        )
        .route("/telemetry", get(handlers::get_telemetry))
        .route("/telemetry/refresh", post(handlers::refresh_telemetry))
        .route("/providers", get(handlers::list_providers))
        .route("/providers/install", post(handlers::install_provider))
        .route("/providers/login", post(handlers::provider_login))
        .route("/providers/models", get(handlers::list_provider_models))
        .route("/providers/test", post(handlers::test_provider))
        .fallback(handlers::api_not_found);

    // Deadline and admission control are both scoped to `/api`, i.e. to request
    // handlers. `/ws` is deliberately outside them: a WebSocket is long-lived, and
    // this workspace has no SSE route yet, so any future long-lived handler must
    // not inherit a deadline or hold a permit for its whole lifetime.
    // (Currently axum answers the upgrade with 101 immediately, so a socket is
    // short-lived from the middleware's point of view either way; the scoping is
    // about intent and about not regressing when a streaming route is added.)
    //
    // `HandleErrorLayer` sits outside the timeout so tower's opaque `Elapsed`
    // boxed error becomes a real 408 instead of a dropped connection
    // (`ServiceBuilder` applies the first-added layer outermost).
    let api_router = api_router.layer(
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(handle_timeout_error))
            .layer(TimeoutLayer::new(limits.request_timeout)),
    );
    // Admission control wraps the deadline: a request that never gets a permit is
    // rejected by its own wait, so the client sees 503 (overload) rather than a
    // misleading 408 that suggests its handler timed out.
    let api_router =
        limit_concurrency(api_router, limits.concurrency_limit, limits.request_timeout);

    let mut router = Router::new()
        .nest("/api", api_router)
        .route("/ws", get(ws::ws_handler));

    // Opt-in static hosting (default off): only routes no API/WS handler
    // matched land here, and only GET/HEAD requests are served files, so
    // API routing and its JSON 404s are unaffected either way.
    if let Some(static_ui_dir) = static_ui_dir {
        if !static_ui_dir.is_dir() {
            warn!(dir = %static_ui_dir.display(), "static UI dir is not a directory; static hosting will 404");
        }
        router = router
            .fallback(static_ui_handler)
            .layer(Extension(static_ui_dir));
    }

    router
        .layer(cors_layer(&limits.allowed_origins))
        .layer(TraceLayer::new_for_http())
        .layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
        .with_state(state)
}

/// Resolve the static UI directory from `KUMO_UI_DIR`, read once per
/// router build.
fn static_ui_dir_from_env() -> Option<PathBuf> {
    parse_static_ui_dir(std::env::var_os(UI_DIR_ENV_VAR))
}

/// Interpretation of a raw `KUMO_UI_DIR` value: unset, empty, or
/// whitespace-only means static hosting stays disabled.
fn parse_static_ui_dir(raw: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let raw = raw?;
    if raw.to_string_lossy().trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(raw))
    }
}

/// Fallback for unmatched routes when static hosting is enabled: GET/HEAD
/// requests are served from the UI directory via `ServeDir` (files are
/// matched by extension, so `.wasm` gets `application/wasm`, and unknown
/// paths fall back to `index.html` for client-side routing), while every
/// other method keeps the API-only 404.
async fn static_ui_handler(Extension(dir): Extension<PathBuf>, req: Request) -> Response {
    if *req.method() != Method::GET && *req.method() != Method::HEAD {
        return StatusCode::NOT_FOUND.into_response();
    }
    let service = ServeDir::new(&dir).fallback(ServeFile::new(dir.join("index.html")));
    match service.oneshot(req).await {
        Ok(resp) => resp.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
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

/// Maps tower's opaque timeout error to a 408 JSON body.
async fn handle_timeout_error(err: tower::BoxError) -> Response {
    if err.is::<tower::timeout::error::Elapsed>() {
        (
            StatusCode::REQUEST_TIMEOUT,
            Json(json!({ "error": "request timed out" })),
        )
            .into_response()
    } else {
        warn!(error = %err, "unhandled middleware error");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "internal server error" })),
        )
            .into_response()
    }
}

/// Bounds in-flight requests so a burst cannot spawn unbounded work.
///
/// `tower::limit::ConcurrencyLimitLayer` would do the same, but the `limit`
/// feature of `tower` is not enabled in this workspace (and `Cargo.toml` is
/// owned elsewhere), so this is the equivalent on a shared `Semaphore`.
/// Requests that cannot get a permit within `queue_timeout` get a 503 instead
/// of queueing forever behind a saturated server.
fn limit_concurrency<S>(router: Router<S>, limit: usize, queue_timeout: Duration) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let permits = if limit == 0 {
        Semaphore::MAX_PERMITS
    } else {
        limit
    };
    let semaphore = Arc::new(Semaphore::new(permits));
    router.layer(middleware::from_fn(move |req: Request, next: Next| {
        let semaphore = Arc::clone(&semaphore);
        async move {
            let permit =
                match tokio::time::timeout(queue_timeout, Arc::clone(&semaphore).acquire_owned())
                    .await
                {
                    Ok(Ok(permit)) => permit,
                    Ok(Err(_)) => {
                        return (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({ "error": "server is shutting down" })),
                        )
                            .into_response();
                    }
                    Err(_) => {
                        warn!(
                            limit = permits,
                            timeout_ms = queue_timeout.as_millis() as u64,
                            "request concurrency limit saturated; rejecting request"
                        );
                        return (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({ "error": "server at capacity; retry shortly" })),
                        )
                            .into_response();
                    }
                };
            let response = next.run(req).await;
            drop(permit);
            response
        }
    }))
}

/// CORS policy: loopback dev servers, the Tauri shell, plus explicit extra origins.
fn cors_layer(extra_origins: &[String]) -> CorsLayer {
    // Normalization (trim/empty/repeat handling) lives in `origin_allowed`, so the
    // header predicate and the unit tests share exactly one implementation.
    let extra: Arc<Vec<String>> = Arc::new(extra_origins.to_vec());
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(
            move |origin: &axum::http::HeaderValue, _parts| {
                origin
                    .to_str()
                    .map(|value| origin_allowed(value, &extra))
                    .unwrap_or(false)
            },
        ))
        .allow_methods(Any)
        .allow_headers(Any)
}

/// Whether `origin` may call the API.
///
/// Allowed without configuration: any port on `http(s)://localhost`,
/// `http(s)://127.0.0.1`, `http(s)://[::1]`, the Tauri v2 shell origins
/// (`tauri://localhost`, `http://tauri.localhost`), and every entry of `extra`
/// (matched case-insensitively, exact after trimming whitespace and any
/// trailing slash on either side, so a `--allowed-origin https://x/` typo is
/// harmless).
///
/// Anything else is rejected; `null` (file://, sandboxed iframes) never matches.
fn origin_allowed(origin: &str, extra: &[String]) -> bool {
    let origin = origin.trim();
    let origin = origin.strip_suffix('/').unwrap_or(origin);
    if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
        return false;
    }
    if extra.iter().any(|allowed| {
        allowed
            .trim()
            .trim_end_matches('/')
            .eq_ignore_ascii_case(origin)
    }) {
        return true;
    }
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('@')
    {
        return false;
    }
    let scheme = scheme.to_ascii_lowercase();
    if scheme == "tauri" {
        return authority.eq_ignore_ascii_case("localhost");
    }
    if scheme != "http" && scheme != "https" {
        return false;
    }
    matches_loopback_host(authority)
}

/// Matches `host[:port]` against the built-in loopback/Tauri host set.
///
/// Splits the port off explicitly instead of comparing the whole authority,
/// which is what keeps `localhost:5173` allowed while `localhost.evil.example`
/// is not. A malformed port is still rejected.
fn matches_loopback_host(authority: &str) -> bool {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        // IPv6 literal: `[::1]` or `[::1]:port`.
        let Some((inner, after)) = rest.split_once(']') else {
            return false;
        };
        let port = match after.strip_prefix(':') {
            Some(p) => p,
            None if after.is_empty() => "",
            None => return false,
        };
        (format!("[{inner}]"), port)
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host.to_string(), port),
            None => (authority.to_string(), ""),
        }
    };

    if !port.is_empty() && port.parse::<u16>().is_err() {
        return false;
    }

    host.eq_ignore_ascii_case("localhost")
        || host == "127.0.0.1"
        || host == "[::1]"
        // Tauri v2 serves the webview from this host on Windows.
        || host.eq_ignore_ascii_case("tauri.localhost")
}

#[cfg(test)]
mod tests {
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
    use kumo_provider::ProviderLoginManager;
    use kumo_provider::{MockProvider, MockTurn};
    use kumo_security::{ApprovalGate, Vault};
    use kumo_store::Db;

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
            ExternalAgentManager::new(vault.clone(), approval_gate.clone(), &temp_dir);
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

    #[test]
    fn static_ui_dir_env_parsing_defaults_to_disabled() {
        assert_eq!(parse_static_ui_dir(None), None);
        assert_eq!(parse_static_ui_dir(Some("".into())), None);
        assert_eq!(parse_static_ui_dir(Some("   ".into())), None);
        assert_eq!(
            parse_static_ui_dir(Some("ui-dist".into())),
            Some(PathBuf::from("ui-dist"))
        );
    }

    #[tokio::test]
    async fn static_ui_hosting_is_opt_in_and_preserves_api_behavior() {
        let h = setup_test_app().await;
        let ui_dir = h.temp_dir.join("ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        std::fs::write(ui_dir.join("index.html"), "<html>kumo ui</html>").unwrap();
        std::fs::write(ui_dir.join("app.js"), "console.log(1)").unwrap();
        std::fs::write(ui_dir.join("app.wasm"), [0x00, 0x61, 0x73, 0x6d]).unwrap();

        let router = build_router_with_static_dir(h.state.clone(), Some(ui_dir));

        // Root serves index.html.
        let resp = get_with_router(&router, "/").await;
        assert_eq!(resp.status(), StatusCode::OK);
        let content_type = resp
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(content_type.contains("text/html"), "{content_type}");
        assert_eq!(body_text(resp).await, "<html>kumo ui</html>");

        // Assets are served by extension, wasm with its dedicated MIME type.
        let resp = get_with_router(&router, "/app.js").await;
        assert_eq!(resp.status(), StatusCode::OK);
        let content_type = resp
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(content_type.contains("javascript"), "{content_type}");

        let resp = get_with_router(&router, "/app.wasm").await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get("content-type")
                .unwrap()
                .to_str()
                .unwrap(),
            "application/wasm"
        );

        // Unknown non-API GET falls back to index.html (SPA routing).
        let resp = get_with_router(&router, "/some/deep/route").await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_text(resp).await, "<html>kumo ui</html>");

        // API behavior is unchanged: health works...
        let resp = get_with_router(&router, "/api/health").await;
        assert_eq!(resp.status(), StatusCode::OK);

        // ...and unknown API routes stay JSON 404s, never the SPA fallback.
        let resp = get_with_router(&router, "/api/nonexistent").await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let content_type = resp
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(content_type.contains("json"), "{content_type}");
        assert!(body_text(resp).await.contains("not found"));

        // Non-GET requests to non-API paths keep the API-only 404.
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/some/deep/route")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn approval_decide_endpoint_is_idempotent_and_vault_masks_secrets() {
        let h = setup_test_app().await;

        let apr = h
            .state
            .approval_gate
            .request_approval(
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
            ProviderCatalogEntry, ProviderConfig, ProviderTestRequest, ProviderTestResponse,
            WireProtocol,
        };

        let h = setup_test_app().await;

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
                    .body(Body::from(serde_json::to_vec(&create_th).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let created_bot: BotProfile = read_json(resp).await;
        assert_eq!(created_bot.provider, ProviderKind::TokenHarbor);
        assert_eq!(
            created_bot
                .provider_config
                .as_ref()
                .and_then(|c| c.wire_protocol),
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
        assert!(test_res
            .error
            .as_deref()
            .unwrap_or("")
            .contains("tokenharbor_api_key"));
    }

    #[tokio::test]
    async fn missing_cli_is_reported_as_a_client_error_never_a_gateway_error() {
        let h = setup_test_app().await;

        // A missing CLI is a local setup gap the user can fix, so the API must
        // answer 4xx. A 5xx would be rewritten by Cloudflare (and other proxies)
        // into their own HTML error page, hiding the JSON message entirely.
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/providers/models?provider=acp_external&acp_preset=opencode")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            !resp.status().is_server_error(),
            "a missing CLI must never surface as {}, got {}",
            "5xx",
            resp.status()
        );
        if resp.status() == StatusCode::UNPROCESSABLE_ENTITY {
            let body: serde_json::Value = read_json(resp).await;
            assert!(body["error"]
                .as_str()
                .unwrap_or("")
                .contains("not found on PATH"));
        }

        // Requesting an install for a rail with no CLI dependency is a bad request,
        // not a silent no-op: it means the caller and the catalog disagree.
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/providers/install")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({ "rail_id": "token_harbor" })).unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn provider_login_rejects_non_whitelisted_rails() {
        let h = setup_test_app().await;
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/providers/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({ "rail_id": "token_harbor" })).unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn catalog_advertises_install_for_missing_cli_backed_rails() {
        let h = setup_test_app().await;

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

        for entry in &catalog {
            if entry.id == "acp_opencode" && entry.setup_step == ProviderSetupStep::InstallCli {
                assert_eq!(entry.install_kind, Some(ProviderInstallKind::Automatic));
                assert_eq!(
                    entry.install_command.as_deref(),
                    Some("npm install -g @opencode/cli")
                );
            }
            if entry.id == "acp_antigravity" && entry.setup_step == ProviderSetupStep::InstallCli {
                assert_eq!(entry.install_kind, Some(ProviderInstallKind::Automatic));
                assert!(entry
                    .install_command
                    .as_deref()
                    .unwrap_or("")
                    .contains("antigravity.google"));
            }
            if entry.id == "acp_antigravity"
                && entry.setup_step == ProviderSetupStep::PasteOAuthCode
            {
                assert!(
                    !entry.available,
                    "installed but signed-out Antigravity must not be available"
                );
                assert!(entry.install_kind.is_none());
            }
            if entry.id == "acp_opencode" {
                assert!(
                    !entry.device_sign_in_available,
                    "opencode must not advertise device sign-in (the free tier needs no auth)"
                );
            }
            // A ready entry may still carry install fields when an update is
            // available: the UI reuses them for its Update button.
            if !entry.update_available
                && (entry.available || entry.setup_step != ProviderSetupStep::InstallCli)
            {
                assert!(
                    entry.install_kind.is_none(),
                    "{} should not advertise an install when setup_step is {:?}",
                    entry.id,
                    entry.setup_step
                );
            }
        }

        // The Copilot runtime is linked into the daemon, so it never advertises an
        // install. Its availability must instead track the credential: a Vault
        // token, an environment token, or a signed-in GitHub CLI account (whose
        // user token Copilot can reuse) all count; with none of them it is
        // unusable, and saying otherwise would render a green card that cannot
        // answer a request. This mirrors copilot_needs_auth in the provider
        // catalog, so the check is bidirectional: a gh-signed-in machine with
        // no environment token must report available, and a machine with no
        // credential at all must not.
        let copilot = catalog
            .iter()
            .find(|c| c.id == "copilot_sdk")
            .expect("copilot entry");
        assert!(copilot.install_kind.is_none());
        let has_env_token = ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]
            .iter()
            .any(|k| {
                std::env::var(k)
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
            });
        let has_gh_user = kumo_provider::auth_probe::github_cli_signed_in_user().is_some();
        let expected_available = copilot.has_vault_key || has_env_token || has_gh_user;
        assert_eq!(
            copilot.available, expected_available,
            "copilot availability must track its credential channels (has_vault_key={}, has_env_token={}, has_gh_user={})",
            copilot.has_vault_key, has_env_token, has_gh_user
        );
    }

    // ---------------------------------------------------------------
    // Transport hardening: body limit, CORS, timeout, concurrency
    // ---------------------------------------------------------------

    #[tokio::test]
    async fn oversized_request_body_is_rejected_with_413() {
        let h = setup_test_app().await;
        let oversized = json!({
            "name": "a".repeat(MAX_REQUEST_BODY_BYTES * 2),
            "role": "worker",
            "provider": "open_ai_compat",
            "model": "test-v1",
            "system_prompt": "too big",
        });
        let body = serde_json::to_vec(&oversized).unwrap();
        assert!(body.len() > 2 * 1024 * 1024, "test body must exceed 2 MiB");

        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/bots")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);

        // A normal-sized request still succeeds, proving the limit is a cap only.
        let ok_body = serde_json::to_vec(&json!({
            "name": "Small Bot",
            "role": "worker",
            "provider": "open_ai_compat",
            "model": "test-v1",
            "system_prompt": "fine",
        }))
        .unwrap();
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/bots")
                    .header("content-type", "application/json")
                    .body(Body::from(ok_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
    }

    #[tokio::test]
    async fn cors_allows_loopback_and_configured_origins_only() {
        let limits = ServerLimits {
            allowed_origins: vec!["https://kumo.example.test".to_string()],
            ..ServerLimits::default()
        };
        let h = setup_test_app_with_limits(limits).await;

        for allowed in [
            "http://localhost:5173",
            "http://127.0.0.1:8787",
            "https://localhost",
            "tauri://localhost",
            "http://tauri.localhost",
            "https://kumo.example.test",
        ] {
            let resp = h
                .router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/health")
                        .header("origin", allowed)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "origin {allowed}");
            let acao = resp
                .headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            assert_eq!(
                acao.as_deref(),
                Some(allowed),
                "origin {allowed} must be echoed"
            );
        }

        for denied in [
            "https://evil.example",
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example",
            "null",
            "https://tauri.localhost.evil.example",
        ] {
            let resp = h
                .router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/health")
                        .header("origin", denied)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert!(
                resp.headers().get("access-control-allow-origin").is_none(),
                "origin {denied} must not be allowed"
            );
        }

        // Preflight for an allowed origin is answered; a denied one gets no CORS headers.
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/api/bots")
                    .header("origin", "http://localhost:5173")
                    .header("access-control-request-method", "POST")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(resp.status().is_success());
        assert_eq!(
            resp.headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some("http://localhost:5173")
        );

        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/api/bots")
                    .header("origin", "https://evil.example")
                    .header("access-control-request-method", "POST")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(resp.headers().get("access-control-allow-origin").is_none());
    }

    #[test]
    fn origin_allowlist_rejects_lookalikes() {
        let extra = vec!["https://kumo.example.test/".to_string()];
        assert!(origin_allowed("http://localhost:3000", &extra));
        assert!(origin_allowed("http://127.0.0.1", &extra));
        assert!(origin_allowed("http://[::1]:5173", &extra));
        assert!(origin_allowed("tauri://localhost", &extra));
        assert!(origin_allowed("https://kumo.example.test", &extra));

        assert!(!origin_allowed("https://evil.example", &extra));
        assert!(!origin_allowed("null", &extra));
        assert!(!origin_allowed("", &extra));
        assert!(!origin_allowed("localhost:3000", &extra));
        assert!(!origin_allowed("http://localhost@evil.example", &extra));
        assert!(!origin_allowed("http://evil.example/localhost", &extra));
        assert!(!origin_allowed("file://localhost", &extra));
    }

    #[tokio::test]
    async fn api_timeout_returns_408_and_ws_still_upgrades() {
        // Same layer stack as `build_router`, but with a handler that outlives the deadline.
        let api = Router::new()
            .route(
                "/slow",
                get(|| async {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    "too late"
                }),
            )
            .layer(
                ServiceBuilder::new()
                    .layer(HandleErrorLayer::new(handle_timeout_error))
                    .layer(TimeoutLayer::new(std::time::Duration::from_millis(50))),
            );
        let app: Router = Router::new().nest("/api", api);
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/slow")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::REQUEST_TIMEOUT);

        // `/ws` must not be killed by that deadline. A real socket is required here:
        // `oneshot` cannot carry hyper's `OnUpgrade` extension, so axum answers 426
        // before the upgrade runs. The scoping in `build_router` keeps the deadline on
        // the `/api` sub-router only; this asserts the observable outcome (101).
        let h = setup_test_app_with_limits(
            ServerLimits {
                request_timeout: std::time::Duration::from_millis(50),
                ..ServerLimits::default()
            },
        )
        .await;
        let server = spawn_server(h.state.clone()).await;
        let client = RawWsClient::connect(server.addr, "/ws").await;
        assert_eq!(
            client.accepted_status, "HTTP/1.1 101 Switching Protocols",
            "the websocket route must still upgrade under a 50ms API deadline"
        );
    }

    #[tokio::test]
    async fn concurrency_limit_rejects_when_saturated() {
        let app = limit_concurrency(
            Router::new().route(
                "/slow",
                get(|| async {
                    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                    "done"
                }),
            ),
            1,
            std::time::Duration::from_millis(150),
        );

        let first = tokio::spawn({
            let app = app.clone();
            async move {
                app.oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
                    .await
                    .unwrap()
                    .status()
            }
        });
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let second = app
            .oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status();
        assert_eq!(second, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(first.await.unwrap(), StatusCode::OK);
    }

    #[tokio::test]
    async fn saturation_is_reported_as_503() {
        // Same composition as `build_router`. A request that cannot get a permit must
        // be answered as overload (503), never dropped or converted into a handler error.
        let api = Router::new()
            .route(
                "/slow",
                get(|| async {
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    "done"
                }),
            )
            .layer(
                ServiceBuilder::new()
                    .layer(HandleErrorLayer::new(handle_timeout_error))
                    .layer(TimeoutLayer::new(std::time::Duration::from_secs(30))),
            );
        let app = limit_concurrency(api, 1, std::time::Duration::from_millis(100));

        let first = tokio::spawn({
            let app = app.clone();
            async move {
                app.oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
                    .await
                    .unwrap()
                    .status()
            }
        });
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let second = app
            .oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status();
        assert_eq!(
            second,
            StatusCode::SERVICE_UNAVAILABLE,
            "a request that cannot acquire a permit must be told the server is at capacity"
        );
        assert_eq!(first.await.unwrap(), StatusCode::OK);
    }

    /// Minimal HTTP/1.1 GET against a live server; returns the status code.
    async fn http_get_status(addr: SocketAddr, path: &str) -> u16 {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(
                format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        String::from_utf8_lossy(&raw)
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse().ok())
            .expect("HTTP status line")
    }

    #[tokio::test]
    async fn open_websocket_does_not_consume_an_api_concurrency_permit() {
        let h = setup_test_app_with_limits(
            ServerLimits {
                concurrency_limit: 1,
                ..ServerLimits::default()
            },
        )
        .await;
        let server = spawn_server(h.state.clone()).await;

        // With a single permit, this pins the contract that `/ws` is outside the
        // admission-control layer: a socket must never be able to starve `/api`.
        let _client = RawWsClient::connect(server.addr, "/ws").await;
        for _ in 0..3 {
            assert_eq!(
                http_get_status(server.addr, "/api/health").await,
                200,
                "API must stay reachable while a websocket is open"
            );
        }
    }

    #[tokio::test]
    async fn health_reports_turn_counts_without_breaking_existing_fields() {
        let h = setup_test_app().await;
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
        let raw: serde_json::Value = read_json(resp).await;

        // Fields `apps/kumo-ui` depends on keep their old names and types.
        assert_eq!(raw["status"], json!("ok"));
        assert!(raw["version"].is_string());
        assert!(raw["uptime_secs"].is_u64());
        assert!(raw["active_bots"].is_u64());
        assert!(raw["active_plugins"].is_u64());

        // ... and the clarified turn counters are additive.
        assert_eq!(raw["active_bots"], raw["active_turns"]);
        assert_eq!(raw["journal_running_turns"], json!(0));
        assert_eq!(raw["queued_turns"], json!(0));
        assert!(raw["active_turn_semantics"].is_string());
    }

    // ---------------------------------------------------------------
    // WebSocket: ephemeral sentinel + live transport
    // ---------------------------------------------------------------

    struct TestServer {
        addr: SocketAddr,
        shutdown: Option<tokio::sync::oneshot::Sender<()>>,
        task: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            if let Some(tx) = self.shutdown.take() {
                let _ = tx.send(());
            }
            if let Some(task) = self.task.take() {
                task.abort();
            }
        }
    }

    async fn spawn_server(state: AppState) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(serve_with_shutdown(listener, state, async move {
            let _ = rx.await;
        }));
        TestServer {
            addr,
            shutdown: Some(tx),
            task: Some(task),
        }
    }

    struct RawWsClient {
        stream: TcpStream,
        buf: Vec<u8>,
        accepted_status: String,
    }

    impl RawWsClient {
        async fn connect(addr: SocketAddr, path: &str) -> Self {
            let mut stream = TcpStream::connect(addr).await.unwrap();
            let handshake = format!(
                "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
            );
            stream.write_all(handshake.as_bytes()).await.unwrap();
            stream.flush().await.unwrap();

            let mut buf = Vec::new();
            let mut tmp = [0u8; 2048];
            let header_end = loop {
                let n = stream.read(&mut tmp).await.unwrap();
                assert!(n > 0, "EOF before WebSocket handshake completed");
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
            let accepted_status = head.lines().next().unwrap_or_default().to_string();
            let leftover = buf.split_off(header_end);
            Self {
                stream,
                buf: leftover,
                accepted_status,
            }
        }

        async fn read_exact_buffered(&mut self, needed: usize) -> Option<()> {
            let mut tmp = [0u8; 4096];
            while self.buf.len() < needed {
                match self.stream.read(&mut tmp).await {
                    Ok(0) => return None,
                    Ok(n) => self.buf.extend_from_slice(&tmp[..n]),
                    Err(_) => return None,
                }
            }
            Some(())
        }

        /// Reads one complete text frame, or `None` if `timeout` elapses first.
        /// A timeout never corrupts the buffer: only fully received frames are drained.
        async fn try_next_text_frame(&mut self, timeout: std::time::Duration) -> Option<String> {
            tokio::time::timeout(timeout, async {
                loop {
                    self.read_exact_buffered(2).await?;
                    let opcode = self.buf[0] & 0x0f;
                    let masked = (self.buf[1] & 0x80) != 0;
                    let len_byte = (self.buf[1] & 0x7f) as usize;
                    let mut offset = 2;
                    let payload_len = if len_byte < 126 {
                        len_byte
                    } else if len_byte == 126 {
                        self.read_exact_buffered(4).await?;
                        offset = 4;
                        u16::from_be_bytes([self.buf[2], self.buf[3]]) as usize
                    } else {
                        self.read_exact_buffered(10).await?;
                        offset = 10;
                        u64::from_be_bytes([
                            self.buf[2],
                            self.buf[3],
                            self.buf[4],
                            self.buf[5],
                            self.buf[6],
                            self.buf[7],
                            self.buf[8],
                            self.buf[9],
                        ]) as usize
                    };
                    let mask_len = if masked { 4 } else { 0 };
                    self.read_exact_buffered(offset + mask_len + payload_len)
                        .await?;
                    let mut frame: Vec<u8> =
                        self.buf.drain(..offset + mask_len + payload_len).collect();
                    if masked {
                        let mask = [
                            frame[offset],
                            frame[offset + 1],
                            frame[offset + 2],
                            frame[offset + 3],
                        ];
                        for (i, b) in frame[offset + mask_len..].iter_mut().enumerate() {
                            *b ^= mask[i % 4];
                        }
                    }
                    match opcode {
                        1 => {
                            return Some(
                                String::from_utf8(frame[offset + mask_len..].to_vec()).unwrap(),
                            )
                        }
                        8 => panic!("WebSocket closed unexpectedly"),
                        _ => continue,
                    }
                }
            })
            .await
            .ok()
            .flatten()
        }

        async fn try_frame_containing(
            &mut self,
            needle: &str,
            per_read_timeout: std::time::Duration,
        ) -> Option<String> {
            loop {
                let frame = self.try_next_text_frame(per_read_timeout).await?;
                if frame.contains(needle) {
                    return Some(frame);
                }
            }
        }
    }

    /// Re-broadcasts `ev` until `client` sees a frame containing `needle`.
    ///
    /// Broadcast delivery is not queued for subscribers that have not attached
    /// yet, so the test would otherwise race the spawned `on_upgrade` callback.
    /// Re-sending is safe: persisted ids are deduped by the cursor, and ephemeral
    /// frames are idempotent for this assertion.
    async fn broadcast_until_seen(
        state: &AppState,
        client: &mut RawWsClient,
        ev: &EventEnvelope,
        needle: &str,
        budget: std::time::Duration,
    ) -> String {
        let deadline = tokio::time::Instant::now() + budget;
        loop {
            let _ = state.event_tx.send(ev.clone());
            if let Some(frame) = client
                .try_frame_containing(needle, std::time::Duration::from_millis(150))
                .await
            {
                return frame;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for WS frame containing {needle}"
            );
        }
    }

    fn text_delta(turn_id: &str, delta: &str) -> EventKind {
        EventKind::TextDelta {
            turn_id: turn_id.to_string(),
            delta: delta.to_string(),
        }
    }

    fn ephemeral(kind: EventKind) -> EventEnvelope {
        EventEnvelope {
            event_id: 0,
            bot_id: Some("sess_ws".into()),
            kind,
            created_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[tokio::test]
    async fn ws_forwards_ephemeral_events_then_persisted_events() {
        let h = setup_test_app().await;
        let server = spawn_server(h.state.clone()).await;
        let mut client = RawWsClient::connect(server.addr, "/ws?resume_from=0").await;
        assert!(
            client.accepted_status.starts_with("HTTP/1.1 101"),
            "expected 101, got {}",
            client.accepted_status
        );

        let persisted_before = h.state.db.events_since(0, None).await.unwrap().len();

        // Streaming deltas are live-only: `event_id == 0`, never written to SQLite.
        let frame = broadcast_until_seen(
            &h.state,
            &mut client,
            &ephemeral(text_delta("turn_ephemeral", "streamed-delta")),
            "streamed-delta",
            std::time::Duration::from_secs(5),
        )
        .await;
        assert!(frame.contains("\"event_id\":0"), "ephemeral frame: {frame}");

        // ... and the ephemeral frame must not be persisted or replayed.
        let persisted_after = h.state.db.events_since(0, None).await.unwrap();
        assert_eq!(persisted_after.len(), persisted_before);
        assert!(persisted_after.iter().all(|ev| ev.event_id > 0));

        // A persisted event still reaches the same client, in order, with its real id.
        let persisted = h
            .state
            .db
            .append_event(Some("sess_ws"), &text_delta("turn_1", "persisted-delta"))
            .await
            .unwrap();
        assert!(persisted.event_id >= 1);
        let frame = broadcast_until_seen(
            &h.state,
            &mut client,
            &persisted,
            "persisted-delta",
            std::time::Duration::from_secs(5),
        )
        .await;
        assert!(
            frame.contains(&format!("\"event_id\":{}", persisted.event_id)),
            "persisted frame: {frame}"
        );
    }

    #[tokio::test]
    async fn ws_resume_cursor_ignores_ephemeral_events_and_catches_up() {
        let h = setup_test_app().await;

        // Persisted before the client attaches so it is delivered by the SQLite replay path.
        let replayed = h
            .state
            .db
            .append_event(None, &text_delta("turn_a", "before-reconnect"))
            .await
            .unwrap();

        let server = spawn_server(h.state.clone()).await;
        let mut client = RawWsClient::connect(
            server.addr,
            &format!("/ws?resume_from={}", replayed.event_id),
        )
        .await;

        // An ephemeral frame arriving right after the replay must not move the cursor.
        let frame = broadcast_until_seen(
            &h.state,
            &mut client,
            &ephemeral(text_delta("turn_b", "live-only")),
            "live-only",
            std::time::Duration::from_secs(5),
        )
        .await;
        assert!(frame.contains("\"event_id\":0"));

        // Next persisted event must still be delivered (cursor was not advanced past it).
        let next = h
            .state
            .db
            .append_event(None, &text_delta("turn_c", "after-reconnect"))
            .await
            .unwrap();
        assert_eq!(next.event_id, replayed.event_id + 1);
        let frame = broadcast_until_seen(
            &h.state,
            &mut client,
            &next,
            "after-reconnect",
            std::time::Duration::from_secs(5),
        )
        .await;
        assert!(frame.contains(&format!("\"event_id\":{}", next.event_id)));
        // The already-delivered replay event must not be sent again.
        assert!(!frame.contains("before-reconnect"));
    }

    #[tokio::test]
    async fn ws_connection_outlives_api_request_timeout() {
        let h = setup_test_app_with_limits(
            ServerLimits {
                // Aggressively short: any layer wrapping the upgrade would kill it.
                request_timeout: std::time::Duration::from_millis(100),
                ..ServerLimits::default()
            },
        )
        .await;
        let server = spawn_server(h.state.clone()).await;
        let mut client = RawWsClient::connect(server.addr, "/ws").await;
        assert!(client.accepted_status.starts_with("HTTP/1.1 101"));

        tokio::time::sleep(std::time::Duration::from_millis(400)).await;

        let ev = h
            .state
            .db
            .append_event(None, &text_delta("turn_after_timeout", "still-alive"))
            .await
            .unwrap();
        let frame = broadcast_until_seen(
            &h.state,
            &mut client,
            &ev,
            "still-alive",
            std::time::Duration::from_secs(5),
        )
        .await;
        assert!(frame.contains("\"turn_id\":\"turn_after_timeout\""));
    }
}
