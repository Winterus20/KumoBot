use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use kumo_proto::{
    AcpPreset, ProviderCatalogEntry, ProviderInstallRequest, ProviderInstallResponse, ProviderKind,
    ProviderLoginPhase, ProviderLoginRequest, ProviderLoginResponse, ProviderModelInfo,
    ProviderTestRequest, ProviderTestResponse,
};
use kumo_provider::{
    build_provider_catalog, fetch_anthropic_models, fetch_openai_models, find_first_secret,
    resolve_models_base_url, vault_candidates_for_provider,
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
            let mut models = state
                .external_agents
                .list_acp_models(preset, None)
                .await
                .map_err(|e| provider_setup_error(e.to_string()))?;
            if let Some(model_id) = requested {
                match state
                    .external_agents
                    .probe_acp_model_efforts(preset, None, &model_id)
                    .await
                {
                    Ok(probe) => merge_acp_model_probe(&mut models, probe),
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            model = %model_id,
                            "ACP effort probe failed; returning the unprobed model list"
                        );
                    }
                }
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
            Ok(Json(resp))
        }
        ProviderKind::CopilotSdk => {
            let resp = state.external_agents.test_copilot().await;
            Ok(Json(resp))
        }
    }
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
    fn acp_probe_without_efforts_keeps_list_entry() {
        let mut models = vec![model("a", &["medium"])];
        merge_acp_model_probe(&mut models, model("a", &[]));
        assert_eq!(models[0].supported_efforts, vec!["medium"]);
    }
}
