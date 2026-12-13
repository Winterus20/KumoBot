//! Synthetic `wait_for_change` (read) and `scroll_into_view` (mutation)
//! tools: internal `get_window_state` polls / driver `scroll` calls driven
//! through the same middleware paths as `batch_actions` `observe_after`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::actions::execute_scroll;
use super::visibility::execute_get_window_state;
use super::{
    is_error_result, result_text_joined, tool_error_payload, CachedElement, CachedSnapshot,
    ComputerMiddlewareState, RawDriverInvoker,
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

fn read_args(state: &ComputerMiddlewareState, args: &Value, pid: u32, window_id: i64) -> Value {
    let explicit_content_only = args.get("content_only").and_then(Value::as_bool);
    let prior_web = state
        .latest_snapshot_for_window(Some(pid), Some(window_id))
        .is_some_and(|snap| !snap.doc_indices.is_empty() || snap.document_frame.is_some());
    let content_only = explicit_content_only.unwrap_or(prior_web);
    let mut out = json!({
        "pid": pid,
        "window_id": window_id,
        "include_screenshot": false,
    });
    if content_only {
        out["content_only"] = json!(true);
    }
    if let Some(sess) = args.get("session").cloned() {
        out["session"] = sess;
    }
    out
}

async fn internal_read(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    orig_args: &Value,
    pid: u32,
    window_id: i64,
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
    let args = read_args(state, orig_args, pid, window_id);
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

/// Poll `get_window_state` until the remapped revision, title, or URL
/// candidate moves; timeout is a normal `changed: false` result.
pub(super) async fn execute_wait_for_change(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    let timeout_ms = clamp_u64_arg(&args, "timeout_ms", 5000, 0, 30000);
    // 250ms floor (schema documents the churn rationale): every poll
    // is a full tree walk, so 100ms polling over a 30s wait is ~300
    // full reads against the target app/driver.
    let poll_ms = clamp_u64_arg(&args, "poll_ms", 250, 250, 2000);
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
        strip_injected_elements,
    )
    .await?;
    if is_error_result(&latest) {
        return Ok(latest);
    }
    let baseline_revision = cached_revision.or_else(|| revision_of(&latest));
    let baseline_title = cached_title.or_else(|| window_title_of(&latest));
    let baseline_url = window_url_of(&latest);

    let immediate_revision_changed = matches!(
        (baseline_revision, revision_of(&latest)),
        (Some(old), Some(new)) if old != new
    );
    let immediate_changed = immediate_revision_changed
        || baseline_title != window_title_of(&latest)
        || baseline_url != window_url_of(&latest);

    if !immediate_changed {
        loop {
            let elapsed = elapsed_ms(started);
            if elapsed >= timeout_ms {
                break;
            }
            let wait = poll_ms.min(timeout_ms - elapsed);
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let res = internal_read(
                state,
                invoker,
                &args,
                pid,
                window_id,
                strip_injected_elements,
            )
            .await?;
            if is_error_result(&res) {
                return Ok(res);
            }
            latest = res;
            let revision_changed = matches!(
                (baseline_revision, revision_of(&latest)),
                (Some(old), Some(new)) if old != new
            );
            if revision_changed
                || baseline_title != window_title_of(&latest)
                || baseline_url != window_url_of(&latest)
            {
                break;
            }
        }
    }

    let waited_ms = elapsed_ms(started);
    let changed = matches!(
        (baseline_revision, revision_of(&latest)),
        (Some(old), Some(new)) if old != new
    ) || baseline_title != window_title_of(&latest)
        || baseline_url != window_url_of(&latest);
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
                "scrolled": 0,
                "still_offscreen": false,
            })),
        ));
    };
    let token = token.to_string();
    let max_scrolls = clamp_u64_arg(&args, "max_scrolls", 6, 1, 20) as usize;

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
                "new_element_token": null,
                "scrolled": 0,
                "still_offscreen": false,
            })),
        ));
    };

    if elem.offscreen.is_none() {
        // Already visible: no scroll at all, one fresh read for the tree
        // text and the current token.
        let read = internal_read(
            state,
            invoker,
            &args,
            pid,
            window_id,
            strip_injected_elements,
        )
        .await?;
        if is_error_result(&read) {
            return Ok(read);
        }
        let after = latest_snapshot_cloned(state, pid, window_id);
        let (matched, ambiguous) = matched_cloned(after.as_ref(), &elem);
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
        return Ok(json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": structured,
            "isError": false,
        }));
    }

    let reason = elem.offscreen.expect("offscreen checked above");
    let Some(mut direction) = reason.suggested_scroll().map(str::to_string) else {
        // Zero-size / outside-window: scrolling cannot fix this honestly.
        let read = internal_read(
            state,
            invoker,
            &args,
            pid,
            window_id,
            strip_injected_elements,
        )
        .await?;
        if is_error_result(&read) {
            return Ok(read);
        }
        let after = latest_snapshot_cloned(state, pid, window_id);
        let (matched, ambiguous) = matched_cloned(after.as_ref(), &elem);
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
        return Ok(json!({
            "content": [{ "type": "text", "text": text }],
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

        let read = internal_read(
            state,
            invoker,
            &args,
            pid,
            window_id,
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
    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
        "isError": false,
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use super::super::{execute_computer_tool, ComputerMiddlewareState, RawDriverInvoker};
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

    fn ok_text(text: &str) -> Result<Value, String> {
        Ok(json!({
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }))
    }

    #[tokio::test]
    async fn wait_for_change_returns_early_on_revision_change() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "w1", "Page A", 300.0)),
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
        // poll_ms 100 is clamped to the 250ms floor.
        assert!(res["structuredContent"]["waited_ms"].as_u64().unwrap() >= 250);
        let calls = driver.calls();
        assert_eq!(calls.len(), 2, "baseline + one poll: {calls:?}");
        assert!(calls.iter().all(|(name, _)| name == "get_window_state"));
        assert!(calls
            .iter()
            .all(|(_, args)| args["include_screenshot"] == false));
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
            Ok(win_payload(2222222222222222, "n2", "Page A", 300.0)),
        ]);
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "wait_for_change",
            json!({ "pid": 7700, "window_id": 132144, "timeout_ms": 5000, "poll_ms": 250 }),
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
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SeqDriver::with_responses(vec![
            Ok(win_payload(1111111111111111, "w1", "Page A", 300.0)),
            Ok(win_payload(1111111111111111, "w2", "Page A", 300.0)),
            Ok(win_payload(1111111111111111, "w3", "Page A", 300.0)),
            Ok(win_payload(1111111111111111, "w4", "Page A", 300.0)),
        ]);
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
        let polls = driver.calls().len();
        assert!(
            (3..=4).contains(&polls),
            "baseline + polls at 250/500/700ms (poll_ms 100 clamped to the 250ms floor; got {polls} calls)"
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
        assert_eq!(res["structuredContent"]["new_element_token"], "b2:100");
        assert_eq!(res["structuredContent"]["still_offscreen"], false);
        // Round 1 chunk = ceil(6/3) = 2 repetitions, then one read.
        assert_eq!(res["structuredContent"]["scrolled"], 2);
        let calls = driver.calls();
        assert_eq!(calls.len(), 4, "seed + 2 scrolls + 1 read: {calls:?}");
        assert_eq!(calls[1].0, "scroll");
        assert_eq!(calls[2].0, "scroll");
        assert_eq!(calls[3].0, "get_window_state");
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
                "click"
            ],
            "{names:?}"
        );
        let click_args = &calls[4].1;
        assert_eq!(click_args["element_token"], "a2:100");
        assert_eq!(click_args["ui_tree_revision"], 2222222222222222u64);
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
            vec!["get_window_state", "scroll", "scroll", "get_window_state"],
            "no click may be issued under ambiguity: {names:?}"
        );
    }

    #[tokio::test]
    async fn wait_for_change_holder_flip_mid_wait_refuses_and_stops() {
        // Baseline read executes (call 1); the holder flips before the
        // first poll, so the pre-read gate must refuse and the loop
        // must stop instead of polling on under user control.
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
        // Seed read + 2 scrolls + fresh read execute under bot control
        // (4 calls); the holder flips afterwards, so the pre-click
        // gate must refuse and no click may be issued.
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
}
