use std::future::Future;
use std::path::PathBuf;

use axum::error_handling::HandleErrorLayer;
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, patch, post};
use axum::Extension;
use axum::Router;
use tokio::net::TcpListener;
use tower::timeout::TimeoutLayer;
use tower::ServiceBuilder;
use tower_http::trace::TraceLayer;
use tracing::warn;

use crate::handlers;
use crate::middleware::{cors_layer, handle_timeout_error, limit_concurrency};
use crate::state::{AppState, MAX_REQUEST_BODY_BYTES};
use crate::static_ui::{static_ui_dir_from_env, static_ui_handler};
use crate::ws;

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
pub(crate) fn build_router_with_static_dir(
    state: AppState,
    static_ui_dir: Option<PathBuf>,
) -> Router {
    let limits = state.server_limits.clone();

    // Start the narration broadcast tap (assistant-text tail per bot for
    // the computer overlay) exactly once per session manager; a no-op
    // outside a Tokio runtime. See `ComputerSessionManager::spawn_narration_tap`.
    state.computer_sessions.spawn_narration_tap(&state.event_tx);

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
            "/bots/{id}/tool-policies",
            get(handlers::list_tool_policies).delete(handlers::delete_tool_policy),
        )
        .route(
            "/bots/{id}/archived-messages",
            delete(handlers::delete_archived_messages),
        )
        .route("/memories/{id}", patch(handlers::update_memory_pin))
        .route(
            "/bots/{id}/messages",
            get(handlers::list_messages).post(handlers::send_message),
        )
        .route(
            "/bots/{id}/messages/search",
            get(handlers::search_messages),
        )
        .route(
            "/bots/{id}/messages/{message_id}/rewind",
            post(handlers::rewind_messages),
        )
        .route(
            "/bots/{id}/messages/{message_id}/rewind/preview",
            post(handlers::rewind_preview),
        )
        .route("/uploads", post(handlers::upload_attachment))
        .route("/bots/{id}/cancel", post(handlers::cancel_bot))
        .route("/bots/{id}/clear", post(handlers::clear_bot))
        .route("/bots/{id}/computer", get(handlers::get_computer_session))
        .route(
            "/bots/{id}/computer-audit",
            get(handlers::list_computer_audit),
        )
        // The trail outlives its bots (no foreign key in the store), so the
        // trail-wide read is its own top-level route: `bot_id` is a filter,
        // never an existence check.
        .route(
            "/computer-audit",
            get(handlers::list_computer_audit_trail),
        )
        .route(
            "/bots/{id}/computer/start",
            post(handlers::start_computer_session),
        )
        .route(
            "/bots/{id}/computer/takeover",
            post(handlers::computer_takeover),
        )
        .route(
            "/bots/{id}/computer/stop",
            post(handlers::stop_computer_session),
        )
        .route(
            "/bots/{id}/computer/frame",
            get(handlers::get_computer_frame),
        )
        .route(
            "/bots/{id}/computer/target",
            post(handlers::set_computer_target),
        )
        .route(
            "/bots/{id}/computer/overlay-state",
            get(handlers::get_overlay_state),
        )
        .route(
            "/bots/{id}/computer/overlay-decision",
            post(handlers::decide_overlay_approval),
        )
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
        .route(
            "/providers/install/status",
            post(handlers::provider_install_status),
        )
        .route("/providers/login", post(handlers::provider_login))
        .route("/providers/logout", post(handlers::provider_logout))
        .route(
            "/ui/model-prefs",
            get(handlers::get_model_prefs).put(handlers::put_model_prefs),
        )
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
