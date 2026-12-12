use kumo_proto::ProviderModelInfo;
use serde_json::Value;

use crate::types::{parse_retry_after, truncate_err, ProviderError, ProviderResult};
use crate::{shared_client, MODELS_TIMEOUT};

use super::provider::{base_url_extra_headers, base_url_host_is};

fn sort_api_efforts_canonical(efforts: &mut Vec<String>) {
    const ORDER: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];
    efforts.sort_by_key(|e| {
        ORDER
            .iter()
            .position(|known| known.eq_ignore_ascii_case(e))
            .unwrap_or(ORDER.len())
    });
    efforts.dedup();
}

fn extract_effort_array(value: Option<&Value>) -> Option<Vec<String>> {
    let arr = value?.as_array()?;
    let mut out = Vec::new();
    for item in arr {
        let Some(raw) = item.as_str() else {
            continue;
        };
        let normalized = raw.trim().to_ascii_lowercase();
        if !normalized.is_empty() && normalized != "default" && !out.contains(&normalized) {
            out.push(normalized);
        }
    }
    if out.is_empty() {
        None
    } else {
        sort_api_efforts_canonical(&mut out);
        Some(out)
    }
}

fn extract_default_effort(item: &Value) -> Option<String> {
    let containers = [Some(item), item.get("capabilities"), item.get("reasoning")];
    for container in containers.into_iter().flatten() {
        for key in ["default_reasoning_effort", "default_effort"] {
            if let Some(val) = container
                .get(key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(val.to_ascii_lowercase());
            }
        }
    }
    None
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// Infer supported reasoning effort tiers for API-served models when `/v1/models` omits explicit capabilities.
pub fn infer_api_model_efforts(model_id: &str) -> (Vec<String>, Option<String>) {
    let lower = model_id.trim().to_ascii_lowercase();
    let bare = lower.rsplit('/').next().unwrap_or(&lower);
    let (stem, tag) = match bare.split_once(':') {
        Some((s, t)) => (s, t),
        None => (bare, ""),
    };
    let has_thinking_tag = tag.contains("thinking") || tag.contains("reason");

    let non_reasoning = stem == "gpt-4"
        || stem == "gpt-4-turbo"
        || contains_any(
            stem,
            &[
                "embedding",
                "whisper",
                "tts",
                "dall-e",
                "moderation",
                "rerank",
                "o1-mini",
                "o1-preview",
                "gpt-4o",
                "gpt-4.1",
                "gpt-4-",
                "gpt-3.5",
                "claude-3-5",
                "claude-3.5",
                "claude-3-haiku",
                "claude-3-sonnet",
                "claude-3-opus",
                "deepseek-chat",
                "orchestrator",
                "image",
            ],
        );
    if non_reasoning && !has_thinking_tag {
        return (Vec::new(), None);
    }

    let make = |levels: &[&str], default: &str| {
        (
            levels.iter().map(|s| (*s).to_string()).collect(),
            Some(default.to_string()),
        )
    };

    if contains_any(
        stem,
        &[
            "claude-opus-4-6",
            "claude-opus-4.6",
            "claude-opus-5",
            "claude-fable",
        ],
    ) {
        return make(&["low", "medium", "high", "xhigh", "max"], "high");
    }

    if contains_any(
        stem,
        &[
            "claude-opus-4-5",
            "claude-opus-4.5",
            "claude-sonnet-4-6",
            "claude-sonnet-4.6",
            "claude-sonnet-4-5",
            "claude-sonnet-4.5",
            "claude-sonnet-5",
            "claude-sonnet-4",
            "claude-opus-4",
            "claude-haiku-4-5",
            "claude-haiku-4.5",
            "claude-3-7-sonnet",
            "claude-3.7-sonnet",
        ],
    ) {
        return make(&["low", "medium", "high", "max"], "high");
    }

    if contains_any(stem, &["gpt-5.2", "gpt-5.3", "gpt-5.4", "gpt-5-pro"])
        || (stem.contains("gpt-5") && stem.contains("codex"))
    {
        return make(&["low", "medium", "high", "xhigh"], "medium");
    }

    if stem.contains("gpt-5") {
        return make(&["minimal", "low", "medium", "high"], "medium");
    }

    if stem.starts_with("o1") || stem.starts_with("o3") || stem.starts_with("o4-mini") {
        return make(&["low", "medium", "high"], "medium");
    }

    if contains_any(
        stem,
        &["gemini-2.5-pro", "gemini-2.5-flash", "gemini-3", "gemini-4"],
    ) {
        return make(&["low", "medium", "high"], "medium");
    }

    if contains_any(
        stem,
        &[
            "deepseek-r1",
            "deepseek-reasoner",
            "deepseek-v3.2",
            "deepseek-v4",
            "qwq",
            "qwen3-max",
            "qwen3.5",
            "grok-3-mini",
            "grok-4",
            "kimi-k2-thinking",
            "kimi-k2.5",
            "glm-4.5",
            "glm-4.6",
            "glm-4.7",
            "glm-5",
            "minimax-m2",
            "-thinking",
            "-reasoning",
        ],
    ) || (stem.contains("qwen3") && stem.contains("thinking"))
        || has_thinking_tag
    {
        return make(&["low", "medium", "high"], "medium");
    }

    (Vec::new(), None)
}

fn extract_openai_model_efforts(item: &Value, model_id: &str) -> (Vec<String>, Option<String>) {
    let containers = [Some(item), item.get("capabilities"), item.get("reasoning")];
    for container in containers.into_iter().flatten() {
        for key in [
            "supported_reasoning_efforts",
            "supported_efforts",
            "reasoning_efforts",
            "effort_levels",
            "efforts",
        ] {
            if let Some(efforts) = extract_effort_array(container.get(key)) {
                let default_effort = extract_default_effort(item);
                return (efforts, default_effort);
            }
        }
    }

    let explicitly_disabled = item.get("reasoning").and_then(|v| v.as_bool()) == Some(false)
        || item.get("supports_reasoning").and_then(|v| v.as_bool()) == Some(false)
        || item
            .pointer("/capabilities/reasoning")
            .and_then(|v| v.as_bool())
            == Some(false);
    if explicitly_disabled {
        return (Vec::new(), None);
    }

    let (inferred, inferred_default) = infer_api_model_efforts(model_id);
    if !inferred.is_empty() {
        return (inferred, inferred_default);
    }

    let has_reasoning_param = item
        .get("supported_parameters")
        .and_then(|v| v.as_array())
        .is_some_and(|params| {
            params.iter().any(|p| {
                p.as_str().is_some_and(|s| {
                    s.eq_ignore_ascii_case("reasoning_effort")
                        || s.eq_ignore_ascii_case("reasoning")
                })
            })
        });
    let explicitly_enabled = item.get("reasoning").and_then(|v| v.as_bool()) == Some(true)
        || item.get("supports_reasoning").and_then(|v| v.as_bool()) == Some(true)
        || item
            .pointer("/capabilities/reasoning")
            .and_then(|v| v.as_bool())
            == Some(true);

    if has_reasoning_param || explicitly_enabled {
        return (
            vec!["low".to_string(), "medium".to_string(), "high".to_string()],
            extract_default_effort(item).or_else(|| Some("medium".to_string())),
        );
    }

    (Vec::new(), None)
}

fn price_to_micro_per_mtok(value: &Value, per_token: bool) -> Option<u64> {
    let price = value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))?;
    if !price.is_finite() || price < 0.0 {
        return None;
    }
    // Per-token USD -> micro-USD per 1M tokens: x1e6 tokens x1e6 micro/USD.
    let micro = if per_token { price * 1e12 } else { price * 1e6 };
    Some(micro.round() as u64)
}

/// Pricing as reported by the endpoint (OpenRouter-style `pricing` object
/// with per-token strings, or flat per-MTok/per-token fields). Unreported
/// pricing stays `None` — never estimated.
pub(crate) fn extract_pricing_micro(item: &Value) -> (Option<u64>, Option<u64>) {
    if let Some(pricing) = item.get("pricing") {
        let input = ["prompt", "input", "input_price", "price_input"]
            .iter()
            .find_map(|key| {
                pricing
                    .get(*key)
                    .and_then(|v| price_to_micro_per_mtok(v, true))
            });
        let output = ["completion", "output", "output_price", "price_output"]
            .iter()
            .find_map(|key| {
                pricing
                    .get(*key)
                    .and_then(|v| price_to_micro_per_mtok(v, true))
            });
        if input.is_some() || output.is_some() {
            return (input, output);
        }
    }
    let direct = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            let per_token = key.ends_with("_per_token");
            item.get(*key)
                .and_then(|v| price_to_micro_per_mtok(v, per_token))
        })
    };
    (
        direct(&[
            "price_input_per_mtok",
            "input_price_per_mtok",
            "input_cost_per_token",
        ]),
        direct(&[
            "price_output_per_mtok",
            "output_price_per_mtok",
            "output_cost_per_token",
        ]),
    )
}

fn extract_capability_bool(item: &Value, keys: &[&str]) -> Option<bool> {
    for container in [Some(item), item.get("capabilities")] {
        let Some(container) = container else { continue };
        for key in keys {
            if let Some(value) = container.get(*key).and_then(|v| v.as_bool()) {
                return Some(value);
            }
        }
    }
    None
}

/// Vision/tools/reasoning as reported by the endpoint: explicit booleans
/// first, then modality/parameter lists (OpenRouter), then the derived
/// effort tiers for reasoning. Unreported stays `None` (unknown).
pub(crate) fn extract_openai_capabilities(
    item: &Value,
    supported_efforts: &[String],
) -> (Option<bool>, Option<bool>, bool) {
    let supports_vision =
        extract_capability_bool(item, &["vision", "supports_vision", "image_input"]).or_else(
            || {
                item.pointer("/architecture/input_modalities")
                    .or_else(|| item.get("modalities"))
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().any(|m| m.as_str() == Some("image")))
            },
        );
    let supports_tools =
        extract_capability_bool(item, &["tools", "tool_use", "supports_tools", "tool_calls"])
            .or_else(|| {
                item.get("supported_parameters")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().any(|p| p.as_str() == Some("tools")))
            });
    let supports_reasoning =
        extract_capability_bool(item, &["reasoning", "thinking", "supports_reasoning"])
            .unwrap_or(!supported_efforts.is_empty());
    (supports_vision, supports_tools, supports_reasoning)
}

/// Host that identifies the CommandCode rail, matched the same way the
/// vault resolves rail keys: by `reqwest::Url` host, so scheme, port, path
/// suffix and case variants of the same rail all match.
const COMMANDCODE_HOST: &str = "api.commandcode.ai";

/// Whether `base_url` points at the CommandCode rail (host-based; see
/// [`COMMANDCODE_HOST`]).
pub(crate) fn is_commandcode_rail(base_url: &str) -> bool {
    base_url_host_is(base_url, COMMANDCODE_HOST)
}

/// Whether one endpoint string names the chat endpoint: a whole path
/// segment equal to `chat` (case-insensitive), so `/chat/completions` and
/// bare `chat` count but `/chat-embeddings` and `/chatter` do not. A query
/// or fragment suffix is ignored.
fn endpoint_is_chat_endpoint(endpoint: &str) -> bool {
    let lower = endpoint.trim().to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or("");
    path.split('/').any(|segment| segment.trim() == "chat")
}

/// Whether a model item advertises a chat endpoint.
///
/// CommandCode's provider rail tags every model with `supported_endpoints`
/// (e.g. /chat/completions, /responses, /messages); its Claude models answer
/// only on /messages and return 400 on the /chat/completions wire this
/// provider speaks. An item whose supported_endpoints is absent, null, an
/// empty list, or an unreadable shape is kept as "unknown": the field is
/// absent on every other rail, and hiding models on a schema drift would
/// be worse than listing one the chat call then rejects. Matching is
/// segment-based (see [`endpoint_is_chat_endpoint`]), so `/chat-embeddings`
/// does not count as chat.
pub(crate) fn item_supports_chat_endpoint(item: &Value) -> bool {
    match item.get("supported_endpoints") {
        None | Some(Value::Null) => true,
        Some(Value::Array(endpoints)) if endpoints.is_empty() => true,
        Some(Value::Array(endpoints)) => endpoints
            .iter()
            .any(|e| e.as_str().is_some_and(endpoint_is_chat_endpoint)),
        Some(Value::String(endpoint)) => endpoint_is_chat_endpoint(endpoint),
        Some(_) => true,
    }
}

/// Extract the model rows from a `GET /models` response body.
///
/// The standard shape is a `data[]` envelope; a bare top-level array is
/// also accepted (some compat endpoints return it). Anything else — a
/// missing envelope, `data` that is not an array, an error-shaped body —
/// is an error, never a silently empty list: a malformed 200 must not be
/// indistinguishable from a legitimately empty catalog (`data: []` still
/// parses to an empty list).
pub(crate) fn extract_models_items(body: &Value) -> ProviderResult<Vec<Value>> {
    if let Some(data) = body.get("data") {
        return data
            .as_array()
            .cloned()
            .ok_or_else(|| ProviderError::ApiStatus {
                status: 200,
                message: "unexpected /models response: `data` field is not an array".to_string(),
            });
    }
    if let Some(items) = body.as_array() {
        return Ok(items.clone());
    }
    Err(ProviderError::ApiStatus {
        status: 200,
        message: "unexpected /models response: missing `data[]` envelope".to_string(),
    })
}

/// Fetch model list from an OpenAI-compatible `GET {base_url}/models` endpoint.
pub async fn fetch_openai_models(
    base_url: &str,
    api_key: &str,
) -> ProviderResult<Vec<ProviderModelInfo>> {
    let trimmed_base = base_url.trim().trim_end_matches('/');
    let url = format!("{trimmed_base}/models");
    let mut builder = shared_client().get(&url).timeout(MODELS_TIMEOUT);
    if !api_key.trim().is_empty() {
        builder = builder.bearer_auth(api_key.trim());
    }
    for (key, value) in base_url_extra_headers(trimmed_base) {
        builder = builder.header(key, value);
    }
    let resp = builder.send().await?;
    let status = resp.status();
    if !status.is_success() {
        let retry_after = parse_retry_after(resp.headers());
        let err_text = resp.text().await.unwrap_or_default();
        return Err(ProviderError::from_http_status(
            status.as_u16(),
            truncate_err(&err_text),
            retry_after,
        ));
    }
    let body: Value = resp.json().await?;
    let items = extract_models_items(&body)?;

    // CommandCode rail only: keep models that advertise a chat endpoint
    // (see item_supports_chat_endpoint). Other rails are unaffected.
    let commandcode_rail = is_commandcode_rail(trimmed_base);
    let mut models = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if commandcode_rail && !item_supports_chat_endpoint(&item) {
            continue;
        }
        let display_name = item
            .get("name")
            .or_else(|| item.get("display_name"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let context_window = item
            .get("context_length")
            .or_else(|| item.get("context_window"))
            .and_then(|v| v.as_u64());
        let is_free = id.ends_with(":free")
            || item
                .get("is_free")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        let (supported_efforts, default_effort) = extract_openai_model_efforts(&item, id);
        let (price_input_micro_per_mtok, price_output_micro_per_mtok) =
            extract_pricing_micro(&item);
        let (supports_vision, supports_tools, supports_reasoning) =
            extract_openai_capabilities(&item, &supported_efforts);
        models.push(ProviderModelInfo {
            id: id.to_string(),
            display_name,
            is_free,
            context_window,
            supported_efforts,
            default_effort,
            price_input_micro_per_mtok,
            price_output_micro_per_mtok,
            supports_vision,
            supports_tools,
            supports_reasoning,
        });
    }
    Ok(models)
}
