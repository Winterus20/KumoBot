use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;
use kumo_proto::{MessageRole, ProviderKind, ToolCallDto};
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::mpsc;

/// Errors returned by stateless `ModelProvider` adapters.
#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("http transport error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("provider api returned status {status}: {message}")]
    ApiStatus { status: u16, message: String },
    #[error("provider rate limited (status {status}): {message}")]
    RateLimited {
        status: u16,
        message: String,
        retry_after: Option<Duration>,
    },
    #[error("provider context window exceeded (status {status}): {message}")]
    ContextOverflow { status: u16, message: String },
    /// Error frame delivered in-band inside an otherwise healthy SSE stream.
    #[error("provider stream error ({vendor_type}): {message}")]
    StreamError {
        vendor_type: String,
        vendor_code: Option<String>,
        message: String,
    },
    /// The stream ended before the provider's completion sentinel
    /// (`[DONE]` for OpenAI-compat, `message_stop` for Anthropic).
    #[error("provider stream truncated: {message}")]
    TruncatedStream { message: String },
    #[error("sse parse error: {0}")]
    SseParse(String),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("stream receiver dropped")]
    ChannelClosed,
    #[error("mock provider script error: {0}")]
    MockError(String),
    #[error("external agent error: {0}")]
    External(String),
}

/// Actionable classification of a [`ProviderError`] so the agent loop can
/// decide between retrying, backing off, compacting context, or failing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderErrorClass {
    /// Transient failure (timeout, connection reset, 408/409/5xx, truncated stream).
    /// Safe to retry with backoff.
    Retryable,
    /// Provider asked us to slow down (HTTP 429). Honor [`ProviderError::retry_after`].
    RateLimited,
    /// Prompt exceeded the model context window; retrying the same payload cannot help.
    ContextOverflow,
    /// Credentials were rejected; retrying will not help.
    Auth,
    /// Deterministic failure; retrying the identical request will not help.
    Terminal,
}

impl ProviderErrorClass {
    /// True when the loop may retry the same request without changing it.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Retryable | Self::RateLimited)
    }
}

/// Case-insensitive phrasings providers use for "your prompt is too long".
const CONTEXT_OVERFLOW_MARKERS: &[&str] = &[
    "context_length_exceeded",
    "context length exceeded",
    "prompt is too long",
    "maximum context length",
    "too many tokens",
    "input length and max_tokens exceed",
    "request_too_large",
    "exceeds the maximum number of tokens",
];

pub(crate) fn is_context_overflow(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    CONTEXT_OVERFLOW_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
}

fn classify_status(status: u16, message: &str) -> ProviderErrorClass {
    match status {
        429 => ProviderErrorClass::RateLimited,
        408 | 409 => ProviderErrorClass::Retryable,
        401 | 403 => ProviderErrorClass::Auth,
        400 => {
            if is_context_overflow(message) {
                ProviderErrorClass::ContextOverflow
            } else {
                ProviderErrorClass::Terminal
            }
        }
        500..=599 => ProviderErrorClass::Retryable,
        _ => ProviderErrorClass::Terminal,
    }
}

/// Classify a vendor error `type`/`code` string (OpenAI or Anthropic in-band frames,
/// or a 200-with-error body) into a [`ProviderErrorClass`].
pub(crate) fn classify_vendor_error(vendor_type: &str, message: &str) -> ProviderErrorClass {
    let kind = vendor_type.trim().to_ascii_lowercase();
    if is_context_overflow(&kind) || is_context_overflow(message) {
        return ProviderErrorClass::ContextOverflow;
    }
    match kind.as_str() {
        "rate_limit_error" | "rate_limit_exceeded" | "rate_limited" | "too_many_requests" => {
            ProviderErrorClass::RateLimited
        }
        "overloaded_error"
        | "server_error"
        | "api_error"
        | "internal_error"
        | "internal_server_error"
        | "timeout_error"
        | "service_unavailable"
        | "unavailable"
        | "server_is_overloaded" => ProviderErrorClass::Retryable,
        "authentication_error" | "permission_error" | "invalid_api_key" | "unauthorized" => {
            ProviderErrorClass::Auth
        }
        "insufficient_quota" | "billing_hard_limit_reached" => ProviderErrorClass::Terminal,
        "" => {
            // No vendor type: fall back to message phrasing.
            let lower = message.to_ascii_lowercase();
            if lower.contains("rate limit") || lower.contains("too many requests") {
                ProviderErrorClass::RateLimited
            } else if lower.contains("overloaded") || lower.contains("temporarily unavailable") {
                ProviderErrorClass::Retryable
            } else {
                ProviderErrorClass::Terminal
            }
        }
        _ => ProviderErrorClass::Terminal,
    }
}

/// Like [`classify_vendor_error`] but probes both the vendor `type` and `code`
/// (OpenAI puts the useful signal in `code` *or* `type`) and keeps the most
/// actionable non-terminal classification.
pub(crate) fn classify_vendor_error_fields(
    vendor_type: &str,
    vendor_code: Option<&str>,
    message: &str,
) -> ProviderErrorClass {
    let primary = classify_vendor_error(vendor_type, message);
    if primary != ProviderErrorClass::Terminal {
        return primary;
    }
    vendor_code
        .map(|code| classify_vendor_error(code, message))
        .filter(|class| *class != ProviderErrorClass::Terminal)
        .unwrap_or(primary)
}

impl ProviderError {
    /// Actionable class the agent loop should branch on.
    pub fn class(&self) -> ProviderErrorClass {
        match self {
            ProviderError::Http(err) => {
                if err.is_timeout() || err.is_connect() || err.is_request() || err.is_body() {
                    ProviderErrorClass::Retryable
                } else {
                    ProviderErrorClass::Terminal
                }
            }
            ProviderError::ApiStatus { status, message } => classify_status(*status, message),
            ProviderError::RateLimited { .. } => ProviderErrorClass::RateLimited,
            ProviderError::ContextOverflow { .. } => ProviderErrorClass::ContextOverflow,
            ProviderError::StreamError {
                vendor_type,
                vendor_code,
                message,
            } => classify_vendor_error_fields(vendor_type, vendor_code.as_deref(), message),
            ProviderError::TruncatedStream { .. } => ProviderErrorClass::Retryable,
            ProviderError::SseParse(_) => ProviderErrorClass::Retryable,
            ProviderError::Json(_) => ProviderErrorClass::Terminal,
            ProviderError::ChannelClosed => ProviderErrorClass::Terminal,
            ProviderError::MockError(_) => ProviderErrorClass::Terminal,
            ProviderError::External(_) => ProviderErrorClass::Terminal,
        }
    }

    /// Server-requested backoff, when the provider supplied one (`Retry-After`).
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            ProviderError::RateLimited { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    /// HTTP status when the failure came from a status code or in-band frame
    /// that carried one. In-band stream errors typically have none.
    pub fn status(&self) -> Option<u16> {
        match self {
            ProviderError::ApiStatus { status, .. }
            | ProviderError::RateLimited { status, .. }
            | ProviderError::ContextOverflow { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Build the richest error variant for a non-2xx HTTP response.
    /// `message` should already be truncated, `retry_after` parsed from the header.
    pub fn from_http_status(
        status: u16,
        message: impl Into<String>,
        retry_after: Option<Duration>,
    ) -> Self {
        let message = message.into();
        match classify_status(status, &message) {
            ProviderErrorClass::RateLimited => ProviderError::RateLimited {
                status,
                message,
                retry_after,
            },
            ProviderErrorClass::ContextOverflow => {
                ProviderError::ContextOverflow { status, message }
            }
            _ => ProviderError::ApiStatus { status, message },
        }
    }

    /// Build an error for an in-band vendor error frame, preserving the vendor type.
    /// Attach the vendor `code` with [`ProviderError::with_vendor_code`] when distinct.
    pub fn stream_error(vendor_type: impl Into<String>, message: impl Into<String>) -> Self {
        ProviderError::StreamError {
            vendor_type: vendor_type.into(),
            vendor_code: None,
            message: message.into(),
        }
    }

    /// Preserve the vendor's machine-readable `code` alongside the error type.
    pub fn with_vendor_code(mut self, code: impl Into<String>) -> Self {
        if let ProviderError::StreamError { vendor_code, .. } = &mut self {
            *vendor_code = Some(code.into());
        }
        self
    }

    pub fn truncated_stream(message: impl Into<String>) -> Self {
        ProviderError::TruncatedStream {
            message: message.into(),
        }
    }
}

/// Parse a `Retry-After` header (delta-seconds or HTTP-date).
/// Returns `None` when absent or unparseable so the caller can apply its own backoff.
pub(crate) fn parse_retry_after(headers: &HeaderMap) -> Option<Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    parse_retry_after_value(raw)
}

pub(crate) fn parse_retry_after_value(raw: &str) -> Option<Duration> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(secs) = raw.parse::<u64>() {
        return Some(Duration::from_secs(secs));
    }
    if let Ok(secs) = raw.parse::<f64>() {
        if secs.is_finite() && secs >= 0.0 {
            return Some(Duration::from_secs_f64(secs));
        }
        return None;
    }
    let when = chrono::DateTime::parse_from_rfc2822(raw)
        .map(|dt| dt.with_timezone(&chrono::Utc))
        .ok()
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(raw, "%a, %d %b %Y %H:%M:%S GMT")
                .map(|ndt| ndt.and_utc())
                .ok()
        })?;
    let delta = when - chrono::Utc::now();
    Some(delta.to_std().unwrap_or(Duration::ZERO))
}

/// Char-boundary-safe truncation for provider error bodies.
pub(crate) fn truncate_err(s: &str) -> String {
    const MAX: usize = 512;
    if s.len() <= MAX {
        return s.to_string();
    }
    let mut end = MAX;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

pub type ProviderResult<T> = Result<T, ProviderError>;

/// Message item passed into `ModelProvider::stream_chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallDto>,
    pub tool_call_id: Option<String>,
    /// Optional explicit prompt-cache breakpoint hint.
    #[serde(default)]
    pub cache_control: bool,
}

impl ChatMessage {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            cache_control: false,
        }
    }

    pub fn assistant(content: impl Into<String>, tool_calls: Vec<ToolCallDto>) -> Self {
        Self {
            role: MessageRole::Assistant,
            content: content.into(),
            tool_calls,
            tool_call_id: None,
            cache_control: false,
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            cache_control: false,
        }
    }

    pub fn system_update(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            cache_control: false,
        }
    }
}

/// Tool schema sent to an LLM provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

/// Token telemetry reported by a provider for a completion turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    pub cache_creation_tokens: u64,
}

/// Tool selection strategy sent to an LLM provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    Auto,
    None,
    Required,
    Tool { name: String },
}

/// Stateless completion request passed to `ModelProvider::stream_chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderRequest {
    pub model: String,
    /// Fixed system prompt prefix (kept static for prompt cache hits).
    pub system_prompt: String,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub tools: Vec<ChatToolDef>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    #[serde(default = "default_true")]
    pub enable_prompt_cache: bool,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    /// Constrain tool use for this turn; `None` leaves the provider default.
    #[serde(default)]
    pub tool_choice: Option<ToolChoice>,
}

fn default_true() -> bool {
    true
}

impl Default for ProviderRequest {
    fn default() -> Self {
        Self {
            model: String::new(),
            system_prompt: String::new(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_tokens: None,
            temperature: None,
            enable_prompt_cache: true,
            reasoning_effort: None,
            tool_choice: None,
        }
    }
}

/// Normalized streaming event emitted by any `ModelProvider`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ProviderStreamChunk {
    TextDelta {
        text: String,
    },
    ToolCallDelta {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments_delta: String,
    },
    Usage(ProviderUsage),
    Done {
        stop_reason: Option<String>,
    },
}

/// Helper to assemble `ProviderStreamChunk` items into a complete assistant response.
#[derive(Debug, Default)]
pub struct StreamAccumulator {
    pub text: String,
    tool_builders: BTreeMap<usize, ToolCallBuilder>,
    pub usage: ProviderUsage,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Default)]
struct ToolCallBuilder {
    id: String,
    name: String,
    arguments_raw: String,
}

impl StreamAccumulator {
    pub fn push(&mut self, chunk: ProviderStreamChunk) {
        match chunk {
            ProviderStreamChunk::TextDelta { text } => {
                self.text.push_str(&text);
            }
            ProviderStreamChunk::ToolCallDelta {
                index,
                id,
                name,
                arguments_delta,
            } => {
                let entry = self.tool_builders.entry(index).or_default();
                if let Some(id) = id {
                    if !id.is_empty() {
                        entry.id = id;
                    }
                }
                if let Some(name) = name {
                    if !name.is_empty() {
                        entry.name.push_str(&name);
                    }
                }
                if !arguments_delta.is_empty() {
                    entry.arguments_raw.push_str(&arguments_delta);
                }
            }
            ProviderStreamChunk::Usage(u) => {
                // Each `Usage` chunk is a complete snapshot of the provider's accounting
                // for the turn so far (adapters accumulate partial updates internally).
                // Last-wins, so an explicit final `0` can correct an earlier estimate.
                self.usage = u;
            }
            ProviderStreamChunk::Done { stop_reason } => {
                if stop_reason.is_some() {
                    self.stop_reason = stop_reason;
                }
            }
        }
    }

    pub fn into_tool_calls(self) -> Vec<ToolCallDto> {
        self.tool_builders
            .into_iter()
            .map(|(idx, b)| {
                let id = if b.id.is_empty() {
                    format!("call_{idx}")
                } else {
                    b.id
                };
                let arguments = if b.arguments_raw.trim().is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_str(&b.arguments_raw)
                        .unwrap_or_else(|_| serde_json::Value::String(b.arguments_raw.clone()))
                };
                ToolCallDto {
                    id,
                    name: b.name,
                    arguments,
                }
            })
            .collect()
    }
}

/// Stateless async interface implemented by OpenAI-compat, Anthropic, and Mock providers.
#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    fn name(&self) -> &str;

    /// How this provider's wire protocol counts `prompt_tokens` relative to prompt cache.
    ///
    /// Defaults to the OpenAI-compatible convention (`prompt_tokens` includes cache reads);
    /// [`AnthropicProvider`](crate::AnthropicProvider) overrides it because the
    /// Messages API reports `input_tokens` with cache excluded.
    fn usage_accounting(&self) -> super::pricing::UsageAccounting {
        super::pricing::UsageAccounting::InclusiveCached
    }

    async fn stream_chat(
        &self,
        req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> ProviderResult<()>;
}

/// Pluggable external tool provider (implemented by `mcp::McpManager` without circular imports).
#[async_trait]
pub trait ExternalToolProvider: Send + Sync {
    async fn list_tools(&self) -> Vec<ChatToolDef>;
    async fn call_tool(&self, name: &str, args: serde_json::Value) -> anyhow::Result<String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_error(status: u16, body: &str, retry_after: Option<Duration>) -> ProviderError {
        ProviderError::from_http_status(status, truncate_err(body), retry_after)
    }

    #[test]
    fn retry_after_parses_seconds_http_date_and_rejects_garbage() {
        assert_eq!(parse_retry_after_value("2"), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after_value(" 0 "), Some(Duration::ZERO));
        assert_eq!(
            parse_retry_after_value("1.5"),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(parse_retry_after_value("soon"), None);
        assert_eq!(parse_retry_after_value(""), None);
        assert_eq!(parse_retry_after_value("-3"), None);

        let future = (chrono::Utc::now() + chrono::Duration::seconds(30)).to_rfc2822();
        let parsed = parse_retry_after_value(&future).expect("rfc2822 date should parse");
        assert!(
            parsed > Duration::from_secs(25) && parsed <= Duration::from_secs(31),
            "unexpected retry-after delta: {parsed:?}"
        );

        // An HTTP-date in the past means "retry now", not a negative duration.
        assert_eq!(
            parse_retry_after_value("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn http_429_classifies_rate_limited_and_keeps_status_and_retry_after() {
        let err = http_error(
            429,
            r#"{"error":{"message":"Rate limit reached for requests","type":"requests"}}"#,
            Some(Duration::from_secs(2)),
        );
        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
        assert_eq!(err.retry_after(), Some(Duration::from_secs(2)));
        assert_eq!(err.status(), Some(429));
        assert!(err.to_string().contains("Rate limit reached"));
    }

    #[test]
    fn http_429_without_header_still_rate_limited_with_no_retry_after() {
        let err = http_error(429, "slow down", None);
        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
        assert_eq!(err.retry_after(), None);
    }

    #[test]
    fn http_400_with_context_length_phrasing_is_context_overflow() {
        for body in [
            r#"{"error":{"code":"context_length_exceeded","message":"too long"}}"#,
            r#"{"error":{"message":"This model's maximum context length is 8192 tokens"}}"#,
            "prompt is too long: 210000 tokens > 200000 maximum",
            "too many tokens please retry",
            "input length and max_tokens exceed the model limit",
        ] {
            let err = http_error(400, body, None);
            assert_eq!(
                err.class(),
                ProviderErrorClass::ContextOverflow,
                "body should classify as overflow: {body}"
            );
            assert_eq!(err.status(), Some(400));
            assert_eq!(err.retry_after(), None);
        }
    }

    #[test]
    fn http_400_without_context_phrasing_is_terminal() {
        let err = http_error(
            400,
            r#"{"error":{"message":"invalid 'tools' field"}}"#,
            None,
        );
        assert_eq!(err.class(), ProviderErrorClass::Terminal);
        assert_eq!(err.status(), Some(400));
    }

    #[test]
    fn status_matrix_matches_retry_policy() {
        assert_eq!(
            http_error(408, "timeout", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(409, "conflict", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(500, "boom", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(502, "bad gw", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(503, "unavailable", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(529, "overloaded", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(401, "bad key", None).class(),
            ProviderErrorClass::Auth
        );
        assert_eq!(
            http_error(403, "forbidden", None).class(),
            ProviderErrorClass::Auth
        );
        assert_eq!(
            http_error(404, "no such model", None).class(),
            ProviderErrorClass::Terminal
        );
        assert!(ProviderErrorClass::Retryable.is_retryable());
        assert!(ProviderErrorClass::RateLimited.is_retryable());
        assert!(!ProviderErrorClass::ContextOverflow.is_retryable());
    }

    #[test]
    fn vendor_stream_error_types_map_to_actionable_classes() {
        let cases: &[(&str, ProviderErrorClass)] = &[
            ("overloaded_error", ProviderErrorClass::Retryable),
            ("server_error", ProviderErrorClass::Retryable),
            ("api_error", ProviderErrorClass::Retryable),
            ("timeout_error", ProviderErrorClass::Retryable),
            ("rate_limit_error", ProviderErrorClass::RateLimited),
            ("rate_limit_exceeded", ProviderErrorClass::RateLimited),
            ("authentication_error", ProviderErrorClass::Auth),
            ("permission_error", ProviderErrorClass::Auth),
            (
                "context_length_exceeded",
                ProviderErrorClass::ContextOverflow,
            ),
            ("invalid_request_error", ProviderErrorClass::Terminal),
        ];
        for (vendor, expected) in cases {
            let err = ProviderError::stream_error(*vendor, "boom");
            assert_eq!(err.class(), *expected, "vendor type: {vendor}");
            assert_eq!(err.status(), None, "in-band frames carry no HTTP status");
            assert_eq!(err.retry_after(), None);
        }
    }

    #[test]
    fn vendor_stream_error_falls_back_to_message_phrasing() {
        assert_eq!(
            ProviderError::stream_error("", "Rate limit reached, slow down").class(),
            ProviderErrorClass::RateLimited
        );
        assert_eq!(
            ProviderError::stream_error("", "The server is overloaded").class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            ProviderError::stream_error("", "unknown failure").class(),
            ProviderErrorClass::Terminal
        );
    }

    #[test]
    fn transport_parse_and_truncation_errors_are_retryable() {
        assert_eq!(
            ProviderError::SseParse("bad frame".into()).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            ProviderError::truncated_stream("ended early").class(),
            ProviderErrorClass::Retryable
        );
        assert!(matches!(
            ProviderError::truncated_stream("ended early"),
            ProviderError::TruncatedStream { .. }
        ));
    }

    #[test]
    fn truncated_utf8_error_body_does_not_panic() {
        // 511 ASCII bytes followed by a 2-byte char straddling the 512-byte cut.
        let mut body = "a".repeat(511);
        body.push('\u{0131}');
        body.push_str(&"b".repeat(32));
        let truncated = truncate_err(&body);
        assert_eq!(truncated, format!("{}...", "a".repeat(511)));

        // 4-byte emoji at the boundary, and a body that is entirely multibyte.
        let mut emoji = "a".repeat(511);
        emoji.push('🎉');
        assert_eq!(truncate_err(&emoji), format!("{}...", "a".repeat(511)));
        let wide = "ı".repeat(600);
        let cut = truncate_err(&wide);
        assert!(cut.ends_with("..."));
        assert!(cut.len() <= wide.len());
        assert!(wide.starts_with(cut.trim_end_matches("...")));

        // Short bodies are returned untouched.
        assert_eq!(truncate_err("kısa hata"), "kısa hata");
    }

    #[test]
    fn usage_last_wins_so_a_final_zero_corrects_an_earlier_value() {
        let mut acc = StreamAccumulator::default();
        acc.push(ProviderStreamChunk::Usage(ProviderUsage {
            prompt_tokens: 100,
            completion_tokens: 20,
            cached_tokens: 64,
            cache_creation_tokens: 12,
        }));
        acc.push(ProviderStreamChunk::Usage(ProviderUsage {
            prompt_tokens: 100,
            completion_tokens: 20,
            cached_tokens: 0,
            cache_creation_tokens: 0,
        }));
        assert_eq!(
            acc.usage,
            ProviderUsage {
                prompt_tokens: 100,
                completion_tokens: 20,
                cached_tokens: 0,
                cache_creation_tokens: 0,
            }
        );
    }

    #[test]
    fn provider_request_default_roundtrips_with_tool_choice() {
        let mut req = ProviderRequest::default();
        assert_eq!(req.tool_choice, None);
        req.tool_choice = Some(ToolChoice::None);
        req.tools.push(ChatToolDef {
            name: "fs_read".into(),
            description: "Read a file".into(),
            input_schema: serde_json::json!({"type":"object"}),
        });
        assert_ne!(
            req,
            ProviderRequest::default(),
            "PartialEq must see tool_choice"
        );
        let wire = serde_json::to_string(&req).unwrap();
        assert!(wire.contains("\"tool_choice\":\"none\""), "{wire}");
        let back: ProviderRequest = serde_json::from_str(&wire).unwrap();
        assert_eq!(back, req);
        let legacy: ProviderRequest =
            serde_json::from_str(r#"{"model":"m","system_prompt":"","messages":[]}"#).unwrap();
        assert_eq!(legacy.tool_choice, None);
    }
}
