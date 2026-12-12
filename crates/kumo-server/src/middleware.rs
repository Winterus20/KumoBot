use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum::Router;
use serde_json::json;
use tokio::sync::Semaphore;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tracing::warn;

/// Maps tower's opaque timeout error to a 408 JSON body.
pub(crate) async fn handle_timeout_error(err: tower::BoxError) -> Response {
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
pub(crate) fn limit_concurrency<S>(
    router: Router<S>,
    limit: usize,
    queue_timeout: Duration,
) -> Router<S>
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
pub(crate) fn cors_layer(extra_origins: &[String]) -> CorsLayer {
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
pub(crate) fn origin_allowed(origin: &str, extra: &[String]) -> bool {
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
