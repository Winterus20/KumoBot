//! Action-execution paths for `computer-` middleware: foreground recovery,
//! `scroll` repeat/fallback, and KumoBot-gated `batch_actions`.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{json, Map, Value};

use super::visibility::{check_click_offscreen, execute_get_window_state};
use super::win_focus::{self, ForegroundOutcome};
use super::{
    caption_for_publish, explicit_foreground_requested, filter_list_windows_result,
    insert_default_screenshot_bounds, is_background_unavailable, is_error_result,
    is_foreground_unavailable, is_sensitive_form_element, prepend_text_note, publish_caption,
    result_text_joined, rewrite_result_revisions, tool_error_payload, translate_outgoing_revision,
    ComputerMiddlewareState, RawDriverInvoker, BATCH_ALLOWED_TOOLS, DEFAULT_BATCH_STEP_DELAY_MS,
    DEFAULT_SCROLL_REPEAT_DELAY_MS, FOREGROUND_RETRY_SETTLE_MS, MAX_BATCH_EXPANDED_ACTIONS,
    MAX_BATCH_STEPS, MAX_REPEAT_COUNT, MAX_STEP_DELAY_MS,
};

fn extract_pid_and_wid(val: &Value) -> (Option<u32>, Option<i64>) {
    let pick = |obj: &Map<String, Value>| -> (Option<u32>, Option<i64>) {
        let pid = obj
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&p| p > 0);
        let wid = obj
            .get("window_id")
            .or_else(|| obj.get("windowId"))
            .or_else(|| obj.get("hwnd"))
            .and_then(Value::as_i64)
            .filter(|&w| w != 0);
        (pid, wid)
    };
    if let Some(obj) = val.as_object() {
        let (p1, w1) = pick(obj);
        if let Some(state_obj) = obj.get("state").and_then(Value::as_object) {
            let (p2, w2) = pick(state_obj);
            return (p1.or(p2), w1.or(w2));
        }
        return (p1, w1);
    }
    (None, None)
}

fn append_text_note(result: &mut Value, note: &str) {
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        if let Some(first_text) = content
            .iter_mut()
            .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
        {
            let cur = first_text
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            first_text["text"] = Value::String(format!("{cur}\n{note}"));
            return;
        }
        content.push(json!({ "type": "text", "text": note }));
    }
}

fn find_window_in_list_windows(
    res: &Value,
    pid: Option<u32>,
    app_hint: Option<&str>,
) -> Option<(Option<u32>, i64)> {
    let sc = res.get("structuredContent")?;
    let windows = sc
        .get("windows")
        .or_else(|| sc.get("state").and_then(|s| s.get("windows")))
        .and_then(Value::as_array)?;
    if let Some(target_pid) = pid {
        for w in windows {
            let wp = w
                .get("pid")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let wid = w
                .get("window_id")
                .or_else(|| w.get("windowId"))
                .or_else(|| w.get("hwnd"))
                .and_then(Value::as_i64)
                .filter(|&id| id != 0);
            let minimized = w
                .get("is_minimized")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if wp == Some(target_pid) && !minimized {
                if let Some(id) = wid {
                    return Some((wp, id));
                }
            }
        }
    }
    if let Some(hint) = app_hint
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        for w in windows {
            let wid = w
                .get("window_id")
                .or_else(|| w.get("windowId"))
                .or_else(|| w.get("hwnd"))
                .and_then(Value::as_i64)
                .filter(|&id| id != 0);
            let title = w
                .get("title")
                .or_else(|| w.get("process_name"))
                .or_else(|| w.get("app"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let proc_name = w
                .get("process_name")
                .or_else(|| w.get("app"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if (!title.is_empty() && title.contains(&hint))
                || (!proc_name.is_empty() && proc_name.contains(&hint))
            {
                if let Some(id) = wid {
                    let wp = w
                        .get("pid")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok());
                    return Some((wp, id));
                }
            }
        }
    }
    None
}

pub(super) async fn execute_launch_app(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
) -> Result<Value, String> {
    win_focus::allow_set_foreground_any();
    let mut forwarded = args.clone();
    translate_outgoing_revision(state, &mut forwarded);
    let mut result = invoker.invoke_raw("launch_app", forwarded).await?;
    if is_error_result(&result) {
        rewrite_result_revisions(state, &mut result);
        return Ok(result);
    }

    let (mut pid, mut wid) = result
        .get("structuredContent")
        .map(extract_pid_and_wid)
        .unwrap_or((None, None));

    if wid.is_none() {
        if let Some(p) = pid {
            if cfg!(windows) && state.live_win_focus_enabled() {
                for _ in 0..12 {
                    if let Some(found) = win_focus::find_visible_window_for_pid(p) {
                        wid = Some(found as i64);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
        if wid.is_none() {
            let app_hint = args
                .get("app")
                .or_else(|| args.get("name"))
                .or_else(|| args.get("path"))
                .and_then(Value::as_str);
            if let Ok(mut list_res) = invoker.invoke_raw("list_windows", json!({})).await {
                filter_list_windows_result(&mut list_res);
                if let Some((found_pid, found_wid)) =
                    find_window_in_list_windows(&list_res, pid, app_hint)
                {
                    pid = pid.or(found_pid);
                    wid = Some(found_wid);
                }
            }
        }
    }

    if let Some(hwnd) = wid {
        if invoker.check_takeover("bring_to_front").is_none() {
            let mut btf_args = Map::new();
            if let Some(p) = pid {
                btf_args.insert("pid".to_string(), json!(p));
            }
            btf_args.insert("window_id".to_string(), json!(hwnd));
            if let Some(session) = args.get("session").cloned() {
                btf_args.insert("session".to_string(), session);
            }
            let _ = invoker
                .invoke_raw("bring_to_front", Value::Object(btf_args))
                .await;
        }
        let outcome = if state.live_win_focus_enabled() {
            win_focus::force_window_foreground(hwnd as isize).await
        } else {
            ForegroundOutcome::Unsupported
        };
        match outcome {
            ForegroundOutcome::Foreground => {
                if let Some(sc) = result
                    .get_mut("structuredContent")
                    .and_then(Value::as_object_mut)
                {
                    sc.entry("window_id").or_insert_with(|| json!(hwnd));
                    sc.insert("foreground_activated".to_string(), json!(true));
                }
                append_text_note(
                    &mut result,
                    &format!("launch_app: window brought to foreground (window_id={hwnd})."),
                );
            }
            ForegroundOutcome::Blocked {
                actual_fg_hwnd,
                actual_fg_title,
            } => {
                let fg_label = actual_fg_title.as_deref().unwrap_or("unknown");
                if let Some(sc) = result
                    .get_mut("structuredContent")
                    .and_then(Value::as_object_mut)
                {
                    sc.entry("window_id").or_insert_with(|| json!(hwnd));
                    sc.insert("foreground_activated".to_string(), json!(false));
                    sc.insert(
                        "foreground_error".to_string(),
                        json!("foreground_lock_blocked"),
                    );
                    if let Some(fh) = actual_fg_hwnd {
                        sc.insert("actual_foreground_hwnd".to_string(), json!(fh));
                    }
                    if let Some(ft) = actual_fg_title.as_deref() {
                        sc.insert("actual_foreground_title".to_string(), json!(ft));
                    }
                }
                append_text_note(
                    &mut result,
                    &format!(
                        "[WARNING: foreground_lock_blocked — launched window_id={hwnd} remained in background behind \"{fg_label}\". Call bring_to_front before foreground actions.]"
                    ),
                );
            }
            ForegroundOutcome::Minimized => {
                if let Some(sc) = result
                    .get_mut("structuredContent")
                    .and_then(Value::as_object_mut)
                {
                    sc.entry("window_id").or_insert_with(|| json!(hwnd));
                    sc.insert("foreground_activated".to_string(), json!(false));
                    sc.insert("foreground_error".to_string(), json!("window_minimized"));
                }
                append_text_note(
                    &mut result,
                    &format!(
                        "[WARNING: window_minimized — launched window_id={hwnd} stayed minimized.]"
                    ),
                );
            }
            ForegroundOutcome::InvalidWindow | ForegroundOutcome::Unsupported => {}
        }
    } else {
        if let Some(sc) = result
            .get_mut("structuredContent")
            .and_then(Value::as_object_mut)
        {
            sc.insert("foreground_activated".to_string(), json!(false));
        }
        append_text_note(
            &mut result,
            "launch_app: launched without a resolved window_id; call list_windows or get_desktop_state to locate and focus the window.",
        );
    }

    rewrite_result_revisions(state, &mut result);
    Ok(result)
}

pub(super) async fn execute_bring_to_front(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
) -> Result<Value, String> {
    win_focus::allow_set_foreground_any();
    let mut forwarded = args.clone();
    translate_outgoing_revision(state, &mut forwarded);
    let mut result = invoker.invoke_raw("bring_to_front", forwarded).await?;

    let wid_from_res = result
        .get("structuredContent")
        .map(extract_pid_and_wid)
        .and_then(|(_, w)| w);
    let wid_from_args = extract_pid_and_wid(&args).1.or_else(|| {
        state
            .resolve_explicit_window_for_args(&args)
            .map(|(_, w)| w)
    });

    if let Some(hwnd) = wid_from_res.or(wid_from_args) {
        let outcome = if state.live_win_focus_enabled() {
            win_focus::force_window_foreground(hwnd as isize).await
        } else {
            ForegroundOutcome::Unsupported
        };
        match outcome {
            ForegroundOutcome::Foreground => {
                if is_error_result(&result) {
                    result["isError"] = json!(false);
                    prepend_text_note(
                        &mut result,
                        "bring_to_front: activated window via foreground assist (GetForegroundWindow verified).",
                    );
                }
                if let Some(sc) = result
                    .get_mut("structuredContent")
                    .and_then(Value::as_object_mut)
                {
                    sc.insert("foreground_activated".to_string(), json!(true));
                }
            }
            ForegroundOutcome::Blocked {
                actual_fg_hwnd,
                actual_fg_title,
            } => {
                let fg_label = actual_fg_title.as_deref().unwrap_or("unknown");
                result["isError"] = json!(true);
                if result.get("structuredContent").is_none() {
                    result["structuredContent"] = json!({});
                }
                if let Some(sc) = result
                    .get_mut("structuredContent")
                    .and_then(Value::as_object_mut)
                {
                    sc.insert("foreground_activated".to_string(), json!(false));
                    sc.insert("error_code".to_string(), json!("foreground_lock_blocked"));
                    if let Some(fh) = actual_fg_hwnd {
                        sc.insert("actual_foreground_hwnd".to_string(), json!(fh));
                    }
                    if let Some(ft) = actual_fg_title.as_deref() {
                        sc.insert("actual_foreground_title".to_string(), json!(ft));
                    }
                }
                append_text_note(
                    &mut result,
                    &format!(
                        "[WARNING: foreground_lock_blocked — window_id={hwnd} did not become foreground; active foreground is \"{fg_label}\".]"
                    ),
                );
            }
            ForegroundOutcome::Minimized => {
                result["isError"] = json!(true);
                if result.get("structuredContent").is_none() {
                    result["structuredContent"] = json!({});
                }
                if let Some(sc) = result
                    .get_mut("structuredContent")
                    .and_then(Value::as_object_mut)
                {
                    sc.insert("foreground_activated".to_string(), json!(false));
                    sc.insert("error_code".to_string(), json!("window_minimized"));
                }
                append_text_note(
                    &mut result,
                    &format!(
                        "[WARNING: window_minimized — window_id={hwnd} stayed minimized after restore attempt.]"
                    ),
                );
            }
            ForegroundOutcome::InvalidWindow | ForegroundOutcome::Unsupported => {}
        }
    }

    rewrite_result_revisions(state, &mut result);
    Ok(result)
}

fn is_foreground_or_coordinate_input(tool_name: &str, args: &Value) -> bool {
    if explicit_foreground_requested(args) {
        return true;
    }
    if matches!(tool_name, "drag" | "press_key" | "hotkey") {
        return true;
    }
    matches!(
        tool_name,
        "click" | "double_click" | "right_click" | "scroll"
    ) && args.get("x").is_some()
        && args.get("element_token").is_none()
}

async fn ensure_foreground_before_input(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    tool_name: &str,
    args: &Value,
) -> Result<Option<Value>, String> {
    if !state.live_win_focus_enabled() || !is_foreground_or_coordinate_input(tool_name, args) {
        return Ok(None);
    }
    let Some((pid, wid)) = state.resolve_explicit_window_for_args(args) else {
        return Ok(None);
    };
    let vis = win_focus::inspect_window_visibility(wid as isize);
    if !vis.needs_attention() {
        return Ok(None);
    }
    if let Some(refusal) = invoker.check_takeover(tool_name) {
        return Ok(Some(tool_error_payload(refusal, None)));
    }
    win_focus::allow_set_foreground_any();
    let mut btf_args = Map::new();
    btf_args.insert("pid".to_string(), json!(pid));
    btf_args.insert("window_id".to_string(), json!(wid));
    if let Some(session) = args.get("session").cloned() {
        btf_args.insert("session".to_string(), session);
    }
    let _ = invoker
        .invoke_raw("bring_to_front", Value::Object(btf_args))
        .await;
    let _ = win_focus::force_window_foreground(wid as isize).await;

    let vis_after = win_focus::inspect_window_visibility(wid as isize);
    if vis_after.needs_attention() {
        let covered = vis_after.occluded_by.as_deref().unwrap_or("none");
        let fg = vis_after.actual_fg_title.as_deref().unwrap_or("unknown");
        return Ok(Some(tool_error_payload(
            format!(
                "window_occluded_or_background: refused `{tool_name}` on window_id={wid} (covered_by=\"{covered}\", actual_foreground=\"{fg}\", minimized={}, cloaked={}) because bringing it to front failed; bring the window to front before foreground/coordinate input.",
                vis_after.is_minimized, vis_after.is_cloaked
            ),
            Some(json!({
                "status": "refused",
                "error_code": "window_occluded_or_background",
                "pid": pid,
                "window_id": wid,
                "occluded_by": vis_after.occluded_by,
                "actual_foreground_title": vis_after.actual_fg_title,
                "is_minimized": vis_after.is_minimized,
                "is_cloaked": vis_after.is_cloaked,
            })),
        )));
    }
    tokio::time::sleep(Duration::from_millis(FOREGROUND_RETRY_SETTLE_MS)).await;
    Ok(None)
}

/// Input-mutating tools whose delivery can legitimately need a
/// foreground hand-off. Reads (`get_window_state`, `list_windows`,
/// `wait_for_change`, ...) and window-management tools
/// (`bring_to_front`, `launch_app`) are deliberately absent: retrying
/// them would repeat work instead of delivering input.
fn is_mutation_tool(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "click"
            | "double_click"
            | "right_click"
            | "drag"
            | "scroll"
            | "type_text"
            | "set_value"
            | "press_key"
            | "hotkey"
    )
}

/// The caller owns the delivery decision whenever it sent any
/// `delivery_mode` value (background included) or `foreground: true`.
/// Such calls are never re-routed behind the caller's back.
fn caller_owns_delivery_mode(args: &Value) -> bool {
    args.get("delivery_mode").is_some() || explicit_foreground_requested(args)
}

/// Mark one mutation that was re-sent with `delivery_mode: "foreground"`
/// after `background_unavailable`: `delivery_mode_used` always reports
/// the retry, `background_fallback` and the text note only when the
/// retry really succeeded — a failed retry is returned as-is.
fn annotate_background_escalation(mut result: Value) -> Value {
    let succeeded = !is_error_result(&result);
    if !result
        .get("structuredContent")
        .is_some_and(Value::is_object)
    {
        if let Some(obj) = result.as_object_mut() {
            obj.insert("structuredContent".to_string(), json!({}));
        }
    }
    if let Some(sc) = result
        .get_mut("structuredContent")
        .and_then(Value::as_object_mut)
    {
        sc.insert("delivery_mode_used".to_string(), json!("foreground"));
        if succeeded {
            sc.insert("background_fallback".to_string(), json!(true));
        }
    }
    if succeeded {
        append_text_note(
            &mut result,
            "retried with delivery_mode=\"foreground\" after background_unavailable \
             (this window does not accept background UIA delivery); the retried call succeeded.",
        );
    }
    result
}

pub(super) async fn invoke_with_foreground_recovery(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    tool_name: &str,
    args: Value,
) -> Result<Value, String> {
    if let Some(refused) = ensure_foreground_before_input(state, invoker, tool_name, &args).await? {
        return Ok(refused);
    }

    let mut forwarded = args.clone();
    translate_outgoing_revision(state, &mut forwarded);

    let mut result = invoker.invoke_raw(tool_name, forwarded.clone()).await?;
    if is_foreground_unavailable(&result) {
        if let Some(refusal) = invoker.check_takeover(tool_name) {
            return Ok(tool_error_payload(refusal, None));
        }
        if let Some((pid, window_id)) = state.resolve_explicit_window_for_args(&args) {
            win_focus::allow_set_foreground_any();
            let mut btf_args = Map::new();
            btf_args.insert("pid".to_string(), json!(pid));
            btf_args.insert("window_id".to_string(), json!(window_id));
            if let Some(session) = args.get("session").cloned() {
                btf_args.insert("session".to_string(), session);
            }
            let btf_res = invoker
                .invoke_raw("bring_to_front", Value::Object(btf_args))
                .await;
            let btf_failed = match &btf_res {
                Ok(v) => is_error_result(v),
                Err(_) => true,
            };
            let fg_outcome = if state.live_win_focus_enabled() {
                win_focus::force_window_foreground(window_id as isize).await
            } else {
                ForegroundOutcome::Unsupported
            };
            if btf_failed
                && matches!(
                    fg_outcome,
                    ForegroundOutcome::Blocked { .. } | ForegroundOutcome::Minimized
                )
            {
                let fg_note = match fg_outcome {
                    ForegroundOutcome::Blocked {
                        actual_fg_title, ..
                    } => format!(
                        "\nForeground recovery failed: Windows blocked activation (foreground remains \"{}\").",
                        actual_fg_title.as_deref().unwrap_or("unknown")
                    ),
                    ForegroundOutcome::Minimized => {
                        "\nForeground recovery failed: target window remained minimized.".to_string()
                    }
                    _ => String::new(),
                };
                append_text_note(&mut result, fg_note.trim_start());
                rewrite_result_revisions(state, &mut result);
                return Ok(result);
            }
            tokio::time::sleep(Duration::from_millis(FOREGROUND_RETRY_SETTLE_MS)).await;
            if let Some(refusal) = invoker.check_takeover(tool_name) {
                return Ok(tool_error_payload(refusal, None));
            }
            result = invoker.invoke_raw(tool_name, forwarded).await?;
        }
        if is_foreground_unavailable(&result) {
            append_foreground_collision_hint(state, &args, &mut result);
        }
    } else if is_background_unavailable(&result)
        && is_mutation_tool(tool_name)
        && !caller_owns_delivery_mode(&args)
    {
        // One escalation per call: the `foreground_unavailable` path above
        // owns every call that reports it, so this branch only fires when
        // that condition did not. A standalone mutation that the window
        // refused in background UIA mode is re-sent once in foreground
        // delivery so the caller does not burn a turn re-asking.
        if let Some(refusal) = invoker.check_takeover(tool_name) {
            return Ok(tool_error_payload(refusal, None));
        }
        if let Some(obj) = forwarded.as_object_mut() {
            obj.insert("delivery_mode".to_string(), json!("foreground"));
        }
        let retry = invoker.invoke_raw(tool_name, forwarded).await?;
        result = annotate_background_escalation(retry);
    }
    rewrite_result_revisions(state, &mut result);
    Ok(result)
}

fn append_foreground_collision_hint(
    state: &ComputerMiddlewareState,
    args: &Value,
    result: &mut Value,
) {
    let near_bottom = if let (Some((pid, wid)), Some(y)) = (
        state.resolve_explicit_window_for_args(args),
        args.get("y").and_then(Value::as_f64),
    ) {
        state
            .latest_snapshot_for_window(Some(pid), Some(wid))
            .and_then(|snap| snap.window_bounds)
            .is_some_and(|wb| y >= wb.y + wb.h - 120.0)
    } else {
        false
    };

    let hint = if near_bottom {
        "\nHint: `foreground_unavailable` persisted even after `bring_to_front`. Coordinates near the bottom edge can collide with the Windows taskbar/overlay. Scroll the target higher into the viewport (`scroll` down) or target an `element_token` directly."
    } else {
        "\nHint: `foreground_unavailable` persisted even after `bring_to_front` (another topmost window/overlay may cover the point). Try scrolling the target into clear view or using an `element_token`."
    };

    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        if let Some(first_text) = content
            .iter_mut()
            .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
        {
            let cur = first_text
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            first_text["text"] = Value::String(format!("{cur}{hint}"));
            return;
        }
        content.push(json!({ "type": "text", "text": hint.trim_start() }));
    }
}

pub(super) async fn execute_scroll(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
) -> Result<Value, String> {
    let mut base = args.as_object().cloned().unwrap_or_default();
    let repeat_u64 = match base.remove("repeat") {
        None => 1u64,
        Some(v) => match v.as_u64() {
            Some(n) if (1..=MAX_REPEAT_COUNT as u64).contains(&n) => n,
            _ => {
                return Ok(tool_error_payload(
                    format!("invalid `repeat`: expected integer 1..={MAX_REPEAT_COUNT}"),
                    None,
                ));
            }
        },
    };
    let repeat = repeat_u64 as usize;

    let delay_ms = match base.remove("delay_ms") {
        None => {
            if repeat > 1 {
                DEFAULT_SCROLL_REPEAT_DELAY_MS
            } else {
                0
            }
        }
        Some(v) => match v.as_u64() {
            Some(n) if n <= MAX_STEP_DELAY_MS => n,
            _ => {
                return Ok(tool_error_payload(
                    format!("invalid `delay_ms`: expected integer 0..={MAX_STEP_DELAY_MS}"),
                    None,
                ));
            }
        },
    };
    let foreground_fallback = base
        .remove("foreground_fallback")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // KumoBot-only step caption: removed from the forwarded args here so
    // the driver never sees it; published inside the loop after the
    // takeover check passes (an invalid repeat/delay above returns
    // before any publish).
    let caption = base
        .remove("caption")
        .and_then(|v| v.as_str().and_then(caption_for_publish));

    let mut current_delivery = base
        .get("delivery_mode")
        .and_then(Value::as_str)
        .map(str::to_string);
    if base.get("foreground").and_then(Value::as_bool) == Some(true) {
        current_delivery = Some("foreground".to_string());
    }

    let mut last_result: Option<Value> = None;
    let mut completed = 0usize;

    for idx in 0..repeat {
        if let Some(refusal) = invoker.check_takeover("scroll") {
            return Ok(tool_error_payload(
                format!("{refusal} (completed {completed}/{repeat} scroll step(s))"),
                Some(json!({
                    "status": "stopped_by_takeover",
                    "completed_repeats": completed,
                    "requested_repeats": repeat,
                })),
            ));
        }
        if idx == 0 {
            publish_caption(invoker, caption.as_deref());
        }

        let mut step_args = base.clone();
        if idx > 0 {
            step_args.remove("ui_tree_revision");
        }
        if let Some(mode) = current_delivery.as_deref() {
            step_args.insert("delivery_mode".to_string(), json!(mode));
        }

        let mut res = invoke_with_foreground_recovery(
            state,
            invoker,
            "scroll",
            Value::Object(step_args.clone()),
        )
        .await?;

        // `invoke_with_foreground_recovery` may already have escalated this
        // single step to foreground delivery (reported as
        // `delivery_mode_used`). Keep that choice for the remaining
        // repetitions and skip the `foreground_fallback` retry so one
        // failing step never costs two retries.
        let escalated_inline = res
            .get("structuredContent")
            .and_then(|sc| sc.get("delivery_mode_used"))
            .and_then(Value::as_str)
            == Some("foreground");
        if escalated_inline {
            current_delivery = Some("foreground".to_string());
        }

        if foreground_fallback
            && !escalated_inline
            && current_delivery.as_deref() != Some("foreground")
            && is_background_unavailable(&res)
        {
            current_delivery = Some("foreground".to_string());
            step_args.insert("delivery_mode".to_string(), json!("foreground"));
            res =
                invoke_with_foreground_recovery(state, invoker, "scroll", Value::Object(step_args))
                    .await?;
        }

        if is_error_result(&res) {
            if repeat > 1 {
                let err_text = result_text_joined(&res);
                let mut structured = res
                    .get("structuredContent")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if let Some(obj) = structured.as_object_mut() {
                    obj.insert("completed_repeats".to_string(), json!(completed));
                    obj.insert("requested_repeats".to_string(), json!(repeat));
                }
                return Ok(tool_error_payload(
                    format!(
                        "scroll failed at repetition {}/{}: {err_text}",
                        idx + 1,
                        repeat
                    ),
                    Some(structured),
                ));
            }
            return Ok(res);
        }

        completed += 1;
        last_result = Some(res);

        if idx + 1 < repeat && delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }

    let mut out = last_result.unwrap_or_else(|| json!({ "content": [], "isError": false }));
    if repeat > 1 {
        let mode_label = current_delivery.as_deref().unwrap_or("background");
        let summary =
            format!("scroll completed {completed}/{repeat} repetition(s) (delivery={mode_label}).");
        if let Some(content) = out.get_mut("content").and_then(Value::as_array_mut) {
            if let Some(first_text) = content
                .iter_mut()
                .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
            {
                let cur = first_text
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                first_text["text"] = Value::String(format!("{summary}\n{cur}"));
            } else {
                content.push(json!({ "type": "text", "text": summary }));
            }
        }
        if let Some(sc) = out
            .get_mut("structuredContent")
            .and_then(Value::as_object_mut)
        {
            sc.insert("completed_repeats".to_string(), json!(completed));
            sc.insert("requested_repeats".to_string(), json!(repeat));
            sc.insert("delivery_mode_used".to_string(), json!(mode_label));
        } else {
            out["structuredContent"] = json!({
                "completed_repeats": completed,
                "requested_repeats": repeat,
                "delivery_mode_used": mode_label,
            });
        }
    }
    Ok(out)
}

pub(super) fn check_form_write_safety(
    state: &ComputerMiddlewareState,
    tool_name: &str,
    args: &Value,
) -> Option<Value> {
    if !matches!(tool_name, "type_text" | "set_value") {
        return None;
    }
    let Some(token) = args.get("element_token").and_then(Value::as_str) else {
        let window_note = state
            .resolve_explicit_window_for_args(args)
            .map(|(pid, wid)| format!(" for pid={pid} window_id={wid}"))
            .unwrap_or_default();
        return Some(tool_error_payload(
            format!(
                "refused: coordinate-targeted text writes need an `element_token`{window_note} from `get_window_state` (read that tree first) instead of x/y; \
                 if the app then rejects background UIA delivery with `background_unavailable`, pass `delivery_mode: \"foreground\"` on the next call."
            ),
            Some(json!({ "status": "refused", "error_code": "coordinate_write_refused" })),
        ));
    };
    let Some((_, elem)) = state.element_for_token(token) else {
        let window_note = state
            .resolve_explicit_window_for_args(args)
            .map(|(_, wid)| format!(" for window_id={wid}"))
            .unwrap_or_default();
        return Some(tool_error_payload(
            format!(
                "refused: element metadata not found for token '{token}'{window_note}; re-read `get_window_state` and use the newest `element_token` \
                 (if the app rejects background UIA delivery, pass `delivery_mode: \"foreground\"`)."
            ),
            Some(json!({ "status": "refused", "error_code": "element_metadata_missing", "element_token": token })),
        ));
    };
    if is_sensitive_form_element(elem) {
        return Some(tool_error_payload(
            format!("refused: sensitive/password field write blocked for token '{token}'"),
            Some(
                json!({ "status": "refused", "error_code": "sensitive_field_refused", "element_token": token }),
            ),
        ));
    }
    None
}

struct ParsedBatchStep {
    tool: String,
    args: Value,
    repeat: usize,
    delay_ms: u64,
    caption: Option<String>,
}

/// Build the internal `get_window_state` arguments for a batch's
/// `observe_after` read. `include_screenshot` follows the caller's
/// `observe_screenshot` flag (absent/non-boolean ⇒ `false`, the historical
/// screenshot-free default); `session` passes through when the batch set one.
/// When a screenshot *is* requested the frame is pre-downscaled to the
/// 1280×720 class (`max_width`/`max_height`) unless the batch chose its own
/// bound — the observe frame is a fallback, not a reason to move a
/// full-size image.
pub(super) fn observe_read_args(args: &Value, pid: u32, window_id: i64) -> Value {
    let observe_screenshot = args
        .get("observe_screenshot")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut obs_args = json!({
        "pid": pid,
        "window_id": window_id,
        "content_only": true,
        "include_screenshot": observe_screenshot,
    });
    if observe_screenshot {
        if let Some(obj) = obs_args.as_object_mut() {
            // The batch's own `observe_max_width`/`observe_max_height`
            // (1280x720 class by default) is the pre-downscale box the
            // `get_window_state` path translates to the driver bound.
            if args.get("observe_max_width").is_none() && args.get("observe_max_height").is_none() {
                insert_default_screenshot_bounds(obj);
            } else {
                for (src, dst) in [
                    ("observe_max_width", "max_width"),
                    ("observe_max_height", "max_height"),
                ] {
                    if let Some(bound) = args.get(src).and_then(Value::as_u64) {
                        obj.insert(dst.to_string(), json!(bound));
                    }
                }
            }
        }
    }
    if let Some(sess) = args.get("session").cloned() {
        obs_args["session"] = sess;
    }
    obs_args
}

/// Maximum total base64 payload of the single `observe_after` image
/// block forwarded with a batch result (~manager native image policy:
/// at most one block, ~1.4M base64 characters; roughly a 1MB image).
pub(super) const MAX_OBSERVE_IMAGE_BASE64_CHARS: usize = 1_400_000;

/// Collect the at-most-one screenshot block to ride along with a batch
/// result: the first `image` content block whose base64 `data` fits
/// the size bound. Oversized (or further) blocks are dropped, never
/// appended — the batch payload must stay bounded regardless of what
/// the driver returned.
pub(super) fn collect_observe_images(content: &[Value]) -> Vec<Value> {
    let Some(item) = content
        .iter()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("image"))
    else {
        return Vec::new();
    };
    let data_len = item
        .get("data")
        .and_then(Value::as_str)
        .map(str::len)
        .unwrap_or(0);
    if data_len > MAX_OBSERVE_IMAGE_BASE64_CHARS {
        return Vec::new();
    }
    vec![item.clone()]
}

/// Cheap between-step predicate state (UFO2 chunking discipline).
///
/// Every step of a multi-step batch re-confirms the picture the next step was
/// planned against. This keeps the minimum needed for that, and nothing that
/// costs a tree walk.
#[derive(Debug, Default)]
struct BatchStepGuard {
    /// Window the *next* step targets (from that step's own token/args).
    window: Option<(u32, i64)>,
    /// Title baseline for that window, refreshed with every observation. A
    /// `None` baseline means "no comparison has been made yet", never "it
    /// matched": a step's own change is therefore compared by the next probe.
    title: Option<String>,
    /// Window the OS-level visibility probe was last computed for. The probe
    /// walks the z-order (up to 512 windows), so it is taken once per window
    /// per batch instead of once per action.
    native_checked_for: Option<(u32, i64)>,
    /// What that OS probe said. `None` = not probed (mock/relay path). A
    /// `false` value means "could not verify", which may only *weaken* a
    /// verdict, never create one.
    native_valid: Option<bool>,
    /// The enumeration carried no readable per-window record (driver without
    /// one, error, unrecognised shape): stop paying one enumeration per step
    /// for an answer that never comes.
    degraded: bool,
}

/// One `list_windows` payload reduced to what the between-step predicate
/// needs. The alias set and the "absent record is not evidence" rule mirror
/// `wait_scroll`'s light probe: an enumeration this middleware cannot read is
/// evidence of nothing, never evidence of a closed window.
enum BatchWindowProbe {
    /// No readable per-window record: the predicate abstains.
    Unreliable,
    /// A readable enumeration without the target window: the window closed or
    /// moved away (conclusive only because the shape was readable).
    Missing,
    Present {
        minimized: bool,
        title: Option<String>,
    },
}

/// A window id from one enumeration entry, accepting every alias the sibling
/// light probe accepts (`window_id`/`windowId`/`hwnd`/`hwmd`, integer or
/// numeric string); `0` is never a window.
fn window_id_of(entry: &Value) -> Option<i64> {
    ["window_id", "windowId", "hwnd", "hwmd"]
        .iter()
        .find_map(|key| {
            let value = entry.get(*key)?;
            let id = value
                .as_i64()
                .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
                .or_else(|| value.as_str().and_then(|s| s.trim().parse::<i64>().ok()))?;
            (id != 0).then_some(id)
        })
}

fn batch_window_probe(result: &Value, pid: u32, window_id: i64) -> BatchWindowProbe {
    let windows = result
        .get("structuredContent")
        .and_then(|sc| {
            sc.get("windows")
                .or_else(|| sc.get("state").and_then(|state| state.get("windows")))
        })
        .or_else(|| result.get("windows"))
        .and_then(Value::as_array);
    let Some(windows) = windows else {
        return BatchWindowProbe::Unreliable;
    };
    // Reliability: the driver publishes per-window records at all. An empty
    // list or entries without an id are the "no per-window record" shape the
    // sibling light probe treats as Unavailable, so they must never read as
    // "closed".
    if !windows.iter().any(|entry| window_id_of(entry).is_some()) {
        return BatchWindowProbe::Unreliable;
    }
    let Some(entry) = windows.iter().find(|entry| {
        let entry_pid = entry
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        window_id_of(entry) == Some(window_id) && entry_pid.is_none_or(|p| p == pid)
    }) else {
        return BatchWindowProbe::Missing;
    };
    BatchWindowProbe::Present {
        minimized: entry
            .get("is_minimized")
            .or_else(|| entry.get("minimized"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        title: ["title", "window_title", "window_name"]
            .iter()
            .find_map(|key| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            }),
    }
}

/// The window one step actually acts on.
///
/// A step that names its target by `element_token` is judged against the
/// window that token's snapshot belongs to; the caller's `pid`/`window_id`
/// fallback is only consulted for steps that carry no token. Falling back to
/// the *previous* step's window here would let a probe vouch for one window
/// while the step fires into another (the fail-open the predicate exists to
/// prevent), so an unresolvable token yields no window at all and that step
/// gets no probe rather than a green one.
fn step_window_for_args(state: &ComputerMiddlewareState, args: &Value) -> Option<(u32, i64)> {
    if let Some(token) = args.get("element_token").and_then(Value::as_str) {
        let (snapshot, _) = state.element_for_token(token)?;
        return match (snapshot.pid, snapshot.window_id) {
            (Some(pid), Some(window_id)) => Some((pid, window_id)),
            // A desktop snapshot has no window to confirm.
            _ => None,
        };
    }
    state.resolve_explicit_window_for_args(args)
}

/// The between-step predicate: `Some((code, detail))` means the picture the
/// next step was planned against no longer holds, so the batch must stop and
/// return its partial result.
///
/// No tree walk, and at most one window enumeration per step plus one OS
/// visibility probe per window:
/// 1. the next step's own `element_token`, resolved from the middleware cache
///    (zero driver calls);
/// 2. the OS window handle, taken once per window per batch and used only to
///    weaken a "closed" verdict — `valid: false` means *could not verify*
///    (the non-Windows stub always says so), never "closed";
/// 3. one `list_windows` enumeration (the same light probe `wait_for_change`
///    uses): is the window still there, did its title move.
async fn batch_step_guard(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    next_args: &Value,
    step_window: Option<(u32, i64)>,
    guard: &mut BatchStepGuard,
) -> Option<(String, String)> {
    if let Some(token) = next_args.get("element_token").and_then(Value::as_str) {
        if state.element_for_token(token).is_none() {
            return Some((
                "target_element_missing".to_string(),
                format!(
                    "element_token '{token}' is no longer in the cached tree; the step would fire on a stale picture"
                ),
            ));
        }
    }

    let Some((pid, window_id)) = step_window else {
        // Desktop-scoped step, or a token the cache cannot place in a window:
        // there is nothing to confirm, and no green may be claimed.
        return None;
    };

    if guard.window != Some((pid, window_id)) {
        // A step aimed at another window starts a new baseline: the title and
        // the OS probe both belong to one window.
        guard.window = Some((pid, window_id));
        guard.title = None;
        guard.native_checked_for = None;
    }

    if state.live_win_focus_enabled() && guard.native_checked_for != Some((pid, window_id)) {
        let vis = win_focus::inspect_window_visibility(window_id as isize);
        guard.native_checked_for = Some((pid, window_id));
        guard.native_valid = Some(vis.valid);
    }

    if guard.degraded {
        return None;
    }
    if let Some(refusal) = invoker.check_takeover("list_windows") {
        return Some(("takeover".to_string(), refusal));
    }
    // The attempt is the cheap unit: a call that failed still cost the call,
    // so the counter is bumped before the payload is judged.
    let probe_result = invoker.invoke_raw("list_windows", json!({})).await;
    state.note_light_poll();
    let Ok(mut result) = probe_result else {
        guard.degraded = true;
        return None;
    };
    filter_list_windows_result(&mut result);
    if is_error_result(&result) {
        guard.degraded = true;
        return None;
    }
    match batch_window_probe(&result, pid, window_id) {
        // The predicate abstains instead of guessing (and stops paying for an
        // enumeration that cannot answer).
        BatchWindowProbe::Unreliable => {
            guard.degraded = true;
            None
        }
        BatchWindowProbe::Missing => {
            if guard.native_valid == Some(true) {
                // The OS still sees a live window with this handle: the
                // enumeration is incomplete, not proof of a closure.
                guard.degraded = true;
                None
            } else {
                Some((
                    "target_window_closed".to_string(),
                    format!(
                        "window_id={window_id} is no longer enumerated; the next step has no target"
                    ),
                ))
            }
        }
        BatchWindowProbe::Present {
            minimized: true, ..
        } => Some((
            "target_window_minimized".to_string(),
            format!("window_id={window_id} is reported minimized between steps"),
        )),
        BatchWindowProbe::Present {
            minimized: false,
            title,
        } => match (guard.title.as_deref(), title.as_deref()) {
            (Some(baseline), Some(current)) if baseline != current => Some((
                "context_title_changed".to_string(),
                format!(
                    "window title moved between steps (\"{baseline}\" -> \"{current}\"); the next step was planned against the old screen"
                ),
            )),
            // No baseline or an unchanged title: the observed title becomes
            // the new baseline, so the next step's changes are compared
            // against what was actually on screen just now.
            (_, Some(current)) => {
                guard.title = Some(current.to_string());
                None
            }
            _ => None,
        },
    }
}

pub(super) async fn execute_batch_actions(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    let Some(root) = args.as_object() else {
        return Ok(tool_error_payload(
            "batch_actions requires an object argument".to_string(),
            None,
        ));
    };
    let default_pid = root.get("pid").cloned();
    let default_wid = root.get("window_id").cloned();
    let default_session = root.get("session").cloned();
    let stop_on_error = root
        .get("stop_on_error")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let foreground_fallback = root
        .get("foreground_fallback")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // Batch-only default: the batch's own end read IS the gate's post-read,
    // so defaulting it on keeps one mutation at exactly one tree walk instead
    // of a walk plus the model's follow-up `get_window_state`. Single-action
    // tools are untouched (this default lives only on the batch executor).
    let observe_after = root
        .get("observe_after")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let default_delay_ms = match root.get("delay_ms") {
        None => DEFAULT_BATCH_STEP_DELAY_MS,
        Some(v) => match v.as_u64() {
            Some(n) if n <= MAX_STEP_DELAY_MS => n,
            _ => {
                return Ok(tool_error_payload(
                    format!("invalid `delay_ms`: expected 0..={MAX_STEP_DELAY_MS}"),
                    None,
                ));
            }
        },
    };

    let Some(raw_steps) = root.get("steps").and_then(Value::as_array) else {
        return Ok(tool_error_payload(
            "batch_actions requires a non-empty `steps` array".to_string(),
            None,
        ));
    };
    if raw_steps.is_empty() || raw_steps.len() > MAX_BATCH_STEPS {
        return Ok(tool_error_payload(
            format!("`steps` length must be between 1 and {MAX_BATCH_STEPS}"),
            None,
        ));
    }

    let mut parsed_steps = Vec::with_capacity(raw_steps.len());
    let mut total_expanded = 0usize;

    for (idx, step) in raw_steps.iter().enumerate() {
        let Some(step_obj) = step.as_object() else {
            return Ok(tool_error_payload(
                format!("step {} must be an object", idx + 1),
                None,
            ));
        };
        let Some(tool) = step_obj.get("tool").and_then(Value::as_str) else {
            return Ok(tool_error_payload(
                format!("step {} is missing string `tool`", idx + 1),
                None,
            ));
        };
        if !BATCH_ALLOWED_TOOLS.contains(&tool) {
            return Ok(tool_error_payload(
                format!(
                    "step {} tool '{}' is not allowed in batch_actions",
                    idx + 1,
                    tool
                ),
                Some(
                    json!({ "status": "refused", "error_code": "batch_tool_not_allowed", "tool": tool }),
                ),
            ));
        }
        let repeat = match step_obj.get("repeat") {
            None => 1usize,
            Some(v) => match v.as_u64() {
                Some(n) if (1..=MAX_REPEAT_COUNT as u64).contains(&n) => n as usize,
                _ => {
                    return Ok(tool_error_payload(
                        format!("step {} invalid `repeat` (1..={MAX_REPEAT_COUNT})", idx + 1),
                        None,
                    ));
                }
            },
        };
        total_expanded += repeat;
        if total_expanded > MAX_BATCH_EXPANDED_ACTIONS {
            return Ok(tool_error_payload(
                format!("batch_actions exceeds {MAX_BATCH_EXPANDED_ACTIONS} total expanded executions (got {total_expanded})"),
                None,
            ));
        }
        let step_delay = match step_obj.get("delay_ms") {
            None => default_delay_ms,
            Some(v) => match v.as_u64() {
                Some(n) if n <= MAX_STEP_DELAY_MS => n,
                _ => {
                    return Ok(tool_error_payload(
                        format!(
                            "step {} invalid `delay_ms` (0..={MAX_STEP_DELAY_MS})",
                            idx + 1
                        ),
                        None,
                    ));
                }
            },
        };
        let caption = match step_obj.get("caption") {
            None => None,
            Some(v) => match v.as_str() {
                Some(s) => caption_for_publish(s),
                None => {
                    return Ok(tool_error_payload(
                        format!("step {} invalid `caption` (expected string)", idx + 1),
                        None,
                    ));
                }
            },
        };
        let mut step_args = step_obj.get("args").cloned().unwrap_or_else(|| json!({}));
        if !step_args.is_object() {
            return Ok(tool_error_payload(
                format!("step {} `args` must be a JSON object", idx + 1),
                None,
            ));
        }
        // A `caption` nested inside step args is never a driver argument:
        // strip it so it cannot leak on forward (the step-level field
        // above is the only publishable one). `risk` is the same kind of
        // field: it is KumoBot's approval claim for the call, read by the
        // gate from the caller's own arguments, and a driver with a strict
        // input schema may reject the unknown key — so the forwarded step
        // never carries it either. Only a step-level key is removed: a
        // driver payload's own nested object keeps whatever `risk` it
        // carries inside, because that object belongs to the driver.
        if let Some(obj) = step_args.as_object_mut() {
            obj.remove("caption");
            obj.remove("risk");
        }
        parsed_steps.push(ParsedBatchStep {
            tool: tool.to_string(),
            args: step_args,
            repeat,
            delay_ms: step_delay,
            caption,
        });
    }

    let mut step_reports = Vec::with_capacity(total_expanded);
    // `executed` counts actions that actually FIRED at the driver; a step a
    // guard refused never became an action, so it is counted as `rejected`
    // instead. The rest of the report (`partial`, the observe read) keys off
    // the fired count, not off loop progress.
    let mut executed = 0usize;
    let mut rejected = 0usize;
    let mut failed = false;
    let mut failure_reason: Option<String> = None;
    let mut last_window: Option<(u32, i64)> = None;
    let mut escalated_windows: HashSet<(u32, i64)> = HashSet::new();
    // UFO2 chunking: each step of a multi-step batch re-confirms the picture
    // it was planned against with a cheap predicate (no tree walk). A
    // mismatch ends the batch with its partial result.
    let mut step_guard = BatchStepGuard::default();
    let guard_enabled = total_expanded > 1;
    let mut aborted_at_step: Option<usize> = None;
    let mut abort_reason: Option<String> = None;

    'outer: for (step_idx, step) in parsed_steps.iter().enumerate() {
        for rep_idx in 0..step.repeat {
            if let Some(refusal) = invoker.check_takeover(&step.tool) {
                failed = true;
                failure_reason = Some(refusal.clone());
                step_reports.push(json!({
                    "step": step_idx + 1,
                    "repetition": rep_idx + 1,
                    "tool": step.tool,
                    "ok": false,
                    "error": refusal,
                }));
                break 'outer;
            }

            let mut eff_args = step.args.as_object().cloned().unwrap_or_default();
            if rep_idx > 0 || executed > 0 {
                eff_args.remove("ui_tree_revision");
            }
            if eff_args.get("target").is_none()
                && eff_args.get("scope").and_then(Value::as_str) != Some("desktop")
                && eff_args.get("element_token").is_none()
            {
                if !eff_args.contains_key("pid") {
                    if let Some(pid) = default_pid.as_ref() {
                        eff_args.insert("pid".to_string(), pid.clone());
                    }
                }
                if !eff_args.contains_key("window_id") {
                    if let Some(wid) = default_wid.as_ref() {
                        eff_args.insert("window_id".to_string(), wid.clone());
                    }
                }
            }
            if !eff_args.contains_key("session") {
                if let Some(sess) = default_session.as_ref() {
                    eff_args.insert("session".to_string(), sess.clone());
                }
            }

            let eff_val = Value::Object(eff_args);
            if let Some(win) = state.resolve_explicit_window_for_args(&eff_val) {
                last_window = Some(win);
            }

            if let Some(err_res) = check_form_write_safety(state, &step.tool, &eff_val) {
                let err_txt = result_text_joined(&err_res);
                failed = true;
                failure_reason = Some(err_txt.clone());
                // Refused either way: the step never became an action, so it
                // is counted apart from `executed` on both stop paths.
                rejected += 1;
                step_reports.push(json!({
                    "step": step_idx + 1,
                    "repetition": rep_idx + 1,
                    "tool": step.tool,
                    "ok": false,
                    "error": err_txt,
                }));
                if stop_on_error {
                    break 'outer;
                }
                continue;
            }

            if let Some(err_res) = check_click_offscreen(state, &step.tool, &eff_val) {
                let err_txt = result_text_joined(&err_res);
                failed = true;
                failure_reason = Some(err_txt.clone());
                // Same rule as the form guard: refused, so not an action.
                rejected += 1;
                step_reports.push(json!({
                    "step": step_idx + 1,
                    "repetition": rep_idx + 1,
                    "tool": step.tool,
                    "ok": false,
                    "error": err_txt,
                }));
                if stop_on_error {
                    break 'outer;
                }
                continue;
            }

            // UFO2 chunking: before each step that is actually about to fire,
            // one cheap predicate re-confirms the picture that step was planned
            // against. It runs before the first step too, so step 1's own change
            // is compared by the next probe instead of being absorbed, and it
            // runs after the guards so a step they refuse costs no probe.
            let abort = if guard_enabled {
                let step_window = step_window_for_args(state, &eff_val);
                batch_step_guard(state, invoker, &eff_val, step_window, &mut step_guard).await
            } else {
                None
            };
            if let Some((code, detail)) = abort {
                // The predicate keeps the remaining steps off a stale picture,
                // so it stops the batch even with `stop_on_error: false`:
                // running them anyway is the failure mode it exists to prevent.
                failed = true;
                failure_reason = Some(format!("step {} aborted: {detail}", step_idx + 1));
                // 1-based `steps[]` index, the same numbering the report
                // rows use (the repetition rides in `results[].repetition`).
                aborted_at_step = Some(step_idx + 1);
                abort_reason = Some(code);
                step_reports.push(json!({
                    "step": step_idx + 1,
                    "repetition": rep_idx + 1,
                    "tool": step.tool,
                    "ok": false,
                    "aborted": true,
                    "error": detail,
                }));
                break 'outer;
            }

            // Both guards passed (and the takeover check at the loop top):
            // publish the step caption immediately before the actual
            // invoke so a refused step never narrates.
            publish_caption(invoker, step.caption.as_deref());

            let mut call_args = eff_val;
            if let Some(win) = state.resolve_explicit_window_for_args(&call_args) {
                if escalated_windows.contains(&win)
                    && call_args.get("delivery_mode").is_none()
                    && matches!(
                        step.tool.as_str(),
                        "click"
                            | "double_click"
                            | "right_click"
                            | "drag"
                            | "scroll"
                            | "type_text"
                            | "press_key"
                            | "hotkey"
                    )
                {
                    if let Some(obj) = call_args.as_object_mut() {
                        obj.insert("delivery_mode".to_string(), json!("foreground"));
                    }
                }
            }

            let mut res = if step.tool == "bring_to_front" {
                execute_bring_to_front(state, invoker, call_args.clone()).await?
            } else {
                invoke_with_foreground_recovery(state, invoker, &step.tool, call_args.clone())
                    .await?
            };

            // A single-call escalation inside `invoke_with_foreground_recovery`
            // may already have re-sent this step in foreground delivery. That
            // escalation is sticky for the rest of the batch so later steps on
            // the same window skip a doomed background attempt, and the
            // `foreground_fallback` retry is not repeated on the same failure.
            let escalated_inline = res
                .get("structuredContent")
                .and_then(|sc| sc.get("delivery_mode_used"))
                .and_then(Value::as_str)
                == Some("foreground");
            if escalated_inline {
                if let Some(win) = state.resolve_explicit_window_for_args(&call_args) {
                    escalated_windows.insert(win);
                }
            }

            if foreground_fallback
                && !escalated_inline
                && !explicit_foreground_requested(&call_args)
                && is_background_unavailable(&res)
            {
                let mut fg_args = call_args;
                if let Some(obj) = fg_args.as_object_mut() {
                    obj.insert("delivery_mode".to_string(), json!("foreground"));
                }
                if let Some(win) = state.resolve_explicit_window_for_args(&fg_args) {
                    escalated_windows.insert(win);
                }
                res = invoke_with_foreground_recovery(state, invoker, &step.tool, fg_args).await?;
            }

            let step_err = is_error_result(&res);
            let txt = result_text_joined(&res);
            executed += 1;
            step_reports.push(json!({
                "step": step_idx + 1,
                "repetition": rep_idx + 1,
                "tool": step.tool,
                "ok": !step_err,
                "text": txt,
            }));
            if step_err {
                failed = true;
                failure_reason = Some(txt);
                if stop_on_error {
                    break 'outer;
                }
            }

            // Progress for the inter-step delay: fired + refused, so a refused
            // step still consumes its slot (it is not an action that ran).
            let attempted = executed + rejected;
            if attempted < total_expanded && step.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(step.delay_ms)).await;
            }
        }
    }

    // Batch finished (success, break-out refusal, or failed step alike —
    // every path that reached the execution loop): finish the narration
    // so the last step caption does not linger past the batch.
    invoker.note_caption("");

    let mut obs_text: Option<String> = None;
    let mut obs_sc: Option<Value> = None;
    let mut obs_images: Vec<Value> = Vec::new();
    // `executed > 0` matters because `observe_after` is now on by default: a
    // batch that fired nothing (every step refused) must not pay a tree walk
    // for an observation of a picture nothing changed.
    if observe_after && executed > 0 {
        if let Some((pid, wid)) = last_window
            .or_else(|| state.resolve_explicit_window_for_args(&args))
            .or_else(|| {
                state
                    .latest_snapshot_for_window(None, None)
                    .and_then(|s| Some((s.pid?, s.window_id?)))
            })
        {
            let obs_args = observe_read_args(&args, pid, wid);
            // Observer path: this read bypasses `wait_scroll`'s
            // `internal_read`, so it needs the same holder gate — on
            // the native surface a read during user takeover must not
            // execute (it would clear the fresh-read lock). The relay
            // invoker passes reads through (`get_window_state` is not
            // a mutation there), so relay behavior is unchanged.
            if invoker.check_takeover("get_window_state").is_none() {
                if let Ok(obs_res) =
                    execute_get_window_state(state, invoker, obs_args, strip_injected_elements)
                        .await
                {
                    if !is_error_result(&obs_res) {
                        obs_text = Some(result_text_joined(&obs_res));
                        obs_sc = obs_res.get("structuredContent").cloned();
                        // Screenshot block (only present when
                        // observe_screenshot requested one) rides along
                        // so the batch result carries the image, not
                        // just the tree text — bounded to at most one
                        // block within the base64 size cap.
                        if let Some(content) = obs_res.get("content").and_then(Value::as_array) {
                            obs_images = collect_observe_images(content);
                        }
                    }
                }
            }
        }
    }

    // `partial` follows the FIRED count: a batch whose steps were all refused
    // advanced nothing, so its remaining plan did not run either.
    let partial = executed < total_expanded;
    let mut summary = format!(
        "batch_actions: {executed}/{total_expanded} action(s) executed{}{}{}.",
        if failed {
            format!(
                " (stopped/failed: {})",
                failure_reason.as_deref().unwrap_or("error")
            )
        } else {
            String::new()
        },
        // Refused steps are reported apart from the fired ones: they are not
        // actions that ran, and `executed` must not claim they were.
        if rejected > 0 {
            format!(" (rejected before firing: {rejected})")
        } else {
            String::new()
        },
        if partial {
            " — partial: the remaining action(s) did not run, so the picture is only partly advanced; re-read the state before continuing"
        } else {
            ""
        }
    );
    if let Some(obs) = obs_text {
        summary.push_str("\n\n[observe_after]\n");
        summary.push_str(&obs);
    }

    let mut structured = json!({
        "executed": executed,
        "rejected": rejected,
        "planned": total_expanded,
        "failed": failed,
        "partial": partial,
        "results": step_reports,
    });
    // Only the between-step predicate sets these: it is the one stop that is
    // a claim about the world (the plan's assumptions broke) rather than a
    // verdict about a step that did run.
    if let Some(step) = aborted_at_step {
        structured["aborted_at_step"] = json!(step);
    }
    if let Some(reason) = abort_reason {
        structured["abort_reason"] = json!(reason);
    }
    if let Some(obs) = obs_sc {
        if let Some(rev) = obs.get("ui_tree_revision").cloned() {
            structured["ui_tree_revision"] = rev;
        }
        structured["observation"] = obs;
        // Explicit marker for the dispatch gate: this batch already ended
        // with its own full read, so the gate's per-mutation post-read must
        // NOT walk the tree again (two walks per batch would otherwise
        // happen back to back). Only a truthful observation sets it.
        structured["observed"] = json!(true);
    }

    let mut content = vec![json!({ "type": "text", "text": summary })];
    content.extend(obs_images);
    Ok(json!({
        "content": content,
        "structuredContent": structured,
        "isError": failed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observe_read_args_maps_observe_screenshot_to_include_screenshot() {
        let on = observe_read_args(
            &json!({ "observe_screenshot": true, "session": "s1" }),
            7700,
            132144,
        );
        assert_eq!(on["include_screenshot"], true);
        assert_eq!(on["content_only"], true);
        assert_eq!(on["pid"], 7700);
        assert_eq!(on["window_id"], 132144);
        assert_eq!(on["session"], "s1");

        let off = observe_read_args(&json!({ "observe_screenshot": false }), 7700, 132144);
        assert_eq!(off["include_screenshot"], false);
        assert!(off.get("session").is_none());

        // Absent flag keeps the historical screenshot-free default.
        let absent = observe_read_args(&json!({}), 7700, 132144);
        assert_eq!(absent["include_screenshot"], false);
        assert_eq!(absent["content_only"], true);
    }

    #[test]
    fn collect_observe_images_keeps_at_most_one_block_within_the_cap() {
        let small = |data: &str| json!({ "type": "image", "data": data, "mimeType": "image/png" });
        let text = json!({ "type": "text", "text": "tree" });

        // Two image blocks: only the first is kept.
        let two = vec![text.clone(), small("AAAA"), small("BBBB")];
        let kept = collect_observe_images(&two);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["data"], "AAAA");

        // Exactly at the cap: kept. One char over: dropped entirely.
        let at_cap = "A".repeat(MAX_OBSERVE_IMAGE_BASE64_CHARS);
        assert_eq!(collect_observe_images(&[small(&at_cap)]).len(), 1);
        let over_cap = "A".repeat(MAX_OBSERVE_IMAGE_BASE64_CHARS + 1);
        assert!(collect_observe_images(&[small(&over_cap)]).is_empty());

        // No image blocks: empty.
        assert!(collect_observe_images(&[text]).is_empty());
    }

    /// (M2) The predicate must read the same `list_windows` shapes its sibling
    /// light probe reads — same id aliases, same int-or-string numerics — or
    /// it would judge a payload it did not actually understand.
    #[test]
    fn batch_window_probe_reads_the_aliases_the_sibling_probe_reads() {
        for entry in [
            json!({ "window_id": 42, "pid": 7 }),
            json!({ "windowId": 42, "pid": 7 }),
            json!({ "hwnd": 42, "pid": 7 }),
            json!({ "hwmd": 42, "pid": 7 }),
            json!({ "hwnd": "42", "pid": 7 }),
            json!({ "window_id": 42u64, "pid": 7 }),
        ] {
            let payload = json!({ "structuredContent": { "windows": [entry.clone()] } });
            assert!(
                matches!(
                    batch_window_probe(&payload, 7, 42),
                    BatchWindowProbe::Present { .. }
                ),
                "{entry}"
            );
        }
        // `0` is never a window, and an entry without an id is not a per-window
        // record: both stay unreadable, so neither can read as "closed".
        let zero = json!({ "structuredContent": { "windows": [{ "window_id": 0, "pid": 7 }] } });
        assert!(matches!(
            batch_window_probe(&zero, 7, 42),
            BatchWindowProbe::Unreliable
        ));
        let idless = json!({ "structuredContent": { "windows": [{ "pid": 7, "title": "Edge" }] } });
        assert!(matches!(
            batch_window_probe(&idless, 7, 42),
            BatchWindowProbe::Unreliable
        ));
    }

    /// Fake invoker recording forwarded calls and published captions
    /// (`MockDriver` pattern from `tests.rs`, local to this module).
    #[derive(Default)]
    struct CaptionCapture {
        calls: std::sync::Arc<std::sync::Mutex<Vec<(String, Value)>>>,
        captions: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl CaptionCapture {
        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }

        fn captions(&self) -> Vec<String> {
            self.captions.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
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
    async fn batch_publishes_step_captions_after_guards_and_finishes_at_end() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let res = execute_batch_actions(
            &mut state,
            &mut invoker,
            json!({
                "delay_ms": 0,
                "steps": [
                    { "tool": "click", "args": { "x": 1, "y": 2 }, "caption": "Opening the menu" },
                    { "tool": "scroll", "args": { "direction": "down", "caption": "leaked" }, "caption": "Scrolling down" }
                ]
            }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false, "{res}");
        assert_eq!(
            invoker.captions(),
            vec![
                "Opening the menu".to_string(),
                "Scrolling down".to_string(),
                "".to_string()
            ],
            "each step caption publishes once, then the batch finish"
        );
        let calls = invoker.calls();
        assert_eq!(calls.len(), 2);
        for (tool, args) in &calls {
            assert!(
                args.get("caption").is_none(),
                "{tool}: the driver must never see `caption`: {args}"
            );
        }
    }

    #[tokio::test]
    async fn batch_step_risk_claim_is_stripped_before_the_driver_call() {
        // `risk` is KumoBot's approval claim, read by the gate from the
        // caller's own arguments; a step's copy must not reach the driver
        // (a strict input schema may reject the unknown key). The top-level
        // claim stays where the gate reads it: this executor never rewrites
        // the caller's arguments.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let root = json!({
            "delay_ms": 0,
            "risk": "high",
            "steps": [
                { "tool": "click", "args": { "x": 1, "y": 2, "risk": "low" } },
                { "tool": "scroll", "args": { "direction": "down" } }
            ]
        });
        let res = execute_batch_actions(&mut state, &mut invoker, root.clone(), false)
            .await
            .unwrap();
        assert_eq!(res["isError"], false, "{res}");
        let calls = invoker.calls();
        assert_eq!(calls.len(), 2);
        for (tool, args) in &calls {
            assert!(
                args.get("risk").is_none(),
                "{tool}: the driver must never see the step's `risk` claim: {args}"
            );
        }
        assert_eq!(calls[0].1["x"], 1, "other step args are untouched");
        assert_eq!(
            calls[1].1["direction"], "down",
            "the step without a claim keeps its own args"
        );
        // The caller's arguments — the copy the gate and the audit row read
        // — are not mutated by the executor.
        assert_eq!(root["risk"], "high");
        assert_eq!(root["steps"][0]["args"]["risk"], "low");
    }

    #[tokio::test]
    async fn batch_refused_step_publishes_no_caption_but_still_finishes() {
        // Coordinate-targeted `type_text` is refused by the form-safety
        // guard: its caption must never publish, but the batch-end finish
        // still fires so no earlier caption can linger.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let res = execute_batch_actions(
            &mut state,
            &mut invoker,
            json!({
                "delay_ms": 0,
                "steps": [
                    { "tool": "type_text", "args": { "x": 1, "y": 2, "text": "hi" }, "caption": "Typing hello" }
                ]
            }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true, "{res}");
        assert_eq!(invoker.captions(), vec!["".to_string()]);
        assert!(invoker.calls().is_empty());
    }

    #[tokio::test]
    async fn batch_rejects_non_string_caption() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut invoker = CaptionCapture::default();
        let res = execute_batch_actions(
            &mut state,
            &mut invoker,
            json!({
                "steps": [
                    { "tool": "click", "args": {}, "caption": 42 }
                ]
            }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true, "{res}");
        assert!(
            res["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("invalid `caption`"),
            "{res}"
        );
        assert!(invoker.captions().is_empty());
        assert!(invoker.calls().is_empty());
    }
}
