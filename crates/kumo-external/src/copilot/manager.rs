use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use copilot_sdk::session::Session;
use copilot_sdk::{Client, ClientMode, ClientOptions};
use kumo_proto::{BotProfile, ProviderModelInfo, ProviderTestResponse};
use tokio::sync::{Mutex, Notify};
use tracing::{debug, warn};

use kumo_provider::{find_first_secret, resolve_cli_binary};
use kumo_security::{ApprovalGate, Vault};
use kumo_store::QuotaView;

use crate::{ExternalError, ExternalResult};

use super::models::{fetch_copilot_capi_models, is_ghs_installation_token, with_auto_model};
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
fn process_failed_code(err: &ExternalError) -> Option<i32> {
    match err {
        ExternalError::ProcessFailed { code, .. } => *code,
        _ => None,
    }
}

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
    /// Bumped on every clear: a fetch that started before an invalidation
    /// (sign-out, auth failure) must not write its list back afterwards.
    generation: u64,
    entry: Option<(Instant, Vec<ProviderModelInfo>)>,
}

impl ModelListCache {
    pub(super) fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            generation: 0,
            entry: None,
        }
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) fn get(&self, now: Instant) -> Option<Vec<ProviderModelInfo>> {
        let (at, models) = self.entry.as_ref()?;
        (now.saturating_duration_since(*at) < self.ttl).then(|| models.clone())
    }

    /// Store a fetched list stamped with the fetch start. A stale generation
    /// (invalidated while the fetch was in flight) is rejected.
    pub(super) fn put(
        &mut self,
        generation: u64,
        at: Instant,
        models: Vec<ProviderModelInfo>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.entry = Some((at, models));
        true
    }

    pub(super) fn clear(&mut self) {
        self.entry = None;
        self.generation = self.generation.wrapping_add(1);
    }
}

/// Lazy-initialized manager for the official Rust `copilot-sdk` runtime.
#[derive(Clone)]
pub struct CopilotSdkManager {
    pub(super) vault: Vault,
    pub(super) approval_gate: ApprovalGate,
    /// The store the per-turn permission handler writes its `Open`-level
    /// computer-action audit rows to (the external surface's durable evidence
    /// for an auto-allow that never reached the gate).
    pub(super) db: kumo_store::Db,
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
    pub fn new(vault: Vault, approval_gate: ApprovalGate, db: kumo_store::Db) -> Self {
        Self {
            vault,
            approval_gate,
            db,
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
        // `ghs_` installation tokens are refused by the Copilot API (the
        // same rule the provider login path applies to `gh auth token`),
        // so every source in this HTTP catalogue chain skips them and
        // falls through to the next credential instead of earning a
        // 401/403 that would mask the SDK fallback's own sign-in path.
        if let Ok(Some(tok)) =
            find_first_secret(&self.vault, &["github_copilot_token", "github_token"])
        {
            let trimmed = tok.trim().to_string();
            if !trimmed.is_empty() && !is_ghs_installation_token(&trimmed) {
                return Some(trimmed);
            }
        }

        for env_key in ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"] {
            if let Ok(val) = std::env::var(env_key) {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() && !is_ghs_installation_token(&trimmed) {
                    return Some(trimmed);
                }
            }
        }

        let gh_bin = resolve_cli_binary("gh")?;
        // Bounded: a hung gh must not hang the model list (and with it the
        // picker) forever.
        let output = match tokio::time::timeout(
            Duration::from_secs(5),
            tokio::process::Command::new(gh_bin)
                .args(["auth", "token"])
                .output(),
        )
        .await
        {
            Ok(Ok(output)) => output,
            Ok(Err(_)) | Err(_) => return None,
        };
        if !output.status.success() {
            return None;
        }
        let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if token.is_empty() || is_ghs_installation_token(&token) {
            None
        } else {
            Some(token)
        }
    }

    fn lock_models_cache(&self) -> std::sync::MutexGuard<'_, ModelListCache> {
        match self.models_cache.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                warn!("Copilot model cache mutex poisoned; recovering");
                poisoned.into_inner()
            }
        }
    }

    fn cached_models(&self) -> Option<Vec<ProviderModelInfo>> {
        self.lock_models_cache().get(Instant::now())
    }

    fn models_generation(&self) -> u64 {
        self.lock_models_cache().generation()
    }

    fn store_models(&self, generation: u64, started: Instant, models: &[ProviderModelInfo]) {
        self.lock_models_cache()
            .put(generation, started, models.to_vec());
    }

    /// Drops the cached catalogue (sign-out and auth failures): the next call
    /// asks the network again instead of serving a list from the old account.
    /// The generation bump also rejects any fetch still in flight.
    pub fn invalidate_models_cache(&self) {
        self.lock_models_cache().clear();
    }

    pub async fn list_models(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        if let Some(models) = self.cached_models() {
            return Ok(models);
        }
        // Captured before any await: an invalidation during the fetch bumps
        // the generation, and the late store is then rejected.
        let generation = self.models_generation();
        let fetch_started = Instant::now();

        // The token catalogue (api.githubcopilot.com/models) answers in a few
        // hundred milliseconds; starting the SDK runtime only to ask the same
        // question costs seconds. So the HTTP path goes first and the SDK list
        // stays the fallback when the endpoint is missing or empty.
        let mut capi_error = None;
        if let Some(token) = self.resolve_copilot_token().await {
            match fetch_copilot_capi_models(&token).await {
                Ok(models) if !models.is_empty() => {
                    let models = with_auto_model(models);
                    self.store_models(generation, fetch_started, &models);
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
                // Same id filters + dedupe as the HTTP catalogue, so the
                // picker list does not change shape with the path taken.
                let mut seen_ids = std::collections::HashSet::new();
                let models = with_auto_model(
                    models
                        .iter()
                        .filter_map(|m| {
                            if m.id.starts_with("copilot-search-")
                                || m.id.ends_with("-utility")
                                || !seen_ids.insert(m.id.clone())
                            {
                                return None;
                            }
                            Some({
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
                                    supported_efforts: {
                                        let mut efforts: Vec<String> = Vec::new();
                                        for raw in m
                                            .supported_reasoning_efforts
                                            .clone()
                                            .unwrap_or_default()
                                        {
                                            let normalized = raw.trim().to_ascii_lowercase();
                                            if !normalized.is_empty()
                                                && !efforts.contains(&normalized)
                                            {
                                                efforts.push(normalized);
                                            }
                                        }
                                        efforts
                                    },
                                    default_effort: m
                                        .default_reasoning_effort
                                        .clone()
                                        .map(|d| d.trim().to_ascii_lowercase())
                                        .filter(|d| !d.is_empty()),
                                    price_input_micro_per_mtok: None,
                                    price_output_micro_per_mtok: None,
                                    supports_vision: supports.and_then(|s| s.vision),
                                    supports_tools: supports.and_then(|s| s.tool_calls),
                                    supports_reasoning,
                                }
                            })
                        })
                        .collect(),
                );
                self.store_models(generation, fetch_started, &models);
                return Ok(models);
            }
        }

        // Both paths failed. The SDK error leads (the runtime is what a turn
        // needs), but a catalogue auth rejection (HTTP 401/403) must stay
        // visible: an empty SDK list must not mask it into a silent empty
        // picker with no sign-in path.
        let capi_auth = capi_error.as_ref().and_then(|err| {
            let code = process_failed_code(err)?;
            (code == 401 || code == 403).then(|| (code, err.to_string()))
        });
        match sdk_result {
            Ok(_) => match capi_auth {
                Some((code, message)) => Err(ExternalError::ProcessFailed {
                    code: Some(code),
                    message: format!(
                        "Copilot model catalogue rejected the token (HTTP {code}): {message}"
                    ),
                }),
                None => Ok(Vec::new()),
            },
            Err(err) => match capi_auth {
                Some((code, message)) => Err(ExternalError::ProcessFailed {
                    code: Some(code),
                    message: format!("{err}; Copilot model catalogue (HTTP {code}): {message}"),
                }),
                None => Err(err),
            },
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
                // Unauthenticated: the count (possibly from cache, auto
                // included) would claim a catalogue the account cannot use.
                let models_count = if status.is_authenticated {
                    models.as_ref().ok().map(|m| m.len() as u32)
                } else {
                    None
                };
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
