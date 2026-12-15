//! Shared middleware for `computer-` (`cua-driver`) MCP servers across both
//! the external relay (`kumod computer-proxy`) and the native `McpManager`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{OnceLock, RwLock as StdRwLock};

use async_trait::async_trait;
use serde_json::{json, Value};

static OVERLAY_PIDS: OnceLock<StdRwLock<Vec<u32>>> = OnceLock::new();

fn overlay_pids_store() -> &'static StdRwLock<Vec<u32>> {
    OVERLAY_PIDS.get_or_init(|| StdRwLock::new(Vec::new()))
}

/// Register a spawned `computer-overlay` process ID so `list_windows` outputs
/// strip KumoBot's own overlay windows by PID as well as class/title.
pub fn register_overlay_pid(pid: u32) {
    if let Ok(mut guard) = overlay_pids_store().write() {
        if !guard.contains(&pid) {
            guard.push(pid);
        }
    }
}

/// Unregister a stopped `computer-overlay` process ID.
pub fn unregister_overlay_pid(pid: u32) {
    if let Ok(mut guard) = overlay_pids_store().write() {
        guard.retain(|&p| p != pid);
    }
}

/// Returns the current daemon/proxy PID plus any registered overlay PIDs.
pub fn own_and_overlay_pids() -> Vec<u32> {
    let mut pids = vec![std::process::id()];
    if let Ok(guard) = overlay_pids_store().read() {
        for &p in guard.iter() {
            if !pids.contains(&p) {
                pids.push(p);
            }
        }
    }
    pids
}

/// Filters KumoBot's own overlay windows out of a `list_windows` MCP result
/// (both markdown `content` text blocks and `structuredContent` JSON arrays).
pub(crate) fn filter_list_windows_result(result: &mut Value) {
    let pids = own_and_overlay_pids();
    filter_list_windows_result_with_pids(result, &pids);
}

pub(crate) fn filter_list_windows_result_with_pids(result: &mut Value, own_pids: &[u32]) {
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        for item in content.iter_mut() {
            if item.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    let filtered =
                        kumo_computer::overlay_filter::filter_list_windows_markdown(text, own_pids);
                    item["text"] = Value::String(filtered);
                }
            }
        }
    }
    if let Some(sc) = result.get_mut("structuredContent") {
        let _ = kumo_computer::overlay_filter::filter_list_windows_json(sc, own_pids);
        if let Some(state_val) = sc.get_mut("state") {
            let _ = kumo_computer::overlay_filter::filter_list_windows_json(state_val, own_pids);
        }
    }
}

mod actions;
mod schema;
mod screens;
mod semantic_tools;
mod settle_probe;
#[cfg(test)]
mod tests;
mod visibility;
mod wait_scroll;
pub mod win_focus;

pub use schema::{
    augment_browser_tool_schema, augment_computer_tool_schema, augment_tools_list_response,
    synthetic_computer_act_mcp_info, synthetic_computer_act_tool_json,
    synthetic_computer_check_mcp_info, synthetic_computer_check_tool_json,
    synthetic_computer_find_mcp_info, synthetic_computer_find_tool_json,
    synthetic_computer_say_mcp_info, synthetic_computer_say_tool_json,
};
pub use visibility::{annotate_and_project_markdown, classify_web_element_visibility};

/// Re-exported for `McpManager`'s browser routing decision (the same
/// `list_windows` readers the light probe uses).
pub(crate) use wait_scroll::window_class_and_title;

use actions::{
    check_form_write_safety, execute_batch_actions, execute_bring_to_front, execute_launch_app,
    execute_scroll, invoke_with_foreground_recovery,
};
use semantic_tools::{
    execute_computer_act, execute_computer_check, execute_computer_find, execute_computer_say,
};
use visibility::{
    capture_id_from_result, check_click_offscreen, execute_get_window_state,
    filter_fake_expand_actions, inject_capture_id_into_header,
};
use wait_scroll::{execute_scroll_into_view, execute_wait_for_change, execute_wait_for_window};

/// Where a semantic step is delivered when the bot has a browser surface.
///
/// Constructed by `McpManager` (which alone knows the bot's `browser-`
/// server and the target window's class/title) and passed down to
/// `computer_act`/`computer_find`; the relay never builds one, so a relayed
/// call always takes the desktop path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticRoute {
    /// A `browser-` (Playwright clone) server owns this window.
    Browser { server_id: String },
}

const MAX_SNAPSHOT_WINDOWS: usize = 16;
const MAX_SNAPSHOTS_PER_WINDOW: usize = 4;
pub(super) const DEFAULT_SCROLL_REPEAT_DELAY_MS: u64 = 150;
pub(super) const DEFAULT_BATCH_STEP_DELAY_MS: u64 = 50;
pub(super) const MAX_REPEAT_COUNT: usize = 20;
pub(super) const MAX_BATCH_STEPS: usize = 20;
pub(super) const MAX_BATCH_EXPANDED_ACTIONS: usize = 25;
pub(super) const MAX_STEP_DELAY_MS: u64 = 2000;
pub(super) const FOREGROUND_RETRY_SETTLE_MS: u64 = 80;
pub(super) const CONTENT_ONLY_MIN_MAX_ELEMENTS: u64 = 1500;
pub(super) const CONTENT_ONLY_EXTRA_ELEMENTS: u64 = 400;
pub(super) const MAX_DRIVER_ELEMENTS: u64 = 5000;
pub(super) const CONTENT_ONLY_MIN_TIMEOUT_MS: u64 = 5000;

/// Floor for `wait_for_change`'s light poll, in milliseconds.
///
/// The historical 250ms floor existed because *every* poll was a full
/// `get_window_state` tree walk (a 30s wait meant ~120 walks). The default
/// poll is now a `list_windows` probe that compares only the revision/title
/// (no tree walk, no screenshot), so the floor drops to 100ms: waiting with
/// 100ms granularity costs a window enumeration per tick instead of a tree
/// walk, and still returns on the first changed tick.
pub(super) const LIGHT_POLL_MS_FLOOR: u64 = 100;
/// Default light poll interval (see [`LIGHT_POLL_MS_FLOOR`]).
pub(super) const LIGHT_POLL_MS_DEFAULT: u64 = 100;
/// Floor kept while polling degrades to full tree reads (the driver's
/// window enumeration carried no usable revision/title, so each tick has to
/// walk the tree): the old 250ms churn bound applies again unchanged.
pub(super) const FULL_READ_POLL_MS_FLOOR: u64 = 250;

/// KumoBot-only screenshot pre-downscale keys (`max_width`/`max_height`).
/// The driver takes ONE bound (`max_image_dimension` — the long edge), so a
/// box is collapsed to its longer edge before forwarding.
pub(super) const MIN_SCREENSHOT_LONG_EDGE: u64 = 320;
pub(super) const MAX_SCREENSHOT_LONG_EDGE: u64 = 3840;
/// Default downscale of an internal re-read screenshot (1280x720 class):
/// a landscape window then yields a <=1280x720 frame while every token,
/// `snapshot_id` and `capture_id` (zoom's input) stays intact.
pub(super) const SCREENSHOT_WIDTH: u64 = 1280;
pub(super) const SCREENSHOT_HEIGHT: u64 = 720;

/// Collapse a KumoBot `max_width`/`max_height` box to the driver's single
/// long-edge bound; `None` when the caller asked for neither.
pub(super) fn screenshot_long_edge(width: Option<u64>, height: Option<u64>) -> Option<u64> {
    if width.is_none() && height.is_none() {
        return None;
    }
    let edge = width.unwrap_or(0).max(height.unwrap_or(0));
    Some(edge.clamp(MIN_SCREENSHOT_LONG_EDGE, MAX_SCREENSHOT_LONG_EDGE))
}

/// Strip the KumoBot-only `max_width`/`max_height` keys off a forwarded
/// driver argument map and translate them into `max_image_dimension`. A
/// caller-supplied driver bound is never overridden (additive only).
pub(super) fn apply_screenshot_bounds(forwarded: &mut serde_json::Map<String, Value>) {
    let width = forwarded.remove("max_width").and_then(|v| v.as_u64());
    let height = forwarded.remove("max_height").and_then(|v| v.as_u64());
    let Some(edge) = screenshot_long_edge(width, height) else {
        return;
    };
    if forwarded.contains_key("max_image_dimension") {
        return;
    }
    forwarded.insert("max_image_dimension".to_string(), json!(edge));
}

/// Add the default re-read downscale box (1280x720 class) to an internal
/// read's arguments, unless the caller already chose a bound. Internal
/// reads are exactly where a full-size frame is wasted work: the image is
/// only a visual fallback for the model.
pub(super) fn insert_default_screenshot_bounds(args: &mut serde_json::Map<String, Value>) {
    if args.contains_key("max_width")
        || args.contains_key("max_height")
        || args.contains_key("max_image_dimension")
    {
        return;
    }
    args.insert("max_width".to_string(), json!(SCREENSHOT_WIDTH));
    args.insert("max_height".to_string(), json!(SCREENSHOT_HEIGHT));
}

/// Read-cost counters for one middleware dispatch ("turn": one model tool
/// call). `full_tree_reads` is the expensive unit — a `get_window_state`
/// driver walk — and `light_polls` the cheap one (a `list_windows`
/// enumeration with no tree walk). Both are cumulative on
/// [`ComputerMiddlewareState`]; [`ComputerMiddlewareState::last_read_cost`]
/// holds the per-dispatch delta so the optimization is measurable from a
/// test and from one `tracing::debug!` line.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ReadCostStats {
    pub full_tree_reads: u64,
    pub light_polls: u64,
}

impl ReadCostStats {
    pub fn total(&self) -> u64 {
        self.full_tree_reads + self.light_polls
    }

    fn delta(&self, before: Self) -> Self {
        Self {
            full_tree_reads: self.full_tree_reads.saturating_sub(before.full_tree_reads),
            light_polls: self.light_polls.saturating_sub(before.light_polls),
        }
    }
}

const SENSITIVE_NAME_PATTERNS: &[&str] = &[
    "password",
    "şifre",
    "parola",
    "pin",
    "cvv",
    "kart numarası",
    "card number",
    "security code",
];

/// Tools permitted inside a `batch_actions` step. Deliberately excludes
/// `run_script`, `run_steps`, `kill_app`, `launch_app`, and `batch_actions`.
pub(super) const BATCH_ALLOWED_TOOLS: &[&str] = &[
    "click",
    "double_click",
    "right_click",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "hotkey",
    "set_value",
    "move_cursor",
    "bring_to_front",
];

/// Single-call action tools that carry an optional `caption` (short step
///narration shown beside the agent cursor while the action runs). Derived
/// from the batch action set minus `move_cursor` (pure cursor motion, not
/// a step worth narrating) and `bring_to_front` — only calls that really
/// DO something publish a caption.
pub(super) const CAPTION_ACTION_TOOLS: &[&str] = &[
    "click",
    "double_click",
    "right_click",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "hotkey",
    "set_value",
];

/// Defensive cap on a published caption, in characters.
pub(super) const MAX_CAPTION_CHARS: usize = 200;

/// Trim a caller-supplied caption and cap it at [`MAX_CAPTION_CHARS`]
/// characters; whitespace-only input publishes nothing.
pub(super) fn caption_for_publish(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_CAPTION_CHARS).collect())
}

/// Remove the KumoBot-only `caption` key from `args` (the driver must
/// never see it) and return the publishable form, if any.
pub(super) fn take_caption(args: &mut Value) -> Option<String> {
    let raw = args.as_object_mut()?.remove("caption")?;
    raw.as_str().and_then(caption_for_publish)
}

/// Publish `caption` through the invoker when present.
pub(super) fn publish_caption(invoker: &dyn RawDriverInvoker, caption: Option<&str>) {
    if let Some(caption) = caption {
        invoker.note_caption(caption);
    }
}

/// Bridge trait implemented by both the external relay and `McpManager` so
/// middleware logic stays single-sourced.
#[async_trait]
pub trait RawDriverInvoker: Send {
    /// Forward one raw MCP `tools/call` to `cua-driver` and return its MCP
    /// `result` object (`{ content: [...], structuredContent?: {...}, isError?: bool }`).
    async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String>;

    /// Re-check whether the user currently holds control (takeover) before
    /// executing a mutating action or batch iteration. Returns `Some(refusal)`
    /// when execution must stop immediately.
    fn check_takeover(&self, tool_name: &str) -> Option<String>;

    /// Note the agent's step caption (short label shown beside the agent
    /// cursor while the action runs). An empty caption finishes the
    /// narration. Default: no-op — surfaces without a caption sink simply
    /// never narrate.
    fn note_caption(&self, _caption: &str) {}

    /// Send one call to the bot's `browser-` (Playwright clone) server for
    /// browser-priority routing.
    ///
    /// Default: **no channel**. The settle/semantic paths read that as
    /// "browser surface unavailable" and fall back to the desktop path with a
    /// note in the returned text, so a step is never silently dropped —
    /// the relay (`kumod computer-proxy`) has no bot config and therefore
    /// keeps every call on the desktop path.
    async fn invoke_browser(
        &mut self,
        server_id: &str,
        _tool_name: &str,
        _args: Value,
    ) -> Result<Value, String> {
        Err(format!(
            "browser surface '{server_id}' has no channel on this dispatch path"
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn from_value(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let x = obj.get("x")?.as_f64()?;
        let y = obj.get("y")?.as_f64()?;
        let w = obj.get("w").or_else(|| obj.get("width"))?.as_f64()?;
        let h = obj.get("h").or_else(|| obj.get("height"))?.as_f64()?;
        Some(Self { x, y, w, h })
    }

    pub fn to_json(self) -> Value {
        json!({ "x": self.x, "y": self.y, "w": self.w, "h": self.h })
    }

    pub(super) fn center(self) -> (f64, f64) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub(super) fn area(self) -> f64 {
        self.w.max(0.0) * self.h.max(0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffscreenReason {
    ZeroSize,
    ObscuredByChrome,
    BelowViewport,
    LeftOfViewport,
    RightOfViewport,
    OutsideWindow,
}

impl OffscreenReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::ObscuredByChrome => "element_obscured_by_chrome",
            Self::ZeroSize
            | Self::BelowViewport
            | Self::LeftOfViewport
            | Self::RightOfViewport
            | Self::OutsideWindow => "element_offscreen",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::ZeroSize => "zero_size",
            Self::ObscuredByChrome => "above_toolbar",
            Self::BelowViewport => "below",
            Self::LeftOfViewport => "left",
            Self::RightOfViewport => "right",
            Self::OutsideWindow => "outside_window",
        }
    }

    pub fn suggested_scroll(self) -> Option<&'static str> {
        match self {
            Self::ObscuredByChrome => Some("up"),
            Self::BelowViewport => Some("down"),
            Self::LeftOfViewport => Some("left"),
            Self::RightOfViewport => Some("right"),
            Self::ZeroSize | Self::OutsideWindow => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CachedElement {
    pub element_token: String,
    pub element_index: Option<u64>,
    pub role: String,
    pub label: Option<String>,
    pub frame: Option<Rect>,
    pub in_web_content: bool,
    pub is_password: Option<bool>,
    pub offscreen: Option<OffscreenReason>,
}

#[derive(Debug, Clone)]
pub struct CachedSnapshot {
    pub snapshot_id: String,
    pub pid: Option<u32>,
    pub window_id: Option<i64>,
    pub window_bounds: Option<Rect>,
    pub document_frame: Option<Rect>,
    pub doc_indices: HashSet<u64>,
    pub web_indices: HashSet<u64>,
    pub index_to_offscreen: HashMap<u64, OffscreenReason>,
    pub elements: HashMap<String, CachedElement>,
}

#[derive(Debug, Default)]
struct WindowRevisionMap {
    next_small: u64,
    raw_to_small: HashMap<u64, u64>,
    small_to_raw: HashMap<u64, u64>,
    latest_raw: Option<u64>,
    latest_small: Option<u64>,
}

impl WindowRevisionMap {
    fn record_raw(&mut self, raw: u64) -> u64 {
        if self.latest_raw == Some(raw) {
            if let Some(small) = self.latest_small {
                return small;
            }
        }
        if self.next_small == 0 {
            self.next_small = 1;
        }
        let small = self.next_small;
        self.next_small += 1;
        self.raw_to_small.insert(raw, small);
        self.small_to_raw.insert(small, raw);
        self.latest_raw = Some(raw);
        self.latest_small = Some(small);
        small
    }

    fn resolve_to_raw(&self, provided: u64) -> u64 {
        self.small_to_raw
            .get(&provided)
            .copied()
            .unwrap_or(provided)
    }
}

/// Per-server stateful middleware cache (revisions + recent snapshots).
#[derive(Debug, Default)]
pub struct ComputerMiddlewareState {
    revision_tables: HashMap<(u32, i64), WindowRevisionMap>,
    snapshots: VecDeque<CachedSnapshot>,
    desktop_snapshot: Option<CachedSnapshot>,
    /// Tokens whose last action was **Unverified**: the settle probe saw no
    /// tree change, so a repeat on the same token would be a blind repeat
    /// (UFO2 rule, `kumo_computer::semantic::unverified_repeat_denial`). A
    /// later verified action on that token, or a fresh read that yields a
    /// new token, clears the entry.
    unverified_tokens: HashSet<String>,
    /// Cumulative read-cost counters (see [`ReadCostStats`]).
    read_cost: ReadCostStats,
    /// Delta of the most recent [`execute_computer_tool`] dispatch.
    last_read_cost: ReadCostStats,
    #[cfg(test)]
    pub(super) disable_live_win_focus: bool,
}

impl ComputerMiddlewareState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one full `get_window_state` parity walk (the expensive unit).
    pub(super) fn note_full_tree_read(&mut self) {
        self.read_cost.full_tree_reads += 1;
    }

    /// Record one light poll (revision/title comparison, no tree walk).
    pub(super) fn note_light_poll(&mut self) {
        self.read_cost.light_polls += 1;
    }

    /// Record `count` light polls at once (the adaptive settle runs a whole
    /// probe loop before the caller regains `&mut self`).
    pub(super) fn note_light_polls(&mut self, count: u64) {
        if count > 0 {
            self.read_cost.light_polls = self.read_cost.light_polls.saturating_add(count);
        }
    }

    /// Mark a token whose last action left the tree revision unchanged.
    pub(super) fn mark_unverified_token(&mut self, token: &str) {
        let token = token.trim();
        if !token.is_empty() {
            self.unverified_tokens.insert(token.to_string());
        }
    }

    /// Clear the Unverified mark after a verified action on the same token.
    pub(super) fn clear_unverified_token(&mut self, token: &str) {
        self.unverified_tokens.remove(token.trim());
    }

    /// Whether this token's last action was Unverified (see the field doc).
    pub fn is_unverified_token(&self, token: &str) -> bool {
        self.unverified_tokens.contains(token.trim())
    }

    /// The Unverified token set, for the tool result's own report.
    pub fn unverified_tokens(&self) -> &HashSet<String> {
        &self.unverified_tokens
    }

    /// The freshest cached snapshot of either kind: the newest window read
    /// first, the desktop read when no window read exists.
    pub(super) fn freshest_snapshot(&self) -> Option<&CachedSnapshot> {
        self.snapshots
            .back()
            .or(self.desktop_snapshot.as_ref())
    }

    /// The window one semantic call is bound to: an explicit `window` object
    /// first, then the generic explicit-window resolution
    /// (`pid`/`window_id`/`target`/`element_token`), then the latest cached
    /// snapshot of a named pid.
    ///
    /// Shared by the semantic executors (step planning + the consolidated
    /// re-read) and by `McpManager`'s browser routing decision, so the window a
    /// step is planned for and the window whose class/title decides the route
    /// can never disagree.
    pub(crate) fn semantic_window(&self, args: &Value) -> Option<(u32, i64)> {
        if let Some(window) = args.get("window").and_then(Value::as_object) {
            let pid = window
                .get("pid")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let wid = window
                .get("window_id")
                .or_else(|| window.get("windowId"))
                .or_else(|| window.get("hwnd"))
                .and_then(Value::as_i64);
            if let (Some(pid), Some(wid)) = (pid, wid) {
                if pid > 0 && wid != 0 {
                    return Some((pid, wid));
                }
            }
        }
        if let Some(resolved) = self.resolve_explicit_window_for_args(args) {
            return Some(resolved);
        }
        let pid = args
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        self.latest_snapshot_for_window(pid, None)
            .and_then(|snapshot| Some((snapshot.pid?, snapshot.window_id?)))
    }

    /// Cumulative read cost since the state was created.
    pub fn read_cost(&self) -> ReadCostStats {
        self.read_cost
    }

    /// Point-in-time snapshot of the cumulative read cost.
    ///
    /// This is the outward-facing accessor the measurement path uses: the
    /// bench needs `full_tree_reads` / `light_polls` as numbers, not as a
    /// `tracing::debug!` line an operator has to scrape. It never mutates the
    /// counters, so reading a snapshot cannot influence a subsequent dispatch.
    pub fn read_cost_snapshot(&self) -> ReadCostStats {
        self.read_cost
    }

    /// Read cost of the most recent [`execute_computer_tool`] dispatch.
    pub fn last_read_cost(&self) -> ReadCostStats {
        self.last_read_cost
    }

    #[cfg(test)]
    pub(super) fn new_for_mock_tests() -> Self {
        Self {
            disable_live_win_focus: true,
            ..Self::default()
        }
    }

    pub(super) fn live_win_focus_enabled(&self) -> bool {
        #[cfg(test)]
        {
            !self.disable_live_win_focus
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    /// Map a raw `cua-driver` revision to a small monotonic counter (`1, 2, 3, ...`).
    pub fn record_raw_revision(&mut self, pid: u32, window_id: i64, raw: u64) -> u64 {
        self.revision_tables
            .entry((pid, window_id))
            .or_default()
            .record_raw(raw)
    }

    /// Translate a caller-supplied small counter (or raw fallback) to the driver's raw revision.
    pub fn resolve_to_raw_revision(&self, pid: u32, window_id: i64, provided: u64) -> u64 {
        self.revision_tables
            .get(&(pid, window_id))
            .map(|table| table.resolve_to_raw(provided))
            .unwrap_or(provided)
    }

    /// Smallest-counter revision of the latest recorded read for one
    /// window (the cache baseline `wait_for_change` compares against).
    pub(super) fn latest_small_revision(&self, pid: u32, window_id: i64) -> Option<u64> {
        self.revision_tables
            .get(&(pid, window_id))
            .and_then(|table| table.latest_small)
    }

    pub(super) fn lookup_small_for_raw(&self, raw: u64) -> Option<u64> {
        for table in self.revision_tables.values() {
            if let Some(small) = table.raw_to_small.get(&raw) {
                return Some(*small);
            }
        }
        None
    }

    /// Replace any known 10+-digit raw `ui_tree_revision` numbers in text with
    /// their small monotonic equivalents so LLM callers never see or echo 16-digit ints.
    pub fn rewrite_raw_revisions_in_text(&self, text: &str) -> String {
        if self.revision_tables.is_empty() || !text.bytes().any(|b| b.is_ascii_digit()) {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let slice = &text[start..i];
                if slice.len() >= 10 {
                    if let Ok(raw) = slice.parse::<u64>() {
                        if let Some(small) = self.lookup_small_for_raw(raw) {
                            out.push_str(&small.to_string());
                            continue;
                        }
                    }
                }
                out.push_str(slice);
            } else {
                let ch = text[i..].chars().next().expect("valid utf-8 boundary");
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        out
    }

    pub(super) fn push_snapshot(&mut self, snapshot: CachedSnapshot) {
        let (Some(pid), Some(wid)) = (snapshot.pid, snapshot.window_id) else {
            self.desktop_snapshot = Some(snapshot);
            return;
        };
        let key = (Some(pid), Some(wid));
        let same_window_count = self
            .snapshots
            .iter()
            .filter(|s| (s.pid, s.window_id) == key)
            .count();
        if same_window_count >= MAX_SNAPSHOTS_PER_WINDOW {
            if let Some(pos) = self
                .snapshots
                .iter()
                .position(|s| (s.pid, s.window_id) == key)
            {
                self.snapshots.remove(pos);
            }
        } else {
            let mut distinct: HashSet<(u32, i64)> = self
                .snapshots
                .iter()
                .filter_map(|s| Some((s.pid?, s.window_id?)))
                .collect();
            if !distinct.contains(&(pid, wid)) && distinct.len() >= MAX_SNAPSHOT_WINDOWS {
                if let Some(oldest_key) = self
                    .snapshots
                    .front()
                    .and_then(|s| Some((s.pid?, s.window_id?)))
                {
                    self.snapshots.retain(|s| {
                        (s.pid, s.window_id) != (Some(oldest_key.0), Some(oldest_key.1))
                    });
                    distinct.remove(&oldest_key);
                }
                while distinct.len() >= MAX_SNAPSHOT_WINDOWS {
                    let Some(front) = self.snapshots.pop_front() else {
                        break;
                    };
                    if let (Some(fp), Some(fw)) = (front.pid, front.window_id) {
                        if !self
                            .snapshots
                            .iter()
                            .any(|s| (s.pid, s.window_id) == (Some(fp), Some(fw)))
                        {
                            distinct.remove(&(fp, fw));
                        }
                    }
                }
            }
        }
        self.snapshots.push_back(snapshot);
    }

    pub fn element_for_token(&self, token: &str) -> Option<(&CachedSnapshot, &CachedElement)> {
        let snap_id = token.rsplit_once(':').map(|(id, _)| id);
        if let Some(snap_id) = snap_id {
            for snap in self.snapshots.iter().rev() {
                if snap.snapshot_id == snap_id {
                    if let Some(elem) = snap.elements.get(token) {
                        return Some((snap, elem));
                    }
                }
            }
            if let Some(snap) = self.desktop_snapshot.as_ref() {
                if snap.snapshot_id == snap_id {
                    if let Some(elem) = snap.elements.get(token) {
                        return Some((snap, elem));
                    }
                }
            }
        }
        for snap in self.snapshots.iter().rev() {
            if let Some(elem) = snap.elements.get(token) {
                return Some((snap, elem));
            }
        }
        if let Some(snap) = self.desktop_snapshot.as_ref() {
            if let Some(elem) = snap.elements.get(token) {
                return Some((snap, elem));
            }
        }
        None
    }

    fn snapshot_for_token(&self, token: &str) -> Option<&CachedSnapshot> {
        let snap_id = token.rsplit_once(':').map(|(id, _)| id);
        if let Some(snap_id) = snap_id {
            if let Some(snap) = self
                .snapshots
                .iter()
                .rev()
                .find(|s| s.snapshot_id == snap_id)
            {
                return Some(snap);
            }
            if let Some(snap) = self
                .desktop_snapshot
                .as_ref()
                .filter(|s| s.snapshot_id == snap_id)
            {
                return Some(snap);
            }
        }
        self.snapshots
            .iter()
            .rev()
            .find(|s| s.elements.contains_key(token))
            .or_else(|| {
                self.desktop_snapshot
                    .as_ref()
                    .filter(|s| s.elements.contains_key(token))
            })
    }

    pub(super) fn latest_snapshot_for_window(
        &self,
        pid: Option<u32>,
        window_id: Option<i64>,
    ) -> Option<&CachedSnapshot> {
        self.snapshots.iter().rev().find(|snap| {
            let pid_ok = pid.is_none_or(|p| snap.pid == Some(p));
            let win_ok = window_id.is_none_or(|w| snap.window_id == Some(w));
            pid_ok && win_ok && snap.pid.is_some() && snap.window_id.is_some()
        })
    }

    /// Resolve a window `(pid, window_id)` ONLY when `args` names a window
    /// explicitly (via `target`, `pid`/`window_id`, or `element_token`), never
    /// falling back to an unrelated prior window on desktop-scoped calls.
    pub(crate) fn resolve_explicit_window_for_args(&self, args: &Value) -> Option<(u32, i64)> {
        if let Some(target) = args.get("target").and_then(Value::as_object) {
            if target.get("kind").and_then(Value::as_str) == Some("window") {
                if let (Some(pid), Some(wid)) = (
                    target
                        .get("pid")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok()),
                    target.get("window_id").and_then(Value::as_i64),
                ) {
                    return Some((pid, wid));
                }
            } else if target.get("kind").and_then(Value::as_str) == Some("desktop") {
                return None;
            }
        }
        if args.get("scope").and_then(Value::as_str) == Some("desktop") {
            return None;
        }
        let pid = args
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let wid = args.get("window_id").and_then(Value::as_i64);
        if let (Some(pid), Some(wid)) = (pid, wid) {
            return Some((pid, wid));
        }
        if let Some(token) = args.get("element_token").and_then(Value::as_str) {
            if let Some(snap) = self.snapshot_for_token(token) {
                if let (Some(spid), Some(swid)) = (snap.pid, snap.window_id) {
                    return Some((spid, swid));
                }
                // Token belongs to desktop snapshot: do not hijack another window.
                return None;
            }
        }
        if pid.is_some() || wid.is_some() {
            if let Some(snap) = self.latest_snapshot_for_window(pid, wid) {
                if let (Some(spid), Some(swid)) = (snap.pid, snap.window_id) {
                    return Some((spid, swid));
                }
            }
        }
        None
    }
}

/// Parse `ui_tree_revision` from either an integer or a numeric string.
pub fn parse_revision_arg(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

/// Locale-safe sensitivity check mirroring `kumo-agent::computer_gate`.
/// Fail-closed: `None` (unknown) or `Some(true)` is treated as sensitive;
/// only an explicit `Some(false)` clears the password check.
pub fn is_sensitive_form_element(elem: &CachedElement) -> bool {
    if elem.is_password != Some(false) {
        return true;
    }
    if let Some(label) = elem.label.as_deref() {
        let lowered = label.to_lowercase();
        if SENSITIVE_NAME_PATTERNS
            .iter()
            .any(|pat| lowered.contains(pat))
        {
            return true;
        }
    }
    false
}

pub(super) fn tool_error_payload(message: String, structured: Option<Value>) -> Value {
    let mut out = json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true,
    });
    if let Some(sc) = structured {
        out["structuredContent"] = sc;
    }
    out
}

pub(super) fn result_text_joined(result: &Value) -> String {
    result
        .get("content")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

pub(crate) fn is_error_result(result: &Value) -> bool {
    result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn contains_error_code(result: &Value, needle: &str) -> bool {
    if !is_error_result(result) {
        return false;
    }
    if let Some(sc) = result.get("structuredContent") {
        for key in ["error_code", "error", "code", "reason"] {
            if sc
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|v| v.contains(needle))
            {
                return true;
            }
        }
    }
    result_text_joined(result).contains(needle)
}

pub(super) fn is_foreground_unavailable(result: &Value) -> bool {
    contains_error_code(result, "foreground_unavailable")
}

pub(super) fn is_background_unavailable(result: &Value) -> bool {
    contains_error_code(result, "background_unavailable")
}

pub(super) fn explicit_foreground_requested(args: &Value) -> bool {
    args.get("delivery_mode").and_then(Value::as_str) == Some("foreground")
        || args.get("foreground").and_then(Value::as_bool) == Some(true)
}

pub(super) fn rewrite_result_revisions(state: &ComputerMiddlewareState, result: &mut Value) {
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        for item in content {
            if let Some(text) = item.get("text").and_then(Value::as_str).map(str::to_string) {
                let rewritten = state.rewrite_raw_revisions_in_text(&text);
                if rewritten != text {
                    item["text"] = Value::String(rewritten);
                }
            }
        }
    }
    if let Some(sc) = result.get_mut("structuredContent") {
        if let Some(obj) = sc.as_object_mut() {
            for key in ["ui_tree_revision", "previous_revision", "current_revision"] {
                if let Some(raw) = obj.get(key).and_then(Value::as_u64) {
                    if let Some(small) = state.lookup_small_for_raw(raw) {
                        obj.insert(key.to_string(), json!(small));
                    }
                }
            }
            if let Some(msg) = obj
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                obj.insert(
                    "message".to_string(),
                    Value::String(state.rewrite_raw_revisions_in_text(&msg)),
                );
            }
        }
    }
}

pub(super) fn translate_outgoing_revision(state: &ComputerMiddlewareState, args: &mut Value) {
    let Some(obj) = args.as_object_mut() else {
        return;
    };
    let Some(rev_val) = obj.get("ui_tree_revision").cloned() else {
        return;
    };
    let Some(provided) = parse_revision_arg(&rev_val) else {
        return;
    };
    let obj_val = Value::Object(obj.clone());
    if let Some((pid, wid)) = state.resolve_explicit_window_for_args(&obj_val) {
        let raw = state.resolve_to_raw_revision(pid, wid, provided);
        obj.insert("ui_tree_revision".to_string(), json!(raw));
        return;
    }
    if state.revision_tables.len() == 1 {
        if let Some(((pid, wid), _)) = state.revision_tables.iter().next() {
            let raw = state.resolve_to_raw_revision(*pid, *wid, provided);
            obj.insert("ui_tree_revision".to_string(), json!(raw));
            return;
        }
    }
    // Never forward an unmapped small counter (1, 2, ...) when the target
    // window is unresolved; driver compares against 16-digit timestamps.
    if !state.revision_tables.is_empty() && provided < 1_000_000_000 {
        obj.remove("ui_tree_revision");
        return;
    }
    obj.insert("ui_tree_revision".to_string(), json!(provided));
}

fn desktop_menu_item_indices(result: &Value) -> HashSet<u64> {
    let mut indices = HashSet::new();
    let Some(sc) = result.get("structuredContent") else {
        return indices;
    };
    let elements = sc
        .get("elements")
        .or_else(|| sc.get("state").and_then(|state| state.get("elements")))
        .and_then(Value::as_array);
    let Some(elements) = elements else {
        return indices;
    };
    for elem in elements {
        let role = elem.get("role").and_then(Value::as_str).unwrap_or("");
        let normalized: String = role
            .trim()
            .trim_matches('"')
            .to_ascii_lowercase()
            .chars()
            .filter(|c| *c != '_' && *c != '-')
            .collect();
        if normalized == "menuitem" {
            if let Some(idx) = elem.get("element_index").and_then(Value::as_u64) {
                indices.insert(idx);
            }
        }
    }
    indices
}

/// Lane A text-only transforms for `get_desktop_state`: surface the
/// driver `capture_id` next to `snapshot_id` and drop the fake `expand`
/// action from menu-item lines. Structured content stays untouched, and
/// no window revision remap / `content_only` projection is applied —
/// desktop reads have no window `ui_tree_revision` contract, so recording
/// one would pollute the per-window small-counter tables.
fn apply_desktop_text_transforms(result: &mut Value) {
    // Shared reader (same validation as `get_window_state`): invalid
    // ids are never injected into the header; structured untouched.
    let capture_id = capture_id_from_result(result);
    let menu_indices = desktop_menu_item_indices(result);
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        for item in content {
            if let Some(text) = item.get("text").and_then(Value::as_str).map(str::to_string) {
                let text = match capture_id.as_deref() {
                    Some(cid) => inject_capture_id_into_header(&text, cid),
                    None => text,
                };
                let text = filter_fake_expand_actions(&text, &menu_indices);
                if text != item["text"].as_str().unwrap_or_default() {
                    item["text"] = Value::String(text);
                }
            }
        }
    }
}

/// One readable desktop read: direct forward (no revision remap/recording,
/// no projection), Lane A text transforms plus the desktop element cache so
/// the safety guards (`is_sensitive_form_element`, offscreen checks) keep
/// working. Shared by the `get_desktop_state` dispatch arm and
/// `computer_act`'s consolidated re-read on desktop-scoped steps.
pub(super) async fn read_desktop_state(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
) -> Result<Value, String> {
    let mut result = invoker.invoke_raw("get_desktop_state", args).await?;
    cache_desktop_snapshot(state, &result);
    apply_desktop_text_transforms(&mut result);
    Ok(result)
}

/// Prepend `note` to the result's first text block (creating one when the
/// driver returned none).
pub(super) fn prepend_text_note(result: &mut Value, note: &str) {
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        if let Some(first_text) = content
            .iter_mut()
            .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
        {
            let cur = first_text
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            first_text["text"] = Value::String(format!("{note}\n{cur}"));
            return;
        }
        content.push(json!({ "type": "text", "text": note }));
    }
}

/// One-line remedy appended to a `parse_visual_regions` failure whose
/// text names the missing perception extension, so the caller learns the
/// fallback in the same response instead of a wasted retry round.
const PERCEPTION_HINT: &str = "[perception] cua-perception extension is not installed (upstream signed catalog pending release); use zoom or get_window_state instead.";

/// Whether `result` is the missing-perception-extension failure class:
/// an error result whose joined text mentions `perception` together with
/// `not installed` or `unavailable` (case-insensitive).
fn perception_hint_needed(result: &Value) -> bool {
    if !is_error_result(result) {
        return false;
    }
    let text = result_text_joined(result).to_ascii_lowercase();
    text.contains("perception") && (text.contains("not installed") || text.contains("unavailable"))
}

/// Append [`PERCEPTION_HINT`] to the first text block of a
/// `parse_visual_regions` result when it matches
/// [`perception_hint_needed`]; idempotent and a no-op otherwise.
fn append_perception_hint(result: &mut Value) {
    if !perception_hint_needed(result) {
        return;
    }
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        if let Some(first_text) = content
            .iter_mut()
            .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
        {
            let cur = first_text
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if cur.contains("[perception]") {
                return;
            }
            first_text["text"] = Value::String(format!("{cur}\n{PERCEPTION_HINT}"));
            return;
        }
        content.push(json!({ "type": "text", "text": PERCEPTION_HINT }));
    }
}

/// Driver tool whose payload travels in `structuredContent.text` while the
/// text layer only carries the driver sentence.
const CLIPBOARD_READ_TOOL: &str = "clipboard_read";

/// Cap on the clipboard excerpt appended to the text layer, in characters.
/// A clipboard can hold megabytes; the text layer stays a readable digest
/// and the untouched `structuredContent.text` remains the full payload.
const MAX_CLIPBOARD_TEXT_CHARS: usize = 4000;

/// Whether a `clipboard_read` caller asked for the clipboard text itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClipboardTextAsk {
    /// The forwarded tool is not `clipboard_read` (write/sibling untouched).
    NotAClipboardRead,
    /// `include_text` was passed with this value.
    Explicit(bool),
    /// `include_text` was omitted: resolve against the driver's own wording
    /// ("text requested" in the result text), i.e. the documented default
    /// the driver already applied.
    Unspecified,
}

/// Read the clipboard-text request off the *caller's* arguments (before
/// forwarding), so the text layer decision never depends on driver prose
/// when the caller was explicit.
pub(super) fn clipboard_text_ask(tool_name: &str, args: &Value) -> ClipboardTextAsk {
    if !tool_name.eq_ignore_ascii_case(CLIPBOARD_READ_TOOL) {
        return ClipboardTextAsk::NotAClipboardRead;
    }
    match args.get("include_text").and_then(Value::as_bool) {
        Some(value) => ClipboardTextAsk::Explicit(value),
        None => ClipboardTextAsk::Unspecified,
    }
}

/// Surface the clipboard payload in the text layer of a `clipboard_read`
/// result.
///
/// The driver answers `clipboard_read` with a status sentence in
/// `content[].text` (`Clipboard read succeeded (N available type(s); text
/// requested)`) and puts the actual string in `structuredContent.text`.
/// Models read the text layer first, so without this transform the content
/// costs an extra turn. The excerpt is bounded by
/// [`MAX_CLIPBOARD_TEXT_CHARS`], truncation is stated, binary/image-only
/// reads (no `text` key) are left byte-identical, and an already embedded
/// payload is never appended twice. `structuredContent` is never modified,
/// and the payload is never logged.
pub(super) fn augment_clipboard_text_layer(result: &mut Value, ask: ClipboardTextAsk) {
    if is_error_result(result) {
        return;
    }
    match ask {
        ClipboardTextAsk::NotAClipboardRead | ClipboardTextAsk::Explicit(false) => return,
        ClipboardTextAsk::Explicit(true) | ClipboardTextAsk::Unspecified => {}
    }
    // Only the driver-proven payload key: `structuredContent.text`. Sibling
    // shapes (`content`, `data.text`, `items[].text`) have no fixture
    // evidence, so nothing is guessed.
    let Some(payload) = result
        .get("structuredContent")
        .and_then(|sc| sc.get("text"))
        .and_then(Value::as_str)
    else {
        return;
    };
    if payload.is_empty() {
        return;
    }
    let existing = result_text_joined(result);
    if ask == ClipboardTextAsk::Unspecified
        && !existing.to_ascii_lowercase().contains("text requested")
    {
        // The caller said nothing and the driver did not claim to return
        // text: keep the driver message as the only text.
        return;
    }
    let total_chars = payload.chars().count();
    let excerpt: String = payload.chars().take(MAX_CLIPBOARD_TEXT_CHARS).collect();
    if existing.contains(&excerpt) {
        // Idempotent: the driver (or an earlier pass) already embedded it.
        return;
    }
    let mut block = format!("\n\n--- clipboard text ({total_chars} chars) ---\n{excerpt}");
    if total_chars > MAX_CLIPBOARD_TEXT_CHARS {
        block.push_str(&format!(
            "\n…[truncated: {} chars]",
            total_chars - MAX_CLIPBOARD_TEXT_CHARS
        ));
    }
    let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    if let Some(first_text) = content
        .iter_mut()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
    {
        let current = first_text
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let joined = if current.is_empty() {
            block.trim_start_matches('\n').to_string()
        } else {
            format!("{current}{block}")
        };
        first_text["text"] = Value::String(joined);
        return;
    }
    content.push(json!({
        "type": "text",
        "text": block.trim_start_matches('\n'),
    }));
}

/// Click-family path with optional `auto_scroll`: when the cached target
/// is offscreen/obscured, run `scroll_into_view` first and forward the
/// click with the rematched token + fresh revision; when the rematch
/// fails the click is NOT executed and the scroll result (with the fresh
/// tree text) is returned instead. Without `auto_scroll` (or without an
/// offscreen cached target) the historical path runs verbatim — the
/// KumoBot-only param is always stripped before forwarding.
async fn execute_click_with_auto_scroll(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    tool_name: &str,
    mut args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    let auto_scroll = args
        .get("auto_scroll")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(obj) = args.as_object_mut() {
        obj.remove("auto_scroll");
    }
    // KumoBot-only step caption: stripped here so the driver never sees
    // it; published only at the actual invoke points below (after the
    // offscreen/takeover guards pass).
    let caption = take_caption(&mut args);

    if auto_scroll {
        let token = args
            .get("element_token")
            .and_then(Value::as_str)
            .map(str::to_string);
        let offscreen = token.as_deref().and_then(|token| {
            state
                .element_for_token(token)
                .and_then(|(_, elem)| elem.offscreen)
        });
        if let (Some(token), Some(_reason)) = (token, offscreen) {
            let mut scroll_args = json!({ "element_token": token });
            if let Some(sess) = args.get("session").cloned() {
                scroll_args["session"] = sess;
            }
            let scroll_res =
                execute_scroll_into_view(state, invoker, scroll_args, strip_injected_elements)
                    .await?;
            let found = scroll_res
                .get("structuredContent")
                .and_then(|sc| sc.get("found"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let still_offscreen = scroll_res
                .get("structuredContent")
                .and_then(|sc| sc.get("still_offscreen"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let new_token = scroll_res
                .get("structuredContent")
                .and_then(|sc| sc.get("new_element_token"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let new_revision = scroll_res
                .get("structuredContent")
                .and_then(|sc| sc.get("ui_tree_revision"))
                .cloned();
            // Ambiguous rematch (duplicate role+label, no safe unique
            // candidate) must never click: `scroll_into_view` already
            // reports `found: false` there, and this guard keeps the
            // success branch closed even if that ever changes. The
            // failure branch below is the same honest return.
            let ambiguous = scroll_res
                .get("structuredContent")
                .and_then(|sc| sc.get("ambiguous"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if found && !still_offscreen && !ambiguous {
                if let Some(new_token) = new_token {
                    if let Some(obj) = args.as_object_mut() {
                        obj.insert("element_token".to_string(), json!(new_token));
                        if let Some(rev) = new_revision {
                            obj.insert("ui_tree_revision".to_string(), rev);
                        }
                    }
                    if let Some(refused) = check_click_offscreen(state, tool_name, &args) {
                        return Ok(refused);
                    }
                    // The scroll rounds above can take seconds; the
                    // user may have pressed Devral meanwhile. Re-check
                    // the holder immediately before the final click
                    // (same refusal pattern as the action paths).
                    if let Some(refusal) = invoker.check_takeover(tool_name) {
                        return Ok(tool_error_payload(refusal, None));
                    }
                    publish_caption(invoker, caption.as_deref());
                    let mut click_res =
                        invoke_with_foreground_recovery(state, invoker, tool_name, args).await?;
                    prepend_text_note(
                        &mut click_res,
                        "auto_scroll: scrolled the target into view, then clicked with the fresh element_token.",
                    );
                    return Ok(click_res);
                }
            }
            let mut out = scroll_res;
            prepend_text_note(
                &mut out,
                "auto_scroll: could not bring the target into view; click was NOT executed.",
            );
            if let Some(obj) = out
                .get_mut("structuredContent")
                .and_then(Value::as_object_mut)
            {
                obj.insert("auto_scroll_attempted".to_string(), json!(true));
                obj.insert("click_executed".to_string(), json!(false));
                obj.insert("ambiguous".to_string(), json!(ambiguous));
            }
            return Ok(out);
        }
    }

    if let Some(refused) = check_click_offscreen(state, tool_name, &args) {
        return Ok(refused);
    }
    publish_caption(invoker, caption.as_deref());
    invoke_with_foreground_recovery(state, invoker, tool_name, args).await
}

fn cache_desktop_snapshot(state: &mut ComputerMiddlewareState, result: &Value) {
    if is_error_result(result) {
        return;
    }
    let Some(sc) = result.get("structuredContent") else {
        return;
    };
    let snapshot_id = sc
        .get("snapshot_id")
        .or_else(|| sc.get("state").and_then(|s| s.get("snapshot_id")))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let elements_arr = sc
        .get("elements")
        .or_else(|| sc.get("state").and_then(|s| s.get("elements")))
        .and_then(Value::as_array);
    let mut elements = HashMap::new();
    if let Some(arr) = elements_arr {
        for elem in arr {
            let Some(token) = elem
                .get("element_token")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            let element_index = elem.get("element_index").and_then(Value::as_u64);
            let role = elem
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let label = elem
                .get("label")
                .or_else(|| elem.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let frame = elem.get("frame").and_then(Rect::from_value);
            let is_password = elem.get("is_password").and_then(Value::as_bool);
            elements.insert(
                token.clone(),
                CachedElement {
                    element_token: token,
                    element_index,
                    role,
                    label,
                    frame,
                    in_web_content: false,
                    is_password,
                    offscreen: None,
                },
            );
        }
    }
    if !snapshot_id.is_empty() || !elements.is_empty() {
        state.push_snapshot(CachedSnapshot {
            snapshot_id,
            pid: None,
            window_id: None,
            window_bounds: None,
            document_frame: None,
            doc_indices: HashSet::new(),
            web_indices: HashSet::new(),
            index_to_offscreen: HashMap::new(),
            elements,
        });
    }
}

/// Unified entry point for executing any `computer-` driver tool through the
/// KumoBot middleware, with no browser route (the desktop path is the only
/// delivery).
///
/// Every dispatch is measured: the read-cost delta (full tree walks vs
/// light polls) lands in [`ComputerMiddlewareState::last_read_cost`],
/// [`ComputerMiddlewareState::read_cost_snapshot`] holds the cumulative
/// totals, and one `tracing::debug!` line carries both, so a turn's read cost
/// is observable without changing any tool result.
pub async fn execute_computer_tool(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    tool_name: &str,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    execute_computer_tool_with_route(
        state,
        invoker,
        tool_name,
        args,
        strip_injected_elements,
        None,
    )
    .await
}

/// [`execute_computer_tool`] with a browser route: `computer_act` and
/// `computer_find` hand mappable steps to the bot's `browser-` server
/// (`SemanticRoute::Browser`) and keep every unmappable or failing step on the
/// desktop path (with a note in the returned text).
pub async fn execute_computer_tool_with_route(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    tool_name: &str,
    args: Value,
    strip_injected_elements: bool,
    route: Option<SemanticRoute>,
) -> Result<Value, String> {
    let before = state.read_cost();
    let outcome = dispatch_computer_tool(
        state,
        invoker,
        tool_name,
        args,
        strip_injected_elements,
        route.as_ref(),
    )
    .await;
    let last = state.read_cost().delta(before);
    state.last_read_cost = last;
    let cumulative = state.read_cost_snapshot();
    tracing::debug!(
        tool = tool_name,
        full_tree_reads = last.full_tree_reads,
        light_polls = last.light_polls,
        full_tree_reads_total = cumulative.full_tree_reads,
        light_polls_total = cumulative.light_polls,
        "computer read cost"
    );
    outcome
}

async fn dispatch_computer_tool(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    tool_name: &str,
    args: Value,
    strip_injected_elements: bool,
    route: Option<&SemanticRoute>,
) -> Result<Value, String> {
    match tool_name {
        "get_window_state" => {
            execute_get_window_state(state, invoker, args, strip_injected_elements).await
        }
        "get_desktop_state" => read_desktop_state(state, invoker, args).await,
        "launch_app" => execute_launch_app(state, invoker, args).await,
        "bring_to_front" => execute_bring_to_front(state, invoker, args).await,
        "scroll" => execute_scroll(state, invoker, args).await,
        "computer_act" => {
            execute_computer_act(state, invoker, args, strip_injected_elements, route).await
        }
        "computer_find" => {
            execute_computer_find(state, invoker, args, strip_injected_elements, route).await
        }
        "computer_check" => {
            execute_computer_check(state, invoker, args, strip_injected_elements).await
        }
        "computer_say" => Ok(execute_computer_say(invoker, &args)),
        "batch_actions" => {
            execute_batch_actions(state, invoker, args, strip_injected_elements).await
        }
        "wait_for_change" => {
            execute_wait_for_change(state, invoker, args, strip_injected_elements).await
        }
        "wait_for_window" => {
            execute_wait_for_window(state, invoker, args, strip_injected_elements).await
        }
        "list_windows" => {
            let mut result =
                invoke_with_foreground_recovery(state, invoker, tool_name, args).await?;
            filter_list_windows_result(&mut result);
            Ok(result)
        }
        "list_screens" => Ok(screens::execute_list_screens(&args)),
        "scroll_into_view" => {
            execute_scroll_into_view(state, invoker, args, strip_injected_elements).await
        }
        "parse_visual_regions" => {
            let mut result =
                invoke_with_foreground_recovery(state, invoker, tool_name, args).await?;
            append_perception_hint(&mut result);
            Ok(result)
        }
        "click" | "double_click" | "right_click" => {
            execute_click_with_auto_scroll(state, invoker, tool_name, args, strip_injected_elements)
                .await
        }
        "type_text" | "set_value" => {
            let mut args = args;
            let caption = take_caption(&mut args);
            if let Some(refused) = check_form_write_safety(state, tool_name, &args) {
                return Ok(refused);
            }
            publish_caption(invoker, caption.as_deref());
            invoke_with_foreground_recovery(state, invoker, tool_name, args).await
        }
        _ => {
            // `caption` is KumoBot-only: always stripped before forwarding
            // (the default arm may reach the driver with any tool name),
            // published only for the single action tools that carry it.
            let mut args = args;
            let caption = take_caption(&mut args);
            if CAPTION_ACTION_TOOLS.contains(&tool_name) {
                publish_caption(invoker, caption.as_deref());
            }
            // Resolved from the caller's args before forwarding; the
            // clipboard excerpt is attached after the driver answers
            // (post revision rewrite) so clipboard text is never
            // reinterpreted as a `ui_tree_revision` number.
            let clipboard_ask = clipboard_text_ask(tool_name, &args);
            let mut result =
                invoke_with_foreground_recovery(state, invoker, tool_name, args).await?;
            augment_clipboard_text_layer(&mut result, clipboard_ask);
            Ok(result)
        }
    }
}

#[cfg(test)]
mod overlay_filter_middleware_tests {
    use super::*;

    #[test]
    fn list_windows_filter_strips_overlay_and_own_pids_preserving_real_windows() {
        let mut payload = json!({
            "content": [{
                "type": "text",
                "text": "\
- Notepad — Notes (pid 1010)
  bounds: 0,0,800,600
- KumoComputerOverlay (pid 2020)
  bounds: 0,0,1920,1080
- Internal Overlay (pid 4040)
  bounds: 10,10,200,50
- Browser — Docs (pid 3030)
"
            }],
            "structuredContent": {
                "windows": [
                    { "title": "Notepad — Notes", "class_name": "Notepad", "pid": 1010, "window_id": 1 },
                    { "title": "Overlay", "class_name": "KumoComputerOverlay", "pid": 2020, "window_id": 2 },
                    { "title": "Internal Overlay", "class_name": "AppWindow", "pid": 4040, "window_id": 3 },
                    { "title": "Browser — Docs", "class_name": "Chrome_WidgetWin_1", "pid": 3030, "window_id": 4 }
                ]
            }
        });

        filter_list_windows_result_with_pids(&mut payload, &[4040]);

        let text = payload["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Notepad — Notes"));
        assert!(text.contains("Browser — Docs"));
        assert!(!text.contains("KumoComputerOverlay"));
        assert!(!text.contains("Internal Overlay"));

        let windows = payload["structuredContent"]["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0]["pid"], 1010);
        assert_eq!(windows[1]["pid"], 3030);
    }
}

#[cfg(test)]
mod password_fail_closed_tests {
    use super::*;

    fn elem_with_password(is_password: Option<bool>, label: Option<&str>) -> CachedElement {
        CachedElement {
            element_token: "s1:0".to_string(),
            element_index: Some(0),
            role: "Edit".to_string(),
            label: label.map(str::to_string),
            frame: None,
            in_web_content: false,
            is_password,
            offscreen: None,
        }
    }

    #[test]
    fn unknown_is_password_fails_closed_as_sensitive() {
        assert!(is_sensitive_form_element(&elem_with_password(
            None,
            Some("Search")
        )));
        assert!(is_sensitive_form_element(&elem_with_password(
            Some(true),
            Some("Search")
        )));
        assert!(!is_sensitive_form_element(&elem_with_password(
            Some(false),
            Some("Search")
        )));
        assert!(is_sensitive_form_element(&elem_with_password(
            Some(false),
            Some("Password")
        )));
    }
}

#[cfg(test)]
mod perception_hint_tests {
    use super::*;

    fn error_result(text: &str) -> Value {
        json!({
            "content": [{ "type": "text", "text": text }],
            "isError": true,
        })
    }

    #[test]
    fn hint_appended_for_not_installed_and_unavailable() {
        for failure in [
            "perception extension not installed",
            "Perception backend unavailable",
            "cua-perception: NOT INSTALLED on this host",
        ] {
            let mut result = error_result(failure);
            append_perception_hint(&mut result);
            let text = result["content"][0]["text"].as_str().unwrap();
            assert!(text.contains("[perception]"), "{failure}: {text}");
            assert!(
                text.contains("use zoom or get_window_state instead"),
                "{failure}: {text}"
            );
            // Idempotent: a second pass must not stack the hint.
            append_perception_hint(&mut result);
            let text = result["content"][0]["text"].as_str().unwrap();
            assert_eq!(text.matches("[perception]").count(), 1, "{text}");
        }
    }

    struct StubInvoker {
        response: Value,
    }

    #[async_trait]
    impl RawDriverInvoker for StubInvoker {
        async fn invoke_raw(&mut self, _tool_name: &str, _args: Value) -> Result<Value, String> {
            Ok(self.response.clone())
        }

        fn check_takeover(&self, _tool_name: &str) -> Option<String> {
            None
        }
    }

    #[tokio::test]
    async fn dispatch_appends_hint_only_for_parse_visual_regions() {
        let failure = error_result("perception extension not installed");
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = StubInvoker {
            response: failure.clone(),
        };
        let res = execute_computer_tool(
            &mut state,
            &mut invoker,
            "parse_visual_regions",
            json!({}),
            false,
        )
        .await
        .unwrap();
        assert!(
            res["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("[perception]"),
            "{res}"
        );

        // The same failure text on another tool passes through untouched.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = StubInvoker { response: failure };
        let res = execute_computer_tool(&mut state, &mut invoker, "zoom", json!({}), false)
            .await
            .unwrap();
        assert!(
            !res["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("[perception]"),
            "{res}"
        );
    }

    #[test]
    fn hint_not_appended_for_other_outcomes() {
        // Success, unrelated errors, and perception errors without the
        // missing-extension wording all pass through untouched.
        let success = json!({
            "content": [{ "type": "text", "text": "perception regions ok" }],
            "isError": false,
        });
        assert!(!perception_hint_needed(&success));
        for failure in [
            "background_unavailable: window refused",
            "perception parse failed on region 3",
            "extension not installed",
        ] {
            assert!(!perception_hint_needed(&error_result(failure)), "{failure}");
        }
    }
}

#[cfg(test)]
mod caption_tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Fake invoker recording every forwarded call and every published
    /// caption (the `MockDriver` pattern from `tests.rs`, local to this
    /// module so the single-call publish paths can be pinned).
    #[derive(Default)]
    struct CaptionCapture {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        captions: Arc<Mutex<Vec<String>>>,
    }

    impl CaptionCapture {
        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }

        fn captions(&self) -> Vec<String> {
            self.captions.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl RawDriverInvoker for CaptionCapture {
        async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
            self.calls
                .lock()
                .unwrap()
                .push((tool_name.to_string(), args));
            Ok(json!({
                "content": [{ "type": "text", "text": "ok" }],
                "isError": false
            }))
        }

        fn check_takeover(&self, _tool_name: &str) -> Option<String> {
            None
        }

        fn note_caption(&self, caption: &str) {
            self.captions.lock().unwrap().push(caption.to_string());
        }
    }

    #[tokio::test]
    async fn single_click_strips_caption_from_driver_args_and_publishes() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let res = execute_computer_tool(
            &mut state,
            &mut invoker,
            "click",
            json!({ "x": 10, "y": 20, "caption": "  Clicking Save  " }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(invoker.captions(), vec!["Clicking Save".to_string()]);
        let calls = invoker.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "click");
        assert!(
            calls[0].1.get("caption").is_none(),
            "the driver must never see `caption`: {}",
            calls[0].1
        );
        assert_eq!(calls[0].1["x"], 10);
    }

    #[tokio::test]
    async fn single_caption_is_truncated_to_200_chars() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let long = "a".repeat(250);
        let _ = execute_computer_tool(
            &mut state,
            &mut invoker,
            "press_key",
            json!({ "key": "Enter", "caption": long }),
            false,
        )
        .await
        .unwrap();
        let captions = invoker.captions();
        assert_eq!(captions.len(), 1);
        assert_eq!(captions[0].chars().count(), 200);
        assert!(invoker.calls()[0].1.get("caption").is_none());
    }

    #[tokio::test]
    async fn refused_single_call_publishes_no_caption() {
        // Coordinate-targeted `type_text` is refused by the form-safety
        // guard before any invoke: no publish, no driver call.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let res = execute_computer_tool(
            &mut state,
            &mut invoker,
            "type_text",
            json!({ "x": 1, "y": 2, "text": "hi", "caption": "Typing hello" }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true);
        assert_eq!(
            res["structuredContent"]["error_code"],
            "coordinate_write_refused"
        );
        assert!(
            invoker.captions().is_empty(),
            "a refused call never narrates"
        );
        assert!(invoker.calls().is_empty());
    }

    #[tokio::test]
    async fn whitespace_only_caption_publishes_nothing() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let _ = execute_computer_tool(
            &mut state,
            &mut invoker,
            "hotkey",
            json!({ "keys": ["ctrl", "s"], "caption": "   " }),
            false,
        )
        .await
        .unwrap();
        assert!(invoker.captions().is_empty());
        assert!(invoker.calls()[0].1.get("caption").is_none());
    }
}

#[cfg(test)]
mod read_cost_snapshot_tests {
    use super::*;

    #[test]
    fn snapshot_reports_the_cumulative_counters_without_mutating_them() {
        // The measurement path reads this; it must never influence a later
        // dispatch, so a read leaves the counters exactly as they were.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        state.note_full_tree_read();
        state.note_full_tree_read();
        state.note_light_poll();

        let snapshot = state.read_cost_snapshot();
        assert_eq!(snapshot.full_tree_reads, 2, "real counts, not zeros");
        assert_eq!(snapshot.light_polls, 1);
        assert_eq!(snapshot.total(), 3);
        // Reading twice yields the same numbers.
        assert_eq!(state.read_cost_snapshot(), snapshot);
    }
}
