use std::fmt;

use async_trait::async_trait;
use futures_util::StreamExt;
use kumo_proto::{MessageRole, ProviderKind};
use serde_json::{json, Value};

use tokio::sync::mpsc;

use crate::shared_client;
use crate::types::{
    parse_retry_after, truncate_err, ModelProvider, ProviderError, ProviderRequest, ProviderResult,
    ProviderStreamChunk, ToolChoice,
};

use super::sse::OpenAiSseParser;

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

/// Host part of a base URL, lowercased, or `None` when the value does not
/// parse as a URL with a host. This is the same `reqwest::Url` host
/// extraction the vault rail resolution uses
/// (`catalog::openai_rail_keys_for_base`), so scheme (`http://`), explicit
/// port (`:443`), path suffixes and letter case never change which rail a
/// base URL belongs to.
pub(crate) fn base_url_host(base_url: &str) -> Option<String> {
    reqwest::Url::parse(base_url.trim())
        .ok()?
        .host_str()
        .map(|h| h.to_ascii_lowercase())
}

/// Whether `base_url` points at `expected_host` (case-insensitive).
pub(crate) fn base_url_host_is(base_url: &str, expected_host: &str) -> bool {
    base_url_host(base_url).is_some_and(|h| h.eq_ignore_ascii_case(expected_host))
}

/// Extra headers a specific base URL requires, applied by
/// OpenAiCompatProvider::new and by the /models fetch so every call
/// against that rail carries them.
///
/// Cline's rail (https://api.cline.bot/api/v1) needs
/// `X-Response-Format: openai`: without it the non-streaming response comes
/// back wrapped in a legacy data envelope instead of the standard OpenAI
/// shape. Matching is by host (`api.cline.bot`), so a user-typed Cline
/// base with a different scheme, port or path suffix still gets the header
/// while every other OpenAI-compatible endpoint is untouched.
pub(crate) fn base_url_extra_headers(base_url: &str) -> Vec<(String, String)> {
    if base_url_host_is(base_url, "api.cline.bot") {
        vec![("X-Response-Format".to_string(), "openai".to_string())]
    } else {
        Vec::new()
    }
}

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
        // Trim before anything else (same pattern as the Anthropic
        // provider): a user-typed base with surrounding whitespace must
        // store and dial the clean URL, or the /models fetch (which trims)
        // and the chat call (which would not) diverge on the same rail.
        let base_url = base_url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .unwrap_or(DEFAULT_OPENAI_BASE_URL)
            .trim_end_matches('/')
            .to_string();
        let extra_headers = base_url_extra_headers(&base_url);
        Self {
            kind: ProviderKind::OpenAiCompat,
            name: "openai-compat".to_string(),
            base_url,
            api_key: api_key.into(),
            extra_headers,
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
///
/// Prompt-cache breakpoints are deliberately not serialized. The rails this adapter serves
/// (OpenAI, OpenRouter, TokenHarbor, Ollama, DeepSeek, Cline) cache prompt prefixes implicitly,
/// and the explicit breakpoint fields (`prompt_cache_options` / `prompt_cache_breakpoint` on
/// content parts, `prompt_cache_key` on the body) are newer-model / first-party-only additions:
/// sending them unconditionally turns an unknown field into a 400 on strict proxies and drops
/// caching on every rail. `ChatMessage::cache_control` is therefore ignored here: it neither
/// reshapes message content nor adds a field to this body.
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
                // Faz D §4.3: with ephemeral images attached, the tool
                // content becomes a part array (text + image_url data
                // URIs); without them it stays the plain string exactly
                // as before.
                let content = if msg.images.is_empty() {
                    json!(msg.content)
                } else {
                    let mut parts = Vec::with_capacity(msg.images.len() + 1);
                    if !msg.content.is_empty() {
                        parts.push(json!({
                            "type": "text",
                            "text": msg.content,
                        }));
                    }
                    for image in &msg.images {
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": {
                                "url": format!(
                                    "data:{};base64,{}",
                                    image.mime, image.data_base64
                                ),
                            },
                        }));
                    }
                    Value::Array(parts)
                };
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": msg.tool_call_id.as_deref().unwrap_or(""),
                    "content": content,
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
