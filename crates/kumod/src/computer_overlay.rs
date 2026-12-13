//! System-wide computer-use takeover overlay (Windows process): two
//! tiny no-activate topmost windows — the Devral / Ajana geri ver pill
//! centered at the bottom edge of the primary monitor and an × close
//! button in its top-right corner — driven by a 1 s poll thread over
//! the kumod HTTP API. The rest of the screen stays clickable: the
//! windows are only as large as their rounded-rectangle regions.
//!
//! HTTP is hand-rolled on `std::net::TcpStream` instead of going
//! through `kumo_client`: kumod deliberately does not depend on
//! `kumo_client` (that would drag its reqwest + tokio-tungstenite
//! stack into this small standalone process), and the overlay needs
//! only three calls (GET session, POST takeover, POST stop) against a
//! loopback `http://` base. The two DTO fields the overlay reads
//! (`state`, `holder`) are extracted with a small targeted scanner.
//!
//! The poll thread never touches a window: it stores the snapshot in
//! the shared state and posts `WM_APP + 0x10` to the pill window, whose
//! message handler re-reads the snapshot and shows/hides/moves the
//! windows or exits the process when the session is no longer live.

use std::time::Duration;

/// Pill window size in logical pixels. Sized for the longer label
/// ("Ajana geri ver") at the UI font size below.
pub const PILL_WIDTH: i32 = 176;
/// Pill window height in logical pixels.
pub const PILL_HEIGHT: i32 = 36;
/// Close (×) window edge length in logical pixels.
pub const CLOSE_SIZE: i32 = 36;
/// Gap between the pill and the monitor's bottom edge, and between
/// the close button and the monitor's top/right edges.
pub const EDGE_MARGIN: i32 = 12;
/// Consecutive transient poll failures (connection refused, timeout,
/// 5xx) after which the overlay exits instead of lingering as an
/// orphan against a dead daemon.
pub const MAX_TRANSIENT_POLL_ERRORS: u32 = 5;
/// Pill label while the bot holds control (click takes over).
pub const LABEL_TAKE: &str = "Devral";
/// Pill label while the user holds control (click hands back).
pub const LABEL_HAND_BACK: &str = "Ajana geri ver";

pub const POLL_INTERVAL: Duration = Duration::from_secs(1);
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the pill stays disabled after a takeover click: until the
/// holder actually changes (proven by a poll) or this elapses.
pub const TAKEOVER_DISABLE: Duration = Duration::from_secs(3);

/// Session state as read from the DTO wire string. Mirrors
/// `kumo_proto::ComputerSessionState` spellings; anything else is
/// `Unknown`, which the visibility decision treats as not-live
/// (fail-closed: the overlay exits rather than guessing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateKind {
    Off,
    Starting,
    Ready,
    BotDriving,
    UserDriving,
    BotWaiting,
    LoginPending,
    ApprovalPending,
    Stopped,
    Disconnected,
    NoDriver,
    Unknown,
}

/// Parse a DTO `state` wire string.
pub fn parse_state_wire(wire: &str) -> StateKind {
    match wire {
        "off" => StateKind::Off,
        "starting" => StateKind::Starting,
        "ready" => StateKind::Ready,
        "bot_driving" => StateKind::BotDriving,
        "user_driving" => StateKind::UserDriving,
        "bot_waiting" => StateKind::BotWaiting,
        "login_pending" => StateKind::LoginPending,
        "approval_pending" => StateKind::ApprovalPending,
        "stopped" => StateKind::Stopped,
        "disconnected" => StateKind::Disconnected,
        "no_driver" => StateKind::NoDriver,
        _ => StateKind::Unknown,
    }
}

/// Whether a session in this state is live, i.e. the overlay panel
/// belongs on screen. Everything outside the live set (Off, Stopped,
/// Disconnected, NoDriver, Unknown) ends the overlay process.
pub fn is_live_state(state: StateKind) -> bool {
    matches!(
        state,
        StateKind::Starting
            | StateKind::Ready
            | StateKind::BotDriving
            | StateKind::UserDriving
            | StateKind::BotWaiting
            | StateKind::LoginPending
            | StateKind::ApprovalPending
    )
}

/// Who holds computer control, as read from the DTO `holder` field.
/// `None` is the wire-absent/`null` case (unwired control, SEC-F4):
/// no holder is proven, so no pill can be offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HolderKind {
    Bot,
    User,
    #[default]
    None,
}

/// What the overlay should show for one polled snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayDecision {
    /// Session is not live: destroy the windows and exit.
    pub should_exit: bool,
    /// Show the takeover pill.
    pub pill_visible: bool,
    /// Pill text (`Devral` / `Ajana geri ver`) when visible.
    pub pill_label: Option<&'static str>,
    /// Show the × close button.
    pub close_visible: bool,
}

/// Pure visibility decision: live state + holder -> panel.
pub fn decide(state: StateKind, holder: HolderKind) -> OverlayDecision {
    if !is_live_state(state) {
        return OverlayDecision {
            should_exit: true,
            pill_visible: false,
            pill_label: None,
            close_visible: false,
        };
    }
    let (pill_visible, pill_label) = match holder {
        HolderKind::Bot => (true, Some(LABEL_TAKE)),
        HolderKind::User => (true, Some(LABEL_HAND_BACK)),
        HolderKind::None => (false, None),
    };
    OverlayDecision {
        should_exit: false,
        pill_visible,
        pill_label,
        close_visible: true,
    }
}

/// A monitor rectangle in logical pixels (the shape of `rcMonitor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Pill placement: horizontally centered on the monitor, `margin`
/// above its bottom edge.
pub fn pill_rect(monitor: MonitorRect, pill_w: i32, pill_h: i32, margin: i32) -> MonitorRect {
    let width = monitor.right - monitor.left;
    let x = monitor.left + (width - pill_w) / 2;
    let y = monitor.bottom - margin - pill_h;
    MonitorRect {
        left: x,
        top: y,
        right: x + pill_w,
        bottom: y + pill_h,
    }
}

/// Close-button placement: top-right corner, `margin` from both edges.
pub fn close_rect(monitor: MonitorRect, size: i32, margin: i32) -> MonitorRect {
    let x = monitor.right - margin - size;
    let y = monitor.top + margin;
    MonitorRect {
        left: x,
        top: y,
        right: x + size,
        bottom: y + size,
    }
}

/// Configuration of one overlay process (one bot's session).
#[derive(Debug, Clone)]
pub struct OverlayConfig {
    pub bot_id: String,
    /// Daemon base URL, e.g. `http://127.0.0.1:8787`.
    pub api_base: String,
}

// ---------------------------------------------------------------------
// HTTP + JSON plumbing. Compiled on Windows (the overlay process) and
// in tests (the local fixtures below exercise the same code paths);
// the pure decision layer above is platform-independent.

#[cfg(any(windows, test))]
mod http {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use tracing::{info, warn};

    use super::{
        HolderKind, OverlayConfig, StateKind, MAX_TRANSIENT_POLL_ERRORS, TAKEOVER_DISABLE,
    };

    /// One HTTP response: status code plus decoded body text.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct HttpResponse {
        pub status: u16,
        pub body: String,
    }

    /// JSON-escape a string for embedding in a request body.
    pub fn json_escape(value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        for c in value.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    out.push_str(&format!("\\u{:04x}", c as u32));
                }
                c => out.push(c),
            }
        }
        out
    }

    /// Extract the first string value of a JSON object field, e.g.
    /// `extract_string_field(body, "state")`. Returns `None` when the
    /// field is absent or its value is not a string (e.g. `null`).
    /// A closing quote is required in the needle, so `"holder_since"`
    /// never matches a `"holder"` search.
    pub fn extract_string_field(body: &str, field: &str) -> Option<String> {
        let needle = format!("\"{field}\"");
        let start = body.find(&needle)?;
        let rest = &body[start + needle.len()..];
        let colon = rest.find(':')?;
        let mut chars = rest[colon + 1..].trim_start().chars();
        if chars.next()? != '"' {
            return None;
        }
        let mut out = String::new();
        loop {
            match chars.next()? {
                '"' => return Some(out),
                '\\' => match chars.next()? {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000c}'),
                    'u' => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if hex.len() < 4 {
                            return None;
                        }
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
    }

    /// DTO `state` -> [`StateKind`] (unknown spellings -> `Unknown`).
    pub fn extract_state(body: &str) -> StateKind {
        extract_string_field(body, "state")
            .as_deref()
            .map(super::parse_state_wire)
            .unwrap_or(StateKind::Unknown)
    }

    /// DTO `holder` -> [`HolderKind`]; absent/`null`/other -> `None`.
    pub fn extract_holder(body: &str) -> HolderKind {
        match extract_string_field(body, "holder").as_deref() {
            Some("bot") => HolderKind::Bot,
            Some("user") => HolderKind::User,
            _ => HolderKind::None,
        }
    }

    /// Percent-encode one path segment (RFC 3986 unreserved kept).
    pub fn encode_path_segment(segment: &str) -> String {
        let mut out = String::new();
        for &byte in segment.as_bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    out.push(byte as char)
                }
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    }

    /// `/api/bots/{id}/computer{suffix}` for one bot.
    pub fn session_path(bot_id: &str, suffix: &str) -> String {
        format!("/api/bots/{}/computer{suffix}", encode_path_segment(bot_id))
    }

    /// Strip an `http://` base down to its `host:port` authority.
    /// Only plain HTTP is supported: the daemon serves loopback HTTP
    /// and the overlay never needs TLS.
    pub fn parse_api_base_hostport(api_base: &str) -> Result<String, String> {
        let rest = api_base.strip_prefix("http://").ok_or_else(|| {
            format!("unsupported api-base '{api_base}': only http:// is supported")
        })?;
        let hostport = rest.split('/').next().unwrap_or_default().trim();
        if hostport.is_empty() {
            return Err(format!("unsupported api-base '{api_base}': missing host"));
        }
        Ok(hostport.to_string())
    }

    /// Build one HTTP/1.1 request (connection-close, optional JSON body).
    pub fn build_request(method: &str, hostport: &str, path: &str, body: Option<&str>) -> String {
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\n\
             host: {hostport}\r\n\
             accept: application/json\r\n\
             connection: close\r\n"
        );
        if let Some(body) = body {
            request.push_str("content-type: application/json\r\n");
            request.push_str(&format!("content-length: {}\r\n", body.len()));
        }
        request.push_str("\r\n");
        if let Some(body) = body {
            request.push_str(body);
        }
        request
    }

    /// Outcome of a chunked-body decode attempt.
    #[derive(Debug, PartialEq, Eq)]
    pub enum ChunkDecode {
        Complete(Vec<u8>),
        Incomplete,
        Invalid,
    }

    /// Decode an HTTP/1.1 `chunked` body (chunk extensions ignored,
    /// trailers consumed up to the empty line).
    pub fn decode_chunked(input: &[u8]) -> ChunkDecode {
        let mut out: Vec<u8> = Vec::new();
        let mut pos = 0usize;
        loop {
            let Some(line_end) = find_crlf(&input[pos..]) else {
                return ChunkDecode::Incomplete;
            };
            let line = String::from_utf8_lossy(&input[pos..pos + line_end]).into_owned();
            let size_token = line.split(';').next().unwrap_or("").trim();
            let Ok(size) = usize::from_str_radix(size_token, 16) else {
                return ChunkDecode::Invalid;
            };
            pos += line_end + 2;
            if size == 0 {
                loop {
                    let Some(end) = find_crlf(&input[pos..]) else {
                        return ChunkDecode::Incomplete;
                    };
                    pos += end + 2;
                    if end == 0 {
                        return ChunkDecode::Complete(out);
                    }
                }
            }
            // `pos + size + 2` must never overflow: a hostile size token
            // (e.g. `ffffffffffffffff`) parses fine as `usize` but the
            // addition would panic in debug / wrap in release. An end
            // position that cannot be represented is `Invalid`, while a
            // merely-not-yet-arrived body stays `Incomplete` (the
            // streaming reader re-calls with more bytes).
            let Some(chunk_end) = pos.checked_add(size).and_then(|end| end.checked_add(2)) else {
                return ChunkDecode::Invalid;
            };
            if input.len() < chunk_end {
                return ChunkDecode::Incomplete;
            }
            out.extend_from_slice(&input[pos..pos + size]);
            if &input[pos + size..pos + size + 2] != b"\r\n" {
                return ChunkDecode::Invalid;
            }
            pos = chunk_end;
        }
    }

    fn find_crlf(haystack: &[u8]) -> Option<usize> {
        haystack.windows(2).position(|w| w == b"\r\n")
    }

    fn find_header_end(buf: &[u8]) -> Option<usize> {
        buf.windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|pos| pos + 4)
    }

    fn header_value(head_lower: &str, name: &str) -> Option<String> {
        for line in head_lower.lines() {
            if let Some((key, value)) = line.split_once(':') {
                if key.trim() == name {
                    return Some(value.trim().to_string());
                }
            }
        }
        None
    }

    fn is_chunked(head_lower: &str) -> bool {
        header_value(head_lower, "transfer-encoding").is_some_and(|value| value.contains("chunked"))
    }

    fn content_length(head_lower: &str) -> Option<usize> {
        header_value(head_lower, "content-length")?.parse().ok()
    }

    /// Whether `buf` already holds a whole response (headers plus a
    /// body complete per its framing), so the reader may stop without
    /// waiting for EOF.
    pub fn framing_complete(buf: &[u8]) -> bool {
        let Some(head_end) = find_header_end(buf) else {
            return false;
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
        if is_chunked(&head) {
            return decode_chunked(&buf[head_end..]) != ChunkDecode::Incomplete;
        }
        match content_length(&head) {
            Some(len) => buf.len() - head_end >= len,
            None => false,
        }
    }

    /// Parse a full raw HTTP response into status + body text.
    pub fn parse_http_response(raw: &[u8]) -> Result<HttpResponse, String> {
        let head_end = find_header_end(raw).ok_or("incomplete HTTP response")?;
        let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
        let status_line = head.lines().next().unwrap_or_default();
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|token| token.parse().ok())
            .ok_or_else(|| format!("malformed HTTP status line '{status_line}'"))?;
        let head_lower = head.to_lowercase();
        let body_bytes: Vec<u8> = if is_chunked(&head_lower) {
            match decode_chunked(&raw[head_end..]) {
                ChunkDecode::Complete(bytes) => bytes,
                ChunkDecode::Incomplete => return Err("incomplete chunked body".to_string()),
                ChunkDecode::Invalid => return Err("invalid chunked body".to_string()),
            }
        } else {
            let available = &raw[head_end..];
            match content_length(&head_lower) {
                Some(len) => available[..len.min(available.len())].to_vec(),
                None => available.to_vec(),
            }
        };
        Ok(HttpResponse {
            status,
            body: String::from_utf8_lossy(&body_bytes).into_owned(),
        })
    }

    /// Read one response from `stream`, stopping as soon as its
    /// framing is complete or the peer closes.
    fn read_http_response(stream: &mut TcpStream) -> Result<Vec<u8>, String> {
        const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            if framing_complete(&buf) || buf.len() >= MAX_RESPONSE_BYTES {
                break;
            }
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(err) => return Err(format!("reading response failed: {err}")),
            }
        }
        Ok(buf)
    }

    /// One blocking HTTP round-trip against the daemon.
    pub fn http_request(
        api_base: &str,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<HttpResponse, String> {
        let hostport = parse_api_base_hostport(api_base)?;
        let request = build_request(method, &hostport, path, body);
        let mut stream = TcpStream::connect(&hostport)
            .map_err(|err| format!("connecting to {hostport} failed: {err}"))?;
        stream
            .set_read_timeout(Some(super::HTTP_TIMEOUT))
            .map_err(|err| format!("setting read timeout failed: {err}"))?;
        stream
            .set_write_timeout(Some(super::HTTP_TIMEOUT))
            .map_err(|err| format!("setting write timeout failed: {err}"))?;
        stream
            .write_all(request.as_bytes())
            .map_err(|err| format!("sending request failed: {err}"))?;
        let raw = read_http_response(&mut stream)?;
        parse_http_response(&raw)
    }

    /// Result of one session poll.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum PollFetch {
        /// 200 with the parsed state/holder pair.
        Snapshot {
            state: StateKind,
            holder: HolderKind,
        },
        /// 404: the bot (hence its session) is gone — not live.
        NotLive,
        /// Anything else (connect/timeout/5xx/parse): transient.
        Transient(String),
    }

    /// `GET /api/bots/{id}/computer` classified for the poll loop.
    pub fn fetch_snapshot(config: &OverlayConfig) -> PollFetch {
        let path = session_path(&config.bot_id, "");
        match http_request(&config.api_base, "GET", &path, None) {
            Ok(response) if response.status == 200 => PollFetch::Snapshot {
                state: extract_state(&response.body),
                holder: extract_holder(&response.body),
            },
            Ok(response) if response.status == 404 => PollFetch::NotLive,
            Ok(response) => PollFetch::Transient(format!("http {}", response.status)),
            Err(err) => PollFetch::Transient(err),
        }
    }

    /// Fresh takeover `request_id` (`{bot_id}-overlay-{pid}-{seq}`),
    /// following the `{bot_id}-…` replay-key shape the Rune worker
    /// uses (`format!("{}-{}", bot_id, next_id("takeover"))`).
    pub fn make_takeover_request_id(bot_id: &str, pid: u32, seq: u64) -> String {
        format!("{bot_id}-overlay-{pid}-{seq}")
    }

    /// `POST .../takeover` body for one action (`"take"` / `"hand_back"`).
    pub fn build_takeover_body(action_wire: &str, request_id: &str) -> String {
        format!(
            "{{\"action\":\"{}\",\"request_id\":\"{}\"}}",
            json_escape(action_wire),
            json_escape(request_id)
        )
    }

    /// `POST .../stop` body: `ComputerStopRequest { reason: None }`.
    pub fn build_stop_body() -> String {
        "{\"reason\":null}".to_string()
    }

    /// POST takeover; returns the HTTP status on any answered request.
    pub fn post_takeover(
        config: &OverlayConfig,
        action_wire: &str,
        request_id: &str,
    ) -> Result<u16, String> {
        let body = build_takeover_body(action_wire, request_id);
        let path = session_path(&config.bot_id, "/takeover");
        Ok(http_request(&config.api_base, "POST", &path, Some(&body))?.status)
    }

    /// POST stop; returns the HTTP status on any answered request.
    pub fn post_stop(config: &OverlayConfig) -> Result<u16, String> {
        let body = build_stop_body();
        let path = session_path(&config.bot_id, "/stop");
        Ok(http_request(&config.api_base, "POST", &path, Some(&body))?.status)
    }

    /// Wire action for the pill click, by current holder.
    pub fn takeover_action_wire(holder: HolderKind) -> Option<&'static str> {
        match holder {
            HolderKind::Bot => Some("take"),
            HolderKind::User => Some("hand_back"),
            HolderKind::None => None,
        }
    }

    /// Pill disabled after a click until the holder changes (proven
    /// by a poll) or [`TAKEOVER_DISABLE`] elapses — double-click and
    /// retry storms cannot send a second takeover.
    pub fn takeover_disabled_at(
        holder_at_click: Option<HolderKind>,
        clicked_at: Option<Instant>,
        current_holder: HolderKind,
        now: Instant,
    ) -> bool {
        match (holder_at_click, clicked_at) {
            (Some(clicked_holder), Some(at)) if clicked_holder == current_holder => {
                now.saturating_duration_since(at) < TAKEOVER_DISABLE
            }
            _ => false,
        }
    }

    /// One polled snapshot plus the decision derived from it.
    #[allow(dead_code)] // `state` is read by the Win32 refresh layer
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Snapshot {
        pub state: StateKind,
        pub holder: HolderKind,
        pub decision: super::OverlayDecision,
    }

    /// Mutable overlay state shared by the poll thread, the click
    /// threads, and the UI (window) thread.
    #[allow(dead_code)] // fields are read/written across the Win32 layer boundary
    #[derive(Debug, Default)]
    pub struct SharedState {
        pub snapshot: Option<Snapshot>,
        /// Set by the poll thread when the overlay must exit.
        pub exited: bool,
        pub transient_errors: u32,
        pub takeover_holder_at_click: Option<HolderKind>,
        pub takeover_clicked_at: Option<Instant>,
        pub stop_clicked_at: Option<Instant>,
        pub hover_pill: bool,
        pub hover_close: bool,
        /// UI-thread repaint caches (label/disabled as last painted).
        pub shown_label: Option<String>,
        pub shown_disabled: bool,
        pub shown_stop_disabled: bool,
    }

    /// Everything the poll/click/UI threads share. The window handles
    /// live here as atomics because the poll thread needs the pill
    /// handle to post `WM_APP + 0x10` without touching Win32 itself.
    #[allow(dead_code)] // window handles are consumed by the Win32 layer
    pub struct Shared {
        pub config: OverlayConfig,
        pub state: Mutex<SharedState>,
        pub pill_hwnd: AtomicUsize,
        pub close_hwnd: AtomicUsize,
        pub takeover_seq: AtomicU64,
    }

    #[allow(dead_code)] // driven by the Win32 layer on Windows
    impl Shared {
        pub fn new(config: OverlayConfig) -> Self {
            Self {
                config,
                state: Mutex::new(SharedState::default()),
                pill_hwnd: AtomicUsize::new(0),
                close_hwnd: AtomicUsize::new(0),
                takeover_seq: AtomicU64::new(1),
            }
        }

        pub fn pill_disabled_now(&self, now: Instant) -> bool {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let current = state.snapshot.map(|s| s.holder);
            match current {
                Some(holder) => takeover_disabled_at(
                    state.takeover_holder_at_click,
                    state.takeover_clicked_at,
                    holder,
                    now,
                ),
                None => false,
            }
        }

        pub fn stop_disabled_now(&self, now: Instant) -> bool {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            match state.stop_clicked_at {
                Some(at) => now.saturating_duration_since(at) < Duration::from_secs(3),
                None => false,
            }
        }
    }

    /// Poll loop: GET every second, store the snapshot, call `notify`
    /// (the Win32 layer posts `WM_APP + 0x10` there). Exits — via
    /// `exited` in the shared state — when the session leaves the live
    /// set, when the bot is gone (404), or after
    /// [`MAX_TRANSIENT_POLL_ERRORS`] consecutive failures.
    #[allow(dead_code)] // driven by the Win32 layer; fetch paths are test-covered
    pub fn poll_loop(shared: &Shared, notify: impl Fn()) {
        let mut consecutive_errors: u32 = 0;
        loop {
            match fetch_snapshot(&shared.config) {
                PollFetch::Snapshot { state, holder } => {
                    consecutive_errors = 0;
                    let decision = super::decide(state, holder);
                    let should_exit = decision.should_exit;
                    {
                        let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        guard.snapshot = Some(Snapshot {
                            state,
                            holder,
                            decision,
                        });
                        guard.transient_errors = 0;
                        guard.exited = should_exit;
                    }
                    notify();
                    if should_exit {
                        break;
                    }
                }
                PollFetch::NotLive => {
                    warn!(
                        bot_id = %shared.config.bot_id,
                        "computer session poll: bot not found; overlay exits"
                    );
                    {
                        let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        guard.exited = true;
                    }
                    notify();
                    break;
                }
                PollFetch::Transient(err) => {
                    consecutive_errors += 1;
                    let give_up = consecutive_errors >= MAX_TRANSIENT_POLL_ERRORS;
                    warn!(
                        bot_id = %shared.config.bot_id,
                        error = %err,
                        consecutive_errors,
                        "computer session poll failed"
                    );
                    {
                        let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        guard.transient_errors = consecutive_errors;
                        if give_up {
                            guard.exited = true;
                        }
                    }
                    notify();
                    if give_up {
                        break;
                    }
                }
            }
            std::thread::sleep(super::POLL_INTERVAL);
        }
    }

    /// Pill click (UI thread): guard against doubles, then POST the
    /// takeover on a fresh thread so the window loop never blocks.
    #[allow(dead_code)] // called from the Win32 window procedure
    pub fn on_pill_click(shared: &Arc<Shared>) {
        let now = Instant::now();
        let pending = {
            let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(snapshot) = guard.snapshot else {
                return;
            };
            if snapshot.decision.should_exit || !snapshot.decision.pill_visible {
                return;
            }
            if takeover_disabled_at(
                guard.takeover_holder_at_click,
                guard.takeover_clicked_at,
                snapshot.holder,
                now,
            ) {
                return;
            }
            let Some(action) = takeover_action_wire(snapshot.holder) else {
                return;
            };
            let seq = shared.takeover_seq.fetch_add(1, Ordering::SeqCst);
            let request_id =
                make_takeover_request_id(&shared.config.bot_id, std::process::id(), seq);
            guard.takeover_holder_at_click = Some(snapshot.holder);
            guard.takeover_clicked_at = Some(now);
            (action.to_string(), request_id)
        };
        let (action, request_id) = pending;
        let config = shared.config.clone();
        std::thread::spawn(move || match post_takeover(&config, &action, &request_id) {
            Ok(status) if (200..300).contains(&status) => {
                info!(
                    bot_id = %config.bot_id,
                    action = %action,
                    request_id = %request_id,
                    "computer takeover posted from overlay"
                );
            }
            Ok(status) => {
                warn!(
                    bot_id = %config.bot_id,
                    action = %action,
                    status,
                    "computer takeover POST answered non-2xx from overlay"
                );
            }
            Err(err) => {
                warn!(
                    bot_id = %config.bot_id,
                    action = %action,
                    error = %err,
                    "computer takeover POST failed from overlay"
                );
            }
        });
    }

    /// × click (UI thread): POST stop on a fresh thread, guarded
    /// against double clicks for the same 3 s window.
    #[allow(dead_code)] // called from the Win32 window procedure
    pub fn on_close_click(shared: &Arc<Shared>) {
        let now = Instant::now();
        {
            let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(snapshot) = guard.snapshot else {
                return;
            };
            if snapshot.decision.should_exit || !snapshot.decision.close_visible {
                return;
            }
            if let Some(at) = guard.stop_clicked_at {
                if now.saturating_duration_since(at) < Duration::from_secs(3) {
                    return;
                }
            }
            guard.stop_clicked_at = Some(now);
        }
        let config = shared.config.clone();
        std::thread::spawn(move || match post_stop(&config) {
            Ok(status) if (200..300).contains(&status) => {
                info!(bot_id = %config.bot_id, "computer stop posted from overlay");
            }
            Ok(status) => {
                warn!(
                    bot_id = %config.bot_id,
                    status,
                    "computer stop POST answered non-2xx from overlay"
                );
            }
            Err(err) => {
                warn!(
                    bot_id = %config.bot_id,
                    error = %err,
                    "computer stop POST failed from overlay"
                );
            }
        });
    }
}

// ---------------------------------------------------------------------
// Entry point. Session spawn is the caller's job; this runs the
// process until the session goes away.

/// Run the overlay for one bot until its computer session is no
/// longer live. Windows-only at runtime; other platforms error.
#[cfg(windows)]
pub fn run_computer_overlay(bot_id: String, api_base: String) -> Result<(), String> {
    win32::run(OverlayConfig { bot_id, api_base })
}

/// Run the overlay for one bot until its computer session is no
/// longer live. Windows-only at runtime; other platforms error.
#[cfg(not(windows))]
pub fn run_computer_overlay(_bot_id: String, _api_base: String) -> Result<(), String> {
    Err("the computer overlay is Windows-only".to_string())
}

// ---------------------------------------------------------------------
// Win32 windowing layer.

#[cfg(windows)]
mod win32 {
    // Win32 handle aliases below mirror the SDK names (HWND, HDC, ...).
    #![allow(clippy::upper_case_acronyms)]

    use std::ffi::c_void;
    use std::sync::{Arc, OnceLock};

    use tracing::{info, warn};

    use super::http::{on_close_click, on_pill_click, poll_loop, Shared};
    use super::{
        close_rect, pill_rect, MonitorRect, OverlayConfig, CLOSE_SIZE, EDGE_MARGIN, PILL_HEIGHT,
        PILL_WIDTH,
    };

    type HWND = *mut c_void;
    type HDC = *mut c_void;
    type HFONT = *mut c_void;
    type HBRUSH = *mut c_void;
    type HRGN = *mut c_void;
    type HGDIOBJ = *mut c_void;
    type HMONITOR = *mut c_void;

    /// `WM_APP + 0x10`: the poll thread has a fresh snapshot.
    const WM_APP_POLL: u32 = 0x8000 + 0x10;
    const WM_PAINT: u32 = 0x000F;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_DESTROY: u32 = 0x0002;
    const WM_TIMER: u32 = 0x0113;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const WM_DISPLAYCHANGE: u32 = 0x007E;

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

    const SW_HIDE: i32 = 0;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const SWP_NOACTIVATE: u32 = 0x0010;

    const MONITOR_DEFAULTTOPRIMARY: u32 = 2;
    /// `WDA_EXCLUDEFROMCAPTURE` (Windows 10 2004+): the window is
    /// excluded from screen-capture surfaces, so the agent's own
    /// screenshots never contain the overlay.
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;

    const TIMER_ID: usize = 1;
    const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

    // Fixed dark theme.
    const COLOR_BG: (u8, u8, u8) = (0x14, 0x15, 0x19);
    const COLOR_BG_HOVER: (u8, u8, u8) = (0x23, 0x26, 0x2E);
    const COLOR_BG_DISABLED: (u8, u8, u8) = (0x19, 0x1B, 0x20);
    const COLOR_BORDER: (u8, u8, u8) = (0x3A, 0x3F, 0x4A);
    const COLOR_TEXT: (u8, u8, u8) = (0xF2, 0xF3, 0xF5);
    const COLOR_TEXT_DISABLED: (u8, u8, u8) = (0x8A, 0x8F, 0x98);

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[allow(dead_code)] // fields are written/read by the OS across the FFI boundary
    #[repr(C)]
    struct PaintStruct {
        hdc: HDC,
        f_erase: i32,
        rc_paint: Rect,
        f_restore: i32,
        f_inc_update: i32,
        rgb_reserved: [u8; 32],
    }

    #[allow(dead_code)] // fields are filled by GetMessageW across the FFI boundary
    #[repr(C)]
    struct Msg {
        hwnd: HWND,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    type WndProc = unsafe extern "system" fn(HWND, u32, usize, isize) -> isize;

    #[allow(dead_code)] // fields are consumed by RegisterClassW across the FFI boundary
    #[repr(C)]
    struct WndClass {
        style: u32,
        wnd_proc: Option<WndProc>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: *mut c_void,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: *mut c_void,
        menu_name: *const u16,
        class_name: *const u16,
    }

    #[allow(dead_code)] // rc_work/flags are filled by GetMonitorInfoW across the FFI boundary
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        flags: u32,
    }

    #[allow(dead_code)] // fields are consumed by TrackMouseEvent across the FFI boundary
    #[repr(C)]
    struct TrackMouseEvent {
        cb_size: u32,
        flags: u32,
        hwnd_track: HWND,
        hover_time: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClass) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: HWND,
            menu: *mut c_void,
            instance: *mut c_void,
            param: *const c_void,
        ) -> HWND;
        fn DefWindowProcW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn ShowWindow(hwnd: HWND, show: i32) -> i32;
        fn DestroyWindow(hwnd: HWND) -> i32;
        fn PostQuitMessage(exit_code: i32);
        fn GetMessageW(msg: *mut Msg, hwnd: HWND, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn PostMessageW(hwnd: HWND, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn InvalidateRect(hwnd: HWND, rect: *const Rect, erase: i32) -> i32;
        fn GetClientRect(hwnd: HWND, rect: *mut Rect) -> i32;
        fn BeginPaint(hwnd: HWND, paint: *mut PaintStruct) -> HDC;
        fn EndPaint(hwnd: HWND, paint: *const PaintStruct) -> i32;
        fn SetWindowRgn(hwnd: HWND, region: HRGN, redraw: i32) -> i32;
        fn SetWindowPos(
            hwnd: HWND,
            after: HWND,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
        fn MonitorFromPoint(point: Point, flags: u32) -> HMONITOR;
        fn GetMonitorInfoW(monitor: HMONITOR, info: *mut MonitorInfo) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn SetWindowDisplayAffinity(hwnd: HWND, affinity: u32) -> i32;
        fn TrackMouseEvent(track: *mut TrackMouseEvent) -> i32;
        fn LoadCursorW(instance: *mut c_void, cursor: *const u16) -> *mut c_void;
        fn SetTimer(hwnd: HWND, id: usize, milliseconds: u32, proc: *const c_void) -> usize;
        fn KillTimer(hwnd: HWND, id: usize) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateRoundRectRgn(
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            ellipse_w: i32,
            ellipse_h: i32,
        ) -> HRGN;
        fn CreateSolidBrush(color: u32) -> HBRUSH;
        fn FillRgn(dc: HDC, region: HRGN, brush: HBRUSH) -> i32;
        fn FrameRgn(dc: HDC, region: HRGN, brush: HBRUSH, width: i32, height: i32) -> i32;
        fn SelectObject(dc: HDC, object: HGDIOBJ) -> HGDIOBJ;
        fn DeleteObject(object: HGDIOBJ) -> i32;
        fn CreateFontW(
            height: i32,
            width: i32,
            escapement: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike_out: u32,
            charset: u32,
            output_precision: u32,
            clip_precision: u32,
            quality: u32,
            pitch_and_family: u32,
            face: *const u16,
        ) -> HFONT;
        fn SetBkMode(dc: HDC, mode: i32) -> i32;
        fn SetTextColor(dc: HDC, color: u32) -> u32;
        fn DrawTextW(dc: HDC, text: *const u16, length: i32, rect: *mut Rect, format: u32) -> i32;
    }

    static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

    fn shared() -> Option<&'static Arc<Shared>> {
        SHARED.get()
    }

    fn wide(text: &str) -> Vec<u16> {
        let mut out: Vec<u16> = text.encode_utf16().collect();
        out.push(0);
        out
    }

    /// `COLORREF` packing for an (r, g, b) triple.
    fn color_ref((r, g, b): (u8, u8, u8)) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    /// Primary monitor `rcMonitor` via `MonitorFromPoint` +
    /// `GetMonitorInfoW` (never `SM_CXSCREEN` as the primary source).
    fn primary_monitor_rect() -> MonitorRect {
        let fallback = || MonitorRect {
            left: 0,
            top: 0,
            // SAFETY of the fallback numbers is irrelevant: they are
            // only used if the monitor APIs themselves fail.
            right: unsafe { GetSystemMetrics(0) }.max(1),
            bottom: unsafe { GetSystemMetrics(1) }.max(1),
        };
        unsafe {
            let monitor = MonitorFromPoint(Point { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            if monitor.is_null() {
                return fallback();
            }
            let mut info: MonitorInfo = std::mem::zeroed();
            info.cb_size = std::mem::size_of::<MonitorInfo>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return fallback();
            }
            MonitorRect {
                left: info.rc_monitor.left,
                top: info.rc_monitor.top,
                right: info.rc_monitor.right,
                bottom: info.rc_monitor.bottom,
            }
        }
    }

    fn is_close_window(hwnd: HWND, shared: &Shared) -> bool {
        hwnd as usize == shared.close_hwnd.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn post_poll(pill_hwnd_raw: usize) {
        if pill_hwnd_raw == 0 {
            return;
        }
        // SAFETY: pill_hwnd_raw is a live HWND value handed over by
        // the UI thread before the poll thread starts; PostMessageW
        // on a stale handle simply fails and is ignored.
        unsafe {
            PostMessageW(pill_hwnd_raw as HWND, WM_APP_POLL, 0, 0);
        }
    }

    /// Exclude one window from capture surfaces. Failure (pre-2004
    /// Windows) is logged and tolerated: the overlay still works,
    /// it just becomes visible to the agent's screenshots.
    fn apply_display_affinity(hwnd: HWND) {
        // SAFETY: hwnd is a window this process just created.
        let ok = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };
        if ok == 0 {
            // SAFETY: plain last-error read right after the failure.
            let err = unsafe { GetLastError() };
            warn!(
                error_code = err,
                "SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) failed; \
                 overlay may appear in agent screen captures"
            );
        }
    }

    /// Apply the shared snapshot to both windows: position, show/hide,
    /// or destroy+exit when the session is no longer live.
    fn refresh_windows(shared: &Shared) {
        let (exited, snapshot) = {
            let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            (guard.exited, guard.snapshot)
        };
        let pill = shared.pill_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
        let close = shared.close_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;

        if exited {
            // SAFETY: both handles are this thread's own windows;
            // DestroyWindow posts WM_DESTROY, which quits the loop.
            unsafe {
                if !pill.is_null() {
                    DestroyWindow(pill);
                }
                if !close.is_null() {
                    DestroyWindow(close);
                }
            }
            return;
        }

        let monitor = primary_monitor_rect();
        let now = std::time::Instant::now();
        let topmost = (-1_isize) as HWND;

        match snapshot {
            Some(snap) if snap.decision.pill_visible => {
                let rect = pill_rect(monitor, PILL_WIDTH, PILL_HEIGHT, EDGE_MARGIN);
                // SAFETY: pill is this thread's window; NOACTIVATE
                // keeps focus exactly where the agent/user left it.
                unsafe {
                    SetWindowPos(
                        pill,
                        topmost,
                        rect.left,
                        rect.top,
                        PILL_WIDTH,
                        PILL_HEIGHT,
                        SWP_NOACTIVATE,
                    );
                    ShowWindow(pill, SW_SHOWNOACTIVATE);
                }
                let label = snap.decision.pill_label.map(str::to_string);
                let disabled = shared.pill_disabled_now(now);
                let changed = {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    let changed = guard.shown_label != label || guard.shown_disabled != disabled;
                    guard.shown_label = label;
                    guard.shown_disabled = disabled;
                    changed
                };
                if changed {
                    // SAFETY: repaint request on our own window.
                    unsafe {
                        InvalidateRect(pill, std::ptr::null(), 0);
                    }
                }
            }
            _ => {
                // SAFETY: hiding our own window.
                unsafe {
                    ShowWindow(pill, SW_HIDE);
                }
            }
        }

        match snapshot {
            Some(snap) if snap.decision.close_visible => {
                let rect = close_rect(monitor, CLOSE_SIZE, EDGE_MARGIN);
                // SAFETY: NOACTIVATE placement of our own window.
                unsafe {
                    SetWindowPos(
                        close,
                        topmost,
                        rect.left,
                        rect.top,
                        CLOSE_SIZE,
                        CLOSE_SIZE,
                        SWP_NOACTIVATE,
                    );
                    ShowWindow(close, SW_SHOWNOACTIVATE);
                }
                let stop_disabled = shared.stop_disabled_now(now);
                let changed = {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    let changed = guard.shown_stop_disabled != stop_disabled;
                    guard.shown_stop_disabled = stop_disabled;
                    changed
                };
                if changed {
                    // SAFETY: repaint request on our own window.
                    unsafe {
                        InvalidateRect(close, std::ptr::null(), 0);
                    }
                }
            }
            _ => {
                // SAFETY: hiding our own window.
                unsafe {
                    ShowWindow(close, SW_HIDE);
                }
            }
        }
    }

    /// GDI paint: rounded-rect fill + 1 px border + centered label.
    /// All GDI objects created here are deleted before returning.
    fn paint_window(hwnd: HWND, close_button: bool) {
        let shared = shared();
        let now = std::time::Instant::now();
        // SAFETY: BeginPaint/EndPaint pair on our own window.
        unsafe {
            let mut paint: PaintStruct = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if dc.is_null() {
                return;
            }
            let mut client = Rect::default();
            GetClientRect(hwnd, &mut client);
            let width = (client.right - client.left).max(1);
            let height = (client.bottom - client.top).max(1);

            let (label, disabled, hovered) = match shared {
                Some(shared) => {
                    let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    if close_button {
                        let stop_disabled = guard.stop_clicked_at.is_some_and(|at| {
                            now.saturating_duration_since(at) < std::time::Duration::from_secs(3)
                        });
                        ("\u{00D7}".to_string(), stop_disabled, guard.hover_close)
                    } else {
                        let label = guard
                            .snapshot
                            .and_then(|s| s.decision.pill_label)
                            .unwrap_or_default()
                            .to_string();
                        let disabled = guard.snapshot.is_some_and(|s| {
                            super::http::takeover_disabled_at(
                                guard.takeover_holder_at_click,
                                guard.takeover_clicked_at,
                                s.holder,
                                now,
                            )
                        });
                        (label, disabled, guard.hover_pill)
                    }
                }
                None => (String::new(), false, false),
            };

            let bg = if disabled {
                COLOR_BG_DISABLED
            } else if hovered {
                COLOR_BG_HOVER
            } else {
                COLOR_BG
            };
            let text_color = if disabled {
                COLOR_TEXT_DISABLED
            } else {
                COLOR_TEXT
            };

            let region = CreateRoundRectRgn(0, 0, width, height, 18, 18);
            let bg_brush = CreateSolidBrush(color_ref(bg));
            if !region.is_null() && !bg_brush.is_null() {
                FillRgn(dc, region, bg_brush);
            }
            let border_brush = CreateSolidBrush(color_ref(COLOR_BORDER));
            if !region.is_null() && !border_brush.is_null() {
                FrameRgn(dc, region, border_brush, 1, 1);
            }

            let font_height = if close_button { -22 } else { -15 };
            let face = wide("Segoe UI");
            let font = CreateFontW(
                font_height,
                0,
                0,
                0,
                600, // FW_SEMIBOLD
                0,
                0,
                0,
                1, // DEFAULT_CHARSET
                0,
                0,
                0,
                0,
                face.as_ptr(),
            );
            let old_font = if font.is_null() {
                std::ptr::null_mut()
            } else {
                SelectObject(dc, font)
            };
            SetBkMode(dc, 2); // TRANSPARENT
            SetTextColor(dc, color_ref(text_color));
            let text = wide(&label);
            let mut text_rect = client;
            // DT_CENTER | DT_VCENTER | DT_SINGLELINE
            DrawTextW(dc, text.as_ptr(), -1, &mut text_rect, 0x1 | 0x4 | 0x20);
            if !font.is_null() {
                SelectObject(dc, old_font);
                DeleteObject(font);
            }
            if !bg_brush.is_null() {
                DeleteObject(bg_brush);
            }
            if !border_brush.is_null() {
                DeleteObject(border_brush);
            }
            if !region.is_null() {
                DeleteObject(region);
            }
            EndPaint(hwnd, &paint);
        }
    }

    fn set_hover(hwnd: HWND, close_button: bool, hovered: bool) {
        let Some(shared) = shared() else {
            return;
        };
        let changed = {
            let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let slot = if close_button {
                &mut guard.hover_close
            } else {
                &mut guard.hover_pill
            };
            let changed = *slot != hovered;
            *slot = hovered;
            changed
        };
        if changed {
            // SAFETY: repaint request on our own window.
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        message: u32,
        _w_param: usize,
        l_param: isize,
    ) -> isize {
        match message {
            WM_PAINT => {
                let close_button = shared().is_some_and(|s| is_close_window(hwnd, s));
                paint_window(hwnd, close_button);
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEMOVE => {
                let x = (l_param & 0xFFFF) as i16 as i32;
                let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                let close_button = shared().is_some_and(|s| is_close_window(hwnd, s));
                let size = if close_button {
                    (CLOSE_SIZE, CLOSE_SIZE)
                } else {
                    (PILL_WIDTH, PILL_HEIGHT)
                };
                set_hover(
                    hwnd,
                    close_button,
                    x >= 0 && y >= 0 && x < size.0 && y < size.1,
                );
                // SAFETY: our own window + a fully-initialized struct.
                let mut track = TrackMouseEvent {
                    cb_size: std::mem::size_of::<TrackMouseEvent>() as u32,
                    flags: 0x2, // TME_LEAVE
                    hwnd_track: hwnd,
                    hover_time: 0,
                };
                TrackMouseEvent(&mut track);
                0
            }
            WM_MOUSELEAVE => {
                let close_button = shared().is_some_and(|s| is_close_window(hwnd, s));
                set_hover(hwnd, close_button, false);
                0
            }
            WM_LBUTTONUP => {
                if let Some(shared) = shared() {
                    if is_close_window(hwnd, shared) {
                        on_close_click(shared);
                    } else {
                        on_pill_click(shared);
                    }
                }
                0
            }
            WM_TIMER | WM_APP_POLL | WM_DISPLAYCHANGE => {
                if let Some(shared) = shared() {
                    refresh_windows(shared);
                }
                0
            }
            WM_DESTROY => {
                // SAFETY: plain quit post; the message loop ends.
                KillTimer(hwnd, TIMER_ID);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, _w_param, l_param),
        }
    }

    /// Create the two hidden popup windows and hand them their
    /// rounded-rectangle regions (clicks outside the rounded shape
    /// fall through to the window underneath).
    fn create_windows(shared: &Shared) -> Result<(), String> {
        let class_name = wide("KumoComputerOverlay");
        // SAFETY: plain module-handle query for this process.
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        // SAFETY: class struct lives until RegisterClassW returns
        // (it copies the struct); the name buffer outlives the call.
        unsafe {
            let cursor = LoadCursorW(module, 32512usize as *const u16); // IDC_ARROW
            let class = WndClass {
                style: 0,
                wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: module,
                h_icon: std::ptr::null_mut(),
                h_cursor: cursor,
                hbr_background: std::ptr::null_mut(),
                menu_name: std::ptr::null(),
                class_name: class_name.as_ptr(),
            };
            if RegisterClassW(&class) == 0 {
                let err = GetLastError();
                if err != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(format!("RegisterClassW failed: {err}"));
                }
            }
        }

        let monitor = primary_monitor_rect();
        let pill = pill_rect(monitor, PILL_WIDTH, PILL_HEIGHT, EDGE_MARGIN);
        let close = close_rect(monitor, CLOSE_SIZE, EDGE_MARGIN);
        let ex_style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW;
        let pill_title = wide("");
        let pill_hwnd = {
            // SAFETY: window created hidden (no WS_VISIBLE); shown
            // later via SW_SHOWNOACTIVATE from the UI refresh path.
            let hwnd = unsafe {
                CreateWindowExW(
                    ex_style,
                    class_name.as_ptr(),
                    pill_title.as_ptr(),
                    WS_POPUP,
                    pill.left,
                    pill.top,
                    PILL_WIDTH,
                    PILL_HEIGHT,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    module,
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                // SAFETY: last-error read after the failed create.
                let err = unsafe { GetLastError() };
                return Err(format!("CreateWindowExW (pill) failed: {err}"));
            }
            hwnd
        };
        let close_hwnd = {
            // SAFETY: same as the pill creation above.
            let hwnd = unsafe {
                CreateWindowExW(
                    ex_style,
                    class_name.as_ptr(),
                    pill_title.as_ptr(),
                    WS_POPUP,
                    close.left,
                    close.top,
                    CLOSE_SIZE,
                    CLOSE_SIZE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    module,
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                // SAFETY: last-error read after the failed create.
                let err = unsafe { GetLastError() };
                // SAFETY: our own pill window; cleanup on the way out.
                unsafe {
                    DestroyWindow(pill_hwnd);
                }
                return Err(format!("CreateWindowExW (close) failed: {err}"));
            }
            hwnd
        };

        shared
            .pill_hwnd
            .store(pill_hwnd as usize, std::sync::atomic::Ordering::SeqCst);
        shared
            .close_hwnd
            .store(close_hwnd as usize, std::sync::atomic::Ordering::SeqCst);

        // SAFETY: SetWindowRgn takes ownership of each region.
        unsafe {
            let pill_region = CreateRoundRectRgn(0, 0, PILL_WIDTH, PILL_HEIGHT, 18, 18);
            if !pill_region.is_null() {
                SetWindowRgn(pill_hwnd, pill_region, 1);
            }
            let close_region = CreateRoundRectRgn(0, 0, CLOSE_SIZE, CLOSE_SIZE, 18, 18);
            if !close_region.is_null() {
                SetWindowRgn(close_hwnd, close_region, 1);
            }
        }
        Ok(())
    }

    fn message_loop() -> Result<(), String> {
        // SAFETY: the Msg buffer is this thread's own zeroed storage;
        // GetMessageW fills it, Translate/Dispatch consume it.
        unsafe {
            let mut msg: Msg = std::mem::zeroed();
            loop {
                let ret = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
                if ret == 0 {
                    break;
                }
                if ret == -1 {
                    let err = GetLastError();
                    return Err(format!("GetMessageW failed: {err}"));
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        Ok(())
    }

    pub fn run(config: OverlayConfig) -> Result<(), String> {
        let shared = Arc::new(Shared::new(config));
        SHARED
            .set(Arc::clone(&shared))
            .map_err(|_| "computer overlay shared state already initialized".to_string())?;

        create_windows(&shared)?;

        let pill_raw = shared.pill_hwnd.load(std::sync::atomic::Ordering::SeqCst);
        let close_raw = shared.close_hwnd.load(std::sync::atomic::Ordering::SeqCst);
        apply_display_affinity(pill_raw as HWND);
        apply_display_affinity(close_raw as HWND);
        // SAFETY: 1 s timer on our own pill window — a backstop that
        // re-runs the refresh (disable expiry, display changes) even
        // if a poll post is ever lost.
        unsafe {
            SetTimer(pill_raw as HWND, TIMER_ID, 1000, std::ptr::null());
        }

        info!(
            bot_id = %shared.config.bot_id,
            api_base = %shared.config.api_base,
            "computer overlay windows created"
        );

        let poll_shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            poll_loop(&poll_shared, move || post_poll(pill_raw));
        });

        message_loop()
    }
}

// ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::http::*;
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> MonitorRect {
        MonitorRect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn decision_live_states_show_pill_by_holder() {
        for state in [
            StateKind::Starting,
            StateKind::Ready,
            StateKind::BotDriving,
            StateKind::UserDriving,
            StateKind::BotWaiting,
            StateKind::LoginPending,
            StateKind::ApprovalPending,
        ] {
            assert!(is_live_state(state), "{state:?} must be live");
            let bot = decide(state, HolderKind::Bot);
            assert!(!bot.should_exit, "{state:?}");
            assert!(bot.pill_visible, "{state:?}");
            assert_eq!(bot.pill_label, Some("Devral"), "{state:?}");
            assert!(bot.close_visible, "{state:?}");

            let user = decide(state, HolderKind::User);
            assert_eq!(user.pill_label, Some("Ajana geri ver"), "{state:?}");
            assert!(user.pill_visible && user.close_visible, "{state:?}");
        }
    }

    #[test]
    fn decision_holder_none_hides_pill_but_keeps_close() {
        let decision = decide(StateKind::Ready, HolderKind::None);
        assert!(!decision.should_exit);
        assert!(!decision.pill_visible);
        assert_eq!(decision.pill_label, None);
        assert!(decision.close_visible, "× stays so the user can stop");
    }

    #[test]
    fn decision_non_live_states_exit() {
        for state in [
            StateKind::Off,
            StateKind::Stopped,
            StateKind::Disconnected,
            StateKind::NoDriver,
            StateKind::Unknown,
        ] {
            assert!(!is_live_state(state), "{state:?} must not be live");
            for holder in [HolderKind::Bot, HolderKind::User, HolderKind::None] {
                let decision = decide(state, holder);
                assert!(decision.should_exit, "{state:?}/{holder:?}");
                assert!(!decision.pill_visible, "{state:?}/{holder:?}");
                assert!(!decision.close_visible, "{state:?}/{holder:?}");
            }
        }
    }

    #[test]
    fn pill_rect_is_bottom_center_of_monitor() {
        let monitor = rect(100, 50, 2020, 1130);
        let pill = pill_rect(monitor, 176, 36, 12);
        assert_eq!(pill.left, 100 + (1920 - 176) / 2);
        assert_eq!(pill.top, 1130 - 12 - 36);
        assert_eq!((pill.right - pill.left, pill.bottom - pill.top), (176, 36));
        // Centered: equal gaps on both sides.
        assert_eq!(pill.left - monitor.left, monitor.right - pill.right);
    }

    #[test]
    fn pill_rect_handles_negative_origin_monitor() {
        // Secondary-style primary rect left of the origin (rcMonitor
        // can carry negative coordinates).
        let monitor = rect(-1920, 0, 0, 1080);
        let pill = pill_rect(monitor, 176, 36, 12);
        assert_eq!(pill.left, -1920 + (1920 - 176) / 2);
        assert_eq!(pill.top, 1080 - 12 - 36);
    }

    #[test]
    fn close_rect_is_top_right_of_monitor() {
        let monitor = rect(100, 50, 2020, 1130);
        let close = close_rect(monitor, 36, 12);
        assert_eq!(close.right, 2020 - 12);
        assert_eq!(close.top, 50 + 12);
        assert_eq!(close.left, 2020 - 12 - 36);
        assert_eq!(close.bottom, 50 + 12 + 36);
    }

    #[test]
    fn state_wire_spellings_parse() {
        assert_eq!(parse_state_wire("bot_driving"), StateKind::BotDriving);
        assert_eq!(parse_state_wire("user_driving"), StateKind::UserDriving);
        assert_eq!(parse_state_wire("bot_waiting"), StateKind::BotWaiting);
        assert_eq!(
            parse_state_wire("approval_pending"),
            StateKind::ApprovalPending
        );
        assert_eq!(parse_state_wire("no_driver"), StateKind::NoDriver);
        assert_eq!(parse_state_wire(""), StateKind::Unknown);
        assert_eq!(parse_state_wire("bogus"), StateKind::Unknown);
    }

    #[test]
    fn extract_state_and_holder_from_dto_fixture() {
        let body = r#"{"bot_id":"bot_1","state":"user_driving","holder":"user","holder_since":"2026-12-13T00:00:00Z"}"#;
        assert_eq!(extract_state(body), StateKind::UserDriving);
        assert_eq!(extract_holder(body), HolderKind::User);
    }

    #[test]
    fn extract_holder_null_and_absent_are_none() {
        // `holder_since` must not be mistaken for `holder`.
        let null_body = r#"{"state":"ready","holder":null,"holder_since":"2026-12-13T00:00:00Z"}"#;
        assert_eq!(extract_holder(null_body), HolderKind::None);
        let absent = r#"{"state":"ready"}"#;
        assert_eq!(extract_holder(absent), HolderKind::None);
        let bot = r#"{"state":"bot_driving","holder":"bot"}"#;
        assert_eq!(extract_holder(bot), HolderKind::Bot);
    }

    #[test]
    fn extract_state_from_nested_takeover_response() {
        // Takeover/stop responses nest the DTO under `session`.
        let body =
            r#"{"applied":true,"replayed":false,"session":{"state":"ready","holder":"bot"}}"#;
        assert_eq!(extract_state(body), StateKind::Ready);
        assert_eq!(extract_holder(body), HolderKind::Bot);
    }

    #[test]
    fn takeover_disabled_until_holder_changes_or_timeout() {
        let now = Instant::now();
        let clicked = Some(now);
        // Same holder, fresh click -> disabled.
        assert!(takeover_disabled_at(
            Some(HolderKind::Bot),
            clicked,
            HolderKind::Bot,
            now
        ));
        // Holder changed -> enabled again immediately.
        assert!(!takeover_disabled_at(
            Some(HolderKind::Bot),
            clicked,
            HolderKind::User,
            now
        ));
        // No click recorded -> enabled.
        assert!(!takeover_disabled_at(None, None, HolderKind::Bot, now));
        // 3 s elapsed with no holder change -> enabled (timeout arm).
        assert!(!takeover_disabled_at(
            Some(HolderKind::Bot),
            clicked,
            HolderKind::Bot,
            now + Duration::from_secs(3)
        ));
        assert!(takeover_disabled_at(
            Some(HolderKind::Bot),
            clicked,
            HolderKind::Bot,
            now + Duration::from_secs(2)
        ));
    }

    #[test]
    fn request_id_and_body_shapes() {
        assert_eq!(
            make_takeover_request_id("bot_1", 42, 7),
            "bot_1-overlay-42-7"
        );
        assert_eq!(
            build_takeover_body("take", "bot_1-overlay-42-7"),
            r#"{"action":"take","request_id":"bot_1-overlay-42-7"}"#
        );
        assert_eq!(
            build_takeover_body("hand_back", "r\"x"),
            r#"{"action":"hand_back","request_id":"r\"x"}"#
        );
        assert_eq!(build_stop_body(), r#"{"reason":null}"#);
        assert_eq!(takeover_action_wire(HolderKind::Bot), Some("take"));
        assert_eq!(takeover_action_wire(HolderKind::User), Some("hand_back"));
        assert_eq!(takeover_action_wire(HolderKind::None), None);
    }

    #[test]
    fn build_request_shape() {
        let request = build_request(
            "POST",
            "127.0.0.1:8787",
            "/api/bots/bot_1/computer/takeover",
            Some(r#"{"action":"take"}"#),
        );
        assert_eq!(
            request,
            "POST /api/bots/bot_1/computer/takeover HTTP/1.1\r\n\
             host: 127.0.0.1:8787\r\n\
             accept: application/json\r\n\
             connection: close\r\n\
             content-type: application/json\r\n\
             content-length: 17\r\n\
             \r\n\
             {\"action\":\"take\"}"
        );
        let get = build_request("GET", "127.0.0.1:8787", "/api/bots/bot_1/computer", None);
        assert!(get.starts_with("GET /api/bots/bot_1/computer HTTP/1.1\r\n"));
        assert!(get.ends_with("\r\n\r\n"));
        assert!(!get.contains("content-length"));
    }

    #[test]
    fn api_base_hostport_parsing() {
        assert_eq!(
            parse_api_base_hostport("http://127.0.0.1:8787").unwrap(),
            "127.0.0.1:8787"
        );
        assert_eq!(
            parse_api_base_hostport("http://127.0.0.1:8787/").unwrap(),
            "127.0.0.1:8787"
        );
        assert_eq!(
            parse_api_base_hostport("http://[::1]:8787").unwrap(),
            "[::1]:8787"
        );
        assert!(parse_api_base_hostport("https://127.0.0.1:8787").is_err());
        assert!(parse_api_base_hostport("http://").is_err());
    }

    #[test]
    fn session_path_encodes_bot_id() {
        assert_eq!(
            session_path("bot_1", "/takeover"),
            "/api/bots/bot_1/computer/takeover"
        );
        assert_eq!(session_path("a/b c", ""), "/api/bots/a%2Fb%20c/computer");
    }

    #[test]
    fn parse_http_response_content_length() {
        let body = r#"{"state":"ready","holder":"bot"}"#;
        let raw = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let parsed = parse_http_response(raw.as_bytes()).unwrap();
        assert_eq!(parsed.status, 200);
        assert_eq!(parsed.body, body);
        assert!(framing_complete(raw.as_bytes()));
        assert!(!framing_complete(&raw.as_bytes()[..raw.len() - 1]));
    }

    #[test]
    fn parse_http_response_chunked() {
        let raw = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let parsed = parse_http_response(raw).unwrap();
        assert_eq!(parsed.status, 200);
        assert_eq!(parsed.body, "hello world");
        assert!(framing_complete(raw));
    }

    #[test]
    fn decode_chunked_incomplete_and_invalid() {
        assert_eq!(decode_chunked(b"5\r\nhel"), ChunkDecode::Incomplete);
        assert_eq!(decode_chunked(b"zz\r\nhello\r\n"), ChunkDecode::Invalid);
        assert_eq!(
            decode_chunked(b"2\r\nhi\r\n0\r\nx-trailer: y\r\n\r\n"),
            ChunkDecode::Complete(b"hi".to_vec())
        );
    }

    #[test]
    fn decode_chunked_huge_size_is_invalid_not_panic() {
        // `ffffffffffffffff` parses as `usize::MAX`; `pos + size + 2`
        // would overflow (panic in debug). Must be `Invalid`, and the
        // full-response parse must surface `Err`, never panic.
        let raw = b"ffffffffffffffff\r\nhello\r\n0\r\n\r\n";
        assert_eq!(decode_chunked(raw), ChunkDecode::Invalid);
        let response =
            b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\nffffffffffffffff\r\nhello\r\n0\r\n\r\n";
        assert!(parse_http_response(response).is_err());
        assert!(framing_complete(response));
    }

    /// Serve exactly one canned response on a loopback listener and
    /// hand back the base URL plus the captured request head.
    fn serve_once(
        status_line: &str,
        body: &str,
    ) -> (
        String,
        std::sync::mpsc::Receiver<String>,
        std::thread::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        let status_line = status_line.to_string();
        let body = body.to_string();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            let text = String::from_utf8_lossy(&buf).into_owned();
                            if let Some(head_end) = text.find("\r\n\r\n") {
                                let head = text[..head_end].to_lowercase();
                                let wanted = head.lines().find_map(|line| {
                                    line.strip_prefix("content-length:")
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                });
                                match wanted {
                                    // No body declared: head is the whole request.
                                    None => break,
                                    Some(len) if buf.len() >= head_end + 4 + len => break,
                                    Some(_) => continue,
                                }
                            }
                        }
                    }
                }
                let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
                let response = format!(
                    "HTTP/1.1 {status_line}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}"), rx, handle)
    }

    #[test]
    fn fetch_snapshot_parses_session_over_real_socket() {
        let (base, rx, handle) = serve_once(
            "200 OK",
            r#"{"bot_id":"bot_1","state":"bot_driving","holder":"bot"}"#,
        );
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base,
        };
        let fetched = fetch_snapshot(&config);
        handle.join().unwrap();
        let request = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            request.starts_with("GET /api/bots/bot_1/computer HTTP/1.1"),
            "request head: {request:?}"
        );
        assert_eq!(
            fetched,
            PollFetch::Snapshot {
                state: StateKind::BotDriving,
                holder: HolderKind::Bot,
            }
        );
    }

    #[test]
    fn fetch_snapshot_404_is_not_live_and_500_is_transient() {
        let (base, _rx, handle) = serve_once("404 Not Found", r#"{"error":"bot not found"}"#);
        let config = OverlayConfig {
            bot_id: "gone".to_string(),
            api_base: base,
        };
        assert_eq!(fetch_snapshot(&config), PollFetch::NotLive);
        handle.join().unwrap();

        let (base, _rx, handle) = serve_once("500 Internal Server Error", "boom");
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base,
        };
        match fetch_snapshot(&config) {
            PollFetch::Transient(msg) => assert!(msg.contains("500"), "{msg}"),
            other => panic!("expected Transient, got {other:?}"),
        }
        handle.join().unwrap();
    }

    #[test]
    fn post_takeover_sends_expected_body_over_real_socket() {
        let (base, rx, handle) = serve_once(
            "200 OK",
            r#"{"applied":true,"session":{"state":"user_driving","holder":"user"}}"#,
        );
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base.clone(),
        };
        let status = post_takeover(&config, "take", "bot_1-overlay-7-1").unwrap();
        handle.join().unwrap();
        assert_eq!(status, 200);
        let request = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            request.contains("POST /api/bots/bot_1/computer/takeover HTTP/1.1"),
            "{request:?}"
        );
        assert!(
            request.contains(r#"{"action":"take","request_id":"bot_1-overlay-7-1"}"#),
            "{request:?}"
        );
    }

    #[test]
    fn post_stop_sends_reason_null_over_real_socket() {
        let (base, rx, handle) = serve_once(
            "200 OK",
            r#"{"stopped":true,"session":{"state":"stopped","holder":"bot"}}"#,
        );
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base,
        };
        let status = post_stop(&config).unwrap();
        handle.join().unwrap();
        assert_eq!(status, 200);
        let request = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            request.contains("POST /api/bots/bot_1/computer/stop HTTP/1.1"),
            "{request:?}"
        );
        assert!(request.contains(r#"{"reason":null}"#), "{request:?}");
    }
}
