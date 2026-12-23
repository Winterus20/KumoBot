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
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, BotProfile, ComputerMode,
    ComputerSessionDto, ComputerSessionState, ComputerStopRequest, ComputerStopResponse,
    ComputerTakeoverRequest, ComputerTakeoverResponse, ComputerTargetRequest,
    DecideApprovalRequest,
};
use serde::{Deserialize, Serialize};

use std::path::PathBuf;

use super::ApiError;
use crate::computer::frames::{frame_response_headers, FrameFetch, FrameTargetKind};
use crate::computer::session::{SessionDeps, TargetBindError, NARRATION_TAIL_MAX_CHARS};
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

/// Rows a bare `GET /api/bots/{id}/computer-audit` returns when the caller
/// names no `limit`: the recent reading budget, never the whole table.
pub const COMPUTER_AUDIT_DEFAULT_LIMIT: u32 = 50;

/// The audit endpoint's ceiling. The store clamps to the same range; the
/// boundary clamps too so the contract (`1..=1000`) is enforced here instead
/// of being inferred from a layer below.
pub const COMPUTER_AUDIT_MAX_LIMIT: u32 = 1_000;

#[derive(Debug, Deserialize)]
pub struct ComputerAuditQuery {
    /// Rows to read, newest first. Unset means
    /// [`COMPUTER_AUDIT_DEFAULT_LIMIT`]; a value outside `1..=1000` is
    /// clamped, never rejected (an audit query always answers rows).
    pub limit: Option<u32>,
}

/// Query of the trail-wide endpoint: `bot_id` narrows the read, it never
/// gates it.
#[derive(Debug, Deserialize)]
pub struct ComputerAuditTrailQuery {
    /// Optional bot filter. Because the trail deliberately outlives a deleted
    /// bot (no foreign key), this names a *scope*, not an entity: a bot id
    /// that no longer exists still answers its rows, and an unknown id simply
    /// matches nothing. Unset (or blank) reads the whole trail.
    pub bot_id: Option<String>,
    /// Same contract as the bot-scoped endpoint's `limit`.
    pub limit: Option<u32>,
}

/// One durable audit row as the API returns it.
///
/// The shape mirrors `kumo_store::ComputerActionAudit` field for field
/// (every token the gate stored travels verbatim: `permission_level`,
/// `decision`, `reason`, `risk`, `hard_class`, `profile_kind`). A client can
/// render every decision without a second lookup, and a token this server
/// does not know yet stays visible instead of being dropped on the way.
#[derive(Debug, Serialize)]
pub struct ComputerAuditRow {
    pub id: String,
    pub bot_id: String,
    pub turn_id: String,
    pub server_id: String,
    pub tool_name: String,
    pub permission_level: String,
    pub decision: String,
    pub reason: String,
    pub risk: String,
    pub hard_class: Option<String>,
    pub profile_kind: String,
    /// `builtin` or `mcp` (schema v22): which gate produced the row.
    pub gate_kind: String,
    pub created_at: String,
}

impl ComputerAuditRow {
    fn from_stored(row: kumo_store::ComputerActionAudit) -> Self {
        Self {
            id: row.id,
            bot_id: row.bot_id,
            turn_id: row.turn_id,
            server_id: row.server_id,
            tool_name: row.tool_name,
            permission_level: row.permission_level,
            decision: row.decision,
            reason: row.reason,
            risk: row.risk,
            hard_class: row.hard_class,
            profile_kind: row.profile_kind,
            gate_kind: row.gate_kind,
            created_at: row.created_at,
        }
    }
}

/// `GET /api/bots/{id}/computer-audit?limit=N` — the bot's newest
/// computer-action decisions, straight from the durable audit table
/// (schema v21). Every decision was stored by the gate itself, including
/// the ones that never asked anyone (Açık and Otomatik low-risk), so
/// "the bot did something without prompting me" always has a stored answer.
///
/// Bot scope is enforced here (404 for an unknown bot) and the store query
/// is filtered by `bot_id`: another bot's rows can never appear in this
/// bot's list. An empty table is an empty array, not an error.
pub async fn list_computer_audit(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ComputerAuditQuery>,
) -> Result<Json<Vec<ComputerAuditRow>>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    let limit = audit_limit(query.limit);
    let rows = state
        .db
        .list_computer_action_audit(Some(&bot.id), limit)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(ComputerAuditRow::from_stored)
            .collect(),
    ))
}

/// The requested audit row count, clamped at the boundary.
fn audit_limit(asked: Option<u32>) -> u32 {
    asked
        .unwrap_or(COMPUTER_AUDIT_DEFAULT_LIMIT)
        .clamp(1, COMPUTER_AUDIT_MAX_LIMIT)
}

/// `GET /api/computer-audit?bot_id=&limit=N` — the trail-wide read.
///
/// The bot-scoped endpoint above cannot answer for a bot that no longer
/// exists (it 404s on `require_bot`), yet the trail is explicitly designed to
/// outlive a deleted bot (no foreign key, see the store's contract): a user
/// deleting a bot must still be able to read what it did. This route is the
/// answer to that: `bot_id` is an optional **filter**, not an entity check —
/// nothing here proves the bot exists, so a deleted bot's rows come back
/// instead of a 404, and an id that never existed is simply an empty list.
pub async fn list_computer_audit_trail(
    State(state): State<AppState>,
    Query(query): Query<ComputerAuditTrailQuery>,
) -> Result<Json<Vec<ComputerAuditRow>>, ApiError> {
    // A blank `bot_id` is "no scope asked", never a bot named "" — the empty
    // string is exactly the token the store's gate kind uses for an
    // unattributed row, so it must not be mistaken for a filter value.
    let bot_id = query
        .bot_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let limit = audit_limit(query.limit);
    let rows = state
        .db
        .list_computer_action_audit(bot_id, limit)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(ComputerAuditRow::from_stored)
            .collect(),
    ))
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
        ComputerMode::Vm => {
            return Err(ApiError::conflict(
                "VM supervisor is not provisioned yet; refusing to drive host desktop",
            ));
        }
        ComputerMode::Computer => {}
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

/// One pending approval surfaced to the desktop overlay card.
/// `deadline_unix_ms` is the record's creation time plus the bot's
/// finite `computer.approval_timeout_secs`; `None` when the bot waits
/// indefinitely (or the creation time cannot be parsed — the overlay
/// then simply shows no countdown instead of a fabricated one).
#[derive(Debug, Serialize)]
pub struct OverlayPendingApproval {
    pub id: String,
    pub summary: String,
    pub tool: String,
    pub deadline_unix_ms: Option<i64>,
}

/// Latest streamed assistant text for the overlay narration line.
#[derive(Debug, Serialize)]
pub struct OverlayNarration {
    pub text: String,
    pub at_unix_ms: i64,
    pub streaming: bool,
}

/// One parsed proxy caption stamp (`<home>/computer/<bot_id>/caption.stamp`):
/// line 1 unix ms, line 2 streaming (`0`/`1`), the rest (possibly
/// multi-line) the caption text. Written atomically by the proxy
/// (temp + rename); a racing partial read just fails to parse.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CaptionStamp {
    at_unix_ms: i64,
    streaming: bool,
    text: String,
}

fn caption_stamp_path(home: &std::path::Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join("caption.stamp")
}

fn parse_caption_stamp(content: &str) -> Option<CaptionStamp> {
    let mut lines = content.lines();
    let at_unix_ms: i64 = lines.next()?.trim().parse().ok()?;
    let streaming = match lines.next()?.trim() {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let text = lines.collect::<Vec<_>>().join("\n");
    // An empty text is only meaningful as a finish stamp
    // (`streaming=0`, written by the proxy at batch end): it closes
    // the previous caption. An empty streaming stamp is malformed.
    if text.is_empty() && streaming {
        return None;
    }
    Some(CaptionStamp {
        at_unix_ms,
        streaming,
        text,
    })
}

fn read_caption_stamp(home: &std::path::Path, bot_id: &str) -> Option<CaptionStamp> {
    let content = std::fs::read_to_string(caption_stamp_path(home, bot_id)).ok()?;
    parse_caption_stamp(&content)
}

fn caption_tail(text: &str) -> String {
    let count = text.chars().count();
    if count <= NARRATION_TAIL_MAX_CHARS {
        return text.to_string();
    }
    text.chars()
        .skip(count - NARRATION_TAIL_MAX_CHARS)
        .collect()
}

/// Overlay narration after adopting a proxy caption stamp: a stamp at
/// least as new as the recorded narration (`>=`) replaces it; an older
/// stamp never overwrites a fresher record. With no record yet, the
/// stamp is the only narration source and wins by default.
fn overlay_narration_with_caption_stamp(
    existing: Option<OverlayNarration>,
    stamp: Option<CaptionStamp>,
) -> Option<OverlayNarration> {
    let Some(stamp) = stamp else {
        return existing;
    };
    match existing {
        Some(existing) if stamp.at_unix_ms < existing.at_unix_ms => Some(existing),
        Some(existing) => Some(OverlayNarration {
            // Finish stamp (empty text): keep the last caption text
            // visible during the bubble's fade-out window, just stop
            // streaming so the bubble closes on schedule.
            text: if stamp.text.is_empty() {
                existing.text
            } else {
                caption_tail(&stamp.text)
            },
            at_unix_ms: stamp.at_unix_ms,
            streaming: stamp.streaming,
        }),
        None => {
            if stamp.text.is_empty() {
                None
            } else {
                Some(OverlayNarration {
                    text: caption_tail(&stamp.text),
                    at_unix_ms: stamp.at_unix_ms,
                    streaming: stamp.streaming,
                })
            }
        }
    }
}

/// `GET /api/bots/{id}/computer/overlay-state` response. `state` /
/// `holder` serialize exactly like the session DTO's fields (same
/// serde values, read off the snapshot DTO).
#[derive(Debug, Serialize)]
pub struct OverlayStateResponse {
    pub state: String,
    pub holder: Option<String>,
    pub pending_approval: Option<OverlayPendingApproval>,
    pub narration: Option<OverlayNarration>,
}

fn serde_string<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn serde_opt_string<T: Serialize>(value: &Option<T>) -> Option<String> {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
}

/// A session counts as live for the overlay card once it was started
/// and not stopped/disconnected since (the DTO's derived driving
/// states included). `Starting` is not live yet.
fn session_is_live(state: ComputerSessionState) -> bool {
    matches!(
        state,
        ComputerSessionState::Ready
            | ComputerSessionState::BotDriving
            | ComputerSessionState::UserDriving
            | ComputerSessionState::BotWaiting
            | ComputerSessionState::LoginPending
            | ComputerSessionState::ApprovalPending
    )
}

fn single_line_summary(summary: &str) -> String {
    let collapsed = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 200 {
        collapsed.chars().take(200).collect()
    } else {
        collapsed
    }
}

/// Tool label for the overlay card: the gated payload's tool fields
/// when present (computer gate payloads carry `tool`), else the
/// approval kind's wire name.
fn approval_tool_label(approval: &ApprovalRequest) -> String {
    for key in ["tool_name", "tool"] {
        if let Some(tool) = approval
            .payload
            .get(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            return tool.to_string();
        }
    }
    match approval.kind {
        ApprovalKind::ComputerAction => "computer_action".to_string(),
        ApprovalKind::ShellExec => "shell_exec".to_string(),
        ApprovalKind::FsWrite => "fs_write".to_string(),
        ApprovalKind::PluginPermission => "plugin_permission".to_string(),
        ApprovalKind::Custom => "custom".to_string(),
    }
}

/// The bot's oldest pending computer-action approval, but only while
/// a live session runs in `Computer` mode — the desktop card exists
/// only on the user's own desktop ("Bilgisayarım"), so Browser/Vm/Off
/// modes and dead sessions always answer `None`.
async fn pending_overlay_approval(
    state: &AppState,
    bot: &BotProfile,
    dto: &ComputerSessionDto,
) -> Option<OverlayPendingApproval> {
    if bot.computer.mode != ComputerMode::Computer || !session_is_live(dto.state) {
        return None;
    }
    let pending = state
        .approval_gate
        .list(Some(ApprovalStatus::Pending))
        .await
        .ok()?;
    let approval = pending.into_iter().find(|a| {
        a.bot_id.as_deref() == Some(bot.id.as_str()) && a.kind == ApprovalKind::ComputerAction
    })?;
    let deadline_unix_ms = bot.computer.approval_timeout_secs.and_then(|secs| {
        parse_rfc3339_unix_ms(&approval.created_at)
            .map(|created_ms| created_ms.saturating_add((secs as i64).saturating_mul(1_000)))
    });
    Some(OverlayPendingApproval {
        id: approval.id.clone(),
        summary: single_line_summary(&approval.summary),
        tool: approval_tool_label(&approval),
        deadline_unix_ms,
    })
}

/// `GET /api/bots/{id}/computer/overlay-state` — session state/holder
/// (identical derivation to `GET .../computer`), the pending
/// computer-action approval while a live `Computer` session runs, and
/// the latest narration tail. With no session the honest
/// `Off`/`NoDriver` snapshot answers and both optional fields follow
/// the same rules (pending `null`, narration = last recorded tail).
pub async fn get_overlay_state(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<OverlayStateResponse>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    let dto = state
        .computer_sessions
        .snapshot(&deps(&state), &bot.id, bot.computer.mode)
        .await;
    let pending_approval = pending_overlay_approval(&state, &bot, &dto).await;
    let effective_state = if pending_approval.is_some()
        && state.computer_control.is_some()
        && dto.holder != Some(kumo_proto::ComputerControlHolder::User)
        && matches!(
            dto.state,
            ComputerSessionState::Ready | ComputerSessionState::BotDriving
        ) {
        ComputerSessionState::ApprovalPending
    } else {
        dto.state
    };
    let recorded = state
        .computer_sessions
        .narration_for(&bot.id)
        .map(|n| OverlayNarration {
            text: n.text,
            at_unix_ms: n.at_unix_ms,
            streaming: n.streaming,
        });
    // The proxy's batch caption stamp (when present and parseable)
    // wins over the recorded narration whenever it is at least as
    // new; a missing/corrupt stamp silently keeps the record.
    let caption_stamp = match crate::handlers::resolve_data_home(&state).await {
        Some(home) => read_caption_stamp(&home, &bot.id),
        None => None,
    };
    let narration = overlay_narration_with_caption_stamp(recorded, caption_stamp);
    Ok(Json(OverlayStateResponse {
        state: serde_string(&effective_state),
        holder: serde_opt_string(&dto.holder),
        pending_approval,
        narration,
    }))
}

#[derive(Debug, Deserialize)]
pub struct OverlayDecisionRequest {
    pub approval_id: String,
    /// `"allow"` or `"deny"`; anything else is a 400.
    pub decision: String,
}

#[derive(Debug, Serialize)]
pub struct OverlayDecisionResponse {
    pub approval_id: String,
    /// The approval's status after the decision (`approved`/`denied`),
    /// serialized exactly like the approval DTO's field.
    pub status: String,
}

/// `POST /api/bots/{id}/computer/overlay-decision` — resolve a pending
/// approval through the same gate path the chat card uses
/// (`decide_with_evidence`, allow-once: the overlay never grants
/// `always`). Bot scope is enforced here: an approval belonging to
/// another bot (or none) answers 404 as if it did not exist for this
/// bot. Already decided → 409 (the overlay card hides itself); the
/// gate's own idempotent replay is also mapped to 409 so a lost race
/// against the chat card never reports success twice.
pub async fn decide_overlay_approval(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<OverlayDecisionRequest>,
) -> Result<Json<OverlayDecisionResponse>, ApiError> {
    let bot = require_bot(&state, &id).await?;
    if req.approval_id.trim().is_empty() {
        return Err(ApiError::bad_request("approval_id cannot be empty"));
    }
    let decision = match req.decision.as_str() {
        "allow" => ApprovalDecision::Approve,
        "deny" => ApprovalDecision::Deny,
        other => {
            return Err(ApiError::bad_request(format!(
                "invalid decision '{other}'; expected 'allow' or 'deny'"
            )));
        }
    };
    let approval_id = req.approval_id.trim();
    let approval = state
        .approval_gate
        .get(approval_id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("approval '{approval_id}' not found")))?;
    if approval.bot_id.as_deref() != Some(bot.id.as_str()) {
        return Err(ApiError::not_found(format!(
            "approval '{approval_id}' not found for bot '{}'",
            bot.id
        )));
    }
    if approval.status != ApprovalStatus::Pending {
        return Err(ApiError::conflict("approval already decided"));
    }
    let outcome = state
        .approval_gate
        .decide_with_evidence(
            approval_id,
            DecideApprovalRequest {
                decision,
                decided_by: "computer-overlay".to_string(),
                reason: None,
                always: false,
            },
        )
        .await?;
    if outcome.response.idempotent_replay {
        return Err(ApiError::conflict("approval already decided"));
    }
    Ok(Json(OverlayDecisionResponse {
        approval_id: approval_id.to_string(),
        status: serde_string(&outcome.response.approval.status),
    }))
}

/// Parse an RFC3339 timestamp (`...Z` or `±HH:MM` offset, optional
/// fractional seconds) to unix milliseconds. Returns `None` on any
/// malformed input — callers treat that as "no deadline", never guess.
fn parse_rfc3339_unix_ms(value: &str) -> Option<i64> {
    let (date, time) = value.split_once(['T', ' '])?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    if d.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hms, offset_secs) = split_rfc3339_offset(time)?;
    let mut t = hms.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next()?.parse().ok()?;
    let sec_part = t.next()?;
    let (sec_s, frac_ms) = match sec_part.split_once('.') {
        Some((s, frac)) => {
            let mut digits = frac.to_string();
            while digits.len() < 3 {
                digits.push('0');
            }
            (s, digits[..3].parse::<i64>().ok()?)
        }
        None => (sec_part, 0),
    };
    let second: i64 = sec_s.parse().ok()?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(((days * 86_400 + hour * 3_600 + minute * 60 + second - offset_secs) * 1_000) + frac_ms)
}

fn split_rfc3339_offset(time: &str) -> Option<(&str, i64)> {
    if let Some(stripped) = time.strip_suffix('Z') {
        return Some((stripped, 0));
    }
    let idx = time.rfind(['+', '-'])?;
    let (hms, off) = time.split_at(idx);
    let sign = if off.starts_with('-') { -1 } else { 1 };
    let mut p = off[1..].split(':');
    let oh: i64 = p.next()?.parse().ok()?;
    let om: i64 = p.next().unwrap_or("0").parse().ok()?;
    Some((hms, sign * (oh * 3_600 + om * 60)))
}

/// Days since the unix epoch for a civil date (Howard Hinnant's
/// `days_from_civil`, the inverse of the formatter in `session.rs`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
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
    use kumo_proto::{
        BotRole, ComputerConfig, CreateBotRequest, EventEnvelope, EventKind, ProviderKind,
    };
    use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
    use kumo_security::{ApprovalGate, Vault};
    use kumo_store::Db;
    use serde_json::json;
    use tokio::sync::broadcast;
    use uuid::Uuid;

    use crate::ServerLimits;

    struct TestState {
        state: AppState,
        temp_dir: PathBuf,
    }

    // Mirrors the handlers/tests.rs + approvals.rs harness, trimmed to
    // what the overlay endpoints need: real gate + bot manager over one
    // in-memory store.
    async fn setup_state() -> TestState {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_overlay_test_{}", Uuid::new_v4().simple()));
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

    impl Drop for TestState {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.temp_dir);
        }
    }

    async fn create_bot(
        state: &AppState,
        name: &str,
        mode: ComputerMode,
        approval_timeout_secs: Option<u64>,
    ) -> BotProfile {
        state
            .bot_manager
            .create_bot(CreateBotRequest {
                computer: Some(ComputerConfig {
                    mode,
                    approval_timeout_secs,
                    ..Default::default()
                }),
                name: name.to_string(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-v1".to_string(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are a test bot.".to_string(),
                is_primary: Some(false),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap()
    }

    /// Fabricate a started (`Ready`, clone registered) session record —
    /// the same stored shape a real `start` commit leaves behind.
    async fn fabricate_live_session(state: &AppState, bot_id: &str) {
        let arc = state.computer_sessions.session_for(bot_id);
        let mut inner = arc.lock().await;
        inner.state = ComputerSessionState::Ready;
        inner.clone_active = true;
    }

    async fn request_computer_approval(
        state: &AppState,
        bot_id: &str,
        summary: &str,
    ) -> ApprovalRequest {
        state
            .approval_gate
            .request_approval(
                Some(bot_id.to_string()),
                ApprovalKind::ComputerAction,
                summary.to_string(),
                json!({ "tool": "computer_click" }),
            )
            .await
            .unwrap()
    }

    async fn overlay_state(
        state: &AppState,
        bot_id: &str,
    ) -> Result<OverlayStateResponse, ApiError> {
        let Json(resp) = get_overlay_state(State(state.clone()), Path(bot_id.to_string())).await?;
        Ok(resp)
    }

    async fn overlay_decide(
        state: &AppState,
        bot_id: &str,
        approval_id: &str,
        decision: &str,
    ) -> Result<OverlayDecisionResponse, ApiError> {
        let Json(resp) = decide_overlay_approval(
            State(state.clone()),
            Path(bot_id.to_string()),
            Json(OverlayDecisionRequest {
                approval_id: approval_id.to_string(),
                decision: decision.to_string(),
            }),
        )
        .await?;
        Ok(resp)
    }

    fn text_delta_envelope(bot_id: &str, turn_id: &str, delta: &str) -> EventEnvelope {
        EventEnvelope {
            event_id: 0,
            bot_id: Some(bot_id.to_string()),
            kind: EventKind::TextDelta {
                turn_id: turn_id.to_string(),
                delta: delta.to_string(),
            },
            created_at: String::new(),
        }
    }

    #[test]
    fn caption_stamp_parses_meta_lines_and_multiline_text() {
        let stamp = parse_caption_stamp("1700000000000\n1\nOpening the app\nthen clicking Save")
            .expect("valid stamp parses");
        assert_eq!(stamp.at_unix_ms, 1_700_000_000_000);
        assert!(stamp.streaming);
        assert_eq!(stamp.text, "Opening the app\nthen clicking Save");

        let done = parse_caption_stamp("42\n0\nFinished").expect("valid stamp parses");
        assert!(!done.streaming);

        // Missing/corrupt/partial (racing atomic rename) content is
        // ignored, never guessed at.
        assert!(parse_caption_stamp("").is_none());
        assert!(parse_caption_stamp("not-a-number\n1\ntext").is_none());
        assert!(parse_caption_stamp("42\nmaybe\ntext").is_none());
        assert!(parse_caption_stamp("42\n1").is_none());
        assert!(parse_caption_stamp("42\n1\n").is_none());
    }

    #[test]
    fn caption_stamp_adopt_ordering_newer_wins_older_never_overwrites() {
        let recorded = |at: i64| {
            Some(OverlayNarration {
                text: "recorded narration".to_string(),
                at_unix_ms: at,
                streaming: true,
            })
        };
        let stamp = |at: i64, streaming: bool| {
            Some(CaptionStamp {
                at_unix_ms: at,
                streaming,
                text: "batch caption".to_string(),
            })
        };

        // Newer (and equal-age) stamps replace the record.
        for at in [1001, 1000] {
            let adopted = overlay_narration_with_caption_stamp(recorded(1000), stamp(at, false))
                .expect("stamp adopted");
            assert_eq!(adopted.text, "batch caption", "stamp at {at} wins");
            assert_eq!(adopted.at_unix_ms, at);
            assert!(!adopted.streaming);
        }

        // An older stamp never overwrites a fresher record.
        let kept = overlay_narration_with_caption_stamp(recorded(1000), stamp(999, true))
            .expect("record kept");
        assert_eq!(kept.text, "recorded narration");
        assert_eq!(kept.at_unix_ms, 1000);
        assert!(kept.streaming);

        // No stamp: the record stands. No record: the stamp shows.
        let kept = overlay_narration_with_caption_stamp(recorded(1000), None)
            .expect("record kept without stamp");
        assert_eq!(kept.text, "recorded narration");
        let adopted = overlay_narration_with_caption_stamp(None, stamp(5, true))
            .expect("stamp is the only narration source");
        assert_eq!(adopted.text, "batch caption");
        assert!(overlay_narration_with_caption_stamp(None, None).is_none());
    }

    #[test]
    fn caption_finish_stamp_closes_streaming_and_keeps_last_text() {
        // Proxy batch-end stamp: streaming=0, empty text (`42\n0` and
        // the trailing-newline form both occur from the writer).
        for content in ["10\n0", "10\n0\n"] {
            let finish = parse_caption_stamp(content).expect("finish stamp parses");
            assert!(!finish.streaming, "finish stamp for {content:?}");
            assert!(finish.text.is_empty());
        }
        let recorded = Some(OverlayNarration {
            text: "Clicking Save".to_string(),
            at_unix_ms: 5,
            streaming: true,
        });
        let finish = parse_caption_stamp("10\n0\n").expect("finish stamp parses");
        let adopted = overlay_narration_with_caption_stamp(recorded, Some(finish))
            .expect("finish adopted over the streaming record");
        assert_eq!(
            adopted.text, "Clicking Save",
            "last caption stays during fade-out"
        );
        assert_eq!(adopted.at_unix_ms, 10);
        assert!(!adopted.streaming, "bubble can close on schedule");

        // Nothing to finish without a record: stays absent.
        let finish = parse_caption_stamp("10\n0\n").expect("finish stamp parses");
        assert!(overlay_narration_with_caption_stamp(None, Some(finish)).is_none());
    }

    #[test]
    fn caption_stamp_adopt_trims_defensively_to_400_chars() {
        let long = "x".repeat(450) + "end";
        let adopted = overlay_narration_with_caption_stamp(
            None,
            Some(CaptionStamp {
                at_unix_ms: 7,
                streaming: true,
                text: long,
            }),
        )
        .expect("stamp adopted");
        assert_eq!(adopted.text.chars().count(), NARRATION_TAIL_MAX_CHARS);
        assert!(adopted.text.ends_with("end"));
    }

    #[test]
    fn rfc3339_parser_round_trips_known_timestamps() {
        assert_eq!(parse_rfc3339_unix_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_unix_ms("1970-01-01T00:00:01.500Z"),
            Some(1500)
        );
        assert_eq!(parse_rfc3339_unix_ms("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(parse_rfc3339_unix_ms("1969-12-31T19:00:00-05:00"), Some(0));
        assert_eq!(parse_rfc3339_unix_ms("2026-13-01T00:00:00Z"), None);
        assert_eq!(parse_rfc3339_unix_ms("not-a-date"), None);
        assert_eq!(parse_rfc3339_unix_ms("2026-01-01"), None);
    }

    #[tokio::test]
    async fn overlay_state_without_session_reports_off_and_no_pending() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Idle", ComputerMode::Computer, Some(120)).await;
        // A pending approval exists, but no live session: the card must
        // stay empty and the state is the honest snapshot default.
        request_computer_approval(&h.state, &bot.id, "Click the button").await;

        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        assert_eq!(resp.state, "off");
        assert!(resp.pending_approval.is_none());
        assert!(resp.narration.is_none());
    }

    #[tokio::test]
    async fn overlay_state_live_computer_session_shows_pending_with_deadline() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Live", ComputerMode::Computer, Some(120)).await;
        fabricate_live_session(&h.state, &bot.id).await;
        let apr = request_computer_approval(&h.state, &bot.id, "Click  the\nbutton").await;

        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        assert_eq!(resp.state, "ready");
        let pending = resp
            .pending_approval
            .expect("live Computer session shows the approval");
        assert_eq!(pending.id, apr.id);
        assert_eq!(pending.summary, "Click the button");
        assert_eq!(pending.tool, "computer_click");
        let created_ms = parse_rfc3339_unix_ms(&apr.created_at).expect("created_at parses");
        assert_eq!(
            pending.deadline_unix_ms,
            Some(created_ms + 120_000),
            "deadline = created_at + approval_timeout_secs"
        );
    }

    #[tokio::test]
    async fn overlay_state_browser_mode_never_shows_pending() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Browser", ComputerMode::Browser, Some(120)).await;
        fabricate_live_session(&h.state, &bot.id).await;
        request_computer_approval(&h.state, &bot.id, "Click the button").await;

        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        assert_eq!(
            resp.state, "ready",
            "the record is live; mode alone gates the card"
        );
        assert!(resp.pending_approval.is_none());
    }

    #[tokio::test]
    async fn overlay_state_indefinite_timeout_has_no_deadline() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Patient", ComputerMode::Computer, None).await;
        fabricate_live_session(&h.state, &bot.id).await;
        request_computer_approval(&h.state, &bot.id, "Click the button").await;

        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        let pending = resp.pending_approval.expect("approval still shows");
        assert_eq!(pending.deadline_unix_ms, None);
    }

    #[tokio::test]
    async fn overlay_state_narration_reflects_deltas_and_turn_end() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Narrator", ComputerMode::Computer, None).await;
        fabricate_live_session(&h.state, &bot.id).await;

        // Streamed through the same broadcast-fold the tap applies.
        h.state
            .computer_sessions
            .note_event(&text_delta_envelope(&bot.id, "turn-1", "Hello "));
        h.state
            .computer_sessions
            .note_event(&text_delta_envelope(&bot.id, "turn-1", "world"));

        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        let narration = resp.narration.expect("deltas recorded a narration");
        assert_eq!(narration.text, "Hello world");
        assert!(narration.streaming);
        assert!(narration.at_unix_ms > 0);

        // Turn boundary (tool call / turn end) stops streaming but
        // keeps the tail.
        h.state.computer_sessions.finish_narration(&bot.id);
        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        let narration = resp.narration.expect("tail survives the boundary");
        assert_eq!(narration.text, "Hello world");
        assert!(!narration.streaming);

        // A new turn's first delta resets the tail instead of mixing.
        h.state
            .computer_sessions
            .note_event(&text_delta_envelope(&bot.id, "turn-2", "Next turn"));
        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        let narration = resp.narration.expect("new turn recorded");
        assert_eq!(narration.text, "Next turn");
        assert!(narration.streaming);
    }

    #[tokio::test]
    async fn overlay_decision_allow_and_deny_reach_the_gate() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Decider", ComputerMode::Computer, None).await;

        let allow_apr = request_computer_approval(&h.state, &bot.id, "Click A").await;
        let resp = overlay_decide(&h.state, &bot.id, &allow_apr.id, "allow")
            .await
            .unwrap();
        assert_eq!(resp.approval_id, allow_apr.id);
        assert_eq!(resp.status, "approved");
        let stored = h
            .state
            .approval_gate
            .get(&allow_apr.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.status, ApprovalStatus::Approved);

        let deny_apr = request_computer_approval(&h.state, &bot.id, "Click B").await;
        let resp = overlay_decide(&h.state, &bot.id, &deny_apr.id, "deny")
            .await
            .unwrap();
        assert_eq!(resp.status, "denied");
        let stored = h
            .state
            .approval_gate
            .get(&deny_apr.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.status, ApprovalStatus::Denied);
    }

    #[tokio::test]
    async fn overlay_decision_second_decision_conflicts() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Twice", ComputerMode::Computer, None).await;
        let apr = request_computer_approval(&h.state, &bot.id, "Click A").await;

        overlay_decide(&h.state, &bot.id, &apr.id, "allow")
            .await
            .unwrap();
        let err = overlay_decide(&h.state, &bot.id, &apr.id, "deny")
            .await
            .expect_err("an already-decided approval must conflict, not replay");
        assert_eq!(err.status, StatusCode::CONFLICT);

        // The first decision still stands.
        let stored = h.state.approval_gate.get(&apr.id).await.unwrap().unwrap();
        assert_eq!(stored.status, ApprovalStatus::Approved);
    }

    #[tokio::test]
    async fn overlay_decision_wrong_bot_and_unknown_id_are_not_found() {
        let h = setup_state().await;
        let bot_a = create_bot(&h.state, "A", ComputerMode::Computer, None).await;
        let bot_b = create_bot(&h.state, "B", ComputerMode::Computer, None).await;
        let apr = request_computer_approval(&h.state, &bot_a.id, "Click A").await;

        // Another bot's approval id: rejected as not found for this bot,
        // and the approval itself stays pending.
        let err = overlay_decide(&h.state, &bot_b.id, &apr.id, "allow")
            .await
            .expect_err("cross-bot decision must be rejected");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        let stored = h.state.approval_gate.get(&apr.id).await.unwrap().unwrap();
        assert_eq!(stored.status, ApprovalStatus::Pending);

        let err = overlay_decide(&h.state, &bot_a.id, "apr_does_not_exist", "allow")
            .await
            .expect_err("unknown approval must 404");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn overlay_decision_invalid_decision_is_bad_request() {
        let h = setup_state().await;
        let bot = create_bot(&h.state, "Strict", ComputerMode::Computer, None).await;
        let apr = request_computer_approval(&h.state, &bot.id, "Click A").await;

        for bogus in ["maybe", "", "APPROVE", "allowed"] {
            let err = overlay_decide(&h.state, &bot.id, &apr.id, bogus)
                .await
                .expect_err("only 'allow'/'deny' are decisions");
            assert_eq!(err.status, StatusCode::BAD_REQUEST, "decision {bogus:?}");
        }
        let stored = h.state.approval_gate.get(&apr.id).await.unwrap().unwrap();
        assert_eq!(stored.status, ApprovalStatus::Pending);
    }

    #[tokio::test]
    async fn overlay_state_reports_approval_pending_when_control_wired() {
        let mut h = setup_state().await;
        let control = Arc::new(kumo_security::ComputerControl::new());
        h.state.computer_control = Some(control.clone());
        h.state.computer_sessions =
            crate::computer::ComputerSessionManager::new(Some(control.clone()));
        let bot = create_bot(&h.state, "Wired", ComputerMode::Computer, Some(120)).await;
        fabricate_live_session(&h.state, &bot.id).await;
        let _apr = request_computer_approval(&h.state, &bot.id, "Click C").await;

        let resp = overlay_state(&h.state, &bot.id).await.unwrap();
        assert_eq!(resp.state, "approval_pending");
        assert!(resp.pending_approval.is_some());

        control.take(&bot.id, "req-1");
        let resp_user = overlay_state(&h.state, &bot.id).await.unwrap();
        assert_eq!(resp_user.state, "user_driving");
    }

    async fn audit_rows(
        state: &AppState,
        bot_id: &str,
        limit: Option<u32>,
    ) -> Result<Vec<ComputerAuditRow>, ApiError> {
        let Json(rows) = list_computer_audit(
            State(state.clone()),
            Path(bot_id.to_string()),
            Query(ComputerAuditQuery { limit }),
        )
        .await?;
        Ok(rows)
    }

    /// One stored decision through the same gate-shaped fields the agent
    /// writes (`permission_level`/`decision`/`reason` tokens).
    fn audit_row(bot_id: &str, decision: &str, hard_class: Option<&str>) -> kumo_store::NewComputerActionAudit {
        kumo_store::NewComputerActionAudit {
            bot_id: bot_id.to_string(),
            turn_id: "turn_1".to_string(),
            server_id: "browser-b1".to_string(),
            tool_name: "mcp__browser-b1__browser_click".to_string(),
            permission_level: "automatic".to_string(),
            decision: decision.to_string(),
            reason: "automatic_low_risk".to_string(),
            risk: "low".to_string(),
            hard_class: hard_class.map(str::to_string),
            profile_kind: "isolated".to_string(),
        }
    }

    #[test]
    fn audit_limit_is_clamped_at_the_boundary() {
        assert_eq!(audit_limit(None), COMPUTER_AUDIT_DEFAULT_LIMIT);
        assert_eq!(audit_limit(Some(0)), 1, "never zero rows");
        assert_eq!(audit_limit(Some(20)), 20, "an in-range ask passes through");
        assert_eq!(
            audit_limit(Some(COMPUTER_AUDIT_MAX_LIMIT + 1)),
            COMPUTER_AUDIT_MAX_LIMIT,
            "the ceiling is the contract's 1000"
        );
    }

    #[tokio::test]
    async fn audit_endpoint_scopes_to_the_bot_and_clamps_the_limit() {
        let h = setup_state().await;
        let bot_a = create_bot(&h.state, "Audited", ComputerMode::Computer, None).await;
        let bot_b = create_bot(&h.state, "Other", ComputerMode::Computer, None).await;
        for (bot_id, decision, hard) in [
            (bot_a.id.as_str(), "auto_allow", None),
            (bot_a.id.as_str(), "asked_denied", Some("send")),
            (bot_b.id.as_str(), "asked_approved", None),
        ] {
            h.state
                .db
                .insert_computer_action_audit(&audit_row(bot_id, decision, hard))
                .await
                .unwrap();
        }

        // Bot scope: the other bot's row never appears in this list.
        let rows = audit_rows(&h.state, &bot_a.id, None).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.bot_id == bot_a.id));
        assert_eq!(rows[0].decision, "asked_denied", "newest first");
        assert_eq!(rows[0].hard_class.as_deref(), Some("send"));
        assert_eq!(rows[1].decision, "auto_allow");
        // The wire row keeps every gate token verbatim.
        assert_eq!(rows[1].permission_level, "automatic");
        assert_eq!(rows[1].reason, "automatic_low_risk");
        assert_eq!(rows[1].risk, "low");
        assert_eq!(rows[1].profile_kind, "isolated");
        assert_eq!(rows[1].tool_name, "mcp__browser-b1__browser_click");
        assert_eq!(rows[1].gate_kind, "mcp", "a named server is an MCP tool");
        assert!(!rows[1].created_at.is_empty());

        // Limit 0 is clamped to one row, not to an empty answer.
        let one = audit_rows(&h.state, &bot_a.id, Some(0)).await.unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].decision, "asked_denied");

        // An out-of-range ceiling ask is clamped, not rejected.
        let capped = audit_rows(&h.state, &bot_a.id, Some(u32::MAX))
            .await
            .unwrap();
        assert_eq!(capped.len(), 2, "the ceiling never errors, it bounds");

        // Bot scope again: bot_b answers its own single row, never bot_a's.
        let other = audit_rows(&h.state, &bot_b.id, Some(50)).await.unwrap();
        assert_eq!(other.len(), 1, "bot_b owns exactly its own row");
        assert_eq!(other[0].permission_level, "automatic");

        // A bot with no decisions answers an empty array (an honest empty
        // list, never a 404 and never another bot's rows).
        let silent = create_bot(&h.state, "Silent", ComputerMode::Computer, None).await;
        let empty = audit_rows(&h.state, &silent.id, None).await.unwrap();
        assert!(empty.is_empty());

        // An unknown bot is a 404 like every per-bot handler.
        let err = audit_rows(&h.state, "bot_missing", None)
            .await
            .expect_err("unknown bot must 404");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
    }

    async fn audit_trail_rows(
        state: &AppState,
        bot_id: Option<&str>,
        limit: Option<u32>,
    ) -> Result<Vec<ComputerAuditRow>, ApiError> {
        let Json(rows) = list_computer_audit_trail(
            State(state.clone()),
            Query(ComputerAuditTrailQuery {
                bot_id: bot_id.map(str::to_string),
                limit,
            }),
        )
        .await?;
        Ok(rows)
    }

    #[tokio::test]
    async fn trail_endpoint_answers_a_deleted_bot_instead_of_404() {
        let h = setup_state().await;
        // A bot that no longer exists in `bots` at all is exactly what the
        // trail is for: its rows were written before the delete and must stay
        // readable. Nothing here calls `create_bot` for it on purpose.
        let ghost = "bot_deleted_ghost";
        h.state
            .db
            .insert_computer_action_audit(&audit_row(ghost, "auto_allow", Some("send")))
            .await
            .unwrap();
        h.state
            .db
            .insert_computer_action_audit(&audit_row(ghost, "asked_approved", None))
            .await
            .unwrap();
        // And a live bot's row, so the unfiltered read proves the global
        // scope really is global.
        let live = create_bot(&h.state, "StillHere", ComputerMode::Computer, None).await;
        h.state
            .db
            .insert_computer_action_audit(&audit_row(&live.id, "asked_denied", Some("delete")))
            .await
            .unwrap();

        // The deleted bot's trail comes back, newest first — no existence
        // check anywhere on this path.
        let ghost_rows = audit_trail_rows(&h.state, Some(ghost), None)
            .await
            .expect("a deleted bot must not 404");
        assert_eq!(ghost_rows.len(), 2);
        assert!(ghost_rows.iter().all(|row| row.bot_id == ghost));
        assert_eq!(ghost_rows[0].decision, "asked_approved", "newest first");
        assert_eq!(ghost_rows[1].hard_class.as_deref(), Some("send"));

        // Unfiltered: every bot's decisions, the deleted one included.
        let all = audit_trail_rows(&h.state, None, None).await.unwrap();
        assert_eq!(all.len(), 3);
        assert!(all.iter().any(|row| row.bot_id == ghost));
        assert!(all.iter().any(|row| row.bot_id == live.id));

        // The wire row carries the gate kind and every stored token.
        let live_rows = audit_trail_rows(&h.state, Some(&live.id), None)
            .await
            .unwrap();
        assert_eq!(live_rows.len(), 1);
        assert_eq!(live_rows[0].decision, "asked_denied");
        assert_eq!(live_rows[0].gate_kind, "mcp");
        assert_eq!(live_rows[0].permission_level, "automatic");

        // An id that never existed is an honest empty list, not an error.
        let nobody = audit_trail_rows(&h.state, Some("bot_never_existed"), None)
            .await
            .expect("an unknown filter is not a failure");
        assert!(nobody.is_empty());

        // A blank filter is "no scope asked", never a bot named "".
        for blank in [Some(""), Some("   ")] {
            let unfiltered = audit_trail_rows(&h.state, blank, Some(2))
                .await
                .unwrap();
            assert_eq!(unfiltered.len(), 2, "blank bot_id reads the whole trail");
        }

        // Same limit contract as the bot-scoped endpoint.
        let one = audit_trail_rows(&h.state, Some(ghost), Some(0))
            .await
            .unwrap();
        assert_eq!(one.len(), 1);
        let capped = audit_trail_rows(&h.state, Some(ghost), Some(u32::MAX))
            .await
            .unwrap();
        assert_eq!(capped.len(), 2, "the ceiling bounds, never errors");
    }

    #[tokio::test]
    async fn start_computer_session_rejects_vm_mode_with_conflict() {
        let h = setup_state().await;
        let vm_bot = create_bot(&h.state, "VmBot", ComputerMode::Vm, None).await;
        let err = start_computer_session(State(h.state.clone()), Path(vm_bot.id), None)
            .await
            .expect_err("Vm mode must fail closed with 409");
        assert_eq!(err.status, StatusCode::CONFLICT);
        assert!(err.message.contains("VM supervisor is not provisioned yet"));
    }
}
