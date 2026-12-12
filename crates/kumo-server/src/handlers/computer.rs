//! Computer session endpoints (contract §3): session snapshot, start,
//! takeover toggle, stop, frame bytes, and explicit target binding.
//! Every route first proves the bot exists (404), like the other
//! per-bot handlers; errors are the shared `{ "error": "..." }` body.

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::Json;
use kumo_proto::{
    BotProfile, ComputerMode, ComputerStopRequest, ComputerStopResponse, ComputerTakeoverRequest,
    ComputerTakeoverResponse, ComputerTargetRequest,
};
use serde::Deserialize;

use super::ApiError;
use crate::computer::frames::{frame_response_headers, FrameFetch, FrameTargetKind};
use crate::computer::session::{SessionDeps, TargetBindError};
use crate::AppState;

fn deps<'a>(state: &'a AppState) -> SessionDeps<'a> {
    SessionDeps {
        db: &state.db,
        event_tx: &state.event_tx,
        mcp: &state.mcp_manager,
        bot_manager: &state.bot_manager,
        agent: &state.agent_loop,
    }
}

async fn require_bot(state: &AppState, id: &str) -> Result<BotProfile, ApiError> {
    state
        .bot_manager
        .get_bot(id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("bot '{id}' not found")))
}

/// `GET /api/bots/{id}/computer` — session snapshot (the GET also applies
/// the server-side `Disconnected` transition).
pub async fn get_computer_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<kumo_proto::ComputerSessionDto>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    let dto = state
        .computer_sessions
        .snapshot(&deps(&state), &bot.id, bot.computer.mode)
        .await;
    Ok(Json(dto))
}

/// `POST /api/bots/{id}/computer/start` — the only place the direct
/// driver shim clone may be registered (explicit user action; contract
/// §1.6). Idempotent.
pub async fn start_computer_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    _body: Option<Json<serde_json::Value>>,
) -> Result<Json<kumo_proto::ComputerSessionDto>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    match bot.computer.mode {
        ComputerMode::Off => {
            return Err(ApiError::conflict("computer mode is off"));
        }
        ComputerMode::Browser => {
            return Err(ApiError::conflict(
                "computer mode is browser; the computer driver is not available in this mode",
            ));
        }
        ComputerMode::Computer | ComputerMode::Vm => {}
    }
    let home = crate::handlers::resolve_data_home(&state).await;
    let dto = state
        .computer_sessions
        .start(&deps(&state), &bot.id, bot.computer.mode, home.as_deref())
        .await
        .map_err(|failure| ApiError::conflict(failure.message))?;
    Ok(Json(dto))
}

/// `POST /api/bots/{id}/computer/takeover` — Devral / Ajana geri ver.
/// Replay-safe via the client-generated `request_id`.
pub async fn computer_takeover(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ComputerTakeoverRequest>,
) -> Result<Json<ComputerTakeoverResponse>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    if req.request_id.trim().is_empty() {
        return Err(ApiError::bad_request("request_id cannot be empty"));
    }
    let response = state
        .computer_sessions
        .apply_takeover(
            &deps(&state),
            &bot.id,
            bot.computer.mode,
            req.action,
            &req.request_id,
        )
        .await
        .map_err(ApiError::conflict)?;
    Ok(Json(response))
}

/// `POST /api/bots/{id}/computer/stop` — cancel the running turn (if any)
/// and stop the driver session. Idempotent: nothing running still answers
/// 200 with `stopped: false`.
pub async fn stop_computer_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    _body: Option<Json<ComputerStopRequest>>,
) -> Result<Json<ComputerStopResponse>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    let cancelled_turn = state.agent_loop.cancel_turn(&bot.id);
    let outcome = state
        .computer_sessions
        .stop(&deps(&state), &bot.id, bot.computer.mode, false)
        .await;
    Ok(Json(ComputerStopResponse {
        stopped: outcome.stopped,
        cancelled_turn,
        session: outcome.session,
    }))
}

/// `POST /api/bots/{id}/computer/target` — bind the window the tools
/// should address (explicit counterpart of the first-observation bind).
pub async fn set_computer_target(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ComputerTargetRequest>,
) -> Result<Json<kumo_proto::ComputerSessionDto>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    let dto = state
        .computer_sessions
        .bind_target(
            &deps(&state),
            &bot.id,
            bot.computer.mode,
            req.pid,
            req.window_id,
        )
        .await
        .map_err(|err| match err {
            TargetBindError::NotStarted => ApiError::conflict("session not started"),
            TargetBindError::Invalid(message) => ApiError::bad_request(message),
        })?;
    Ok(Json(dto))
}

#[derive(Debug, Deserialize)]
pub struct ComputerFrameQuery {
    pub target: Option<String>,
}

fn header_safe(value: &str) -> String {
    value
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .take(200)
        .collect()
}

/// `GET /api/bots/{id}/computer/frame?target=window|desktop` — frame bytes
/// with `X-Kumo-Frame-*` headers; 204 (age + reason headers) when there is
/// no frame; 409 JSON when the driver is unavailable.
pub async fn get_computer_frame(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ComputerFrameQuery>,
) -> Result<Response, ApiError> {
    let bot = require_bot(&state, &id).await?;
    let kind = match query.target.as_deref() {
        None | Some("window") => FrameTargetKind::Window,
        Some("desktop") => FrameTargetKind::Desktop,
        Some(other) => {
            return Err(ApiError::bad_request(format!(
                "invalid frame target '{other}'"
            )));
        }
    };

    match state
        .computer_sessions
        .fetch_frame(&deps(&state), &bot.id, kind)
        .await
    {
        FrameFetch::DriverUnavailable { reason } => {
            Err(ApiError::conflict(format!("driver unavailable: {reason}")))
        }
        FrameFetch::NoFrame { reason, age_ms } => {
            // No Cache-Control here: the 204 carries no body to cache, and
            // `no-store` belongs to the 200 frame-bytes response only.
            let builder = Response::builder()
                .status(StatusCode::NO_CONTENT)
                .header("X-Kumo-Frame-Age-Ms", age_ms.to_string())
                .header("X-Kumo-Driver-Reason", header_safe(&reason));
            builder
                .body(Body::empty())
                .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))
        }
        FrameFetch::Frame { bytes, info } => {
            let mime = match info.mime.as_str() {
                "image/png" | "image/jpeg" => info.mime.clone(),
                _ => "image/jpeg".to_string(),
            };
            let mut builder = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime);
            for (name, value) in frame_response_headers(&info) {
                builder = builder.header(name, header_safe(&value));
            }
            builder
                .body(Body::from(bytes))
                .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))
        }
    }
}
