use std::time::Instant;

use axum::extract::{Path, Query, State};
use axum::body::Body;
use futures_util::StreamExt;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use kumo_proto::{
    AcpPreset, ApprovalRequest, ApprovalStatus, ArchivedBotSummary, AttachmentDto, BotDeleteMode,
    BotProfile, ClearChatResponse,
    CreateBotRequest, DecideApprovalRequest, DecideApprovalResponse, DeleteArchivedResponse,
    DeleteBotRequest, DeleteBotResponse, EventEnvelope,
    McpServerConfig, McpServerSummary, MemoryItemDto, MessageDto, PluginLogEntry, PluginSummary,
    ProviderCatalogEntry, ProviderInstallRequest, ProviderInstallResponse, ProviderKind,
    ProviderLoginPhase, ProviderLoginRequest, ProviderLoginResponse, ProviderModelInfo,
    ProviderTestRequest, ProviderTestResponse, ProviderUsageSummary, QuotaSummary,
    QuotaWindowSummary, SendMessageRequest, SendMessageResponse, SetVaultKeyRequest,
    TelemetrySummary, UiActionRequest, UiActionResponse, UiPanel, UpdateBotRequest,
    UpdateMemoryPinRequest, VaultKeyEntry,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use kumo_agent::AgentError;
use kumo_bots::BotError;
use kumo_hooks::HookError;
use kumo_provider::{
    build_provider_catalog, fetch_anthropic_models, fetch_openai_models, find_first_secret,
    resolve_models_base_url, vault_candidates_for_provider,
};
use kumo_security::SecurityError;
use kumo_store::{rail_id_for_provider, Db, NewAttachment, QuotaObservation, StoreError, UsageTotals};
use tokio::io::AsyncWriteExt;

use super::AppState;

/// Structured HTTP error converted to `{ "error": "..." }` JSON responses.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound(msg) => Self::not_found(msg),
            StoreError::CannotDeletePrimary(id) => {
                Self::conflict(format!("cannot delete primary bot '{id}'"))
            }
            StoreError::InvalidEnum { .. } => Self::bad_request(err.to_string()),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}

impl From<SecurityError> for ApiError {
    fn from(err: SecurityError) -> Self {
        match err {
            SecurityError::ApprovalNotFound(_) => Self::not_found(err.to_string()),
            SecurityError::InvalidKeyName(_)
            | SecurityError::SecretNotAllowed(_)
            | SecurityError::SecretNotFound(_) => Self::bad_request(err.to_string()),
            SecurityError::Store(e) => Self::from(e),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}

impl From<BotError> for ApiError {
    fn from(err: BotError) -> Self {
        match err {
            BotError::NotFound(_) => Self::not_found(err.to_string()),
            BotError::CannotDeletePrimary(_) => Self::conflict(err.to_string()),
            BotError::NotPrimary(_)
            | BotError::SelfDelegation(_)
            | BotError::DelegationDepthExceeded { .. } => Self::bad_request(err.to_string()),
            BotError::Store(e) => Self::from(e),
        }
    }
}

impl From<HookError> for ApiError {
    fn from(err: HookError) -> Self {
        match err {
            HookError::PluginNotFound(_)
            | HookError::ToolNotFound(_, _)
            | HookError::PanelNotFound(_) => Self::not_found(err.to_string()),
            HookError::OverrideConflict { .. } => Self::new(StatusCode::CONFLICT, err.to_string()),
            HookError::PendingApproval(_, _) => Self::new(StatusCode::ACCEPTED, err.to_string()),
            HookError::Luau(_) => Self::bad_request(err.to_string()),
            HookError::Security(e) => Self::from(e),
            HookError::Store(e) => Self::from(e),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}

impl From<AgentError> for ApiError {
    fn from(err: AgentError) -> Self {
        match err {
            AgentError::BotNotFound(_) => Self::not_found(err.to_string()),
            AgentError::MissingProviderKey(_) | AgentError::BlockedByHook { .. } => {
                Self::bad_request(err.to_string())
            }
            AgentError::Store(e) => Self::from(e),
            AgentError::Security(e) => Self::from(e),
            AgentError::Hook(e) => Self::from(e),
            AgentError::Bot(e) => Self::from(e),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CancelBotResponse {
    pub bot_id: String,
    pub cancelled: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DeleteVaultKeyResponse {
    pub key_name: String,
    pub deleted: bool,
}

#[derive(Debug, Deserialize)]
pub struct EventsQuery {
    pub since: Option<i64>,
    pub limit: Option<usize>,
}

/// Optional paging for the bot messages endpoint: a limit opts into the paged
/// form (latest page, or the page ending before the before message id); without
/// it the historical full list is returned.
#[derive(Debug, Default, Deserialize)]
pub struct ListMessagesQuery {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub before: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ApprovalsQuery {
    pub status: Option<ApprovalStatus>,
}

#[derive(Debug, Deserialize)]
pub struct PluginLogsQuery {
    pub plugin_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ProviderModelsQuery {
    pub provider: ProviderKind,
    pub acp_preset: Option<AcpPreset>,
    pub base_url: Option<String>,
    pub bot_id: Option<String>,
    pub model: Option<String>,
}

pub async fn api_not_found() -> ApiError {
    ApiError::not_found("API endpoint not found")
}

/// Explain what `active_bots` actually counts, so operators do not read it as
/// "HTTP connections" or "turns currently executing".
const ACTIVE_TURN_SEMANTICS: &str = "active_bots/active_turns count turns holding a live \
cancellation token: queued-but-not-yet-executing turns are included. journal_running_turns is the \
durable count of turns whose journal row is still 'running'; queued_turns is the derived \
difference (an upper bound) between the two.";

/// Liveness probe plus turn/plugin telemetry.
///
/// The payload is built as JSON (not `HealthResponse`) because the clarifying
/// counters are additive and `kumo-proto` is a frozen contract. Every field the
/// UI reads (`status`, `version`, `uptime_secs`, `active_bots`,
/// `active_plugins`) keeps its name and type.
pub async fn get_health(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let active_plugins = state.plugin_manager.active_plugin_count().await;
    let active_turns = state.agent_loop.active_turn_count();
    let (journal_running_turns, journal_error) = match state.db.unfinished_turns().await {
        Ok(turns) => (turns.len() as u32, None),
        Err(err) => {
            // Health must stay available even if the journal table is unhappy,
            // but it must not claim "ok" while the database is failing.
            tracing::warn!(error = %err, "health: failed to read turn journal counts");
            (0, Some(err.to_string()))
        }
    };
    let queued_turns = active_turns.saturating_sub(journal_running_turns);

    Ok(Json(json!({
        "status": if journal_error.is_some() { "degraded" } else { "ok" },
        "journal_error": journal_error,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": state.started_at.elapsed().as_secs(),
        "active_bots": active_turns,
        "active_plugins": active_plugins,
        "active_turns": active_turns,
        "queued_turns": queued_turns,
        "journal_running_turns": journal_running_turns,
        "active_turn_semantics": ACTIVE_TURN_SEMANTICS,
    })))
}

pub async fn list_bots(State(state): State<AppState>) -> Result<Json<Vec<BotProfile>>, ApiError> {
    Ok(Json(state.bot_manager.list_bots().await?))
}

pub async fn create_bot(
    State(state): State<AppState>,
    Json(req): Json<CreateBotRequest>,
) -> Result<(StatusCode, Json<BotProfile>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("bot name cannot be empty"));
    }
    let bot = state.bot_manager.create_bot(req).await?;
    Ok((StatusCode::CREATED, Json(bot)))
}

pub async fn update_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotRequest>,
) -> Result<Json<BotProfile>, ApiError> {
    let updated = state
        .bot_manager
        .update_bot(&id, req)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("bot '{id}' not found")))?;
    Ok(Json(updated))
}

pub async fn set_primary_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BotProfile>, ApiError> {
    let updated = state.bot_manager.set_primary(&id).await?;
    Ok(Json(updated))
}

/// Deletes a bot: archive soft-deletes it and archives its messages,
/// complete permanently removes bot, messages, and memories. The
/// primary bot is refused with 409.
pub async fn delete_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DeleteBotRequest>,
) -> Result<Json<DeleteBotResponse>, ApiError> {
    // Complete mode removes the files too; archive keeps them with the bot.
    let paths = if req.mode == BotDeleteMode::Complete {
        state
            .db
            .list_attachments_for_bot(&id)
            .await?
            .iter()
            .map(|a| a.rel_path.clone())
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let resp = state.bot_manager.delete_bot(&id, req.mode).await?;
    remove_attachment_files(&state, &paths).await;
    Ok(Json(resp))
}

/// Lists soft-deleted (archived) bots with archived-message counts.
pub async fn list_archived_bots(
    State(state): State<AppState>,
) -> Result<Json<Vec<ArchivedBotSummary>>, ApiError> {
    Ok(Json(state.bot_manager.list_archived_bots().await?))
}

/// Permanently deletes an archived bot (complete mode).
pub async fn delete_archived_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteBotResponse>, ApiError> {
    let paths = state
        .db
        .list_attachments_for_bot(&id)
        .await?
        .iter()
        .map(|a| a.rel_path.clone())
        .collect::<Vec<_>>();
    let resp = state.bot_manager.delete_archived_bot(&id).await?;
    remove_attachment_files(&state, &paths).await;
    Ok(Json(resp))
}

/// Clears a bot's chat: durable facts are flushed to memory first, then the active
/// messages are archived (kept in the vault) and the bot compaction state is reset.
pub async fn clear_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ClearChatResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    if state.agent_loop.is_turn_active(&id) {
        return Err(ApiError::conflict(
            "cannot clear a bot chat while a turn is running",
        ));
    }
    let flushed_memories = state.agent_loop.flush_bot_facts(&id).await?;
    let archived_messages = state.db.archive_bot_messages(&id).await?;
    state.db.update_bot_compaction(&id, None, None).await?;
    Ok(Json(ClearChatResponse {
        bot_id: id,
        archived_messages,
        flushed_memories,
    }))
}

pub async fn list_bot_memories(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<MemoryItemDto>>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    Ok(Json(state.db.list_memories(&id, None, 100).await?))
}

pub async fn delete_archived_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteArchivedResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let paths = state
        .db
        .list_attachments_for_archived_messages(&id)
        .await?
        .iter()
        .map(|a| a.rel_path.clone())
        .collect::<Vec<_>>();
    let deleted = state.db.delete_archived_messages(&id).await?;
    remove_attachment_files(&state, &paths).await;
    Ok(Json(DeleteArchivedResponse { deleted }))
}

pub async fn update_memory_pin(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateMemoryPinRequest>,
) -> Result<Json<MemoryItemDto>, ApiError> {
    let updated = state
        .db
        .set_memory_pinned(&id, req.pinned)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("memory '{id}' not found")))?;
    Ok(Json(updated))
}

/// Decodes the percent-encoded `x-upload-filename` header value.
fn decode_percent(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reduces a client-supplied file name to one safe path component: no
/// directory traversal, no Windows-reserved stems, no trailing dots/spaces.
fn sanitize_upload_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let mut cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        return "file".into();
    }
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: [&str; 13] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6",
        "COM7", "COM8", "COM9",
    ];
    let mut cleaned = if RESERVED.contains(&stem.as_str()) {
        match cleaned.rfind('.') {
            Some(pos) if pos > 0 => format!("{}_.{}", &cleaned[..pos], &cleaned[pos + 1..]),
            _ => format!("{cleaned}_"),
        }
    } else {
        cleaned
    };
    if cleaned.len() > 180 {
        let mut end = 180;
        while !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        cleaned.truncate(end);
    }
    cleaned
}

fn new_upload_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("att_{nanos:x}{:x}{n:x}", std::process::id())
}

/// Best-effort removal of uploaded files (and their per-upload directory).
async fn remove_attachment_files(state: &AppState, rel_paths: &[String]) {
    let root = state.agent_loop.workspace_root().to_path_buf();
    for rel in rel_paths {
        let path = root.join(rel);
        let _ = tokio::fs::remove_file(&path).await;
        if let Some(parent) = path.parent() {
            let _ = tokio::fs::remove_dir(parent).await;
        }
    }
}

/// Sweeps uploads that were never bound to a message (drafts abandoned
/// before sending). Called once at daemon startup; returns how many rows
/// were removed. Bound attachments are never touched here.
pub async fn cleanup_unbound_uploads(state: &AppState) -> usize {
    let Ok(unbound) = state.db.list_unbound_attachments().await else {
        return 0;
    };
    let mut removed = 0;
    for att in &unbound {
        if let Ok(Some(_)) = state.db.delete_attachment(&att.id).await {
            remove_attachment_files(state, std::slice::from_ref(&att.rel_path)).await;
            removed += 1;
        }
    }
    removed
}

/// Streams one uploaded file to `artifacts/uploads/<id>/<filename>` under
/// the workspace root and registers it as an unbound attachment. The file
/// name rides in the percent-encoded `x-upload-filename` header; there is
/// intentionally no size limit — the body streams straight to disk.
pub async fn upload_attachment(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<AttachmentDto>, ApiError> {
    let raw_name = headers
        .get("x-upload-filename")
        .and_then(|v| v.to_str().ok())
        .map(decode_percent)
        .unwrap_or_default();
    let filename = sanitize_upload_filename(&raw_name);
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let upload_id = new_upload_id();
    let rel_dir = format!("artifacts/uploads/{upload_id}");
    let abs_dir = state.agent_loop.workspace_root().join(&rel_dir);
    let server_err = |msg: String| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, msg);
    if let Err(err) = tokio::fs::create_dir_all(&abs_dir).await {
        return Err(server_err(format!("upload directory failed: {err}")));
    }
    let abs_path = abs_dir.join(&filename);
    let mut file = match tokio::fs::File::create(&abs_path).await {
        Ok(file) => file,
        Err(err) => {
            let _ = tokio::fs::remove_dir(&abs_dir).await;
            let message = format!("upload file failed: {err}");
            return Err(server_err(message));
        }
    };

    let mut stream = body.into_data_stream();
    let mut size_bytes: u64 = 0;
    let mut failure: Option<String> = None;
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(data) => {
                size_bytes += data.len() as u64;
                if let Err(err) = file.write_all(&data).await {
                    failure = Some(format!("upload write failed: {err}"));
                    break;
                }
            }
            Err(err) => {
                failure = Some(format!("upload stream failed: {err}"));
                break;
            }
        }
    }
    if failure.is_none() {
        if let Err(err) = file.flush().await {
            failure = Some(format!("upload flush failed: {err}"));
        }
    }
    drop(file);
    if let Some(message) = failure {
        let _ = tokio::fs::remove_file(&abs_path).await;
        let _ = tokio::fs::remove_dir(&abs_dir).await;
        return Err(server_err(message));
    }

    let rel_path = format!("{rel_dir}/{filename}");
    match state
        .db
        .create_attachment(NewAttachment {
            id: Some(upload_id),
            filename,
            rel_path,
            content_type,
            size_bytes,
        })
        .await
    {
        Ok(dto) => Ok(Json(dto)),
        Err(err) => {
            let _ = tokio::fs::remove_file(&abs_path).await;
            let _ = tokio::fs::remove_dir(&abs_dir).await;
            Err(err.into())
        }
    }
}

pub async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ListMessagesQuery>,
) -> Result<Json<Vec<MessageDto>>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    // Paged form (?limit=100&before=<id>) is opt-in: without a limit parameter the
    // historical full-list response is preserved for existing clients.
    if let Some(limit) = query.limit {
        let limit = limit.clamp(1, 500);
        let before = query.before.filter(|value| !value.trim().is_empty());
        return Ok(Json(
            state.db.list_messages_paged(&id, before, limit).await?,
        ));
    }
    Ok(Json(state.db.list_messages(&id).await?))
}

pub async fn send_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SendMessageRequest>,
) -> Result<Json<SendMessageResponse>, ApiError> {
    if req.content.trim().is_empty() && req.attachment_ids.is_empty() {
        return Err(ApiError::bad_request(
            "message content cannot be empty without attachments",
        ));
    }
    if !req.attachment_ids.is_empty() {
        let found = state.db.get_attachments(&req.attachment_ids).await?;
        let all_unbound = found.len() == req.attachment_ids.len()
            && found.iter().all(|a| a.message_id.is_none());
        if !all_unbound {
            return Err(ApiError::bad_request(
                "attachment ids must reference existing unbound uploads",
            ));
        }
    }
    let ack = if req.attachment_ids.is_empty() {
        state.agent_loop.start_turn(&id, &req.content).await?
    } else {
        state
            .agent_loop
            .start_turn_with_attachments(&id, &req.content, &req.attachment_ids)
            .await?
    };
    Ok(Json(ack))
}

pub async fn cancel_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CancelBotResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let cancelled = state.agent_loop.cancel_turn(&id);
    Ok(Json(CancelBotResponse {
        bot_id: id,
        cancelled,
    }))
}

pub async fn list_events(
    State(state): State<AppState>,
    Query(query): Query<EventsQuery>,
) -> Result<Json<Vec<EventEnvelope>>, ApiError> {
    let since = query.since.unwrap_or(0).max(0);
    let limit = query.limit.unwrap_or(500).min(5000);
    let events = state.db.events_since(since, Some(limit)).await?;
    Ok(Json(events))
}

pub async fn list_approvals(
    State(state): State<AppState>,
    Query(query): Query<ApprovalsQuery>,
) -> Result<Json<Vec<ApprovalRequest>>, ApiError> {
    Ok(Json(state.approval_gate.list(query.status).await?))
}

pub async fn decide_approval(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DecideApprovalRequest>,
) -> Result<Json<DecideApprovalResponse>, ApiError> {
    let resp = state.approval_gate.decide(&id, req).await?;
    Ok(Json(resp))
}

pub async fn list_plugins(
    State(state): State<AppState>,
) -> Result<Json<Vec<PluginSummary>>, ApiError> {
    Ok(Json(state.plugin_manager.list_plugins().await))
}

pub async fn reload_plugin(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PluginSummary>, ApiError> {
    let summary = state
        .plugin_manager
        .load_or_reload_plugin(&id, false)
        .await?;
    Ok(Json(summary))
}

pub async fn approve_plugin(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PluginSummary>, ApiError> {
    let summary = state.plugin_manager.approve_plugin(&id).await?;
    Ok(Json(summary))
}

pub async fn list_plugin_logs(
    State(state): State<AppState>,
    Query(query): Query<PluginLogsQuery>,
) -> Result<Json<Vec<PluginLogEntry>>, ApiError> {
    Ok(Json(
        state.plugin_manager.list_logs(query.plugin_id.as_deref()),
    ))
}

pub async fn list_ui_panels(State(state): State<AppState>) -> Result<Json<Vec<UiPanel>>, ApiError> {
    Ok(Json(state.plugin_manager.list_panels().await))
}

pub async fn dispatch_ui_action(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut req): Json<UiActionRequest>,
) -> Result<Json<UiActionResponse>, ApiError> {
    if req.panel_id.trim().is_empty() {
        req.panel_id = id.clone();
    }
    let resp = state.plugin_manager.dispatch_panel_action(&id, req).await?;
    Ok(Json(resp))
}

pub async fn list_vault_keys(
    State(state): State<AppState>,
) -> Result<Json<Vec<VaultKeyEntry>>, ApiError> {
    Ok(Json(state.vault.list_keys()?))
}

pub async fn set_vault_key(
    State(state): State<AppState>,
    Json(req): Json<SetVaultKeyRequest>,
) -> Result<Json<VaultKeyEntry>, ApiError> {
    if req.secret_value.is_empty() {
        return Err(ApiError::bad_request("secret_value cannot be empty"));
    }
    let is_copilot_token = matches!(req.key_name.trim(), "github_copilot_token" | "github_token");
    let entry = state.vault.set_secret(req)?;
    // The Copilot SDK client captures the credential when it starts, so a token
    // written after a failed start would otherwise be ignored until the daemon
    // restarts. Dropping the client makes the next request pick the new token up.
    if is_copilot_token {
        state.external_agents.shutdown().await;
    }
    Ok(Json(entry))
}

pub async fn delete_vault_key(
    State(state): State<AppState>,
    Path(key_name): Path<String>,
) -> Result<Json<DeleteVaultKeyResponse>, ApiError> {
    let deleted = state.vault.delete_secret(&key_name)?;
    Ok(Json(DeleteVaultKeyResponse { key_name, deleted }))
}

pub async fn list_mcp_servers(
    State(state): State<AppState>,
) -> Result<Json<Vec<McpServerSummary>>, ApiError> {
    Ok(Json(state.mcp_manager.list_servers().await))
}

pub async fn upsert_mcp_server(
    State(state): State<AppState>,
    Json(config): Json<McpServerConfig>,
) -> Result<Json<McpServerSummary>, ApiError> {
    if config.id.trim().is_empty() {
        return Err(ApiError::bad_request("MCP server id cannot be empty"));
    }
    Ok(Json(state.mcp_manager.add_or_update_server(config).await))
}

pub async fn get_telemetry(
    State(state): State<AppState>,
) -> Result<Json<TelemetrySummary>, ApiError> {
    let totals = state.db.get_usage_totals().await?;
    let by_provider = state.db.get_usage_totals_by_provider().await?;
    let today_requests = state.db.get_today_request_counts().await?;
    let providers = build_provider_usage_summaries(&state.db, by_provider, today_requests).await?;
    // Quota is a separate axis from token spend: telemetry reports the newest observation
    // in the database (telemetry is global, not per-bot) and never folds it into USD.
    let quota = state
        .db
        .latest_quota_observation_any()
        .await?
        .map(|obs| QuotaSummary {
            remaining_percentage: obs.remaining_percentage,
            used: obs.used,
            size: obs.size,
            reset_at: obs.reset_at,
            is_unlimited: obs.is_unlimited,
            source: obs.source,
        });
    let active_plugins = state.plugin_manager.active_plugin_count().await;
    Ok(Json(TelemetrySummary {
        total_prompt_tokens: totals.total_prompt_tokens,
        total_completion_tokens: totals.total_completion_tokens,
        total_cached_tokens: totals.total_cached_tokens,
        estimated_cost_usd: totals.estimated_cost_usd,
        cost_unknown_records: totals.cost_unknown_records,
        estimated_usage_records: totals.estimated_records,
        quota,
        providers,
        active_bots: state.agent_loop.active_turn_count(),
        active_plugins,
    }))
}

/// Canonical display order for quota windows in provider summaries.
/// Windows not listed here (model-group labels) sort after these, alphabetically.
const QUOTA_WINDOW_PRIORITY: &[&str] = &[
    "plan",
    "5h",
    "weekly",
    "monthly",
    "credits",
    "session_credits",
    "free",
    "wallet",
    "requests",
    "quota",
];

#[derive(Default)]
struct ProviderUsageAcc {
    totals: Option<UsageTotals>,
    today_requests: Option<u64>,
    /// window label -> (summary, observed_at of the winning observation)
    windows: std::collections::HashMap<String, (QuotaWindowSummary, String)>,
    wallet_usd: Option<f64>,
}

fn quota_window_rank(label: &str) -> usize {
    QUOTA_WINDOW_PRIORITY
        .iter()
        .position(|known| *known == label)
        .unwrap_or(usize::MAX)
}

/// Merges per-provider usage totals, today counts and latest quota windows
/// into one summary per rail.
///
/// Stored provider values are translated through `rail_id_for_provider`; a
/// value with no rail mapping keeps its raw name as the rail id so its rows
/// stay visible instead of being dropped. Quota rows are read under both
/// stored spellings (Debug kind name and rail id). Windows sort by
/// `QUOTA_WINDOW_PRIORITY`, then alphabetically. `estimated_cost_usd` is
/// `None` when any row had no verified price (never a fabricated $0) or
/// when the rail has no usage rows at all.
async fn build_provider_usage_summaries(
    db: &Db,
    by_provider: Vec<(String, UsageTotals)>,
    today: Vec<(String, u64)>,
) -> Result<Vec<ProviderUsageSummary>, ApiError> {
    fn rail_key(provider: &str) -> String {
        rail_id_for_provider(provider)
            .map(str::to_string)
            .unwrap_or_else(|| provider.to_string())
    }
    let mut acc: std::collections::HashMap<String, ProviderUsageAcc> =
        std::collections::HashMap::new();
    let mut raw_keys: Vec<String> = by_provider
        .iter()
        .map(|(provider, _)| provider.clone())
        .chain(today.iter().map(|(provider, _)| provider.clone()))
        .collect();
    for (provider, totals) in by_provider {
        let entry = acc.entry(rail_key(&provider)).or_default();
        match &mut entry.totals {
            Some(cur) => {
                cur.total_prompt_tokens += totals.total_prompt_tokens;
                cur.total_completion_tokens += totals.total_completion_tokens;
                cur.total_cached_tokens += totals.total_cached_tokens;
                cur.total_cache_creation_tokens += totals.total_cache_creation_tokens;
                cur.estimated_cost_usd += totals.estimated_cost_usd;
                cur.records += totals.records;
                cur.cost_unknown_records += totals.cost_unknown_records;
                cur.estimated_records += totals.estimated_records;
            }
            None => entry.totals = Some(totals),
        }
    }
    for (provider, count) in today {
        let entry = acc.entry(rail_key(&provider)).or_default();
        entry.today_requests = Some(entry.today_requests.unwrap_or(0) + count);
    }
    raw_keys.extend(
        [
            "token_harbor",
            "TokenHarbor",
            "acp_opencode",
            "AcpExternal",
            "acp_antigravity",
            "copilot_sdk",
            "CopilotSdk",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    raw_keys.sort();
    raw_keys.dedup();
    for key in &raw_keys {
        let observations = db.latest_quota_observations_for_provider(key).await?;
        if observations.is_empty() {
            continue;
        }
        let entry = acc.entry(rail_key(key)).or_default();
        if entry.wallet_usd.is_none() {
            // Wallet balance comes from the wallet-window observation;
            // any other spelling that carried one is only a fallback.
            entry.wallet_usd = observations
                .iter()
                .find(|o| o.window_label == "wallet")
                .and_then(|o| o.wallet_usd)
                .or_else(|| observations.iter().find_map(|o| o.wallet_usd));
        }
        for obs in observations {
            let summary = QuotaWindowSummary {
                label: obs.window_label.clone(),
                remaining_percentage: obs.remaining_percentage,
                used: obs.used,
                size: obs.size,
                reset_at: obs.reset_at,
                is_unlimited: obs.is_unlimited,
            };
            match entry.windows.get(&obs.window_label) {
                Some((_, seen_at)) if *seen_at >= obs.observed_at => {}
                _ => {
                    entry
                        .windows
                        .insert(obs.window_label.clone(), (summary, obs.observed_at.clone()));
                }
            }
        }
    }
    let mut providers: Vec<ProviderUsageSummary> = acc
        .into_iter()
        .map(|(rail_id, entry)| {
            let ProviderUsageAcc {
                totals,
                today_requests,
                windows,
                wallet_usd,
            } = entry;
            let observed_at = windows
                .values()
                .map(|(_, ts)| ts.clone())
                .filter(|ts| !ts.trim().is_empty())
                .max();
            let mut windows: Vec<QuotaWindowSummary> =
                windows.into_values().map(|(w, _)| w).collect();
            windows.sort_by(|a, b| {
                quota_window_rank(&a.label)
                    .cmp(&quota_window_rank(&b.label))
                    .then_with(|| a.label.cmp(&b.label))
            });
            let totals = totals.unwrap_or_default();
            ProviderUsageSummary {
                rail_id,
                windows,
                total_prompt_tokens: totals.total_prompt_tokens,
                total_completion_tokens: totals.total_completion_tokens,
                total_cached_tokens: totals.total_cached_tokens,
                estimated_cost_usd: if totals.cost_unknown_records > 0 || totals.records == 0 {
                    None
                } else {
                    Some(totals.estimated_cost_usd)
                },
                wallet_usd,
                today_requests,
                estimated: totals.estimated_records > 0,
                observed_at,
            }
        })
        .collect();
    providers.sort_by(|a, b| a.rail_id.cmp(&b.rail_id));
    Ok(providers)
}

/// Request body for `POST /api/telemetry/refresh`. Both fields optional:
/// an empty body refreshes every rail.
#[derive(Debug, Default, Deserialize)]
pub struct RefreshTelemetryRequest {
    #[serde(default)]
    pub rail_id: Option<String>,
}

/// Probes fresh quota windows (one rail, or all rails when `rail_id` is
/// absent), persists each result as a quota observation, then returns the
/// refreshed telemetry. Without a wired prober this is a plain telemetry
/// read, so the endpoint never 404s for embedders that skip probes.
pub async fn refresh_telemetry(
    State(state): State<AppState>,
    body: Option<Json<RefreshTelemetryRequest>>,
) -> Result<Json<TelemetrySummary>, ApiError> {
    if let Some(prober) = state.quota_prober.as_ref() {
        let rail_id = body
            .as_ref()
            .and_then(|b| b.0.rail_id.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let results = match rail_id {
            Some(rail) => prober.refresh_rail(rail).await,
            None => prober.refresh_all().await,
        };
        for result in results {
            if let Err(err) = state
                .db
                .record_quota_observation(QuotaObservation {
                    bot_id: String::new(),
                    provider: result.rail_id.clone(),
                    source: "probe".to_string(),
                    window_label: result.window_label.clone(),
                    wallet_usd: result.wallet_usd,
                    remaining_percentage: result.remaining_pct,
                    used: result.used,
                    size: result.size,
                    reset_at: result.reset_at.clone(),
                    is_unlimited: result.unlimited,
                    raw_json: result.raw_json.clone(),
                    observed_at: String::new(),
                })
                .await
            {
                tracing::warn!(
                    rail = %result.rail_id,
                    window = %result.window_label,
                    error = %err,
                    "failed to record refreshed quota observation"
                );
            }
        }
    }
    get_telemetry(State(state)).await
}
/// `422 Unprocessable Entity` for provider configuration failures that the user
/// can fix (missing CLI, absent binary, unusable provider setup).
///
/// These used to be reported as `502 Bad Gateway`, which has two problems: it
/// reads as "the daemon is broken" when the real cause is a local setup gap, and
/// Cloudflare (and other proxies) replace a 5xx body with their own HTML error
/// page, so the structured `{ "error": ... }` message never reaches the UI.
fn provider_setup_error(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, message)
}

pub async fn list_providers(
    State(state): State<AppState>,
) -> Result<Json<Vec<ProviderCatalogEntry>>, ApiError> {
    Ok(Json(build_provider_catalog(&state.vault).await))
}

/// Install the CLI dependency a provider needs, then report the new state.
///
/// The request only names a rail; the command itself comes from the
/// `provider::install` whitelist, so this endpoint cannot be used to run
/// arbitrary programs.
pub async fn install_provider(
    Json(req): Json<ProviderInstallRequest>,
) -> Result<Json<ProviderInstallResponse>, ApiError> {
    let Some(spec) = kumo_provider::install::install_spec(req.rail_id.trim()) else {
        return Err(ApiError::bad_request(format!(
            "'{}' has no CLI dependency to install",
            req.rail_id
        )));
    };
    let response = kumo_provider::install::install_cli(&spec, req.action).await;
    if response.ok {
        // A fresh install or update changes the probed CLI version and sign-in
        // state, so the cached catalog answers must not outlive it.
        kumo_provider::auth_probe::clear_probe_cache();
    }
    Ok(Json(response))
}

/// Start, poll, submit, or cancel a whitelisted provider login session.
pub async fn provider_login(
    State(state): State<AppState>,
    Json(req): Json<ProviderLoginRequest>,
) -> Result<Json<ProviderLoginResponse>, ApiError> {
    if !kumo_provider::login_rail_allowed(req.rail_id.trim()) {
        return Err(ApiError::bad_request(format!(
            "'{}' does not support daemon-managed login",
            req.rail_id
        )));
    }
    let rail_id = req.rail_id.trim().to_string();
    let resp = state.provider_login.handle(req).await;
    // A completed Copilot sign-in may have just written a Vault token (or
    // confirmed an env/gh credential). The SDK client captures its
    // credential at startup, so drop it like set_vault_key does and let the
    // next request restart it with the new sign-in.
    if resp.phase == ProviderLoginPhase::Completed {
        // The sign-in just changed what the CLI probes report; drop the cached
        // answers so the refreshed catalog shows the new setup step at once.
        kumo_provider::auth_probe::clear_probe_cache();
    }
    if rail_id == "copilot_sdk" && resp.phase == ProviderLoginPhase::Completed {
        state.external_agents.shutdown().await;
    }
    Ok(Json(resp))
}

pub async fn list_provider_models(
    State(state): State<AppState>,
    Query(query): Query<ProviderModelsQuery>,
) -> Result<Json<Vec<ProviderModelInfo>>, ApiError> {
    match query.provider {
        ProviderKind::TokenHarbor | ProviderKind::OpenAiCompat => {
            let candidates = vault_candidates_for_provider(query.provider, query.bot_id.as_deref());
            let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            let base_url = resolve_models_base_url(query.provider, query.base_url.as_deref());
            let is_local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
            let key = match find_first_secret(&state.vault, &candidate_refs)? {
                Some(k) => k,
                None if is_local => String::new(),
                None => {
                    let expected = if query.provider == ProviderKind::TokenHarbor {
                        "tokenharbor_api_key"
                    } else {
                        "openai_api_key"
                    };
                    return Err(ApiError::bad_request(format!(
                        "missing Vault key '{expected}' for {:?}",
                        query.provider
                    )));
                }
            };
            let models = fetch_openai_models(&base_url, &key)
                .await
                .map_err(|e| provider_setup_error(e.to_string()))?;
            Ok(Json(models))
        }
        ProviderKind::AcpExternal => {
            let preset = query.acp_preset.unwrap_or(AcpPreset::OpenCode);
            if let Some(model_id) = query.model.as_deref().map(str::trim).filter(|s| {
                !s.is_empty()
                    && !s.eq_ignore_ascii_case("auto")
                    && !s.eq_ignore_ascii_case("default")
            }) {
                let info = state
                    .external_agents
                    .probe_acp_model_efforts(preset, None, model_id)
                    .await
                    .map_err(|e| provider_setup_error(e.to_string()))?;
                return Ok(Json(vec![info]));
            }
            let models = state
                .external_agents
                .list_acp_models(preset, None)
                .await
                .map_err(|e| provider_setup_error(e.to_string()))?;
            Ok(Json(models))
        }
        ProviderKind::CopilotSdk => {
            // Auth/permission failures here are the user's to fix (missing or
            // rejected token), not a daemon fault: keep them out of 5xx so a
            // proxy cannot swallow the message and replace it with HTML.
            let models = state
                .external_agents
                .list_copilot_models()
                .await
                .map_err(|e| provider_setup_error(e.to_string()))?;
            Ok(Json(models))
        }
        ProviderKind::Anthropic => {
            let candidates = vault_candidates_for_provider(query.provider, query.bot_id.as_deref());
            let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            let key = find_first_secret(&state.vault, &candidate_refs)?.ok_or_else(|| {
                ApiError::bad_request("missing Vault key 'anthropic_api_key' for Anthropic")
            })?;
            let base_url = resolve_models_base_url(query.provider, query.base_url.as_deref());
            let models = fetch_anthropic_models(&base_url, &key)
                .await
                .map_err(|e| provider_setup_error(e.to_string()))?;
            Ok(Json(models))
        }
    }
}

pub async fn test_provider(
    State(state): State<AppState>,
    Json(req): Json<ProviderTestRequest>,
) -> Result<Json<ProviderTestResponse>, ApiError> {
    let started = Instant::now();
    match req.provider {
        ProviderKind::TokenHarbor | ProviderKind::OpenAiCompat => {
            let candidates = vault_candidates_for_provider(req.provider, req.bot_id.as_deref());
            let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            let base_url = resolve_models_base_url(req.provider, req.base_url.as_deref());
            let is_local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
            let key = match find_first_secret(&state.vault, &candidate_refs)? {
                Some(k) => k,
                None if is_local => String::new(),
                None => {
                    let expected = if req.provider == ProviderKind::TokenHarbor {
                        "tokenharbor_api_key"
                    } else {
                        "openai_api_key"
                    };
                    return Ok(Json(ProviderTestResponse {
                        ok: false,
                        latency_ms: started.elapsed().as_millis() as u64,
                        models_count: None,
                        detail: None,
                        error: Some(format!("Missing Vault key '{expected}'")),
                    }));
                }
            };
            match fetch_openai_models(&base_url, &key).await {
                Ok(models) => Ok(Json(ProviderTestResponse {
                    ok: true,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: Some(models.len() as u32),
                    detail: Some(format!("Connected to {base_url}")),
                    error: None,
                })),
                Err(err) => Ok(Json(ProviderTestResponse {
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: None,
                    detail: Some(base_url),
                    error: Some(err.to_string()),
                })),
            }
        }
        ProviderKind::Anthropic => {
            let candidates = vault_candidates_for_provider(req.provider, req.bot_id.as_deref());
            let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            let base_url = resolve_models_base_url(req.provider, req.base_url.as_deref());
            let key = match find_first_secret(&state.vault, &candidate_refs)? {
                Some(key) => key,
                None => {
                    return Ok(Json(ProviderTestResponse {
                        ok: false,
                        latency_ms: started.elapsed().as_millis() as u64,
                        models_count: None,
                        detail: Some(base_url.clone()),
                        error: Some("Missing Vault key 'anthropic_api_key'".to_string()),
                    }))
                }
            };
            match fetch_anthropic_models(&base_url, &key).await {
                Ok(models) => Ok(Json(ProviderTestResponse {
                    ok: true,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: Some(models.len() as u32),
                    detail: Some(format!("Connected to {base_url}")),
                    error: None,
                })),
                Err(err) => Ok(Json(ProviderTestResponse {
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: None,
                    detail: Some(base_url),
                    error: Some(err.to_string()),
                })),
            }
        }
        ProviderKind::AcpExternal => {
            let preset = req
                .acp_preset
                .or_else(|| req.provider_config.as_ref().and_then(|c| c.acp_preset))
                .unwrap_or(AcpPreset::OpenCode);
            let resp = state
                .external_agents
                .test_acp(preset, req.provider_config.as_ref())
                .await;
            Ok(Json(resp))
        }
        ProviderKind::CopilotSdk => {
            let resp = state.external_agents.test_copilot().await;
            Ok(Json(resp))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Arc;

    use kumo_proto::{ApprovalDecision, BotRole, McpServerStatus, MessageRole};
    use tokio::sync::broadcast;
    use uuid::Uuid;

    use kumo_agent::{AgentConfig, AgentLoop};
    use kumo_bots::BotManager;
    use kumo_external::ExternalAgentManager;
    use kumo_hooks::PluginManager;
    use kumo_mcp::McpManager;
    use kumo_memory::{MemoryConfig, MemoryEngine};
    use kumo_provider::{MockProvider, MockTurn, ProviderLoginManager};
    use kumo_security::{ApprovalGate, Vault};
    use kumo_store::{Db, NewMemory, NewMessage};

    use super::super::ServerLimits;

    // Direct handler tests: the extractor wrappers (State/Path/Query/Json)
    // are constructed the same way Axum constructs them during routing, and
    // the state setup mirrors the router-level harness in server::tests.
    struct TestState {
        state: AppState,
        temp_dir: PathBuf,
    }

    impl Drop for TestState {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.temp_dir);
        }
    }

    async fn setup_state() -> TestState {
        let temp_dir =
            std::env::temp_dir().join(format!("kumo_handlers_test_{}", Uuid::new_v4().simple()));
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
            server_limits: ServerLimits::default(),
        };
        TestState { state, temp_dir }
    }

    fn test_create_bot_request(name: &str) -> CreateBotRequest {
        CreateBotRequest {
            name: name.into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-v1".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "test bot".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(2),
            appearance: None,
        }
    }

    #[tokio::test]
    async fn api_not_found_is_404_json_error() {
        let resp = api_not_found().await.into_response();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"], "API endpoint not found");
    }

    #[tokio::test]
    async fn fresh_state_health_telemetry_and_events_clamping() {
        let h = setup_state().await;

        let Json(health) = get_health(State(h.state.clone())).await.unwrap();
        assert_eq!(health["status"], "ok");
        assert!(!health["version"].as_str().unwrap().is_empty());
        assert!(health["uptime_secs"].is_number());
        assert_eq!(health["active_bots"], 0);
        assert_eq!(health["active_plugins"], 0);
        assert_eq!(health["active_turns"], 0);
        assert_eq!(health["queued_turns"], 0);
        assert_eq!(health["journal_running_turns"], 0);
        assert!(health["active_turn_semantics"]
            .as_str()
            .unwrap()
            .contains("cancellation token"));

        let Json(telemetry) = get_telemetry(State(h.state.clone())).await.unwrap();
        assert_eq!(telemetry.total_prompt_tokens, 0);
        assert_eq!(telemetry.total_completion_tokens, 0);
        assert_eq!(telemetry.total_cached_tokens, 0);
        assert_eq!(telemetry.estimated_cost_usd, 0.0);
        assert!(telemetry.quota.is_none());
        assert!(telemetry.providers.is_empty());
        assert_eq!(telemetry.active_bots, 0);
        assert_eq!(telemetry.active_plugins, 0);

        let Json(events) = list_events(
            State(h.state.clone()),
            Query(EventsQuery {
                since: Some(-10),
                limit: Some(10_000),
            }),
        )
        .await
        .unwrap();
        // Fresh-state setup emits events (default primary), so instead of
        // assuming an empty journal, assert clamping matches since=0 exactly.
        let Json(events_from_zero) = list_events(
            State(h.state.clone()),
            Query(EventsQuery {
                since: Some(0),
                limit: Some(500),
            }),
        )
        .await
        .unwrap();
        assert_eq!(events.len(), events_from_zero.len());
        assert!(events
            .iter()
            .zip(events_from_zero.iter())
            .all(|(a, b)| a.event_id == b.event_id));
    }

    #[tokio::test]
    async fn telemetry_breaks_down_usage_by_rail_with_windows_wallet_and_today() {
        use kumo_store::{QuotaObservation, UsageRecord};

        let h = setup_state().await;
        let usage = |provider: &str, cost_known: bool, estimated: bool| UsageRecord {
            bot_id: None,
            provider: provider.to_string(),
            model: "m1".to_string(),
            prompt_tokens: 100,
            completion_tokens: 10,
            cached_tokens: 0,
            cache_creation_tokens: 0,
            estimated_cost_usd: if cost_known { 0.5 } else { 0.0 },
            cost_known,
            usage_estimated: estimated,
            meter_source: "api_priced".to_string(),
        };
        h.state
            .db
            .record_usage(usage("CopilotSdk", true, false))
            .await
            .unwrap();
        h.state
            .db
            .record_usage(usage("TokenHarbor", false, true))
            .await
            .unwrap();
        let obs = |provider: &str,
                   window: &str,
                   remaining: Option<f64>,
                   wallet: Option<f64>,
                   at: &str| QuotaObservation {
            bot_id: String::new(),
            provider: provider.to_string(),
            source: "probe".to_string(),
            window_label: window.to_string(),
            wallet_usd: wallet,
            remaining_percentage: remaining,
            used: None,
            size: None,
            reset_at: None,
            is_unlimited: false,
            raw_json: "{}".to_string(),
            observed_at: at.to_string(),
        };
        h.state
            .db
            .record_quota_observation(obs(
                "TokenHarbor",
                "wallet",
                None,
                Some(12.34),
                "2026-12-09T00:00:00Z",
            ))
            .await
            .unwrap();
        h.state
            .db
            .record_quota_observation(obs(
                "token_harbor",
                "plan",
                Some(62.5),
                None,
                "2026-12-09T01:00:00Z",
            ))
            .await
            .unwrap();

        let Json(telemetry) = get_telemetry(State(h.state.clone())).await.unwrap();
        let by_rail = |rail: &str| {
            telemetry
                .providers
                .iter()
                .find(|p| p.rail_id == rail)
                .unwrap_or_else(|| panic!("missing rail {rail} in {:?}", telemetry.providers))
        };
        let tokenharbor = by_rail("token_harbor");
        assert_eq!(tokenharbor.wallet_usd, Some(12.34));
        assert_eq!(tokenharbor.estimated_cost_usd, None);
        assert!(tokenharbor.estimated);
        assert_eq!(tokenharbor.total_prompt_tokens, 100);
        let labels: Vec<&str> = tokenharbor
            .windows
            .iter()
            .map(|w| w.label.as_str())
            .collect();
        assert_eq!(labels, vec!["plan", "wallet"]);
        assert_eq!(
            tokenharbor.observed_at.as_deref(),
            Some("2026-12-09T01:00:00Z")
        );

        let copilot = by_rail("copilot_sdk");
        assert_eq!(copilot.estimated_cost_usd, Some(0.5));
        assert!(!copilot.estimated);
        assert_eq!(copilot.today_requests, Some(1));
        assert!(copilot.windows.is_empty());
    }
    #[tokio::test]
    async fn create_bot_rejects_blank_name_with_400() {
        let h = setup_state().await;
        let err =
            match create_bot(State(h.state.clone()), Json(test_create_bot_request("   "))).await {
                Ok(_) => panic!("blank bot name must be rejected"),
                Err(err) => err,
            };
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(
            err.message.contains("bot name cannot be empty"),
            "unexpected message: {}",
            err.message
        );
    }

    #[tokio::test]
    async fn create_bot_roundtrips_list_update_primary_and_unknown_update_404() {
        let h = setup_state().await;

        let (status, Json(created)) = create_bot(
            State(h.state.clone()),
            Json(test_create_bot_request("Handler Bot")),
        )
        .await
        .unwrap();
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created.name, "Handler Bot");
        assert_eq!(created.provider, ProviderKind::OpenAiCompat);
        assert_eq!(created.model, "test-v1");
        assert!(!created.is_primary);

        let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
        assert_eq!(bots.len(), 2, "default primary plus the new worker");
        assert!(bots.iter().any(|bot| bot.id == created.id));

        let Json(updated) = update_bot(
            State(h.state.clone()),
            Path(created.id.clone()),
            Json(UpdateBotRequest {
                name: Some("Renamed Bot".into()),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.name, "Renamed Bot");

        let Json(primary) = set_primary_bot(State(h.state.clone()), Path(created.id.clone()))
            .await
            .unwrap();
        assert!(primary.is_primary);

        let err = match update_bot(
            State(h.state.clone()),
            Path("missing-bot".into()),
            Json(UpdateBotRequest {
                name: Some("Nobody".into()),
                ..Default::default()
            }),
        )
        .await
        {
            Ok(_) => panic!("updating a missing bot must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert!(err.message.contains("missing-bot"), "{}", err.message);
    }

    #[tokio::test]
    async fn bot_chat_unknown_bot_404_and_known_bot_roundtrip() {
        let h = setup_state().await;

        let err = match list_messages(
            State(h.state.clone()),
            Path("missing-bot".into()),
            Query(ListMessagesQuery::default()),
        )
        .await
        {
            Ok(_) => panic!("messages of a missing bot must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert!(err.message.contains("missing-bot"), "{}", err.message);

        let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
        let bot_id = bots
            .iter()
            .find(|bot| bot.is_primary)
            .expect("default primary bot")
            .id
            .clone();

        let Json(messages) = list_messages(
            State(h.state.clone()),
            Path(bot_id.clone()),
            Query(ListMessagesQuery::default()),
        )
        .await
        .unwrap();
        assert!(messages.is_empty());

        let Json(cancelled) = cancel_bot(State(h.state.clone()), Path(bot_id.clone()))
            .await
            .unwrap();
        assert_eq!(cancelled.bot_id, bot_id);
        assert!(
            !cancelled.cancelled,
            "no turn is running for a fresh bot chat"
        );
    }

    #[tokio::test]
    async fn unknown_bot_handlers_return_404() {
        let h = setup_state().await;

        let err = match list_messages(
            State(h.state.clone()),
            Path("missing-bot".into()),
            Query(ListMessagesQuery::default()),
        )
        .await
        {
            Ok(_) => panic!("messages of a missing bot must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert!(err.message.contains("missing-bot"), "{}", err.message);

        let err = match cancel_bot(State(h.state.clone()), Path("missing-bot".into())).await {
            Ok(_) => panic!("cancelling a missing bot must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert!(err.message.contains("missing-bot"), "{}", err.message);

        let err = match clear_bot(State(h.state.clone()), Path("missing-bot".into())).await {
            Ok(_) => panic!("clearing a missing bot must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert!(err.message.contains("missing-bot"), "{}", err.message);
    }

    #[tokio::test]
    async fn bot_chat_clear_flushes_archives_resets_and_memory_pin_roundtrip() {
        let h = setup_state().await;

        let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
        let bot_id = bots
            .iter()
            .find(|bot| bot.is_primary)
            .expect("default primary bot")
            .id
            .clone();

        let first = h
            .state
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: bot_id.clone(),
                role: MessageRole::User,
                content_text: "Remember that production port is 8787".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 10,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
        h.state
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: bot_id.clone(),
                role: MessageRole::User,
                content_text: "side note Remember the deploy host is alpha".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 10,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        // Seed compaction state so clear must demonstrably reset it.
        h.state
            .db
            .update_bot_compaction(&bot_id, Some("# Chat Summary\nold"), Some(&first.id))
            .await
            .unwrap();

        let Json(cleared) = clear_bot(State(h.state.clone()), Path(bot_id.clone()))
            .await
            .unwrap();
        assert_eq!(cleared.bot_id, bot_id);
        assert!(cleared.archived_messages >= 1, "{cleared:?}");
        assert!(cleared.flushed_memories >= 1, "{cleared:?}");

        let Json(after_clear) = list_messages(
            State(h.state.clone()),
            Path(bot_id.clone()),
            Query(ListMessagesQuery::default()),
        )
        .await
        .unwrap();
        assert!(
            after_clear.is_empty(),
            "archived messages leave the full list"
        );

        let state = h
            .state
            .db
            .get_bot_compaction_state(&bot_id)
            .await
            .unwrap()
            .expect("bot compaction state row");
        assert_eq!(state.summary_markdown, None);
        assert_eq!(state.compacted_up_to_message_id, None);

        let mems = h.state.db.list_memories(&bot_id, None, 10).await.unwrap();
        // The seeded compaction cutoff hides the first message from the active
        // window, so the flushed fact comes from the still-active second message.
        assert!(
            mems.iter()
                .any(|m| m.scope == "chat_fact" && m.content.contains("alpha")),
            "flushed chat_fact memories missing alpha fact; got: {mems:?}"
        );

        let mem = h
            .state
            .db
            .add_memory(NewMemory {
                id: None,
                bot_id: bot_id.clone(),
                scope: "chat_fact".into(),
                kind: "fact".into(),
                content: "pin me".into(),
            })
            .await
            .unwrap();
        assert!(!mem.pinned);
        let Json(updated) = update_memory_pin(
            State(h.state.clone()),
            Path(mem.id.clone()),
            Json(UpdateMemoryPinRequest { pinned: true }),
        )
        .await
        .unwrap();
        assert!(updated.pinned);

        let Json(mems) = list_bot_memories(State(h.state.clone()), Path(bot_id.clone()))
            .await
            .unwrap();
        assert!(mems.iter().any(|m| m.id == mem.id && m.pinned));

        let err = match update_memory_pin(
            State(h.state.clone()),
            Path("missing-memory".into()),
            Json(UpdateMemoryPinRequest { pinned: true }),
        )
        .await
        {
            Ok(_) => panic!("pinning a missing memory must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        let err = match list_bot_memories(State(h.state.clone()), Path("missing-bot".into())).await
        {
            Ok(_) => panic!("memories of a missing bot must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        let Json(deleted) = delete_archived_messages(State(h.state.clone()), Path(bot_id.clone()))
            .await
            .unwrap();
        assert!(deleted.deleted >= 1, "{deleted:?}");

        // Paged messages: latest page, then the page before its first row.
        for i in 0..3 {
            h.state
                .db
                .append_message(NewMessage {
                    id: None,
                    bot_id: bot_id.clone(),
                    role: MessageRole::User,
                    content_text: format!("page message {i}"),
                    tool_calls: vec![],
                    tool_call_id: None,
                    token_count: 5,
                    raw_artifact_path: None,
                })
                .await
                .unwrap();
        }
        let Json(page) = list_messages(
            State(h.state.clone()),
            Path(bot_id.clone()),
            Query(ListMessagesQuery {
                limit: Some(2),
                before: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(page.len(), 2);
        let Json(older) = list_messages(
            State(h.state.clone()),
            Path(bot_id.clone()),
            Query(ListMessagesQuery {
                limit: Some(2),
                before: Some(page[0].id.clone()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(older.len(), 1);
        assert!(older[0].content_text.contains("page message 0"));
    }

    #[tokio::test]
    async fn upload_then_send_binds_attachment_and_writes_file() {
        let h = setup_state().await;
        let bot_id = h.state.db.list_bots().await.unwrap()[0].id.clone();

        let mut headers = HeaderMap::new();
        headers.insert("x-upload-filename", "rapor.pdf".parse().unwrap());
        let uploaded = upload_attachment(
            State(h.state.clone()),
            headers,
            Body::from("PDF-BYTES"),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(uploaded.filename, "rapor.pdf");
        assert_eq!(uploaded.size_bytes, 9);
        assert!(uploaded.message_id.is_none());
        let abs = h.temp_dir.join(&uploaded.rel_path);
        assert_eq!(std::fs::read(&abs).unwrap(), b"PDF-BYTES");

        // File-only send (empty text) binds the upload to the user message.
        let ack = send_message(
            State(h.state.clone()),
            Path(bot_id.clone()),
            Json(SendMessageRequest {
                content: String::new(),
                attachment_ids: vec![uploaded.id.clone()],
            }),
        )
        .await
        .unwrap()
        .0;
        let msgs = h.state.db.list_active_messages(&bot_id).await.unwrap();
        let user = msgs.iter().find(|m| m.id == ack.user_message_id).expect("user msg");
        assert_eq!(user.attachments.len(), 1);
        assert_eq!(
            user.attachments[0].message_id.as_deref(),
            Some(ack.user_message_id.as_str())
        );

        // The model context carries the manifest with the workspace path.
        let ctx = h.state.memory.build_context(&bot_id, "", &[]).await.unwrap();
        let joined = ctx
            .messages
            .iter()
            .map(|m| m.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains(&uploaded.rel_path), "manifest missing: {joined}");

        // Traversal in the supplied name collapses to the base name.
        let mut headers = HeaderMap::new();
        headers.insert("x-upload-filename", "..%2F..%2Fevil.txt".parse().unwrap());
        let up2 = upload_attachment(State(h.state.clone()), headers, Body::from("x"))
            .await
            .unwrap()
            .0;
        assert_eq!(up2.filename, "evil.txt");
        assert!(h.temp_dir.join(&up2.rel_path).exists());

        // Orphan sweep removes only the still-unbound upload.
        assert_eq!(cleanup_unbound_uploads(&h.state).await, 1);
        assert!(!h.temp_dir.join(&up2.rel_path).exists());
        assert!(abs.exists());
    }

    #[tokio::test]
    async fn send_message_rejects_empty_content_with_400() {
        let h = setup_state().await;
        let err = match send_message(
            State(h.state.clone()),
            Path("any-bot".into()),
            Json(SendMessageRequest {
                content: "   ".into(),
                attachment_ids: Vec::new(),
            }),
        )
        .await
        {
            Ok(_) => panic!("empty message content must be rejected"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(
            err.message.contains("message content cannot be empty without attachments"),
            "{}",
            err.message
        );
    }

    #[tokio::test]
    async fn vault_key_empty_secret_400_and_set_list_delete_roundtrip() {
        let h = setup_state().await;

        let err = match set_vault_key(
            State(h.state.clone()),
            Json(SetVaultKeyRequest {
                key_name: "handler_test_key".into(),
                secret_value: String::new(),
                provider_hint: None,
            }),
        )
        .await
        {
            Ok(_) => panic!("empty secret_value must be rejected"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(
            err.message.contains("secret_value cannot be empty"),
            "{}",
            err.message
        );

        let Json(entry) = set_vault_key(
            State(h.state.clone()),
            Json(SetVaultKeyRequest {
                key_name: "handler_test_key".into(),
                secret_value: "super-secret-value".into(),
                provider_hint: Some("handler-test".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(entry.key_name, "handler_test_key");
        assert_eq!(entry.provider_hint.as_deref(), Some("handler-test"));
        assert_ne!(entry.masked_preview, "super-secret-value");
        assert!(!entry.masked_preview.contains("super-secret-value"));

        let Json(keys) = list_vault_keys(State(h.state.clone())).await.unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].key_name, "handler_test_key");

        let Json(deleted) =
            delete_vault_key(State(h.state.clone()), Path("handler_test_key".into()))
                .await
                .unwrap();
        assert_eq!(deleted.key_name, "handler_test_key");
        assert!(deleted.deleted);

        let Json(deleted_again) =
            delete_vault_key(State(h.state.clone()), Path("handler_test_key".into()))
                .await
                .unwrap();
        assert!(!deleted_again.deleted);

        let Json(keys) = list_vault_keys(State(h.state.clone())).await.unwrap();
        assert!(keys.is_empty());
    }

    #[tokio::test]
    async fn mcp_upsert_empty_id_400_and_disabled_server_registers() {
        let h = setup_state().await;

        let err = match upsert_mcp_server(
            State(h.state.clone()),
            Json(McpServerConfig {
                id: "   ".into(),
                name: "Blank".into(),
                command: "unused".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
                enabled: false,
            }),
        )
        .await
        {
            Ok(_) => panic!("blank MCP server id must be rejected"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(
            err.message.contains("MCP server id cannot be empty"),
            "{}",
            err.message
        );

        let Json(summary) = upsert_mcp_server(
            State(h.state.clone()),
            Json(McpServerConfig {
                id: "handler-test-mcp".into(),
                name: "Handler Test MCP".into(),
                command: "unused-disabled-command".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
                enabled: false,
            }),
        )
        .await
        .unwrap();
        assert_eq!(summary.id, "handler-test-mcp");
        assert_eq!(summary.name, "Handler Test MCP");
        assert_eq!(summary.status, McpServerStatus::Disconnected);
        assert!(summary.tools.is_empty());

        let Json(servers) = list_mcp_servers(State(h.state.clone())).await.unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].id, "handler-test-mcp");
    }

    #[tokio::test]
    async fn decide_approval_unknown_id_is_404() {
        let h = setup_state().await;
        let err = match decide_approval(
            State(h.state.clone()),
            Path("missing-approval".into()),
            Json(DecideApprovalRequest {
                decision: ApprovalDecision::Approve,
                decided_by: "handler-test".into(),
                reason: None,
            }),
        )
        .await
        {
            Ok(_) => panic!("deciding a missing approval must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert!(!err.message.is_empty());
    }

    #[tokio::test]
    async fn empty_collections_on_fresh_state() {
        let h = setup_state().await;

        let Json(approvals) = list_approvals(
            State(h.state.clone()),
            Query(ApprovalsQuery { status: None }),
        )
        .await
        .unwrap();
        assert!(approvals.is_empty());

        let Json(pending) = list_approvals(
            State(h.state.clone()),
            Query(ApprovalsQuery {
                status: Some(ApprovalStatus::Pending),
            }),
        )
        .await
        .unwrap();
        assert!(pending.is_empty());

        let Json(plugins) = list_plugins(State(h.state.clone())).await.unwrap();
        assert!(plugins.is_empty());

        let Json(panels) = list_ui_panels(State(h.state.clone())).await.unwrap();
        assert!(panels.is_empty());

        let Json(logs) = list_plugin_logs(
            State(h.state.clone()),
            Query(PluginLogsQuery { plugin_id: None }),
        )
        .await
        .unwrap();
        assert!(logs.is_empty());
    }

    #[tokio::test]
    async fn provider_test_missing_tokenharbor_key() {
        let h = setup_state().await;

        let Json(missing) = test_provider(
            State(h.state.clone()),
            Json(ProviderTestRequest {
                provider: ProviderKind::TokenHarbor,
                acp_preset: None,
                base_url: None,
                model: None,
                provider_config: None,
                bot_id: None,
            }),
        )
        .await
        .unwrap();
        assert!(!missing.ok);
        assert!(missing
            .error
            .as_deref()
            .unwrap_or("")
            .contains("tokenharbor_api_key"));
    }

    #[tokio::test]
    async fn provider_install_and_login_reject_unsupported_rails() {
        let h = setup_state().await;

        let err = match install_provider(Json(
            serde_json::from_value(json!({ "rail_id": "token_harbor" })).unwrap(),
        ))
        .await
        {
            Ok(_) => panic!("installing a rail without a CLI must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(
            err.message.contains("has no CLI dependency to install"),
            "{}",
            err.message
        );

        let err = match provider_login(
            State(h.state.clone()),
            Json(serde_json::from_value(json!({ "rail_id": "token_harbor" })).unwrap()),
        )
        .await
        {
            Ok(_) => panic!("login for a non-whitelisted rail must fail"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(
            err.message
                .contains("does not support daemon-managed login"),
            "{}",
            err.message
        );
    }
}
