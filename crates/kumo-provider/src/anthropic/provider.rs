use std::fmt;

use async_trait::async_trait;
use futures_util::StreamExt;
use kumo_proto::{MessageRole, ProviderKind, ProviderModelInfo};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::shared_client;
use crate::types::{
    parse_retry_after, truncate_err, ModelProvider, ProviderError, ProviderRequest, ProviderResult,
    ProviderStreamChunk, ToolChoice,
};

use super::sse::AnthropicSseParser;

const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com/v1";
/// Pinned Anthropic wire-protocol version (`anthropic-version` header).
///
/// Retained at `2023-06-01` pending a live-key smoke (GET /v1/models +
/// one POST /v1/messages) run by the lead. A docs-only bump to 2026-10-21
/// was reverted on 2026-12-12 before any live smoke ran (M1): the
/// versioning page lists it as latest and its migration guide drops
/// temperature/top_p/top_k, but an unverified pin would flip every
/// Anthropic rail (direct, TokenHarbor wire, custom proxies) to 400 at
/// once. Do NOT bump this on docs alone: change it only after that live
/// smoke passes (or a breaking response proves the pin stale), and record
/// the smoke result in the commit that changes it.
const ANTHROPIC_API_VERSION: &str = "2023-06-01";
/// Fetch the live model list from `GET {base_url}/models` (Anthropic API).
/// Sends `x-api-key` + `anthropic-version`; mirrors `fetch_openai_models`.
///
/// The Anthropic list is cursor-paginated (`after_id`/`has_more`/`last_id`,
/// default page size 20): page through it with `limit=1000` until the
/// cursor runs out, instead of silently showing only the first page.
pub async fn fetch_anthropic_models(
    base_url: &str,
    api_key: &str,
) -> ProviderResult<Vec<ProviderModelInfo>> {
    let trimmed_base = base_url.trim().trim_end_matches('/');
    let mut models = Vec::new();
    let mut after: Option<String> = None;
    // Safeguard against a misbehaving endpoint that never clears
    // `has_more`: 10 pages x 1000 is far beyond any real catalog.
    for _ in 0..10 {
        let mut url = format!("{trimmed_base}/models?limit=1000");
        if let Some(cursor) = after.as_deref().filter(|s| !s.is_empty()) {
            // The cursor is percent-encoded (m9): a value containing `&` or
            // `=` must not reshape the request. reqwest's `query` builder is
            // feature-gated in this workspace, so the tiny RFC 3986 encoder
            // below does the job instead.
            url.push_str("&after_id=");
            url.push_str(&percent_encode_query_value(cursor));
        }
        let mut builder = shared_client()
            .get(&url)
            .timeout(std::time::Duration::from_secs(25))
            .header("anthropic-version", ANTHROPIC_API_VERSION);
        if !api_key.trim().is_empty() {
            builder = builder.header("x-api-key", api_key.trim());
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
        let (mut page, next) = parse_anthropic_models_page(&body);
        models.append(&mut page);
        match next {
            Some(cursor) if !cursor.is_empty() && after.as_deref() != Some(cursor.as_str()) => {
                after = Some(cursor);
            }
            _ => break,
        }
    }
    Ok(models)
}

/// Percent-encode a query value, keeping only RFC 3986 unreserved
/// characters literal (m9). reqwest's `query` builder is feature-gated in
/// this workspace, so this tiny std-only encoder does the job instead.
pub(super) fn percent_encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Parse one `GET /models` page: the model rows plus the next cursor
/// (`last_id` while `has_more` is set, else None). Pure for tests.
///
/// Capability truth comes from the payload when it carries one:
/// `capabilities.effort.<level>.supported` gates supported efforts per
/// level (not every `max` model supports `xhigh`), `image_input` is the
/// vision signal, and a `thinking` block marks reasoning support.
/// Endpoints without a capabilities block (proxies) keep the static
/// inference. Pricing is never reported by this API, so it stays None.
pub(super) fn parse_anthropic_models_page(
    body: &Value,
) -> (Vec<ProviderModelInfo>, Option<String>) {
    let items = body
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| body.as_array())
        .cloned()
        .unwrap_or_default();
    let mut models = Vec::with_capacity(items.len());
    for item in &items {
        let Some(id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let display_name = item
            .get("display_name")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let context_window = item
            .get("max_input_tokens")
            .or_else(|| item.get("context_window"))
            .or_else(|| item.get("context_length"))
            .and_then(|v| v.as_u64());
        let capabilities = item.get("capabilities");
        let (supported_efforts, default_effort) = anthropic_capability_efforts(capabilities, id);
        let thinking = capabilities
            .and_then(|c| c.get("thinking"))
            .is_some_and(|t| !t.is_null());
        let supports_reasoning = !supported_efforts.is_empty() || thinking;
        // Vision is reported per model (`image_input`); absent means
        // unknown, not true. Client tool use is a Messages API feature
        // every model this catalog serves supports, and the payload
        // carries no generic tools flag, so tools stays reported.
        let supports_vision = capabilities
            .and_then(|c| c.get("image_input"))
            .and_then(|v| v.as_bool());
        models.push(ProviderModelInfo {
            id: id.to_string(),
            display_name,
            is_free: false,
            context_window,
            supported_efforts,
            default_effort,
            price_input_micro_per_mtok: None,
            price_output_micro_per_mtok: None,
            supports_vision,
            supports_tools: Some(true),
            supports_reasoning,
        });
    }
    let next = if body.get("has_more").and_then(|v| v.as_bool()) == Some(true) {
        body.get("last_id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    (models, next)
}

/// Supported/default efforts for one Anthropic model row. When the
/// payload carries `capabilities.effort`, only levels whose
/// `<level>.supported` is true count (and the inferred default applies
/// only when that level is actually supported); otherwise the static
/// per-model inference runs, as before.
fn anthropic_capability_efforts(
    capabilities: Option<&Value>,
    id: &str,
) -> (Vec<String>, Option<String>) {
    let effort = capabilities.and_then(|c| c.get("effort"));
    let Some(effort) = effort.filter(|e| e.is_object()) else {
        return crate::infer_api_model_efforts(id);
    };
    if effort.get("supported").and_then(|v| v.as_bool()) == Some(false) {
        return (Vec::new(), None);
    }
    let supported: Vec<String> = ["low", "medium", "high", "xhigh", "max"]
        .into_iter()
        .filter(|level| {
            effort
                .get(level)
                .and_then(|v| v.get("supported"))
                .and_then(|v| v.as_bool())
                == Some(true)
        })
        .map(str::to_string)
        .collect();
    let (_, inferred_default) = crate::infer_api_model_efforts(id);
    let default_effort = inferred_default.filter(|d| supported.iter().any(|e| e == d));
    (supported, default_effort)
}

/// Anthropic Messages API SSE streaming provider with `cache_control: ephemeral` support.
#[derive(Clone)]
pub struct AnthropicProvider {
    kind: ProviderKind,
    name: String,
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

impl fmt::Debug for AnthropicProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicProvider")
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("base_url", &self.base_url)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl AnthropicProvider {
    pub fn new(api_key: impl Into<String>, base_url: Option<String>) -> Self {
        let base_url = base_url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .unwrap_or(DEFAULT_ANTHROPIC_BASE_URL)
            .trim_end_matches('/')
            .to_string();
        Self {
            kind: ProviderKind::Anthropic,
            name: "anthropic".to_string(),
            base_url,
            api_key: api_key.into(),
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
}

#[async_trait]
impl ModelProvider for AnthropicProvider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn name(&self) -> &str {
        &self.name
    }

    /// The Messages API reports `input_tokens` with prompt cache EXCLUDED
    /// (`input + cache_read + cache_creation` is the real prompt total).
    fn usage_accounting(&self) -> crate::pricing::UsageAccounting {
        crate::pricing::UsageAccounting::ExclusiveCached
    }

    async fn stream_chat(
        &self,
        req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> ProviderResult<()> {
        let url = format!("{}/messages", self.base_url);
        let body = build_anthropic_request_body(&req);

        let mut builder = self
            .client
            .post(&url)
            .header("anthropic-version", ANTHROPIC_API_VERSION);
        // An empty key must not reach the wire as `x-api-key: ""` (m3):
        // some proxies answer an empty header with an opaque 400 instead of
        // the honest auth error.
        if !self.api_key.trim().is_empty() {
            builder = builder.header("x-api-key", self.api_key.trim());
        }
        let resp = builder.json(&body).send().await?;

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

        let mut parser = AnthropicSseParser::default();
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

/// Build an Anthropic `/v1/messages` JSON payload, including the prompt-cache breakpoints
/// (`cache_control: ephemeral`).
///
/// Breakpoints are emitted only when `req.enable_prompt_cache` is set. This builder does not
/// clamp the count itself: it writes the system-prefix marker, the last-tool marker, and one
/// marker per message whose `cache_control` hint is set. `apply_cache_breakpoint` in the memory
/// crate marks exactly one message, so a request built from that context carries three markers —
/// inside Anthropic's cap of four. A caller that hinted several messages would carry that many
/// message markers too; nothing here silently drops or merges them. The message marker follows
/// the block that actually closes the cacheable prefix, so it survives the tool loop: a
/// user/system text block, an assistant text block, the `tool_use` block that ends a
/// tool-calling assistant turn, or the last block of the coalesced `tool_result` turn (the whole
/// batch renders as one user turn).
pub fn build_anthropic_request_body(req: &ProviderRequest) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();
    // A tool-result batch is coalesced into one user turn, so the breakpoint belongs on
    // the last block of that turn rather than on the block that asked for it.
    let mut pending_breakpoint = false;

    let flush_tool_results =
        |messages: &mut Vec<Value>, pending: &mut Vec<Value>, breakpoint: &mut bool| {
            if pending.is_empty() {
                return;
            }
            let mut blocks = std::mem::take(pending);
            if *breakpoint {
                if let Some(last) = blocks.last_mut() {
                    last["cache_control"] = json!({ "type": "ephemeral" });
                }
                *breakpoint = false;
            }
            messages.push(json!({
                "role": "user",
                "content": blocks,
            }));
        };

    for msg in &req.messages {
        match msg.role {
            MessageRole::Tool => {
                // Faz D §4.3: with ephemeral images attached, the
                // tool_result content becomes a block array (text +
                // base64 image); without them it stays the plain
                // string exactly as before.
                let content = if msg.images.is_empty() {
                    json!(msg.content)
                } else {
                    let mut blocks = Vec::with_capacity(msg.images.len() + 1);
                    if !msg.content.is_empty() {
                        blocks.push(json!({
                            "type": "text",
                            "text": msg.content,
                        }));
                    }
                    for image in &msg.images {
                        blocks.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": image.mime,
                                "data": image.data_base64,
                            },
                        }));
                    }
                    Value::Array(blocks)
                };
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": msg.tool_call_id.as_deref().unwrap_or(""),
                    "content": content,
                }));
                if msg.cache_control && req.enable_prompt_cache {
                    pending_breakpoint = true;
                }
            }
            MessageRole::User | MessageRole::System => {
                flush_tool_results(
                    &mut messages,
                    &mut pending_tool_results,
                    &mut pending_breakpoint,
                );
                if msg.cache_control && req.enable_prompt_cache {
                    messages.push(json!({
                        "role": "user",
                        "content": [{
                            "type": "text",
                            "text": msg.content,
                            "cache_control": { "type": "ephemeral" }
                        }],
                    }));
                } else {
                    messages.push(json!({
                        "role": "user",
                        "content": msg.content,
                    }));
                }
            }
            MessageRole::Assistant => {
                flush_tool_results(
                    &mut messages,
                    &mut pending_tool_results,
                    &mut pending_breakpoint,
                );
                if msg.tool_calls.is_empty() {
                    if msg.cache_control && req.enable_prompt_cache {
                        messages.push(json!({
                            "role": "assistant",
                            "content": [{
                                "type": "text",
                                "text": msg.content,
                                "cache_control": { "type": "ephemeral" }
                            }],
                        }));
                    } else {
                        messages.push(json!({
                            "role": "assistant",
                            "content": msg.content,
                        }));
                    }
                } else {
                    let mut blocks = Vec::new();
                    if !msg.content.is_empty() {
                        blocks.push(json!({
                            "type": "text",
                            "text": msg.content,
                        }));
                    }
                    for tc in &msg.tool_calls {
                        let input = match &tc.arguments {
                            Value::String(s) => {
                                serde_json::from_str(s).unwrap_or_else(|_| json!({}))
                            }
                            other => other.clone(),
                        };
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc.id,
                            "name": tc.name,
                            "input": input,
                        }));
                    }
                    // Assistant turns carrying tool calls are the stable part of a tool
                    // loop, so a breakpoint placed there must actually reach the wire.
                    if msg.cache_control && req.enable_prompt_cache {
                        if let Some(last) = blocks.last_mut() {
                            last["cache_control"] = json!({ "type": "ephemeral" });
                        }
                    }
                    messages.push(json!({
                        "role": "assistant",
                        "content": blocks,
                    }));
                }
            }
        }
    }
    flush_tool_results(
        &mut messages,
        &mut pending_tool_results,
        &mut pending_breakpoint,
    );

    let mut body = json!({
        "model": req.model,
        "max_tokens": req.max_tokens.unwrap_or(4096),
        "messages": messages,
        "stream": true,
    });

    if !req.system_prompt.is_empty() {
        if req.enable_prompt_cache {
            body["system"] = json!([{
                "type": "text",
                "text": req.system_prompt,
                "cache_control": { "type": "ephemeral" }
            }]);
        } else {
            body["system"] = json!(req.system_prompt);
        }
    }

    if let Some(temp) = req.temperature {
        // The 2023-06-01 wire accepts sampling parameters, so a caller-set
        // temperature reaches the body (HEAD parity). The reverted
        // 2026-10-21 bump would have required dropping it — that version
        // rejects temperature with 400 — so revisit this line together
        // with any pin bump (see ANTHROPIC_API_VERSION).
        body["temperature"] = json!(temp);
    }

    if let Some(effort) = req
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body["output_config"] = json!({ "effort": effort });
    }

    if !req.tools.is_empty() {
        let len = req.tools.len();
        let tools: Vec<Value> = req
            .tools
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut tool_obj = json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.input_schema,
                });
                if req.enable_prompt_cache && i + 1 == len {
                    tool_obj["cache_control"] = json!({ "type": "ephemeral" });
                }
                tool_obj
            })
            .collect();
        body["tools"] = Value::Array(tools);
    }

    if let Some(choice) = &req.tool_choice {
        body["tool_choice"] = match choice {
            ToolChoice::Auto => json!({ "type": "auto" }),
            ToolChoice::None => json!({ "type": "none" }),
            ToolChoice::Required => json!({ "type": "any" }),
            ToolChoice::Tool { name } => json!({ "type": "tool", "name": name }),
        };
    }

    body
}
