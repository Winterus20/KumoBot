//! Viewport / chrome-overlap classification, `content_only` projection,
//! `get_window_state` caching, and pre-click offscreen refusal.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use super::win_focus;
use super::{
    apply_screenshot_bounds, is_error_result, rewrite_result_revisions, tool_error_payload,
    CachedElement, CachedSnapshot, ComputerMiddlewareState, OffscreenReason, RawDriverInvoker,
    Rect, CONTENT_ONLY_EXTRA_ELEMENTS, CONTENT_ONLY_MIN_MAX_ELEMENTS,
    CONTENT_ONLY_MIN_TIMEOUT_MS, MAX_DRIVER_ELEMENTS,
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

/// Basic geometry visibility check for non-web native UIA elements.
pub fn classify_native_element_visibility(
    elem: Rect,
    win: Option<Rect>,
    role: &str,
) -> Option<OffscreenReason> {
    if elem.w <= 0.0 || elem.h <= 0.0 {
        return Some(OffscreenReason::ZeroSize);
    }
    if !matches!(normalize_element_role(role).as_str(), "menu" | "menuitem") {
        if let Some(wb) = win {
            if wb.w > 0.0 && wb.h > 0.0 {
                let (cx, cy) = elem.center();
                if cx < wb.x || cx >= wb.x + wb.w || cy < wb.y || cy >= wb.y + wb.h {
                    return Some(OffscreenReason::OutsideWindow);
                }
            }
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
    if let Some((indent, _)) = parse_markdown_element_index(line) {
        return Some(indent);
    }
    let trimmed = line.trim_start();
    let after_dash = trimmed.strip_prefix("- ")?;
    let indent = line.len() - trimmed.len();
    // Unindexed tree rows (such as `- Window "Edge"`) start with a
    // PascalCase UIA role token (ASCII uppercase initial, alphanumeric or
    // `_` only), optionally followed by whitespace + `"label"`, `[attrs]`,
    // `actions=`, or `value=`. Indented markdown list continuations inside
    // multi-line node labels (e.g. `- item`, `- foo bar`, `- 1. step`)
    // fail this check instead of masquerading as tree nodes.
    let (role, rest) = match after_dash.find(char::is_whitespace) {
        Some(pos) => (&after_dash[..pos], after_dash[pos..].trim_start()),
        None => (after_dash, ""),
    };
    let mut chars = role.chars();
    let first = chars.next()?;
    if !first.is_ascii_uppercase() || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    if !rest.is_empty()
        && !rest.starts_with('"')
        && !rest.starts_with('[')
        && !rest.starts_with("actions=")
        && !rest.starts_with("value=")
    {
        return None;
    }
    Some(indent)
}

fn normalize_element_role(role: &str) -> String {
    role.trim()
        .trim_matches('"')
        .to_ascii_lowercase()
        .replace(['_', '-'], "")
}

fn is_menu_item_role(role: &str) -> bool {
    normalize_element_role(role) == "menuitem"
}

/// Maximum accepted `capture_id` length (characters). Real ids look
/// like `capture_<32 hex>_<16 digits>` (~57 chars); 128 leaves headroom
/// without letting a hostile/driver-supplied value flood the header.
pub(super) const MAX_CAPTURE_ID_LEN: usize = 128;

/// A capture id is only ever *injected* into the tree header when it is
/// a single token of `[A-Za-z0-9._-]`. Anything with whitespace,
/// newlines or other punctuation could forge extra header fields
/// (e.g. a fake `snapshot_id=`/`ui_tree_revision=`), so it is rejected
/// outright: not injected, and structured content is left untouched.
pub(super) fn is_valid_capture_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CAPTURE_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn structured_id_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if is_valid_capture_id(trimmed) {
                Some(trimmed.to_string())
            } else {
                None
            }
        }
        Value::Number(n) => n
            .as_u64()
            .map(|v| v.to_string())
            .or_else(|| n.as_i64().map(|v| v.to_string())),
        _ => None,
    }
}

/// Read the driver's capture identifier from `structuredContent`. The
/// in-repo fixtures carry no capture field, so accept the snake_case name
/// plus camelCase variants (top-level first, then nested `state`) without
/// mutating structured output.
fn capture_id_from_map(sc: &Map<String, Value>) -> Option<String> {
    for key in ["capture_id", "captureId", "captureID"] {
        if let Some(id) = sc.get(key).and_then(structured_id_string) {
            return Some(id);
        }
    }
    let state = sc.get("state").and_then(Value::as_object)?;
    for key in ["capture_id", "captureId", "captureID"] {
        if let Some(id) = state.get(key).and_then(structured_id_string) {
            return Some(id);
        }
    }
    None
}

/// Shared `capture_id` reader for every surface that surfaces one
/// (`get_window_state` here, desktop state in `mod.rs`): top-level
/// first, then nested `state`, string or number ids, validated by
/// [`is_valid_capture_id`]. Returns `None` for absent/invalid ids so
/// callers inject nothing.
pub(super) fn capture_id_from_result(result: &Value) -> Option<String> {
    let sc = result.get("structuredContent")?.as_object()?;
    capture_id_from_map(sc)
}

fn map_lines_preserving_endings<F: FnMut(&str) -> String>(text: &str, mut f: F) -> String {
    let mut out = String::with_capacity(text.len());
    for chunk in text.split_inclusive('\n') {
        let (line, ending) = match chunk.strip_suffix('\n') {
            Some(without_lf) => match without_lf.strip_suffix('\r') {
                Some(stripped) => (stripped, "\r\n"),
                None => (without_lf, "\n"),
            },
            None => (chunk, ""),
        };
        out.push_str(&f(line));
        out.push_str(ending);
    }
    out
}

/// Insert `capture_id=<id>` right after the `snapshot_id=<id>` token on the
/// first header line that carries one (the window-state shape). When the
/// text carries no `snapshot_id=` anchor anywhere — the desktop shape,
/// whose first line is e.g.
/// `desktop screenshot 1280x720 px (screen 1920x1080 px)` — append
/// `capture_id=<id>` at the end of the first line instead, so the desktop
/// transform (which shares this helper) surfaces the id too. No-op when a
/// `capture_id=` is already present.
pub(super) fn inject_capture_id_into_header(text: &str, capture_id: &str) -> String {
    let capture_id = capture_id.trim();
    if !is_valid_capture_id(capture_id) {
        return text.to_string();
    }
    let has_snapshot_anchor = text.lines().any(|line| line.contains("snapshot_id="));
    if has_snapshot_anchor {
        if text
            .lines()
            .find(|line| line.contains("snapshot_id="))
            .is_some_and(|header| header.contains("capture_id="))
        {
            return text.to_string();
        }
    } else if text
        .lines()
        .next()
        .is_some_and(|first| first.contains("capture_id="))
    {
        return text.to_string();
    }
    let mut injected = false;
    let with_snapshot_anchor = map_lines_preserving_endings(text, |line| {
        if injected {
            return line.to_string();
        }
        let Some(pos) = line.find("snapshot_id=") else {
            return line.to_string();
        };
        let token_start = pos + "snapshot_id=".len();
        let token_end = line[token_start..]
            .find(char::is_whitespace)
            .map(|rel| token_start + rel)
            .unwrap_or(line.len());
        injected = true;
        format!(
            "{} capture_id={}{}",
            &line[..token_end],
            capture_id,
            &line[token_end..]
        )
    });
    if injected {
        return with_snapshot_anchor;
    }
    // No snapshot_id anchor (desktop header): end of the first line.
    let mut first_line = true;
    map_lines_preserving_endings(&with_snapshot_anchor, |line| {
        if !first_line {
            return line.to_string();
        }
        first_line = false;
        if line.is_empty() {
            format!("capture_id={capture_id}")
        } else {
            format!("{line} capture_id={capture_id}")
        }
    })
}

fn strip_expand_from_actions_segment(line: &str) -> String {
    let Some(start) = line.find("actions=[") else {
        return line.to_string();
    };
    let inner_start = start + "actions=[".len();
    let Some(rel_end) = line[inner_start..].find(']') else {
        return line.to_string();
    };
    let inner_end = inner_start + rel_end;
    let kept: Vec<&str> = line[inner_start..inner_end]
        .split(',')
        .map(str::trim)
        .filter(|token| {
            !token.is_empty() && !token.trim_matches('"').eq_ignore_ascii_case("expand")
        })
        .collect();
    format!(
        "{}actions=[{}]{}",
        &line[..start],
        kept.join(", "),
        &line[inner_end + 1..]
    )
}

/// Whether a tree line's *role* is `MenuItem`. Tree lines look like
/// `- [47] MenuItem "File" actions=[expand, invoke]`: the role is the
/// token immediately after the `[<index>]` token (or the first token
/// after the leading `-` when a line carries no index). Scanning every
/// token would also fire on a *label* containing the word (a `Button`
/// labelled "MenuItem tricks" must keep its real `expand` action), so
/// only the role position counts.
fn is_index_token(token: &str) -> bool {
    token.len() > 2
        && token.starts_with('[')
        && token.ends_with(']')
        && token[1..token.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_digit())
}

fn role_token_is_menu_item(token: &str) -> bool {
    is_menu_item_role(token.trim_matches(|c: char| matches!(c, '"' | '[' | ']' | ',' | ':')))
}

fn line_mentions_menu_item_role(line: &str) -> bool {
    let mut tokens = line.split_whitespace();
    let Some(first) = tokens.next() else {
        return false;
    };
    if first == "-" {
        // Tree marker: role follows the `[index]` token when present,
        // otherwise the marker is directly followed by the role.
        match tokens.next() {
            Some(token) if is_index_token(token) => match tokens.next() {
                Some(role) => role_token_is_menu_item(role),
                None => false,
            },
            Some(role) => role_token_is_menu_item(role),
            None => false,
        }
    } else if is_index_token(first) {
        match tokens.next() {
            Some(role) => role_token_is_menu_item(role),
            None => false,
        }
    } else {
        role_token_is_menu_item(first)
    }
}

/// Drop the fake `expand` action from text lines for menu items. Classic
/// Win32 menu items advertise `actions=[expand]` in the walked tree but have
/// no ExpandCollapse pattern (`Pattern not found (0x80131509)` on click).
/// Structured output is left untouched; only the text the agent reads is
/// filtered. Non-menu items keep `expand` verbatim.
pub(super) fn filter_fake_expand_actions(text: &str, menu_item_indices: &HashSet<u64>) -> String {
    map_lines_preserving_endings(text, |line| {
        let from_structured = parse_markdown_element_index(line)
            .map(|(_, idx)| menu_item_indices.contains(&idx))
            .unwrap_or(false);
        if from_structured || line_mentions_menu_item_role(line) {
            strip_expand_from_actions_segment(line)
        } else {
            line.to_string()
        }
    })
}

/// Structural-wrapper compression only kicks in once the projected tree is
/// large enough that empty container rows are noise instead of shape.
const COMPRESS_MIN_TREE_LINES: usize = 40;

/// ...or once nesting is this deep (spaces of indentation; 8 = four
/// levels), which is the shape the browser bookmark / X timeline chains
/// take even when the row count is still modest.
const COMPRESS_MIN_TREE_DEPTH: usize = 8;

/// Surviving tree rows above this count earn one short pointer telling the
/// agent how to shrink the read further.
const OUTPUT_HINT_MIN_TREE_LINES: usize = 150;

/// Container roles whose rows carry no label, value or own semantics; the
/// `bool` says whether an `invoke`-only action list still counts as inert.
/// `Group`/`Pane`/`Container`/`Section` are layout wrappers that the walker
/// tags `invoke` purely because they are click targets, while `Custom`/
/// `Unknown` may be real unlabelled controls: those only qualify when they
/// advertise no action at all.
fn structural_container_role(role_token: &str) -> Option<bool> {
    match normalize_element_role(role_token).as_str() {
        "group" | "pane" | "container" | "section" => Some(true),
        "custom" | "unknown" => Some(false),
        _ => None,
    }
}

/// Whether everything after the role token is inert: nothing at all, or a
/// single `actions=[…]` segment (bare or wrapped as `[actions=[…]]`) whose
/// list is empty or exactly `invoke`. A quoted label, a `value=`, any other
/// attribute or any other action token disqualifies the row.
fn wrapper_tail_is_inert(tail: &str, allows_invoke_only: bool) -> bool {
    let rest = tail.trim();
    if rest.is_empty() {
        return true;
    }
    // Conservative: a quoted label or a `value=` never qualifies, whatever
    // else the row carries.
    if rest.contains('"') || rest.contains("value=") {
        return false;
    }
    let (bracketed, body) = match rest.strip_prefix('[') {
        Some(body) => (true, body),
        None => (false, rest),
    };
    let Some(list_body) = body.strip_prefix("actions=[") else {
        return false;
    };
    let Some(list_end) = list_body.find(']') else {
        return false;
    };
    let kept: Vec<&str> = list_body[..list_end]
        .split(',')
        .map(str::trim)
        .map(|token| token.trim_matches('"'))
        .filter(|token| !token.is_empty())
        .collect();
    let actions_ok = kept.is_empty()
        || (allows_invoke_only && kept.len() == 1 && kept[0].eq_ignore_ascii_case("invoke"));
    if !actions_ok {
        return false;
    }
    // Anything trailing the actions segment must be nothing, or the closing
    // bracket of the bracketed spelling.
    let trailing = list_body[list_end + 1..].trim();
    trailing.is_empty() || (bracketed && trailing == "]")
}

/// Indent of a tree line that is a droppable structural wrapper, i.e.
/// `None` unless the row carries an element index, a pure container role,
/// no quoted label, no `[value=…]`, an empty or `invoke`-only action list,
/// and no `[offscreen:…]` tag. Offscreen rows are a real signal and stay.
fn structural_wrapper_indent(line: &str) -> Option<usize> {
    if line.contains("[offscreen:") {
        return None;
    }
    let (indent, _) = parse_markdown_element_index(line)?;
    let body = line.trim_start().strip_prefix("- [")?;
    let after_index = body.find(']')?;
    let rest = body[after_index + 1..].trim_start();
    let (role_token, tail) = match rest.find(char::is_whitespace) {
        Some(split) => (&rest[..split], &rest[split..]),
        None => (rest, ""),
    };
    let allows_invoke_only = structural_container_role(role_token)?;
    if !wrapper_tail_is_inert(tail, allows_invoke_only) {
        return None;
    }
    Some(indent)
}

/// Drop empty structural wrapper rows and pull their children left to the
/// removed row's indent, recursively. Indices are never renumbered and the
/// row text of every surviving element is untouched; only leading
/// whitespace moves. Returns the surviving rows plus how many wrappers
/// disappeared, and no-ops (returning the input unchanged) below the
/// line/depth thresholds so small trees keep their original shape.
fn compress_structural_wrappers(lines: Vec<String>) -> (Vec<String>, usize) {
    let max_indent = lines
        .iter()
        .filter_map(|line| is_markdown_tree_line(line))
        .max()
        .unwrap_or(0);
    if lines.len() < COMPRESS_MIN_TREE_LINES && max_indent < COMPRESS_MIN_TREE_DEPTH {
        return (lines, 0);
    }

    // `active` holds the wrappers whose subtree the current row is still
    // inside: (original indent of the removed row, indent shift it caused).
    let mut active: Vec<(usize, usize)> = Vec::new();
    let mut shift_total = 0usize;
    // A removed wrapper's shift is only known once its first child shows up.
    let mut awaiting_child: Option<usize> = None;
    let mut dropped = 0usize;
    let mut last_line_kept = true;
    let mut out = Vec::with_capacity(lines.len());

    for line in lines {
        let Some(orig_indent) = is_markdown_tree_line(&line) else {
            // Continuation / blank rows stay verbatim only when their owning row survived.
            if last_line_kept {
                out.push(line);
            }
            continue;
        };
        // Rows whose indent is not deeper than a removed wrapper are outside
        // that wrapper's subtree, so its shift no longer applies.
        while let Some(&(wrapper_indent, shift)) = active.last() {
            if orig_indent <= wrapper_indent {
                active.pop();
                shift_total -= shift;
            } else {
                break;
            }
        }
        // A removed wrapper only earns a shift once its first child shows up;
        // a childless wrapper simply disappears.
        if let Some(wrapper_indent) = awaiting_child.take().filter(|&w| orig_indent > w) {
            let shift = orig_indent - wrapper_indent;
            active.push((wrapper_indent, shift));
            shift_total += shift;
        }
        if structural_wrapper_indent(&line).is_some() {
            awaiting_child = Some(orig_indent);
            dropped += 1;
            last_line_kept = false;
            continue;
        }
        last_line_kept = true;
        if shift_total > 0 && orig_indent >= shift_total {
            out.push(format!(
                "{}{}",
                " ".repeat(orig_indent - shift_total),
                &line[orig_indent..]
            ));
            continue;
        }
        out.push(line);
    }
    (out, dropped)
}

/// Interactive roles `compact` must never drop (normalized spelling).
fn is_compact_interactive_role(normalized: &str) -> bool {
    matches!(
        normalized,
        "button"
            | "link"
            | "edit"
            | "combobox"
            | "listitem"
            | "menuitem"
            | "tabitem"
            | "checkbox"
            | "radiobutton"
            | "slider"
    )
}

/// Decorative roles `compact` prunes when the row carries no action
/// (normalized spelling).
fn is_compact_decorative_role(normalized: &str) -> bool {
    matches!(normalized, "statictext" | "text" | "image")
}

/// Whether a markdown tree line carries a non-empty `actions=[...]` segment
/// (also matches the bracketed `[actions=[...]]` spelling).
fn markdown_line_has_actions(line: &str) -> bool {
    let Some(start) = line.find("actions=[") else {
        return false;
    };
    let inner_start = start + "actions=[".len();
    let Some(rel_end) = line[inner_start..].find(']') else {
        return false;
    };
    line[inner_start..inner_start + rel_end]
        .split(',')
        .map(str::trim)
        .map(|token| token.trim_matches('"'))
        .any(|token| !token.is_empty())
}

/// Role token of a tree line: the token after `[<index>]`, or the first
/// token after the leading `-` when the line carries no index.
fn markdown_line_role_token(line: &str) -> Option<String> {
    let trimmed = line.trim_start().strip_prefix("- ")?;
    let trimmed = match trimmed.strip_prefix('[') {
        Some(rest) => {
            let end = rest.find(']')?;
            rest[end + 1..].trim_start()
        }
        None => trimmed,
    };
    let token = trimmed.split_whitespace().next()?;
    Some(
        token
            .trim_matches(|c: char| matches!(c, '"' | '[' | ']' | ',' | ':'))
            .to_string(),
    )
}

/// Whether a structured element carries any action (`actions` array with a
/// non-empty entry, or a non-empty `actions` string).
fn structured_element_has_actions(elem: &Value) -> bool {
    match elem.get("actions") {
        Some(Value::Array(actions)) => actions
            .iter()
            .any(|a| a.as_str().is_some_and(|s| !s.trim().is_empty())),
        Some(Value::String(s)) => !s.trim().is_empty(),
        _ => false,
    }
}

/// Map each indexed tree line to a stable container key: its nearest
/// preceding tree line at a strictly smaller indent (by element index when
/// that ancestor carries one, else by its indent depth; the root key when
/// there is no ancestor). Used by the structured-elements compact prune so
/// it groups siblings exactly like the markdown projection does.
fn compact_ancestor_map(md: &str) -> HashMap<u64, String> {
    let mut map = HashMap::new();
    let mut stack: Vec<(usize, Option<u64>)> = Vec::new();
    for line in md.lines() {
        let Some(indent) = is_markdown_tree_line(line) else {
            continue;
        };
        while stack.last().is_some_and(|(ind, _)| *ind >= indent) {
            stack.pop();
        }
        let key = match stack.last() {
            Some((_, Some(idx))) => format!("idx:{idx}"),
            Some((ind, None)) => format!("indent:{ind}"),
            None => "root".to_string(),
        };
        if let Some((_, idx)) = parse_markdown_element_index(line) {
            map.insert(idx, key);
        }
        stack.push((
            indent,
            parse_markdown_element_index(line).map(|(_, idx)| idx),
        ));
    }
    map
}

/// Annotate `[offscreen:<tag>]` markers on `tree_markdown` lines and optionally
/// project to `Document` web content (`content_only`), drop offscreen rows
/// (`exclude_offscreen`), or prune decorative rows (`compact`).
pub fn annotate_and_project_markdown(
    md: &str,
    snapshot: &CachedSnapshot,
    content_only: bool,
    exclude_offscreen: bool,
    compact: bool,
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
    // `compact` prune state: structured role lookup (index -> normalized
    // role, mirroring the parse in `execute_get_window_state`), the indent
    // stack giving each row its container, and the containers whose first
    // decorative body row has already been kept.
    let compact_roles: HashMap<u64, String> = if compact {
        snapshot
            .elements
            .values()
            .filter_map(|elem| {
                elem.element_index
                    .map(|idx| (idx, normalize_element_role(&elem.role)))
            })
            .collect()
    } else {
        HashMap::new()
    };
    let mut compact_stack: Vec<(usize, Option<u64>)> = Vec::new();
    let mut compact_seen_containers: HashSet<String> = HashSet::new();
    let mut compact_dropped = 0usize;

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
            let filtering_active = (content_only && has_doc) || exclude_offscreen || compact;
            if last_line_kept || !filtering_active {
                tree_out.push(line.to_string());
            }
            continue;
        };

        let parsed = parse_markdown_element_index(line);
        let idx_opt = parsed.map(|(_, idx)| idx);

        // Container of this row for `compact`: the nearest preceding tree
        // row at a strictly smaller indent, tracked over every tree row
        // (including rows a filter below will drop) so the key stays stable.
        let compact_container_key = if compact {
            while compact_stack.last().is_some_and(|(ind, _)| *ind >= indent) {
                compact_stack.pop();
            }
            let key = match compact_stack.last() {
                Some((_, Some(idx))) => format!("idx:{idx}"),
                Some((ind, None)) => format!("indent:{ind}"),
                None => "root".to_string(),
            };
            compact_stack.push((indent, idx_opt));
            key
        } else {
            String::new()
        };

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

        // `compact`, same layer as `exclude_offscreen` (after the
        // `content_only` projection above): drop actionless decorative
        // `StaticText`/`Text`/`Image` rows, keeping the first such body
        // row per container and every interactive / actionable row
        // verbatim. Indices are never renumbered.
        if compact {
            let is_document_row = idx_opt.is_some_and(|i| snapshot.doc_indices.contains(&i));
            if !is_document_row {
                let role = idx_opt
                    .and_then(|idx| compact_roles.get(&idx))
                    .cloned()
                    .or_else(|| markdown_line_role_token(line).map(|t| normalize_element_role(&t)))
                    .unwrap_or_default();
                let actionable = markdown_line_has_actions(line);
                if !actionable
                    && !is_compact_interactive_role(&role)
                    && is_compact_decorative_role(&role)
                {
                    if compact_seen_containers.contains(&compact_container_key) {
                        compact_dropped += 1;
                        last_line_kept = false;
                        continue;
                    }
                    compact_seen_containers.insert(compact_container_key.clone());
                }
            }
        }

        if (content_only && has_doc) || compact {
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

    // Compression runs after every filter above so it only ever sees the
    // rows the agent would actually receive (including `[offscreen:…]`
    // tags, which keep their rows).
    let (tree_out, compressed_wrappers) = compress_structural_wrappers(tree_out);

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

    if compact && compact_dropped > 0 {
        headers.push(format!("[compact: {compact_dropped} rows dropped]"));
    }

    if compressed_wrappers > 0 {
        headers.push(format!(
            "[compressed {compressed_wrappers} structural wrapper row(s): empty container rows (Group/Pane) carry no label, value or own action, so their children keep their indices at the container's indent]"
        ));
    }
    if tree_out.len() > OUTPUT_HINT_MIN_TREE_LINES {
        headers.push(format!(
            "[output_hint: {} tree line(s) survived; pass content_only: true (browsers) and/or a smaller max_elements to shrink the read]",
            tree_out.len()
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
    let compact = forwarded
        .remove("compact")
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
    // KumoBot-only screenshot box (`max_width`/`max_height`, 1280x720
    // class) collapses to the driver's single long-edge bound here, right
    // before forwarding: the driver never sees the KumoBot keys, and a
    // caller-supplied `max_image_dimension` still wins.
    apply_screenshot_bounds(&mut forwarded);
    if (content_only || compact) && include_tree {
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
    // One full tree walk happened (or was attempted): the unit the read
    // cost counters and the optimization tests measure.
    state.note_full_tree_read();

    if is_error_result(&result) {
        rewrite_result_revisions(state, &mut result);
        return Ok(result);
    }

    let mut cached_snapshot: Option<CachedSnapshot> = None;
    let mut small_rev_opt: Option<u64> = None;
    let mut capture_id_opt: Option<String> = None;
    let mut resolved_wid_opt: Option<i64> = args.get("window_id").and_then(Value::as_i64);
    let mut menu_item_indices: HashSet<u64> = HashSet::new();

    if let Some(sc) = result
        .get_mut("structuredContent")
        .and_then(Value::as_object_mut)
    {
        let pid = sc
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let wid = sc.get("window_id").and_then(Value::as_i64);
        if wid.is_some() {
            resolved_wid_opt = wid;
        }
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
        capture_id_opt = capture_id_from_map(sc);
        // Cloned before the mutable `elements` borrow below: the structured
        // `compact` prune groups siblings by the same markdown ancestors
        // the text projection uses, so both surfaces drop the same rows.
        let tree_md_for_compact = if compact {
            sc.get("tree_markdown")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };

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
                if is_menu_item_role(&role) {
                    if let Some(idx) = elem_index {
                        menu_item_indices.insert(idx);
                    }
                }
                let label = elem
                    .get("label")
                    .or_else(|| elem.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let frame = elem.get("frame").and_then(Rect::from_value);
                let is_password = elem.get("is_password").and_then(Value::as_bool);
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
                    frame
                        .and_then(|ef| classify_native_element_visibility(ef, window_bounds, &role))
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
            // Structured `compact` prune, mirroring the markdown layer:
            // among the elements that survive the `content_only` /
            // `exclude_offscreen` filters, drop actionless decorative
            // rows beyond the first per container. Container keys come
            // from the markdown ancestors; structured `parent_index`
            // (then the last surviving non-candidate) is the fallback
            // when the markdown carries no row for the element.
            let compact_dropped_indices: HashSet<u64> = if compact {
                let ancestor_map = compact_ancestor_map(&tree_md_for_compact);
                let survives = |elem: &Value| -> bool {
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
                };
                let mut seen: HashSet<String> = HashSet::new();
                let mut dropped: HashSet<u64> = HashSet::new();
                let mut last_non_candidate: Option<u64> = None;
                for elem in elements_arr.iter() {
                    if !survives(elem) {
                        continue;
                    }
                    let idx = elem.get("element_index").and_then(Value::as_u64);
                    let is_doc = idx.is_some_and(|i| doc_indices.contains(&i));
                    let role = normalize_element_role(
                        elem.get("role").and_then(Value::as_str).unwrap_or_default(),
                    );
                    let candidate = !is_doc
                        && !is_compact_interactive_role(&role)
                        && is_compact_decorative_role(&role)
                        && !structured_element_has_actions(elem);
                    if candidate {
                        if let Some(i) = idx {
                            let key = ancestor_map
                                .get(&i)
                                .cloned()
                                .or_else(|| {
                                    elem.get("parent_index")
                                        .and_then(Value::as_u64)
                                        .map(|p| format!("idx:{p}"))
                                })
                                .unwrap_or_else(|| match last_non_candidate {
                                    Some(p) => format!("idx:{p}"),
                                    None => "root".to_string(),
                                });
                            if !seen.insert(key) {
                                dropped.insert(i);
                            }
                        }
                    } else if let Some(i) = idx {
                        last_non_candidate = Some(i);
                    }
                }
                dropped
            } else {
                HashSet::new()
            };
            let filtered_count = if (content_only && has_doc) || exclude_offscreen || compact {
                elements_arr.retain(|elem| {
                    let idx = elem.get("element_index").and_then(Value::as_u64);
                    if idx.is_some_and(|i| compact_dropped_indices.contains(&i)) {
                        return false;
                    }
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
                if (content_only && has_doc) || compact {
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
                    compact,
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

    let visibility_info = if state.live_win_focus_enabled() {
        resolved_wid_opt
            .filter(|&w| w != 0)
            .map(|w| win_focus::inspect_window_visibility(w as isize))
            .unwrap_or_default()
    } else {
        win_focus::WindowVisibilityInfo::default()
    };
    let visibility_warning = win_focus::format_visibility_warning(&visibility_info);
    if visibility_info.valid {
        if let Some(sc) = result
            .get_mut("structuredContent")
            .and_then(Value::as_object_mut)
        {
            sc.insert(
                "is_foreground".to_string(),
                json!(visibility_info.is_foreground),
            );
            sc.insert(
                "is_minimized".to_string(),
                json!(visibility_info.is_minimized),
            );
            sc.insert("is_cloaked".to_string(), json!(visibility_info.is_cloaked));
            if let Some(occ) = visibility_info.occluded_by.as_deref() {
                sc.insert("occluded_by".to_string(), json!(occ));
            }
            if let Some(fg) = visibility_info.actual_fg_title.as_deref() {
                sc.insert("actual_foreground_title".to_string(), json!(fg));
            }
        }
    }

    if let Some(snap) = cached_snapshot.as_ref() {
        if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
            let mut banner_inserted = false;
            for item in content {
                if let Some(text) = item.get("text").and_then(Value::as_str).map(str::to_string) {
                    let rewritten = state.rewrite_raw_revisions_in_text(&text);
                    let projected = if include_tree && (requested_tree_format != "elements") {
                        annotate_and_project_markdown(
                            &rewritten,
                            snap,
                            content_only,
                            exclude_offscreen,
                            compact,
                            requested_max_elements,
                        )
                    } else {
                        rewritten
                    };
                    // Text-only visibility fixes: surface `capture_id` next to
                    // `snapshot_id` and drop the fake `expand` action from
                    // menu-item lines. Structured content stays untouched.
                    let projected = match capture_id_opt.as_deref() {
                        Some(cid) => inject_capture_id_into_header(&projected, cid),
                        None => projected,
                    };
                    let mut projected = filter_fake_expand_actions(&projected, &menu_item_indices);
                    if !banner_inserted {
                        if let Some(warn) = visibility_warning.as_deref() {
                            projected = format!("{warn}\n{projected}");
                            banner_inserted = true;
                        }
                    }
                    item["text"] = Value::String(projected);
                }
            }
        }
    } else {
        rewrite_result_revisions(state, &mut result);
        if let Some(warn) = visibility_warning.as_deref() {
            if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
                if let Some(first_text) = content
                    .iter_mut()
                    .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
                {
                    let cur = first_text
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    first_text["text"] = Value::String(format!("{warn}\n{cur}"));
                }
            }
        }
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

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::*;

    struct StubDriver {
        response: Value,
    }

    #[async_trait]
    impl RawDriverInvoker for StubDriver {
        async fn invoke_raw(&mut self, _tool_name: &str, _args: Value) -> Result<Value, String> {
            Ok(self.response.clone())
        }

        fn check_takeover(&self, _tool_name: &str) -> Option<String> {
            None
        }
    }

    fn stub_window_state_payload(capture_id: Option<&str>) -> Value {
        let md =
            "window_id=1 pid=2 elements=2 snapshot_id=s1 ui_tree_revision=1797123428894416\n\n\
            - [0] MenuItem \"File\" actions=[expand, invoke]\n\
              - [1] Button \"OK\" actions=[expand]";
        let mut sc = json!({
            "pid": 2,
            "window_id": 1,
            "snapshot_id": "s1",
            "ui_tree_revision": 1797123428894416u64,
            "window_bounds": { "x": 0, "y": 0, "w": 800, "h": 600 },
            "tree_format": "both",
            "tree_markdown": md,
            "elements": [
                {
                    "element_index": 0,
                    "element_token": "s1:0",
                    "role": "MenuItem",
                    "label": "File",
                    "actions": ["expand", "invoke"],
                    "frame": { "x": 0, "y": 0, "w": 40, "h": 20 }
                },
                {
                    "element_index": 1,
                    "element_token": "s1:1",
                    "role": "Button",
                    "label": "OK",
                    "actions": ["expand"],
                    "frame": { "x": 0, "y": 20, "w": 40, "h": 20 }
                }
            ]
        });
        if let Some(cid) = capture_id {
            sc["capture_id"] = json!(cid);
        }
        json!({
            "content": [{ "type": "text", "text": md }],
            "structuredContent": sc,
            "isError": false
        })
    }

    #[tokio::test]
    async fn capture_id_reaches_header_and_menu_expand_is_filtered() {
        let mut state = ComputerMiddlewareState::new();
        let mut driver = StubDriver {
            response: stub_window_state_payload(Some("cap-123")),
        };
        let res = execute_get_window_state(
            &mut state,
            &mut driver,
            json!({ "pid": 2, "window_id": 1 }),
            false,
        )
        .await
        .unwrap();

        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("snapshot_id=s1 capture_id=cap-123"), "{text}");
        let menu_line = text.lines().find(|l| l.contains("[0]")).unwrap();
        assert!(menu_line.contains("invoke"), "{menu_line}");
        assert!(!menu_line.contains("expand"), "{menu_line}");
        let button_line = text.lines().find(|l| l.contains("[1]")).unwrap();
        assert!(button_line.contains("actions=[expand]"), "{button_line}");

        // Structured content is untouched: raw actions lists survive verbatim.
        assert_eq!(res["structuredContent"]["capture_id"], "cap-123");
        assert_eq!(
            res["structuredContent"]["elements"][0]["actions"],
            json!(["expand", "invoke"])
        );
        assert_eq!(
            res["structuredContent"]["elements"][1]["actions"],
            json!(["expand"])
        );
    }

    #[tokio::test]
    async fn missing_capture_id_leaves_header_unchanged() {
        let mut state = ComputerMiddlewareState::new();
        let mut driver = StubDriver {
            response: stub_window_state_payload(None),
        };
        let res = execute_get_window_state(
            &mut state,
            &mut driver,
            json!({ "pid": 2, "window_id": 1 }),
            false,
        )
        .await
        .unwrap();

        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(!text.contains("capture_id="), "{text}");
        assert!(text.contains("snapshot_id=s1 ui_tree_revision=1"), "{text}");
    }

    #[tokio::test]
    async fn hostile_capture_id_is_never_injected_but_structured_stays() {
        // Newline/space-bearing ids could forge extra header fields;
        // they must not reach the header, while structured content is
        // passed through untouched.
        for hostile in ["cap-1\ninjected=1", "cap 1", "cap\t1", "cap;1"] {
            let mut state = ComputerMiddlewareState::new();
            let mut driver = StubDriver {
                response: stub_window_state_payload(Some(hostile)),
            };
            let res = execute_get_window_state(
                &mut state,
                &mut driver,
                json!({ "pid": 2, "window_id": 1 }),
                false,
            )
            .await
            .unwrap();
            let text = res["content"][0]["text"].as_str().unwrap();
            assert!(!text.contains("capture_id="), "{hostile:?}: {text}");
            assert!(!text.contains("injected=1"), "{hostile:?}: {text}");
            assert_eq!(res["structuredContent"]["capture_id"], hostile);
        }
    }

    #[tokio::test]
    async fn real_shaped_capture_id_passes_validation() {
        let real = "capture_e5d8a1b2c3d4e5f6a7b8c9d0e1f2a3b4_0000000000000001";
        assert!(is_valid_capture_id(real));
        assert!(!is_valid_capture_id(""));
        assert!(!is_valid_capture_id("a b"));
        assert!(!is_valid_capture_id("a\nb"));
        assert!(!is_valid_capture_id(&"x".repeat(MAX_CAPTURE_ID_LEN + 1)));

        let mut state = ComputerMiddlewareState::new();
        let mut driver = StubDriver {
            response: stub_window_state_payload(Some(real)),
        };
        let res = execute_get_window_state(
            &mut state,
            &mut driver,
            json!({ "pid": 2, "window_id": 1 }),
            false,
        )
        .await
        .unwrap();
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains(&format!("snapshot_id=s1 capture_id={real}")),
            "{text}"
        );
    }

    #[test]
    fn menu_item_word_in_label_does_not_strip_expand() {
        // Role position only: a Button whose *label* mentions MenuItem
        // keeps `expand`; a real MenuItem role still strips it.
        let text = "- [4] Button \"MenuItem tricks\" actions=[expand, invoke]\n\
            - [5] MenuItem \"Tools\" actions=[expand, invoke]";
        let out = filter_fake_expand_actions(text, &HashSet::new());
        assert!(
            out.contains("[4] Button \"MenuItem tricks\" actions=[expand, invoke]"),
            "{out}"
        );
        assert!(
            out.contains("[5] MenuItem \"Tools\" actions=[invoke]"),
            "{out}"
        );
    }

    #[test]
    fn strip_expand_keeps_label_text_and_non_menu_actions() {
        let text = "- [3] MenuItem \"Expand gallery\" actions=[expand]\n\
            - [4] Button \"Expand\" actions=[expand, invoke]";
        let out = filter_fake_expand_actions(text, &HashSet::new());
        assert!(out.contains("\"Expand gallery\" actions=[]"), "{out}");
        assert!(
            out.contains("[4] Button \"Expand\" actions=[expand, invoke]"),
            "{out}"
        );
    }

    #[test]
    fn inject_capture_id_is_idempotent_and_falls_back_to_first_line_end() {
        // Window shape: anchored right after the snapshot_id token.
        let once =
            inject_capture_id_into_header("snapshot_id=s1 other=1\n- [0] Button \"x\"", "cap-9");
        assert_eq!(
            once,
            "snapshot_id=s1 capture_id=cap-9 other=1\n- [0] Button \"x\""
        );
        assert_eq!(inject_capture_id_into_header(&once, "cap-9"), once);
        // No snapshot_id anchor anywhere: first-line-end fallback
        // (the desktop shape), also idempotent.
        assert_eq!(
            inject_capture_id_into_header("no token here", "cap-9"),
            "no token here capture_id=cap-9"
        );
    }

    #[test]
    fn desktop_header_without_snapshot_anchor_gets_capture_id_at_first_line_end() {
        // Real `get_desktop_state` first line: no snapshot_id anchor,
        // so the old helper no-opped and the agent cache injection
        // that keys on capture_id never fired for desktop reads.
        let text = "desktop screenshot 1280x720 px (screen 1920x1080 px)\n\n\
            - [0] Button \"OK\" actions=[invoke]";
        let out = inject_capture_id_into_header(text, "cap-desktop-1");
        assert_eq!(
            out.lines().next().unwrap(),
            "desktop screenshot 1280x720 px (screen 1920x1080 px) capture_id=cap-desktop-1"
        );
        // Only the first line changes; the body is verbatim.
        assert!(
            out.contains("\n\n- [0] Button \"OK\" actions=[invoke]"),
            "{out}"
        );
        assert_eq!(inject_capture_id_into_header(&out, "cap-desktop-1"), out);
    }

    /// Snapshot shaped like a browser window: `[1]` is the `Document`, so
    /// the projector sees a real doc subtree; `offscreen` tags the given
    /// indices the way the walker cache does.
    fn fixture_snapshot(offscreen: &[(u64, OffscreenReason)]) -> CachedSnapshot {
        CachedSnapshot {
            snapshot_id: "s1".to_string(),
            pid: Some(2),
            window_id: Some(1),
            window_bounds: Some(Rect {
                x: 0.0,
                y: 0.0,
                w: 800.0,
                h: 600.0,
            }),
            document_frame: None,
            doc_indices: HashSet::from([1u64]),
            web_indices: HashSet::new(),
            index_to_offscreen: offscreen.iter().copied().collect(),
            elements: HashMap::new(),
        }
    }

    fn tree_row_count(text: &str) -> usize {
        text.lines()
            .filter(|line| is_markdown_tree_line(line).is_some())
            .count()
    }

    #[test]
    fn structural_wrapper_groups_are_compressed_without_renumbering() {
        // Empty `Group`/`Pane` wrappers (the Edge bookmark bar and X's
        // nested `Group [actions=[invoke]]` chain) carry no label, value or
        // own action: they only add a row plus indentation.
        let md = concat!(
            "- [1] Document \"Home\" [value=\"https://x.com/home\" id=RootWebArea]\n",
            "  - [2] Group [actions=[invoke]]\n",
            "    - [3] Group\n",
            "      - [4] Pane [actions=[invoke]]\n",
            "        - [5] Button \"Delete\" actions=[invoke]",
        );
        let out =
            annotate_and_project_markdown(md, &fixture_snapshot(&[]), false, false, false, None);
        assert_eq!(
            out,
            concat!(
                "[compressed 3 structural wrapper row(s): empty container rows (Group/Pane) carry no label, value or own action, so their children keep their indices at the container's indent]\n",
                "- [1] Document \"Home\" [value=\"https://x.com/home\" id=RootWebArea]\n",
                "  - [5] Button \"Delete\" actions=[invoke]",
            )
        );
        // Same indices, fewer rows: the button sits at the Document's child
        // indent and nothing was renumbered.
        assert_eq!(tree_row_count(md), 5);
        assert_eq!(tree_row_count(&out), 2);
        assert!(tree_row_count(&out) < tree_row_count(md));
        assert!(out.contains("[5] Button"), "{out}");
    }

    #[test]
    fn labelled_or_actionable_groups_are_kept() {
        // Deep enough to arm the compressor, so this proves the guards
        // rather than the threshold: a labelled group and a group with a
        // real (non-`invoke`) action keep their rows verbatim.
        let md = concat!(
            "- [1] Document \"Home\" [value=\"https://x.com/\" id=RootWebArea]\n",
            "  - [2] Group\n",
            "    - [3] Group\n",
            "      - [4] Group \"Panel\" actions=[invoke]\n",
            "        - [5] Group [actions=[expand, invoke]]\n",
            "          - [6] Button \"Delete\" actions=[invoke]",
        );
        let out =
            annotate_and_project_markdown(md, &fixture_snapshot(&[]), false, false, false, None);
        assert!(
            out.lines()
                .any(|line| line == "  - [4] Group \"Panel\" actions=[invoke]"),
            "{out}"
        );
        assert!(
            out.lines()
                .any(|line| line == "    - [5] Group [actions=[expand, invoke]]"),
            "{out}"
        );
        assert!(
            out.lines()
                .any(|line| line == "      - [6] Button \"Delete\" actions=[invoke]"),
            "{out}"
        );
        assert!(!out.contains("[2] Group"), "{out}");
        assert!(!out.contains("[3] Group"), "{out}");
    }

    #[test]
    fn offscreen_tagged_rows_are_never_compressed() {
        // A `[offscreen:…]` tag is a real signal: the wrapper keeps its row
        // (and its own indent) even though the empty wrappers around it go.
        let md = concat!(
            "- [1] Document \"Home\" [value=\"https://x.com/\" id=RootWebArea]\n",
            "  - [2] Group\n",
            "    - [3] Group [actions=[invoke]]\n",
            "      - [4] Group\n",
            "        - [5] Button \"Delete\" actions=[invoke]",
        );
        let out = annotate_and_project_markdown(
            md,
            &fixture_snapshot(&[(3, OffscreenReason::BelowViewport)]),
            false,
            false,
            false,
            None,
        );
        assert!(
            out.lines()
                .any(|line| line == "  - [3] Group [actions=[invoke]] [offscreen:below]"),
            "{out}"
        );
        assert!(
            out.lines()
                .any(|line| line == "    - [5] Button \"Delete\" actions=[invoke]"),
            "{out}"
        );
    }

    #[test]
    fn large_tree_points_at_content_only_and_max_elements() {
        let mut md =
            String::from("- [1] Document \"Home\" [value=\"https://x.com/\" id=RootWebArea]\n");
        for i in 0..200u64 {
            md.push_str(&format!("  - [{}] Button \"Row {i}\"\n", i + 2));
        }
        let out =
            annotate_and_project_markdown(&md, &fixture_snapshot(&[]), false, false, false, None);
        assert_eq!(tree_row_count(&out), 201);
        assert!(
            out.contains(
                "[output_hint: 201 tree line(s) survived; pass content_only: true (browsers) and/or a smaller max_elements to shrink the read]"
            ),
            "{out}"
        );
    }

    /// Snapshot carrying structured roles for the `compact` fixtures
    /// (the projector reads the role from here first, line token second).
    fn compact_fixture_snapshot() -> CachedSnapshot {
        let mut elements = HashMap::new();
        for (index, role) in [
            (1u64, "Document"),
            (2, "Group"),
            (3, "StaticText"),
            (4, "StaticText"),
            (5, "Image"),
            (6, "Button"),
            (7, "Group"),
            (8, "StaticText"),
            (9, "Text"),
            (10, "Link"),
        ] {
            elements.insert(
                format!("s1:{index}"),
                CachedElement {
                    element_token: format!("s1:{index}"),
                    element_index: Some(index),
                    role: role.to_string(),
                    label: None,
                    frame: None,
                    in_web_content: index != 1,
                    is_password: Some(false),
                    offscreen: None,
                },
            );
        }
        CachedSnapshot {
            snapshot_id: "s1".to_string(),
            pid: Some(2),
            window_id: Some(1),
            window_bounds: Some(Rect {
                x: 0.0,
                y: 0.0,
                w: 800.0,
                h: 600.0,
            }),
            document_frame: None,
            doc_indices: HashSet::from([1u64]),
            web_indices: (2..=10).collect(),
            index_to_offscreen: HashMap::new(),
            elements,
        }
    }

    const COMPACT_MD: &str = concat!(
        "- [1] Document \"Home\" [value=\"https://x.com/\" id=RootWebArea]\n",
        "  - [2] Group \"tweet1\"\n",
        "    - [3] StaticText \"first body\"\n",
        "    - [4] StaticText \"second decorative\"\n",
        "    - [5] Image \"avatar\"\n",
        "    - [6] Button \"Like\" actions=[invoke]\n",
        "  - [7] Group \"tweet2\"\n",
        "    - [8] StaticText \"other tweet body\"\n",
        "    - [9] Text \"trailing noise\"\n",
        "    - [10] Link \"Home link\" actions=[invoke]",
    );

    #[test]
    fn compact_keeps_interactive_and_first_body_per_container() {
        let out = annotate_and_project_markdown(
            COMPACT_MD,
            &compact_fixture_snapshot(),
            false,
            false,
            true,
            None,
        );
        // Document + interactive rows + first body per container survive.
        for kept in [
            "[1] Document",
            "[3] StaticText \"first body\"",
            "[6] Button",
            "[8] StaticText \"other tweet body\"",
            "[10] Link",
        ] {
            assert!(out.contains(kept), "missing {kept}: {out}");
        }
        // Later actionless decorative rows in the same containers go.
        for dropped in ["[4] StaticText", "[5] Image", "[9] Text"] {
            assert!(!out.contains(dropped), "not dropped {dropped}: {out}");
        }
        assert!(out.contains("[compact: 3 rows dropped]"), "{out}");
        // Indices are never renumbered.
        assert!(out.contains("[6] Button \"Like\""), "{out}");
        assert!(out.contains("[10] Link"), "{out}");
        assert_eq!(tree_row_count(&out), 7);
    }

    #[test]
    fn compact_off_keeps_every_row() {
        let out = annotate_and_project_markdown(
            COMPACT_MD,
            &compact_fixture_snapshot(),
            false,
            false,
            false,
            None,
        );
        assert_eq!(tree_row_count(&out), 10);
        assert!(!out.contains("[compact:"), "{out}");
        for kept in ["[4] StaticText", "[5] Image", "[9] Text"] {
            assert!(out.contains(kept), "{out}");
        }
    }

    #[test]
    fn compact_keeps_actionable_decorative_rows() {
        // An actionable StaticText is not decorative traffic: it survives
        // even as the second body row, while the actionless third drops.
        // No structured roles here either — the line-token fallback and
        // the `actions=[...]` parse carry this case.
        let md = concat!(
            "- [1] Document \"Home\" [value=\"https://x.com/\" id=RootWebArea]\n",
            "  - [2] StaticText \"first body\"\n",
            "  - [3] StaticText \"actionable\" actions=[invoke]\n",
            "  - [4] StaticText \"later decorative\"",
        );
        let out =
            annotate_and_project_markdown(md, &fixture_snapshot(&[]), false, false, true, None);
        assert!(out.contains("[2] StaticText \"first body\""), "{out}");
        assert!(
            out.contains("[3] StaticText \"actionable\" actions=[invoke]"),
            "{out}"
        );
        assert!(!out.contains("[4] StaticText"), "{out}");
        assert!(out.contains("[compact: 1 rows dropped]"), "{out}");
    }

    struct RecordingDriver {
        response: Value,
        calls: Vec<(String, Value)>,
    }

    #[async_trait]
    impl RawDriverInvoker for RecordingDriver {
        async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
            self.calls.push((tool_name.to_string(), args));
            Ok(self.response.clone())
        }

        fn check_takeover(&self, _tool_name: &str) -> Option<String> {
            None
        }
    }

    fn compact_window_state_payload() -> Value {
        json!({
            "content": [{ "type": "text", "text": COMPACT_MD }],
            "structuredContent": {
                "pid": 2,
                "window_id": 1,
                "snapshot_id": "s1",
                "ui_tree_revision": 1797123428894416u64,
                "window_bounds": { "x": 0, "y": 0, "w": 800, "h": 600 },
                "tree_format": "both",
                "tree_markdown": COMPACT_MD,
                "elements": [
                    { "element_index": 1, "element_token": "s1:1", "role": "Document", "label": "Home", "frame": { "x": 0, "y": 0, "w": 800, "h": 600 } },
                    { "element_index": 2, "element_token": "s1:2", "role": "Group", "label": "tweet1", "parent_index": 1, "frame": { "x": 0, "y": 0, "w": 800, "h": 200 } },
                    { "element_index": 3, "element_token": "s1:3", "role": "StaticText", "label": "first body", "parent_index": 2, "frame": { "x": 0, "y": 0, "w": 800, "h": 40 } },
                    { "element_index": 4, "element_token": "s1:4", "role": "StaticText", "label": "second decorative", "parent_index": 2, "frame": { "x": 0, "y": 40, "w": 800, "h": 40 } },
                    { "element_index": 5, "element_token": "s1:5", "role": "Image", "label": "avatar", "parent_index": 2, "frame": { "x": 0, "y": 80, "w": 40, "h": 40 } },
                    { "element_index": 6, "element_token": "s1:6", "role": "Button", "label": "Like", "actions": ["invoke"], "parent_index": 2, "frame": { "x": 0, "y": 120, "w": 80, "h": 30 } },
                    { "element_index": 7, "element_token": "s1:7", "role": "Group", "label": "tweet2", "parent_index": 1, "frame": { "x": 0, "y": 200, "w": 800, "h": 200 } },
                    { "element_index": 8, "element_token": "s1:8", "role": "StaticText", "label": "other tweet body", "parent_index": 7, "frame": { "x": 0, "y": 200, "w": 800, "h": 40 } },
                    { "element_index": 9, "element_token": "s1:9", "role": "Text", "label": "trailing noise", "parent_index": 7, "frame": { "x": 0, "y": 240, "w": 800, "h": 40 } },
                    { "element_index": 10, "element_token": "s1:10", "role": "Link", "label": "Home link", "actions": ["invoke"], "parent_index": 7, "frame": { "x": 0, "y": 280, "w": 80, "h": 30 } }
                ]
            },
            "isError": false
        })
    }

    #[tokio::test]
    async fn compact_is_stripped_boosted_and_prunes_structured_consistently() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = RecordingDriver {
            response: compact_window_state_payload(),
            calls: Vec::new(),
        };
        let res = execute_get_window_state(
            &mut state,
            &mut driver,
            json!({ "pid": 2, "window_id": 1, "compact": true, "max_elements": 100 }),
            false,
        )
        .await
        .unwrap();

        // Forwarded without the KumoBot-only flag, walk budget boosted.
        let forwarded = &driver.calls[0].1;
        assert!(forwarded.get("compact").is_none(), "{forwarded}");
        assert_eq!(forwarded["max_elements"], 1500);
        assert_eq!(forwarded["timeout_ms"], 5000);

        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("[compact: 3 rows dropped]"), "{text}");
        assert!(!text.contains("[4] StaticText"), "{text}");

        // Structured elements drop the same rows; the surviving cap is
        // the caller's original `max_elements` (100, so no truncation here).
        let indices: Vec<u64> = res["structuredContent"]["elements"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["element_index"].as_u64())
            .collect();
        assert_eq!(indices, vec![1, 2, 3, 6, 7, 8, 10]);
        assert_eq!(res["structuredContent"]["returned_element_count"], 7);

        // Without `compact` the same payload passes through untouched.
        let mut state2 = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver2 = RecordingDriver {
            response: compact_window_state_payload(),
            calls: Vec::new(),
        };
        let res2 = execute_get_window_state(
            &mut state2,
            &mut driver2,
            json!({ "pid": 2, "window_id": 1 }),
            false,
        )
        .await
        .unwrap();
        let text2 = res2["content"][0]["text"].as_str().unwrap();
        assert!(text2.contains("[4] StaticText"), "{text2}");
        assert!(!text2.contains("[compact:"), "{text2}");
        assert_eq!(
            res2["structuredContent"]["elements"]
                .as_array()
                .unwrap()
                .len(),
            10
        );
    }

    #[test]
    fn continuation_bullet_lines_are_not_misclassified_as_tree_nodes() {
        assert_eq!(is_markdown_tree_line("- [47] Document \"Home\""), Some(0));
        assert_eq!(is_markdown_tree_line("- Window \"Edge\""), Some(0));
        assert_eq!(is_markdown_tree_line("  - Group"), Some(2));
        assert_eq!(is_markdown_tree_line("  - item one"), None);
        assert_eq!(is_markdown_tree_line("    - Bullet continuation"), None);
        assert_eq!(is_markdown_tree_line("  - 1. numbered item"), None);
        assert_eq!(is_markdown_tree_line("  - [todo] note"), None);

        // Chrome multi-line label with `- item` bullets is dropped with its
        // owning chrome node, while a Document child's shallow `- item`
        // continuation does not prematurely terminate `doc_indent`.
        let md = concat!(
            "- Window \"Edge\"\n",
            "  - [0] Button \"Bookmarks:\n",
            "    - chrome item 1\n",
            "    - chrome item 2\"\n",
            "  - [1] Document \"Home\" [value=\"https://x.com/\" id=RootWebArea]\n",
            "    - [2] StaticText \"Checklist:\n",
            "- doc item at zero indent\n",
            "  - Nested bullet\"\n",
            "    - [3] Button \"Submit\" actions=[invoke]",
        );
        let out =
            annotate_and_project_markdown(md, &fixture_snapshot(&[]), true, false, false, None);
        assert!(!out.contains("chrome item 1"), "{out}");
        assert!(!out.contains("chrome item 2"), "{out}");
        assert!(out.contains("- doc item at zero indent"), "{out}");
        assert!(out.contains("  - Nested bullet\""), "{out}");
        assert!(out.contains("[3] Button \"Submit\""), "{out}");
    }

    #[test]
    fn compress_structural_wrappers_tracks_last_line_kept_for_continuations() {
        let lines = vec![
            "- [1] Document \"Home\"".to_string(),
            "  - [2] Group".to_string(),
            "".to_string(),
            "    - [3] Group".to_string(),
            "      - [4] Pane".to_string(),
            "        - [5] StaticText \"Notes:\n  - bullet one\"".to_string(),
            "  - bullet two".to_string(),
        ];
        let (out, dropped) = compress_structural_wrappers(lines);
        assert_eq!(dropped, 3);
        assert_eq!(
            out,
            vec![
                "- [1] Document \"Home\"".to_string(),
                "  - [5] StaticText \"Notes:\n  - bullet one\"".to_string(),
                "  - bullet two".to_string(),
            ]
        );
    }
}
