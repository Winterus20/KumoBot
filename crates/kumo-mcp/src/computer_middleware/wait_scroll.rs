//! Synthetic `wait_for_change` (read) and `scroll_into_view` (mutation)
//! tools: internal `get_window_state` polls / driver `scroll` calls driven
//! through the same middleware paths as `batch_actions` `observe_after`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::actions::{collect_observe_images, execute_scroll};
use super::visibility::execute_get_window_state;
use super::{
    filter_list_windows_result, insert_default_screenshot_bounds, is_error_result,
    result_text_joined, tool_error_payload, CachedElement, CachedSnapshot, ComputerMiddlewareState,
    RawDriverInvoker, FULL_READ_POLL_MS_FLOOR, LIGHT_POLL_MS_DEFAULT, LIGHT_POLL_MS_FLOOR,
};

fn clamp_u64_arg(args: &Value, key: &str, default: u64, min: u64, max: u64) -> u64 {
    let raw = args.get(key).and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_i64().map(|n| if n < 0 { 0 } else { n as u64 }))
    });
    raw.map(|n| n.clamp(min, max)).unwrap_or(default)
}

fn structured_field<'a>(result: &'a Value, key: &str) -> Option<&'a Value> {
    let sc = result.get("structuredContent")?;
    sc.get(key)
        .or_else(|| sc.get("state").and_then(|s| s.get(key)))
}

fn revision_of(result: &Value) -> Option<u64> {
    structured_field(result, "ui_tree_revision").and_then(Value::as_u64)
}

fn non_empty_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn is_document_role(role: &str) -> bool {
    matches!(
        role.trim().to_ascii_lowercase().as_str(),
        "document" | "rootwebarea" | "webarea"
    )
}

fn document_element_field(result: &Value, keys: &[&str]) -> Option<String> {
    let elements = structured_field(result, "elements")?.as_array()?;
    for elem in elements {
        let role = elem.get("role").and_then(Value::as_str).unwrap_or("");
        if is_document_role(role) {
            for key in keys {
                if let Some(s) = non_empty_str(elem.get(key)) {
                    return Some(s);
                }
            }
        }
    }
    None
}

/// Window/page title candidate: explicit title-ish structured keys first,
/// then the web `Document` element's label (the fixture shape carries the
/// page title there). Absent is honest `None`, never invented.
fn window_title_of(result: &Value) -> Option<String> {
    for key in ["window_title", "title", "window_name"] {
        if let Some(s) = non_empty_str(structured_field(result, key)) {
            return Some(s);
        }
    }
    document_element_field(result, &["label", "name", "title"])
}

/// URL candidate: explicit url-ish keys, then the `Document` element value
/// (fixtures carry `value="https://…"` on RootWebArea).
fn window_url_of(result: &Value) -> Option<String> {
    for key in ["window_url", "url", "current_url", "page_url"] {
        if let Some(s) = non_empty_str(structured_field(result, key)) {
            return Some(s);
        }
    }
    document_element_field(result, &["value", "url"])
}

fn read_args(
    state: &ComputerMiddlewareState,
    args: &Value,
    pid: u32,
    window_id: i64,
    include_screenshot: bool,
) -> Value {
    let explicit_content_only = args.get("content_only").and_then(Value::as_bool);
    let prior_web = state
        .latest_snapshot_for_window(Some(pid), Some(window_id))
        .is_some_and(|snap| !snap.doc_indices.is_empty() || snap.document_frame.is_some());
    let content_only = explicit_content_only.unwrap_or(prior_web);
    let mut out = json!({
        "pid": pid,
        "window_id": window_id,
        "include_screenshot": include_screenshot,
    });
    if content_only {
        out["content_only"] = json!(true);
    }
    // `max_elements` is deliberately NOT forwarded from the caller: these
    // reads exist to rematch the scrolled-to element by role/index/label,
    // and a capped tree can drop exactly that row (a refusal would then be
    // a false negative). The cap belongs on the caller's own read, which is
    // where the model sees the output.
    if let Some(sess) = args.get("session").cloned() {
        out["session"] = sess;
    }
    // Internal re-read screenshots get the 1280x720-class downscale by
    // default: the frame is a fallback, and a full-size capture is pure
    // transfer/encode cost. A caller-chosen bound (including the driver's
    // own `max_image_dimension`) is copied through and always wins.
    if include_screenshot {
        if let Some(obj) = out.as_object_mut() {
            for key in ["max_width", "max_height", "max_image_dimension"] {
                if let Some(bound) = args.get(key).cloned() {
                    obj.insert(key.to_string(), bound);
                }
            }
            insert_default_screenshot_bounds(obj);
        }
    }
    out
}

async fn internal_read(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    orig_args: &Value,
    pid: u32,
    window_id: i64,
    include_screenshot: bool,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    // Holder gate before *every* internal read. These polls/observer
    // reads run for seconds; if the user takes control meanwhile, a
    // native read must not execute (its driver's fresh-read lock would
    // be cleared under the user's hands). The relay invoker passes
    // reads through (`get_window_state` is not a mutation there), so
    // relay behavior is unchanged. Callers already convert an
    // `isError` result into an immediate honest return, which stops
    // the wait/scroll loop with this refusal payload.
    if let Some(refusal) = invoker.check_takeover("get_window_state") {
        return Ok(tool_error_payload(
            refusal,
            Some(json!({
                "status": "refused",
                "error_code": "takeover",
                "tool": "get_window_state",
            })),
        ));
    }
    let args = read_args(state, orig_args, pid, window_id, include_screenshot);
    execute_get_window_state(state, invoker, args, strip_injected_elements).await
}

fn resolve_wait_target(state: &ComputerMiddlewareState, args: &Value) -> Option<(u32, i64)> {
    let pid_opt = args
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let wid_opt = args.get("window_id").and_then(Value::as_i64);
    if let (Some(pid), Some(wid)) = (pid_opt, wid_opt) {
        return Some((pid, wid));
    }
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
        }
    }
    state
        .latest_snapshot_for_window(pid_opt, wid_opt)
        .and_then(|snap| Some((snap.pid?, snap.window_id?)))
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Outcome of one light poll (`list_windows`, no tree walk).
///
/// `pub(super)` because the adaptive settle probe
/// (`computer_middleware::settle_probe`) is this same trick seen through
/// `ChangeProbe`: one enumeration per tick, revision/title comparison only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LightProbe {
    /// The window is still enumerated and neither the revision nor the
    /// title moved: nothing to confirm, poll again.
    Unchanged,
    /// A change signal fired (revision moved, title moved, or the target
    /// window vanished from the enumeration). The value is the new window
    /// tree revision when the enumeration carried a known one (`0` when the
    /// signal came from a title move or an unseen revision).
    Changed(u64),
    /// The enumeration carried no usable record for this window (driver
    /// without per-window entries, error, or a payload shape the probe
    /// does not recognise): this tick falls back to the full read.
    Unavailable,
}

/// Title baseline owned by the light poll itself.
///
/// `get_window_state` reports the tree `title`/`Document` label while
/// `list_windows` reports the OS window title — two sources that may
/// legitimately differ. The first probe therefore *calibrates* this
/// baseline instead of comparing it (a source mismatch would otherwise
/// fire a false signal on every tick), and only a title move after that
/// calibration is a signal. A move that lands between the baseline read
/// and the first probe is not lost: the closing verification read at
/// timeout compares against the tree baseline and reports `changed: true`.
#[derive(Debug, Default)]
pub(super) struct LightPollState {
    title: Option<String>,
    /// Title the enumeration reported on this tick, kept even when it
    /// differs from `title` (the comparison baseline). A signal that the
    /// following tree walk fails to confirm must not fire again on the
    /// next tick: `acknowledge_seen_title` rebases `title` onto the value
    /// this field holds.
    seen_title: Option<String>,
}

impl LightPollState {
    /// The confirmation walk contradicted the cheap signal: the tree
    /// baseline did not move, so the enumeration-side title move is not a
    /// tree change. Rebase the probe baseline onto the last seen title so
    /// the *same* OS-side move cannot re-fire — unrebased, a single
    /// title-only move costs one tree walk per tick for the rest of the
    /// wait (the exact churn the light poll exists to avoid).
    fn acknowledge_seen_title(&mut self) {
        if let Some(seen) = self.seen_title.clone() {
            self.title = Some(seen);
        }
    }
}

/// One revision-only probe: read `list_windows` and compare the target
/// window's `ui_tree_revision`/title with the wait baseline. No tree walk,
/// no screenshot. Returns the takeover refusal as `Err` (a hard stop, the
/// same payload shape `internal_read` produces).
///
/// Shared by `wait_for_change` and the adaptive settle probe
/// (`settle_probe::WindowChangeProbe`), so the cheap-poll trick exists once.
pub(super) async fn light_poll(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    pid: u32,
    window_id: i64,
    baseline_revision: Option<u64>,
    poll: &mut LightPollState,
) -> Result<LightProbe, Value> {
    if let Some(refusal) = invoker.check_takeover("list_windows") {
        return Err(tool_error_payload(
            refusal,
            Some(json!({
                "status": "refused",
                "error_code": "takeover",
                "tool": "list_windows",
            })),
        ));
    }
    let Ok(mut result) = invoker.invoke_raw("list_windows", json!({})).await else {
        return Ok(LightProbe::Unavailable);
    };
    filter_list_windows_result(&mut result);
    if is_error_result(&result) {
        return Ok(LightProbe::Unavailable);
    }
    let entry = windows_of(&result)
        .into_iter()
        .map(window_entry_of)
        .find(|entry| entry.window_id == Some(window_id) && entry.pid.is_none_or(|p| p == pid));
    let Some(entry) = entry else {
        // Either the window closed or the enumeration is shape we cannot
        // trust; one full read gives the honest answer.
        return Ok(LightProbe::Unavailable);
    };
    if let Some(raw) = entry.ui_tree_revision {
        // Compare in the small-counter unit `get_window_state` reports: an
        // unseen raw value means a full read recorded a newer tree than the
        // cache knows, i.e. the tree moved. A known raw that maps to the
        // baseline counter is "unchanged".
        match state.lookup_small_for_raw(raw) {
            Some(small) if baseline_revision.is_none_or(|base| base == small) => {}
            Some(small) => return Ok(LightProbe::Changed(small)),
            None => return Ok(LightProbe::Changed(0)),
        }
    }
    // Record what this tick saw before comparing: the caller rebases the
    // baseline onto this value when the confirmation walk contradicts the
    // title signal.
    poll.seen_title = entry.title.clone();
    match (poll.title.as_deref(), entry.title.as_deref()) {
        (Some(baseline), Some(current)) if baseline != current => Ok(LightProbe::Changed(0)),
        (None, Some(current)) => {
            poll.title = Some(current.to_string());
            Ok(LightProbe::Unchanged)
        }
        _ => Ok(LightProbe::Unchanged),
    }
}

/// Whether the wait baseline differs from one full read (revision move,
/// title move, or URL move) — the exact comparison the pre-probe loop used.
fn change_seen(
    baseline_revision: Option<u64>,
    baseline_title: Option<&str>,
    baseline_url: Option<&str>,
    latest: &Value,
) -> bool {
    let title_now = window_title_of(latest);
    let url_now = window_url_of(latest);
    matches!(
        (baseline_revision, revision_of(latest)),
        (Some(old), Some(new)) if old != new
    ) || baseline_title != title_now.as_deref()
        || baseline_url != url_now.as_deref()
}

/// Poll for a change on the target window: light `list_windows` revision/title
/// probes by default (no tree walk), one full `get_window_state` only when a
/// probe signals a move and one verification walk at timeout. Timeout is a
/// normal `changed: false` result.
pub(super) async fn execute_wait_for_change(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    let timeout_ms = clamp_u64_arg(&args, "timeout_ms", 5000, 0, 30000);
    // Light-poll floor (see `LIGHT_POLL_MS_FLOOR`): the default tick is a
    // `list_windows` revision/title comparison with **no tree walk**, so
    // 100ms is cheaper than the old 250ms full-walk tick. If the
    // enumeration turns out to be unusable the loop degrades to full reads
    // per tick and restores the old 250ms churn bound.
    let poll_ms = clamp_u64_arg(
        &args,
        "poll_ms",
        LIGHT_POLL_MS_DEFAULT,
        LIGHT_POLL_MS_FLOOR,
        2000,
    );
    let Some((pid, window_id)) = resolve_wait_target(state, &args) else {
        return Ok(tool_error_payload(
            "wait_for_change: no target window known; call get_window_state first or supply pid and window_id"
                .to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "no_target_window",
                "changed": false,
            })),
        ));
    };

    // Baseline from the cache when available, captured *before* the
    // first internal read: a change that lands between the caller's
    // last read and this wait must not be missed just because the
    // first poll already sees it as the starting point. Per field,
    // fall back to the first read (the cache stores no URL value, so
    // the URL baseline always comes from that first read).
    let cached_revision = state.latest_small_revision(pid, window_id);
    let cached_title = latest_snapshot_cloned(state, pid, window_id)
        .and_then(|snap| {
            snap.elements
                .values()
                .find(|elem| is_document_role(&elem.role))
                .and_then(|elem| elem.label.clone())
        })
        .and_then(|label| {
            let label = label.trim().to_string();
            if label.is_empty() {
                None
            } else {
                Some(label)
            }
        });

    let started = Instant::now();
    let mut latest = internal_read(
        state,
        invoker,
        &args,
        pid,
        window_id,
        false,
        strip_injected_elements,
    )
    .await?;
    if is_error_result(&latest) {
        return Ok(latest);
    }
    let baseline_revision = cached_revision.or_else(|| revision_of(&latest));
    let baseline_title = cached_title.or_else(|| window_title_of(&latest));
    let baseline_url = window_url_of(&latest);

    let immediate_changed = change_seen(
        baseline_revision,
        baseline_title.as_deref(),
        baseline_url.as_deref(),
        &latest,
    );

    // Light poll state: `latest_is_baseline` stays true until a full read
    // replaces the baseline result, `probes` counts the cheap ticks that
    // actually ran.
    let mut light_state = LightPollState::default();
    let mut latest_is_baseline = true;
    let mut probes = 0u64;
    let mut effective_poll_ms = poll_ms;

    if !immediate_changed {
        loop {
            let elapsed = elapsed_ms(started);
            if elapsed >= timeout_ms {
                break;
            }
            let wait = effective_poll_ms.min(timeout_ms - elapsed);
            tokio::time::sleep(Duration::from_millis(wait)).await;
            // One light poll per tick; a full read only once a signal
            // fires, so a no-change wait costs N enumerations instead of
            // N tree walks.
            let probe = match light_poll(
                state,
                invoker,
                pid,
                window_id,
                baseline_revision,
                &mut light_state,
            )
            .await
            {
                Ok(probe) => probe,
                Err(refusal) => return Ok(refusal),
            };
            state.note_light_poll();
            probes += 1;
            if probe == LightProbe::Unchanged {
                continue;
            }
            if probe == LightProbe::Unavailable {                // Each tick is a full read again: restore the 250ms
                // churn bound so a degraded driver is polled no harder
                // than before this optimization.
                effective_poll_ms = effective_poll_ms.max(FULL_READ_POLL_MS_FLOOR);
            }
            let res = internal_read(
                state,
                invoker,
                &args,
                pid,
                window_id,
                false,
                strip_injected_elements,
            )
            .await?;
            if is_error_result(&res) {
                return Ok(res);
            }
            latest = res;
            latest_is_baseline = false;
            if change_seen(
                baseline_revision,
                baseline_title.as_deref(),
                baseline_url.as_deref(),
                &latest,
            ) {
                break;
            }
            // The walk contradicts the cheap signal: the tree baseline did
            // not move. Rebase the probe's title baseline past the seen
            // enumeration value, otherwise the same title-only move fires
            // again on every following tick and each tick pays a full tree
            // walk — exactly one confirmation walk is the contract.
            light_state.acknowledge_seen_title();
        }
        // The light ticks never carried a tree, so exactly ONE verification
        // walk closes the wait: without it the result would have no
        // snapshot_id/elements and a `element_token` from it would be
        // unusable. (When a signal already forced that walk, this is a
        // no-op.) `timeout_ms: 0` runs no tick at all and returns the
        // baseline read unchanged, exactly as before.
        if latest_is_baseline && probes > 0 {
            let res = internal_read(
                state,
                invoker,
                &args,
                pid,
                window_id,
                false,
                strip_injected_elements,
            )
            .await?;
            if is_error_result(&res) {
                return Ok(res);
            }
            latest = res;
        }
    }

    let waited_ms = elapsed_ms(started);
    let changed = change_seen(
        baseline_revision,
        baseline_title.as_deref(),
        baseline_url.as_deref(),
        &latest,
    );
    let current_title = window_title_of(&latest);
    let current_url = window_url_of(&latest);

    let mut structured = json!({
        "changed": changed,
        "waited_ms": waited_ms,
        "timeout_ms": timeout_ms,
        "poll_ms": poll_ms,
        "pid": pid,
        "window_id": window_id,
    });
    if let Some(rev) = revision_of(&latest) {
        structured["ui_tree_revision"] = json!(rev);
    }
    if let Some(title) = current_title.as_deref() {
        structured["window_title"] = json!(title);
    }
    if let Some(url) = current_url.as_deref() {
        structured["window_url"] = json!(url);
    }
    // Gate fresh-read support: mirror the last read's stable identity
    // (and elements when the caller path kept them) so
    // `observation_from_payload` sees more than the minimal fields.
    if let Some(sid) = non_empty_str(structured_field(&latest, "snapshot_id")) {
        structured["snapshot_id"] = json!(sid);
    }
    if let Some(elements) = structured_field(&latest, "elements").cloned() {
        structured["elements"] = elements;
    }

    // The agent reads the text line first. Without a snapshot anchor there
    // the next `element_token` cannot be trusted (tokens are
    // `<snapshot_id>:<index>`), so the current read's identity travels with
    // the prose, not only inside `structuredContent`.
    let identity_note = match (
        structured.get("snapshot_id").and_then(Value::as_str),
        structured
            .get("elements")
            .and_then(Value::as_array)
            .map(Vec::len),
    ) {
        (Some(sid), Some(count)) => format!(", snapshot_id={sid}, elements={count}"),
        (Some(sid), None) => format!(", snapshot_id={sid}"),
        (None, _) => {
            ", no snapshot_id in this read — call get_window_state before using an element_token"
                .to_string()
        }
    };
    let text = format!(
        "wait_for_change: {} after {}ms (timeout {}ms, revision {:?}->{:?}{}{})",
        if changed {
            "changed"
        } else {
            "no change (timeout)"
        },
        waited_ms,
        timeout_ms,
        baseline_revision,
        revision_of(&latest),
        current_title
            .as_deref()
            .map(|t| format!(", title \"{t}\""))
            .unwrap_or_default(),
        identity_note,
    );
    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
        "isError": false,
    }))
}

/// One `list_windows` entry reduced to the fields `wait_for_window`
/// matches and reports. Key aliases mirror `find_window_in_list_windows`
/// in `actions.rs`; absent fields stay honest `None`.
struct WindowEntry {
    pid: Option<u32>,
    window_id: Option<i64>,
    title: Option<String>,
    class_name: Option<String>,
    /// Driver-reported tree revision on the window entry, when the driver
    /// publishes one. This is what makes the light poll a *revision-only*
    /// probe: an unseen or moved value means the tree changed without any
    /// walk having been taken.
    ui_tree_revision: Option<u64>,
}

fn window_id_value(value: Option<&Value>) -> Option<i64> {
    value.and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_u64().map(|n| n as i64))
            .filter(|&id| id != 0)
    })
}

fn window_entry_of(w: &Value) -> WindowEntry {
    let pick_str =
        |keys: &[&str]| -> Option<String> { keys.iter().find_map(|key| non_empty_str(w.get(key))) };
    WindowEntry {
        pid: w
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok()),
        window_id: window_id_value(
            w.get("window_id")
                .or_else(|| w.get("windowId"))
                .or_else(|| w.get("hwnd"))
                .or_else(|| w.get("hwmd")),
        ),
        title: pick_str(&["title", "window_title", "window_name"]),
        class_name: pick_str(&["class_name", "className", "window_class", "class"]),
        ui_tree_revision: w
            .get("ui_tree_revision")
            .or_else(|| w.get("revision"))
            .and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse::<u64>().ok())),
    }
}

fn windows_of(result: &Value) -> Vec<&Value> {
    let sc = result.get("structuredContent");
    let windows = sc
        .and_then(|s| {
            s.get("windows")
                .or_else(|| s.get("state").and_then(|state| state.get("windows")))
        })
        .or_else(|| result.get("windows"))
        .and_then(Value::as_array);
    windows.map(|arr| arr.iter().collect()).unwrap_or_default()
}

/// Window class + title of one window from a `list_windows` payload, using the
/// same alias set the light probe reads (`window_id`/`windowId`/`hwnd`/`hwmd`,
/// `title`/`window_title`, `class_name`/`className`/`window_class`, `class`).
///
/// Shared with `McpManager`'s browser routing decision, which needs both
/// before a step can be routed to the bot's `browser-` server; an entry the
/// payload does not carry returns `None` (never a guessed class).
pub(crate) fn window_class_and_title(
    result: &Value,
    pid: u32,
    window_id: i64,
) -> Option<(Option<String>, Option<String>)> {
    let entry = windows_of(result)
        .into_iter()
        .map(window_entry_of)
        .find(|entry| entry.window_id == Some(window_id) && entry.pid.is_none_or(|p| p == pid))?;
    Some((entry.class_name, entry.title))
}

/// Poll the light `list_windows` read until a window matches every
/// supplied filter (`pid` + `window_id` equality, `title_contains`
/// substring, `class_name` exact — all ANDed); timeout is a normal
/// `found: false` result. No baseline/cache: every match returns
/// immediately.
#[allow(dead_code)] // dispatch wiring lives in a sibling arm; removed there
pub(super) async fn execute_wait_for_window(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    // `list_windows` carries no snapshot/elements, so neither the
    // middleware state nor the strip flag affects the poll.
    let _ = (state, strip_injected_elements);
    let timeout_ms = clamp_u64_arg(&args, "timeout_ms", 5000, 0, 30000);
    // 250ms floor: every poll is a driver window enumeration. Unlike
    // `wait_for_change` this tool has no tree-walk alternative to offer,
    // so its floor stays where it was.
    let poll_ms = clamp_u64_arg(&args, "poll_ms", 500, 250, 2000);
    let pid_filter = args
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let window_id_filter = window_id_value(
        args.get("window_id")
            .or_else(|| args.get("windowId"))
            .or_else(|| args.get("hwnd")),
    );
    let title_contains = args
        .get("title_contains")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let class_filter = args
        .get("class_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let matches_filters = |entry: &WindowEntry| -> bool {
        if let Some(pid) = pid_filter {
            if entry.pid != Some(pid) {
                return false;
            }
        }
        if let Some(window_id) = window_id_filter {
            if entry.window_id != Some(window_id) {
                return false;
            }
        }
        if let Some(needle) = title_contains.as_deref() {
            match entry.title.as_deref() {
                Some(title) if title.to_ascii_lowercase().contains(needle) => {}
                _ => return false,
            }
        }
        if let Some(class_name) = class_filter.as_deref() {
            match entry.class_name.as_deref() {
                Some(found) if found.trim() == class_name => {}
                _ => return false,
            }
        }
        true
    };

    let started = Instant::now();
    let mut found: Vec<WindowEntry>;
    loop {
        // Holder gate before *every* poll, same pattern as
        // `internal_read`: a native read must not execute while the
        // user holds control.
        if let Some(refusal) = invoker.check_takeover("list_windows") {
            return Ok(tool_error_payload(
                refusal,
                Some(json!({
                    "status": "refused",
                    "error_code": "takeover",
                    "tool": "list_windows",
                    "found": false,
                    "matches": [],
                })),
            ));
        }
        let mut res = invoker.invoke_raw("list_windows", json!({})).await?;
        filter_list_windows_result(&mut res);
        if is_error_result(&res) {
            return Ok(res);
        }
        found = windows_of(&res)
            .into_iter()
            .map(window_entry_of)
            .filter(|entry| matches_filters(entry))
            .collect();
        if !found.is_empty() {
            break;
        }
        let elapsed = elapsed_ms(started);
        if elapsed >= timeout_ms {
            break;
        }
        let wait = poll_ms.min(timeout_ms - elapsed);
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }

    let waited_ms = elapsed_ms(started);
    let matches: Vec<Value> = found
        .iter()
        .map(|entry| {
            json!({
                "pid": entry.pid,
                "window_id": entry.window_id,
                "title": entry.title,
                "class_name": entry.class_name,
            })
        })
        .collect();
    let first = found.first();
    let structured = json!({
        "found": !found.is_empty(),
        "pid": first.and_then(|e| e.pid).or(pid_filter),
        "window_id": first.and_then(|e| e.window_id).or(window_id_filter),
        "title": first.and_then(|e| e.title.clone()),
        "class_name": first.and_then(|e| e.class_name.clone()),
        "matches": matches,
        "waited_ms": waited_ms,
        "timeout_ms": timeout_ms,
        "poll_ms": poll_ms,
    });
    let text = if let Some(entry) = first {
        format!(
            "wait_for_window: found pid={:?} window_id={:?} title \"{}\" class_name \"{}\" after {}ms (timeout {}ms, matches={})",
            entry.pid,
            entry.window_id,
            entry.title.as_deref().unwrap_or_default(),
            entry.class_name.as_deref().unwrap_or_default(),
            waited_ms,
            timeout_ms,
            found.len(),
        )
    } else {
        format!(
            "wait_for_window: not found after {}ms (timeout {}ms, matches=0)",
            waited_ms, timeout_ms,
        )
    };
    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
        "isError": false,
    }))
}

fn normalize_element_role(role: &str) -> String {
    role.trim()
        .trim_matches('"')
        .to_ascii_lowercase()
        .replace(['_', '-'], "")
}

/// Outcome of matching a re-read element back to the cached original.
/// `Ambiguous` is a deliberate refusal to guess: more than one fresh
/// candidate is indistinguishable from the original (e.g. two "Delete"
/// buttons), and picking the visible/nearest one could click the
/// wrong element. Callers must surface it honestly and not act.
enum ElementMatch<'a> {
    Matched(&'a CachedElement),
    NotFound,
    Ambiguous,
}

fn labels_match(candidate: Option<&str>, wanted: &str) -> bool {
    candidate.is_some_and(|label| {
        let label = label.trim();
        label == wanted || label.eq_ignore_ascii_case(wanted)
    })
}

/// Match a re-read element back to the cached original, refusing to
/// guess under ambiguity:
/// 1. exact `element_token`;
/// 2. same `element_index` + role (+ label when the original has one)
///    — a match only when exactly one candidate qualifies;
/// 3. role-filtered candidates (same label too when the original has
///    one; label-less originals match on role alone) — a match only
///    when exactly one candidate qualifies, `Ambiguous` when several
///    do. The exact-token path above is what keeps the already-visible
///    case working for label-less elements.
fn find_matching_element<'a>(snap: &'a CachedSnapshot, orig: &CachedElement) -> ElementMatch<'a> {
    if let Some(exact) = snap.elements.get(&orig.element_token) {
        return ElementMatch::Matched(exact);
    }
    let orig_role = normalize_element_role(&orig.role);
    let orig_label = orig.label.as_deref().map(str::trim);
    let role_matches = |c: &CachedElement| normalize_element_role(&c.role) == orig_role;
    let label_matches = |c: &CachedElement| match orig_label {
        Some(wanted) => labels_match(c.label.as_deref(), wanted),
        None => true,
    };

    if let Some(orig_index) = orig.element_index {
        let by_index: Vec<&CachedElement> = snap
            .elements
            .values()
            .filter(|c| c.element_index == Some(orig_index) && role_matches(c) && label_matches(c))
            .collect();
        match by_index.len() {
            1 => return ElementMatch::Matched(by_index[0]),
            0 => {}
            _ => return ElementMatch::Ambiguous,
        }
    }

    let candidates: Vec<&CachedElement> = snap
        .elements
        .values()
        .filter(|c| role_matches(c) && label_matches(c))
        .collect();
    match candidates.len() {
        1 => ElementMatch::Matched(candidates[0]),
        0 => ElementMatch::NotFound,
        _ => ElementMatch::Ambiguous,
    }
}

/// `(matched element, ambiguous)` for a fresh snapshot, if any.
fn matched_cloned(
    snap: Option<&CachedSnapshot>,
    orig: &CachedElement,
) -> (Option<CachedElement>, bool) {
    match snap.map(|s| find_matching_element(s, orig)) {
        Some(ElementMatch::Matched(m)) => (Some(m.clone()), false),
        Some(ElementMatch::Ambiguous) => (None, true),
        _ => (None, false),
    }
}

fn latest_snapshot_cloned(
    state: &ComputerMiddlewareState,
    pid: u32,
    window_id: i64,
) -> Option<CachedSnapshot> {
    state
        .latest_snapshot_for_window(Some(pid), Some(window_id))
        .cloned()
}

/// The single screenshot block (if any) to ride along with a
/// `scroll_into_view` result: reuses the `batch_actions`
/// `observe_after` collector (at most one image block within the
/// base64 size cap) so the result payload stays bounded.
fn final_screenshot_images(result: &Value, want_screenshot: bool) -> Vec<Value> {
    if !want_screenshot {
        return Vec::new();
    }
    result
        .get("content")
        .and_then(Value::as_array)
        .map(|content| collect_observe_images(content))
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn scroll_structured(
    found: bool,
    new_element_token: Option<&str>,
    scrolled: usize,
    still_offscreen: bool,
    already_visible: bool,
    direction: Option<&str>,
    pid: u32,
    window_id: i64,
    latest: Option<&Value>,
    ambiguous: bool,
    has_screenshot: bool,
) -> Value {
    let mut structured = json!({
        "found": found,
        "ambiguous": ambiguous,
        "new_element_token": new_element_token,
        "scrolled": scrolled,
        "still_offscreen": still_offscreen,
        "already_visible": already_visible,
        "direction": direction,
        "pid": pid,
        "window_id": window_id,
        "has_screenshot": has_screenshot,
    });
    if let Some(rev) = latest.and_then(revision_of) {
        structured["ui_tree_revision"] = json!(rev);
    }
    if let Some(sid) = latest.and_then(|r| non_empty_str(structured_field(r, "snapshot_id"))) {
        structured["snapshot_id"] = json!(sid);
    }
    structured
}

/// Scroll an offscreen cached element into view, then re-read once per
/// round (at most 3 rounds, `max_scrolls` never exceeded). Each round is
/// one driver `scroll` call (with `repeat` = that round's chunk) at the
/// window center; no intermediate reads inside a chunk.
pub(super) async fn execute_scroll_into_view(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    let Some(token) = args.get("element_token").and_then(Value::as_str) else {
        return Ok(tool_error_payload(
            "scroll_into_view requires a string `element_token`".to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "missing_element_token",
                "found": false,
                "has_screenshot": false,
                "scrolled": 0,
                "still_offscreen": false,
            })),
        ));
    };
    let token = token.to_string();
    let max_scrolls = clamp_u64_arg(&args, "max_scrolls", 6, 1, 20) as usize;
    // Final-read screenshot: absent flag defaults to requesting one on
    // the final read only (loop reads stay screenshot-free);
    // `include_screenshot: false` in args disables it entirely.
    let want_screenshot = args
        .get("include_screenshot")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let Some((snap, elem)) = state
        .element_for_token(&token)
        .map(|(snap, elem)| (snap.clone(), elem.clone()))
    else {
        return Ok(tool_error_payload(
            format!(
                "element_token '{token}' yok: token son okumada yok; önce get_window_state çağır (token eski bir revision'dan olabilir)"
            ),
            Some(json!({
                "status": "refused",
                "error_code": "element_token_not_found",
                "element_token": token,
                "found": false,
                "has_screenshot": false,
                "new_element_token": null,
                "scrolled": 0,
                "still_offscreen": false,
            })),
        ));
    };
    let (Some(pid), Some(window_id)) = (snap.pid, snap.window_id) else {
        return Ok(tool_error_payload(
            format!(
                "element_token '{token}' pencere kimliği olmayan bir okumadan geldi; önce get_window_state çağır"
            ),
            Some(json!({
                "status": "refused",
                "error_code": "element_window_unknown",
                "element_token": token,
                "found": false,
                "has_screenshot": false,
                "new_element_token": null,
                "scrolled": 0,
                "still_offscreen": false,
            })),
        ));
    };

    if elem.offscreen.is_none() {
        // Already visible: no scroll at all, one fresh read for the tree
        // text and the current token. This read is the final read, so
        // it carries the screenshot request (`want_screenshot`).
        let read = internal_read(
            state,
            invoker,
            &args,
            pid,
            window_id,
            want_screenshot,
            strip_injected_elements,
        )
        .await?;
        if is_error_result(&read) {
            return Ok(read);
        }
        let after = latest_snapshot_cloned(state, pid, window_id);
        let (matched, ambiguous) = matched_cloned(after.as_ref(), &elem);
        let images = final_screenshot_images(&read, want_screenshot);
        let structured = scroll_structured(
            matched.is_some(),
            matched.as_ref().map(|m| m.element_token.as_str()),
            0,
            matched.as_ref().is_some_and(|m| m.offscreen.is_some()),
            true,
            None,
            pid,
            window_id,
            Some(&read),
            ambiguous,
            !images.is_empty(),
        );
        let text = format!(
            "scroll_into_view: already_visible (element_token={}{})\n\n{}",
            matched
                .as_ref()
                .map(|m| m.element_token.as_str())
                .unwrap_or(token.as_str()),
            if ambiguous {
                ", ambiguous: birden çok aynı etiketli eleman var, hangisi olduğu belirsiz — get_window_state ile yeniden oku"
            } else if matched.is_some() {
                ""
            } else {
                ", no match in fresh read"
            },
            result_text_joined(&read),
        );
        let mut content = vec![json!({ "type": "text", "text": text })];
        content.extend(images);
        return Ok(json!({
            "content": content,
            "structuredContent": structured,
            "isError": false,
        }));
    }

    let reason = elem.offscreen.expect("offscreen checked above");
    let Some(mut direction) = reason.suggested_scroll().map(str::to_string) else {
        // Zero-size / outside-window: scrolling cannot fix this honestly.
        // This read is the final read, so it carries the screenshot
        // request (`want_screenshot`), same rule as already-visible.
        let read = internal_read(
            state,
            invoker,
            &args,
            pid,
            window_id,
            want_screenshot,
            strip_injected_elements,
        )
        .await?;
        if is_error_result(&read) {
            return Ok(read);
        }
        let after = latest_snapshot_cloned(state, pid, window_id);
        let (matched, ambiguous) = matched_cloned(after.as_ref(), &elem);
        let images = final_screenshot_images(&read, want_screenshot);
        let structured = scroll_structured(
            matched.is_some(),
            matched.as_ref().map(|m| m.element_token.as_str()),
            0,
            matched.as_ref().is_some_and(|m| m.offscreen.is_some()),
            false,
            None,
            pid,
            window_id,
            Some(&read),
            ambiguous,
            !images.is_empty(),
        );
        let text = format!(
            "scroll_into_view: cannot scroll into view ({}); re-read and pick another target{}\n\n{}",
            reason.tag(),
            if ambiguous {
                " (ambiguous: birden çok aynı etiketli eleman var, hangisi olduğu belirsiz — get_window_state ile yeniden oku)"
            } else {
                ""
            },
            result_text_joined(&read),
        );
        let mut content = vec![json!({ "type": "text", "text": text })];
        content.extend(images);
        return Ok(json!({
            "content": content,
            "structuredContent": structured,
            "isError": false,
        }));
    };

    let center = snap
        .document_frame
        .or(snap.window_bounds)
        .map(|r| r.center());
    let mut sought = elem.clone();
    let mut remaining = max_scrolls;
    let mut rounds_left = 3usize;
    let mut scrolled = 0usize;
    let mut latest: Option<Value> = None;
    let mut matched_final: Option<CachedElement> = None;
    let mut ambiguous_final = false;

    while remaining > 0 && rounds_left > 0 {
        let chunk = remaining.div_ceil(rounds_left).max(1).min(remaining);
        let mut scroll_args = json!({
            "pid": pid,
            "window_id": window_id,
            "direction": direction,
            // Fixture-proven driver shape (`amount` alongside `direction`).
            "amount": 5,
            "repeat": chunk,
            // Chromium windows drop background scroll; the middleware
            // `execute_scroll` fallback escalates only on refusal.
            "foreground_fallback": true,
        });
        if let (Some(obj), Some((cx, cy))) = (scroll_args.as_object_mut(), center) {
            obj.insert("x".to_string(), json!(cx));
            obj.insert("y".to_string(), json!(cy));
        }
        if let Some(sess) = args.get("session").cloned() {
            scroll_args["session"] = sess;
        }
        let scroll_res = execute_scroll(state, invoker, scroll_args).await?;
        if is_error_result(&scroll_res) {
            return Ok(scroll_res);
        }
        scrolled += chunk;
        remaining -= chunk;
        rounds_left -= 1;

        // Loop reads only drive rematching, so they stay
        // screenshot-free; the single screenshot rides on the final
        // read after the loop (below).
        let read = internal_read(
            state,
            invoker,
            &args,
            pid,
            window_id,
            false,
            strip_injected_elements,
        )
        .await?;
        if is_error_result(&read) {
            return Ok(read);
        }
        let after = latest_snapshot_cloned(state, pid, window_id);
        let (matched, ambiguous) = matched_cloned(after.as_ref(), &sought);
        latest = Some(read);
        if ambiguous {
            // Stop instead of guessing which duplicate to chase:
            // further scrolling/clicking on a guessed candidate is
            // exactly the wrong-element risk this match refuses.
            ambiguous_final = true;
            matched_final = None;
            break;
        }
        match matched {
            Some(m) if m.offscreen.is_none() => {
                matched_final = Some(m);
                break;
            }
            Some(m) => {
                let next_direction = m.offscreen.and_then(|r| r.suggested_scroll());
                matched_final = Some(m.clone());
                sought = m;
                match next_direction {
                    Some(dir) => direction = dir.to_string(),
                    None => break,
                }
                if remaining == 0 {
                    break;
                }
            }
            None => break,
        }
    }

    // Final read: the only screenshot-requesting read on the loop
    // path. It also re-resolves the match against the freshest tree,
    // so the reported token/revision and the attached image describe
    // the same state the caller acts on next. Skipped entirely when
    // the caller opted out (`include_screenshot: false`).
    if want_screenshot {
        let read = internal_read(
            state,
            invoker,
            &args,
            pid,
            window_id,
            true,
            strip_injected_elements,
        )
        .await?;
        if is_error_result(&read) {
            return Ok(read);
        }
        let after = latest_snapshot_cloned(state, pid, window_id);
        let (matched, ambiguous) = matched_cloned(after.as_ref(), &sought);
        latest = Some(read);
        matched_final = matched;
        ambiguous_final = ambiguous;
    }
    let images = latest
        .as_ref()
        .map(|read| final_screenshot_images(read, want_screenshot))
        .unwrap_or_default();

    let still_offscreen = matched_final
        .as_ref()
        .is_some_and(|m| m.offscreen.is_some());
    let structured = scroll_structured(
        matched_final.is_some(),
        matched_final.as_ref().map(|m| m.element_token.as_str()),
        scrolled,
        still_offscreen,
        false,
        Some(direction.as_str()),
        pid,
        window_id,
        latest.as_ref(),
        ambiguous_final,
        !images.is_empty(),
    );
    let latest_text = latest.as_ref().map(result_text_joined).unwrap_or_default();
    let text = format!(
        "scroll_into_view: direction={} scrolled={} found={} still_offscreen={} new_element_token={}{}\n\n{}",
        direction,
        scrolled,
        matched_final.is_some(),
        still_offscreen,
        matched_final
            .as_ref()
            .map(|m| m.element_token.as_str())
            .unwrap_or("null"),
        if ambiguous_final {
            " ambiguous: birden çok aynı etiketli eleman var, hangisi olduğu belirsiz — get_window_state ile yeniden oku"
        } else {
            ""
        },
        latest_text,
    );
    let mut content = vec![json!({ "type": "text", "text": text })];
    content.extend(images);
    Ok(json!({
        "content": content,
        "structuredContent": structured,
        "isError": false,
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use super::super::{
        execute_computer_tool, ComputerMiddlewareState, RawDriverInvoker, ReadCostStats,
    };
    use super::*;

    #[derive(Default)]
    struct SeqDriver {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        responses: Arc<Mutex<Vec<Result<Value, String>>>>,
        /// Once this many raw calls were recorded, `check_takeover`
        /// starts refusing (holder-flip mid-operation simulations).
        takeover_on_call: Option<usize>,
    }

    impl SeqDriver {
        fn with_responses(responses: Vec<Result<Value, String>>) -> Self {
            Self {
                responses: Arc::new(Mutex::new(responses)),
                ..Self::default()
            }
        }

        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl RawDriverInvoker for SeqDriver {
        async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
            self.calls
                .lock()
                .unwrap()
                .push((tool_name.to_string(), args));
            let mut guard = self.responses.lock().unwrap();
            if guard.is_empty() {
                Ok(json!({
                    "content": [{ "type": "text", "text": "ok" }],
                    "isError": false
                }))
            } else {
                guard.remove(0)
            }
        }

        fn check_takeover(&self, tool_name: &str) -> Option<String> {
            if let Some(limit) = self.takeover_on_call {
                if self.calls.lock().unwrap().len() >= limit {
                    return Some(format!(
                        "tool '{tool_name}' was not executed: user took control of this computer (takeover)"
                    ));
                }
            }
            None
        }
    }

    /// Tool-keyed driver for the light-poll tests: `list_windows` answers
    /// with one window entry (the title taken from `titles` by list-call
    /// index, last one repeating) and `get_window_state` with the same tree
    /// payload every time, so a timing-dependent number of polls never runs
    /// a positional response queue dry.
    struct KeyedDriver {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        tree: Value,
        titles: Vec<String>,
        /// `false` simulates a driver whose window list carries no
        /// per-window record: the light probe degrades to a full read per
        /// tick (the pre-optimization behaviour).
        report_windows: bool,
        takeover_on_call: Option<usize>,
    }

    impl KeyedDriver {
        fn new(tree: Value, titles: &[&str]) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                tree,
                titles: titles.iter().map(|title| title.to_string()).collect(),
                report_windows: true,
                takeover_on_call: None,
            }
        }

        /// Driver without per-window list records: every light probe is
        /// `Unavailable`, so each tick has to walk the tree.
        fn degraded(tree: Value) -> Self {
            Self {
                report_windows: false,
                ..Self::new(tree, &[])
            }
        }

        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }

        fn tool_calls(&self, tool: &str) -> usize {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|(name, _)| name == tool)
                .count()
        }
    }

    #[async_trait]
    impl RawDriverInvoker for KeyedDriver {
        async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
            let list_index = self
                .calls
                .lock()
                .unwrap()
                .iter()
                .filter(|(name, _)| name == "list_windows")
                .count();
            self.calls
                .lock()
                .unwrap()
                .push((tool_name.to_string(), args));
            if tool_name == "list_windows" {
                if !self.report_windows {
                    return Ok(json!({
                        "content": [{ "type": "text", "text": "windows listed" }],
                        "structuredContent": {},
                        "isError": false
                    }));
                }
                let title = self
                    .titles
                    .get(list_index)
                    .or_else(|| self.titles.last())
                    .cloned()
                    .unwrap_or_default();
                return Ok(json!({
                    "content": [{ "type": "text", "text": "windows listed" }],
                    "structuredContent": { "windows": [{
                        "pid": 7700,
                        "window_id": 132144,
                        "title": title,
                        "class_name": "Chrome_WidgetWin_1",
                    }] },
                    "isError": false
                }));
            }
            Ok(self.tree.clone())
        }

        fn check_takeover(&self, tool_name: &str) -> Option<String> {
            if let Some(limit) = self.takeover_on_call {
                if self.calls.lock().unwrap().len() >= limit {
                    return Some(format!(
                        "tool '{tool_name}' was not executed: user took control of this computer (takeover)"
                    ));
                }
            }
            None
        }
    }

    /// A `list_windows` entry that also carries the driver's per-window
    /// tree revision — the raw number a revision-only probe compares
    /// against the cache.
    fn window_entry_with_revision(
        pid: u32,
        window_id: i64,
        title: &str,
        raw_rev: u64,
    ) -> Value {
        json!({
            "pid": pid,
            "window_id": window_id,
            "title": title,
            "class_name": "Chrome_WidgetWin_1",
            "ui_tree_revision": raw_rev,
        })
    }

    fn win_payload(raw_rev: u64, snap: &str, title: &str, target_y: f64) -> Value {
        let md = format!(
            "window_id=132144 pid=7700 elements=3 snapshot_id={snap} ui_tree_revision={raw_rev}\n\n\
            - Window \"Edge\"\n\
              - [97] Document \"{title}\" [value=\"https://x.com/\" id=RootWebArea]\n\
                - [99] Button \"Visible Post\"\n\
                - [100] Button \"Below Fold\""
        );
        json!({
            "content": [{ "type": "text", "text": md }],
            "structuredContent": {
                "pid": 7700,
                "window_id": 132144,
                "snapshot_id": snap,
                "ui_tree_revision": raw_rev,
                "title": title,
                "window_bounds": { "x": 0, "y": 0, "w": 1920, "h": 1020 },
                "tree_format": "both",
                "tree_markdown": md,
                "elements": [
                    {
                        "element_index": 97,
                        "element_token": format!("{snap}:97"),
                        "role": "Document",
                        "label": title,
                        "value": "https://x.com/",
                        "frame": { "x": 0, "y": 143, "w": 1920, "h": 877 }
                    },
                    {
                        "element_index": 99,
                        "element_token": format!("{snap}:99"),
                        "role": "Button",
                        "label": "Visible Post",
                        "in_web_content": true,
                        "parent_index": 97,
                        "frame": { "x": 400, "y": 300, "w": 120, "h": 40 }
                    },
                    {
                        "element_index": 100,
                        "element_token": format!("{snap}:100"),
                        "role": "Button",
                        "label": "Below Fold",
                        "in_web_content": true,
                        "parent_index": 97,
                        "frame": { "x": 400, "y": target_y, "w": 120, "h": 40 }
                    }
                ]
            },
            "isError": false
        })
    }

    /// Window payload whose web content is two same-labelled "Delete"
    /// buttons at the given `(element_index, y)` pairs — the duplicate
    /// that must never be guessed between after a scroll + re-read.
    fn dup_delete_payload(raw_rev: u64, snap: &str, deletes: &[(u64, f64)]) -> Value {
        let mut md = format!(
            "window_id=132144 pid=7700 elements={} snapshot_id={snap} ui_tree_revision={raw_rev}\n\n\
            - Window \"Edge\"\n\
              - [97] Document \"T\" [value=\"https://x.com/\" id=RootWebArea]",
            deletes.len() + 1
        );
        let mut elements = vec![json!({
            "element_index": 97,
            "element_token": format!("{snap}:97"),
            "role": "Document",
            "label": "T",
            "value": "https://x.com/",
            "frame": { "x": 0, "y": 143, "w": 1920, "h": 877 }
        })];
        for (idx, y) in deletes {
            md.push_str(&format!("\n                - [{idx}] Button \"Delete\""));
            elements.push(json!({
                "element_index": idx,
                "element_token": format!("{snap}:{idx}"),
                "role": "Button",
                "label": "Delete",
                "in_web_content": true,
                "parent_index": 97,
                "frame": { "x": 400, "y": y, "w": 120, "h": 40 }
            }));
        }
        json!({
            "content": [{ "type": "text", "text": md.clone() }],
            "structuredContent": {
                "pid": 7700,
                "window_id": 132144,
                "snapshot_id": snap,
                "ui_tree_revision": raw_rev,
                "title": "T",
                "window_bounds": { "x": 0, "y": 0, "w": 1920, "h": 1020 },
                "tree_format": "both",
                "tree_markdown": md,
                "elements": elements
            },
            "isError": false
        })
    }

    /// Large-page fixture: the shape a `get_window_state(max_elements:
    /// 400)` read of a big web page produces — one `Document` plus
    /// `rows` filler `StaticText` rows and the two buttons the scroll
    /// tests target. The filler keeps the cached tree big (400+
    /// elements), so a screenshot-less scroll has to work against a
    /// real-sized cache instead of a 3-element toy tree.
    fn big_tree_payload(raw_rev: u64, snap: &str, target_y: f64, rows: usize) -> Value {
        let mut md = format!(
            "window_id=132144 pid=7700 elements={} snapshot_id={snap} ui_tree_revision={raw_rev}\n\n\
            - Window \"Edge\"\n\
              - [97] Document \"Big Page\" [value=\"https://x.com/\" id=RootWebArea]\n\
                - [99] Button \"Visible Post\"\n\
                - [100] Button \"Below Fold\"",
            rows + 3
        );
        let mut elements = vec![
            json!({
                "element_index": 97,
                "element_token": format!("{snap}:97"),
                "role": "Document",
                "label": "Big Page",
                "value": "https://x.com/",
                "frame": { "x": 0, "y": 143, "w": 1920, "h": 877 }
            }),
            json!({
                "element_index": 99,
                "element_token": format!("{snap}:99"),
                "role": "Button",
                "label": "Visible Post",
                "in_web_content": true,
                "parent_index": 97,
                "frame": { "x": 400, "y": 300, "w": 120, "h": 40 }
            }),
            json!({
                "element_index": 100,
                "element_token": format!("{snap}:100"),
                "role": "Button",
                "label": "Below Fold",
                "in_web_content": true,
                "parent_index": 97,
                "frame": { "x": 400, "y": target_y, "w": 120, "h": 40 }
            }),
        ];
        for i in 0..rows {
            let idx = 200 + i;
            md.push_str(&format!(
                "\n                - [{idx}] StaticText \"Row {idx}\""
            ));
            elements.push(json!({
                "element_index": idx,
                "element_token": format!("{snap}:{idx}"),
                "role": "StaticText",
                "label": format!("Row {idx}"),
                "in_web_content": true,
                "parent_index": 97,
                "frame": { "x": 400, "y": 360.0 + (i as f64) * 2.0, "w": 120, "h": 18 }
            }));
        }
        json!({
            "content": [{ "type": "text", "text": md.clone() }],
            "structuredContent": {
                "pid": 7700,
                "window_id": 132144,
                "snapshot_id": snap,
                "ui_tree_revision": raw_rev,
                "title": "Big Page",
                "window_bounds": { "x": 0, "y": 0, "w": 1920, "h": 1020 },
                "tree_format": "both",
                "tree_markdown": md,
                "elements": elements
            },
            "isError": false
        })
    }

    fn ok_text(text: &str) -> Result<Value, String> {
        Ok(json!({
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }))
    }

    /// Append a screenshot image block to a window payload, as a
    /// driver read with `include_screenshot: true` would return one.
    fn with_screenshot_image(mut payload: Value, data: &str) -> Value {
        payload["content"]
            .as_array_mut()
            .expect("payload content array")
            .push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
        payload
    }

    fn window_entry_json(pid: u32, window_id: i64, title: &str, class_name: &str) -> Value {
        json!({
            "pid": pid,
            "window_id": window_id,
            "title": title,
            "class_name": class_name,
        })
    }

    fn list_windows_payload(windows: Vec<Value>) -> Result<Value, String> {
        Ok(json!({
            "content": [{ "type": "text", "text": "windows listed" }],
            "structuredContent": { "windows": windows },
            "isError": false
        }))
    }

    #[tokio::test]
    async fn wait_for_change_returns_early_on_revision_change() {
        // Baseline full read, then a light `list_windows` probe reporting a
        // revision the cache has never seen (the driver publishes
        // `ui_tree_revision` per window entry), then exactly ONE
        // confirmation walk. Before this optimization every tick walked the
        // tree.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "w1", "Page A", 300.0)),
            list_windows_payload(vec![window_entry_with_revision(
                7700,
                132144,
                "Page A",
                2222222222222222,
            )]),
            Ok(win_payload(2222222222222222, "w2", "Page A", 300.0)),
        ]);
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 5000, "poll_ms": 100 }),
            true,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["changed"], true);
        assert_eq!(res["structuredContent"]["ui_tree_revision"], 2);
        // The 100ms light-poll floor is the new default (clamped here).
        assert!(
            res["structuredContent"]["waited_ms"]
                .as_u64()
                .unwrap()
                >= LIGHT_POLL_MS_FLOOR
        );
        assert_eq!(res["structuredContent"]["poll_ms"], LIGHT_POLL_MS_FLOOR);
        let calls = driver.calls();
        let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            vec!["get_window_state", "list_windows", "get_window_state"],
            "baseline walk, one light probe, one confirmation walk: {calls:?}"
        );
        assert!(
            calls
                .iter()
                .filter(|(name, _)| name == "get_window_state")
                .all(|(_, args)| args["include_screenshot"] == false),
            "no poll may request a screenshot: {calls:?}"
        );
        // Cost counters: the wait walked the tree exactly twice (baseline +
        // confirmation) no matter how long it ticked, and the cheap path is
        // recorded separately.
        assert_eq!(
            state.last_read_cost(),
            ReadCostStats {
                full_tree_reads: 2,
                light_polls: 1,
            }
        );
        // The first line is what the agent acts on: it must carry the fresh
        // snapshot identity, otherwise an `element_token` from this read is
        // unusable without an extra `get_window_state`.
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("snapshot_id=w2"),
            "wait_for_change text must expose the current snapshot_id: {text}"
        );
    }

    #[tokio::test]
    async fn wait_for_change_text_reports_element_count_on_native_surface() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "n1", "Page A", 300.0)),
            list_windows_payload(vec![window_entry_with_revision(
                7700,
                132144,
                "Page A",
                2222222222222222,
            )]),
            Ok(win_payload(2222222222222222, "n2", "Page A", 300.0)),
        ]);
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 5000, "poll_ms": 100 }),
            false,
        )
        .await
        .unwrap();
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("snapshot_id=n2") && text.contains("elements=3"),
            "native surface keeps elements, so the text reports both: {text}"
        );
    }

    #[tokio::test]
    async fn wait_for_change_timeout_returns_changed_false() {
        // Unchanged page for the whole wait: every tick is a light
        // `list_windows` enumeration and the tree is walked exactly twice —
        // the baseline and the single verification read that closes the
        // wait (so the result still carries a snapshot_id and elements).
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = KeyedDriver::new(
            win_payload(1111111111111111, "w1", "Page A", 300.0),
            &["Page A"],
        );
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 700, "poll_ms": 100 }),
            true,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["changed"], false);
        assert_eq!(res["structuredContent"]["ui_tree_revision"], 1);
        assert_eq!(res["structuredContent"]["window_title"], "Page A");
        assert_eq!(
            driver.tool_calls("get_window_state"),
            2,
            "baseline + one verification walk only: {:?}",
            driver.calls()
        );
        assert!(
            driver.tool_calls("list_windows") >= 3,
            "light ticks are enumerations: {:?}",
            driver.calls()
        );
        assert_eq!(
            state.last_read_cost(),
            ReadCostStats {
                full_tree_reads: 2,
                light_polls: driver.tool_calls("list_windows") as u64,
            }
        );
    }

    #[tokio::test]
    async fn scroll_into_view_unknown_token_is_honest_error() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![]);
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "nope:1" }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("get_window_state"), "{text}");
        assert!(driver.calls().is_empty(), "no driver call for a fake token");
    }

    #[tokio::test]
    async fn scroll_into_view_visible_element_skips_scroll() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "v1", "T", 300.0)),
            Ok(win_payload(2222222222222222, "v2", "T", 300.0)),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "v1:100" }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["already_visible"], true);
        assert_eq!(res["structuredContent"]["scrolled"], 0);
        assert_eq!(res["structuredContent"]["found"], true);
        assert_eq!(res["structuredContent"]["new_element_token"], "v2:100");
        assert_eq!(res["structuredContent"]["still_offscreen"], false);
        // First line must be the exact token: no stray punctuation glued to
        // it (a trailing `$` was reported live by the operating agent).
        let text = res["content"][0]["text"].as_str().unwrap();
        assert_eq!(
            text.lines().next().unwrap(),
            "scroll_into_view: already_visible (element_token=v2:100)",
            "already_visible header must end at the token: {text}"
        );
        let calls = driver.calls();
        assert_eq!(
            calls.len(),
            2,
            "seed read + fresh read, no scroll: {calls:?}"
        );
        assert!(calls.iter().all(|(name, _)| name == "get_window_state"));
    }

    #[tokio::test]
    async fn scroll_into_view_below_element_scrolls_down_and_rematches() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "b1", "T", 1150.0)),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(win_payload(2222222222222222, "b2", "T", 300.0)),
            // Final screenshot read after the loop (freshest tree wins).
            Ok(win_payload(3333333333333333, "b3", "T", 300.0)),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "b1:100", "max_scrolls": 6 }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["found"], true);
        assert_eq!(res["structuredContent"]["new_element_token"], "b3:100");
        assert_eq!(res["structuredContent"]["still_offscreen"], false);
        // Round 1 chunk = ceil(6/3) = 2 repetitions, then one
        // screenshot-free loop read plus the final screenshot read.
        assert_eq!(res["structuredContent"]["scrolled"], 2);
        // The fixture final payload carries no image block, so the
        // honest flag is false even though a screenshot was requested.
        assert_eq!(res["structuredContent"]["has_screenshot"], false);
        let calls = driver.calls();
        assert_eq!(
            calls.len(),
            5,
            "seed + 2 scrolls + loop read + final read: {calls:?}"
        );
        assert_eq!(calls[1].0, "scroll");
        assert_eq!(calls[2].0, "scroll");
        assert_eq!(calls[3].0, "get_window_state");
        assert_eq!(calls[3].1["include_screenshot"], false);
        assert_eq!(calls[4].0, "get_window_state");
        assert_eq!(calls[4].1["include_screenshot"], true);
        for (_, args) in &calls[1..3] {
            assert_eq!(args["direction"], "down");
            assert_eq!(args["amount"], 5);
            assert_eq!(args["x"], 960.0);
            assert_eq!(args["y"], 581.5);
            assert!(args.get("foreground_fallback").is_none());
            assert!(args.get("repeat").is_none());
        }
    }

    #[tokio::test]
    async fn click_auto_scroll_false_forwards_visible_click_without_param() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "c1", "T", 300.0)),
            ok_text("clicked"),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "click",
            json!({ "element_token": "c1:99", "auto_scroll": false }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        let calls = driver.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].0, "click");
        assert!(calls[1].1.get("auto_scroll").is_none());
    }

    #[tokio::test]
    async fn click_auto_scroll_true_scrolls_then_clicks_with_new_token() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "a1", "T", 1150.0)),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(win_payload(2222222222222222, "a2", "T", 300.0)),
            // Final screenshot read inside `scroll_into_view`.
            Ok(win_payload(3333333333333333, "a3", "T", 300.0)),
            ok_text("clicked after scroll"),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "click",
            json!({ "element_token": "a1:100", "auto_scroll": true }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("auto_scroll"), "{text}");
        let calls = driver.calls();
        let names: Vec<&str> = calls.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "get_window_state",
                "scroll",
                "scroll",
                "get_window_state",
                "get_window_state",
                "click"
            ],
            "{names:?}"
        );
        let click_args = &calls[5].1;
        assert_eq!(click_args["element_token"], "a3:100");
        assert_eq!(click_args["ui_tree_revision"], 3333333333333333u64);
        assert!(click_args.get("auto_scroll").is_none());
    }

    #[tokio::test]
    async fn auto_scroll_duplicate_label_is_ambiguous_and_never_clicks() {
        // Seed: target "Delete" at index 100 is below the fold. After
        // the scroll chunk the fresh read reindexes the tree and shows
        // TWO visible "Delete" buttons (101, 102) — neither shares the
        // original index, so the match is ambiguous and no candidate
        // (not even the visible one) may be clicked.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(dup_delete_payload(
                1111111111111111,
                "d1",
                &[(99, 300.0), (100, 1150.0)],
            )),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(dup_delete_payload(
                2222222222222222,
                "d2",
                &[(101, 300.0), (102, 340.0)],
            )),
            // Final screenshot read: still two indistinguishable
            // "Delete" buttons, so the rematch stays ambiguous.
            Ok(dup_delete_payload(
                3333333333333333,
                "d3",
                &[(103, 300.0), (104, 340.0)],
            )),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "click",
            json!({ "element_token": "d1:100", "auto_scroll": true }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["structuredContent"]["found"], false);
        assert_eq!(res["structuredContent"]["ambiguous"], true);
        assert_eq!(res["structuredContent"]["new_element_token"], Value::Null);
        assert_eq!(res["structuredContent"]["click_executed"], false);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("birden çok aynı etiketli eleman var"),
            "{text}"
        );
        assert!(text.contains("belirsiz"), "{text}");
        assert!(text.contains("click was NOT executed"), "{text}");
        let names: Vec<String> = driver.calls().iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(
            names,
            vec![
                "get_window_state",
                "scroll",
                "scroll",
                "get_window_state",
                "get_window_state"
            ],
            "no click may be issued under ambiguity: {names:?}"
        );
    }

    #[tokio::test]
    async fn wait_for_change_title_move_triggers_exactly_one_confirmation_walk() {
        // The list entry's title moves after the first (calibrating) probe:
        // the probe signals it, the loop takes exactly ONE full read to
        // confirm, and the unchanged tree keeps the wait ticking until the
        // timeout — never a walk per tick.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = KeyedDriver::new(
            win_payload(1111111111111111, "t1", "Page A", 300.0),
            &["Page A", "Page B"],
        );
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 400, "poll_ms": 100 }),
            true,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(
            res["structuredContent"]["changed"], false,
            "the tree itself never moved, so a title-only signal stays unconfirmed: {res}"
        );
        assert_eq!(
            driver.tool_calls("get_window_state"),
            2,
            "baseline + one confirmation walk: {:?}",
            driver.calls()
        );
        assert!(
            driver.tool_calls("list_windows") >= 2,
            "the probe kept ticking cheaply: {:?}",
            driver.calls()
        );
        assert_eq!(state.read_cost().full_tree_reads, 2);
        assert!(state.read_cost().light_polls >= 2);
    }

    #[tokio::test]
    async fn wait_for_change_light_probe_costs_fewer_tree_walks_than_degraded_polling() {
        // Same target, same timeout. The revision-only path walks the tree
        // twice (baseline + the closing verification read); a driver whose
        // window list carries no per-window record forces a walk per tick,
        // which is exactly the old cost.
        let tree = win_payload(1111111111111111, "cmp1", "Page A", 300.0);

        let mut light_state = ComputerMiddlewareState::new_for_mock_tests();
        let mut light_driver = KeyedDriver::new(tree.clone(), &["Page A"]);
        let light_res = execute_computer_tool(
            &mut light_state,
            &mut light_driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 700, "poll_ms": 100 }),
            true,
        )
        .await
        .unwrap();
        let light = light_state.read_cost();

        let mut degraded_state = ComputerMiddlewareState::new_for_mock_tests();
        let mut degraded_driver = KeyedDriver::degraded(tree);
        let degraded_res = execute_computer_tool(
            &mut degraded_state,
            &mut degraded_driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 700, "poll_ms": 100 }),
            true,
        )
        .await
        .unwrap();
        let degraded = degraded_state.read_cost();

        assert_eq!(light_res["isError"], false, "{light_res}");
        assert_eq!(degraded_res["isError"], false, "{degraded_res}");
        assert_eq!(light_res["structuredContent"]["changed"], false);
        assert_eq!(degraded_res["structuredContent"]["changed"], false);
        assert_eq!(
            light.full_tree_reads, 2,
            "light path: baseline + closing verification read ({light:?})"
        );
        assert!(
            light.light_polls >= 3,
            "light ticks must be enumerations ({light:?})"
        );
        assert!(
            degraded.full_tree_reads >= 4,
            "degraded path walks once per tick ({degraded:?})"
        );
        assert!(
            light.full_tree_reads < degraded.full_tree_reads,
            "the light probe must walk strictly less: light={light:?} degraded={degraded:?}"
        );
    }

    #[tokio::test]
    async fn wait_for_change_holder_flip_mid_wait_refuses_and_stops() {
        // Baseline read executes (call 1); the holder flips before the
        // first poll, so the pre-poll gate (now on the light `list_windows`
        // probe) must refuse and the loop must stop instead of polling on
        // under user control.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "h1", "Page A", 300.0)),
            Ok(win_payload(2222222222222222, "h2", "Page A", 300.0)),
        ]);
        driver.takeover_on_call = Some(1);
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 5000, "poll_ms": 250 }),
            true,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true);
        assert_eq!(res["structuredContent"]["error_code"], "takeover");
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("user took control"), "{text}");
        assert_eq!(
            driver.calls().len(),
            1,
            "only the baseline read executed; the poll read was gated: {:?}",
            driver.calls()
        );
    }

    #[tokio::test]
    async fn auto_scroll_holder_flip_before_final_click_blocks_click() {
        // Seed read + 2 scrolls + loop read execute under bot control
        // (4 calls); the holder flips afterwards, so the final-read
        // gate inside `scroll_into_view` refuses and no click (nor
        // any further driver read) may be issued.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "a1", "T", 1150.0)),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(win_payload(2222222222222222, "a2", "T", 300.0)),
            ok_text("must never be consumed by a click"),
        ]);
        driver.takeover_on_call = Some(4);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "click",
            json!({ "element_token": "a1:100", "auto_scroll": true }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("user took control"), "{text}");
        let names: Vec<String> = driver.calls().iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(
            names,
            vec!["get_window_state", "scroll", "scroll", "get_window_state"],
            "the final click must not be issued after the flip: {names:?}"
        );
    }

    #[tokio::test]
    async fn wait_for_change_baseline_comes_from_cache_not_first_read() {
        // Seed read establishes revision 1 in the cache. The tree
        // changes *before* the wait call, so even the wait's first
        // internal read already sees revision 2 — with a first-read
        // baseline that change would be missed (timeout, changed:
        // false); with the cached baseline it reports changed: true.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "c1", "Page A", 300.0)),
            Ok(win_payload(2222222222222222, "c2", "Page A", 300.0)),
            Ok(win_payload(2222222222222222, "c3", "Page A", 300.0)),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 5000, "poll_ms": 250 }),
            true,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["changed"], true);
        assert_eq!(res["structuredContent"]["ui_tree_revision"], 2);
        assert_eq!(
            driver.calls().len(),
            2,
            "seed + first read (already changed, immediate return): {:?}",
            driver.calls()
        );
    }

    #[tokio::test]
    async fn wait_for_window_finds_on_second_poll_with_all_filters_anded() {
        // First poll carries only decoys: title matches but pid/class
        // differ, and pid+class match but the title does not — every
        // filter is ANDed, so neither may satisfy the wait.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            list_windows_payload(vec![
                window_entry_json(9999, 111, "My Document - Notepad", "OtherClass"),
                window_entry_json(7700, 222, "Settings", "Notepad"),
            ]),
            list_windows_payload(vec![
                window_entry_json(7700, 333, "My Document - Notepad", "Notepad"),
                window_entry_json(7700, 444, "Another Document", "Notepad"),
            ]),
        ]);
        let res = execute_wait_for_window(
            &mut state,
            &mut driver,
            json!({
                "title_contains": "document",
                "class_name": "Notepad",
                "pid": 7700,
                "timeout_ms": 5000,
                "poll_ms": 250,
            }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["found"], true);
        assert_eq!(res["structuredContent"]["pid"], 7700);
        assert_eq!(res["structuredContent"]["window_id"], 333);
        assert_eq!(res["structuredContent"]["title"], "My Document - Notepad");
        assert_eq!(res["structuredContent"]["class_name"], "Notepad");
        let matches = res["structuredContent"]["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 2, "both entries of the matching poll");
        assert_eq!(matches[1]["window_id"], 444);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("wait_for_window: found"), "{text}");
        let calls = driver.calls();
        assert_eq!(calls.len(), 2, "first poll + one repoll: {calls:?}");
        assert!(calls.iter().all(|(name, _)| name == "list_windows"));
    }

    #[tokio::test]
    async fn wait_for_window_timeout_returns_found_false_not_error() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            list_windows_payload(vec![window_entry_json(1, 10, "Other", "OtherClass")]),
            list_windows_payload(vec![]),
            list_windows_payload(vec![]),
            list_windows_payload(vec![]),
        ]);
        let res = execute_wait_for_window(
            &mut state,
            &mut driver,
            json!({ "title_contains": "never", "timeout_ms": 700, "poll_ms": 250 }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false, "timeout is a normal result");
        assert_eq!(res["structuredContent"]["found"], false);
        assert_eq!(
            res["structuredContent"]["matches"],
            json!([]),
            "no matches on timeout"
        );
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("not found"), "{text}");
        let calls = driver.calls();
        assert_eq!(calls.len(), 4, "polls at 0/250/500/700ms: {calls:?}");
        assert!(calls.iter().all(|(name, _)| name == "list_windows"));
    }

    #[tokio::test]
    async fn wait_for_window_holder_flip_mid_wait_refuses_and_stops() {
        // First poll executes (call 1); the holder flips before the
        // second poll, so the pre-poll gate must refuse and stop.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            list_windows_payload(vec![]),
            list_windows_payload(vec![window_entry_json(7700, 1, "Doc", "Notepad")]),
        ]);
        driver.takeover_on_call = Some(1);
        let res = execute_wait_for_window(
            &mut state,
            &mut driver,
            json!({ "timeout_ms": 5000, "poll_ms": 250 }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true);
        assert_eq!(res["structuredContent"]["error_code"], "takeover");
        assert_eq!(res["structuredContent"]["found"], false);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("user took control"), "{text}");
        assert_eq!(
            driver.calls().len(),
            1,
            "only the first poll executed; the repoll was gated: {:?}",
            driver.calls()
        );
    }

    #[tokio::test]
    async fn scroll_into_view_final_read_attaches_screenshot_image() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "s1", "T", 1150.0)),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(win_payload(2222222222222222, "s2", "T", 300.0)),
            Ok(with_screenshot_image(
                win_payload(3333333333333333, "s3", "T", 300.0),
                "AAAAbase64",
            )),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "s1:100", "max_scrolls": 6 }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["has_screenshot"], true);
        assert_eq!(res["structuredContent"]["new_element_token"], "s3:100");
        let content = res["content"].as_array().unwrap();
        assert_eq!(content.len(), 2, "text + exactly one image block");
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["data"], "AAAAbase64");
        let calls = driver.calls();
        assert_eq!(calls.len(), 5, "seed + 2 scrolls + loop + final: {calls:?}");
        // Only the final read requests a screenshot.
        assert_eq!(calls[3].1["include_screenshot"], false);
        assert_eq!(calls[4].1["include_screenshot"], true);
    }

    /// The re-read screenshot is pre-downscaled to the 1280x720 class by
    /// default: the KumoBot box collapses into the driver's single long-edge
    /// bound (`max_image_dimension: 1280`), the KumoBot keys never reach the
    /// driver, and the read's `snapshot_id`/`capture_id` — the anchor a
    /// following `zoom` needs — survive the downscale untouched.
    #[tokio::test]
    async fn scroll_into_view_final_read_is_downscaled_and_keeps_zoom_anchor() {
        let mut zoom_payload = win_payload(3333333333333333, "z3", "T", 300.0);
        zoom_payload["structuredContent"]["capture_id"] = json!("capture_zoom_0001");
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "z1", "T", 1150.0)),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(win_payload(2222222222222222, "z2", "T", 300.0)),
            Ok(with_screenshot_image(zoom_payload, "AAAAbase64")),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "z1:100", "max_scrolls": 6 }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["has_screenshot"], true);
        let calls = driver.calls();
        let final_read = &calls[4].1;
        assert_eq!(final_read["include_screenshot"], true);
        assert_eq!(
            final_read["max_image_dimension"], 1280,
            "the 1280x720 box collapses to the driver's long-edge bound: {final_read}"
        );
        assert!(
            final_read.get("max_width").is_none() && final_read.get("max_height").is_none(),
            "KumoBot-only keys must never reach the driver: {final_read}"
        );
        // Zoom chain intact: the header still carries the fresh identity.
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("snapshot_id=z3") && text.contains("capture_id=capture_zoom_0001"),
            "a downscaled read must still expose zoom's anchor: {text}"
        );
    }

    /// The caller's own bound wins over the 1280x720 default (additive
    /// semantics, never a re-default), and a caller-supplied
    /// `max_image_dimension` is never overwritten.
    #[tokio::test]
    async fn scroll_into_view_downscale_honours_caller_bounds() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "b1", "T", 300.0)),
            Ok(with_screenshot_image(
                win_payload(2222222222222222, "b2", "T", 300.0),
                "AAAAbase64",
            )),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "b1:100", "max_width": 640, "max_height": 480 }),
            false,
        )
        .await
        .unwrap();
        let calls = driver.calls();
        assert_eq!(
            calls[1].1["max_image_dimension"], 640,
            "the caller's box long edge wins: {:?}",
            calls[1].1
        );
    }


    #[tokio::test]
    async fn scroll_into_view_include_screenshot_false_skips_final_read() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "n1", "T", 1150.0)),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(win_payload(2222222222222222, "n2", "T", 300.0)),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({
                "element_token": "n1:100",
                "max_scrolls": 6,
                "include_screenshot": false,
            }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["has_screenshot"], false);
        assert_eq!(res["structuredContent"]["new_element_token"], "n2:100");
        assert_eq!(res["content"].as_array().unwrap().len(), 1, "text only");
        let calls = driver.calls();
        assert_eq!(
            calls.len(),
            4,
            "seed + 2 scrolls + loop read, no final read: {calls:?}"
        );
        assert_eq!(calls[3].1["include_screenshot"], false);
    }

    #[tokio::test]
    async fn scroll_into_view_already_visible_final_read_has_screenshot() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "v1", "T", 300.0)),
            Ok(with_screenshot_image(
                win_payload(2222222222222222, "v2", "T", 300.0),
                "BBBBbase64",
            )),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "v1:100" }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["already_visible"], true);
        assert_eq!(res["structuredContent"]["has_screenshot"], true);
        let content = res["content"].as_array().unwrap();
        assert_eq!(content.len(), 2, "text + exactly one image block");
        assert_eq!(content[1]["data"], "BBBBbase64");
        let calls = driver.calls();
        assert_eq!(calls.len(), 2, "seed + the single final read: {calls:?}");
        assert_eq!(calls[1].1["include_screenshot"], true);
    }

    /// Live big-page path: read a ~400-element tree, then scroll with
    /// `include_screenshot: false` (text-only). The scroll must still
    /// work on the big cache, the fresh token must be the rematched one,
    /// and `has_screenshot: false` must be honest — no image block, no
    /// final read asking for a frame.
    #[tokio::test]
    async fn scroll_into_view_scrolls_with_screenshots_disabled() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(big_tree_payload(1111111111111111, "big1", 1150.0, 397)),
            ok_text("scrolled 1"),
            ok_text("scrolled 2"),
            Ok(big_tree_payload(2222222222222222, "big2", 300.0, 397)),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144, "max_elements": 400 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({
                "element_token": "big1:100",
                "max_scrolls": 6,
                "include_screenshot": false,
            }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["found"], true);
        assert_eq!(res["structuredContent"]["already_visible"], false);
        assert_eq!(res["structuredContent"]["scrolled"], 2);
        assert_eq!(res["structuredContent"]["still_offscreen"], false);
        assert_eq!(res["structuredContent"]["new_element_token"], "big2:100");
        assert_eq!(
            res["structuredContent"]["has_screenshot"], false,
            "no frame was requested, so none may be claimed"
        );
        assert_eq!(
            res["content"].as_array().unwrap().len(),
            1,
            "text only, no image block"
        );
        let calls = driver.calls();
        assert_eq!(
            calls.len(),
            4,
            "seed + 2 scrolls + loop read, no screenshot-bearing final read: {calls:?}"
        );
        assert_eq!(calls[1].0, "scroll");
        assert_eq!(calls[2].0, "scroll");
        assert_eq!(calls[3].0, "get_window_state");
        assert_eq!(
            calls[3].1["include_screenshot"], false,
            "the loop read stays screenshot-free even on a big tree: {calls:?}"
        );
    }

    /// Already-visible element with `include_screenshot: false`: no
    /// scroll, one screenshot-free fresh read, fresh token, honest
    /// `has_screenshot: false`, text unchanged.
    #[tokio::test]
    async fn scroll_into_view_already_visible_with_screenshots_disabled() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(big_tree_payload(1111111111111111, "vb1", 300.0, 397)),
            Ok(big_tree_payload(2222222222222222, "vb2", 300.0, 397)),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144, "max_elements": 400 }),
            false,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "scroll_into_view",
            json!({ "element_token": "vb1:100", "include_screenshot": false }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["already_visible"], true);
        assert_eq!(res["structuredContent"]["found"], true);
        assert_eq!(res["structuredContent"]["scrolled"], 0);
        assert_eq!(res["structuredContent"]["new_element_token"], "vb2:100");
        assert_eq!(res["structuredContent"]["still_offscreen"], false);
        assert_eq!(
            res["structuredContent"]["has_screenshot"], false,
            "no frame was requested, so none may be claimed"
        );
        assert_eq!(
            res["content"].as_array().unwrap().len(),
            1,
            "text only, no image block"
        );
        let text = res["content"][0]["text"].as_str().unwrap();
        assert_eq!(
            text.lines().next().unwrap(),
            "scroll_into_view: already_visible (element_token=vb2:100)",
            "the honest header keeps the existing wording: {text}"
        );
        let calls = driver.calls();
        assert_eq!(
            calls.len(),
            2,
            "seed + one screenshot-free fresh read: {calls:?}"
        );
        assert_eq!(calls[1].1["include_screenshot"], false);
    }
}
