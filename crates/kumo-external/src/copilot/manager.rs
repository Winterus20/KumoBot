use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use copilot_sdk::session::Session;
use copilot_sdk::{Client, ClientMode, ClientOptions};
use kumo_proto::{BotProfile, ProviderModelInfo, ProviderTestResponse};
use tokio::sync::{Mutex, Notify};
use tracing::{debug, warn};

use kumo_provider::{find_first_secret, resolve_cli_binary};
use kumo_store::QuotaView;
use kumo_security::{ApprovalGate, Vault};

use crate::{ExternalError, ExternalResult};

use super::models::{fetch_copilot_capi_models, with_auto_model};
use super::usage::parse_copilot_quota_snapshots;

pub(super) type ActiveCopilotTurns = Arc<StdMutex<HashMap<String, (Arc<Session>, Arc<Notify>)>>>;

/// Extracts the bot model the runtime must be asked for, or `None` to leave the
/// runtime on its own default (`auto` / `default` are runtime-managed values,
/// not model ids).
pub(super) fn requested_model(bot: &BotProfile) -> Option<String> {
    let model = bot.model.trim();
    if model.is_empty()
        || model.eq_ignore_ascii_case("auto")
        || model.eq_ignore_ascii_case("default")
    {
        None
    } else {
        Some(model.to_string())
    }
}

/// Detects the runtime's "model is not available to this account/session"
/// rejection. The Copilot runtime accepts a model id at `session.create` and
/// only fails once a turn runs, so this is the only signal that a configured
/// model is not entitled for the signed-in account.
pub(super) fn is_model_unavailable(err: &ExternalError) -> bool {
    let text = err.to_string();
    text.contains("is not available") || text.contains("model_not_supported")
}

/// How long a listed model catalogue is reused before the next refresh. The
/// HTTP catalogue is cheap but not free, and a picker open must not cost a
/// round trip (let alone an SDK start) every time.
const MODEL_LIST_TTL: Duration = Duration::from_secs(5 * 60);

/// TTL cache for the Copilot model list. The clock is passed in, so the
/// expiry rule is testable without sleeping.
pub(super) struct ModelListCache {
    ttl: Duration,
    entry: Option<(Instant, Vec<ProviderModelInfo>)>,
}

impl ModelListCache {
    pub(super) fn new(ttl: Duration) -> Self {
        Self { ttl, entry: None }
    }

    pub(super) fn get(&self, now: Instant) -> Option<Vec<ProviderModelInfo>> {
        let (at, models) = self.entry.as_ref()?;
        (now.saturating_duration_since(*at) < self.ttl).then(|| models.clone())
    }

    pub(super) fn put(&mut self, now: Instant, models: Vec<ProviderModelInfo>) {
        self.entry = Some((now, models));
    }

    pub(super) fn clear(&mut self) {
        self.entry = None;
    }
}

/// Lazy-initialized manager for the official Rust `copilot-sdk` runtime.
#[derive(Clone)]
pub struct CopilotSdkManager {
    pub(super) vault: Vault,
    pub(super) approval_gate: ApprovalGate,
    pub(super) client: Arc<Mutex<Option<Arc<Client>>>>,
    pub(super) active_turns: ActiveCopilotTurns,
    models_cache: Arc<StdMutex<ModelListCache>>,
}

impl std::fmt::Debug for CopilotSdkManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopilotSdkManager").finish_non_exhaustive()
    }
}

pub(super) struct ActiveCopilotGuard {
    pub(super) bot_id: String,
    pub(super) active_turns: ActiveCopilotTurns,
}

impl Drop for ActiveCopilotGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.active_turns.lock() {
            guard.remove(&self.bot_id);
        }
    }
}

impl CopilotSdkManager {
    pub fn new(vault: Vault, approval_gate: ApprovalGate) -> Self {
        Self {
            vault,
            approval_gate,
            client: Arc::new(Mutex::new(None)),
            active_turns: Arc::new(StdMutex::new(HashMap::new())),
            models_cache: Arc::new(StdMutex::new(ModelListCache::new(MODEL_LIST_TTL))),
        }
    }

    pub(super) async fn ensure_client(&self) -> ExternalResult<Arc<Client>> {
        let mut guard = self.client.lock().await;
        if let Some(existing) = guard.as_ref() {
            return Ok(Arc::clone(existing));
        }

        let token = find_first_secret(&self.vault, &["github_copilot_token", "github_token"])
            .ok()
            .flatten();

        let mut opts = ClientOptions::new(ClientMode::CodingAgent);
        if let Some(tok) = token {
            opts = opts.with_github(|g| g.with_token(tok));
        } else {
            // No Vault token: fall back to the signed-in user, matching the
            // SDK default (stored copilot CLI credentials, then env tokens
            // COPILOT_GITHUB_TOKEN / GH_TOKEN / GITHUB_TOKEN, then gh auth).
            opts = opts.with_github(|g| g.with_use_logged_in_user(true));
        }

        let started = Client::start(opts)
            .await
            .map_err(|e| ExternalError::ProcessFailed {
                code: None,
                message: format!("failed to start Copilot SDK runtime: {e}"),
            })?;
        let arc = Arc::new(started);
        *guard = Some(Arc::clone(&arc));
        Ok(arc)
    }

    async fn resolve_copilot_token(&self) -> Option<String> {
        if let Ok(Some(tok)) =
            find_first_secret(&self.vault, &["github_copilot_token", "github_token"])
        {
            let trimmed = tok.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }

        for env_key in ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"] {
            if let Ok(val) = std::env::var(env_key) {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }

        let gh_bin = resolve_cli_binary("gh")?;
        let output = tokio::process::Command::new(gh_bin)
            .args(["auth", "token"])
            .output()
            .await
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if token.is_empty() {
            None
        } else {
            Some(token)
        }
    }

    fn cached_models(&self) -> Option<Vec<ProviderModelInfo>> {
        self.models_cache.lock().ok()?.get(Instant::now())
    }

    fn store_models(&self, models: &[ProviderModelInfo]) {
        if let Ok(mut cache) = self.models_cache.lock() {
            cache.put(Instant::now(), models.to_vec());
        }
    }

    /// Drops the cached catalogue (sign-out and auth failures): the next call
    /// asks the network again instead of serving a list from the old account.
    pub fn invalidate_models_cache(&self) {
        if let Ok(mut cache) = self.models_cache.lock() {
            cache.clear();
        }
    }

    pub async fn list_models(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        if let Some(models) = self.cached_models() {
            return Ok(models);
        }

        // The token catalogue (api.githubcopilot.com/models) answers in a few
        // hundred milliseconds; starting the SDK runtime only to ask the same
        // question costs seconds. So the HTTP path goes first and the SDK list
        // stays the fallback when the endpoint is missing or empty.
        let mut capi_error = None;
        if let Some(token) = self.resolve_copilot_token().await {
            match fetch_copilot_capi_models(&token).await {
                Ok(models) if !models.is_empty() => {
                    let models = with_auto_model(models);
                    self.store_models(&models);
                    return Ok(models);
                }
                Ok(_) => {}
                Err(err) => {
                    debug!(error = %err, "Copilot CAPI /models unavailable; asking the SDK runtime");
                    capi_error = Some(err);
                }
            }
        }

        let sdk_result = match self.ensure_client().await {
            Ok(client) => client
                .list_models()
                .await
                .map_err(|e| ExternalError::ProcessFailed {
                    code: None,
                    message: format!("Copilot list_models failed: {e}"),
                }),
            Err(err) => Err(err),
        };

        if let Ok(models) = &sdk_result {
            if !models.is_empty() {
                let models = with_auto_model(
                    models
                        .iter()
                        .map(|m| {
                            let is_free = m
                                .billing
                                .as_ref()
                                .and_then(|b| b.multiplier)
                                .map(|x| x == 0.0)
                                .unwrap_or(false);
                            let context_window = m
                                .capabilities
                                .limits
                                .as_ref()
                                .and_then(|l| l.max_context_window_tokens)
                                .and_then(|v| u64::try_from(v).ok());
                            let supports = m.capabilities.supports.as_ref();
                            let supports_reasoning =
                                supports.and_then(|s| s.reasoning_effort).unwrap_or(false)
                                    || supports.and_then(|s| s.thinking).unwrap_or(false)
                                    || m.supported_reasoning_efforts
                                        .as_ref()
                                        .map(|v| !v.is_empty())
                                        .unwrap_or(false);
                            ProviderModelInfo {
                                id: m.id.clone(),
                                display_name: if m.name.trim().is_empty() {
                                    None
                                } else {
                                    Some(m.name.clone())
                                },
                                is_free,
                                context_window,
                                supported_efforts: m
                                    .supported_reasoning_efforts
                                    .clone()
                                    .unwrap_or_default(),
                                default_effort: m.default_reasoning_effort.clone(),
                                price_input_micro_per_mtok: None,
                                price_output_micro_per_mtok: None,
                                supports_vision: supports.and_then(|s| s.vision),
                                supports_tools: supports.and_then(|s| s.tool_calls),
                                supports_reasoning,
                            }
                        })
                        .collect(),
                );
                self.store_models(&models);
                return Ok(models);
            }
        }

        // Both paths failed: report the SDK error (the runtime is what a turn
        // needs), keeping the catalogue error in the log for diagnosis.
        if let Some(err) = &capi_error {
            debug!(error = %err, "Copilot CAPI /models also failed");
        }
        match sdk_result {
            Ok(_) => Ok(Vec::new()),
            Err(err) => Err(err),
        }
    }

    /// Reads the subscription quota snapshot from the Copilot runtime.
    ///
    /// `client.account().get_quota()` is marked **Experimental** in the SDK, so any
    /// failure is logged and reported as "no observation" - a quota probe must never
    /// fail a turn.
    pub async fn quota_snapshot(&self) -> Option<QuotaView> {
        let client = match self.ensure_client().await {
            Ok(c) => c,
            Err(err) => {
                debug!(error = %err, "Copilot quota probe skipped: runtime unavailable");
                return None;
            }
        };
        match client.rpc().account().get_quota().await {
            Ok(result) => match serde_json::to_value(&result) {
                Ok(raw) => parse_copilot_quota_snapshots(&raw),
                Err(err) => {
                    warn!(error = %err, "Copilot quota payload could not be decoded");
                    None
                }
            },
            Err(err) => {
                warn!(error = %err, "Copilot quota probe failed (experimental API)");
                None
            }
        }
    }

    pub async fn test_connection(&self) -> ProviderTestResponse {
        let started = Instant::now();
        let client = match self.ensure_client().await {
            Ok(c) => c,
            Err(e) => {
                return ProviderTestResponse {
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: None,
                    detail: None,
                    error: Some(e.to_string()),
                };
            }
        };

        let auth = client.get_auth_status().await;
        let models = self.list_models().await;
        let latency_ms = started.elapsed().as_millis() as u64;

        match auth {
            Ok(status) => {
                let models_count = models.as_ref().ok().map(|m| m.len() as u32);
                let detail = format!(
                    "authenticated={} type={} login={}",
                    status.is_authenticated,
                    status.auth_type.as_deref().unwrap_or("none"),
                    status.login.as_deref().unwrap_or("unknown"),
                );
                let error = if status.is_authenticated {
                    None
                } else {
                    status
                        .status_message
                        .or_else(|| Some("Copilot SDK is not authenticated: use Sign in with GitHub on the Providers page, install/sign in to the GitHub CLI (gh auth login), or store github_copilot_token in the Vault".to_string()))
                };
                ProviderTestResponse {
                    ok: status.is_authenticated,
                    latency_ms,
                    models_count,
                    detail: Some(detail),
                    error,
                }
            }
            Err(e) => ProviderTestResponse {
                ok: false,
                latency_ms,
                models_count: None,
                detail: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn shutdown(&self) {
        self.invalidate_models_cache();
        let existing = {
            let mut guard = self.client.lock().await;
            guard.take()
        };
        if let Some(client) = existing {
            if let Err(err) = client.stop().await {
                warn!(?err, "Copilot SDK client stop error");
            }
        }
    }
}
