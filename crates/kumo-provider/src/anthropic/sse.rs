use serde_json::Value;

use crate::types::{ProviderError, ProviderResult, ProviderStreamChunk, ProviderUsage};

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
                    frame = %crate::types::truncate_err(data),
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
