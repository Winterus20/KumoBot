//! Computer session client (contract §3): session snapshot, start,
//! takeover, stop, explicit target binding, and the frame byte path.
//!
//! The frame endpoint returns image bytes, not JSON: `get_computer_frame`
//! reads the raw body plus the `X-Kumo-Frame-*` headers and never routes
//! the payload through JSON decoding. A 204 (no frame yet) is a successful
//! return with empty bytes and the driver reason in the headers; a 409
//! (driver unavailable) becomes a `ClientError::Http` like every other
//! API error, with the `{error}` body preserved as text.

use std::time::Duration;

use kumo_proto::{
    ComputerSessionDto, ComputerStopRequest, ComputerStopResponse, ComputerTakeoverRequest,
    ComputerTakeoverResponse, ComputerTargetRequest,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};

use super::{build_query, empty_object, enum_wire, json_body, DEFAULT_TIMEOUT};
use crate::error::{extract_error_message, ApiError, ClientError};

use super::KumoApiClient;

/// Frame fetch timeout: below the 10 s default, above the server's 4 s
/// driver capture budget.
pub const FRAME_TIMEOUT: Duration = Duration::from_secs(8);
/// `GET /api/bots/{id}/computer/frame` timeout (alias kept next to the
/// frame methods for discoverability).
pub const COMPUTER_FRAME_TIMEOUT: Duration = FRAME_TIMEOUT;

/// `POST /api/bots/{id}/computer/start` timeout: the server's start
/// ceiling is ~95 s (driver resolve + clone registration + readiness
/// probe), far above the 10 s default — every other computer call keeps
/// [`DEFAULT_TIMEOUT`].
pub const START_TIMEOUT: Duration = Duration::from_secs(120);
/// `POST /api/bots/{id}/computer/start` timeout alias.
pub const COMPUTER_START_TIMEOUT: Duration = START_TIMEOUT;

/// Parsed `X-Kumo-Frame-*` / `X-Kumo-Driver-Reason` response headers.
/// Missing headers parse to zero/empty (the 204 path carries only the age
/// and reason).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameHeaders {
    pub seq: u64,
    pub captured_at: String,
    pub age_ms: u64,
    pub width: u32,
    pub height: u32,
    pub fingerprint: u64,
    pub driver_reason: Option<String>,
}

/// Which surface to photograph (`?target=window|desktop`, default window).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameQueryTarget {
    #[default]
    Window,
    Desktop,
}

/// Frame query parameters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameQuery {
    pub target: FrameQueryTarget,
}

/// One frame response: HTTP status, parsed headers, and raw bytes (empty
/// on 204).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputerFrameBytes {
    pub status: u16,
    pub headers: FrameHeaders,
    pub bytes: Vec<u8>,
}

/// One durable computer-action audit row (`GET .../computer-audit`).
///
/// The wire shape mirrors `kumo_store::ComputerActionAudit` field for field:
/// every token the gate stored (`permission_level`, `decision`, `reason`,
/// `risk`, `hard_class`, `profile_kind`) travels verbatim so a surface can
/// render the decision without a second lookup. A token this client does not
/// know yet stays visible instead of being dropped on the way.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputerAuditEntry {
    pub id: String,
    pub bot_id: String,
    pub turn_id: String,
    pub server_id: String,
    pub tool_name: String,
    /// Approval mode in force: `ask_all`, `automatic` or `open`.
    pub permission_level: String,
    /// `auto_allow`, `asked_approved`, `asked_denied` or `ask_interrupted`.
    pub decision: String,
    /// Why the gate decided: `open_mode`, `read_exempt`,
    /// `automatic_low_risk`, `ask_all_action`, `automatic_high_risk`,
    /// `hard_class` (or `not_computer_surface`).
    pub reason: String,
    /// The model's own claim: `low`, `high` or `none`.
    pub risk: String,
    /// Sert sınıf class the tool name carried, when it carried one.
    pub hard_class: Option<String>,
    /// `isolated` or `real` browser profile at decision time.
    pub profile_kind: String,
    /// `builtin` or `mcp` (schema v22): which gate produced the row.
    #[serde(default)]
    pub gate_kind: String,
    /// RFC3339 UTC stamp the store minted on insert.
    pub created_at: String,
}

/// One pending approval surfaced to the desktop overlay card.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayPendingApproval {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub deadline_unix_ms: Option<i64>,
}

/// Latest streamed assistant text for the overlay narration line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayNarration {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub at_unix_ms: i64,
    #[serde(default)]
    pub streaming: bool,
}

/// `GET /api/bots/{id}/computer/overlay-state` response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayStateResponse {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub holder: Option<String>,
    #[serde(default)]
    pub pending_approval: Option<OverlayPendingApproval>,
    #[serde(default)]
    pub narration: Option<OverlayNarration>,
}

/// `POST /api/bots/{id}/computer/overlay-decision` request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayDecisionRequest {
    pub approval_id: String,
    /// `"allow"` or `"deny"`.
    pub decision: String,
}

/// `POST /api/bots/{id}/computer/overlay-decision` response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayDecisionResponse {
    #[serde(default)]
    pub approval_id: String,
    #[serde(default)]
    pub status: String,
}

fn header_u64(get: &impl Fn(&str) -> Option<String>, name: &str) -> u64 {
    get(name)
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

fn header_u32(get: &impl Fn(&str) -> Option<String>, name: &str) -> u32 {
    get(name)
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(0)
}

/// Build `FrameHeaders` from any header getter (native `HeaderMap::get`
/// here; the wasm branch resolves the same names through its response
/// headers). Pure, so both transports share one parser.
pub(crate) fn headers_from_getter(get: impl Fn(&str) -> Option<String>) -> FrameHeaders {
    FrameHeaders {
        seq: header_u64(&get, "x-kumo-frame-seq"),
        captured_at: get("x-kumo-frame-captured-at").unwrap_or_default(),
        age_ms: header_u64(&get, "x-kumo-frame-age-ms"),
        width: header_u32(&get, "x-kumo-frame-width"),
        height: header_u32(&get, "x-kumo-frame-height"),
        fingerprint: header_u64(&get, "x-kumo-frame-fingerprint"),
        driver_reason: get("x-kumo-driver-reason").filter(|v| !v.is_empty()),
    }
}

impl KumoApiClient {
    /// `GET /api/bots/{id}/computer` — session snapshot.
    pub async fn get_computer_session(
        &self,
        bot_id: &str,
    ) -> Result<ComputerSessionDto, ClientError> {
        self.request(
            Method::GET,
            &Self::bot_path(bot_id, "/computer"),
            None,
            DEFAULT_TIMEOUT,
        )
        .await
    }

    /// `GET /api/bots/{id}/computer-audit?limit=N` — the bot's newest
    /// computer-action decisions (newest first). `limit` is sent as asked;
    /// the server clamps it to `1..=1000`, so an out-of-range value is
    /// bounded there rather than silently changed here.
    pub async fn list_computer_audit(
        &self,
        bot_id: &str,
        limit: u32,
    ) -> Result<Vec<ComputerAuditEntry>, ClientError> {
        let path = format!(
            "{}{}",
            Self::bot_path(bot_id, "/computer-audit"),
            build_query(&[("limit".to_string(), limit.to_string())])
        );
        self.request(Method::GET, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    /// `GET /api/computer-audit?bot_id=&limit=N` — trail-wide computer-action
    /// decisions (newest first). `bot_id` is an optional filter (not an entity
    /// check), so rows belonging to deleted bots remain readable.
    pub async fn list_computer_audit_trail(
        &self,
        bot_id: Option<&str>,
        limit: Option<u32>,
    ) -> Result<Vec<ComputerAuditEntry>, ClientError> {
        let mut params: Vec<(String, String)> = Vec::new();
        if let Some(id) = bot_id.map(str::trim).filter(|id| !id.is_empty()) {
            params.push(("bot_id".to_string(), id.to_string()));
        }
        if let Some(limit) = limit {
            params.push(("limit".to_string(), limit.to_string()));
        }
        let path = format!("/api/computer-audit{}", build_query(&params));
        self.request(Method::GET, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    /// `GET /api/bots/{id}/computer/overlay-state` — desktop overlay snapshot
    /// (session state, holder, pending computer approval, and narration tail).
    pub async fn get_overlay_state(
        &self,
        bot_id: &str,
    ) -> Result<OverlayStateResponse, ClientError> {
        self.request(
            Method::GET,
            &Self::bot_path(bot_id, "/computer/overlay-state"),
            None,
            DEFAULT_TIMEOUT,
        )
        .await
    }

    /// `POST /api/bots/{id}/computer/overlay-decision` — resolve a pending
    /// computer-action approval from the desktop overlay (`allow` or `deny`).
    pub async fn decide_overlay_approval(
        &self,
        bot_id: &str,
        request: &OverlayDecisionRequest,
    ) -> Result<OverlayDecisionResponse, ClientError> {
        self.request(
            Method::POST,
            &Self::bot_path(bot_id, "/computer/overlay-decision"),
            Some(&json_body(request)?),
            DEFAULT_TIMEOUT,
        )
        .await
    }

    /// `POST /api/bots/{id}/computer/start` — the only call that may spawn
    /// a driver daemon. Idempotent on the server.
    pub async fn start_computer_session(
        &self,
        bot_id: &str,
    ) -> Result<ComputerSessionDto, ClientError> {
        self.request(
            Method::POST,
            &Self::bot_path(bot_id, "/computer/start"),
            Some(&empty_object()),
            START_TIMEOUT,
        )
        .await
    }

    /// `POST /api/bots/{id}/computer/takeover` — Devral / Ajana geri ver.
    /// The response carries the resulting `.session` snapshot.
    pub async fn takeover_computer(
        &self,
        bot_id: &str,
        request: &ComputerTakeoverRequest,
    ) -> Result<ComputerTakeoverResponse, ClientError> {
        self.request(
            Method::POST,
            &Self::bot_path(bot_id, "/computer/takeover"),
            Some(&json_body(request)?),
            DEFAULT_TIMEOUT,
        )
        .await
    }

    /// `POST /api/bots/{id}/computer/stop` — stop the session (and cancel
    /// the running turn). The response carries the resulting `.session`.
    pub async fn stop_computer_session(
        &self,
        bot_id: &str,
        request: &ComputerStopRequest,
    ) -> Result<ComputerStopResponse, ClientError> {
        self.request(
            Method::POST,
            &Self::bot_path(bot_id, "/computer/stop"),
            Some(&json_body(request)?),
            DEFAULT_TIMEOUT,
        )
        .await
    }

    /// `POST /api/bots/{id}/computer/target` — bind an explicit window.
    pub async fn set_computer_target(
        &self,
        bot_id: &str,
        request: &ComputerTargetRequest,
    ) -> Result<ComputerSessionDto, ClientError> {
        self.request(
            Method::POST,
            &Self::bot_path(bot_id, "/computer/target"),
            Some(&json_body(request)?),
            DEFAULT_TIMEOUT,
        )
        .await
    }

    /// `GET /api/bots/{id}/computer/frame?target=...` — raw frame bytes.
    ///
    /// Native and wasm share this code path on purpose: the wasm reqwest
    /// backend is fetch-based, so `Response::bytes()` reads the body via
    /// `array_buffer()` and `headers()` resolves the same
    /// `X-Kumo-Frame-*` names — one `ComputerFrameBytes` result either way
    /// (contract §3 byte path).
    pub async fn get_computer_frame(
        &self,
        bot_id: &str,
        query: &FrameQuery,
    ) -> Result<ComputerFrameBytes, ClientError> {
        let target = enum_wire(&query.target);
        let path = format!(
            "{}{}",
            Self::bot_path(bot_id, "/computer/frame"),
            build_query(&[("target".to_string(), target)])
        );
        let response = self
            .http
            .get(self.build_url(&path))
            .timeout(FRAME_TIMEOUT)
            .send()
            .await?;
        let status = response.status().as_u16();
        let status_text = response
            .status()
            .canonical_reason()
            .unwrap_or_default()
            .to_string();
        let headers = headers_from_getter(|name| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        });

        // 204: no frame yet — headers only, empty bytes (body unread).
        if status == 204 {
            return Ok(ComputerFrameBytes {
                status,
                headers,
                bytes: Vec::new(),
            });
        }

        let bytes = response.bytes().await?.to_vec();
        if !(200..300).contains(&status) {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            return Err(ClientError::Http(ApiError::new(
                status,
                extract_error_message(status, &status_text, &text),
                text,
            )));
        }
        Ok(ComputerFrameBytes {
            status,
            headers,
            bytes,
        })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serves exactly one canned raw HTTP response (arbitrary headers and
    /// binary body) and captures the request line.
    async fn serve_raw_once(
        status_line: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
    ) -> (String, Arc<Mutex<String>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let captured = Arc::new(Mutex::new(String::new()));
        let captured_writer = Arc::clone(&captured);
        let status_line = status_line.to_string();
        let mut head = format!(
            "HTTP/1.1 {status_line}\r\ncontent-length: {}\r\nconnection: close\r\n",
            body.len()
        );
        for (name, value) in extra_headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let mut response = head.into_bytes();
        response.extend_from_slice(body);
        let handle = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    match stream.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if String::from_utf8_lossy(&buf).contains("\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                if let Ok(mut slot) = captured_writer.lock() {
                    *slot = String::from_utf8_lossy(&buf).to_string();
                }
                let _ = stream.write_all(&response).await;
                let _ = stream.shutdown().await;
            }
        });
        (format!("http://127.0.0.1:{port}"), captured, handle)
    }

    fn request_line(captured: &Arc<Mutex<String>>) -> String {
        captured
            .lock()
            .unwrap()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string()
    }

    #[tokio::test]
    async fn client_frame_fetch_returns_bytes() {
        let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];
        let (base, captured, handle) = serve_raw_once(
            "200 OK",
            &[
                ("content-type", "image/jpeg"),
                ("x-kumo-frame-seq", "7"),
                ("x-kumo-frame-captured-at", "2026-12-12T00:00:00Z"),
                ("x-kumo-frame-age-ms", "42"),
                ("x-kumo-frame-width", "960"),
                ("x-kumo-frame-height", "540"),
                ("x-kumo-frame-fingerprint", "123456789"),
                ("cache-control", "no-store"),
            ],
            &png,
        )
        .await;
        let client = KumoApiClient::new(&base);
        let frame = client
            .get_computer_frame("bot_1", &FrameQuery::default())
            .await
            .unwrap();
        handle.await.unwrap();
        assert_eq!(
            request_line(&captured),
            "GET /api/bots/bot_1/computer/frame?target=window HTTP/1.1"
        );
        assert_eq!(frame.status, 200);
        assert_eq!(frame.bytes, png, "raw bytes, never JSON-decoded");
        assert_eq!(frame.headers.seq, 7);
        assert_eq!(frame.headers.age_ms, 42);
        assert_eq!(frame.headers.width, 960);
        assert_eq!(frame.headers.height, 540);
        assert_eq!(frame.headers.fingerprint, 123456789);
        assert_eq!(frame.headers.captured_at, "2026-12-12T00:00:00Z");
        assert_eq!(frame.headers.driver_reason, None);
    }

    #[tokio::test]
    async fn client_frame_fetch_204_has_reason_and_no_bytes() {
        let (base, _captured, handle) = serve_raw_once(
            "204 No Content",
            &[
                ("x-kumo-frame-age-ms", "1500"),
                ("x-kumo-driver-reason", "no bound window"),
            ],
            &[],
        )
        .await;
        let client = KumoApiClient::new(&base);
        let frame = client
            .get_computer_frame(
                "bot_1",
                &FrameQuery {
                    target: FrameQueryTarget::Desktop,
                },
            )
            .await
            .unwrap();
        handle.await.unwrap();
        assert_eq!(frame.status, 204);
        assert!(frame.bytes.is_empty());
        assert_eq!(frame.headers.age_ms, 1500);
        assert_eq!(
            frame.headers.driver_reason.as_deref(),
            Some("no bound window")
        );
        assert_eq!(frame.headers.seq, 0);
    }

    #[tokio::test]
    async fn client_frame_409_maps_to_http_error() {
        let (base, _captured, handle) = serve_raw_once(
            "409 Conflict",
            &[("content-type", "application/json")],
            br#"{"error":"driver unavailable: missing_binary"}"#,
        )
        .await;
        let client = KumoApiClient::new(&base);
        let err = client
            .get_computer_frame("bot_1", &FrameQuery::default())
            .await
            .unwrap_err();
        handle.await.unwrap();
        match err {
            ClientError::Http(api_err) => {
                assert_eq!(api_err.status, 409);
                assert_eq!(api_err.message, "driver unavailable: missing_binary");
            }
            other => panic!("expected Http error, got {other:?}"),
        }
    }

    #[test]
    fn frame_client_bytes_native_and_wasm() {
        // Native: bytes() + headers() (exercised end-to-end above). Wasm:
        // the same reqwest surface over the fetch backend (bytes() reads
        // via array_buffer), so both targets return ComputerFrameBytes;
        // the pure header parser is shared and pinned here.
        let table = [
            ("x-kumo-frame-seq", "9"),
            ("x-kumo-frame-age-ms", "12"),
            ("x-kumo-frame-width", "640"),
            ("x-kumo-frame-height", "480"),
            ("x-kumo-frame-fingerprint", "77"),
            ("x-kumo-driver-reason", "timeout"),
        ];
        let headers = headers_from_getter(|name| {
            table
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        });
        assert_eq!(headers.seq, 9);
        assert_eq!(headers.width, 640);
        assert_eq!(headers.driver_reason.as_deref(), Some("timeout"));
        // Unknown/garbage values degrade to zero, never panic.
        let empty = headers_from_getter(|_| Some("garbage".to_string()));
        assert_eq!(empty.seq, 0);
        assert_eq!(FRAME_TIMEOUT, Duration::from_secs(8));
    }

    #[test]
    fn start_timeout_covers_the_server_start_ceiling() {
        // Server start ceiling is ~95 s; the client must outwait it
        // (and the 10 s default every other computer call keeps).
        assert_eq!(START_TIMEOUT, Duration::from_secs(120));
        assert_eq!(COMPUTER_START_TIMEOUT, START_TIMEOUT);
        assert!(START_TIMEOUT > DEFAULT_TIMEOUT);
    }

    #[tokio::test]
    async fn list_computer_audit_trail_queries_global_route_and_decodes_gate_kind() {
        let body = br#"[{"id":"a1","bot_id":"bot_1","turn_id":"t1","server_id":"computer-b1","tool_name":"computer_act","permission_level":"open","decision":"auto_allow","reason":"open_mode+replay_hit","risk":"low","hard_class":null,"profile_kind":"unknown","gate_kind":"mcp","created_at":"2026-12-16T00:00:00Z"}]"#;
        let (base, captured, handle) = serve_raw_once(
            "200 OK",
            &[("content-type", "application/json")],
            body,
        )
        .await;
        let client = KumoApiClient::new(&base);
        let rows = client
            .list_computer_audit_trail(Some("bot_1"), Some(25))
            .await
            .unwrap();
        handle.await.unwrap();
        assert_eq!(
            request_line(&captured),
            "GET /api/computer-audit?bot_id=bot_1&limit=25 HTTP/1.1"
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].gate_kind, "mcp");
        assert_eq!(rows[0].reason, "open_mode+replay_hit");
    }

    #[tokio::test]
    async fn overlay_state_and_decision_hit_expected_routes() {
        let state_body = br#"{"state":"approval_pending","holder":"bot","pending_approval":{"id":"apr_1","summary":"click","tool":"computer_act","deadline_unix_ms":1700000000000},"narration":{"text":"clicking","at_unix_ms":1700000000001,"streaming":true}}"#;
        let (base, captured, handle) = serve_raw_once(
            "200 OK",
            &[("content-type", "application/json")],
            state_body,
        )
        .await;
        let client = KumoApiClient::new(&base);
        let overlay = client.get_overlay_state("bot_1").await.unwrap();
        handle.await.unwrap();
        assert_eq!(
            request_line(&captured),
            "GET /api/bots/bot_1/computer/overlay-state HTTP/1.1"
        );
        assert_eq!(overlay.state, "approval_pending");
        assert_eq!(overlay.holder.as_deref(), Some("bot"));
        assert_eq!(
            overlay.pending_approval.as_ref().map(|p| p.id.as_str()),
            Some("apr_1")
        );
        assert_eq!(
            overlay.narration.as_ref().map(|n| n.streaming),
            Some(true)
        );

        let dec_body = br#"{"approval_id":"apr_1","status":"approved"}"#;
        let (base2, captured2, handle2) = serve_raw_once(
            "200 OK",
            &[("content-type", "application/json")],
            dec_body,
        )
        .await;
        let client2 = KumoApiClient::new(&base2);
        let resp = client2
            .decide_overlay_approval(
                "bot_1",
                &OverlayDecisionRequest {
                    approval_id: "apr_1".to_string(),
                    decision: "allow".to_string(),
                },
            )
            .await
            .unwrap();
        handle2.await.unwrap();
        assert_eq!(
            request_line(&captured2),
            "POST /api/bots/bot_1/computer/overlay-decision HTTP/1.1"
        );
        assert_eq!(resp.approval_id, "apr_1");
        assert_eq!(resp.status, "approved");
    }
}
