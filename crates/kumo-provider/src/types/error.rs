use std::time::Duration;

use reqwest::header::HeaderMap;
use thiserror::Error;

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
