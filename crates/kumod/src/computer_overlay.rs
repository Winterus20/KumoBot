//! System-wide computer-use takeover overlay (Windows process):
//! tiny no-activate topmost windows — the Devral / Ajana geri ver
//! pill centered at the bottom edge of the primary monitor and an ×
//! close button in its top-right corner, plus (when the server
//! reports them in the poll payload) an approval card the user can
//! answer and a click-transparent narration bubble mirroring the
//! bot's latest streamed text — driven by a 1 s poll thread over
//! the kumod HTTP API. The rest of the screen stays clickable: the
//! windows are only as large as their rounded-rectangle regions.
//!
//! HTTP is hand-rolled on `std::net::TcpStream` instead of going
//! through `kumo_client`: kumod deliberately does not depend on
//! `kumo_client` (that would drag its reqwest + tokio-tungstenite
//! stack into this small standalone process), and the overlay needs
//! only four calls (GET overlay-state, POST takeover, POST stop,
//! POST overlay-decision) against a loopback `http://` base. The
//! fields the overlay reads (`state`, `holder`, and the nested
//! `pending_approval` / `narration` objects) are extracted with a
//! small targeted scanner.
//!
//! The poll thread never touches a window: it stores the snapshot in
//! the shared state and posts `WM_APP + 0x10` to the pill window, whose
//! message handler re-reads the snapshot and shows/hides/moves the
//! windows or exits the process when the session is no longer live.
//!
//! While the bot holds control, two small orbit-light windows lap
//! the primary monitor's perimeter (the `lights` module, mirroring
//! the in-app frame overlay) and a low-level mouse/keyboard hook
//! (the `lock` module) swallows the user's hardware input
//! everywhere except on the pill, ×, and — while it is visible —
//! the approval card's buttons, so the bot's injected `SendInput`
//! events — which pass the hooks untouched — are the only ones
//! that reach the desktop.

use std::time::Duration;

/// Approval card: pure geometry, button hit-testing, countdown math.
mod approval;
/// Narration bubble: pure visibility window and placement.
mod bubble;
/// Pure orbit-light geometry (`perimeter_point`, lap timing).
mod lights;
/// Pure input-lock decision plus the Windows LL hooks.
mod lock;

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

/// Cursor-anchored window placement clamped into `monitor`: the
/// window's top-left starts at `cursor + offset`; when that would
/// overflow the monitor's right/bottom edge the window flips to the
/// left/above the cursor instead (`cursor - offset - size`), and a
/// final clamp keeps it fully inside the monitor whenever it fits
/// (a window larger than the monitor is pinned to its top-left).
/// Shared by the approval card and the narration bubble.
pub fn window_rect_at_cursor(
    cursor: (i32, i32),
    offset: (i32, i32),
    width: i32,
    height: i32,
    monitor: MonitorRect,
) -> MonitorRect {
    let mut x = cursor.0 + offset.0;
    let mut y = cursor.1 + offset.1;
    if x + width > monitor.right {
        x = cursor.0 - offset.0 - width;
    }
    if y + height > monitor.bottom {
        y = cursor.1 - offset.1 - height;
    }
    let max_x = (monitor.right - width).max(monitor.left);
    let max_y = (monitor.bottom - height).max(monitor.top);
    x = x.clamp(monitor.left, max_x);
    y = y.clamp(monitor.top, max_y);
    MonitorRect {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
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

    use super::approval::{ApprovalButton, PendingApproval};
    use super::bubble::Narration;
    use super::{
        HolderKind, MonitorRect, OverlayConfig, StateKind, MAX_TRANSIENT_POLL_ERRORS,
        TAKEOVER_DISABLE,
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

    /// Extract a nested JSON object's raw text (braces included) for
    /// `field`, e.g. the `pending_approval` object inside an
    /// overlay-state body. Returns `None` when the field is absent,
    /// `null`, or not an object. The scan balances braces while
    /// respecting strings and backslash escapes, so braces or quotes
    /// inside a summary/text value cannot end the object early.
    pub fn extract_object_field(body: &str, field: &str) -> Option<String> {
        let needle = format!("\"{field}\"");
        let start = body.find(&needle)?;
        let rest = &body[start + needle.len()..];
        let colon = rest.find(':')?;
        let value_start = start + needle.len() + colon + 1;
        let bytes = body.as_bytes();
        let mut pos = value_start;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if bytes.get(pos) != Some(&b'{') {
            return None;
        }
        let object_start = pos;
        let mut depth: i32 = 0;
        let mut in_string = false;
        let mut escaped = false;
        while pos < bytes.len() {
            let byte = bytes[pos];
            if in_string {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    in_string = false;
                }
            } else {
                match byte {
                    b'"' => in_string = true,
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(body[object_start..=pos].to_string());
                        }
                    }
                    _ => {}
                }
            }
            pos += 1;
        }
        None
    }

    /// Extract the first integer value of a JSON object field.
    /// Returns `None` when the field is absent or its value is not a
    /// number (e.g. `null`) — the `deadline_unix_ms` null case.
    pub fn extract_i64_field(body: &str, field: &str) -> Option<i64> {
        let needle = format!("\"{field}\"");
        let start = body.find(&needle)?;
        let rest = &body[start + needle.len()..];
        let colon = rest.find(':')?;
        let digits = rest[colon + 1..].trim_start();
        let mut end = 0usize;
        for (index, byte) in digits.bytes().enumerate() {
            if byte == b'-' && index == 0 {
                end = 1;
            } else if byte.is_ascii_digit() {
                end = index + 1;
            } else {
                break;
            }
        }
        if end == 0 || &digits[..end] == "-" {
            return None;
        }
        digits[..end].parse().ok()
    }

    /// Extract the first boolean value of a JSON object field.
    /// Returns `None` when the field is absent or its value is not
    /// `true`/`false` — the `streaming` field of a narration.
    pub fn extract_bool_field(body: &str, field: &str) -> Option<bool> {
        let needle = format!("\"{field}\"");
        let start = body.find(&needle)?;
        let rest = &body[start + needle.len()..];
        let colon = rest.find(':')?;
        let value = rest[colon + 1..].trim_start();
        if value.starts_with("true") {
            Some(true)
        } else if value.starts_with("false") {
            Some(false)
        } else {
            None
        }
    }

    /// `pending_approval` inner object -> [`PendingApproval`];
    /// absent/`null` -> `None`. A present object with missing
    /// subfields degrades per-field (empty strings, no deadline)
    /// rather than dropping the whole approval.
    pub fn extract_pending_approval(body: &str) -> Option<PendingApproval> {
        let inner = extract_object_field(body, "pending_approval")?;
        Some(PendingApproval {
            id: extract_string_field(&inner, "id").unwrap_or_default(),
            summary: extract_string_field(&inner, "summary").unwrap_or_default(),
            tool: extract_string_field(&inner, "tool").unwrap_or_default(),
            deadline_unix_ms: extract_i64_field(&inner, "deadline_unix_ms"),
        })
    }

    /// `narration` inner object -> [`Narration`]; absent/`null` ->
    /// `None`. Missing subfields degrade per-field like
    /// [`extract_pending_approval`].
    pub fn extract_narration(body: &str) -> Option<Narration> {
        let inner = extract_object_field(body, "narration")?;
        Some(Narration {
            text: extract_string_field(&inner, "text").unwrap_or_default(),
            at_unix_ms: extract_i64_field(&inner, "at_unix_ms").unwrap_or(0),
            streaming: extract_bool_field(&inner, "streaming").unwrap_or(false),
        })
    }

    /// Everything one overlay-state poll payload carries.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct OverlayStateWire {
        pub state: StateKind,
        pub holder: HolderKind,
        pub pending_approval: Option<PendingApproval>,
        pub narration: Option<Narration>,
    }

    /// Pure overlay-state parse: top-level `state`/`holder` plus
    /// the nested `pending_approval` and `narration` objects.
    pub fn parse_overlay_state(body: &str) -> OverlayStateWire {
        OverlayStateWire {
            state: extract_state(body),
            holder: extract_holder(body),
            pending_approval: extract_pending_approval(body),
            narration: extract_narration(body),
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

    /// Result of one overlay-state poll.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum PollFetch {
        /// 200 with the parsed overlay-state payload.
        Snapshot {
            state: StateKind,
            holder: HolderKind,
            pending_approval: Option<PendingApproval>,
            narration: Option<Narration>,
        },
        /// 404: the bot (hence its session) is gone — not live.
        NotLive,
        /// Anything else (connect/timeout/5xx/parse): transient.
        Transient(String),
    }

    /// `GET /api/bots/{id}/computer/overlay-state` classified for
    /// the poll loop. `state`/`holder` come straight from this
    /// payload (it supersedes the plain session GET for the
    /// overlay); takeover/stop still POST to their own endpoints.
    pub fn fetch_overlay_state(config: &OverlayConfig) -> PollFetch {
        let path = session_path(&config.bot_id, "/overlay-state");
        match http_request(&config.api_base, "GET", &path, None) {
            Ok(response) if response.status == 200 => {
                let wire = parse_overlay_state(&response.body);
                PollFetch::Snapshot {
                    state: wire.state,
                    holder: wire.holder,
                    pending_approval: wire.pending_approval,
                    narration: wire.narration,
                }
            }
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

    /// `POST .../overlay-decision` body for one button
    /// (`"allow"` / `"deny"`, see [`ApprovalButton::wire`]).
    pub fn build_decision_body(approval_id: &str, decision_wire: &str) -> String {
        format!(
            "{{\"approval_id\":\"{}\",\"decision\":\"{}\"}}",
            json_escape(approval_id),
            json_escape(decision_wire)
        )
    }

    /// POST one approval decision; returns the HTTP status on any
    /// answered request (200 applied, 409 already decided — the
    /// caller hides the card either way and logs the rest).
    pub fn post_decision(
        config: &OverlayConfig,
        approval_id: &str,
        decision_wire: &str,
    ) -> Result<u16, String> {
        let body = build_decision_body(approval_id, decision_wire);
        let path = session_path(&config.bot_id, "/overlay-decision");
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
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Snapshot {
        pub state: StateKind,
        pub holder: HolderKind,
        pub decision: super::OverlayDecision,
        /// Pending approval to answer with the card, if any.
        pub pending_approval: Option<PendingApproval>,
        /// Latest bot narration for the bubble, if any.
        pub narration: Option<Narration>,
    }

    /// Mutable overlay state shared by the poll thread, the click
    /// threads, and the UI (window) thread.
    #[allow(dead_code)] // fields are read/written across the Win32 layer boundary
    #[derive(Debug)]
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
        /// Approval id the user already answered locally: the card
        /// stays hidden for it until a poll reports no pending
        /// approval (which clears this) or a different id.
        pub dismissed_approval_id: Option<String>,
        /// UI-thread card caches: id/placement as last shown (a new
        /// id repositions the card at the cursor; the same id keeps
        /// its rect), plus the painted summary/countdown stamp.
        pub shown_approval_id: Option<String>,
        pub approval_card_rect: Option<MonitorRect>,
        pub shown_approval_summary: Option<String>,
        /// Remaining seconds as last painted (-1 = no deadline).
        pub shown_approval_remaining: i64,
        /// UI-thread bubble caches: rect as last placed (cleared
        /// while hidden, so the next appearance re-anchors at the
        /// cursor) and text as last painted.
        pub bubble_rect: Option<MonitorRect>,
        pub shown_bubble_text: Option<String>,
        /// Set by the first refresh that sees holder Bot, cleared
        /// when the holder leaves Bot; drives the orbit lights.
        pub orbit_started_at: Option<Instant>,
    }

    impl Default for SharedState {
        fn default() -> Self {
            Self {
                snapshot: None,
                exited: false,
                transient_errors: 0,
                takeover_holder_at_click: None,
                takeover_clicked_at: None,
                stop_clicked_at: None,
                hover_pill: false,
                hover_close: false,
                shown_label: None,
                shown_disabled: false,
                shown_stop_disabled: false,
                dismissed_approval_id: None,
                shown_approval_id: None,
                approval_card_rect: None,
                shown_approval_summary: None,
                // -1: nothing painted yet (real countdowns are >= 0).
                shown_approval_remaining: -1,
                bubble_rect: None,
                shown_bubble_text: None,
                orbit_started_at: None,
            }
        }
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
        pub light0_hwnd: AtomicUsize,
        pub light1_hwnd: AtomicUsize,
        pub approval_hwnd: AtomicUsize,
        pub bubble_hwnd: AtomicUsize,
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
                light0_hwnd: AtomicUsize::new(0),
                light1_hwnd: AtomicUsize::new(0),
                approval_hwnd: AtomicUsize::new(0),
                bubble_hwnd: AtomicUsize::new(0),
                takeover_seq: AtomicU64::new(1),
            }
        }

        pub fn pill_disabled_now(&self, now: Instant) -> bool {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let current = state.snapshot.as_ref().map(|s| s.holder);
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
            match fetch_overlay_state(&shared.config) {
                PollFetch::Snapshot {
                    state,
                    holder,
                    pending_approval,
                    narration,
                } => {
                    consecutive_errors = 0;
                    let decision = super::decide(state, holder);
                    let should_exit = decision.should_exit;
                    {
                        let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        // The local dismissed guard lives only while
                        // the server keeps reporting that approval;
                        // a poll with nothing pending clears it.
                        if pending_approval.is_none() {
                            guard.dismissed_approval_id = None;
                        }
                        guard.snapshot = Some(Snapshot {
                            state,
                            holder,
                            decision,
                            pending_approval,
                            narration,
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
            // Copy the snapshot fields out first: the guard fields
            // below are mutated while it is held.
            let Some(snapshot) = guard.snapshot.clone() else {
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
            let Some(snapshot) = guard.snapshot.clone() else {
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

    /// Approval-card button click (UI thread): mark the pending
    /// approval locally dismissed (the card hides immediately and
    /// stays hidden for that id until a poll clears the pending
    /// approval), then POST the decision on a fresh thread so the
    /// window loop never blocks. 200 (applied) and 409 (already
    /// decided elsewhere) both settle the card; anything else is
    /// logged — the local dismissal stands and the server-side
    /// deadline remains the backstop.
    #[allow(dead_code)] // called from the Win32 window procedure
    pub fn on_approval_click(shared: &Arc<Shared>, button: ApprovalButton) {
        let pending = {
            let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(snapshot) = guard.snapshot.clone() else {
                return;
            };
            if snapshot.decision.should_exit {
                return;
            }
            let Some(approval_id) = snapshot
                .pending_approval
                .as_ref()
                .map(|approval| approval.id.clone())
            else {
                return;
            };
            if guard.dismissed_approval_id.as_deref() == Some(approval_id.as_str()) {
                return;
            }
            guard.dismissed_approval_id = Some(approval_id.clone());
            approval_id
        };
        let decision = button.wire();
        let config = shared.config.clone();
        std::thread::spawn(move || match post_decision(&config, &pending, decision) {
            Ok(status) if (200..300).contains(&status) => {
                info!(
                    bot_id = %config.bot_id,
                    approval_id = %pending,
                    decision,
                    "computer approval decision posted from overlay"
                );
            }
            Ok(409) => {
                info!(
                    bot_id = %config.bot_id,
                    approval_id = %pending,
                    decision,
                    "computer approval already decided; overlay card dismissed"
                );
            }
            Ok(status) => {
                warn!(
                    bot_id = %config.bot_id,
                    approval_id = %pending,
                    decision,
                    status,
                    "computer approval decision POST answered non-2xx from overlay"
                );
            }
            Err(err) => {
                warn!(
                    bot_id = %config.bot_id,
                    approval_id = %pending,
                    decision,
                    error = %err,
                    "computer approval decision POST failed from overlay"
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

    use super::approval::{
        absolute_button_rects, allow_rect_rel, approval_button_at, card_rect_for_cursor,
        card_visible, deny_rect_rel, remaining_seconds, ApprovalButton, APPROVAL_HEIGHT,
        APPROVAL_TITLE, APPROVAL_WIDTH, COLOR_ALLOW, COLOR_DENY,
    };
    use super::bubble::{bubble_rect_for_cursor, bubble_visible, BUBBLE_HEIGHT, BUBBLE_WIDTH};
    use super::http::{on_approval_click, on_close_click, on_pill_click, poll_loop, Shared};
    use super::lights::LIGHT_SIZE;
    use super::{
        close_rect, pill_rect, HolderKind, MonitorRect, OverlayConfig, CLOSE_SIZE, EDGE_MARGIN,
        PILL_HEIGHT, PILL_WIDTH,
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
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const WM_DISPLAYCHANGE: u32 = 0x007E;

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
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
    /// ~33 ms UI-thread timer that repositions the orbit lights
    /// while the bot holds control.
    const ORBIT_TIMER_ID: usize = 2;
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
        fn GetCursorPos(point: *mut Point) -> i32;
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
        fn CreateEllipticRgn(left: i32, top: i32, right: i32, bottom: i32) -> HRGN;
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

    /// Current cursor position in screen coordinates; `(0, 0)` if
    /// the query fails (the placement clamp still lands the window
    /// inside the monitor from there).
    fn cursor_pos() -> (i32, i32) {
        let mut point = Point::default();
        // SAFETY: plain out-param query into our own stack value.
        let ok = unsafe { GetCursorPos(&mut point) };
        if ok != 0 {
            (point.x, point.y)
        } else {
            (0, 0)
        }
    }

    /// Milliseconds since the unix epoch — the clock the
    /// overlay-state `deadline_unix_ms` / `at_unix_ms` fields use.
    fn now_unix_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0)
    }

    fn is_close_window(hwnd: HWND, shared: &Shared) -> bool {
        hwnd as usize == shared.close_hwnd.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn is_approval_window(hwnd: HWND, shared: &Shared) -> bool {
        hwnd as usize
            == shared
                .approval_hwnd
                .load(std::sync::atomic::Ordering::SeqCst)
    }

    fn is_bubble_window(hwnd: HWND, shared: &Shared) -> bool {
        hwnd as usize == shared.bubble_hwnd.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn is_light_window(hwnd: HWND, shared: &Shared) -> bool {
        let raw = hwnd as usize;
        raw != 0
            && (raw == shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst)
                || raw == shared.light1_hwnd.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Reposition both orbit lights for the current lap phase.
    /// Called from the refresh path (first show) and from the
    /// 33 ms orbit timer; does nothing unless the holder is the
    /// bot and the orbit clock is running.
    fn move_orbit_lights(shared: &Shared) {
        let started_at = {
            let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            match guard.snapshot.as_ref() {
                Some(snap) if snap.holder == HolderKind::Bot && !snap.decision.should_exit => {
                    guard.orbit_started_at
                }
                _ => None,
            }
        };
        let Some(started_at) = started_at else {
            return;
        };
        let monitor = primary_monitor_rect();
        let points = super::lights::orbit_points(monitor, started_at.elapsed());
        let topmost = (-1_isize) as HWND;
        let lights = [
            shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst),
            shared.light1_hwnd.load(std::sync::atomic::Ordering::SeqCst),
        ];
        for (raw, point) in lights.iter().zip(points) {
            if *raw == 0 {
                continue;
            }
            let (x, y) = super::lights::light_top_left(point);
            // SAFETY: our own windows; NOACTIVATE keeps focus
            // where it is, and the topmost insert-after keeps the
            // lights on top of the desktop.
            unsafe {
                SetWindowPos(
                    *raw as HWND,
                    topmost,
                    x,
                    y,
                    LIGHT_SIZE,
                    LIGHT_SIZE,
                    SWP_NOACTIVATE,
                );
            }
        }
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

    /// Apply the shared snapshot to all windows: position,
    /// show/hide, or destroy+exit when the session is no longer
    /// live.
    fn refresh_windows(shared: &Shared) {
        let (exited, snapshot) = {
            let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            (guard.exited, guard.snapshot.clone())
        };
        let pill = shared.pill_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
        let close = shared.close_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;

        if exited {
            // Unlock first: hardware input must come back even if
            // a DestroyWindow below stalls the message loop.
            super::lock::uninstall();
            let light0 = shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
            let light1 = shared.light1_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
            let approval = shared
                .approval_hwnd
                .load(std::sync::atomic::Ordering::SeqCst) as HWND;
            let bubble = shared.bubble_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
            // SAFETY: all handles are this thread's own windows;
            // DestroyWindow posts WM_DESTROY, which quits the loop.
            unsafe {
                if !light0.is_null() {
                    DestroyWindow(light0);
                }
                if !light1.is_null() {
                    DestroyWindow(light1);
                }
                if !approval.is_null() {
                    DestroyWindow(approval);
                }
                if !bubble.is_null() {
                    DestroyWindow(bubble);
                }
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
        let bot_holds = snapshot
            .as_ref()
            .is_some_and(|snap| snap.holder == HolderKind::Bot && !snap.decision.should_exit);
        let pill_r = pill_rect(monitor, PILL_WIDTH, PILL_HEIGHT, EDGE_MARGIN);
        let close_r = close_rect(monitor, CLOSE_SIZE, EDGE_MARGIN);

        match &snapshot {
            Some(snap) if snap.decision.pill_visible => {
                // SAFETY: pill is this thread's window; NOACTIVATE
                // keeps focus exactly where the agent/user left it.
                unsafe {
                    SetWindowPos(
                        pill,
                        topmost,
                        pill_r.left,
                        pill_r.top,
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

        match &snapshot {
            Some(snap) if snap.decision.close_visible => {
                // SAFETY: NOACTIVATE placement of our own window.
                unsafe {
                    SetWindowPos(
                        close,
                        topmost,
                        close_r.left,
                        close_r.top,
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

        // Approval card: shown while the poll reports a pending
        // approval that was not locally dismissed. A new approval
        // id (re)positions the card at the cursor; the same id
        // keeps its rect. The card rects computed here feed the
        // input-lock pass-list below.
        let approval_hwnd = shared
            .approval_hwnd
            .load(std::sync::atomic::Ordering::SeqCst) as HWND;
        let mut approval_button_rects: Option<(MonitorRect, MonitorRect)> = None;
        {
            let pending = snapshot
                .as_ref()
                .and_then(|snap| snap.pending_approval.clone())
                .filter(|_| {
                    !snapshot
                        .as_ref()
                        .is_some_and(|snap| snap.decision.should_exit)
                });
            let dismissed = {
                let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.dismissed_approval_id.clone()
            };
            if card_visible(pending.as_ref(), dismissed.as_deref()) {
                let pending = pending.unwrap();
                let card_r = {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    let placed = guard.shown_approval_id.as_deref() == Some(pending.id.as_str());
                    match (placed, guard.approval_card_rect) {
                        (true, Some(rect)) => rect,
                        _ => {
                            let rect = card_rect_for_cursor(cursor_pos(), monitor);
                            guard.shown_approval_id = Some(pending.id.clone());
                            guard.approval_card_rect = Some(rect);
                            rect
                        }
                    }
                };
                approval_button_rects = Some(absolute_button_rects(card_r));
                // SAFETY: NOACTIVATE placement of our own window.
                unsafe {
                    SetWindowPos(
                        approval_hwnd,
                        topmost,
                        card_r.left,
                        card_r.top,
                        APPROVAL_WIDTH,
                        APPROVAL_HEIGHT,
                        SWP_NOACTIVATE,
                    );
                    ShowWindow(approval_hwnd, SW_SHOWNOACTIVATE);
                }
                let remaining = pending
                    .deadline_unix_ms
                    .map(|deadline| remaining_seconds(deadline, now_unix_ms()))
                    .unwrap_or(-1);
                let changed = {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    let changed = guard.shown_approval_id.as_deref() != Some(pending.id.as_str())
                        || guard.shown_approval_summary.as_ref() != Some(&pending.summary)
                        || guard.shown_approval_remaining != remaining;
                    guard.shown_approval_id = Some(pending.id.clone());
                    guard.shown_approval_summary = Some(pending.summary.clone());
                    guard.shown_approval_remaining = remaining;
                    changed
                };
                if changed {
                    // SAFETY: repaint request on our own window.
                    unsafe {
                        InvalidateRect(approval_hwnd, std::ptr::null(), 0);
                    }
                }
            } else {
                // SAFETY: hiding our own window.
                unsafe {
                    ShowWindow(approval_hwnd, SW_HIDE);
                }
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.shown_approval_id = None;
                guard.approval_card_rect = None;
                guard.shown_approval_summary = None;
                guard.shown_approval_remaining = -1;
            }
        }

        // Narration bubble: shown while the pure visibility rule
        // says so (streaming, or < 4 s after the last update).
        // Anchored at the cursor on first appearance, then fixed
        // until it hides; the rect is cleared on hide so the next
        // appearance re-anchors. Its rect never joins the lock
        // pass-list below — the bubble takes no clicks.
        let bubble_hwnd = shared.bubble_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
        {
            let narration = snapshot.as_ref().and_then(|snap| snap.narration.clone());
            if bubble_visible(
                narration.as_ref().filter(|_| {
                    !snapshot
                        .as_ref()
                        .is_some_and(|snap| snap.decision.should_exit)
                }),
                now_unix_ms(),
            ) {
                let narration = narration.unwrap();
                let bubble_r = {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    match guard.bubble_rect {
                        Some(rect) => rect,
                        None => {
                            let rect = bubble_rect_for_cursor(cursor_pos(), monitor);
                            guard.bubble_rect = Some(rect);
                            rect
                        }
                    }
                };
                // SAFETY: NOACTIVATE placement of our own window.
                unsafe {
                    SetWindowPos(
                        bubble_hwnd,
                        topmost,
                        bubble_r.left,
                        bubble_r.top,
                        BUBBLE_WIDTH,
                        BUBBLE_HEIGHT,
                        SWP_NOACTIVATE,
                    );
                    ShowWindow(bubble_hwnd, SW_SHOWNOACTIVATE);
                }
                let changed = {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    let changed = guard.shown_bubble_text.as_ref() != Some(&narration.text);
                    guard.shown_bubble_text = Some(narration.text.clone());
                    changed
                };
                if changed {
                    // SAFETY: repaint request on our own window.
                    unsafe {
                        InvalidateRect(bubble_hwnd, std::ptr::null(), 0);
                    }
                }
            } else {
                // SAFETY: hiding our own window.
                unsafe {
                    ShowWindow(bubble_hwnd, SW_HIDE);
                }
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.bubble_rect = None;
                guard.shown_bubble_text = None;
            }
        }

        // Input lock: active exactly while the bot holds control.
        // The allow-rects follow button visibility (a hidden pill
        // allows no hardware mouse events), and are refreshed
        // here so monitor/display changes move them with the
        // windows. While the approval card is up, its two button
        // rects join the pass-list so they stay clickable under
        // the lock; the bubble rect deliberately does not.
        super::lock::sync(
            bot_holds,
            snapshot
                .as_ref()
                .filter(|snap| snap.decision.pill_visible)
                .map(|_| pill_r),
            snapshot
                .as_ref()
                .filter(|snap| snap.decision.close_visible)
                .map(|_| close_r),
            approval_button_rects.map(|(allow, _)| allow),
            approval_button_rects.map(|(_, deny)| deny),
        );

        // Orbit lights: shown only while the bot holds control,
        // lapping from the moment it took over.
        let light0 = shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
        let light1 = shared.light1_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
        if bot_holds {
            {
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                if guard.orbit_started_at.is_none() {
                    guard.orbit_started_at = Some(now);
                }
            }
            move_orbit_lights(shared);
            // SAFETY: our own windows, shown without activation.
            unsafe {
                if !light0.is_null() {
                    ShowWindow(light0, SW_SHOWNOACTIVATE);
                }
                if !light1.is_null() {
                    ShowWindow(light1, SW_SHOWNOACTIVATE);
                }
            }
        } else {
            {
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.orbit_started_at = None;
            }
            // SAFETY: hiding our own windows.
            unsafe {
                if !light0.is_null() {
                    ShowWindow(light0, SW_HIDE);
                }
                if !light1.is_null() {
                    ShowWindow(light1, SW_HIDE);
                }
            }
        }
    }

    /// Segoe UI font at the given (negative) height/weight, or null
    /// on failure (callers fall back to the default DC font).
    fn make_font(height: i32, weight: i32) -> HFONT {
        let face = wide("Segoe UI");
        // SAFETY: plain GDI font creation; the face buffer outlives
        // the call and GDI copies the name.
        unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1, // DEFAULT_CHARSET
                0,
                0,
                0,
                0,
                face.as_ptr(),
            )
        }
    }

    /// Fill one rounded rectangle and delete its GDI objects.
    fn fill_rounded(
        dc: HDC,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        ellipse: i32,
        color: (u8, u8, u8),
    ) {
        // SAFETY: region+brush created and deleted here; FillRgn on
        // null handles is skipped by the guards.
        unsafe {
            let region = CreateRoundRectRgn(left, top, right, bottom, ellipse, ellipse);
            let brush = CreateSolidBrush(color_ref(color));
            if !region.is_null() && !brush.is_null() {
                FillRgn(dc, region, brush);
            }
            if !brush.is_null() {
                DeleteObject(brush);
            }
            if !region.is_null() {
                DeleteObject(region);
            }
        }
    }

    /// Draw `text` into `rect` (mutated by DrawTextW per the format
    /// flags), restoring the previous font afterwards.
    fn draw_text(
        dc: HDC,
        text: &str,
        rect: &mut Rect,
        format: u32,
        font: HFONT,
        color: (u8, u8, u8),
    ) {
        let wide_text = wide(text);
        // SAFETY: dc/font are the paint DC and a font this process
        // created (or null, which keeps the stock font selected).
        unsafe {
            let old_font = if font.is_null() {
                std::ptr::null_mut()
            } else {
                SelectObject(dc, font)
            };
            SetBkMode(dc, 2); // TRANSPARENT
            SetTextColor(dc, color_ref(color));
            DrawTextW(dc, wide_text.as_ptr(), -1, rect, format);
            if !font.is_null() {
                SelectObject(dc, old_font);
            }
        }
    }

    /// Approval-card paint: rounded panel, title, wrapped summary,
    /// optional countdown, and the two filled button rectangles
    /// whose geometry matches the `approval` module's hit-test.
    /// All GDI objects created here are deleted before returning.
    fn paint_approval_card(dc: HDC, width: i32, height: i32) {
        let (summary, remaining) = match shared() {
            Some(shared) => {
                let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                match guard
                    .snapshot
                    .as_ref()
                    .and_then(|snap| snap.pending_approval.clone())
                {
                    Some(pending) => {
                        let remaining = pending
                            .deadline_unix_ms
                            .map(|deadline| remaining_seconds(deadline, now_unix_ms()));
                        (pending.summary, remaining)
                    }
                    None => (String::new(), None),
                }
            }
            None => (String::new(), None),
        };

        fill_rounded(dc, 0, 0, width, height, 24, COLOR_BG);
        // SAFETY: 1 px border frame just inside the panel edge.
        unsafe {
            let region = CreateRoundRectRgn(0, 0, width, height, 24, 24);
            let brush = CreateSolidBrush(color_ref(COLOR_BORDER));
            if !region.is_null() && !brush.is_null() {
                FrameRgn(dc, region, brush, 1, 1);
            }
            if !brush.is_null() {
                DeleteObject(brush);
            }
            if !region.is_null() {
                DeleteObject(region);
            }
        }

        let title_font = make_font(-16, 600);
        let mut title_rect = Rect {
            left: 12,
            top: 8,
            right: width - 12,
            bottom: 30,
        };
        // DT_LEFT | DT_TOP | DT_SINGLELINE
        draw_text(
            dc,
            APPROVAL_TITLE,
            &mut title_rect,
            0x20,
            title_font,
            COLOR_TEXT,
        );
        if !title_font.is_null() {
            // SAFETY: font created by make_font above.
            unsafe {
                DeleteObject(title_font);
            }
        }

        let summary_font = make_font(-13, 400);
        let mut summary_rect = Rect {
            left: 12,
            top: 32,
            right: width - 12,
            bottom: 82,
        };
        // DT_LEFT | DT_TOP | DT_WORDBREAK | DT_WORD_ELLIPSIS
        draw_text(
            dc,
            &summary,
            &mut summary_rect,
            0x40010,
            summary_font,
            COLOR_TEXT,
        );
        if !summary_font.is_null() {
            // SAFETY: font created by make_font above.
            unsafe {
                DeleteObject(summary_font);
            }
        }

        if let Some(remaining) = remaining {
            let count_font = make_font(-12, 400);
            // Countdown rides the title line's right end, leaving
            // the summary its full three wrapped lines.
            let mut count_rect = Rect {
                left: 180,
                top: 8,
                right: width - 12,
                bottom: 30,
            };
            draw_text(
                dc,
                &format!("kalan: {remaining} sn"),
                &mut count_rect,
                0x22, // DT_RIGHT | DT_SINGLELINE
                count_font,
                COLOR_TEXT_DISABLED,
            );
            if !count_font.is_null() {
                // SAFETY: font created by make_font above.
                unsafe {
                    DeleteObject(count_font);
                }
            }
        }

        let button_font = make_font(-14, 600);
        for (rect, label, fill) in [
            (allow_rect_rel(), ApprovalButton::Allow.label(), COLOR_ALLOW),
            (deny_rect_rel(), ApprovalButton::Deny.label(), COLOR_DENY),
        ] {
            fill_rounded(dc, rect.left, rect.top, rect.right, rect.bottom, 12, fill);
            let mut button_rect = Rect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            // DT_CENTER | DT_VCENTER | DT_SINGLELINE
            draw_text(
                dc,
                label,
                &mut button_rect,
                0x1 | 0x4 | 0x20,
                button_font,
                COLOR_TEXT,
            );
        }
        if !button_font.is_null() {
            // SAFETY: font created by make_font above.
            unsafe {
                DeleteObject(button_font);
            }
        }
    }

    /// Narration-bubble paint: rounded panel + wrapped latest
    /// narration text (clipped/ellipsised to the bubble, i.e. about
    /// four lines). Deleted-object discipline matches the card.
    fn paint_bubble(dc: HDC, width: i32, height: i32) {
        let text = match shared() {
            Some(shared) => {
                let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard
                    .snapshot
                    .as_ref()
                    .and_then(|snap| snap.narration.clone())
                    .map(|narration| narration.text)
                    .unwrap_or_default()
            }
            None => String::new(),
        };

        fill_rounded(dc, 0, 0, width, height, 24, COLOR_BG);
        // SAFETY: 1 px border frame just inside the panel edge.
        unsafe {
            let region = CreateRoundRectRgn(0, 0, width, height, 24, 24);
            let brush = CreateSolidBrush(color_ref(COLOR_BORDER));
            if !region.is_null() && !brush.is_null() {
                FrameRgn(dc, region, brush, 1, 1);
            }
            if !brush.is_null() {
                DeleteObject(brush);
            }
            if !region.is_null() {
                DeleteObject(region);
            }
        }

        let font = make_font(-14, 400);
        let mut text_rect = Rect {
            left: 12,
            top: 10,
            right: width - 12,
            bottom: height - 10,
        };
        // DT_LEFT | DT_TOP | DT_WORDBREAK | DT_WORD_ELLIPSIS
        draw_text(dc, &text, &mut text_rect, 0x40010, font, COLOR_TEXT);
        if !font.is_null() {
            // SAFETY: font created by make_font above.
            unsafe {
                DeleteObject(font);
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

            // Orbit lights are a plain bright disc: the elliptic
            // window region already clips painting to the circle,
            // so filling the client rect is enough (no label).
            if shared.is_some_and(|shared| is_light_window(hwnd, shared)) {
                let region = CreateEllipticRgn(0, 0, width, height);
                let brush = CreateSolidBrush(color_ref(super::lights::LIGHT_COLOR));
                if !region.is_null() && !brush.is_null() {
                    FillRgn(dc, region, brush);
                }
                if !brush.is_null() {
                    DeleteObject(brush);
                }
                if !region.is_null() {
                    DeleteObject(region);
                }
                EndPaint(hwnd, &paint);
                return;
            }

            // Approval card and narration bubble have their own
            // layouts; both must be dispatched before the pill/×
            // label path below would misread them as the pill.
            if shared.is_some_and(|shared| is_approval_window(hwnd, shared)) {
                paint_approval_card(dc, width, height);
                EndPaint(hwnd, &paint);
                return;
            }
            if shared.is_some_and(|shared| is_bubble_window(hwnd, shared)) {
                paint_bubble(dc, width, height);
                EndPaint(hwnd, &paint);
                return;
            }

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
                            .as_ref()
                            .and_then(|s| s.decision.pill_label)
                            .unwrap_or_default()
                            .to_string();
                        let disabled = guard.snapshot.as_ref().is_some_and(|s| {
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
                // Lights are WS_EX_TRANSPARENT and never hover;
                // guard anyway so a stray message cannot be read
                // as pill hover. The approval card and the bubble
                // track no hover either (the card answers on
                // button-down, the bubble takes no input at all).
                if shared().is_some_and(|s| {
                    is_light_window(hwnd, s)
                        || is_approval_window(hwnd, s)
                        || is_bubble_window(hwnd, s)
                }) {
                    return 0;
                }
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
                if shared().is_some_and(|s| {
                    is_light_window(hwnd, s)
                        || is_approval_window(hwnd, s)
                        || is_bubble_window(hwnd, s)
                }) {
                    return 0;
                }
                let close_button = shared().is_some_and(|s| is_close_window(hwnd, s));
                set_hover(hwnd, close_button, false);
                0
            }
            WM_LBUTTONDOWN => {
                // Approval card only: a click inside a button rect
                // posts the decision (on its own thread, via
                // on_approval_click) and the refresh right after
                // hides the card — the locally-dismissed id keeps
                // the next polls from resurrecting it. Lights and
                // the bubble are WS_EX_TRANSPARENT and never land
                // here; clicks elsewhere on the card do nothing.
                if let Some(shared) = shared() {
                    if is_approval_window(hwnd, shared) {
                        let x = (l_param & 0xFFFF) as i16 as i32;
                        let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                        if let Some(button) = approval_button_at(x, y) {
                            on_approval_click(shared, button);
                            refresh_windows(shared);
                        }
                    }
                }
                0
            }
            WM_LBUTTONUP => {
                if let Some(shared) = shared() {
                    if is_light_window(hwnd, shared)
                        || is_approval_window(hwnd, shared)
                        || is_bubble_window(hwnd, shared)
                    {
                        // Transparent lights/bubble: never a pill
                        // click. The card already answered on
                        // button-down; its up must not fall through
                        // to the pill handler either.
                    } else if is_close_window(hwnd, shared) {
                        on_close_click(shared);
                    } else {
                        on_pill_click(shared);
                    }
                }
                0
            }
            WM_TIMER => {
                if _w_param == ORBIT_TIMER_ID {
                    if let Some(shared) = shared() {
                        move_orbit_lights(shared);
                    }
                } else if let Some(shared) = shared() {
                    refresh_windows(shared);
                }
                0
            }
            WM_APP_POLL | WM_DISPLAYCHANGE => {
                if let Some(shared) = shared() {
                    refresh_windows(shared);
                }
                0
            }
            WM_DESTROY => {
                // Returning the desktop to the user comes first:
                // drop the input-lock hooks on every destroy path
                // (process death would do it too — fail-open).
                super::lock::uninstall();
                // SAFETY: plain timer/quit calls on our own windows.
                KillTimer(hwnd, TIMER_ID);
                KillTimer(hwnd, ORBIT_TIMER_ID);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, _w_param, l_param),
        }
    }

    /// Create the hidden popup windows — pill, ×, the two orbit
    /// lights, the approval card, and the narration bubble — and
    /// hand them their regions (rounded rects for the buttons so
    /// clicks outside the shape fall through to the window
    /// underneath; ellipses for the lights, which are
    /// click-transparent anyway).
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

        // Orbit lights: same class, layered + click-transparent so
        // they never steal input (the input lock lets hardware
        // mouse events through only over the pill/×/approval
        // rects).
        let light_ex_style = ex_style | WS_EX_TRANSPARENT;
        let create_light = |phase: f64| -> HWND {
            let (x, y) =
                super::lights::light_top_left(super::lights::perimeter_point(monitor, phase));
            // SAFETY: created hidden like the buttons; shown later
            // via SW_SHOWNOACTIVATE from the refresh path.
            unsafe {
                CreateWindowExW(
                    light_ex_style,
                    class_name.as_ptr(),
                    pill_title.as_ptr(),
                    WS_POPUP,
                    x,
                    y,
                    LIGHT_SIZE,
                    LIGHT_SIZE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    module,
                    std::ptr::null(),
                )
            }
        };
        let light0_hwnd = create_light(0.0);
        if light0_hwnd.is_null() {
            // SAFETY: last-error read after the failed create.
            let err = unsafe { GetLastError() };
            // SAFETY: our own windows; cleanup on the way out.
            unsafe {
                DestroyWindow(pill_hwnd);
                DestroyWindow(close_hwnd);
            }
            return Err(format!("CreateWindowExW (light 0) failed: {err}"));
        }
        let light1_hwnd = create_light(0.5);
        if light1_hwnd.is_null() {
            // SAFETY: last-error read after the failed create.
            let err = unsafe { GetLastError() };
            // SAFETY: our own windows; cleanup on the way out.
            unsafe {
                DestroyWindow(pill_hwnd);
                DestroyWindow(close_hwnd);
                DestroyWindow(light0_hwnd);
            }
            return Err(format!("CreateWindowExW (light 1) failed: {err}"));
        }

        // Approval card: same ex-style as the pill (layered +
        // topmost + no-activate + toolwindow), created hidden;
        // the refresh path anchors it at the cursor on first show.
        let approval_rect = card_rect_for_cursor(cursor_pos(), monitor);
        let approval_hwnd = {
            // SAFETY: created hidden like the pill; shown later via
            // SW_SHOWNOACTIVATE from the refresh path.
            let hwnd = unsafe {
                CreateWindowExW(
                    ex_style,
                    class_name.as_ptr(),
                    pill_title.as_ptr(),
                    WS_POPUP,
                    approval_rect.left,
                    approval_rect.top,
                    APPROVAL_WIDTH,
                    APPROVAL_HEIGHT,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    module,
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                // SAFETY: last-error read after the failed create.
                let err = unsafe { GetLastError() };
                // SAFETY: our own windows; cleanup on the way out.
                unsafe {
                    DestroyWindow(pill_hwnd);
                    DestroyWindow(close_hwnd);
                    DestroyWindow(light0_hwnd);
                    DestroyWindow(light1_hwnd);
                }
                return Err(format!("CreateWindowExW (approval card) failed: {err}"));
            }
            hwnd
        };

        // Narration bubble: layered + click-transparent like the
        // lights, so it can never take a click (and its rect stays
        // out of the input lock's pass-list besides).
        let bubble_rect = bubble_rect_for_cursor(cursor_pos(), monitor);
        let bubble_hwnd = {
            // SAFETY: created hidden like the lights; shown later
            // via SW_SHOWNOACTIVATE from the refresh path.
            let hwnd = unsafe {
                CreateWindowExW(
                    light_ex_style,
                    class_name.as_ptr(),
                    pill_title.as_ptr(),
                    WS_POPUP,
                    bubble_rect.left,
                    bubble_rect.top,
                    BUBBLE_WIDTH,
                    BUBBLE_HEIGHT,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    module,
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                // SAFETY: last-error read after the failed create.
                let err = unsafe { GetLastError() };
                // SAFETY: our own windows; cleanup on the way out.
                unsafe {
                    DestroyWindow(pill_hwnd);
                    DestroyWindow(close_hwnd);
                    DestroyWindow(light0_hwnd);
                    DestroyWindow(light1_hwnd);
                    DestroyWindow(approval_hwnd);
                }
                return Err(format!("CreateWindowExW (narration bubble) failed: {err}"));
            }
            hwnd
        };

        shared
            .pill_hwnd
            .store(pill_hwnd as usize, std::sync::atomic::Ordering::SeqCst);
        shared
            .close_hwnd
            .store(close_hwnd as usize, std::sync::atomic::Ordering::SeqCst);
        shared
            .light0_hwnd
            .store(light0_hwnd as usize, std::sync::atomic::Ordering::SeqCst);
        shared
            .light1_hwnd
            .store(light1_hwnd as usize, std::sync::atomic::Ordering::SeqCst);
        shared
            .approval_hwnd
            .store(approval_hwnd as usize, std::sync::atomic::Ordering::SeqCst);
        shared
            .bubble_hwnd
            .store(bubble_hwnd as usize, std::sync::atomic::Ordering::SeqCst);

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
            for light in [light0_hwnd, light1_hwnd] {
                let light_region = CreateEllipticRgn(0, 0, LIGHT_SIZE, LIGHT_SIZE);
                if !light_region.is_null() {
                    SetWindowRgn(light, light_region, 1);
                }
            }
            let approval_region = CreateRoundRectRgn(0, 0, APPROVAL_WIDTH, APPROVAL_HEIGHT, 24, 24);
            if !approval_region.is_null() {
                SetWindowRgn(approval_hwnd, approval_region, 1);
            }
            let bubble_region = CreateRoundRectRgn(0, 0, BUBBLE_WIDTH, BUBBLE_HEIGHT, 24, 24);
            if !bubble_region.is_null() {
                SetWindowRgn(bubble_hwnd, bubble_region, 1);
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
        let light0_raw = shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst);
        let light1_raw = shared.light1_hwnd.load(std::sync::atomic::Ordering::SeqCst);
        let approval_raw = shared
            .approval_hwnd
            .load(std::sync::atomic::Ordering::SeqCst);
        let bubble_raw = shared.bubble_hwnd.load(std::sync::atomic::Ordering::SeqCst);
        apply_display_affinity(pill_raw as HWND);
        apply_display_affinity(close_raw as HWND);
        apply_display_affinity(light0_raw as HWND);
        apply_display_affinity(light1_raw as HWND);
        apply_display_affinity(approval_raw as HWND);
        apply_display_affinity(bubble_raw as HWND);
        // SAFETY: 1 s timer on our own pill window — a backstop that
        // re-runs the refresh (disable expiry, display changes) even
        // if a poll post is ever lost.
        unsafe {
            SetTimer(pill_raw as HWND, TIMER_ID, 1000, std::ptr::null());
            // SAFETY: 33 ms orbit timer on the same pill window;
            // its ticks only reposition the lights.
            SetTimer(
                pill_raw as HWND,
                ORBIT_TIMER_ID,
                super::lights::ORBIT_TICK_MS,
                std::ptr::null(),
            );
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

        let result = message_loop();
        // Every normal exit path already unhooks (refresh-exit,
        // WM_DESTROY); this covers a message-loop error return.
        super::lock::uninstall();
        result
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
    fn window_rect_at_cursor_flips_and_clamps_at_monitor_edges() {
        let monitor = rect(0, 0, 1920, 1080);
        // Sağ-alt köşe: cursor + offset taşar -> sola/üste çevirir.
        let flipped = window_rect_at_cursor((1880, 1040), (18, 18), 340, 120, monitor);
        assert_eq!(flipped.left, 1880 - 18 - 340);
        assert_eq!(flipped.top, 1040 - 18 - 120);
        assert_eq!(flipped.right, 1880 - 18);
        assert_eq!(flipped.bottom, 1040 - 18);
        // Ekran ortası: olduğu gibi cursor + offset.
        let mid = window_rect_at_cursor((960, 540), (16, 16), 320, 110, monitor);
        assert_eq!((mid.left, mid.top), (976, 556));
        // Tam köşe: çevrilmiş hâl de sığmaz -> monitör içine clamp.
        let corner = window_rect_at_cursor((1919, 1079), (18, 18), 340, 120, monitor);
        assert!(corner.right <= monitor.right && corner.bottom <= monitor.bottom);
        assert!(corner.left >= monitor.left && corner.top >= monitor.top);
        assert_eq!(
            (corner.right - corner.left, corner.bottom - corner.top),
            (340, 120)
        );
        // Sol-üst köşe (negatif orijinli monitör): negatif koordinat
        // clamp'i monitörün sol/üst kenarına yaslar.
        let monitor = rect(-1920, -200, 0, 880);
        let placed = window_rect_at_cursor((-1919, -199), (18, 18), 340, 120, monitor);
        assert!(placed.left >= monitor.left && placed.top >= monitor.top);
        assert_eq!(placed.left, -1920 + 1 + 18);
        assert_eq!(placed.top, -200 + 1 + 18);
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
    fn fetch_overlay_state_parses_payload_over_real_socket() {
        let (base, rx, handle) = serve_once(
            "200 OK",
            r#"{"state":"approval_pending","holder":"bot","pending_approval":{"id":"apr_1","summary":"Tıkla","tool":"computer_click","deadline_unix_ms":1893456000000},"narration":{"text":"ilerliyor","at_unix_ms":1893455999000,"streaming":true}}"#,
        );
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base,
        };
        let fetched = fetch_overlay_state(&config);
        handle.join().unwrap();
        let request = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            request.starts_with("GET /api/bots/bot_1/computer/overlay-state HTTP/1.1"),
            "request head: {request:?}"
        );
        assert_eq!(
            fetched,
            PollFetch::Snapshot {
                state: StateKind::ApprovalPending,
                holder: HolderKind::Bot,
                pending_approval: Some(super::approval::PendingApproval {
                    id: "apr_1".to_string(),
                    summary: "Tıkla".to_string(),
                    tool: "computer_click".to_string(),
                    deadline_unix_ms: Some(1893456000000),
                }),
                narration: Some(super::bubble::Narration {
                    text: "ilerliyor".to_string(),
                    at_unix_ms: 1893455999000,
                    streaming: true,
                }),
            }
        );
    }

    #[test]
    fn fetch_overlay_state_404_is_not_live_and_500_is_transient() {
        let (base, _rx, handle) = serve_once("404 Not Found", r#"{"error":"bot not found"}"#);
        let config = OverlayConfig {
            bot_id: "gone".to_string(),
            api_base: base,
        };
        assert_eq!(fetch_overlay_state(&config), PollFetch::NotLive);
        handle.join().unwrap();

        let (base, _rx, handle) = serve_once("500 Internal Server Error", "boom");
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base,
        };
        match fetch_overlay_state(&config) {
            PollFetch::Transient(msg) => assert!(msg.contains("500"), "{msg}"),
            other => panic!("expected Transient, got {other:?}"),
        }
        handle.join().unwrap();
    }

    #[test]
    fn parse_overlay_state_pending_and_narration_fixtures() {
        // pending dolu + deadline sayı, narration dolu + streaming.
        let body = r#"{"state":"bot_driving","holder":"bot","pending_approval":{"id":"apr_9","summary":"Onayla mı?","tool":"computer_type","deadline_unix_ms":123456789},"narration":{"text":"yazıyorum","at_unix_ms":123456000,"streaming":false}}"#;
        let wire = parse_overlay_state(body);
        assert_eq!(wire.state, StateKind::BotDriving);
        assert_eq!(wire.holder, HolderKind::Bot);
        assert_eq!(
            wire.pending_approval,
            Some(super::approval::PendingApproval {
                id: "apr_9".to_string(),
                summary: "Onayla mı?".to_string(),
                tool: "computer_type".to_string(),
                deadline_unix_ms: Some(123456789),
            })
        );
        assert_eq!(
            wire.narration,
            Some(super::bubble::Narration {
                text: "yazıyorum".to_string(),
                at_unix_ms: 123456000,
                streaming: false,
            })
        );

        // pending var ama deadline null -> None; narration null.
        let body = r#"{"state":"approval_pending","holder":null,"pending_approval":{"id":"apr_2","summary":"s","tool":"t","deadline_unix_ms":null},"narration":null}"#;
        let wire = parse_overlay_state(body);
        let pending = wire.pending_approval.expect("pending object present");
        assert_eq!(pending.id, "apr_2");
        assert_eq!(pending.deadline_unix_ms, None, "wire null -> no deadline");
        assert_eq!(wire.narration, None);
        assert_eq!(wire.holder, HolderKind::None);

        // İkisi de null / alanlar yok.
        let body = r#"{"state":"ready","holder":"user","pending_approval":null,"narration":null}"#;
        let wire = parse_overlay_state(body);
        assert_eq!(wire.pending_approval, None);
        assert_eq!(wire.narration, None);
        let absent = r#"{"state":"ready","holder":"user"}"#;
        let wire = parse_overlay_state(absent);
        assert_eq!(wire.pending_approval, None);
        assert_eq!(wire.narration, None);
    }

    #[test]
    fn parse_overlay_state_inner_objects_tolerate_braces_in_strings() {
        // Summary/text içindeki } ve kaçışlı tırnak iç nesneyi
        // erken bitirmemeli; alanlar iç nesne üzerinden okunur.
        let body = r#"{"state":"approval_pending","holder":"bot","pending_approval":{"id":"a1","summary":"şu {x} \"tuş\"","tool":"computer_click","deadline_unix_ms":42},"narration":{"text":"bitti } tamam","at_unix_ms":7,"streaming":true}}"#;
        let wire = parse_overlay_state(body);
        let pending = wire.pending_approval.expect("pending parsed");
        assert_eq!(pending.summary, "şu {x} \"tuş\"");
        assert_eq!(pending.deadline_unix_ms, Some(42));
        let narration = wire.narration.expect("narration parsed");
        assert_eq!(narration.text, "bitti } tamam");
        assert_eq!(narration.at_unix_ms, 7);
        assert!(narration.streaming);
    }

    #[test]
    fn decision_body_shape_and_wire() {
        assert_eq!(
            build_decision_body("apr_1", "allow"),
            r#"{"approval_id":"apr_1","decision":"allow"}"#
        );
        assert_eq!(
            build_decision_body("a\"b", "deny"),
            r#"{"approval_id":"a\"b","decision":"deny"}"#
        );
    }

    #[test]
    fn post_decision_sends_expected_body_over_real_socket() {
        let (base, rx, handle) = serve_once("200 OK", r#"{"decided":true}"#);
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base,
        };
        let status = post_decision(&config, "apr_1", "allow").unwrap();
        handle.join().unwrap();
        assert_eq!(status, 200);
        let request = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            request.contains("POST /api/bots/bot_1/computer/overlay-decision HTTP/1.1"),
            "{request:?}"
        );
        assert!(
            request.contains(r#"{"approval_id":"apr_1","decision":"allow"}"#),
            "{request:?}"
        );

        // 409 (zaten karar verilmiş) da status olarak döner — çağıran
        // kartı yine de gizler.
        let (base, _rx, handle) = serve_once("409 Conflict", r#"{"error":"already decided"}"#);
        let config = OverlayConfig {
            bot_id: "bot_1".to_string(),
            api_base: base,
        };
        assert_eq!(post_decision(&config, "apr_1", "deny").unwrap(), 409);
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
