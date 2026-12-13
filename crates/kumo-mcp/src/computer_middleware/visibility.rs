//! Viewport / chrome-overlap classification, `content_only` projection,
//! `get_window_state` caching, and pre-click offscreen refusal.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::{
    is_error_result, rewrite_result_revisions, tool_error_payload, CachedElement, CachedSnapshot,
    ComputerMiddlewareState, OffscreenReason, RawDriverInvoker, Rect, CONTENT_ONLY_EXTRA_ELEMENTS,
    CONTENT_ONLY_MIN_MAX_ELEMENTS, CONTENT_ONLY_MIN_TIMEOUT_MS, MAX_DRIVER_ELEMENTS,
};

/// Classify a web element's bounding rectangle against the `Document` viewport
/// and optional outer window bounds.
pub fn classify_web_element_visibility(
    elem: Rect,
    doc: Rect,
    win: Option<Rect>,
) -> Option<OffscreenReason> {
    if elem.w <= 0.0 || elem.h <= 0.0 {
        return Some(OffscreenReason::ZeroSize);
    }
    let (cx, cy) = elem.center();
    if cy < doc.y {
        return Some(OffscreenReason::ObscuredByChrome);
    }
    if cy >= doc.y + doc.h {
        return Some(OffscreenReason::BelowViewport);
    }
    if cx < doc.x {
        return Some(OffscreenReason::LeftOfViewport);
    }
    if cx >= doc.x + doc.w {
        return Some(OffscreenReason::RightOfViewport);
    }
    if let Some(wb) = win {
        if cx < wb.x || cx >= wb.x + wb.w || cy < wb.y || cy >= wb.y + wb.h {
            return Some(OffscreenReason::OutsideWindow);
        }
    }
    None
}

fn is_document_role(role: &str) -> bool {
    matches!(
        role.trim().to_ascii_lowercase().as_str(),
        "document" | "rootwebarea" | "webarea"
    )
}

fn extract_document_nodes(elements: &[Value]) -> (Option<Rect>, HashSet<u64>, HashSet<u64>) {
    let mut doc_indices = HashSet::new();
    let mut best_doc: Option<(f64, Rect)> = None;
    let mut parent_map: HashMap<u64, u64> = HashMap::new();

    for elem in elements {
        let idx = elem.get("element_index").and_then(Value::as_u64);
        if let (Some(i), Some(p)) = (idx, elem.get("parent_index").and_then(Value::as_u64)) {
            parent_map.insert(i, p);
        }
        let role = elem.get("role").and_then(Value::as_str).unwrap_or("");
        if is_document_role(role) {
            if let Some(i) = idx {
                doc_indices.insert(i);
            }
            if let Some(rect) = elem.get("frame").and_then(Rect::from_value) {
                let area = rect.area();
                if area > 0.0 && best_doc.is_none_or(|(best_area, _)| area > best_area) {
                    best_doc = Some((area, rect));
                }
            }
        }
    }

    let mut web_indices = HashSet::new();
    for elem in elements {
        let Some(idx) = elem.get("element_index").and_then(Value::as_u64) else {
            continue;
        };
        if doc_indices.contains(&idx) {
            continue;
        }
        let explicit_web = elem
            .get("in_web_content")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if explicit_web {
            web_indices.insert(idx);
            continue;
        }
        if !doc_indices.is_empty() {
            let mut cur = idx;
            for _ in 0..64 {
                let Some(&parent) = parent_map.get(&cur) else {
                    break;
                };
                if doc_indices.contains(&parent) {
                    web_indices.insert(idx);
                    break;
                }
                if parent == cur {
                    break;
                }
                cur = parent;
            }
        }
    }

    (best_doc.map(|(_, rect)| rect), doc_indices, web_indices)
}

/// Parse `[N]` index from a `tree_markdown` tree line such as
/// `                    - [47] Document ...`.
fn parse_markdown_element_index(line: &str) -> Option<(usize, u64)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let after_dash = trimmed.strip_prefix("- [")?;
    let end = after_dash.find(']')?;
    let idx = after_dash[..end].parse::<u64>().ok()?;
    Some((indent, idx))
}

fn is_markdown_tree_line(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("- ") {
        Some(line.len() - trimmed.len())
    } else {
        None
    }
}

/// Annotate `[offscreen:<tag>]` markers on `tree_markdown` lines and optionally
/// project to `Document` web content (`content_only`) or drop offscreen rows
/// (`exclude_offscreen`).
pub fn annotate_and_project_markdown(
    md: &str,
    snapshot: &CachedSnapshot,
    content_only: bool,
    exclude_offscreen: bool,
    max_elements: Option<usize>,
) -> String {
    let lines: Vec<&str> = md.lines().collect();
    if lines.is_empty() {
        return md.to_string();
    }

    let has_doc = !snapshot.doc_indices.is_empty();
    let mut headers: Vec<String> = Vec::new();
    let mut tree_out: Vec<String> = Vec::new();
    let mut in_tree = false;
    let mut doc_indent: Option<usize> = None;
    let mut skipped_chrome = 0usize;
    let mut hidden_offscreen = 0usize;
    let mut kept_elements = 0usize;
    let mut truncated_by_cap = false;
    let mut last_line_kept = false;

    for line in lines {
        let tree_indent = is_markdown_tree_line(line);
        if !in_tree {
            if tree_indent.is_some() {
                in_tree = true;
            } else {
                headers.push(line.to_string());
                continue;
            }
        }

        let Some(indent) = tree_indent else {
            if last_line_kept || !(content_only && has_doc || exclude_offscreen) {
                tree_out.push(line.to_string());
            }
            continue;
        };

        let parsed = parse_markdown_element_index(line);
        let idx_opt = parsed.map(|(_, idx)| idx);

        if let Some(idx) = idx_opt {
            if snapshot.doc_indices.contains(&idx) {
                doc_indent = Some(indent);
            } else if let Some(d_indent) = doc_indent {
                if indent <= d_indent {
                    doc_indent = None;
                }
            }
        } else if let Some(d_indent) = doc_indent {
            if indent <= d_indent {
                doc_indent = None;
            }
        }

        let in_doc_subtree = idx_opt.is_some_and(|idx| {
            snapshot.doc_indices.contains(&idx) || snapshot.web_indices.contains(&idx)
        }) || doc_indent.is_some();

        if content_only && has_doc && !in_doc_subtree {
            skipped_chrome += 1;
            last_line_kept = false;
            continue;
        }

        let offscreen = idx_opt.and_then(|idx| snapshot.index_to_offscreen.get(&idx).copied());
        if exclude_offscreen
            && offscreen.is_some()
            && !idx_opt.is_some_and(|i| snapshot.doc_indices.contains(&i))
        {
            hidden_offscreen += 1;
            last_line_kept = false;
            continue;
        }

        if content_only && has_doc {
            if let Some(cap) = max_elements {
                if idx_opt.is_some() && kept_elements >= cap {
                    truncated_by_cap = true;
                    last_line_kept = false;
                    continue;
                }
            }
        }

        if idx_opt.is_some() {
            kept_elements += 1;
        }
        last_line_kept = true;

        if let Some(reason) = offscreen {
            tree_out.push(format!("{line} [offscreen:{}]", reason.tag()));
        } else {
            tree_out.push(line.to_string());
        }
    }

    if content_only {
        if has_doc {
            let vp = snapshot
                .document_frame
                .map(|r| {
                    format!(
                        "{}x{}@{},{}",
                        r.w as i64, r.h as i64, r.x as i64, r.y as i64
                    )
                })
                .unwrap_or_else(|| "unknown".to_string());
            let mut note = format!(
                "[content_only: projected to Document viewport ({vp}), skipped {skipped_chrome} browser-chrome node(s)"
            );
            if hidden_offscreen > 0 {
                note.push_str(&format!(", excluded {hidden_offscreen} offscreen node(s)"));
            }
            if truncated_by_cap {
                note.push_str(", capped at max_elements");
            }
            note.push(']');
            headers.push(note);
        } else if in_tree {
            headers.push(
                "[content_only: no web Document (RootWebArea) found in walked window; returning full window tree]"
                    .to_string(),
            );
        }
    } else if exclude_offscreen && hidden_offscreen > 0 {
        headers.push(format!(
            "[exclude_offscreen: omitted {hidden_offscreen} offscreen web element(s)]"
        ));
    }

    let mut combined = headers;
    combined.extend(tree_out);
    combined.join("\n")
}

pub(super) fn check_click_offscreen(
    state: &ComputerMiddlewareState,
    tool_name: &str,
    args: &Value,
) -> Option<Value> {
    if !matches!(tool_name, "click" | "double_click" | "right_click") {
        return None;
    }
    let token = args.get("element_token").and_then(Value::as_str)?;
    let (snap, elem) = state.element_for_token(token)?;
    let reason = elem.offscreen?;
    let elem_frame = elem.frame.map(Rect::to_json).unwrap_or(Value::Null);
    let vp_frame = snap
        .document_frame
        .or(snap.window_bounds)
        .map(Rect::to_json)
        .unwrap_or(Value::Null);
    let scroll_hint = match reason.suggested_scroll() {
        Some(dir) => format!(
            " Scroll {dir} (`scroll` with `direction: \"{dir}\"`) and re-read `get_window_state` before clicking."
        ),
        None => " Re-read `get_window_state` and pick an on-screen target.".to_string(),
    };
    let label = elem.label.as_deref().unwrap_or("");
    let msg = format!(
        "{}: element '{}' ({} {:?}) is {} (element_frame={}, viewport_frame={}).{}",
        reason.code(),
        token,
        elem.role,
        label,
        reason.tag(),
        elem_frame,
        vp_frame,
        scroll_hint
    );
    let structured = json!({
        "status": "refused",
        "error_code": reason.code(),
        "reason": reason.tag(),
        "element_token": token,
        "element_frame": elem_frame,
        "viewport_frame": vp_frame,
        "suggested_scroll": reason.suggested_scroll(),
    });
    Some(tool_error_payload(msg, Some(structured)))
}

pub(super) async fn execute_get_window_state(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    let mut forwarded = args.as_object().cloned().unwrap_or_default();
    let content_only = forwarded
        .remove("content_only")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let exclude_offscreen = forwarded
        .remove("exclude_offscreen")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let include_tree = forwarded
        .get("include_accessibility_tree")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let requested_tree_format = forwarded
        .get("tree_format")
        .and_then(Value::as_str)
        .unwrap_or("markdown")
        .to_string();
    let requested_max_elements = forwarded
        .get("max_elements")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let full_output = forwarded
        .get("full_output")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if include_tree && !full_output {
        forwarded.insert("tree_format".to_string(), json!("both"));
    }
    if content_only && include_tree {
        let boosted_max = forwarded
            .get("max_elements")
            .and_then(Value::as_u64)
            .unwrap_or(250)
            .saturating_add(CONTENT_ONLY_EXTRA_ELEMENTS)
            .clamp(CONTENT_ONLY_MIN_MAX_ELEMENTS, MAX_DRIVER_ELEMENTS);
        forwarded.insert("max_elements".to_string(), json!(boosted_max));
        let cur_timeout = forwarded
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(1000);
        if cur_timeout < CONTENT_ONLY_MIN_TIMEOUT_MS {
            forwarded.insert("timeout_ms".to_string(), json!(CONTENT_ONLY_MIN_TIMEOUT_MS));
        }
    } else if forwarded.contains_key("query") {
        let cur_timeout = forwarded
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(1000);
        if cur_timeout < CONTENT_ONLY_MIN_TIMEOUT_MS {
            forwarded.insert("timeout_ms".to_string(), json!(CONTENT_ONLY_MIN_TIMEOUT_MS));
        }
    }

    let mut result = invoker
        .invoke_raw("get_window_state", Value::Object(forwarded))
        .await?;

    if is_error_result(&result) {
        rewrite_result_revisions(state, &mut result);
        return Ok(result);
    }

    let mut cached_snapshot: Option<CachedSnapshot> = None;
    let mut small_rev_opt: Option<u64> = None;

    if let Some(sc) = result
        .get_mut("structuredContent")
        .and_then(Value::as_object_mut)
    {
        let pid = sc
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let wid = sc.get("window_id").and_then(Value::as_i64);
        let raw_rev = sc.get("ui_tree_revision").and_then(Value::as_u64);
        if let (Some(pid), Some(wid), Some(raw_rev)) = (pid, wid, raw_rev) {
            let small = state.record_raw_revision(pid, wid, raw_rev);
            small_rev_opt = Some(small);
            sc.insert("ui_tree_revision".to_string(), json!(small));
        }

        let window_bounds = sc.get("window_bounds").and_then(Rect::from_value);
        let snapshot_id = sc
            .get("snapshot_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        let mut parsed_elements: Option<(CachedSnapshot, Option<usize>, bool, Option<Rect>)> = None;
        if let Some(elements_arr) = sc.get_mut("elements").and_then(Value::as_array_mut) {
            let (doc_frame, doc_indices, web_indices) = extract_document_nodes(elements_arr);
            let mut elem_map = HashMap::with_capacity(elements_arr.len());
            let mut index_to_offscreen = HashMap::new();

            for elem in elements_arr.iter_mut() {
                let Some(token) = elem
                    .get("element_token")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                else {
                    continue;
                };
                let elem_index = elem.get("element_index").and_then(Value::as_u64);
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
                let is_password = elem
                    .get("is_password")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let is_doc = elem_index.is_some_and(|i| doc_indices.contains(&i));
                let in_web_content = !is_doc
                    && (elem
                        .get("in_web_content")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        || elem_index.is_some_and(|i| web_indices.contains(&i)));

                let offscreen = if in_web_content {
                    match (frame, doc_frame) {
                        (Some(ef), Some(df)) => {
                            classify_web_element_visibility(ef, df, window_bounds)
                        }
                        _ => None,
                    }
                } else {
                    None
                };

                if let Some(reason) = offscreen {
                    if let Some(idx) = elem_index {
                        index_to_offscreen.insert(idx, reason);
                    }
                    if let Some(obj) = elem.as_object_mut() {
                        obj.insert("offscreen".to_string(), json!(reason.tag()));
                        obj.insert("offscreen_code".to_string(), json!(reason.code()));
                    }
                }

                elem_map.insert(
                    token.clone(),
                    CachedElement {
                        element_token: token,
                        element_index: elem_index,
                        role,
                        label,
                        frame,
                        in_web_content,
                        is_password,
                        offscreen,
                    },
                );
            }

            let snap = CachedSnapshot {
                snapshot_id: snapshot_id.clone(),
                pid,
                window_id: wid,
                window_bounds,
                document_frame: doc_frame,
                doc_indices: doc_indices.clone(),
                web_indices: web_indices.clone(),
                index_to_offscreen: index_to_offscreen.clone(),
                elements: elem_map,
            };

            let has_doc = !doc_indices.is_empty();
            let filtered_count = if (content_only && has_doc) || exclude_offscreen {
                elements_arr.retain(|elem| {
                    let idx = elem.get("element_index").and_then(Value::as_u64);
                    let is_doc = idx.is_some_and(|i| doc_indices.contains(&i));
                    if content_only && has_doc {
                        let in_web = is_doc
                            || idx.is_some_and(|i| web_indices.contains(&i))
                            || elem
                                .get("in_web_content")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                        if !in_web {
                            return false;
                        }
                    }
                    if exclude_offscreen && !is_doc {
                        if let Some(i) = idx {
                            if index_to_offscreen.contains_key(&i) {
                                return false;
                            }
                        }
                    }
                    true
                });
                if content_only && has_doc {
                    if let Some(cap) = requested_max_elements {
                        elements_arr.truncate(cap);
                    }
                }
                Some(elements_arr.len())
            } else {
                None
            };
            parsed_elements = Some((snap, filtered_count, has_doc, doc_frame));
        }

        if let Some((snap, filtered_count, has_doc, doc_frame)) = parsed_elements {
            if let Some(count) = filtered_count {
                sc.insert("returned_element_count".to_string(), json!(count));
                sc.insert("element_count".to_string(), json!(count));
            }
            if content_only && has_doc {
                sc.insert("content_only_applied".to_string(), json!(true));
                if let Some(df) = doc_frame {
                    sc.insert("document_viewport".to_string(), df.to_json());
                }
            }
            if let Some(md) = sc
                .get("tree_markdown")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                let rewritten_md = state.rewrite_raw_revisions_in_text(&md);
                let projected_md = annotate_and_project_markdown(
                    &rewritten_md,
                    &snap,
                    content_only,
                    exclude_offscreen,
                    requested_max_elements,
                );
                sc.insert("tree_markdown".to_string(), json!(projected_md));
            }
            cached_snapshot = Some(snap);
        } else if !snapshot_id.is_empty() {
            cached_snapshot = Some(CachedSnapshot {
                snapshot_id,
                pid,
                window_id: wid,
                window_bounds,
                document_frame: None,
                doc_indices: HashSet::new(),
                web_indices: HashSet::new(),
                index_to_offscreen: HashMap::new(),
                elements: HashMap::new(),
            });
        }

        if strip_injected_elements && !full_output && requested_tree_format == "markdown" {
            sc.remove("elements");
            sc.remove("observations");
            sc.insert("tree_format".to_string(), json!("markdown"));
        }
    }

    if let Some(snap) = cached_snapshot.as_ref() {
        if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
            for item in content {
                if let Some(text) = item.get("text").and_then(Value::as_str).map(str::to_string) {
                    let rewritten = state.rewrite_raw_revisions_in_text(&text);
                    let projected = if include_tree && (requested_tree_format != "elements") {
                        annotate_and_project_markdown(
                            &rewritten,
                            snap,
                            content_only,
                            exclude_offscreen,
                            requested_max_elements,
                        )
                    } else {
                        rewritten
                    };
                    item["text"] = Value::String(projected);
                }
            }
        }
    } else {
        rewrite_result_revisions(state, &mut result);
    }

    if let Some(snap) = cached_snapshot {
        state.push_snapshot(snap);
    }

    if let Some(small) = small_rev_opt {
        if let Some(state_obj) = result
            .get_mut("structuredContent")
            .and_then(|s| s.get_mut("state"))
            .and_then(Value::as_object_mut)
        {
            state_obj.insert("ui_tree_revision".to_string(), json!(small));
        }
    }

    Ok(result)
}
