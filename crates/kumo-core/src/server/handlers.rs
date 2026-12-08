use std::time::Instant;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use kumo_proto::{
    AcpPreset, ApprovalRequest, ApprovalStatus, BotProfile, CreateBotRequest, CreateSessionRequest,
    DecideApprovalRequest, DecideApprovalResponse, EventEnvelope, McpServerConfig,
    McpServerSummary, MessageDto, PluginLogEntry, PluginSummary, ProviderCatalogEntry,
    ProviderInstallRequest, ProviderInstallResponse, ProviderKind, ProviderLoginPhase,
    ProviderLoginRequest, ProviderLoginResponse, ProviderModelInfo, ProviderTestRequest,
    ProviderTestResponse,
    QuotaSummary, SendMessageRequest, SendMessageResponse, SessionSummary, SetVaultKeyRequest,
    TelemetrySummary, UiActionRequest, UiActionResponse, UiPanel, UpdateBotRequest, VaultKeyEntry,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::agent::AgentError;
use crate::bots::BotError;
use crate::hooks::HookError;
use crate::provider::{
    build_provider_catalog, fetch_openai_models, find_first_secret, infer_api_model_efforts,
    resolve_models_base_url, vault_candidates_for_provider,
};
use crate::security::SecurityError;
use crate::store::StoreError;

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
            AgentError::SessionNotFound(_) | AgentError::BotNotFound(_) => {
                Self::not_found(err.to_string())
            }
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
pub struct CancelSessionResponse {
    pub session_id: String,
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

/// Explain what `active_sessions` actually counts, so operators do not read it as
/// "HTTP sessions" or "turns currently executing".
const ACTIVE_TURN_SEMANTICS: &str = "active_sessions/active_turns count turns holding a live \
cancellation token: queued-but-not-yet-executing turns are included. journal_running_turns is the \
durable count of turns whose journal row is still 'running'; queued_turns is the derived \
difference (an upper bound) between the two.";

/// Liveness probe plus turn/plugin telemetry.
///
/// The payload is built as JSON (not `HealthResponse`) because the clarifying
/// counters are additive and `kumo-proto` is a frozen contract. Every field the
/// UI reads (`status`, `version`, `uptime_secs`, `active_sessions`,
/// `active_plugins`) keeps its name and type.
pub async fn get_health(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let active_plugins = state.plugin_manager.active_plugin_count().await;
    let active_turns = state.agent_loop.active_session_count();
    let journal_running_turns = match state.db.unfinished_turns().await {
        Ok(turns) => turns.len() as u32,
        Err(err) => {
            // Health must stay available even if the journal table is unhappy.
            tracing::warn!(error = %err, "health: failed to read turn journal counts");
            0
        }
    };
    let queued_turns = active_turns.saturating_sub(journal_running_turns);

    Ok(Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": state.started_at.elapsed().as_secs(),
        "active_sessions": active_turns,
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

pub async fn list_sessions(
    State(state): State<AppState>,
) -> Result<Json<Vec<SessionSummary>>, ApiError> {
    Ok(Json(state.db.list_sessions(None).await?))
}

pub async fn create_session(
    State(state): State<AppState>,
    Json(req): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<SessionSummary>), ApiError> {
    if state.bot_manager.get_bot(&req.bot_id).await?.is_none() {
        return Err(ApiError::not_found(format!(
            "bot '{}' not found",
            req.bot_id
        )));
    }
    let session = state.db.create_session(req).await?;
    Ok((StatusCode::CREATED, Json(session)))
}

pub async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<MessageDto>>, ApiError> {
    if state.db.get_session(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("session '{id}' not found")));
    }
    Ok(Json(state.db.list_messages(&id).await?))
}

pub async fn send_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SendMessageRequest>,
) -> Result<Json<SendMessageResponse>, ApiError> {
    if req.content.trim().is_empty() {
        return Err(ApiError::bad_request("message content cannot be empty"));
    }
    let ack = state
        .agent_loop
        .start_turn(&id, &req.content, req.bot_id)
        .await?;
    Ok(Json(ack))
}

pub async fn cancel_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CancelSessionResponse>, ApiError> {
    if state.db.get_session(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("session '{id}' not found")));
    }
    let cancelled = state.agent_loop.cancel_session(&id);
    Ok(Json(CancelSessionResponse {
        session_id: id,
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
    let is_copilot_token = matches!(
        req.key_name.trim(),
        "github_copilot_token" | "github_token"
    );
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
    // Quota is a separate axis from token spend: telemetry reports the newest observation
    // in the database (telemetry is global, not per-session) and never folds it into USD.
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
        active_sessions: state.agent_loop.active_session_count(),
        active_plugins,
    }))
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
    let Some(spec) = crate::provider::install::install_spec(req.rail_id.trim()) else {
        return Err(ApiError::bad_request(format!(
            "'{}' has no CLI dependency to install",
            req.rail_id
        )));
    };
    Ok(Json(crate::provider::install::install_cli(&spec, req.action).await))
}

/// Start, poll, submit, or cancel a whitelisted provider login session.
pub async fn provider_login(
    State(state): State<AppState>,
    Json(req): Json<ProviderLoginRequest>,
) -> Result<Json<ProviderLoginResponse>, ApiError> {
    if !crate::provider::login_rail_allowed(req.rail_id.trim()) {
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
            let static_models = [
                ("claude-sonnet-4-20250514", "Claude Sonnet 4"),
                ("claude-opus-4-20250514", "Claude Opus 4"),
                ("claude-3-5-haiku-20241022", "Claude 3.5 Haiku"),
            ];
            let models = static_models
                .into_iter()
                .map(|(id, name)| {
                    let (supported_efforts, default_effort) = infer_api_model_efforts(id);
                    ProviderModelInfo {
                        id: id.into(),
                        display_name: Some(name.into()),
                        is_free: false,
                        context_window: Some(200_000),
                        supported_efforts,
                        default_effort,
                    }
                })
                .collect();
            Ok(Json(models))
        }
        ProviderKind::Mock => Ok(Json(vec![ProviderModelInfo {
            id: "mock-default".into(),
            display_name: Some("Mock Default".into()),
            is_free: true,
            context_window: None,
            supported_efforts: Vec::new(),
            default_effort: None,
        }])),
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
            let has_key = find_first_secret(&state.vault, &candidate_refs)?.is_some();
            Ok(Json(ProviderTestResponse {
                ok: has_key,
                latency_ms: started.elapsed().as_millis() as u64,
                models_count: Some(3),
                detail: Some(if has_key {
                    "Vault key anthropic_api_key found".to_string()
                } else {
                    "Missing anthropic_api_key".to_string()
                }),
                error: if has_key {
                    None
                } else {
                    Some("Missing Vault key 'anthropic_api_key'".to_string())
                },
            }))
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
        ProviderKind::Mock => Ok(Json(ProviderTestResponse {
            ok: true,
            latency_ms: 0,
            models_count: Some(1),
            detail: Some("Mock provider ready".to_string()),
            error: None,
        })),
    }
}
