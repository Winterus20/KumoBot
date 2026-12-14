use std::path::PathBuf;

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Extension;
use tower::ServiceExt;
use tower_http::services::{ServeDir, ServeFile};

/// Environment variable enabling opt-in static UI hosting.
///
/// When set to a directory path, `build_router` also serves that directory
/// with `ServeDir` (unknown non-API GETs fall back to its `index.html`).
/// Unset, empty, or whitespace-only keeps the API-only behavior that plan
/// 11 §3.5 settled on. Read once per router build.
pub const UI_DIR_ENV_VAR: &str = "KUMO_UI_DIR";

/// Resolve the static UI directory from `KUMO_UI_DIR`, read once per
/// router build.
pub(crate) fn static_ui_dir_from_env() -> Option<PathBuf> {
    parse_static_ui_dir(std::env::var_os(UI_DIR_ENV_VAR))
}

/// Interpretation of a raw `KUMO_UI_DIR` value: unset, empty, or
/// whitespace-only means static hosting stays disabled.
pub(crate) fn parse_static_ui_dir(raw: Option<std::ffi::OsString>) -> Option<PathBuf> {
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
pub(crate) async fn static_ui_handler(
    Extension(dir): Extension<PathBuf>,
    req: Request,
) -> Response {
    if *req.method() != Method::GET && *req.method() != Method::HEAD {
        return StatusCode::NOT_FOUND.into_response();
    }
    let service = ServeDir::new(&dir).fallback(ServeFile::new(dir.join("index.html")));
    match service.oneshot(req).await {
        Ok(resp) => resp.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
