use std::fmt;

use async_trait::async_trait;
use futures_util::StreamExt;
use kumo_proto::{MessageRole, ProviderKind};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::types::{
    ModelProvider, ProviderError, ProviderRequest, ProviderResult, ProviderStreamChunk,
    ProviderUsage,
};

const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com/v1";
const ANTHROPIC_API_VERSION: &str = "2023-06-01";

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
            client: reqwest::Client::new(),
        }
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
            let err_text = resp.text().await.unwrap_or_default();
            return Err(ProviderError::ApiStatus {
                status: status.as_u16(),
                message: truncate_err(&err_text),
            });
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
        Ok(())
    }
}

/// Build an Anthropic `/v1/messages` JSON payload with `cache_control: ephemeral` on the fixed system prefix.
pub fn build_anthropic_request_body(req: &ProviderRequest) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();

    let flush_tool_results = |messages: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if !pending.is_empty() {
            messages.push(json!({
                "role": "user",
                "content": std::mem::take(pending),
            }));
        }
    };

    for msg in &req.messages {
        match msg.role {
            MessageRole::Tool => {
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": msg.tool_call_id.as_deref().unwrap_or(""),
                    "content": msg.content,
                }));
            }
            MessageRole::User | MessageRole::System => {
                flush_tool_results(&mut messages, &mut pending_tool_results);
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
                flush_tool_results(&mut messages, &mut pending_tool_results);
                if msg.tool_calls.is_empty() {
                    messages.push(json!({
                        "role": "assistant",
                        "content": msg.content,
                    }));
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
                            Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                            other => other.clone(),
                        };
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc.id,
                            "name": tc.name,
                            "input": input,
                        }));
                    }
                    messages.push(json!({
                        "role": "assistant",
                        "content": blocks,
                    }));
                }
            }
        }
    }
    flush_tool_results(&mut messages, &mut pending_tool_results);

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

    body
}

/// Incremental SSE parser for Anthropic Messages API streaming responses.
#[derive(Debug, Default)]
pub struct AnthropicSseParser {
    buffer: String,
    current_event: Option<String>,
    usage: ProviderUsage,
    stop_reason: Option<String>,
    done_emitted: bool,
}

impl AnthropicSseParser {
    pub fn push_bytes(&mut self, bytes: &[u8]) -> ProviderResult<Vec<ProviderStreamChunk>> {
        let text = String::from_utf8_lossy(bytes);
        self.buffer.push_str(&text);

        let mut out = Vec::new();
        while let Some(pos) = self.buffer.find('\n') {
            let line = self.buffer[..pos].trim_end_matches('\r').to_string();
            self.buffer.drain(..=pos);
            self.process_line(&line, &mut out)?;
        }
        Ok(out)
    }

    pub fn finish(&mut self) -> ProviderResult<Vec<ProviderStreamChunk>> {
        let mut out = Vec::new();
        if !self.buffer.trim().is_empty() {
            let line = std::mem::take(&mut self.buffer);
            self.process_line(line.trim_end_matches('\r'), &mut out)?;
        }
        if !self.done_emitted {
            self.done_emitted = true;
            if self.usage != ProviderUsage::default() {
                out.push(ProviderStreamChunk::Usage(self.usage.clone()));
            }
            out.push(ProviderStreamChunk::Done {
                stop_reason: self.stop_reason.take(),
            });
        }
        Ok(out)
    }

    fn process_line(
        &mut self,
        line: &str,
        out: &mut Vec<ProviderStreamChunk>,
    ) -> ProviderResult<()> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            self.current_event = None;
            return Ok(());
        }
        if trimmed.starts_with(':') {
            return Ok(());
        }
        if let Some(ev) = trimmed.strip_prefix("event:") {
            self.current_event = Some(ev.trim().to_string());
            return Ok(());
        }

        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();
        let val: Value = serde_json::from_str(data)
            .map_err(|e| ProviderError::SseParse(format!("invalid anthropic sse json: {e}")))?;

        let ev_type = val
            .get("type")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| self.current_event.clone())
            .unwrap_or_default();

        match ev_type.as_str() {
            "message_start" => {
                if let Some(u) = val.get("message").and_then(|m| m.get("usage")) {
                    self.usage.prompt_tokens = u
                        .get("input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    self.usage.cached_tokens = u
                        .get("cache_read_input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    self.usage.cache_creation_tokens = u
                        .get("cache_creation_input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                }
            }
            "content_block_start" => {
                let index = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if let Some(cb) = val.get("content_block") {
                    if cb.get("type").and_then(|v| v.as_str()) == Some("tool_use") {
                        let id = cb.get("id").and_then(|v| v.as_str()).map(str::to_string);
                        let name = cb.get("name").and_then(|v| v.as_str()).map(str::to_string);
                        out.push(ProviderStreamChunk::ToolCallDelta {
                            index,
                            id,
                            name,
                            arguments_delta: String::new(),
                        });
                    }
                }
            }
            "content_block_delta" => {
                let index = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if let Some(delta) = val.get("delta") {
                    match delta.get("type").and_then(|v| v.as_str()) {
                        Some("text_delta") => {
                            if let Some(text) = delta.get("text").and_then(|v| v.as_str()) {
                                if !text.is_empty() {
                                    out.push(ProviderStreamChunk::TextDelta {
                                        text: text.to_string(),
                                    });
                                }
                            }
                        }
                        Some("input_json_delta") => {
                            if let Some(partial) =
                                delta.get("partial_json").and_then(|v| v.as_str())
                            {
                                out.push(ProviderStreamChunk::ToolCallDelta {
                                    index,
                                    id: None,
                                    name: None,
                                    arguments_delta: partial.to_string(),
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            "message_delta" => {
                if let Some(reason) = val
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(|v| v.as_str())
                {
                    self.stop_reason = Some(reason.to_string());
                }
                if let Some(out_tokens) = val
                    .get("usage")
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(|v| v.as_u64())
                {
                    self.usage.completion_tokens = out_tokens;
                }
            }
            "message_stop" => {
                if !self.done_emitted {
                    self.done_emitted = true;
                    out.push(ProviderStreamChunk::Usage(self.usage.clone()));
                    out.push(ProviderStreamChunk::Done {
                        stop_reason: self.stop_reason.take(),
                    });
                }
            }
            "error" => {
                let msg = val
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("anthropic stream error")
                    .to_string();
                return Err(ProviderError::ApiStatus {
                    status: 500,
                    message: msg,
                });
            }
            _ => {}
        }

        Ok(())
    }
}

fn truncate_err(s: &str) -> String {
    const MAX: usize = 512;
    if s.len() <= MAX {
        s.to_string()
    } else {
        format!("{}...", &s[..MAX])
    }
}
