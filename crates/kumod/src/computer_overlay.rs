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

use std::time::{Duration, Instant};

/// Approval card: pure geometry, button hit-testing, countdown math.
// The overlay only runs on Windows; on other targets these helpers are
// still unit-tested but have no production caller.
#[cfg_attr(not(windows), allow(dead_code))]
mod approval;
/// Narration bubble: pure visibility window and placement.
#[cfg_attr(not(windows), allow(dead_code))]
mod bubble;
/// Pure orbit-light geometry + comet sprites (`perimeter_point`,
/// lap timing, directional beam generation).
#[cfg_attr(not(windows), allow(dead_code))]
mod lights;
/// Pure input-lock decision plus the Windows LL hooks.
#[cfg_attr(not(windows), allow(dead_code))]
mod lock;
/// Per-pixel-alpha presentation helpers (GDI alpha fixup, sprite
/// blit, text background modes).
#[cfg_attr(not(windows), allow(dead_code))]
mod sprite;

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
/// Grace period for a continuously `Disconnected` session: the wire
/// state drops to `disconnected` during ordinary gaps between tool
/// calls (10 s+), so the overlay must not exit on the first such poll;
/// only 120 s of uninterrupted disconnected time ends it.
pub const DISCONNECTED_GRACE: Duration = Duration::from_secs(120);
/// Delay of the single confirmation pass that follows every
/// hidden→visible flip: a topmost no-activate window that was created
/// (or re-shown) hidden is composited by DWM only after it settles, so
/// the first visible frame can be dropped on the floor. One present +
/// raise ~120 ms later closes that window without any busy loop.
pub const PRESENT_CONFIRM_DELAY: Duration = Duration::from_millis(120);

/// Whether a continuous disconnected stretch has exhausted
/// [`DISCONNECTED_GRACE`] (`>=`, so exactly 120 s already exits).
pub fn disconnected_grace_exceeded(elapsed: Duration) -> bool {
    elapsed >= DISCONNECTED_GRACE
}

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
/// Disconnected, NoDriver, Unknown) is not-live; of those, only
/// Off/Stopped/NoDriver/Unknown end the overlay immediately (see
/// [`decide`]) — Disconnected gets the [`DISCONNECTED_GRACE`] period
/// in the poll loop before it ends the process.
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
/// `Disconnected` is the one non-live exception: sessions flap into
/// it during ordinary gaps between tool calls (the liveness window
/// is seconds, model thinking is not), and the pill must stay
/// clickable exactly then — so Disconnected keeps the same
/// holder-driven panel as live states and never exits here. The
/// poll loop's [`DISCONNECTED_GRACE`] deadline is what eventually
/// exits a session that stays disconnected. Every other non-live
/// state (Off/Stopped/NoDriver/Unknown) exits immediately as before.
pub fn decide(state: StateKind, holder: HolderKind) -> OverlayDecision {
    if state != StateKind::Disconnected && !is_live_state(state) {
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

/// Whether the input lock (and orbit lights) should be active for one
/// polled snapshot: only when the session is live (`!should_exit`),
/// the bot holds control (`HolderKind::Bot`), and the session is
/// actively driving or awaiting start/approval (`BotDriving`,
/// `ApprovalPending`, `BotWaiting`, `Starting`). `Ready` idle and
/// `Disconnected` never lock the user's keyboard or mouse.
pub fn should_lock_for_state(state: StateKind, holder: HolderKind, should_exit: bool) -> bool {
    !should_exit
        && holder == HolderKind::Bot
        && matches!(
            state,
            StateKind::BotDriving
                | StateKind::ApprovalPending
                | StateKind::BotWaiting
                | StateKind::Starting
        )
}

/// One overlay panel window the present/raise sequence tracks. The
/// orbit lights are deliberately excluded: their ~33 ms timer already
/// re-presents and re-raises them every frame — which is exactly the
/// path the panel windows were missing (see [`PresentPlan`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum PresentSlot {
    Pill,
    Close,
    Approval,
    Bubble,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl PresentSlot {
    /// Every tracked slot, in paint order (pill, ×, card, bubble).
    pub const ALL: [PresentSlot; 4] = [
        PresentSlot::Pill,
        PresentSlot::Close,
        PresentSlot::Approval,
        PresentSlot::Bubble,
    ];

    /// Single-bit mask for this slot inside a [`PresentPlan`] bitmask.
    pub fn bit(self) -> u8 {
        1u8 << self as u8
    }
}

/// What one refresh frame must do to one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum FrameAction {
    /// Hidden and staying hidden: nothing to do, never raised.
    Idle,
    /// Visibility flipped hidden→visible: the full present sequence
    /// (paint while hidden, one show+topmost call, one post-show
    /// present) plus a single delayed confirmation pass.
    PresentNow,
    /// Already visible and the slow safety pass is due: z-order only.
    Reassert,
    /// Already visible, safety pass not due: repaint only.
    Hold,
    /// Visibility flipped visible→hidden: hide it.
    Hide,
}

/// Visibility-transition + z-order bookkeeping behind the present
/// sequence. Pure (no Win32): `win32::refresh_windows` feeds it the
/// visibility it is about to command plus the timer throttle and then
/// executes the returned [`FrameAction`], mirroring how
/// [`should_lock_for_state`] is factored.
///
/// A hidden→visible flip ALWAYS yields [`FrameAction::PresentNow`] and
/// is never gated by the reassert throttle: a second session's first
/// snapshot presents at once instead of inheriting an "already shown"
/// belief from a previous frame or a reused overlay process.
#[derive(Debug, Clone)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct PresentPlan {
    /// Slots currently commanded visible.
    shown: u8,
    /// Slots awaiting the delayed confirmation pass.
    confirm: u8,
    /// When that confirmation pass becomes due.
    confirm_at: Option<Instant>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl PresentPlan {
    pub fn new() -> Self {
        Self {
            shown: 0,
            confirm: 0,
            confirm_at: None,
        }
    }

    /// Forget all visibility state (session teardown).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Record the visibility `slot` is about to get and return what
    /// this frame must do about it.
    pub fn frame(&mut self, slot: PresentSlot, visible: bool, reassert_due: bool) -> FrameAction {
        let bit = slot.bit();
        let was_visible = self.shown & bit != 0;
        if !visible {
            self.shown &= !bit;
            self.confirm &= !bit;
            return if was_visible {
                FrameAction::Hide
            } else {
                FrameAction::Idle
            };
        }
        self.shown |= bit;
        if !was_visible {
            self.confirm |= bit;
            self.confirm_at = Some(Instant::now() + PRESENT_CONFIRM_DELAY);
            return FrameAction::PresentNow;
        }
        if reassert_due {
            FrameAction::Reassert
        } else {
            FrameAction::Hold
        }
    }

    /// Re-arm a slot whose window the OS reports hidden although the
    /// plan believes it is on screen (a dropped compositor frame, or a
    /// reused overlay process that no longer owns its z-order). The
    /// next [`Self::frame`] then takes the full present path instead
    /// of a no-op hold.
    pub fn reconcile(&mut self, slot: PresentSlot, os_visible: bool) {
        if !os_visible {
            self.shown &= !slot.bit();
            self.confirm &= !slot.bit();
        }
    }

    /// Whether the periodic safety pass may touch `slot`: only a
    /// window this plan believes is on screen *and* that the OS agrees
    /// is visible. Hidden windows are never reasserted topmost.
    pub fn reassert_permitted(&self, slot: PresentSlot, os_visible: bool) -> bool {
        os_visible && self.shown & slot.bit() != 0
    }

    /// Slots commanded visible, as a mask.
    pub fn visible_mask(&self) -> u8 {
        self.shown
    }

    /// Take the delayed confirmation pass once its deadline has passed:
    /// returns the slots to re-present and clears the schedule, so the
    /// pass fires exactly once per visibility flip and never on
    /// hidden windows (they are removed from the set on hide).
    pub fn take_confirmation(&mut self, now: Instant) -> Option<u8> {
        let at = self.confirm_at?;
        if now < at {
            return None;
        }
        self.confirm_at = None;
        let slots = std::mem::take(&mut self.confirm);
        (slots != 0).then_some(slots)
    }
}

impl Default for PresentPlan {
    fn default() -> Self {
        Self::new()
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
    use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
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

    /// Locate the byte offset right after `:` for a JSON object key
    /// matching `field` (an unescaped ASCII identifier). Respects JSON
    /// string literals and nested `{...}` depth so text inside string
    /// values (`"narration":{"text":"\"holder\":\"none\""}`) can never
    /// shadow real object keys, and top-level (`depth == 1`) keys
    /// always take precedence over nested object keys (while nested
    /// keys like `"session":{"state":"ready","holder":"bot"}` remain
    /// readable as fallback when no top-level key exists).
    fn find_json_key_value_start(body: &str, field: &str) -> Option<usize> {
        let bytes = body.as_bytes();
        let mut pos = 0usize;
        let mut depth: i32 = 0;
        let mut nested_fallback: Option<usize> = None;
        while pos < bytes.len() {
            match bytes[pos] {
                b'{' => {
                    depth += 1;
                    pos += 1;
                }
                b'}' => {
                    depth = (depth - 1).max(0);
                    pos += 1;
                }
                b'"' => {
                    let key_start = pos + 1;
                    pos += 1;
                    let mut escaped = false;
                    let mut has_escape = false;
                    let mut key_end = None;
                    while pos < bytes.len() {
                        let b = bytes[pos];
                        if escaped {
                            escaped = false;
                        } else if b == b'\\' {
                            escaped = true;
                            has_escape = true;
                        } else if b == b'"' {
                            key_end = Some(pos);
                            pos += 1;
                            break;
                        }
                        pos += 1;
                    }
                    let key_end = key_end?;
                    let mut after_ws = pos;
                    while after_ws < bytes.len() && bytes[after_ws].is_ascii_whitespace() {
                        after_ws += 1;
                    }
                    if bytes.get(after_ws) == Some(&b':')
                        && !has_escape
                        && &body[key_start..key_end] == field
                    {
                        let value_start = after_ws + 1;
                        if depth == 1 {
                            return Some(value_start);
                        }
                        if depth > 1 && nested_fallback.is_none() {
                            nested_fallback = Some(value_start);
                        }
                    }
                }
                _ => {
                    pos += 1;
                }
            }
        }
        nested_fallback
    }

    /// Extract the string value of a JSON object field, e.g.
    /// `extract_string_field(body, "state")`. Returns `None` when the
    /// field is absent or its value is not a string (e.g. `null`).
    pub fn extract_string_field(body: &str, field: &str) -> Option<String> {
        let value_start = find_json_key_value_start(body, field)?;
        let mut chars = body[value_start..].trim_start().chars();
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
        let value_start = find_json_key_value_start(body, field)?;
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

    /// Extract the integer value of a JSON object field.
    /// Returns `None` when the field is absent or its value is not a
    /// number (e.g. `null`) — the `deadline_unix_ms` null case.
    pub fn extract_i64_field(body: &str, field: &str) -> Option<i64> {
        let value_start = find_json_key_value_start(body, field)?;
        let digits = body[value_start..].trim_start();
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

    /// Extract the boolean value of a JSON object field.
    /// Returns `None` when the field is absent or its value is not
    /// `true`/`false` — the `streaming` field of a narration.
    pub fn extract_bool_field(body: &str, field: &str) -> Option<bool> {
        let value_start = find_json_key_value_start(body, field)?;
        let value = body[value_start..].trim_start();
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

    /// One blocking HTTP round-trip against the daemon with a bounded
    /// connect timeout and IPv4 preference (avoiding 2 s `[::1]` stalls
    /// when `localhost` resolves IPv6 first against an IPv4 daemon).
    fn connect_with_timeout(hostport: &str, timeout: Duration) -> Result<TcpStream, String> {
        let mut addrs: Vec<SocketAddr> = hostport
            .to_socket_addrs()
            .map_err(|err| format!("resolving {hostport} failed: {err}"))?
            .collect();
        if addrs.is_empty() {
            return Err(format!("resolving {hostport} returned no addresses"));
        }
        addrs.sort_by_key(|addr| u8::from(!addr.is_ipv4()));
        let mut last_err = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(stream) => return Ok(stream),
                Err(err) => last_err = Some(err),
            }
        }
        Err(format!(
            "connecting to {hostport} failed: {}",
            last_err
                .map(|err| err.to_string())
                .unwrap_or_else(|| "no addresses".to_string())
        ))
    }

    pub fn http_request(
        api_base: &str,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<HttpResponse, String> {
        let hostport = parse_api_base_hostport(api_base)?;
        let request = build_request(method, &hostport, path, body);
        let mut stream = connect_with_timeout(&hostport, Duration::from_millis(800))?;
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
        /// UI-thread light presentation caches: last ULW placement
        /// (rect + travel direction) per light, written by the
        /// orbit move and read back by `WM_PAINT` so a repaint
        /// re-presents exactly what the last move presented.
        pub shown_light0: Option<(MonitorRect, super::lights::LightDir)>,
        pub shown_light1: Option<(MonitorRect, super::lights::LightDir)>,
        /// Last time `reassert_topmost` ran on the orbit timer (throttled
        /// to avoid 33 ms `SetWindowPos` thrash).
        pub last_topmost_at: Option<Instant>,
        /// UI-thread visibility transitions + z-order bookkeeping for
        /// the present/raise sequence (see [`super::PresentPlan`]).
        pub present: super::PresentPlan,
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
                shown_light0: None,
                shown_light1: None,
                last_topmost_at: None,
                present: super::PresentPlan::new(),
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
        pub poll_wakeup: (Mutex<bool>, Condvar),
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
                poll_wakeup: (Mutex::new(false), Condvar::new()),
                pill_hwnd: AtomicUsize::new(0),
                close_hwnd: AtomicUsize::new(0),
                light0_hwnd: AtomicUsize::new(0),
                light1_hwnd: AtomicUsize::new(0),
                approval_hwnd: AtomicUsize::new(0),
                bubble_hwnd: AtomicUsize::new(0),
                takeover_seq: AtomicU64::new(1),
            }
        }

        pub fn wake_poll(&self) {
            let (lock, cvar) = &self.poll_wakeup;
            let mut woken = lock.lock().unwrap_or_else(|p| p.into_inner());
            *woken = true;
            cvar.notify_one();
        }

        pub fn post_ui_refresh(&self) {
            #[cfg(windows)]
            super::win32::post_poll(self.pill_hwnd.load(Ordering::SeqCst));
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
    /// set (Disconnected only after [`super::DISCONNECTED_GRACE`] of
    /// continuous disconnected polls), when the bot is gone (404), or
    /// after [`MAX_TRANSIENT_POLL_ERRORS`] consecutive failures.
    #[allow(dead_code)] // driven by the Win32 layer; fetch paths are test-covered
    pub fn poll_loop(shared: &Shared, notify: impl Fn()) {
        struct PollPanicGuard<'a, F: Fn()> {
            shared: &'a Shared,
            notify: &'a F,
            disarmed: bool,
        }
        impl<F: Fn()> Drop for PollPanicGuard<'_, F> {
            fn drop(&mut self) {
                if !self.disarmed {
                    {
                        let mut guard = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        guard.exited = true;
                    }
                    (self.notify)();
                }
            }
        }

        let mut panic_guard = PollPanicGuard {
            shared,
            notify: &notify,
            disarmed: false,
        };
        let mut consecutive_errors: u32 = 0;
        // First poll instant of the current uninterrupted
        // Disconnected stretch; `None` while live (reset on any
        // non-Disconnected snapshot).
        let mut disconnected_since: Option<Instant> = None;
        loop {
            match fetch_overlay_state(&shared.config) {
                PollFetch::Snapshot {
                    state,
                    holder,
                    pending_approval,
                    narration,
                } => {
                    consecutive_errors = 0;
                    let mut decision = super::decide(state, holder);
                    // Disconnected grace: `decide` never exits for
                    // Disconnected, so the loop owns the deadline —
                    // continuous disconnected time (reset whenever a
                    // live state returns) past DISCONNECTED_GRACE
                    // flips the decision to exit via the normal
                    // exited+break path below.
                    let grace_exceeded = if state == StateKind::Disconnected {
                        let since = *disconnected_since.get_or_insert_with(Instant::now);
                        super::disconnected_grace_exceeded(since.elapsed())
                    } else {
                        disconnected_since = None;
                        false
                    };
                    if grace_exceeded {
                        decision.should_exit = true;
                    }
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
                        panic_guard.disarmed = true;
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
                    panic_guard.disarmed = true;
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
                        panic_guard.disarmed = true;
                        break;
                    }
                }
            }
            let (lock, cvar) = &shared.poll_wakeup;
            let woken = lock.lock().unwrap_or_else(|p| p.into_inner());
            let (mut woken, _) = cvar
                .wait_timeout_while(woken, super::POLL_INTERVAL, |w| !*w)
                .unwrap_or_else(|p| p.into_inner());
            *woken = false;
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
        let shared_for_http = Arc::clone(shared);
        std::thread::spawn(move || {
            let config = &shared_for_http.config;
            match post_takeover(config, &action, &request_id) {
                Ok(status) if (200..300).contains(&status) => {
                    info!(
                        bot_id = %config.bot_id,
                        action = %action,
                        request_id = %request_id,
                        "computer takeover posted from overlay"
                    );
                    if action == "take" {
                        super::lock::disarm_now();
                    }
                    shared_for_http.wake_poll();
                }
                Ok(status) => {
                    warn!(
                        bot_id = %config.bot_id,
                        action = %action,
                        status,
                        "computer takeover POST answered non-2xx from overlay"
                    );
                    {
                        let mut guard = shared_for_http
                            .state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        guard.takeover_holder_at_click = None;
                        guard.takeover_clicked_at = None;
                    }
                    shared_for_http.post_ui_refresh();
                }
                Err(err) => {
                    warn!(
                        bot_id = %config.bot_id,
                        action = %action,
                        error = %err,
                        "computer takeover POST failed from overlay"
                    );
                    {
                        let mut guard = shared_for_http
                            .state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        guard.takeover_holder_at_click = None;
                        guard.takeover_clicked_at = None;
                    }
                    shared_for_http.post_ui_refresh();
                }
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
        let shared_for_http = Arc::clone(shared);
        std::thread::spawn(move || {
            let config = &shared_for_http.config;
            match post_stop(config) {
                Ok(status) if (200..300).contains(&status) => {
                    info!(bot_id = %config.bot_id, "computer stop posted from overlay");
                    super::lock::disarm_now();
                    shared_for_http.wake_poll();
                }
                Ok(status) => {
                    warn!(
                        bot_id = %config.bot_id,
                        status,
                        "computer stop POST answered non-2xx from overlay"
                    );
                    {
                        let mut guard = shared_for_http
                            .state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        guard.stop_clicked_at = None;
                    }
                    shared_for_http.post_ui_refresh();
                }
                Err(err) => {
                    warn!(
                        bot_id = %config.bot_id,
                        error = %err,
                        "computer stop POST failed from overlay"
                    );
                    {
                        let mut guard = shared_for_http
                            .state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        guard.stop_clicked_at = None;
                    }
                    shared_for_http.post_ui_refresh();
                }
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
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use tracing::{info, warn};

    use super::approval::{
        absolute_button_rects, allow_rect_rel, approval_button_at, card_rect_for_cursor,
        card_visible, deny_rect_rel, remaining_seconds, ApprovalButton, APPROVAL_HEIGHT,
        APPROVAL_TITLE, APPROVAL_WIDTH, COLOR_ALLOW, COLOR_DENY,
    };
    use super::bubble::{bubble_rect_for_cursor, bubble_visible, BUBBLE_HEIGHT, BUBBLE_WIDTH};
    use super::http::{on_approval_click, on_close_click, on_pill_click, poll_loop, Shared};
    use super::lock::WM_APP_EMERGENCY_TAKEOVER;
    use super::{
        close_rect, pill_rect, FrameAction, HolderKind, MonitorRect, OverlayConfig, PresentSlot,
        CLOSE_SIZE, EDGE_MARGIN, PILL_HEIGHT, PILL_WIDTH,
    };

    type HWND = *mut c_void;
    type HDC = *mut c_void;
    type HFONT = *mut c_void;
    type HBRUSH = *mut c_void;
    type HRGN = *mut c_void;
    type HGDIOBJ = *mut c_void;
    type HBITMAP = *mut c_void;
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
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOSIZE: u32 = 0x0001;
    /// `SWP_SHOWWINDOW`: shows the window inside the same `SetWindowPos`
    /// call that inserts it at the top of the topmost band, without
    /// activating anything. This is the one atomic "show + raise" the
    /// separate `ShowWindow`/`SetWindowPos` pair never was.
    const SWP_SHOWWINDOW: u32 = 0x0040;
    /// `HWND_TOPMOST` (`(HWND)-1`): top of the topmost band.
    const HWND_TOPMOST_RAW: isize = -1;
    /// Throttle for the periodic safety reassert: raising every timer
    /// tick unconditionally is 33 ms `SetWindowPos` thrash, and a raise
    /// that fires that often is ignored by the compositor anyway.
    const REASSERT_THROTTLE_MS: u64 = 500;

    const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    /// `WDA_EXCLUDEFROMCAPTURE` (Windows 10 2004+): the window is
    /// excluded from screen-capture surfaces, so the agent's own
    /// screenshots never contain the overlay.
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;
    /// `ULW_ALPHA` (winuser.h): `UpdateLayeredWindow` takes
    /// per-pixel alpha from the source surface bytes (with
    /// `AlphaFormat = AC_SRC_ALPHA` in the blend function). This
    /// is the *only* presentation path now: constant-alpha
    /// `SetLayeredWindowAttributes` cannot express the comet
    /// sprites' graded alpha, and GDI-painted surfaces need the
    /// per-pixel fixup in the `sprite` module either way.
    const ULW_ALPHA: u32 = 0x0000_0002;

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

    /// `BLENDFUNCTION` (winuser.h) for `UpdateLayeredWindow`:
    /// `blend_op`/`blend_flags` 0, full-opacity source constant,
    /// `alpha_format = AC_SRC_ALPHA` (1) for premultiplied
    /// per-pixel alpha.
    #[allow(dead_code)] // fields are read by the OS across the FFI boundary
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BlendFunction {
        blend_op: u8,
        blend_flags: u8,
        source_constant_alpha: u8,
        alpha_format: u8,
    }

    /// `BITMAPINFOHEADER` (wingdi.h), filled by us for
    /// `CreateDIBSection`: 32 bpp, negative height = top-down so
    /// row 0 is the window's top row and the buffer layout
    /// matches `sprite`'s premultiplied BGRA sprites.
    #[allow(dead_code)] // fields are read by the OS across the FFI boundary
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_pels_per_meter: i32,
        y_pels_per_meter: i32,
        colors_used: u32,
        colors_important: u32,
    }

    /// `BITMAPINFO` (wingdi.h): header plus one colour slot
    /// (`BI_RGB` ignores it, but the struct must cover the
    /// header the OS reads).
    #[allow(dead_code)] // fields are read by the OS across the FFI boundary
    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [u32; 1],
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
        fn SetProcessDpiAwarenessContext(context: *mut std::ffi::c_void) -> i32;
        fn IsWindowVisible(hwnd: HWND) -> i32;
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
        fn UpdateLayeredWindow(
            hwnd: HWND,
            dst_dc: HDC,
            dst: *const Point,
            size: *const Point, // SIZE {cx, cy} has Point's layout
            src_dc: HDC,
            src: *const Point,
            key_color: u32,
            blend: *const BlendFunction,
            flags: u32,
        ) -> i32;
        fn GetWindowRect(hwnd: HWND, rect: *mut Rect) -> i32;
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
        fn CreateCompatibleDC(dc: HDC) -> HDC;
        fn CreateDIBSection(
            dc: HDC,
            info: *const BitmapInfo,
            usage: u32,
            bits: *mut *mut c_void,
            section: *mut c_void,
            offset: u32,
        ) -> HBITMAP;
        fn DeleteDC(dc: HDC) -> i32;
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
        fn SetBkColor(dc: HDC, color: u32) -> u32;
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

    fn monitor_rect_from_point(point: (i32, i32), flags: u32, use_work: bool) -> MonitorRect {
        let fallback = || MonitorRect {
            left: 0,
            top: 0,
            // SAFETY of the fallback numbers is irrelevant: they are
            // only used if the monitor APIs themselves fail.
            right: unsafe { GetSystemMetrics(0) }.max(1),
            bottom: unsafe { GetSystemMetrics(1) }.max(1),
        };
        unsafe {
            let monitor = MonitorFromPoint(
                Point {
                    x: point.0,
                    y: point.1,
                },
                flags,
            );
            if monitor.is_null() {
                return fallback();
            }
            let mut info: MonitorInfo = std::mem::zeroed();
            info.cb_size = std::mem::size_of::<MonitorInfo>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return fallback();
            }
            let rect = if use_work {
                info.rc_work
            } else {
                info.rc_monitor
            };
            MonitorRect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            }
        }
    }

    /// Primary monitor `rcMonitor` via `MonitorFromPoint` +
    /// `GetMonitorInfoW` (never `SM_CXSCREEN` as the primary source).
    fn primary_monitor_rect() -> MonitorRect {
        monitor_rect_from_point((0, 0), MONITOR_DEFAULTTOPRIMARY, false)
    }

    /// Primary monitor `rcWork` (excludes the Windows taskbar so
    /// the Devral pill and × button never sit over or fight the
    /// taskbar for topmost z-order).
    fn primary_work_rect() -> MonitorRect {
        monitor_rect_from_point((0, 0), MONITOR_DEFAULTTOPRIMARY, true)
    }

    /// `rcMonitor` of the monitor nearest `point` (supports multi-monitor
    /// setups including negative coordinates).
    fn monitor_rect_at(point: (i32, i32)) -> MonitorRect {
        monitor_rect_from_point(point, MONITOR_DEFAULTTONEAREST, false)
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

    /// One window's presentation surface: a compatible memory DC
    /// holding a 32 bpp top-down DIB section, created once and
    /// reused for the process lifetime (recreated only if the
    /// required size ever changes). All painting happens into
    /// this DC; [`LayeredSurface::present`] pushes it to the
    /// layered window with `UpdateLayeredWindow`. `destroy` releases
    /// the GDI handles on size-change recreation and at `win32::run`
    /// exit.
    struct LayeredSurface {
        dc: HDC,
        dib: HBITMAP,
        old_bmp: HGDIOBJ,
        bits: *mut u8,
        bits_len: usize,
        width: i32,
        height: i32,
    }

    // SAFETY: GDI handles and the DIB bits are only ever touched on
    // the overlay UI thread (every `LayeredSurface`/`SurfaceSet`
    // access goes through the `SURFACES` mutex from that thread's
    // paint/refresh paths); the mutex makes the set itself safe to
    // share, this impl only satisfies the `Send` bound it requires.
    unsafe impl Send for LayeredSurface {}

    impl LayeredSurface {
        fn create(width: i32, height: i32) -> Option<Self> {
            if width <= 0 || height <= 0 {
                return None;
            }
            let bits_len = usize::try_from(width)
                .ok()?
                .checked_mul(usize::try_from(height).ok()?)?
                .checked_mul(4)?;
            // SAFETY: plain GDI surface creation on our own
            // compatible DC; every fallible step is null-checked
            // before the surface is handed out.
            unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                if dc.is_null() {
                    return None;
                }
                let mut info: BitmapInfo = std::mem::zeroed();
                info.header.size = std::mem::size_of::<BitmapInfoHeader>() as u32;
                info.header.width = width;
                info.header.height = -height; // top-down rows
                info.header.planes = 1;
                info.header.bit_count = 32;
                info.header.compression = 0; // BI_RGB
                let mut bits_ptr: *mut c_void = std::ptr::null_mut();
                let dib = CreateDIBSection(
                    dc,
                    &info,
                    0, // DIB_RGB_COLORS
                    &mut bits_ptr,
                    std::ptr::null_mut(),
                    0,
                );
                if dib.is_null() || bits_ptr.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let old_bmp = SelectObject(dc, dib);
                let surface = Self {
                    dc,
                    dib,
                    old_bmp,
                    bits: bits_ptr.cast::<u8>(),
                    bits_len,
                    width,
                    height,
                };
                // CreateDIBSection does not guarantee zeroed
                // bits for BI_RGB; start transparent black.
                std::ptr::write_bytes(surface.bits, 0, surface.bits_len);
                Some(surface)
            }
        }

        /// Release the GDI handles (size-change path only) and
        /// reset to the empty state.
        fn destroy(&mut self) {
            let dc = std::mem::replace(&mut self.dc, std::ptr::null_mut());
            let dib = std::mem::replace(&mut self.dib, std::ptr::null_mut());
            let old_bmp = std::mem::replace(&mut self.old_bmp, std::ptr::null_mut());
            self.bits = std::ptr::null_mut();
            self.bits_len = 0;
            self.width = 0;
            self.height = 0;
            // SAFETY: handles are ours from `create`; the stock
            // bitmap is selected back before the DIB is deleted.
            unsafe {
                if !dc.is_null() {
                    if !old_bmp.is_null() {
                        SelectObject(dc, old_bmp);
                    }
                    if !dib.is_null() {
                        DeleteObject(dib);
                    }
                    DeleteDC(dc);
                } else if !dib.is_null() {
                    DeleteObject(dib);
                }
            }
        }

        /// Recreate at a new size when needed; `true` when the
        /// surface is usable at (`width`, `height`) afterwards.
        fn ensure_size(&mut self, width: i32, height: i32) -> bool {
            if self.width == width && self.height == height && !self.dc.is_null() {
                return true;
            }
            self.destroy();
            match Self::create(width, height) {
                Some(surface) => {
                    *self = surface;
                    true
                }
                None => false,
            }
        }

        /// Reset every pixel to transparent black (the unpainted
        /// state `fix_alpha_in_place` reads as alpha 0).
        fn clear(&mut self) {
            if !self.bits.is_null() && self.bits_len > 0 {
                // SAFETY: bits/bits_len came from CreateDIBSection.
                unsafe {
                    std::ptr::write_bytes(self.bits, 0, self.bits_len);
                }
            }
        }

        fn bits_slice_mut(&mut self) -> &mut [u8] {
            if self.bits.is_null() {
                &mut []
            } else {
                // SAFETY: bits_len is the section's exact size.
                unsafe { std::slice::from_raw_parts_mut(self.bits, self.bits_len) }
            }
        }

        /// Present the surface as the window's pixels at
        /// (`x`, `y`) with size (`width`, `height`) — ULW owns
        /// geometry, so callers never move/resize layered windows
        /// with `SetWindowPos`. The source is the surface's
        /// top-left; `width`/`height` may be smaller than the
        /// surface (the lights present one orientation's slice of
        /// their square max-size surface).
        fn present(&self, hwnd: HWND, x: i32, y: i32, width: i32, height: i32) -> bool {
            if self.dc.is_null() {
                return false;
            }
            let blend = BlendFunction {
                blend_op: 0,
                blend_flags: 0,
                source_constant_alpha: 255,
                alpha_format: 1, // AC_SRC_ALPHA (premultiplied)
            };
            let dst = Point { x, y };
            let size = Point {
                x: width,
                y: height,
            };
            let src = Point { x: 0, y: 0 };
            // SAFETY: hwnd/src_dc/blend are this thread's own
            // objects, valid for the call; null dst_dc means the
            // window surface is updated directly.
            let ok = unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    std::ptr::null_mut(),
                    &dst,
                    &size,
                    self.dc,
                    &src,
                    0,
                    &blend,
                    ULW_ALPHA,
                )
            };
            if ok == 0 {
                // SAFETY: plain last-error read after the failure.
                let err = unsafe { GetLastError() };
                warn!(
                    error_code = err,
                    hwnd = hwnd as usize,
                    "UpdateLayeredWindow failed; overlay window may not appear"
                );
                false
            } else {
                true
            }
        }
    }

    /// Every window's surface, created lazily on first render and
    /// then kept for the process lifetime. Guarded by a mutex
    /// purely for static storage; all access happens on the UI
    /// thread.
    #[derive(Default)]
    struct SurfaceSet {
        pill: Option<LayeredSurface>,
        close: Option<LayeredSurface>,
        light0: Option<LayeredSurface>,
        light1: Option<LayeredSurface>,
        approval: Option<LayeredSurface>,
        bubble: Option<LayeredSurface>,
    }

    impl SurfaceSet {
        fn destroy_all(&mut self) {
            for slot in [
                &mut self.pill,
                &mut self.close,
                &mut self.light0,
                &mut self.light1,
                &mut self.approval,
                &mut self.bubble,
            ] {
                if let Some(mut surface) = slot.take() {
                    surface.destroy();
                }
            }
        }
    }

    static SURFACES: OnceLock<Mutex<SurfaceSet>> = OnceLock::new();

    fn surfaces() -> &'static Mutex<SurfaceSet> {
        SURFACES.get_or_init(|| Mutex::new(SurfaceSet::default()))
    }

    /// Raise one window to the top of the topmost band *without*
    /// touching geometry: `SetWindowPos` with `NOMOVE | NOSIZE`
    /// changes only z-order, so it can never fight ULW's
    /// position/size. Used for the steady-state safety pass and by
    /// [`present_now`] (which shows in the very same call).
    fn raise_topmost(hwnd: HWND) {
        if hwnd.is_null() {
            return;
        }
        // SAFETY: our own window; NOACTIVATE keeps focus where it
        // is, NOMOVE/NOSIZE keeps the ULW geometry untouched.
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST_RAW as HWND,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }

    /// The atomic "show + raise" used on every hidden→visible flip:
    /// one `SetWindowPos` that inserts the window at the top of the
    /// topmost band *and* shows it (`SWP_SHOWWINDOW`), never
    /// activating it. A separate `ShowWindow` followed by a
    /// `NOMOVE|NOSIZE` raise — what the refresh path used to do — is
    /// a z-order no-op for a topmost window whose redirection surface
    /// is not live yet, which is why the panel only appeared after
    /// some other activation forced a DWM pass.
    fn show_topmost(hwnd: HWND) {
        if hwnd.is_null() {
            return;
        }
        // SAFETY: our own window; NOACTIVATE keeps focus where it is,
        // NOMOVE/NOSIZE keeps the ULW geometry untouched.
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST_RAW as HWND,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
    }

    /// One refresh frame's worth of present/raise for a single window:
    /// paint, z-order, hide — or the full transition sequence.
    ///
    /// `dst` is the rect this frame wants the window presented at
    /// (`None` keeps the current one, which for a visible window is
    /// exactly what the last present used). `reassert_due` is the
    /// frame-wide throttle decision (one per refresh, not one per
    /// slot), so the slow safety raise stays shared.
    fn apply_frame_action(
        shared: &Shared,
        slot: PresentSlot,
        hwnd: HWND,
        close_button: bool,
        visible: bool,
        dst: Option<(i32, i32)>,
        reassert_due: bool,
    ) {
        let action = {
            let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            // A window the plan thinks is on screen but the OS reports
            // hidden (compositor drop, reused overlay process) is
            // re-armed here, so it takes the present path again
            // instead of a no-op hold.
            if !hwnd.is_null() {
                // SAFETY: plain query on our own window.
                let os_visible = unsafe { IsWindowVisible(hwnd) != 0 };
                guard.present.reconcile(slot, os_visible);
            }
            guard.present.frame(slot, visible, reassert_due)
        };
        if hwnd.is_null() {
            return;
        }
        match action {
            FrameAction::PresentNow => present_now(hwnd, close_button, dst),
            FrameAction::Reassert => {
                render_window(hwnd, close_button, dst);
                raise_topmost(hwnd);
            }
            FrameAction::Hold => {
                render_window(hwnd, close_button, dst);
            }
            // SAFETY: hiding our own window.
            FrameAction::Hide => unsafe {
                ShowWindow(hwnd, SW_HIDE);
            },
            FrameAction::Idle => {}
        }
    }

    /// Full present sequence for a window whose visibility just
    /// flipped on:
    ///
    /// 1. paint into its layered surface and present with ULW while
    ///    still hidden — pixels *and* geometry exist before the show,
    ///    so the first visible frame is never stale/empty;
    /// 2. one `SetWindowPos(HWND_TOPMOST, SWP_SHOWWINDOW)` that shows
    ///    it and seats it at the top of the topmost band together,
    ///    with `NOACTIVATE` (focus never moves);
    /// 3. a post-show present (the frame DWM actually composites) plus
    ///    `InvalidateRect` so a stray `WM_PAINT` re-presents the same
    ///    content;
    /// 4. the delayed confirmation pass armed by `PresentPlan::frame`,
    ///    fired once by the 33 ms timer ~120 ms later.
    fn present_now(hwnd: HWND, close_button: bool, dst: Option<(i32, i32)>) {
        render_window(hwnd, close_button, dst);
        show_topmost(hwnd);
        // SAFETY: our own window; erase=FALSE keeps the layered
        // surface (ULW owns the pixels).
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        render_window(hwnd, close_button, dst);
    }

    /// The one delayed confirmation pass after a visibility flip: re-present
    /// and re-raise the windows that just appeared, so a compositor
    /// settle that dropped the first frame still ends with the pill/×
    /// on screen. Runs at most once per flip (the plan hands out the
    /// set once) and never touches a window that has been hidden since.
    fn confirm_present(shared: &Shared, slots: u8) {
        for slot in PresentSlot::ALL {
            if slots & slot.bit() == 0 {
                continue;
            }
            let (hwnd, close_button) = slot_window(shared, slot);
            if hwnd.is_null() {
                continue;
            }
            present_now(hwnd, close_button, None);
        }
    }

    /// The window handle and paint flag behind one tracked slot.
    fn slot_window(shared: &Shared, slot: PresentSlot) -> (HWND, bool) {
        let hwnd = match slot {
            PresentSlot::Pill => shared.pill_hwnd.load(std::sync::atomic::Ordering::SeqCst),
            PresentSlot::Close => shared.close_hwnd.load(std::sync::atomic::Ordering::SeqCst),
            PresentSlot::Approval => shared
                .approval_hwnd
                .load(std::sync::atomic::Ordering::SeqCst),
            PresentSlot::Bubble => shared.bubble_hwnd.load(std::sync::atomic::Ordering::SeqCst),
        };
        (hwnd as HWND, slot == PresentSlot::Close)
    }

    /// The shared reassert throttle: `true` (and re-armed) when the last
    /// z-order pass is at least [`REASSERT_THROTTLE_MS`] old, so the
    /// safety raise stays slow while a hidden→visible flip never waits
    /// for it.
    fn reassert_due(state: &mut super::http::SharedState, now: Instant) -> bool {
        let due = state.last_topmost_at.is_none_or(|at| {
            now.saturating_duration_since(at) >= Duration::from_millis(REASSERT_THROTTLE_MS)
        });
        if due {
            state.last_topmost_at = Some(now);
        }
        due
    }

    /// Reposition + repaint both orbit lights for the current
    /// lap phase. ULW is the single geometry source: each light's
    /// placement (rect + direction) is cached in the shared state,
    /// its sprite surface presented at that rect, and only then
    /// is z-order reasserted. Called from the refresh path (first
    /// show) and from the 33 ms orbit timer; does nothing unless
    /// the holder is the bot and the orbit clock is running.
    fn move_orbit_lights(shared: &Shared) {
        let started_at = {
            let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            match guard.snapshot.as_ref() {
                Some(snap)
                    if super::should_lock_for_state(
                        snap.state,
                        snap.holder,
                        snap.decision.should_exit,
                    ) =>
                {
                    guard.orbit_started_at
                }
                _ => None,
            }
        };
        let Some(started_at) = started_at else {
            return;
        };
        let monitor = primary_monitor_rect();
        let placements = super::lights::orbit_placements(monitor, started_at.elapsed());
        let lights = [
            shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst),
            shared.light1_hwnd.load(std::sync::atomic::Ordering::SeqCst),
        ];
        for (index, (raw, placement)) in lights.iter().zip(placements).enumerate() {
            if *raw == 0 {
                continue;
            }
            {
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                if index == 0 {
                    guard.shown_light0 = Some(placement);
                } else {
                    guard.shown_light1 = Some(placement);
                }
            }
            let hwnd = *raw as HWND;
            render_window(hwnd, false, None);
            raise_topmost(hwnd);
        }
    }

    /// Re-assert HWND_TOPMOST for the visible non-light windows on
    /// the orbit tick. Geometry is ULW-owned, so this uses only
    /// `NOMOVE | NOSIZE` (see [`raise_topmost`]) and never moves or
    /// resizes a window. An activated window in the topmost band (the
    /// chat app while the user talks to it) otherwise slides above
    /// a static pill between poll refreshes: the lights never
    /// vanished because their 33 ms timer re-raises them, the pill
    /// (raised only on poll refresh) did — it sat visibly correct
    /// in enumeration yet never composited above the active chat.
    ///
    /// Hidden windows are never reasserted: the pass reads the
    /// visibility plan *and* the OS, so a hide that just landed (or a
    /// window the compositor dropped) only costs z-order churn, never
    /// an accidental show.
    fn reassert_topmost(shared: &Shared) {
        let shown = {
            let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            guard.present.visible_mask()
        };
        for slot in PresentSlot::ALL {
            if shown & slot.bit() == 0 {
                continue;
            }
            let (hwnd, _) = slot_window(shared, slot);
            if hwnd.is_null() {
                continue;
            }
            // SAFETY: plain visibility query on our own window.
            let os_visible = unsafe { IsWindowVisible(hwnd) != 0 };
            let permitted = {
                let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.present.reassert_permitted(slot, os_visible)
            };
            if permitted {
                raise_topmost(hwnd);
            }
        }
    }

    pub(super) fn post_poll(pill_hwnd_raw: usize) {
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
        // Support/diagnostic opt-out: with
        // KUMO_OVERLAY_CAPTURE_EXCLUDE=0 the exclusion is skipped
        // (windows then appear in screenshots/captures — the point
        // when verifying rendering headlessly). Default: excluded.
        if std::env::var("KUMO_OVERLAY_CAPTURE_EXCLUDE").as_deref() == Ok("0") {
            return;
        }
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
            {
                // Forget every visibility transition: the windows are
                // about to be destroyed, so no confirmation pass may
                // try to present one of them.
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.present.reset();
            }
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

        let work = primary_work_rect();
        let now = std::time::Instant::now();
        let bot_holds = snapshot.as_ref().is_some_and(|snap| {
            super::should_lock_for_state(snap.state, snap.holder, snap.decision.should_exit)
        });
        let pill_r = pill_rect(work, PILL_WIDTH, PILL_HEIGHT, EDGE_MARGIN);
        let close_r = close_rect(work, CLOSE_SIZE, EDGE_MARGIN);
        // One throttle decision for the whole frame: the slow safety
        // reassert is shared by all four panel slots, so the first
        // visible window cannot consume it for the rest.
        let due_now = {
            let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            reassert_due(&mut guard, now)
        };

        let pill_visible = snapshot
            .as_ref()
            .is_some_and(|snap| snap.decision.pill_visible);
        // Visibility transitions are decided by the pure plan: a
        // hidden→visible flip takes the full present sequence
        // (paint → show+topmost → post-show present → delayed
        // confirmation) and never waits for the reassert throttle;
        // steady visible frames repaint and only raise when due.
        apply_frame_action(
            shared,
            PresentSlot::Pill,
            pill,
            false,
            pill_visible,
            Some((pill_r.left, pill_r.top)),
            due_now,
        );
        if let Some(snap) = snapshot.as_ref().filter(|_| pill_visible) {
            let label = snap.decision.pill_label.map(str::to_string);
            let disabled = shared.pill_disabled_now(now);
            {
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.shown_label = label;
                guard.shown_disabled = disabled;
            }
        }

        let close_visible = snapshot
            .as_ref()
            .is_some_and(|snap| snap.decision.close_visible);
        apply_frame_action(
            shared,
            PresentSlot::Close,
            close,
            true,
            close_visible,
            Some((close_r.left, close_r.top)),
            due_now,
        );
        if close_visible {
            let stop_disabled = shared.stop_disabled_now(now);
            {
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.shown_stop_disabled = stop_disabled;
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
                            let cursor = cursor_pos();
                            let rect = card_rect_for_cursor(cursor, monitor_rect_at(cursor));
                            guard.shown_approval_id = Some(pending.id.clone());
                            guard.approval_card_rect = Some(rect);
                            rect
                        }
                    }
                };
                approval_button_rects = Some(absolute_button_rects(card_r));
                // ULW presents at the card rect; the transition path
                // (show+topmost, post-show present, one delayed
                // confirmation) is shared with the pill. The countdown
                // text is painted from the snapshot at render time.
                apply_frame_action(
                    shared,
                    PresentSlot::Approval,
                    approval_hwnd,
                    false,
                    true,
                    Some((card_r.left, card_r.top)),
                    due_now,
                );
                let remaining = pending
                    .deadline_unix_ms
                    .map(|deadline| remaining_seconds(deadline, now_unix_ms()))
                    .unwrap_or(-1);
                {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    guard.shown_approval_id = Some(pending.id.clone());
                    guard.shown_approval_summary = Some(pending.summary.clone());
                    guard.shown_approval_remaining = remaining;
                }
            } else {
                apply_frame_action(
                    shared,
                    PresentSlot::Approval,
                    approval_hwnd,
                    false,
                    false,
                    None,
                    due_now,
                );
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
                            let cursor = cursor_pos();
                            let rect = bubble_rect_for_cursor(cursor, monitor_rect_at(cursor));
                            guard.bubble_rect = Some(rect);
                            rect
                        }
                    }
                };
                // ULW presents at the bubble rect; the transition path
                // (show+topmost, post-show present, one delayed
                // confirmation) is shared with the pill.
                apply_frame_action(
                    shared,
                    PresentSlot::Bubble,
                    bubble_hwnd,
                    false,
                    true,
                    Some((bubble_r.left, bubble_r.top)),
                    due_now,
                );
                {
                    let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    guard.shown_bubble_text = Some(narration.text.clone());
                }
            } else {
                apply_frame_action(
                    shared,
                    PresentSlot::Bubble,
                    bubble_hwnd,
                    false,
                    false,
                    None,
                    due_now,
                );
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
        // lapping from the moment it took over. Show first, then
        // present + raise (a present that lands before the show is
        // dropped on this Windows build); their ~33 ms timer keeps
        // re-presenting them afterwards, which is the path the panel
        // windows now get from `present_now` + the confirmation pass.
        let light0 = shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
        let light1 = shared.light1_hwnd.load(std::sync::atomic::Ordering::SeqCst) as HWND;
        if bot_holds {
            {
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                if guard.orbit_started_at.is_none() {
                    guard.orbit_started_at = Some(now);
                }
            }
            // Show + raise both lights without activating anything.
            if !light0.is_null() {
                show_topmost(light0);
            }
            if !light1.is_null() {
                show_topmost(light1);
            }
            move_orbit_lights(shared);
        } else {
            {
                let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.orbit_started_at = None;
                guard.shown_light0 = None;
                guard.shown_light1 = None;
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
    ///
    /// Text background: `BK_TRANSPARENT` (1) so glyph boxes are
    /// never filled — the old code passed mode `2`, which is
    /// `BK_OPAQUE` and filled every glyph box with the DC's
    /// default white background (the white boxes seen in captures
    /// despite the "TRANSPARENT" comment). As a second line of
    /// defence the DC background colour is also set to the fill
    /// colour behind the text (`bk_color`), so even a driver that
    /// ignored the mode would paint an invisible box.
    fn draw_text(
        dc: HDC,
        text: &str,
        rect: &mut Rect,
        format: u32,
        font: HFONT,
        color: (u8, u8, u8),
        bk_color: (u8, u8, u8),
    ) {
        let wide_text = wide(text);
        // SAFETY: dc/font are the surface DC and a font this
        // process created (or null, which keeps the stock font).
        unsafe {
            let old_font = if font.is_null() {
                std::ptr::null_mut()
            } else {
                SelectObject(dc, font)
            };
            SetBkMode(dc, super::sprite::BK_TRANSPARENT);
            SetBkColor(dc, color_ref(bk_color));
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
            COLOR_BG,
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
            COLOR_BG,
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
                COLOR_BG,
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
                fill,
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
        draw_text(
            dc,
            &text,
            &mut text_rect,
            0x40010,
            font,
            COLOR_TEXT,
            COLOR_BG,
        );
        if !font.is_null() {
            // SAFETY: font created by make_font above.
            unsafe {
                DeleteObject(font);
            }
        }
    }

    /// Pill/× GDI paint into a surface DC: rounded-rect fill +
    /// 1 px border + centered label. All GDI objects created here
    /// are deleted before returning.
    fn paint_pill_close(dc: HDC, width: i32, height: i32, close_button: bool) {
        let now = std::time::Instant::now();
        let (label, disabled, hovered) = match shared() {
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

        // SAFETY: region+brushes+font created and deleted here;
        // FillRgn/FrameRgn on null handles are skipped by the guards.
        unsafe {
            let region = CreateRoundRectRgn(0, 0, width, height, 18, 18);
            let bg_brush = CreateSolidBrush(color_ref(bg));
            if !region.is_null() && !bg_brush.is_null() {
                FillRgn(dc, region, bg_brush);
            }
            let border_brush = CreateSolidBrush(color_ref(COLOR_BORDER));
            if !region.is_null() && !border_brush.is_null() {
                FrameRgn(dc, region, border_brush, 1, 1);
            }
            let font = make_font(if close_button { -22 } else { -15 }, 600);
            let mut text_rect = Rect {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            // DT_CENTER | DT_VCENTER | DT_SINGLELINE; background
            // colour behind the glyphs is the fill itself.
            draw_text(
                dc,
                &label,
                &mut text_rect,
                0x1 | 0x4 | 0x20,
                font,
                text_color,
                bg,
            );
            if !font.is_null() {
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
        }
    }

    /// Which presentation surface a window renders into.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SurfaceKind {
        Pill,
        Close,
        Light(usize),
        Approval,
        Bubble,
    }

    /// Paint one window into its memory surface and present it
    /// with `UpdateLayeredWindow` — the single path that gives a
    /// window pixels, position and size. `dst` is the requested
    /// top-left for the fixed-size windows (the light windows
    /// ignore it and use their cached placement); `None` falls
    /// back to the window's current rect. Lights blit their
    /// cached premultiplied comet sprite (no alpha fixup — the
    /// graded alpha *is* the sprite); every other window is
    /// GDI-painted into the surface DC and then alpha-fixed
    /// (painted RGB -> opaque, cleared black -> transparent).
    /// Returns whether ULW accepted the presentation.
    fn render_window(hwnd: HWND, close_button: bool, dst: Option<(i32, i32)>) -> bool {
        let Some(shared) = shared() else {
            return false;
        };
        let kind = if is_light_window(hwnd, shared) {
            SurfaceKind::Light(
                if hwnd as usize == shared.light0_hwnd.load(std::sync::atomic::Ordering::SeqCst) {
                    0
                } else {
                    1
                },
            )
        } else if is_approval_window(hwnd, shared) {
            SurfaceKind::Approval
        } else if is_bubble_window(hwnd, shared) {
            SurfaceKind::Bubble
        } else if close_button {
            SurfaceKind::Close
        } else {
            SurfaceKind::Pill
        };

        let mut light_dir: Option<super::lights::LightDir> = None;
        let (dst_x, dst_y, width, height, surface_width, surface_height);
        match kind {
            SurfaceKind::Light(index) => {
                let placement = {
                    let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    if index == 0 {
                        guard.shown_light0
                    } else {
                        guard.shown_light1
                    }
                };
                let Some((rect, dir)) = placement else {
                    return false;
                };
                light_dir = Some(dir);
                dst_x = rect.left;
                dst_y = rect.top;
                width = rect.right - rect.left;
                height = rect.bottom - rect.top;
                // One square max-size surface serves both
                // orientations: the presented slice is
                // `width` x `height` from its top-left.
                surface_width = super::lights::LIGHT_LONG;
                surface_height = super::lights::LIGHT_LONG;
            }
            _ => {
                let (x, y) = match dst {
                    Some(position) => position,
                    None => {
                        let mut window_rect = Rect::default();
                        // SAFETY: plain out-param query on our own window.
                        unsafe {
                            GetWindowRect(hwnd, &mut window_rect);
                        }
                        (window_rect.left, window_rect.top)
                    }
                };
                dst_x = x;
                dst_y = y;
                let (fallback_w, fallback_h) = match kind {
                    SurfaceKind::Pill => (PILL_WIDTH, PILL_HEIGHT),
                    SurfaceKind::Close => (CLOSE_SIZE, CLOSE_SIZE),
                    SurfaceKind::Approval => (APPROVAL_WIDTH, APPROVAL_HEIGHT),
                    SurfaceKind::Bubble => (BUBBLE_WIDTH, BUBBLE_HEIGHT),
                    SurfaceKind::Light(_) => (super::lights::LIGHT_LONG, super::lights::LIGHT_LONG),
                };
                // The client size (set by the last ULW present)
                // is authoritative; the constants only seed a
                // paint that lands before the first present.
                let mut client = Rect::default();
                // SAFETY: plain out-param query on our own window.
                unsafe {
                    GetClientRect(hwnd, &mut client);
                }
                let client_w = client.right - client.left;
                let client_h = client.bottom - client.top;
                width = if client_w > 0 { client_w } else { fallback_w };
                height = if client_h > 0 { client_h } else { fallback_h };
                surface_width = width;
                surface_height = height;
            }
        }

        let mut set = surfaces().lock().unwrap_or_else(|p| p.into_inner());
        let slot = match kind {
            SurfaceKind::Pill => &mut set.pill,
            SurfaceKind::Close => &mut set.close,
            SurfaceKind::Light(0) => &mut set.light0,
            SurfaceKind::Light(_) => &mut set.light1,
            SurfaceKind::Approval => &mut set.approval,
            SurfaceKind::Bubble => &mut set.bubble,
        };
        if slot.is_none() {
            *slot = LayeredSurface::create(surface_width, surface_height);
        }
        let Some(surface) = slot.as_mut() else {
            warn!("computer overlay: presentation surface creation failed");
            return false;
        };
        if !surface.ensure_size(surface_width, surface_height) {
            warn!("computer overlay: presentation surface resize failed");
            return false;
        }
        surface.clear();
        if let Some(dir) = light_dir {
            let sprite = super::lights::comet_sprite(dir);
            super::sprite::blit_sprite_rows(
                surface.bits_slice_mut(),
                surface_width as usize,
                &sprite.pixels,
                sprite.width as usize,
                sprite.height as usize,
            );
            surface.present(hwnd, dst_x, dst_y, width, height)
        } else {
            let dc = surface.dc;
            match kind {
                SurfaceKind::Approval => paint_approval_card(dc, width, height),
                SurfaceKind::Bubble => paint_bubble(dc, width, height),
                _ => paint_pill_close(dc, width, height, close_button),
            }
            super::sprite::fix_alpha_in_place(surface.bits_slice_mut());
            if matches!(kind, SurfaceKind::Pill | SurfaceKind::Close) {
                super::sprite::ensure_min_hit_alpha(surface.bits_slice_mut());
            }
            surface.present(hwnd, dst_x, dst_y, width, height)
        }
    }

    /// `WM_PAINT` entry: the `BeginPaint`/`EndPaint` pair
    /// validates the window's update region, but nothing is drawn
    /// to the paint DC — drawing there would write the layered
    /// surface at GDI alpha 0 (the original invisibility bug).
    /// Instead the window is rendered into its memory surface
    /// and presented with ULW at its current window position
    /// (lights re-present their cached placement).
    fn paint_window(hwnd: HWND, close_button: bool) {
        // SAFETY: BeginPaint/EndPaint pair on our own window.
        unsafe {
            let mut paint: PaintStruct = std::mem::zeroed();
            let paint_dc = BeginPaint(hwnd, &mut paint);
            if paint_dc.is_null() {
                return;
            }
            let mut window_rect = Rect::default();
            GetWindowRect(hwnd, &mut window_rect);
            render_window(
                hwnd,
                close_button,
                Some((window_rect.left, window_rect.top)),
            );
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
                // Handle pill, close, and approval-card clicks immediately
                // on button-down so bot `SendInput` cursor movement or
                // micro-drags before button-up can never drop a click.
                if let Some(shared) = shared() {
                    if is_light_window(hwnd, shared) || is_bubble_window(hwnd, shared) {
                        return 0;
                    }
                    if is_approval_window(hwnd, shared) {
                        let x = (l_param & 0xFFFF) as i16 as i32;
                        let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                        if let Some(button) = approval_button_at(x, y) {
                            on_approval_click(shared, button);
                            refresh_windows(shared);
                        }
                    } else if is_close_window(hwnd, shared) {
                        on_close_click(shared);
                        refresh_windows(shared);
                    } else {
                        on_pill_click(shared);
                        refresh_windows(shared);
                    }
                }
                0
            }
            WM_LBUTTONUP => {
                // Clicks already trigger on WM_LBUTTONDOWN; ignore up so
                // orphan releases never fire a duplicate or stray click.
                0
            }
            WM_APP_EMERGENCY_TAKEOVER => {
                if let Some(shared) = shared() {
                    let bot_controls = {
                        let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        guard
                            .snapshot
                            .as_ref()
                            .is_some_and(|s| s.holder == HolderKind::Bot && !s.decision.should_exit)
                    };
                    if bot_controls {
                        on_pill_click(shared);
                        refresh_windows(shared);
                    }
                }
                0
            }
            WM_TIMER => {
                if _w_param == ORBIT_TIMER_ID {
                    if let Some(shared) = shared() {
                        let now = std::time::Instant::now();
                        // Two things ride this 33 ms timer: the slow
                        // safety reassert (throttled) and the ONE
                        // confirmation pass a visibility flip arms for
                        // ~120 ms later. Neither is a per-tick raise.
                        let (should_reassert, confirmation) = {
                            let mut guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                            let due = reassert_due(&mut guard, now);
                            (due, guard.present.take_confirmation(now))
                        };
                        if should_reassert {
                            reassert_topmost(shared);
                        }
                        if let Some(slots) = confirmation {
                            confirm_present(shared, slots);
                        }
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
                let is_pill = shared().is_some_and(|s| {
                    hwnd as usize == s.pill_hwnd.load(std::sync::atomic::Ordering::SeqCst)
                });
                if is_pill {
                    // Returning the desktop to the user comes first:
                    // drop the input-lock hooks on the pill destroy path
                    // (process death would do it too — fail-open).
                    super::lock::set_pill_hwnd(0);
                    super::lock::uninstall();
                    // SAFETY: plain timer/quit calls on our own pill window.
                    KillTimer(hwnd, TIMER_ID);
                    KillTimer(hwnd, ORBIT_TIMER_ID);
                    PostQuitMessage(0);
                }
                0
            }
            _ => DefWindowProcW(hwnd, message, _w_param, l_param),
        }
    }

    /// Create the hidden popup windows — pill, ×, the two orbit
    /// lights, the approval card, and the narration bubble — and
    /// hand them their regions (rounded rects for the buttons so
    /// clicks outside the shape fall through to the window
    /// underneath; the lights get none — click-transparent with a
    /// per-direction ULW size and sprite-shaped alpha).
    fn create_windows(shared: &Shared) -> Result<(), String> {
        let class_name = wide("KumoComputerOverlay");
        // SAFETY: plain module-handle query for this process.
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        // SAFETY: class struct lives until RegisterClassW returns
        // (it copies the struct); the name buffer outlives the call.
        unsafe {
            let cursor = LoadCursorW(std::ptr::null_mut(), 32512usize as *const u16); // IDC_ARROW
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
        let work = primary_work_rect();
        let pill = pill_rect(work, PILL_WIDTH, PILL_HEIGHT, EDGE_MARGIN);
        let close = close_rect(work, CLOSE_SIZE, EDGE_MARGIN);
        let ex_style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW;
        let pill_title = wide("KumoComputerOverlay");
        let pill_hwnd = {
            // SAFETY: window created hidden (no WS_VISIBLE); the
            // refresh path's present sequence (show_topmost plus a
            // post-show present) is what first shows it.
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
            // Seed rect only (the window is hidden): the first ULW
            // present in the refresh path sets the real placement
            // and size for the phase's edge.
            let (seed, _) = super::lights::light_placement(
                monitor,
                super::lights::perimeter_point(monitor, phase),
            );
            // SAFETY: created hidden like the buttons; the refresh
            // path's show_topmost + present is what first shows them.
            unsafe {
                CreateWindowExW(
                    light_ex_style,
                    class_name.as_ptr(),
                    pill_title.as_ptr(),
                    WS_POPUP,
                    seed.left,
                    seed.top,
                    seed.right - seed.left,
                    seed.bottom - seed.top,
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
            // SAFETY: created hidden like the pill; the refresh path's
            // present sequence shows it on the first snapshot.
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
            // SAFETY: created hidden like the lights; the refresh path's
            // present sequence shows it on first appearance.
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

        // No constant-alpha call: every window is presented
        // per-pixel through UpdateLayeredWindow (ULW_ALPHA) from
        // its memory surface on first render, which is also what
        // makes the windows show at all (a GDI-painted layered
        // surface sits at alpha 0 until ULW presents it).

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

        // No SetWindowRgn on any overlay window: a window region
        // plus UpdateLayeredWindow presentation does not composite
        // on this Windows build (lights without a region render;
        // pill/close/card/bubble with one never reach the screen
        // despite visible windows and painted surfaces — proven by
        // live screenshot). Rounded corners come from the surface
        // alpha instead (paint fills inside the roundrect, corners
        // stay alpha 0 and ULW shows exactly that).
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
        // Per-monitor DPI awareness FIRST, before any window exists:
        // monitor rects, window placement and — critically — the
        // low-level hook points must all live in one coordinate
        // space. Unaware, the hook delivered physical points while
        // the lock rects were virtualized logical ones, so hardware
        // clicks on the pill (outside their logical rects on a
        // scaled display) were swallowed by our own lock and the
        // Devral button never received them (injected clicks
        // bypassed the rect check, masking the bug in tests).
        // SAFETY: plain context switch on our own fresh process.
        unsafe {
            let ok = SetProcessDpiAwarenessContext((-4_isize) as *mut std::ffi::c_void);
            if ok == 0 {
                // SAFETY: plain last-error read right after failure.
                let err = GetLastError();
                warn!(
                    error_code = err,
                    "SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2) failed; \
                     overlay coordinates may mismatch on scaled displays"
                );
            }
        }
        let shared = Arc::new(Shared::new(config));
        SHARED
            .set(Arc::clone(&shared))
            .map_err(|_| "computer overlay shared state already initialized".to_string())?;

        create_windows(&shared)?;

        let pill_raw = shared.pill_hwnd.load(std::sync::atomic::Ordering::SeqCst);
        super::lock::set_pill_hwnd(pill_raw);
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
        super::lock::set_pill_hwnd(0);
        super::lock::uninstall();
        surfaces()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .destroy_all();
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
            StateKind::NoDriver,
            StateKind::Unknown,
        ] {
            assert!(!is_live_state(state), "{state:?} must not be live");
            for holder in [HolderKind::Bot, HolderKind::User, HolderKind::None] {
                let decision = decide(state, holder);
                assert!(decision.should_exit, "{state:?}/{holder:?}");
                assert!(!decision.pill_visible, "{state:?}/{holder:?}");
                assert_eq!(decision.pill_label, None, "{state:?}/{holder:?}");
                assert!(!decision.close_visible, "{state:?}/{holder:?}");
            }
        }
    }

    #[test]
    fn decision_disconnected_keeps_panel_by_holder() {
        // Disconnected is not live, but `decide` alone must not exit
        // (the poll loop owns the 120 s grace deadline) and must not
        // hide the panel either: sessions flap into Disconnected
        // during ordinary gaps between tool calls, and the pill has
        // to stay clickable exactly then.
        assert!(!is_live_state(StateKind::Disconnected));
        let bot = decide(StateKind::Disconnected, HolderKind::Bot);
        assert!(!bot.should_exit);
        assert!(bot.pill_visible && bot.close_visible);
        assert_eq!(bot.pill_label, Some(LABEL_TAKE));
        let user = decide(StateKind::Disconnected, HolderKind::User);
        assert!(!user.should_exit);
        assert!(user.pill_visible && user.close_visible);
        assert_eq!(user.pill_label, Some(LABEL_HAND_BACK));
        let none = decide(StateKind::Disconnected, HolderKind::None);
        assert!(!none.should_exit);
        assert!(!none.pill_visible && none.close_visible);
        assert_eq!(none.pill_label, None);
    }

    #[test]
    fn disconnected_grace_exceeded_at_exactly_120_seconds() {
        assert!(!disconnected_grace_exceeded(Duration::ZERO));
        assert!(!disconnected_grace_exceeded(Duration::from_secs(119)));
        assert!(disconnected_grace_exceeded(Duration::from_secs(120)));
        assert!(disconnected_grace_exceeded(Duration::from_secs(121)));
    }

    #[test]
    fn present_transition_raises_only_when_becoming_visible() {
        // Scripted visibility flips for one window:
        // hidden → visible → visible → hidden → visible.
        // Exactly the two hidden→visible flips take the present
        // sequence; the repeated-visible frame never does.
        let mut plan = PresentPlan::new();
        let script = [true, true, false, true];
        let actions: Vec<FrameAction> = script
            .into_iter()
            .map(|visible| plan.frame(PresentSlot::Pill, visible, false))
            .collect();
        assert_eq!(
            actions,
            vec![
                FrameAction::PresentNow,
                FrameAction::Hold,
                FrameAction::Hide,
                FrameAction::PresentNow,
            ]
        );
        // Exactly the two hidden→visible flips take the present
        // sequence; the held frame never does.
        let present_count = actions
            .iter()
            .filter(|action| **action == FrameAction::PresentNow)
            .count();
        assert_eq!(present_count, 2);

        // Steady visible with the slow safety pass due raises z-order
        // only — never a second full present.
        assert_eq!(
            plan.frame(PresentSlot::Pill, true, true),
            FrameAction::Reassert
        );
        // Hiding from that state hides once, then stays a no-op.
        assert_eq!(
            plan.frame(PresentSlot::Pill, false, true),
            FrameAction::Hide
        );
        assert_eq!(
            plan.frame(PresentSlot::Pill, false, true),
            FrameAction::Idle
        );
    }

    #[test]
    fn hidden_windows_are_never_reasserted_topmost() {
        let mut plan = PresentPlan::new();
        // Never shown: the safety pass may not touch it even when the
        // OS still reports a stale visible state for it.
        assert!(!plan.reassert_permitted(PresentSlot::Pill, true));
        assert_eq!(
            plan.frame(PresentSlot::Pill, false, true),
            FrameAction::Idle
        );
        assert!(!plan.reassert_permitted(PresentSlot::Pill, true));

        // Visible: permitted only while the OS agrees it is visible.
        plan.frame(PresentSlot::Pill, true, false);
        assert!(plan.reassert_permitted(PresentSlot::Pill, true));
        assert!(!plan.reassert_permitted(PresentSlot::Pill, false));

        // Hidden again: never reasserted, whatever the OS claims.
        plan.frame(PresentSlot::Pill, false, false);
        assert!(!plan.reassert_permitted(PresentSlot::Pill, true));
        // Untouched slots stay out of the visible mask entirely.
        assert_eq!(plan.visible_mask(), 0);
    }

    #[test]
    fn second_session_start_presents_before_the_first_poll_completes() {
        // A fresh overlay process (or a fresh plan) presents the panel
        // on its FIRST snapshot: the 500 ms reassert throttle is not
        // consulted for a hidden→visible flip.
        let mut plan = PresentPlan::new();
        assert_eq!(
            plan.frame(PresentSlot::Pill, true, false),
            FrameAction::PresentNow
        );
        assert_eq!(
            plan.frame(PresentSlot::Close, true, false),
            FrameAction::PresentNow
        );
        assert_eq!(
            plan.visible_mask(),
            PresentSlot::Pill.bit() | PresentSlot::Close.bit()
        );
        // The pill/× are not throttled into a Hold; a steady frame is.
        assert_eq!(
            plan.frame(PresentSlot::Pill, true, false),
            FrameAction::Hold
        );

        // Reused overlay process (session.rs keeps the same child for
        // the same bot): the plan believes the pill is on screen while
        // the OS reports it hidden — reconcile re-arms the present.
        plan.reconcile(PresentSlot::Pill, false);
        assert_eq!(
            plan.frame(PresentSlot::Pill, true, false),
            FrameAction::PresentNow
        );

        // The confirmation pass fires once, ~120 ms after the flip,
        // and covers exactly the windows that just appeared.
        let now = Instant::now();
        assert!(plan.take_confirmation(now).is_none(), "not due yet");
        let slots = plan
            .take_confirmation(now + PRESENT_CONFIRM_DELAY)
            .expect("confirmation due after the delay");
        assert_eq!(
            slots,
            PresentSlot::Pill.bit() | PresentSlot::Close.bit(),
            "only transitioned slots are confirmed"
        );
        assert!(
            plan.take_confirmation(now + Duration::from_secs(5))
                .is_none(),
            "the pass never repeats"
        );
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

    #[test]
    fn extract_string_field_ignores_nested_string_shadowing() {
        let body = r#"{"narration":{"text":"\"holder\":\"none\" \"state\":\"off\"","at_unix_ms":1,"streaming":true},"pending_approval":{"id":"a1","summary":"\"holder\":\"user\"","tool":"click"},"state":"bot_driving","holder":"bot"}"#;
        assert_eq!(extract_state(body), StateKind::BotDriving);
        assert_eq!(extract_holder(body), HolderKind::Bot);
        let pending = extract_pending_approval(body).expect("pending parsed");
        assert_eq!(pending.id, "a1");
        assert_eq!(pending.summary, "\"holder\":\"user\"");
    }

    #[test]
    fn bot_holds_locks_only_during_active_control_states() {
        for active in [
            StateKind::BotDriving,
            StateKind::ApprovalPending,
            StateKind::BotWaiting,
            StateKind::Starting,
        ] {
            assert!(
                should_lock_for_state(active, HolderKind::Bot, false),
                "{active:?} with Bot holder must lock"
            );
            assert!(
                !should_lock_for_state(active, HolderKind::Bot, true),
                "should_exit must never lock"
            );
            assert!(
                !should_lock_for_state(active, HolderKind::User, false),
                "User holder must never lock"
            );
            assert!(
                !should_lock_for_state(active, HolderKind::None, false),
                "None holder must never lock"
            );
        }
        for unlocked in [
            StateKind::Ready,
            StateKind::Disconnected,
            StateKind::UserDriving,
            StateKind::LoginPending,
            StateKind::Off,
            StateKind::Stopped,
            StateKind::NoDriver,
            StateKind::Unknown,
        ] {
            assert!(
                !should_lock_for_state(unlocked, HolderKind::Bot, false),
                "{unlocked:?} must NOT lock user input"
            );
        }
    }
}
