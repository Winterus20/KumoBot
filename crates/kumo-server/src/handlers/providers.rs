use std::collections::HashMap;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use kumo_proto::{
    AcpPreset, ProviderCatalogEntry, ProviderInstallAction, ProviderInstallPhase,
    ProviderInstallRequest, ProviderInstallResponse, ProviderInstallStatusRequest,
    ProviderInstallStatusResponse, ProviderKind, ProviderLoginPhase, ProviderLoginRequest,
    ProviderLoginResponse, ProviderLogoutRequest, ProviderLogoutResponse, ProviderModelInfo,
    ProviderSetupStep, ProviderTestRequest, ProviderTestResponse, UiModelPrefs,
};
use kumo_provider::{
    build_provider_catalog, fetch_anthropic_models, fetch_openai_models, find_first_secret,
    resolve_models_base_url, vault_candidates_for_openai_base, vault_candidates_for_provider,
    vault_key_for_openai_base,
};
use serde::Deserialize;

use super::ApiError;
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct ProviderModelsQuery {
    pub provider: ProviderKind,
    pub acp_preset: Option<AcpPreset>,
    pub base_url: Option<String>,
    pub bot_id: Option<String>,
    pub model: Option<String>,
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

/// Hard ceiling for the Codex model-list/test handlers (MAJOR-4 codex
/// follow-up): covers the manager's own spawn + initialize and model/list
/// request budgets (60 s each) with margin, so a wedged binary — or its
/// still-unbounded terminate wait inside the manager — cannot park an
/// `/api/providers` request forever.
const CODEX_HANDLER_TIMEOUT: Duration = Duration::from_secs(120);

/// How long a probed ACP model list / effort entry is reused. An ACP
/// probe spawns a CLI process and pays a handshake, so picker churn
/// (open, pick a model, reopen, another bot on the same preset) must
/// not re-spawn it every time; 60 s keeps the answer effectively live
/// while absorbing those bursts.
const ACP_MODELS_CACHE_TTL: Duration = Duration::from_secs(60);

/// TTL cache for ACP probe results, modeled on the Copilot SDK
/// catalogue cache (`ModelListCache` in kumo-external): entries carry
/// their fetch start, and a generation bumped on every clear rejects
/// stores from fetches that were in flight across an invalidation
/// (sign-in change, auth failure). Keys are preset debug names (the
/// preset enum is not `Hash`); efforts are keyed per model on top.
#[derive(Debug)]
struct AcpModelsCache {
    generation: u64,
    lists: HashMap<String, (Instant, Vec<ProviderModelInfo>)>,
    efforts: HashMap<(String, String), (Instant, ProviderModelInfo)>,
}

impl AcpModelsCache {
    fn new() -> Self {
        Self {
            generation: 0,
            lists: HashMap::new(),
            efforts: HashMap::new(),
        }
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn get_list(&self, preset_key: &str, now: Instant) -> Option<Vec<ProviderModelInfo>> {
        let (at, models) = self.lists.get(preset_key)?;
        (now.saturating_duration_since(*at) < ACP_MODELS_CACHE_TTL).then(|| models.clone())
    }

    fn get_efforts(
        &self,
        key: &(String, String),
        now: Instant,
    ) -> Option<ProviderModelInfo> {
        let (at, probe) = self.efforts.get(key)?;
        (now.saturating_duration_since(*at) < ACP_MODELS_CACHE_TTL).then(|| probe.clone())
    }

    /// Store a fetched list stamped with the fetch start. A stale
    /// generation (invalidated while the fetch was in flight) is rejected.
    fn put_list(
        &mut self,
        generation: u64,
        preset_key: &str,
        at: Instant,
        models: &[ProviderModelInfo],
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.lists
            .insert(preset_key.to_string(), (at, models.to_vec()));
        true
    }

    fn put_efforts(
        &mut self,
        generation: u64,
        key: &(String, String),
        at: Instant,
        probe: &ProviderModelInfo,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.efforts.insert(key.clone(), (at, probe.clone()));
        true
    }

    /// Store a list and (optionally) one model's effort probe from the
    /// same single-spawn probe under one generation check: a clear that
    /// landed mid-flight rejects both, never leaving a fresh list whose
    /// named model's efforts were dropped (or the reverse).
    fn put_list_and_efforts(
        &mut self,
        generation: u64,
        preset_key: &str,
        at: Instant,
        models: &[ProviderModelInfo],
        effort_key: Option<&(String, String)>,
        probe: Option<&ProviderModelInfo>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.lists
            .insert(preset_key.to_string(), (at, models.to_vec()));
        if let (Some(key), Some(probe)) = (effort_key, probe) {
            self.efforts.insert(key.clone(), (at, probe.clone()));
        }
        true
    }

    fn clear(&mut self) {
        self.lists.clear();
        self.efforts.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

static ACP_MODELS_CACHE: OnceLock<StdMutex<AcpModelsCache>> = OnceLock::new();

fn lock_acp_models_cache() -> std::sync::MutexGuard<'static, AcpModelsCache> {
    let cache = ACP_MODELS_CACHE.get_or_init(|| StdMutex::new(AcpModelsCache::new()));
    match cache.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn acp_preset_cache_key(preset: AcpPreset) -> String {
    format!("{preset:?}")
}

fn cached_acp_models(preset: AcpPreset) -> Option<Vec<ProviderModelInfo>> {
    lock_acp_models_cache().get_list(&acp_preset_cache_key(preset), Instant::now())
}

fn cached_acp_model_efforts(preset: AcpPreset, model_id: &str) -> Option<ProviderModelInfo> {
    let key = (acp_preset_cache_key(preset), model_id.to_string());
    lock_acp_models_cache().get_efforts(&key, Instant::now())
}

fn acp_models_cache_generation() -> u64 {
    lock_acp_models_cache().generation()
}

fn store_acp_models(
    generation: u64,
    preset: AcpPreset,
    at: Instant,
    models: &[ProviderModelInfo],
) {
    let _ = lock_acp_models_cache()
        .put_list(generation, &acp_preset_cache_key(preset), at, models);
}

fn store_acp_model_efforts(
    generation: u64,
    preset: AcpPreset,
    model_id: &str,
    at: Instant,
    probe: &ProviderModelInfo,
) {
    let key = (acp_preset_cache_key(preset), model_id.to_string());
    let _ = lock_acp_models_cache().put_efforts(generation, &key, at, probe);
}

/// Fill both caches from one single-spawn probe (see
/// `AcpModelsCache::put_list_and_efforts`): the list under the preset key
/// and, when a model was probed, its effort entry under (preset, model).
fn store_acp_probe_combined(
    generation: u64,
    preset: AcpPreset,
    at: Instant,
    models: &[ProviderModelInfo],
    effort_model: Option<&str>,
    probe: Option<&ProviderModelInfo>,
) {
    let effort_key = effort_model.map(|m| (acp_preset_cache_key(preset), m.to_string()));
    let _ = lock_acp_models_cache().put_list_and_efforts(
        generation,
        &acp_preset_cache_key(preset),
        at,
        models,
        effort_key.as_ref(),
        probe,
    );
}

/// Drop every cached ACP probe answer (sign-in change, install,
/// auth failure): the next request probes live again.
fn clear_acp_models_cache() {
    lock_acp_models_cache().clear();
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
    State(state): State<AppState>,
    Json(req): Json<ProviderInstallRequest>,
) -> Result<Json<ProviderInstallResponse>, ApiError> {
    let Some(spec) = kumo_provider::install::install_spec(req.rail_id.trim()) else {
        return Err(ApiError::bad_request(format!(
            "'{}' has no CLI dependency to install",
            req.rail_id
        )));
    };
    if req.background {
        let session_id = state
            .provider_install
            .start(req.rail_id.trim(), req.action)
            .await
            .map_err(|err| ApiError::bad_request(err.to_string()))?;
        let installed = spec.is_installed();
        let command = match req.action {
            ProviderInstallAction::Update => spec
                .upgrade_command
                .clone()
                .unwrap_or_else(|| spec.command_display.clone()),
            ProviderInstallAction::Uninstall => spec
                .uninstall_command()
                .unwrap_or_else(|| spec.command_display.clone()),
            ProviderInstallAction::Install => spec.command_display.clone(),
        };
        let verb = match req.action {
            ProviderInstallAction::Update => "Update",
            ProviderInstallAction::Uninstall => "Uninstall",
            ProviderInstallAction::Install => "Install",
        };
        return Ok(Json(ProviderInstallResponse {
            ok: true,
            session_id: Some(session_id),
            installed,
            command: Some(command),
            output: None,
            detail: Some(format!("{verb} started in the background")),
            error: None,
            // Uninstall inverts the presence reading: the step after the
            // job is installing again even though the binary is present
            // right now (mirrors the job manager's initial_next_step).
            next_step: match req.action {
                ProviderInstallAction::Uninstall => ProviderSetupStep::InstallCli,
                _ if installed => ProviderSetupStep::Ready,
                _ => ProviderSetupStep::InstallCli,
            },
        }));
    }
    let response = kumo_provider::install::install_cli(&spec, req.action).await;
    if response.ok {
        // A fresh install or update changes the probed CLI version and sign-in
        // state, so the cached catalog answers must not outlive it.
        kumo_provider::auth_probe::clear_probe_cache();
        clear_acp_models_cache();
    }
    Ok(Json(response))
}

/// Poll (or cancel) a background install session started with
/// `background: true`. Unknown sessions are a plain 404 in the `{error}`
/// style every other handler uses.
pub async fn provider_install_status(
    State(state): State<AppState>,
    Json(req): Json<ProviderInstallStatusRequest>,
) -> Result<Json<ProviderInstallStatusResponse>, ApiError> {
    let rail_id = req.rail_id.trim();
    let session_id = req.session_id.trim();
    let snapshot = state
        .provider_install
        .status(session_id, req.action)
        .await
        .filter(|snap| snap.rail_id == rail_id)
        .ok_or_else(|| {
            ApiError::not_found("provider install session not found or expired")
        })?;
    if snapshot.phase == ProviderInstallPhase::Completed {
        // Mirror the synchronous install path: a finished install changes
        // the probed CLI version/sign-in answers, so drop the cache.
        kumo_provider::auth_probe::clear_probe_cache();
        clear_acp_models_cache();
    }
    Ok(Json(ProviderInstallStatusResponse {
        ok: snapshot.phase == ProviderInstallPhase::Completed,
        session_id: Some(snapshot.session_id),
        phase: snapshot.phase,
        tail_output: snapshot.tail_output,
        detail: snapshot.detail,
        error: snapshot.error,
        installed: snapshot.installed,
        cli_version: snapshot.cli_version,
        next_step: snapshot.next_step,
    }))
}

/// Storage scope/key for the header model-picker preferences.
const MODEL_PREFS_SCOPE: &str = "global";
const MODEL_PREFS_KEY: &str = "header_model_prefs";

/// `GET /api/ui/model-prefs`: the stored header model preferences, or an
/// empty default document when nothing was saved yet.
pub async fn get_model_prefs(
    State(state): State<AppState>,
) -> Result<Json<UiModelPrefs>, ApiError> {
    match state.db.get_ui_pref(MODEL_PREFS_SCOPE, MODEL_PREFS_KEY).await? {
        Some(raw) => {
            let prefs: UiModelPrefs = serde_json::from_str(&raw).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("stored model preferences are unreadable: {err}"),
                )
            })?;
            Ok(Json(prefs))
        }
        None => Ok(Json(UiModelPrefs::default())),
    }
}

/// `PUT /api/ui/model-prefs`: validate the caps, persist, and echo the
/// stored preferences back.
pub async fn put_model_prefs(
    State(state): State<AppState>,
    Json(prefs): Json<UiModelPrefs>,
) -> Result<Json<UiModelPrefs>, ApiError> {
    validate_model_prefs(&prefs)?;
    let raw = serde_json::to_string(&prefs).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("model preferences could not be serialized: {err}"),
        )
    })?;
    state
        .db
        .set_ui_pref(MODEL_PREFS_SCOPE, MODEL_PREFS_KEY, &raw)
        .await?;
    Ok(Json(prefs))
}

/// Caps for stored model preferences: at most 1024 entries in total (map
/// keys plus every listed id/reference), each id non-empty and at most 512
/// chars, and pinned/recents capped at 512 entries each.
fn validate_model_prefs(prefs: &UiModelPrefs) -> Result<(), ApiError> {
    fn check_id(id: &str) -> Result<(), ApiError> {
        if id.trim().is_empty() {
            return Err(ApiError::bad_request(
                "model preference ids must not be empty",
            ));
        }
        if id.chars().count() > 512 {
            return Err(ApiError::bad_request(
                "model preference ids must be at most 512 characters",
            ));
        }
        Ok(())
    }

    if prefs.pinned.len() > 512 {
        return Err(ApiError::bad_request(
            "pinned models must be at most 512 entries",
        ));
    }
    if prefs.recents.len() > 512 {
        return Err(ApiError::bad_request(
            "recent models must be at most 512 entries",
        ));
    }

    let mut entries = 0usize;
    for (entry_id, model_ids) in prefs.visible.iter().chain(prefs.custom.iter()) {
        check_id(entry_id)?;
        entries += 1 + model_ids.len();
        for model_id in model_ids {
            check_id(model_id)?;
        }
    }
    for (model_id, effort) in &prefs.efforts {
        check_id(model_id)?;
        check_id(effort)?;
        entries += 1;
    }
    for model_ref in prefs.pinned.iter().chain(prefs.recents.iter()) {
        check_id(&model_ref.entry_id)?;
        check_id(&model_ref.model_id)?;
        entries += 1;
    }
    if entries > 1024 {
        return Err(ApiError::bad_request(
            "model preferences must contain at most 1024 entries",
        ));
    }
    Ok(())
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
        clear_acp_models_cache();
    }
    if rail_id == "copilot_sdk" && resp.phase == ProviderLoginPhase::Completed {
        state.external_agents.shutdown().await;
    }
    Ok(Json(resp))
}

pub async fn provider_logout(
    State(state): State<AppState>,
    Json(req): Json<ProviderLogoutRequest>,
) -> Result<Json<ProviderLogoutResponse>, ApiError> {
    let rail_id = req.rail_id.trim();
    if !matches!(rail_id, "copilot_sdk" | "acp_antigravity") {
        return Err(ApiError::bad_request(format!(
            "Sign-out is not available for provider '{rail_id}'."
        )));
    }
    let resp = kumo_provider::login::sign_out_provider(&state.vault, rail_id).await;
    if resp.ok {
        // The sign-out just changed what the CLI probes report; drop the
        // cached answers so the refreshed catalog shows the login state.
        kumo_provider::auth_probe::clear_probe_cache();
        clear_acp_models_cache();
        if rail_id == "copilot_sdk" {
            // Drop the SDK client so the next turn re-resolves auth
            // instead of reusing the ended session's credentials.
            state.external_agents.shutdown().await;
        }
    }
    Ok(Json(resp))
}

pub async fn list_provider_models(
    State(state): State<AppState>,
    Query(query): Query<ProviderModelsQuery>,
) -> Result<Json<Vec<ProviderModelInfo>>, ApiError> {
    match query.provider {
        ProviderKind::TokenHarbor | ProviderKind::OpenAiCompat => {
            let base_url = resolve_models_base_url(query.provider, query.base_url.as_deref());
            // Base-aware selection (B2): an OpenAI-compatible rail's key is
            // only ever a bearer candidate for its own API host, so a stored
            // Cline/OpenRouter key can no longer be sent to api.openai.com
            // (or the reverse). TokenHarbor keeps its own rail's key for any
            // base: a custom TokenHarbor endpoint still authenticates with
            // the TokenHarbor credential.
            let candidates = if query.provider == ProviderKind::OpenAiCompat {
                vault_candidates_for_openai_base(&base_url, query.bot_id.as_deref())
            } else {
                vault_candidates_for_provider(query.provider, query.bot_id.as_deref())
            };
            let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            let is_local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
            let key = match find_first_secret(&state.vault, &candidate_refs)? {
                Some(k) => k,
                None if is_local => String::new(),
                None => {
                    let expected = if query.provider == ProviderKind::TokenHarbor {
                        "tokenharbor_api_key"
                    } else {
                        vault_key_for_openai_base(&base_url).unwrap_or("openai_api_key")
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
            // Always return the full live list. A named `model` used to
            // short-circuit to a single probed entry, which collapsed
            // the bot panel's picker to the bot's current model; now
            // the probe only enriches that model's effort data (and
            // appends it when the list misses it, e.g. free-text ids).
            let requested = query
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty()
                        && !s.eq_ignore_ascii_case("auto")
                        && !s.eq_ignore_ascii_case("default")
                })
                .map(str::to_string);
            // TTL cache around the ACP probes (see AcpModelsCache): a
            // hit skips the CLI spawn + handshake entirely. The list is
            // cached unfiltered; the free-tier filter below still runs
            // per request on the clone.
            let generation = acp_models_cache_generation();
            let mut models = match cached_acp_models(preset) {
                Some(cached) => cached,
                None => {
                    let fetch_started = Instant::now();
                    // Cold list: ONE spawn serves the list and, when a
                    // model is named without a cached effort probe, that
                    // model's levels too — `session/new` returns the full
                    // list and `set_config_option` on the same client
                    // returns the levels, so both caches fill from a
                    // single CLI process instead of a list spawn plus an
                    // effort spawn. A cached effort probe keeps the
                    // list-only branch; the enrichment below merges it.
                    // A failed spawn stores nothing in either cache and
                    // keeps the list error mapping (auth clears included).
                    let probe_model = requested
                        .as_deref()
                        .filter(|m| cached_acp_model_efforts(preset, m).is_none());
                    let map_list_error = |e: kumo_external::ExternalError| {
                        let message = e.to_string();
                        if is_auth_failure(&message) {
                            kumo_provider::auth_probe::clear_probe_cache();
                            clear_acp_models_cache();
                        }
                        provider_setup_error(message)
                    };
                    let (mut fetched, probed) = match probe_model {
                        Some(model_id) => state
                            .external_agents
                            .probe_acp_models_with_efforts(preset, None, Some(model_id))
                            .await
                            .map_err(&map_list_error)?,
                        None => state
                            .external_agents
                            .probe_acp_models_with_efforts(preset, None, None)
                            .await
                            .map_err(&map_list_error)?,
                    };
                    // OpenCode edge: the CLI fallback (`opencode models`)
                    // lives only in the list-only branch of the combined
                    // probe, so an empty list from a combined effort probe
                    // retries list-only once — the extra spawn the old
                    // two-probe flow paid on every cold request, now only
                    // on this empty-list edge. A retry failure keeps the
                    // probed entry instead of failing the request.
                    if fetched.is_empty() && probed.is_some() && preset == AcpPreset::OpenCode {
                        match state.external_agents.list_acp_models(preset, None).await {
                            Ok(cli_models) if !cli_models.is_empty() => fetched = cli_models,
                            Ok(_) => {}
                            Err(err) => {
                                tracing::warn!(
                                    error = %err,
                                    preset = ?preset,
                                    "ACP list fallback after an empty combined probe failed; keeping the probed model entry"
                                );
                            }
                        }
                    }
                    store_acp_probe_combined(
                        generation,
                        preset,
                        fetch_started,
                        &fetched,
                        probe_model,
                        probed.as_ref(),
                    );
                    fetched
                }
            };
            if let Some(model_id) = requested {
                // Effort enrichment without a second spawn when a fresh
                // answer is already at hand: the list entry itself (the
                // session list carries efforts for its current model),
                // or the efforts cache.
                let list_has_efforts = models
                    .iter()
                    .any(|m| m.id == model_id && !m.supported_efforts.is_empty());
                if !list_has_efforts {
                    match cached_acp_model_efforts(preset, &model_id) {
                        Some(probe) => merge_acp_model_probe(&mut models, probe),
                        None => {
                            // Warm list, cold levels: the combined probe
                            // is still a single spawn and refreshes BOTH
                            // caches. Its fresh list replaces the warm one
                            // when it carries models; an empty combined
                            // list (the OpenCode session-omits-models edge,
                            // whose CLI fallback only runs list-only) must
                            // not evict the good warm list. A failed spawn
                            // stores nothing and keeps the warn-only,
                            // return-the-list-unprobed semantics.
                            match state
                                .external_agents
                                .probe_acp_models_with_efforts(preset, None, Some(&model_id))
                                .await
                            {
                                Ok((fresh, Some(probe))) => {
                                    if !fresh.is_empty() {
                                        models = fresh;
                                    }
                                    store_acp_model_efforts(
                                        generation,
                                        preset,
                                        &model_id,
                                        Instant::now(),
                                        &probe,
                                    );
                                    merge_acp_model_probe(&mut models, probe);
                                    // Re-store the merged list so later
                                    // hits carry the probed efforts too.
                                    store_acp_models(
                                        generation,
                                        preset,
                                        Instant::now(),
                                        &models,
                                    );
                                }
                                Ok((_, None)) => {
                                    tracing::warn!(
                                        model = %model_id,
                                        "ACP combined probe returned no model entry; returning the list without probed levels"
                                    );
                                }
                                Err(err) => {
                                    tracing::warn!(
                                        error = %err,
                                        model = %model_id,
                                        "ACP effort probe failed; returning the unprobed model list"
                                    );
                                }
                            }
                        }
                    }
                }
            }
            if preset == AcpPreset::OpenCode && !opencode_has_credentials(&state.vault)? {
                // Without an OpenCode Vault key or a CLI auth file the
                // session only answers with the free tier, so paid models
                // would fail on the first turn; offer only free ones.
                retain_free_models(&mut models);
            }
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
                .map_err(|e| {
                    let message = e.to_string();
                    if is_auth_failure(&message) {
                        kumo_provider::auth_probe::clear_probe_cache();
                        // A rejected token must not leave the old account's
                        // catalogue cached behind it.
                        state.external_agents.invalidate_copilot_models();
                    }
                    provider_setup_error(message)
                })?;
            Ok(Json(models))
        }
        ProviderKind::CodexAppServer => {
            // The user's own codex login drives the child process; there
            // is no Vault key to resolve (ADR 0006). Missing binary or a
            // failed handshake is a user-fixable setup gap, so keep it
            // out of 5xx like the Copilot arm above.
            let list = tokio::time::timeout(
                CODEX_HANDLER_TIMEOUT,
                state.external_agents.list_codex_models(),
            )
            .await;
            let models = match list {
                Ok(Ok(models)) => models,
                Ok(Err(e)) => {
                    // MINOR-7: a live auth failure contradicts a cached
                    // "signed in" probe, so drop the probe answers like the
                    // Copilot arm does instead of serving a stale Ready card.
                    let message = e.to_string();
                    if is_auth_failure(&message) {
                        kumo_provider::auth_probe::clear_probe_cache();
                    }
                    return Err(provider_setup_error(message));
                }
                Err(_) => {
                    return Err(provider_setup_error(format!(
                        "codex app-server did not answer within {}s; the binary may be wedged (kill stale codex processes and retry)",
                        CODEX_HANDLER_TIMEOUT.as_secs()
                    )))
                }
            };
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
            let base_url = resolve_models_base_url(req.provider, req.base_url.as_deref());
            // Base-aware selection (B2): same rule as the model list — a
            // rail's key only travels to its own API host.
            let candidates = if req.provider == ProviderKind::OpenAiCompat {
                vault_candidates_for_openai_base(&base_url, req.bot_id.as_deref())
            } else {
                vault_candidates_for_provider(req.provider, req.bot_id.as_deref())
            };
            let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            let is_local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
            let key = match find_first_secret(&state.vault, &candidate_refs)? {
                Some(k) => k,
                None if is_local => String::new(),
                None => {
                    let expected = if req.provider == ProviderKind::TokenHarbor {
                        "tokenharbor_api_key"
                    } else {
                        vault_key_for_openai_base(&base_url).unwrap_or("openai_api_key")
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
                    error: Some(provider_test_hint(&err)),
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
            if resp.error.as_deref().is_some_and(is_auth_failure) {
                kumo_provider::auth_probe::clear_probe_cache();
                clear_acp_models_cache();
            }
            Ok(Json(resp))
        }
        ProviderKind::CopilotSdk => {
            let resp = state.external_agents.test_copilot().await;
            if resp
                .error
                .as_deref()
                .is_some_and(is_auth_failure)
            {
                kumo_provider::auth_probe::clear_probe_cache();
                // A dead token leaves no catalogue to serve either: drop
                // the cached list so the picker cannot offer rows the
                // account can no longer run.
                state.external_agents.invalidate_copilot_models();
            }
            Ok(Json(resp))
        }
        ProviderKind::CodexAppServer => {
            // Same handler ceiling as the model list (MAJOR-4 codex
            // follow-up): a wedged handshake must fail the test, not hang
            // the request.
            let resp = match tokio::time::timeout(
                CODEX_HANDLER_TIMEOUT,
                state.external_agents.test_codex(),
            )
            .await
            {
                Ok(resp) => resp,
                Err(_) => ProviderTestResponse {
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: None,
                    detail: None,
                    error: Some(format!(
                        "codex app-server test timed out after {}s; the binary may be wedged",
                        CODEX_HANDLER_TIMEOUT.as_secs()
                    )),
                },
            };
            if resp.error.as_deref().is_some_and(is_auth_failure) {
                kumo_provider::auth_probe::clear_probe_cache();
            }
            Ok(Json(resp))
        }
    }
}

/// Whether a provider error means "the account fell out of sign-in" (the
/// Copilot SDK answers `Not authenticated. Please authenticate first.`).
/// The catalog's auth probes are cached for minutes, so a sign-out that
/// happens behind the daemon's back (e.g. `gh auth logout` in a terminal)
/// keeps the card reading "Ready" until something clears the cache; the
/// first hard auth failure from a live call is that something.
fn is_auth_failure(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("authenticat")
        || lower.contains("not signed in")
        || lower.contains("please sign in")
}

/// Keep only free models (the no-credentials OpenCode list shape).
fn retain_free_models(models: &mut Vec<ProviderModelInfo>) {
    models.retain(|m| m.is_free);
}

/// OpenCode answers with paid models only once it holds credentials: an
/// `opencode_api_key` in the Vault (injected as `OPENCODE_API_KEY`) or a
/// non-empty CLI `auth.json` from an interactive sign-in.
fn opencode_has_credentials(
    vault: &kumo_security::Vault,
) -> Result<bool, ApiError> {
    let has_vault_key = find_first_secret(vault, &["opencode_api_key"])?.is_some();
    Ok(has_vault_key || kumo_provider::auth_probe::opencode_has_auth_file())
}

/// Merge a single-model ACP effort probe into the full live list: the
/// probed efforts/default replace the list entry's when the probe
/// found any (the session list only carries efforts for the session's
/// current model); a probe for a model the list misses (free-text id)
/// is appended so it stays selectable.
fn merge_acp_model_probe(models: &mut Vec<ProviderModelInfo>, probe: ProviderModelInfo) {
    if let Some(existing) = models.iter_mut().find(|m| m.id == probe.id) {
        if !probe.supported_efforts.is_empty() {
            existing.supported_efforts = probe.supported_efforts;
            existing.default_effort = probe.default_effort;
            existing.supports_reasoning = probe.supports_reasoning;
        }
        if existing.display_name.is_none() {
            existing.display_name = probe.display_name;
        }
    } else {
        models.push(probe);
    }
}

/// Error text for a failed OpenAI-compatible connection test. A 403
/// here usually means the key lacks the model-read scope, which does
/// not imply chat itself is broken — say so instead of a bare failure.
fn provider_test_hint(err: &kumo_provider::ProviderError) -> String {
    let mut message = err.to_string();
    if matches!(
        err,
        kumo_provider::ProviderError::ApiStatus { status: 403, .. }
    ) {
        message.push_str(
            " · Bu anahtar model listesini okuyamayabilir; sohbet yine de çalışabilir.",
        );
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, efforts: &[&str]) -> ProviderModelInfo {
        ProviderModelInfo {
            id: id.to_string(),
            supported_efforts: efforts.iter().map(|s| s.to_string()).collect(),
            default_effort: efforts.first().map(|s| s.to_string()),
            supports_reasoning: !efforts.is_empty(),
            ..Default::default()
        }
    }

    #[test]
    fn acp_probe_merges_efforts_into_full_list() {
        let mut models = vec![model("a", &[]), model("b", &["low"])];
        merge_acp_model_probe(&mut models, model("a", &["low", "high"]));
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].supported_efforts, vec!["low", "high"]);
        assert!(models[0].supports_reasoning);
        assert_eq!(models[1].supported_efforts, vec!["low"]);
    }

    #[test]
    fn acp_probe_appends_model_the_list_misses() {
        let mut models = vec![model("a", &[])];
        merge_acp_model_probe(&mut models, model("free-text", &["high"]));
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].id, "free-text");
    }

    #[test]
    fn auth_failure_detection_matches_sdk_wording() {
        assert!(is_auth_failure(
            "Copilot list_models failed: RPC error -32603: Request models.list failed with message: Not authenticated. Please authenticate first."
        ));
        assert!(is_auth_failure("NOT AUTHENTICATED"));
        assert!(is_auth_failure(
            "ACP 'session/new' error: jsonrpc(-32000): Authentication required"
        ));
        assert!(is_auth_failure("Please sign in to view account usage"));
        assert!(!is_auth_failure("connection refused"));
        assert!(!is_auth_failure(""));
    }

    #[test]
    fn free_filter_keeps_only_free_models() {
        let free = ProviderModelInfo {
            id: "opencode/free-one".to_string(),
            is_free: true,
            ..Default::default()
        };
        let mut models = vec![model("paid-one", &[]), free, model("paid-two", &[])];
        retain_free_models(&mut models);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "opencode/free-one");
        assert!(models[0].is_free);

        let mut paid_only = vec![model("paid-one", &[])];
        retain_free_models(&mut paid_only);
        assert!(paid_only.is_empty());
    }

    #[test]
    fn model_prefs_caps_reject_oversized_documents() {
        let prefs = UiModelPrefs {
            pinned: (0..513)
                .map(|i| kumo_proto::ModelRef {
                    entry_id: "acp_opencode".to_string(),
                    model_id: format!("m{i}"),
                })
                .collect(),
            ..Default::default()
        };
        let err = validate_model_prefs(&prefs).expect_err("513 pinned must be rejected");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let mut prefs = UiModelPrefs::default();
        prefs.visible
            .insert("acp_opencode".to_string(), vec![" ".to_string()]);
        let err = validate_model_prefs(&prefs).expect_err("blank id must be rejected");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let mut prefs = UiModelPrefs::default();
        prefs.visible.insert(
            "acp_opencode".to_string(),
            (0..1025).map(|i| format!("m{i}")).collect(),
        );
        let err = validate_model_prefs(&prefs).expect_err(">1024 entries must be rejected");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn acp_probe_without_efforts_keeps_list_entry() {
        let mut models = vec![model("a", &["medium"])];
        merge_acp_model_probe(&mut models, model("a", &[]));
        assert_eq!(models[0].supported_efforts, vec!["medium"]);
    }

    #[test]
    fn acp_cache_serves_list_and_efforts_within_ttl_only() {
        let at = Instant::now();
        let mut cache = AcpModelsCache::new();
        let generation = cache.generation();
        let key = ("OpenCode".to_string(), "a".to_string());
        assert!(cache.put_list(generation, "OpenCode", at, &[model("a", &[])]));
        assert!(cache.put_efforts(generation, &key, at, &model("a", &["high"])));

        let fresh = at + Duration::from_secs(30);
        assert_eq!(cache.get_list("OpenCode", fresh).map(|v| v.len()), Some(1));
        assert_eq!(
            cache.get_efforts(&key, fresh).map(|p| p.supported_efforts),
            Some(vec!["high".to_string()])
        );
        // Efforts are keyed per model: another model misses even fresh.
        let other = ("OpenCode".to_string(), "b".to_string());
        assert!(cache.get_efforts(&other, fresh).is_none());

        let stale = at + ACP_MODELS_CACHE_TTL + Duration::from_secs(1);
        assert!(cache.get_list("OpenCode", stale).is_none());
        assert!(cache.get_efforts(&key, stale).is_none());
    }

    #[test]
    fn acp_cache_combined_store_fills_both_caches_atomically() {
        let at = Instant::now();
        let mut cache = AcpModelsCache::new();
        let generation = cache.generation();
        let key = ("OpenCode".to_string(), "a".to_string());
        // One single-spawn probe lands its list + effort entry together.
        assert!(cache.put_list_and_efforts(
            generation,
            "OpenCode",
            at,
            &[model("a", &[])],
            Some(&key),
            Some(&model("a", &["high"]))
        ));
        assert_eq!(cache.get_list("OpenCode", at).map(|v| v.len()), Some(1));
        assert_eq!(
            cache.get_efforts(&key, at).map(|p| p.supported_efforts),
            Some(vec!["high".to_string()])
        );
        // A clear mid-flight rejects the whole combined store, not half.
        let stale = cache.generation();
        cache.clear();
        assert!(!cache.put_list_and_efforts(
            stale,
            "OpenCode",
            at,
            &[model("a", &[])],
            Some(&key),
            Some(&model("a", &["high"]))
        ));
        assert!(cache.get_list("OpenCode", at).is_none());
        assert!(cache.get_efforts(&key, at).is_none());
    }

    #[test]
    fn acp_cache_clear_rejects_in_flight_stores() {
        let at = Instant::now();
        let mut cache = AcpModelsCache::new();
        let generation = cache.generation();
        cache.clear();
        // A fetch that started before the clear must not write back.
        assert!(!cache.put_list(generation, "OpenCode", at, &[model("a", &[])]));
        assert!(cache.get_list("OpenCode", at).is_none());
        // A store under the new generation lands.
        assert!(cache.put_list(cache.generation(), "OpenCode", at, &[model("a", &[])]));
        assert!(cache.get_list("OpenCode", at).is_some());
    }
}
