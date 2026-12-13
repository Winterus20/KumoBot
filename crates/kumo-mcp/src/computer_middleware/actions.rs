//! Action-execution paths for `computer-` middleware: foreground recovery,
//! `scroll` repeat/fallback, and KumoBot-gated `batch_actions`.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{json, Map, Value};

use super::visibility::{check_click_offscreen, execute_get_window_state};
use super::{
    explicit_foreground_requested, is_background_unavailable, is_error_result,
    is_foreground_unavailable, is_sensitive_form_element, result_text_joined,
    rewrite_result_revisions, tool_error_payload, translate_outgoing_revision,
    ComputerMiddlewareState, RawDriverInvoker, BATCH_ALLOWED_TOOLS, DEFAULT_BATCH_STEP_DELAY_MS,
    DEFAULT_SCROLL_REPEAT_DELAY_MS, FOREGROUND_RETRY_SETTLE_MS, MAX_BATCH_EXPANDED_ACTIONS,
    MAX_BATCH_STEPS, MAX_REPEAT_COUNT, MAX_STEP_DELAY_MS,
};

pub(super) async fn invoke_with_foreground_recovery(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    tool_name: &str,
    args: Value,
) -> Result<Value, String> {
    let fg_requested = explicit_foreground_requested(&args);
    let mut forwarded = args.clone();
    translate_outgoing_revision(state, &mut forwarded);

    let mut result = invoker.invoke_raw(tool_name, forwarded.clone()).await?;
    if fg_requested && is_foreground_unavailable(&result) {
        if let Some(refusal) = invoker.check_takeover(tool_name) {
            return Ok(tool_error_payload(refusal, None));
        }
        if let Some((pid, window_id)) = state.resolve_window_for_args(&args) {
            let mut btf_args = Map::new();
            btf_args.insert("pid".to_string(), json!(pid));
            btf_args.insert("window_id".to_string(), json!(window_id));
            if let Some(session) = args.get("session").cloned() {
                btf_args.insert("session".to_string(), session);
            }
            let _ = invoker
                .invoke_raw("bring_to_front", Value::Object(btf_args))
                .await;
            tokio::time::sleep(Duration::from_millis(FOREGROUND_RETRY_SETTLE_MS)).await;
            if let Some(refusal) = invoker.check_takeover(tool_name) {
                return Ok(tool_error_payload(refusal, None));
            }
            result = invoker.invoke_raw(tool_name, forwarded).await?;
        }
        if is_foreground_unavailable(&result) {
            append_foreground_collision_hint(state, &args, &mut result);
        }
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
        state.resolve_window_for_args(args),
        args.get("y").and_then(Value::as_f64),
    ) {
        state
            .latest_snapshot_for_window(Some(pid), Some(wid))
            .and_then(|snap| snap.window_bounds)
            .is_some_and(|wb| y >= wb.h - 120.0)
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

        if foreground_fallback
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

fn check_batch_form_safety(
    state: &ComputerMiddlewareState,
    tool_name: &str,
    args: &Value,
) -> Option<Value> {
    if !matches!(tool_name, "type_text" | "set_value") {
        return None;
    }
    let Some(token) = args.get("element_token").and_then(Value::as_str) else {
        return Some(tool_error_payload(
            "refused: coordinate-targeted text writes are not allowed in batch_actions (supply element_token)".to_string(),
            Some(json!({ "status": "refused", "error_code": "coordinate_write_refused" })),
        ));
    };
    let Some((_, elem)) = state.element_for_token(token) else {
        return Some(tool_error_payload(
            format!("refused: element metadata not found for token '{token}'; read get_window_state first"),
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
}

/// Build the internal `get_window_state` arguments for a batch's
/// `observe_after` read. `include_screenshot` follows the caller's
/// `observe_screenshot` flag (absent/non-boolean ⇒ `false`, the historical
/// screenshot-free default); `session` passes through when the batch set one.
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
    let observe_after = root
        .get("observe_after")
        .and_then(Value::as_bool)
        .unwrap_or(false);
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
        let step_args = step_obj.get("args").cloned().unwrap_or_else(|| json!({}));
        if !step_args.is_object() {
            return Ok(tool_error_payload(
                format!("step {} `args` must be a JSON object", idx + 1),
                None,
            ));
        }
        parsed_steps.push(ParsedBatchStep {
            tool: tool.to_string(),
            args: step_args,
            repeat,
            delay_ms: step_delay,
        });
    }

    let mut step_reports = Vec::with_capacity(total_expanded);
    let mut executed = 0usize;
    let mut failed = false;
    let mut failure_reason: Option<String> = None;
    let mut last_window: Option<(u32, i64)> = None;
    let mut escalated_windows: HashSet<(u32, i64)> = HashSet::new();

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
            if let Some(win) = state.resolve_window_for_args(&eff_val) {
                last_window = Some(win);
            }

            if let Some(err_res) = check_batch_form_safety(state, &step.tool, &eff_val) {
                let err_txt = result_text_joined(&err_res);
                failed = true;
                failure_reason = Some(err_txt.clone());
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
                executed += 1;
                continue;
            }

            if let Some(err_res) = check_click_offscreen(state, &step.tool, &eff_val) {
                let err_txt = result_text_joined(&err_res);
                failed = true;
                failure_reason = Some(err_txt.clone());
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
                executed += 1;
                continue;
            }

            let mut call_args = eff_val;
            if let Some(win) = state.resolve_window_for_args(&call_args) {
                if escalated_windows.contains(&win)
                    && call_args.get("delivery_mode").is_none()
                    && matches!(
                        step.tool.as_str(),
                        "click" | "double_click" | "right_click" | "drag" | "scroll"
                    )
                {
                    if let Some(obj) = call_args.as_object_mut() {
                        obj.insert("delivery_mode".to_string(), json!("foreground"));
                    }
                }
            }

            let mut res =
                invoke_with_foreground_recovery(state, invoker, &step.tool, call_args.clone())
                    .await?;

            if foreground_fallback
                && !explicit_foreground_requested(&call_args)
                && is_background_unavailable(&res)
            {
                let mut fg_args = call_args;
                if let Some(obj) = fg_args.as_object_mut() {
                    obj.insert("delivery_mode".to_string(), json!("foreground"));
                }
                if let Some(win) = state.resolve_window_for_args(&fg_args) {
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

            if executed < total_expanded && step.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(step.delay_ms)).await;
            }
        }
    }

    let mut obs_text: Option<String> = None;
    let mut obs_sc: Option<Value> = None;
    let mut obs_images: Vec<Value> = Vec::new();
    if observe_after {
        if let Some((pid, wid)) = last_window
            .or_else(|| state.resolve_window_for_args(&args))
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

    let mut summary = format!(
        "batch_actions: {executed}/{total_expanded} action(s) executed{}.",
        if failed {
            format!(
                " (stopped/failed: {})",
                failure_reason.as_deref().unwrap_or("error")
            )
        } else {
            String::new()
        }
    );
    if let Some(obs) = obs_text {
        summary.push_str("\n\n[observe_after]\n");
        summary.push_str(&obs);
    }

    let mut structured = json!({
        "executed": executed,
        "planned": total_expanded,
        "failed": failed,
        "results": step_reports,
    });
    if let Some(obs) = obs_sc {
        if let Some(rev) = obs.get("ui_tree_revision").cloned() {
            structured["ui_tree_revision"] = rev;
        }
        structured["observation"] = obs;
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
}
