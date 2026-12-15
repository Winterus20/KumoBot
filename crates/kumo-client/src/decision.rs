//! Thin HTTP client for the daemon's internal decision channel
//! (`POST /api/decision/next`).
//!
//! The external (ACP) path cannot reach a provider key: the agent process
//! that drives the computer surface is not the daemon and never holds the
//! Vault. It therefore asks the daemon for one closed-set decision through
//! this channel, and the daemon is the only side that calls the cheap
//! decision model.
//!
//! Three properties are structural here, not conventions:
//!
//! - **Fail-closed configuration.** [`DecisionChannelClient::new`] and
//!   [`DecisionChannelClient::from_env`] refuse to build a client without
//!   both an absolute URL and a non-empty bearer token. A relay that cannot
//!   be configured answers `Err`, never "carry on without a decision".
//! - **Fail-closed transport.** Every transport failure (connect, TLS,
//!   deadline) and every non-2xx status is an `Err`. There is no retry and
//!   no silent empty answer.
//! - **No semantics.** This module moves a request and an answer. The
//!   confidence threshold, the candidate narrowing and the "act or not"
//!   decision belong to `kumo-agent` (`decision_drive.rs`); a decision here
//!   is never a permission.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Path of the daemon's decision gate.
pub const DECISION_NEXT_PATH: &str = "/api/decision/next";

/// Deadline for one channel round trip.
///
/// The layer exists to answer inside a 150-250 ms envelope; 1200 ms is
/// already past the point where the main model would have been cheaper, so
/// the relay gives up rather than holds a turn open.
pub const DECISION_CHANNEL_TIMEOUT: Duration = Duration::from_millis(1200);

/// Environment variable carrying the absolute endpoint URL
/// (`http://127.0.0.1:8787/api/decision/next`); the daemon writes it into
/// every relay config it builds.
pub const DECISION_URL_ENV: &str = "KUMO_DECISION_URL";

/// Environment variable carrying the per-process bearer token. Generated
/// by the daemon at startup (in memory only, never persisted) and handed to
/// the relay through its MCP server config env.
pub const DECISION_TOKEN_ENV: &str = "KUMO_DECISION_TOKEN";

/// Endpoint used when no published address exists (kumod's default bind).
pub const DEFAULT_DECISION_CHANNEL_URL: &str = "http://127.0.0.1:8787/api/decision/next";

/// Build the channel URL for one daemon base (`http://127.0.0.1:8787`).
pub fn decision_url_for_base(base: &str) -> String {
    format!("{}{DECISION_NEXT_PATH}", base.trim().trim_end_matches('/'))
}

/// One candidate the caller already narrowed from its observation.
///
/// Only a token, a label and a role travel here: a value readback (which
/// can hold typed text) is never part of a decision request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionCandidate {
    pub token: String,
    pub name: String,
    pub role: String,
}

/// Request body of `POST /api/decision/next`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionNextRequest {
    pub bot_id: String,
    pub goal: String,
    pub model: String,
    pub threshold_pct: u8,
    pub vault_key: String,
    pub candidates: Vec<DecisionCandidate>,
}

/// Success body: a *choice*, never an action.
///
/// `reason_code` is `"choice"` when the answer named one of the candidates.
/// Transport-level failures arrive as `Err` instead; a served `error` field
/// (`choice: null`) means "no decision available" and must be treated by the
/// caller exactly like a fallback signal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionNextResponse {
    #[serde(default)]
    pub choice: Option<String>,
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
    pub reason_code: String,
    /// Stable error code served with HTTP 200 when the daemon could not
    /// produce a decision (missing key, provider failure). Never carries a
    /// key, a body or screen text.
    #[serde(default)]
    pub error: Option<String>,
}

impl DecisionNextResponse {
    /// Whether the daemon answered "no decision" instead of a choice.
    pub fn is_error(&self) -> bool {
        self.error.is_some()
    }
}

/// Every failure of the channel client. All of them are fallback signals:
/// the caller hands the step back to the main model.
#[derive(Debug, Error)]
pub enum DecisionChannelError {
    /// No URL or no token was provided (env missing or empty).
    #[error("decision channel is not configured (url or token missing)")]
    NotConfigured,
    /// The request never produced a usable HTTP response (connect failure,
    /// deadline, body read).
    #[error("decision channel transport failed: {0}")]
    Transport(String),
    /// The daemon answered with a non-2xx status.
    #[error("decision channel answered with status {status}")]
    Status { status: u16 },
    /// A 2xx body did not parse into the documented shape.
    #[error("decision channel response unusable: {0}")]
    Decode(String),
}

/// One configured channel endpoint. Cheap to clone; `Debug` never prints
/// the token.
#[derive(Clone)]
pub struct DecisionChannelClient {
    http: reqwest::Client,
    url: String,
    token: String,
    timeout: Duration,
}

impl std::fmt::Debug for DecisionChannelClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecisionChannelClient")
            .field("url", &self.url)
            .field("timeout", &self.timeout)
            .field("token", &"[REDACTED]")
            .finish()
    }
}

impl DecisionChannelClient {
    /// Build a client. Both values are required: an empty URL or an empty
    /// token is [`DecisionChannelError::NotConfigured`] (never a client that
    /// silently skips authorization).
    pub fn new(url: impl AsRef<str>, token: impl AsRef<str>) -> Result<Self, DecisionChannelError> {
        let url = url.as_ref().trim().to_string();
        let token = token.as_ref().trim().to_string();
        if url.is_empty() || token.is_empty() {
            return Err(DecisionChannelError::NotConfigured);
        }
        Ok(Self {
            http: reqwest::Client::new(),
            url,
            token,
            timeout: DECISION_CHANNEL_TIMEOUT,
        })
    }

    /// Build a client from [`DECISION_URL_ENV`] + [`DECISION_TOKEN_ENV`].
    /// Both must be present and non-empty, otherwise `Err`: a relay handed
    /// no channel fails closed instead of calling an unauthenticated daemon.
    pub fn from_env() -> Result<Self, DecisionChannelError> {
        let url = std::env::var(DECISION_URL_ENV).unwrap_or_default();
        let token = std::env::var(DECISION_TOKEN_ENV).unwrap_or_default();
        Self::new(url, token)
    }

    /// Replace the per-request deadline.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Replace the HTTP client (custom TLS, pools, test transports).
    pub fn with_http_client(mut self, http: reqwest::Client) -> Self {
        self.http = http;
        self
    }

    /// Endpoint this client talks to (no token).
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Ask the daemon for one decision. Any transport failure, non-2xx
    /// status or unparseable body is `Err`; a served `error` field is
    /// `Ok` with [`DecisionNextResponse::is_error`] true.
    pub async fn decide_next(
        &self,
        request: &DecisionNextRequest,
    ) -> Result<DecisionNextResponse, DecisionChannelError> {
        let response = self
            .http
            .post(&self.url)
            .bearer_auth(&self.token)
            .timeout(self.timeout)
            .json(request)
            .send()
            .await
            .map_err(map_transport_error)?;
        let status = response.status();
        if !status.is_success() {
            return Err(DecisionChannelError::Status {
                status: status.as_u16(),
            });
        }
        let text = response.text().await.map_err(map_transport_error)?;
        serde_json::from_str(&text).map_err(|err| DecisionChannelError::Decode(err.to_string()))
    }
}

fn map_transport_error(err: reqwest::Error) -> DecisionChannelError {
    if err.is_timeout() {
        DecisionChannelError::Transport("timed out".to_string())
    } else {
        DecisionChannelError::Transport(err.to_string())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::{oneshot, Mutex};
    use tokio::task::JoinHandle;

    fn sample_request() -> DecisionNextRequest {
        DecisionNextRequest {
            bot_id: "bot_1".into(),
            goal: "open the settings pane".into(),
            model: "gemini-decision-1".into(),
            threshold_pct: 60,
            vault_key: "gemini_decision".into(),
            candidates: vec![
                DecisionCandidate {
                    token: "t1".into(),
                    name: "Settings button".into(),
                    role: "button".into(),
                },
                DecisionCandidate {
                    token: "t2".into(),
                    name: "Files pane".into(),
                    role: "list".into(),
                },
            ],
        }
    }

    /// Serializes the two env-reading tests (only this module uses the
    /// channel variables in this crate's test binary).
    fn env_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    /// RAII guard for the two channel env variables.
    struct ChannelEnvGuard {
        prior_url: Option<std::ffi::OsString>,
        prior_token: Option<std::ffi::OsString>,
    }

    impl ChannelEnvGuard {
        fn set(url: Option<&str>, token: Option<&str>) -> Self {
            let prior_url = std::env::var_os(DECISION_URL_ENV);
            let prior_token = std::env::var_os(DECISION_TOKEN_ENV);
            match url {
                Some(value) => std::env::set_var(DECISION_URL_ENV, value),
                None => std::env::remove_var(DECISION_URL_ENV),
            }
            match token {
                Some(value) => std::env::set_var(DECISION_TOKEN_ENV, value),
                None => std::env::remove_var(DECISION_TOKEN_ENV),
            }
            Self {
                prior_url,
                prior_token,
            }
        }
    }

    impl Drop for ChannelEnvGuard {
        fn drop(&mut self) {
            match &self.prior_url {
                Some(value) => std::env::set_var(DECISION_URL_ENV, value),
                None => std::env::remove_var(DECISION_URL_ENV),
            }
            match &self.prior_token {
                Some(value) => std::env::set_var(DECISION_TOKEN_ENV, value),
                None => std::env::remove_var(DECISION_TOKEN_ENV),
            }
        }
    }

    /// A one-shot HTTP/1.1 server: captures the raw request (so the test can
    /// assert the bearer header and body) and answers with `body` + `status`.
    async fn serve_once(
        status_line: &'static str,
        body: &'static str,
        capture: Option<oneshot::Sender<String>>,
    ) -> (String, JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 1024];
            let header_end = loop {
                let read = stream.read(&mut chunk).await.unwrap_or(0);
                if read == 0 {
                    break None;
                }
                raw.extend_from_slice(&chunk[..read]);
                if let Some(pos) = find_header_end(&raw) {
                    break Some(pos);
                }
            };
            if let Some(header_end) = header_end {
                let content_length = content_length_of(&raw[..header_end]);
                let mut remaining = content_length.saturating_sub(raw.len() - header_end);
                while remaining > 0 {
                    let read = stream.read(&mut chunk).await.unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    raw.extend_from_slice(&chunk[..read]);
                    remaining = remaining.saturating_sub(read);
                }
            }
            let request_text = String::from_utf8_lossy(&raw).to_string();
            if let Some(sender) = capture {
                let _ = sender.send(request_text);
            }
            let response = format!(
                "{status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.flush().await;
        });
        (format!("http://{addr}{DECISION_NEXT_PATH}"), handle)
    }

    fn find_header_end(raw: &[u8]) -> Option<usize> {
        raw.windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|pos| pos + 4)
    }

    fn content_length_of(head: &[u8]) -> usize {
        let text = String::from_utf8_lossy(head).to_ascii_lowercase();
        for line in text.split("\r\n") {
            if let Some(value) = line.strip_prefix("content-length:") {
                return value.trim().parse().unwrap_or(0);
            }
        }
        0
    }

    #[test]
    fn missing_url_or_token_is_not_configured() {
        assert!(matches!(
            DecisionChannelClient::new("", "token"),
            Err(DecisionChannelError::NotConfigured)
        ));
        assert!(matches!(
            DecisionChannelClient::new("http://127.0.0.1:1/api/decision/next", "   "),
            Err(DecisionChannelError::NotConfigured)
        ));
        assert!(DecisionChannelClient::new("http://127.0.0.1:1/x", "token").is_ok());
    }

    #[tokio::test]
    async fn from_env_fails_closed_without_both_variables() {
        let _guard = env_lock().lock().await;
        {
            let _env = ChannelEnvGuard::set(None, Some("token"));
            assert!(matches!(
                DecisionChannelClient::from_env(),
                Err(DecisionChannelError::NotConfigured)
            ));
        }
        {
            let _env = ChannelEnvGuard::set(Some("http://127.0.0.1:1/x"), None);
            assert!(matches!(
                DecisionChannelClient::from_env(),
                Err(DecisionChannelError::NotConfigured)
            ));
        }
        {
            let _env = ChannelEnvGuard::set(
                Some("http://127.0.0.1:1/api/decision/next"),
                Some("relay-token"),
            );
            let client = DecisionChannelClient::from_env().expect("both variables set");
            assert_eq!(client.url(), "http://127.0.0.1:1/api/decision/next");
        }
    }

    #[tokio::test]
    async fn unreachable_endpoint_is_an_error_not_a_silent_continue() {
        // Bind, learn the port, then drop the listener: connect is refused.
        let addr = {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            listener.local_addr().unwrap()
        };
        let url = format!("http://{addr}{DECISION_NEXT_PATH}");
        let client = DecisionChannelClient::new(url, "relay-token")
            .unwrap()
            .with_timeout(Duration::from_millis(300));
        let err = client
            .decide_next(&sample_request())
            .await
            .expect_err("an unreachable daemon must be Err");
        assert!(matches!(err, DecisionChannelError::Transport(_)), "{err:?}");
    }

    #[tokio::test]
    async fn fake_server_receives_bearer_and_body_and_answer_parses() {
        let (sender, receiver) = oneshot::channel();
        let (url, server) = serve_once(
            "HTTP/1.1 200 OK",
            r#"{"choice":"t2","confidence":0.8,"reason_code":"choice"}"#,
            Some(sender),
        )
        .await;

        let client = DecisionChannelClient::new(url, "relay-token").unwrap();
        let response = client
            .decide_next(&sample_request())
            .await
            .expect("fake daemon answers");
        assert_eq!(response.choice.as_deref(), Some("t2"));
        assert!((response.confidence - 0.8).abs() < 1e-6);
        assert_eq!(response.reason_code, "choice");
        assert!(!response.is_error());

        let raw = receiver.await.unwrap();
        assert!(
            raw.to_ascii_lowercase()
                .contains("authorization: bearer relay-token"),
            "{raw}"
        );
        let body = raw
            .split_once("\r\n\r\n")
            .map(|(_, body)| body)
            .unwrap_or_default();
        let sent: DecisionNextRequest = serde_json::from_str(body).expect("request body is the DTO");
        assert_eq!(sent, sample_request());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn served_error_body_is_a_response_not_a_transport_error() {
        let (url, server) = serve_once(
            "HTTP/1.1 200 OK",
            r#"{"error":"decision key not configured"}"#,
            None,
        )
        .await;
        let client = DecisionChannelClient::new(url, "relay-token").unwrap();
        let response = client.decide_next(&sample_request()).await.unwrap();
        assert!(response.is_error());
        assert_eq!(
            response.error.as_deref(),
            Some("decision key not configured")
        );
        assert_eq!(response.choice, None);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn non_2xx_status_is_an_error() {
        let (url, server) = serve_once("HTTP/1.1 401 Unauthorized", "{}", None).await;
        let client = DecisionChannelClient::new(url, "wrong-token").unwrap();
        let err = client.decide_next(&sample_request()).await.unwrap_err();
        assert!(
            matches!(err, DecisionChannelError::Status { status: 401 }),
            "{err:?}"
        );
        server.await.unwrap();
    }

    #[test]
    fn debug_never_prints_the_token() {
        let rendered = format!(
            "{:?}",
            DecisionChannelClient::new("http://127.0.0.1:8787/x", "super-secret-relay-token").unwrap()
        );
        assert!(!rendered.contains("super-secret-relay-token"));
        assert!(rendered.contains("[REDACTED]"));
    }

    #[test]
    fn url_for_base_joins_the_path_once() {
        assert_eq!(
            decision_url_for_base("http://127.0.0.1:8787"),
            "http://127.0.0.1:8787/api/decision/next"
        );
        assert_eq!(
            decision_url_for_base("http://127.0.0.1:8787/"),
            "http://127.0.0.1:8787/api/decision/next"
        );
    }
}
