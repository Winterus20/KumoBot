use std::fmt;

use async_trait::async_trait;
use futures_util::StreamExt;
use kumo_proto::{MessageRole, ProviderKind, ProviderModelInfo};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::shared_client;
use super::types::{
    parse_retry_after, truncate_err, ModelProvider, ProviderError, ProviderRequest, ProviderResult,
    ProviderStreamChunk, ProviderUsage, ToolChoice,
};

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
    fn usage_accounting(&self) -> super::pricing::UsageAccounting {
        super::pricing::UsageAccounting::ExclusiveCached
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

/// Incremental SSE parser for Anthropic Messages API streaming responses.
#[derive(Debug, Default)]
pub struct AnthropicSseParser {
    /// Raw bytes: a complete line may span several TCP reads, and buffering
    /// bytes (not decoded text) keeps multi-byte UTF-8 characters that are
    /// split across reads from being corrupted.
    buffer: Vec<u8>,
    current_event: Option<String>,
    usage: ProviderUsage,
    stop_reason: Option<String>,
    done_emitted: bool,
}

impl AnthropicSseParser {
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
    /// callers must check [`AnthropicSseParser::saw_done`] /
    /// [`AnthropicSseParser::verify_complete`] to detect truncation.
    ///
    /// Accumulated usage is still emitted so a truncated turn keeps its
    /// (already real) token accounting.
    pub fn finish(&mut self) -> ProviderResult<Vec<ProviderStreamChunk>> {
        let mut out = Vec::new();
        let raw = std::mem::take(&mut self.buffer);
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_end_matches('\n').trim_end_matches('\r');
        if !line.trim().is_empty() {
            self.process_line(line, &mut out)?;
        }
        if !self.done_emitted && self.usage != ProviderUsage::default() {
            out.push(ProviderStreamChunk::Usage(self.usage.clone()));
        }
        Ok(out)
    }

    /// Whether the provider sent its `message_stop` sentinel.
    pub fn saw_done(&self) -> bool {
        self.done_emitted
    }

    /// Succeed only if the stream reached `message_stop`; a stream that merely EOFs
    /// is a `TruncatedStream` error so the loop does not persist a half answer.
    pub fn verify_complete(&self) -> ProviderResult<()> {
        if self.done_emitted {
            Ok(())
        } else {
            Err(ProviderError::truncated_stream(
                "anthropic stream ended without message_stop",
            ))
        }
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
        if data.is_empty() {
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
                    "skipping unparseable anthropic sse frame"
                );
                return Ok(());
            }
        };

        let ev_type = val
            .get("type")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| self.current_event.clone())
            .unwrap_or_default();

        match ev_type.as_str() {
            "message_start" => {
                if let Some(u) = val.get("message").and_then(|m| m.get("usage")) {
                    self.usage.prompt_tokens =
                        u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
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
                let inner = val.get("error");
                let msg = inner
                    .and_then(|e| e.get("message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("anthropic stream error")
                    .to_string();
                // Anthropic reports `{"type":"error","error":{"type":"overloaded_error",..}}`.
                let vendor_type = inner
                    .and_then(|e| e.get("type"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                return Err(ProviderError::stream_error(vendor_type, msg));
            }
            _ => {}
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProviderErrorClass, StreamAccumulator};
    use axum::routing::post;
    use axum::Router;
    use kumo_proto::ProviderKind;
    use std::time::Duration;

    fn request_with_tools() -> ProviderRequest {
        ProviderRequest {
            model: "claude-test".into(),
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

    /// A breakpoint on the last tool result must reach the wire. This is the case that
    /// matters during a tool loop, where the stable prefix ends on a tool result rather
    /// than on user text.
    #[test]
    fn cache_breakpoint_on_tool_result_reaches_the_wire() {
        let mut req = request_with_tools();
        req.messages = vec![
            crate::ChatMessage::user("read it"),
            crate::ChatMessage::assistant(
                "",
                vec![kumo_proto::ToolCallDto {
                    id: "call_1".into(),
                    name: "fs_read".into(),
                    arguments: json!({ "path": "a.txt" }),
                }],
            ),
            crate::ChatMessage {
                cache_control: true,
                ..crate::ChatMessage::tool_result("call_1", "contents")
            },
        ];

        let body = build_anthropic_request_body(&req);
        let last = body["messages"].as_array().unwrap().last().unwrap();
        let blocks = last["content"].as_array().unwrap();
        assert_eq!(blocks[0]["type"], "tool_result");
        assert_eq!(
            blocks[0]["cache_control"],
            json!({ "type": "ephemeral" }),
            "tool_result breakpoint was dropped: {last}"
        );
    }

    /// The same for an assistant turn that carries tool calls.
    #[test]
    fn cache_breakpoint_on_assistant_tool_turn_reaches_the_wire() {
        let mut req = request_with_tools();
        req.messages = vec![
            crate::ChatMessage::user("read it"),
            crate::ChatMessage {
                cache_control: true,
                ..crate::ChatMessage::assistant(
                    "reading",
                    vec![kumo_proto::ToolCallDto {
                        id: "call_1".into(),
                        name: "fs_read".into(),
                        arguments: json!({ "path": "a.txt" }),
                    }],
                )
            },
        ];

        let body = build_anthropic_request_body(&req);
        let last = body["messages"].as_array().unwrap().last().unwrap();
        let blocks = last["content"].as_array().unwrap();
        assert_eq!(blocks.last().unwrap()["type"], "tool_use");
        assert_eq!(
            blocks.last().unwrap()["cache_control"],
            json!({ "type": "ephemeral" }),
            "assistant tool_use breakpoint was dropped: {last}"
        );
    }

    #[test]
    fn tool_choice_none_serializes_to_none_on_the_anthropic_wire() {
        let mut req = request_with_tools();
        req.tool_choice = Some(ToolChoice::None);
        let body = build_anthropic_request_body(&req);
        assert_eq!(body["tool_choice"], json!({ "type": "none" }));
    }

    #[test]
    fn tool_choice_variants_serialize_to_anthropic_shapes() {
        let mut req = request_with_tools();
        for (choice, expected) in [
            (ToolChoice::Auto, json!({"type":"auto"})),
            (ToolChoice::Required, json!({"type":"any"})),
            (
                ToolChoice::Tool {
                    name: "fs_read".into(),
                },
                json!({"type":"tool","name":"fs_read"}),
            ),
        ] {
            req.tool_choice = Some(choice);
            let body = build_anthropic_request_body(&req);
            assert_eq!(body["tool_choice"], expected);
        }

        req.tool_choice = None;
        let body = build_anthropic_request_body(&req);
        assert!(body.get("tool_choice").is_none());
    }

    #[test]
    fn stream_without_message_stop_is_reported_as_truncated() {
        let mut parser = AnthropicSseParser::default();
        let mut acc = StreamAccumulator::default();
        let partial = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":7}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"half\"}}\n\n",
        );
        for ev in parser.push_bytes(partial.as_bytes()).unwrap() {
            acc.push(ev);
        }
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }
        assert!(!parser.saw_done());
        assert_eq!(acc.text, "half", "already-emitted deltas stay valid");
        assert_eq!(acc.usage.prompt_tokens, 7, "real usage survives truncation");

        let err = parser.verify_complete().expect_err("must be truncated");
        assert!(matches!(err, ProviderError::TruncatedStream { .. }));
        assert_eq!(err.class(), ProviderErrorClass::Retryable);
    }

    #[test]
    fn garbage_data_line_is_skipped_and_stream_still_completes() {
        let mut parser = AnthropicSseParser::default();
        let mut acc = StreamAccumulator::default();
        let stream = concat!(
            ": ping\n\n",
            "event: message_start\n",
            "data: {not json}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
        for ev in parser.push_bytes(stream.as_bytes()).unwrap() {
            acc.push(ev);
        }
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }
        assert_eq!(acc.text, "ok");
        assert!(parser.verify_complete().is_ok());
    }

    #[test]
    fn message_stop_without_trailing_newline_still_completes() {
        let mut parser = AnthropicSseParser::default();
        let mut acc = StreamAccumulator::default();
        for ev in parser
            .push_bytes(
                b"data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
            )
            .unwrap()
        {
            acc.push(ev);
        }
        // EOF immediately after `message_stop` with no final newline.
        for ev in parser
            .push_bytes(b"data: {\"type\":\"message_stop\"}")
            .unwrap()
        {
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
    fn multibyte_text_split_across_reads_is_not_corrupted() {
        let stream = concat!(
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"şeker ıığ🎉\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
        let mut parser = AnthropicSseParser::default();
        let mut acc = StreamAccumulator::default();
        // Feed one byte at a time so every multi-byte char is split.
        for b in stream.as_bytes() {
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
    fn overloaded_error_frame_is_retryable_not_a_blanket_500() {
        let mut parser = AnthropicSseParser::default();
        let err = parser
            .push_bytes(
                b"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
        assert_eq!(err.class(), ProviderErrorClass::Retryable);
        assert!(err.to_string().contains("Overloaded"));
        assert_eq!(err.status(), None);

        let mut parser = AnthropicSseParser::default();
        let err = parser
            .push_bytes(
                b"data: {\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\"message\":\"slow down\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
    }

    #[tokio::test]
    async fn http_429_with_retry_after_header_is_rate_limited_end_to_end() {
        let app = Router::new().route(
            "/v1/messages",
            post(|| async {
                (
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", "2")],
                    r#"{"type":"error","error":{"type":"rate_limit_error","message":"Number of requests exceeded"}}"#,
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let provider = AnthropicProvider::new("sk-test", Some(format!("http://{addr}/v1")));
        assert_eq!(provider.kind(), ProviderKind::Anthropic);
        let (tx, _rx) = mpsc::channel(8);
        let err = provider
            .stream_chat(request_with_tools(), tx)
            .await
            .expect_err("429 must fail");

        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
        assert_eq!(err.retry_after(), Some(Duration::from_secs(2)));
        assert_eq!(err.status(), Some(429));
        assert!(
            err.to_string().contains("Number of requests exceeded"),
            "message must be preserved, got: {err}"
        );

        server_task.abort();
    }

    #[tokio::test]
    async fn http_400_with_context_length_body_is_context_overflow_end_to_end() {
        let app = Router::new().route(
            "/v1/messages",
            post(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 250000 tokens > 200000 maximum"}}"#,
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let provider = AnthropicProvider::new("sk-test", Some(format!("http://{addr}/v1")));
        let (tx, _rx) = mpsc::channel(8);
        let err = provider
            .stream_chat(request_with_tools(), tx)
            .await
            .expect_err("400 must fail");

        assert_eq!(err.class(), ProviderErrorClass::ContextOverflow);
        assert_eq!(err.status(), Some(400));
        assert_eq!(err.retry_after(), None);

        server_task.abort();
    }
}
