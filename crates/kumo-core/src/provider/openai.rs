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

const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

/// OpenAI-compatible Chat Completions SSE streaming provider (OpenAI, OpenRouter, Ollama, DeepSeek).
#[derive(Clone)]
pub struct OpenAiCompatProvider {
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
            name: "openai-compat".to_string(),
            base_url,
            api_key: api_key.into(),
            extra_headers: Vec::new(),
            send_stream_options: true,
            client: reqwest::Client::new(),
        }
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
        ProviderKind::OpenAiCompat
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
            let err_text = resp.text().await.unwrap_or_default();
            return Err(ProviderError::ApiStatus {
                status: status.as_u16(),
                message: truncate_err(&err_text),
            });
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

    body
}

/// Incremental SSE parser for OpenAI-compatible streaming responses.
#[derive(Debug, Default)]
pub struct OpenAiSseParser {
    buffer: String,
    done_emitted: bool,
    last_stop_reason: Option<String>,
}

impl OpenAiSseParser {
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
            out.push(ProviderStreamChunk::Done {
                stop_reason: self.last_stop_reason.take(),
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
        if trimmed.is_empty() || trimmed.starts_with(':') {
            return Ok(());
        }

        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();

        if data == "[DONE]" {
            if !self.done_emitted {
                self.done_emitted = true;
                out.push(ProviderStreamChunk::Done {
                    stop_reason: self.last_stop_reason.take(),
                });
            }
            return Ok(());
        }

        let val: Value = serde_json::from_str(data)
            .map_err(|e| ProviderError::SseParse(format!("invalid openai sse json: {e}")))?;

        if let Some(err) = val.get("error") {
            let msg = err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("stream error")
                .to_string();
            return Err(ProviderError::ApiStatus {
                status: 500,
                message: msg,
            });
        }

        if let Some(usage_val) = val.get("usage").filter(|u| !u.is_null()) {
            let prompt_tokens = usage_val
                .get("prompt_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let completion_tokens = usage_val
                .get("completion_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let cached_tokens = usage_val
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .and_then(|v| v.as_u64())
                .or_else(|| usage_val.get("cached_tokens").and_then(|v| v.as_u64()))
                .unwrap_or(0);
            out.push(ProviderStreamChunk::Usage(ProviderUsage {
                prompt_tokens,
                completion_tokens,
                cached_tokens,
                cache_creation_tokens: 0,
            }));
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

fn truncate_err(s: &str) -> String {
    const MAX: usize = 512;
    if s.len() <= MAX {
        s.to_string()
    } else {
        format!("{}...", &s[..MAX])
    }
}
