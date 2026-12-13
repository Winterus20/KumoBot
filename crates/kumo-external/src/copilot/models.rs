use std::collections::HashSet;
use std::time::Duration;

use kumo_proto::ProviderModelInfo;
use serde_json::Value;

use crate::{ExternalError, ExternalResult};

/// The runtime routes turns on its own when no model is pinned. That pseudo-model
/// is absent from the CAPI catalog (it has no capabilities or pricing), yet it is
/// the only selection guaranteed to resolve for every account tier, so every
/// Copilot listing leads with it.
pub(super) fn with_auto_model(mut models: Vec<ProviderModelInfo>) -> Vec<ProviderModelInfo> {
    models.retain(|m| !m.id.eq_ignore_ascii_case("auto"));
    models.insert(
        0,
        ProviderModelInfo {
            id: "auto".to_string(),
            display_name: Some("Auto (Copilot routing)".to_string()),
            // Routing target varies per turn, so pricing and capability claims
            // are deliberately left unknown rather than inherited from one model.
            is_free: false,
            context_window: None,
            supported_efforts: Vec::new(),
            default_effort: None,
            ..Default::default()
        },
    );
    models
}

/// GitHub installation tokens (`ghs_...`) are refused by the Copilot API,
/// so they must never enter the HTTP catalogue chain. This mirrors the
/// `gh auth token` rejection on the provider login path: the same token
/// shape is skipped here instead of being sent to CAPI for a 401/403.
pub(super) fn is_ghs_installation_token(token: &str) -> bool {
    token.trim().starts_with("ghs_")
}

const COPILOT_CAPI_MODELS_URL: &str = "https://api.githubcopilot.com/models";

pub(crate) fn parse_copilot_capi_models(body: &Value) -> Vec<ProviderModelInfo> {
    let items = body
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| body.as_array())
        .cloned()
        .unwrap_or_default();

    let mut seen = HashSet::new();
    let mut models = Vec::new();

    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if id.starts_with("copilot-search-") || id.ends_with("-utility") {
            continue;
        }
        if let Some(kind) = item.pointer("/capabilities/type").and_then(|v| v.as_str()) {
            if !kind.eq_ignore_ascii_case("chat") {
                continue;
            }
        }
        if let Some(policy_state) = item.pointer("/policy/state").and_then(|v| v.as_str()) {
            if policy_state.eq_ignore_ascii_case("disabled") {
                continue;
            }
        }
        // Entitlement filter, mirroring what the SDK runtime's own
        // `models.list` applies: a model the account may not pick is not
        // offered. Only an explicit `false` drops the model; when the
        // field is absent the catalogue keeps its previous behaviour.
        if let Some(false) = item.get("model_picker_enabled").and_then(|v| v.as_bool()) {
            continue;
        }
        if !seen.insert(id.to_string()) {
            continue;
        }

        let display_name = item
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let context_window = item
            .pointer("/capabilities/limits/max_context_window_tokens")
            .and_then(|v| v.as_u64());
        let is_free = item
            .pointer("/billing/multiplier")
            .and_then(|v| v.as_f64())
            .map(|m| m == 0.0)
            .unwrap_or(false);

        let mut supported_efforts = Vec::new();
        // reasoning_effort arrives as a list, a scalar level, or a bare bool
        // across catalogue generations; accept all three, plus the separate
        // thinking flag the SDK path honours.
        let mut reasoning_flag = false;
        match item.pointer("/capabilities/supports/reasoning_effort") {
            Some(Value::Array(arr)) => {
                for val in arr {
                    let Some(raw) = val.as_str() else {
                        continue;
                    };
                    let normalized = raw.trim().to_ascii_lowercase();
                    if !normalized.is_empty() && !supported_efforts.contains(&normalized) {
                        supported_efforts.push(normalized);
                    }
                }
            }
            Some(Value::Bool(enabled)) => reasoning_flag = *enabled,
            Some(Value::String(raw)) => {
                let normalized = raw.trim().to_ascii_lowercase();
                if !normalized.is_empty() {
                    supported_efforts.push(normalized);
                }
            }
            _ => {}
        }
        if item
            .pointer("/capabilities/supports/thinking")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            reasoning_flag = true;
        }

        let default_effort = item
            .pointer("/capabilities/supports/default_reasoning_effort")
            .or_else(|| item.get("default_reasoning_effort"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let supports_vision = item
            .pointer("/capabilities/supports/vision")
            .and_then(|v| v.as_bool());
        let supports_tools = item
            .pointer("/capabilities/supports/toolCalls")
            .or_else(|| item.pointer("/capabilities/supports/tool_calls"))
            .and_then(|v| v.as_bool());
        let supports_reasoning =
            reasoning_flag || !supported_efforts.is_empty() || default_effort.is_some();

        models.push(ProviderModelInfo {
            id: id.to_string(),
            display_name,
            is_free,
            context_window,
            supported_efforts,
            default_effort,
            price_input_micro_per_mtok: None,
            price_output_micro_per_mtok: None,
            supports_vision,
            supports_tools,
            supports_reasoning,
        });
    }

    models
}

pub(super) async fn fetch_copilot_capi_models(
    token: &str,
) -> ExternalResult<Vec<ProviderModelInfo>> {
    // Defence in depth for the catalogue chain (the token resolver in
    // `manager.rs` already skips these): an installation token would only
    // earn a 401/403 from CAPI, which must not mask the SDK fallback.
    if is_ghs_installation_token(token) {
        return Err(ExternalError::ProcessFailed {
            code: None,
            message:
                "Copilot CAPI /models skipped: ghs_ installation tokens are rejected by the Copilot API"
                    .to_string(),
        });
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("Copilot CAPI client init failed: {e}"),
        })?;

    let resp = client
        .get(COPILOT_CAPI_MODELS_URL)
        .bearer_auth(token.trim())
        .header("Copilot-Integration-Id", "copilot-developer-cli")
        .header("Accept", "application/json")
        .header("User-Agent", "KumoBot/0.1")
        .send()
        .await
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("Copilot CAPI /models request failed: {e}"),
        })?;

    let status = resp.status();
    if !status.is_success() {
        let body_text = resp.text().await.unwrap_or_default();
        return Err(ExternalError::ProcessFailed {
            code: Some(i32::from(status.as_u16())),
            message: format!(
                "Copilot CAPI /models HTTP {}: {}",
                status.as_u16(),
                body_text
            ),
        });
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("Copilot CAPI /models invalid JSON: {e}"),
        })?;

    Ok(parse_copilot_capi_models(&body))
}
