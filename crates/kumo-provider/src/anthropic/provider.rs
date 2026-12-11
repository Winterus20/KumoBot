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
const ANTHROPIC_API_VERSION: &str = "2023-06-01";
/// Fetch the live model list from `GET {base_url}/models` (Anthropic API).
/// Sends `x-api-key` + `anthropic-version`; mirrors `fetch_openai_models`.
pub async fn fetch_anthropic_models(
    base_url: &str,
    api_key: &str,
) -> ProviderResult<Vec<ProviderModelInfo>> {
    let trimmed_base = base_url.trim().trim_end_matches('/');
    let url = format!("{trimmed_base}/models");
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
            .get("display_name")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let context_window = item
            .get("max_input_tokens")
            .or_else(|| item.get("context_window"))
            .or_else(|| item.get("context_length"))
            .and_then(|v| v.as_u64());
        let (supported_efforts, default_effort) = crate::infer_api_model_efforts(id);
        let supports_reasoning = !supported_efforts.is_empty();
        models.push(ProviderModelInfo {
            id: id.to_string(),
            display_name,
            is_free: false,
            context_window,
            supported_efforts,
            default_effort,
            // The Anthropic /models catalog serves only multimodal,
            // tool-capable Claude models; pricing is never reported here.
            price_input_micro_per_mtok: None,
            price_output_micro_per_mtok: None,
            supports_vision: Some(true),
            supports_tools: Some(true),
            supports_reasoning,
        });
    }
    Ok(models)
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
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_ANTHROPIC_BASE_URL.to_string())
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

        let resp = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_API_VERSION)
            .json(&body)
            .send()
            .await?;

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

/// Build an Anthropic `/v1/messages` JSON payload with `cache_control: ephemeral` on the fixed system prefix.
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
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": msg.tool_call_id.as_deref().unwrap_or(""),
                    "content": msg.content,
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
