//! Error types mirroring the TypeScript client behavior from
//! apps/kumo-ui/src/lib/api.ts (read before the React deletion, plan 11 §2):
//! non-2xx responses surface the server message extracted from the error
//! body plus the raw body text (`ApiError { status, bodyText }`).

use thiserror::Error;

/// HTTP-level failure: the daemon answered with a non-2xx status.
///
/// Equivalent of the TypeScript `ApiError` class in api.ts: `status` is the
/// HTTP status code, `message` is extracted from the body (see
/// [`extract_error_message`]), and `body_text` keeps the raw response body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
    pub body_text: String,
}

impl ApiError {
    pub fn new(status: u16, message: impl Into<String>, body_text: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            body_text: body_text.into(),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ApiError {}

/// Extracts the display message from a non-2xx response body, exactly like
/// the api.ts request helper: prefer the JSON `error` field, then `message`,
/// then the raw body text; an empty body falls back to "{status} {reason}".
pub fn extract_error_message(status: u16, status_text: &str, body_text: &str) -> String {
    if body_text.is_empty() {
        return format!("{status} {status_text}");
    }
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(body_text) {
        if let Some(message) = parsed.get("error").and_then(|v| v.as_str()) {
            return message.to_string();
        }
        if let Some(message) = parsed.get("message").and_then(|v| v.as_str()) {
            return message.to_string();
        }
    }
    body_text.to_string()
}

/// Every failure a [`crate::KumoApiClient`] call can return.
#[derive(Debug, Error)]
pub enum ClientError {
    /// The daemon answered with a non-2xx status (see [`ApiError`]).
    #[error("{0}")]
    Http(#[from] ApiError),
    /// The request never produced an HTTP response (connect failure,
    /// client-side timeout, body read failure, ...).
    #[error("transport error: {0}")]
    Transport(#[from] reqwest::Error),
    /// A 2xx response body could not be decoded as the expected DTO.
    #[error("failed to decode response body (status {status}): {source}")]
    Decode {
        status: u16,
        body_text: String,
        source: serde_json::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_field_wins_over_message_and_raw_body() {
        let body = r#"{"error":"bot not found","message":"ignored"}"#;
        assert_eq!(
            extract_error_message(404, "Not Found", body),
            "bot not found"
        );
    }

    #[test]
    fn message_field_used_when_error_absent() {
        let body = r#"{"message":"cannot clear while a turn is running"}"#;
        assert_eq!(
            extract_error_message(409, "Conflict", body),
            "cannot clear while a turn is running"
        );
    }

    #[test]
    fn plain_text_body_used_verbatim() {
        assert_eq!(extract_error_message(500, "Internal Server Error", "boom"), "boom");
    }

    #[test]
    fn json_without_error_fields_falls_back_to_raw_body() {
        let body = r#"{"code":42}"#;
        assert_eq!(
            extract_error_message(400, "Bad Request", body),
            body
        );
    }

    #[test]
    fn empty_body_falls_back_to_status_and_reason() {
        assert_eq!(
            extract_error_message(503, "Service Unavailable", ""),
            "503 Service Unavailable"
        );
    }

    #[test]
    fn api_error_display_is_the_extracted_message() {
        let err = ApiError::new(404, "missing", "raw-body");
        assert_eq!(err.status, 404);
        assert_eq!(err.body_text, "raw-body");
        assert_eq!(err.to_string(), "missing");
    }
}
