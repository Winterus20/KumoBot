use serde_json::Value;

use crate::types::{ProviderError, ProviderResult, ProviderStreamChunk, ProviderUsage};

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
                    frame = %crate::types::truncate_err(data),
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
