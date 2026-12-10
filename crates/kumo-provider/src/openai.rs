use std::fmt;

use async_trait::async_trait;
use futures_util::StreamExt;
use kumo_proto::{MessageRole, ProviderKind, ProviderModelInfo};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::types::{
    parse_retry_after, truncate_err, ModelProvider, ProviderError, ProviderRequest, ProviderResult,
    ProviderStreamChunk, ProviderUsage, ToolChoice,
};
use super::{shared_client, MODELS_TIMEOUT};

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

/// OpenAI-compatible Chat Completions SSE streaming provider (OpenAI, OpenRouter, TokenHarbor, Ollama, DeepSeek).
#[derive(Clone)]
pub struct OpenAiCompatProvider {
    kind: ProviderKind,
    name: String,
    base_url: String,
    api_key: String,
    extra_headers: Vec<(String, String)>,
    send_stream_options: bool,
    client: reqwest::Client,
}

impl fmt::Debug for OpenAiCompatProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatProvider")
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("base_url", &self.base_url)
            .field("api_key", &"[REDACTED]")
            .field("send_stream_options", &self.send_stream_options)
            .finish()
    }
}

impl OpenAiCompatProvider {
    pub fn new(api_key: impl Into<String>, base_url: Option<String>) -> Self {
        let base_url = base_url
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_OPENAI_BASE_URL.to_string())
            .trim_end_matches('/')
            .to_string();
        Self {
            kind: ProviderKind::OpenAiCompat,
            name: "openai-compat".to_string(),
            base_url,
            api_key: api_key.into(),
            extra_headers: Vec::new(),
            send_stream_options: true,
            // Cloning a `reqwest::Client` shares the underlying connection pool.
            client: shared_client().clone(),
        }
    }

    /// Replace the HTTP client (primarily for tests that need a custom timeout).
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
    }

    pub fn with_kind(mut self, kind: ProviderKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn with_header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra_headers.push((key.into(), value.into()));
        self
    }

    pub fn with_stream_options(mut self, enabled: bool) -> Self {
        self.send_stream_options = enabled;
        self
    }
}

#[async_trait]
impl ModelProvider for OpenAiCompatProvider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn name(&self) -> &str {
        &self.name
    }

    async fn stream_chat(
        &self,
        req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> ProviderResult<()> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = build_openai_request_body(&req, self.send_stream_options);

        let mut builder = self.client.post(&url).json(&body);
        if !self.api_key.is_empty() {
            builder = builder.bearer_auth(&self.api_key);
        }
        for (k, v) in &self.extra_headers {
            builder = builder.header(k, v);
        }

        let resp = builder.send().await?;
        let status = resp.status();
        if !status.is_success() {
            // Read `Retry-After` before consuming the body: `text()` moves `resp`.
            let retry_after = parse_retry_after(resp.headers());
            let err_text = resp.text().await.unwrap_or_default();
            return Err(ProviderError::from_http_status(
                status.as_u16(),
                truncate_err(&err_text),
                retry_after,
            ));
        }

        let mut parser = OpenAiSseParser::default();
        let mut byte_stream = resp.bytes_stream();
        while let Some(item) = byte_stream.next().await {
            let bytes = item?;
            for chunk in parser.push_bytes(&bytes)? {
                if tx.send(chunk).await.is_err() {
                    return Err(ProviderError::ChannelClosed);
                }
            }
        }
        for chunk in parser.finish()? {
            if tx.send(chunk).await.is_err() {
                return Err(ProviderError::ChannelClosed);
            }
        }
        parser.verify_complete()?;
        Ok(())
    }
}

/// Build the OpenAI-compatible `/chat/completions` JSON payload.
pub fn build_openai_request_body(req: &ProviderRequest, send_stream_options: bool) -> Value {
    let mut messages = Vec::new();
    if !req.system_prompt.is_empty() {
        messages.push(json!({
            "role": "system",
            "content": req.system_prompt,
        }));
    }

    for msg in &req.messages {
        match msg.role {
            MessageRole::System => {
                messages.push(json!({
                    "role": "system",
                    "content": msg.content,
                }));
            }
            MessageRole::User => {
                messages.push(json!({
                    "role": "user",
                    "content": msg.content,
                }));
            }
            MessageRole::Assistant => {
                if msg.tool_calls.is_empty() {
                    messages.push(json!({
                        "role": "assistant",
                        "content": msg.content,
                    }));
                } else {
                    let tcs: Vec<Value> = msg
                        .tool_calls
                        .iter()
                        .map(|tc| {
                            let args_str = match &tc.arguments {
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            };
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": args_str,
                                }
                            })
                        })
                        .collect();
                    let content_val = if msg.content.is_empty() {
                        Value::Null
                    } else {
                        Value::String(msg.content.clone())
                    };
                    messages.push(json!({
                        "role": "assistant",
                        "content": content_val,
                        "tool_calls": tcs,
                    }));
                }
            }
            MessageRole::Tool => {
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": msg.tool_call_id.as_deref().unwrap_or(""),
                    "content": msg.content,
                }));
            }
        }
    }

    let mut body = json!({
        "model": req.model,
        "messages": messages,
        "stream": true,
    });

    if send_stream_options {
        body["stream_options"] = json!({ "include_usage": true });
    }
    if let Some(max_tokens) = req.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(temp) = req.temperature {
        body["temperature"] = json!(temp);
    }
    if let Some(effort) = req
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body["reasoning_effort"] = json!(effort);
    }
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.input_schema,
                    }
                })
            })
            .collect();
        body["tools"] = Value::Array(tools);
    }

    if let Some(choice) = &req.tool_choice {
        body["tool_choice"] = match choice {
            ToolChoice::Auto => json!("auto"),
            ToolChoice::None => json!("none"),
            ToolChoice::Required => json!("required"),
            ToolChoice::Tool { name } => json!({
                "type": "function",
                "function": { "name": name },
            }),
        };
    }

    body
}

/// Incremental SSE parser for OpenAI-compatible streaming responses.
#[derive(Debug, Default)]
pub struct OpenAiSseParser {
    /// Raw bytes: a complete line may span several TCP reads, and buffering
    /// bytes (not decoded text) keeps multi-byte UTF-8 characters that are
    /// split across reads from being corrupted.
    buffer: Vec<u8>,
    done_emitted: bool,
    last_stop_reason: Option<String>,
    usage: ProviderUsage,
}

impl OpenAiSseParser {
    pub fn push_bytes(&mut self, bytes: &[u8]) -> ProviderResult<Vec<ProviderStreamChunk>> {
        self.buffer.extend_from_slice(bytes);

        let mut out = Vec::new();
        while let Some(pos) = self.buffer.iter().position(|b| *b == b'\n') {
            let raw: Vec<u8> = self.buffer.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw);
            self.process_line(line.trim_end_matches('\n').trim_end_matches('\r'), &mut out)?;
        }
        Ok(out)
    }

    /// Flush any buffered final line. Never fabricates a `Done` chunk:
    /// callers must check [`OpenAiSseParser::saw_done`] /
    /// [`OpenAiSseParser::verify_complete`] to detect truncation.
    pub fn finish(&mut self) -> ProviderResult<Vec<ProviderStreamChunk>> {
        let mut out = Vec::new();
        let raw = std::mem::take(&mut self.buffer);
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_end_matches('\n').trim_end_matches('\r');
        if !line.trim().is_empty() {
            self.process_line(line, &mut out)?;
        }
        Ok(out)
    }

    /// Whether the provider sent its `[DONE]` sentinel.
    pub fn saw_done(&self) -> bool {
        self.done_emitted
    }

    /// Succeed only if the stream reached `[DONE]`; a stream that merely EOFs
    /// is a `TruncatedStream` error so the loop does not persist a half answer.
    pub fn verify_complete(&self) -> ProviderResult<()> {
        if self.done_emitted {
            Ok(())
        } else {
            Err(ProviderError::truncated_stream(
                "openai-compat stream ended without [DONE]",
            ))
        }
    }

    fn process_line(
        &mut self,
        line: &str,
        out: &mut Vec<ProviderStreamChunk>,
    ) -> ProviderResult<()> {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            return Ok(());
        }

        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();
        if data.is_empty() {
            return Ok(());
        }

        if data == "[DONE]" {
            if !self.done_emitted {
                self.done_emitted = true;
                out.push(ProviderStreamChunk::Done {
                    stop_reason: self.last_stop_reason.take(),
                });
            }
            return Ok(());
        }

        // Tolerate keepalives and vendor garbage: log and skip, rather than
        // aborting a turn that may still complete normally.
        let val: Value = match serde_json::from_str(data) {
            Ok(val) => val,
            Err(err) => {
                tracing::debug!(
                    error = %err,
                    frame = %super::types::truncate_err(data),
                    "skipping unparseable openai-compat sse frame"
                );
                return Ok(());
            }
        };

        if let Some(err) = val.get("error").filter(|e| !e.is_null()) {
            // Some compat servers send `{"error":"plain string"}`.
            if let Some(msg) = err.as_str() {
                return Err(ProviderError::stream_error(
                    val.get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    msg,
                ));
            }
            let msg = err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("stream error")
                .to_string();
            let vendor_type = err
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let vendor_code = err.get("code").and_then(|v| v.as_str());
            let error = ProviderError::stream_error(vendor_type, msg);
            return Err(match vendor_code {
                Some(code) => error.with_vendor_code(code),
                None => error,
            });
        }

        if let Some(usage_val) = val.get("usage").filter(|u| !u.is_null()) {
            // Some compat servers stream partial usage objects; only overwrite the
            // fields this frame actually reports, then emit a full snapshot.
            if let Some(v) = usage_val.get("prompt_tokens").and_then(|v| v.as_u64()) {
                self.usage.prompt_tokens = v;
            }
            if let Some(v) = usage_val.get("completion_tokens").and_then(|v| v.as_u64()) {
                self.usage.completion_tokens = v;
            }
            if let Some(v) = usage_val
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .and_then(|v| v.as_u64())
                .or_else(|| usage_val.get("cached_tokens").and_then(|v| v.as_u64()))
            {
                self.usage.cached_tokens = v;
            }
            out.push(ProviderStreamChunk::Usage(self.usage.clone()));
        }

        if let Some(choice) = val.get("choices").and_then(|c| c.get(0)) {
            if let Some(delta) = choice.get("delta") {
                if let Some(text) = delta.get("content").and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        out.push(ProviderStreamChunk::TextDelta {
                            text: text.to_string(),
                        });
                    }
                }
                if let Some(tcs) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tcs {
                        let index = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        let id = tc.get("id").and_then(|v| v.as_str()).map(str::to_string);
                        let func = tc.get("function");
                        let name = func
                            .and_then(|f| f.get("name"))
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        let arguments_delta = func
                            .and_then(|f| f.get("arguments"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        out.push(ProviderStreamChunk::ToolCallDelta {
                            index,
                            id,
                            name,
                            arguments_delta,
                        });
                    }
                }
            }
            if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
                self.last_stop_reason = Some(reason.to_string());
            }
        }

        Ok(())
    }
}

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
    let micro = if per_token {
        price * 1e12
    } else {
        price * 1e6
    };
    Some(micro.round() as u64)
}

/// Pricing as reported by the endpoint (OpenRouter-style `pricing` object
/// with per-token strings, or flat per-MTok/per-token fields). Unreported
/// pricing stays `None` — never estimated.
fn extract_pricing_micro(item: &Value) -> (Option<u64>, Option<u64>) {
    if let Some(pricing) = item.get("pricing") {
        let input = ["prompt", "input", "input_price", "price_input"]
            .iter()
            .find_map(|key| pricing.get(*key).and_then(|v| price_to_micro_per_mtok(v, true)));
        let output = ["completion", "output", "output_price", "price_output"]
            .iter()
            .find_map(|key| pricing.get(*key).and_then(|v| price_to_micro_per_mtok(v, true)));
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
        direct(&["price_input_per_mtok", "input_price_per_mtok", "input_cost_per_token"]),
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
fn extract_openai_capabilities(
    item: &Value,
    supported_efforts: &[String],
) -> (Option<bool>, Option<bool>, bool) {
    let supports_vision =
        extract_capability_bool(item, &["vision", "supports_vision", "image_input"]).or_else(|| {
            item.pointer("/architecture/input_modalities")
                .or_else(|| item.get("modalities"))
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().any(|m| m.as_str() == Some("image")))
        });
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
    let items = body
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| body.as_array())
        .cloned()
        .unwrap_or_default();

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProviderErrorClass, StreamAccumulator};
    use serde_json::json;

    fn request_with_tools() -> ProviderRequest {
        ProviderRequest {
            model: "gpt-test".into(),
            system_prompt: "Fixed".into(),
            messages: vec![crate::ChatMessage::user("hi")],
            tools: vec![crate::ChatToolDef {
                name: "fs_read".into(),
                description: "Read a file".into(),
                input_schema: json!({"type": "object"}),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn extract_pricing_and_capabilities_from_openrouter_shape() {
        let item = json!({
            "id": "x/y",
            "pricing": {"prompt": "0.000003", "completion": "0.000015"},
            "architecture": {"input_modalities": ["text", "image"]},
            "supported_parameters": ["tools", "temperature"]
        });
        let (input, output) = extract_pricing_micro(&item);
        assert_eq!(input, Some(3_000_000));
        assert_eq!(output, Some(15_000_000));
        let (vision, tools, reasoning) =
            extract_openai_capabilities(&item, &["high".to_string()]);
        assert_eq!(vision, Some(true));
        assert_eq!(tools, Some(true));
        assert!(reasoning);
    }

    #[test]
    fn tool_choice_none_serializes_to_none_on_the_openai_wire() {
        let mut req = request_with_tools();
        req.tool_choice = Some(ToolChoice::None);
        let body = build_openai_request_body(&req, true);
        assert_eq!(body["tool_choice"], json!("none"));
    }

    #[test]
    fn tool_choice_variants_serialize_to_openai_shapes() {
        let mut req = request_with_tools();
        for (choice, expected) in [
            (ToolChoice::Auto, json!("auto")),
            (ToolChoice::Required, json!("required")),
            (
                ToolChoice::Tool {
                    name: "fs_read".into(),
                },
                json!({"type":"function","function":{"name":"fs_read"}}),
            ),
        ] {
            req.tool_choice = Some(choice);
            let body = build_openai_request_body(&req, true);
            assert_eq!(body["tool_choice"], expected);
        }

        // Absent when None so providers with a strict schema are unaffected.
        req.tool_choice = None;
        let body = build_openai_request_body(&req, true);
        assert!(body.get("tool_choice").is_none());
    }

    #[test]
    fn stream_without_done_sentinel_is_reported_as_truncated() {
        let mut parser = OpenAiSseParser::default();
        let mut acc = StreamAccumulator::default();
        for ev in parser
            .push_bytes(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n")
            .unwrap()
        {
            acc.push(ev);
        }
        // EOF with no `[DONE]`: finish() must not fabricate a Done chunk.
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }
        assert!(!parser.saw_done());
        assert_eq!(acc.text, "Hel", "already-emitted deltas stay valid");
        assert_eq!(acc.stop_reason, None);

        let err = parser.verify_complete().expect_err("must be truncated");
        assert!(matches!(err, ProviderError::TruncatedStream { .. }));
        assert_eq!(err.class(), ProviderErrorClass::Retryable);
    }

    #[test]
    fn stream_with_done_sentinel_verifies_complete() {
        let mut parser = OpenAiSseParser::default();
        let chunks = parser
            .push_bytes(
                b"data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            )
            .unwrap();
        assert_eq!(chunks.len(), 2);
        assert!(matches!(
            chunks[1],
            ProviderStreamChunk::Done { ref stop_reason } if stop_reason.as_deref() == Some("stop")
        ));
        assert!(parser.saw_done());
        assert!(parser.verify_complete().is_ok());
    }

    #[test]
    fn garbage_data_line_is_skipped_and_stream_still_completes() {
        let mut parser = OpenAiSseParser::default();
        let mut acc = StreamAccumulator::default();
        let stream = concat!(
            ": keepalive\n\n",
            "data: not-json-at-all\n\n",
            "data: {\"unexpected\":true}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"still \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"fine\"}}]}\n\n",
            "data: [DONE]\n\n",
        );
        for ev in parser.push_bytes(stream.as_bytes()).unwrap() {
            acc.push(ev);
        }
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }
        assert_eq!(acc.text, "still fine");
        assert!(parser.verify_complete().is_ok());
    }

    #[test]
    fn done_sentinel_without_trailing_newline_still_completes() {
        let mut parser = OpenAiSseParser::default();
        let mut acc = StreamAccumulator::default();
        for ev in parser
            .push_bytes(b"data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n")
            .unwrap()
        {
            acc.push(ev);
        }
        // EOF immediately after `[DONE]` with no final newline.
        for ev in parser.push_bytes(b"data: [DONE]").unwrap() {
            acc.push(ev);
        }
        assert!(
            !parser.saw_done(),
            "no newline yet, so the frame is still buffered"
        );
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }
        assert_eq!(acc.text, "ok");
        assert!(parser.saw_done());
        assert!(parser.verify_complete().is_ok());
    }

    #[test]
    fn partial_usage_frames_accumulate_field_wise() {
        let mut parser = OpenAiSseParser::default();
        let mut acc = StreamAccumulator::default();
        let stream = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}],\"usage\":{\"prompt_tokens_details\":{\"cached_tokens\":64}}}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":25}}\n\n",
            "data: [DONE]\n\n",
        );
        for ev in parser.push_bytes(stream.as_bytes()).unwrap() {
            acc.push(ev);
        }
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }
        // The second (final) frame omits cache details; the first frame's value survives.
        assert_eq!(
            acc.usage,
            ProviderUsage {
                prompt_tokens: 100,
                completion_tokens: 25,
                cached_tokens: 64,
                cache_creation_tokens: 0,
            }
        );
    }

    #[test]
    fn multibyte_text_split_across_reads_is_not_corrupted() {
        let stream =
            "data: {\"choices\":[{\"delta\":{\"content\":\"şeker ıığ🎉\"}}]}\n\ndata: [DONE]\n\n";
        let bytes = stream.as_bytes();
        let mut parser = OpenAiSseParser::default();
        let mut acc = StreamAccumulator::default();
        // Feed one byte at a time so every multi-byte char is split.
        for b in bytes {
            for ev in parser.push_bytes(std::slice::from_ref(b)).unwrap() {
                acc.push(ev);
            }
        }
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }
        assert_eq!(acc.text, "şeker ıığ🎉");
        assert!(parser.verify_complete().is_ok());
    }

    #[test]
    fn in_band_error_frames_keep_their_vendor_class() {
        let mut parser = OpenAiSseParser::default();
        let err = parser
            .push_bytes(
                b"data: {\"error\":{\"message\":\"Rate limit reached\",\"type\":\"requests\",\"code\":\"rate_limit_exceeded\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
        assert!(err.to_string().contains("Rate limit reached"));
        assert_eq!(err.status(), None);

        let mut parser = OpenAiSseParser::default();
        let err = parser
            .push_bytes(
                b"data: {\"error\":{\"message\":\"The server is overloaded\",\"type\":\"server_error\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
        assert_eq!(err.class(), ProviderErrorClass::Retryable);
    }

    #[tokio::test]
    async fn http_stream_that_closes_early_fails_with_truncated_stream() {
        use axum::routing::post;
        use axum::Router;

        // A well-formed SSE prefix whose socket closes before `data: [DONE]`.
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                (
                    [("content-type", "text/event-stream")],
                    "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let provider = OpenAiCompatProvider::new("sk-test", Some(format!("http://{addr}/v1")));
        let (tx, mut rx) = mpsc::channel(8);
        let err = provider
            .stream_chat(request_with_tools(), tx)
            .await
            .expect_err("missing [DONE] must fail the turn");
        assert!(matches!(err, ProviderError::TruncatedStream { .. }));
        assert_eq!(err.class(), ProviderErrorClass::Retryable);

        // The deltas that arrived before EOF are still delivered to the consumer.
        let mut acc = StreamAccumulator::default();
        while let Ok(chunk) = rx.try_recv() {
            acc.push(chunk);
        }
        assert_eq!(acc.text, "partial");

        server_task.abort();
    }

    #[tokio::test]
    async fn stalled_stream_errors_out_instead_of_hanging() {
        use axum::routing::post;
        use axum::Router;
        use std::time::Duration;

        // Emit one delta then never finish the body: with `read_timeout` the client
        // must surface an error rather than blocking the turn indefinitely.
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                let first = futures_util::stream::once(async {
                    Ok::<_, std::io::Error>(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"tick\"}}]}\n\n",
                    )
                });
                let stalled = futures_util::stream::once(std::future::pending::<
                    Result<&'static str, std::io::Error>,
                >());
                (
                    [("content-type", "text/event-stream")],
                    axum::body::Body::from_stream(futures_util::StreamExt::boxed(
                        first.chain(stalled),
                    )),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = reqwest::Client::builder()
            .read_timeout(Duration::from_millis(250))
            .build()
            .unwrap();
        let provider = OpenAiCompatProvider::new("sk-test", Some(format!("http://{addr}/v1")))
            .with_client(client);

        let (tx, _rx) = mpsc::channel(8);
        let outcome = tokio::time::timeout(
            Duration::from_secs(15),
            provider.stream_chat(request_with_tools(), tx),
        )
        .await
        .expect("the call must not hang past its read timeout");

        let err = outcome.expect_err("a stalled stream must fail");
        match &err {
            ProviderError::Http(http) => {
                assert!(http.is_timeout(), "expected a timeout error, got {http:?}");
            }
            other => panic!("expected an http timeout error, got {other:?}"),
        }
        assert_eq!(err.class(), ProviderErrorClass::Retryable);

        server_task.abort();
    }

    #[tokio::test]
    async fn http_429_with_retry_after_header_is_rate_limited_end_to_end() {
        use axum::routing::post;
        use axum::Router;
        use std::time::Duration;

        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                (
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", "2")],
                    r#"{"error":{"message":"Rate limit reached for requests","type":"requests"}}"#,
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let provider = OpenAiCompatProvider::new("sk-test", Some(format!("http://{addr}/v1")));
        let (tx, _rx) = mpsc::channel(8);
        let err = provider
            .stream_chat(request_with_tools(), tx)
            .await
            .expect_err("429 must fail");

        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
        assert_eq!(err.retry_after(), Some(Duration::from_secs(2)));
        assert_eq!(err.status(), Some(429));
        assert!(
            err.to_string().contains("Rate limit reached"),
            "message must be preserved, got: {err}"
        );

        server_task.abort();
    }
}
