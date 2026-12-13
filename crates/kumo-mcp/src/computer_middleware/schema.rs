//! Tool schema augmentation and synthetic `batch_actions` descriptor for
//! `computer-` (`cua-driver`) MCP servers.

use kumo_proto::McpToolInfo;
use serde_json::{json, Value};

use super::{
    BATCH_ALLOWED_TOOLS, CAPTION_ACTION_TOOLS, DEFAULT_BATCH_STEP_DELAY_MS, LIGHT_POLL_MS_DEFAULT,
    LIGHT_POLL_MS_FLOOR, MAX_BATCH_STEPS, MAX_DRIVER_ELEMENTS, MAX_REPEAT_COUNT,
    MAX_SCREENSHOT_LONG_EDGE, MAX_STEP_DELAY_MS, MIN_SCREENSHOT_LONG_EDGE, SCREENSHOT_HEIGHT,
    SCREENSHOT_WIDTH,
};

/// Schema description for the KumoBot-only optional `caption` parameter
/// (single action tools and batch steps share the wording).
const CAPTION_PARAM_DESCRIPTION: &str =
    "short label shown next to the agent cursor while this step runs";

/// One-line default-path note appended to every tool `batch_actions` can
/// wrap: multi-step work belongs in a batch, not in a call per step.
const MULTI_STEP_HINT: &str = "MULTI-STEP: for two or more UI steps on the same window, call `batch_actions` once (same gated steps, one tool call, and `observe_after: true` ends it with a single observation) instead of issuing one call per step.";

/// Augment a single `cua-driver` tool's `description` and `inputSchema` in place.
pub fn augment_computer_tool_schema(
    tool_name: &str,
    description: Option<&str>,
    input_schema: &mut Value,
) -> Option<String> {
    let mut updated_desc = description.map(str::to_string);

    // Some driver schemas ship a bare `{"type": "object"}` with no
    // `properties` object; without this the KumoBot-only params below are
    // silently skipped and never advertised (the missing-`content_only`
    // hole). Create the object for the tools that insert params.
    if let (true, Some(obj)) = (
        matches!(
            tool_name,
            "get_window_state"
                | "scroll"
                | "click"
                | "double_click"
                | "right_click"
                | "drag"
                | "type_text"
                | "press_key"
                | "hotkey"
                | "set_value"
        ),
        input_schema.as_object_mut(),
    ) {
        let props = obj.entry("properties").or_insert_with(|| json!({}));
        if !props.is_object() {
            *props = json!({});
        }
    }

    if let Some(props) = input_schema
        .get_mut("properties")
        .and_then(Value::as_object_mut)
    {
        if let Some(rev_prop) = props.get_mut("ui_tree_revision") {
            *rev_prop = json!({
                "anyOf": [
                    { "type": "integer", "minimum": 1 },
                    { "type": "string", "pattern": "^[0-9]+$" }
                ],
                "description": "Small monotonic `ui_tree_revision` counter (e.g. 1, 2, 3 or \"1\") from the latest `get_window_state`. Refused with `stale_revision` if a newer read observed a tree change."
            });
        }

        if CAPTION_ACTION_TOOLS.contains(&tool_name) {
            props.insert(
                "caption".to_string(),
                json!({
                    "type": "string",
                    "description": CAPTION_PARAM_DESCRIPTION,
                }),
            );
        }

        if tool_name == "get_window_state" {
            props.insert(
                "content_only".to_string(),
                json!({
                    "type": "boolean",
                    "default": false,
                    "description": "When true on browser windows (Edge/Chrome), skips browser chrome (tabs, extensions, bookmarks bar) and projects directly to the web Document (RootWebArea) content while keeping original element_tokens and boosting the walk budget."
                }),
            );
            props.insert(
                "exclude_offscreen".to_string(),
                json!({
                    "type": "boolean",
                    "default": false,
                    "description": "When true, omits web elements whose center lies outside the Document viewport (e.g. scrolled above the toolbar or below the fold)."
                }),
            );
            props.insert(
                "compact".to_string(),
                json!({
                    "type": "boolean",
                    "default": false,
                    "description": "Drop non-interactive decorative rows (dataless StaticText/Text/Image) inside the document to fit more content per read; the first body text per container is kept. Walk budget is boosted like content_only."
                }),
            );
            // Pre-downscale box for the attached screenshot (1280x720
            // class). KumoBot-only: the middleware collapses it to the
            // driver's single long-edge bound before forwarding.
            props.insert(
                "max_width".to_string(),
                json!({
                    "type": "integer",
                    "minimum": MIN_SCREENSHOT_LONG_EDGE,
                    "maximum": MAX_SCREENSHOT_LONG_EDGE,
                    "description": "Pre-downscale width bound of the attached screenshot (320-3840; the 1280x720 class is a good default). The driver takes one long-edge bound, so the longer of `max_width`/`max_height` is applied as `max_image_dimension`."
                }),
            );
            props.insert(
                "max_height".to_string(),
                json!({
                    "type": "integer",
                    "minimum": MIN_SCREENSHOT_LONG_EDGE,
                    "maximum": MAX_SCREENSHOT_LONG_EDGE,
                    "description": "Pre-downscale height bound of the attached screenshot (320-3840). Only sent when you want a frame at all; text-only reads leave `include_screenshot` off."
                }),
            );
            // `max_elements` is the driver's own element budget, so it is
            // advertised only when the driver schema carries no entry:
            // additive, never re-defaulting a budget the driver documents
            // itself. Without an entry the model has no way to plan a read
            // size (`execute_get_window_state` assumes 250 when omitted and
            // clamps the boosted budget to `MAX_DRIVER_ELEMENTS`).
            props
                .entry("max_elements".to_string())
                .or_insert_with(|| json!({
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_DRIVER_ELEMENTS,
                    "default": 250,
                    "description": "Cap on tree elements walked/emitted (1-5000; the middleware assumes the driver walk budget of 250 when omitted). Pass a smaller cap (e.g. 100-200) to plan a shorter read instead of raising it: `content_only`/`compact` already boost the internal budget."
                }));
            let extra = "KUMOBOT ENHANCEMENTS: `ui_tree_revision` is a small monotonic counter (1, 2, 3...). Pass `content_only: true` on browsers to skip toolbar/bookmarks chrome and read web content directly (Chromium-family windows: tabs, extensions and bookmarks bar); offscreen web elements are tagged `[offscreen:above_toolbar]` / `[offscreen:below]` (pass `exclude_offscreen: true` to omit them); pass `compact: true` to additionally drop non-interactive decorative `StaticText`/`Text`/`Image` rows inside the document (the first body text per container is kept). `max_elements` caps the walked tree (1-5000), so a smaller cap is how you shrink a read. Screenshots stay off unless you ask: with `include_screenshot: true`, `max_width`/`max_height` (1280x720 class) pre-downscale the frame (the driver applies the longer edge as its single bound). Output is compressed: empty structural wrapper rows (a `Group`/`Pane` with no label, value or own action) are dropped and their children re-indented in place, keeping every index and `[offscreen:…]` tag, and a large surviving tree gains an `[output_hint: …]` line pointing at `content_only: true` and a smaller `max_elements`.";
            updated_desc = Some(match updated_desc {
                Some(d) if !d.trim().is_empty() => format!("{d}\n\n{extra}"),
                _ => extra.to_string(),
            });
        } else if tool_name == "scroll" {
            props.insert(
                "repeat".to_string(),
                json!({
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_REPEAT_COUNT,
                    "default": 1,
                    "description": "Number of scroll repetitions to run in one call (1-20). Use instead of issuing multiple separate scroll calls."
                }),
            );
            props.insert(
                "delay_ms".to_string(),
                json!({
                    "type": "integer",
                    "minimum": 0,
                    "maximum": MAX_STEP_DELAY_MS,
                    "description": "Pause in milliseconds between repeated scroll steps (default 150ms when repeat > 1)."
                }),
            );
            props.insert(
                "foreground_fallback".to_string(),
                json!({
                    "type": "boolean",
                    "default": false,
                    "description": "When true, if background scroll returns `background_unavailable` (e.g. Chromium/Edge), automatically retries using `delivery_mode: \"foreground\"`."
                }),
            );
            let extra = "KUMOBOT ENHANCEMENTS: Supports `repeat` (1-20), `delay_ms` (0-2000), and `foreground_fallback: true` (auto-escalates if background scroll is unavailable).";
            updated_desc = Some(match updated_desc {
                Some(d) if !d.trim().is_empty() => format!("{d}\n\n{extra}"),
                _ => extra.to_string(),
            });
        } else if matches!(tool_name, "click" | "double_click" | "right_click") {
            props.insert(
                "auto_scroll".to_string(),
                json!({
                    "type": "boolean",
                    "default": false,
                    "description": "When true and the `element_token` target is offscreen/obscured in the last read, KumoBot first scrolls it into view and clicks with the fresh token/revision; if it cannot be brought into view the click is not executed and the fresh tree is returned."
                }),
            );
            let extra = "KUMOBOT ENHANCEMENTS: `auto_scroll: true` scrolls an offscreen `element_token` target into view before clicking (click is skipped if the target still cannot be found on-screen).";
            updated_desc = Some(match updated_desc {
                Some(d) if !d.trim().is_empty() => format!("{d}\n\n{extra}"),
                _ => extra.to_string(),
            });
        }
    }

    // `type_text` foreground retry is unconditional middleware behaviour
    // (`invoke_with_foreground_recovery`), so it is advertised in prose
    // only: no KumoBot-only parameter is added for the driver to receive.
    // Handled outside the `properties` guard so a bare driver schema
    // still gains the note.
    if tool_name == "type_text" {
        let extra = "KUMOBOT ENHANCEMENTS: KumoBot automatically retries once with foreground delivery if the background delivery is unavailable; no need to set delivery_mode:foreground yourself.";
        let already = updated_desc
            .as_deref()
            .is_some_and(|d| d.contains("automatically retries once with foreground"));
        if !already {
            updated_desc = Some(match updated_desc {
                Some(d) if !d.trim().is_empty() => format!("{d}\n\n{extra}"),
                _ => extra.to_string(),
            });
        }
    }

    // Multi-step default: every tool `batch_actions` can wrap points at the
    // batch, so a model planning two or more steps does not issue that many
    // separate calls (and separate validation turns) in the first place.
    if BATCH_ALLOWED_TOOLS.contains(&tool_name)
        && !updated_desc
            .as_deref()
            .is_some_and(|d| d.contains("MULTI-STEP:"))
    {
        updated_desc = Some(match updated_desc {
            Some(d) if !d.trim().is_empty() => format!("{d}\n\n{MULTI_STEP_HINT}"),
            _ => MULTI_STEP_HINT.to_string(),
        });
    }

    updated_desc
}

/// JSON tool definition for `batch_actions` (proxy `tools/list`).
pub fn synthetic_batch_actions_tool_json() -> Value {
    json!({
        "name": "batch_actions",
        "description": "FIRST CHOICE for any task that needs two or more UI steps on the same window: execute a whole sequence (click, double_click, right_click, drag, scroll, type_text, press_key, hotkey, set_value, move_cursor, bring_to_front) in ONE tool call instead of one call per step. Every step enforces KumoBot's takeover, offscreen/chrome-overlap, and sensitive-form guards. Maximum 20 steps (25 total expanded actions with repeat). Pass `observe_after: true` to end the batch with a single fresh observation (`content_only` tree + revision) instead of a separate follow-up `get_window_state`: the batch's own read IS the post-state read (the dispatch gate skips its own post-read when the batch already observed), so a batch costs exactly ONE tree walk, not two.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["steps"],
            "properties": {
                "pid": { "type": "integer", "description": "Default target process ID for steps that omit pid/element_token." },
                "window_id": { "type": "integer", "description": "Default target HWND for steps that omit window_id/element_token." },
                "session": { "type": "string", "description": "Optional session label passed through to steps." },
                "delay_ms": { "type": "integer", "minimum": 0, "maximum": MAX_STEP_DELAY_MS, "default": DEFAULT_BATCH_STEP_DELAY_MS, "description": "Default pause in milliseconds between expanded steps (0-2000)." },
                "stop_on_error": { "type": "boolean", "default": true, "description": "Stop immediately when a step fails (default true)." },
                "foreground_fallback": { "type": "boolean", "default": false, "description": "If a step fails with `background_unavailable`, retry that step with `delivery_mode: \"foreground\"`." },
                "observe_after": { "type": "boolean", "default": false, "description": "If true, ends the batch with exactly ONE `get_window_state` (`content_only: true`; `include_screenshot` follows `observe_screenshot`) and returns the fresh revision and tree. This read is also the gate's post-state read, so the batch then costs one tree walk total; prefer it over a separate `get_window_state` after the batch." },
                "observe_screenshot": { "type": "boolean", "default": false, "description": "If true and `observe_after` is true, the post-batch `get_window_state` also requests a screenshot (`include_screenshot: true`), pre-downscaled to the 1280x720 class (`max_width`/`max_height` override) so a following `zoom` can still use this read. Default false keeps the screenshot-free observe read." },
                "observe_max_width": { "type": "integer", "minimum": 320, "maximum": 3840, "description": "Pre-downscale width bound of the `observe_screenshot` frame (default 1280); the driver applies the longer of width/height as its long-edge bound." },
                "observe_max_height": { "type": "integer", "minimum": 320, "maximum": 2160, "description": "Pre-downscale height bound of the `observe_screenshot` frame (default 720); the driver applies the longer of width/height as its long-edge bound." },
                "steps": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_BATCH_STEPS,
                    "items": {
                        "type": "object",
                        "required": ["tool"],
                        "properties": {
                            "tool": {
                                "type": "string",
                                "enum": BATCH_ALLOWED_TOOLS,
                                "description": "Action tool name."
                            },
                            "args": {
                                "type": "object",
                                "description": "Arguments for that tool."
                            },
                            "repeat": {
                                "type": "integer",
                                "minimum": 1,
                                "maximum": MAX_REPEAT_COUNT,
                                "default": 1,
                                "description": "Repeat count for this step (1-20; total across batch <= 25)."
                            },
                            "delay_ms": {
                                "type": "integer",
                                "minimum": 0,
                                "maximum": MAX_STEP_DELAY_MS,
                                "description": "Override pause in milliseconds after each repetition of this step."
                            },
                            "caption": {
                                "type": "string",
                                "description": CAPTION_PARAM_DESCRIPTION
                            }
                        }
                    }
                }
            }
        }
    })
}

/// `McpToolInfo` counterpart of `batch_actions` for `McpManager`.
pub fn synthetic_batch_actions_mcp_info(server_id: &str) -> McpToolInfo {
    let def = synthetic_batch_actions_tool_json();
    McpToolInfo {
        server_id: server_id.to_string(),
        name: "batch_actions".to_string(),
        description: def["description"].as_str().map(str::to_string),
        input_schema: def["inputSchema"].clone(),
    }
}

/// JSON tool definition for `wait_for_change` (proxy `tools/list`).
pub fn synthetic_wait_for_change_tool_json() -> Value {
    json!({
        "name": "wait_for_change",
        "description": "Wait until the target window's ui_tree_revision or title changes (page load, navigation, new window). Polling is light by default: each tick reads `list_windows` (window enumeration, no tree walk, no screenshot) and compares the revision/title; one full `get_window_state` runs when a probe signals a change and one more at timeout, so a wait never costs a tree walk per tick. Returns early on change; on timeout returns normally with `changed: false` (not an error). Target defaults to the last `get_window_state` window; pass `pid`/`window_id` to wait on a specific window.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "timeout_ms": { "type": "integer", "minimum": 0, "maximum": 30000, "default": 5000, "description": "Maximum wait in milliseconds (0-30000, default 5000)." },
                "poll_ms": { "type": "integer", "minimum": LIGHT_POLL_MS_FLOOR, "maximum": 2000, "default": LIGHT_POLL_MS_DEFAULT, "description": "Poll interval in milliseconds (100-2000, default 100). The default tick is a light `list_windows` revision/title probe (a window enumeration, no tree walk and no screenshot), so 100ms is cheap; a full `get_window_state` runs only once a probe signals a change and once more at timeout. If the driver's window list carries no per-window record, polling degrades to full reads and the interval rises back to a 250ms floor." },
                "pid": { "type": "integer", "description": "Target process ID; defaults to the last read window (with window_id)." },
                "window_id": { "type": "integer", "description": "Target HWND; defaults to the last read window (with pid)." },
                "session": { "type": "string", "description": "Optional session label passed through to the internal reads." }
            }
        }
    })
}

/// JSON tool definition for `scroll_into_view` (proxy `tools/list`).
pub fn synthetic_scroll_into_view_tool_json() -> Value {
    json!({
        "name": "scroll_into_view",
        "description": "Scroll the window so the cached `element_token` target becomes visible, then re-read. Returns the fresh tree with `found`, `new_element_token`, `scrolled`, `already_visible`, and `still_offscreen`. The token must come from the last `get_window_state` read; an unknown token is refused instead of guessing.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["element_token"],
            "properties": {
                "element_token": { "type": "string", "description": "Element token from the last `get_window_state` read." },
                "max_scrolls": { "type": "integer", "minimum": 1, "maximum": 20, "default": 6, "description": "Maximum total scroll repetitions across re-read rounds (1-20, default 6)." },
                "include_screenshot": { "type": "boolean", "default": true, "description": "Attach a screenshot to the final internal read (default true) so zoom keeps working; set false for text-only. When attached it is pre-downscaled to the 1280x720 class unless `max_width`/`max_height` say otherwise; the `capture_id`/`snapshot_id` in the header stay intact either way, so a following `zoom` still resolves." },
                "max_width": { "type": "integer", "minimum": MIN_SCREENSHOT_LONG_EDGE, "maximum": MAX_SCREENSHOT_LONG_EDGE, "default": SCREENSHOT_WIDTH, "description": "Pre-downscale width bound of the final read's screenshot (default 1280). The driver applies the longer of width/height as its single long-edge bound." },
                "max_height": { "type": "integer", "minimum": MIN_SCREENSHOT_LONG_EDGE, "maximum": MAX_SCREENSHOT_LONG_EDGE, "default": SCREENSHOT_HEIGHT, "description": "Pre-downscale height bound of the final read's screenshot (default 720)." },
                "session": { "type": "string", "description": "Optional session label passed through to scrolls/reads." }
            }
        }
    })
}

/// JSON tool definition for `wait_for_window` (proxy `tools/list`).
pub fn synthetic_wait_for_window_tool_json() -> Value {
    json!({
        "name": "wait_for_window",
        "description": "Wait for a window matching every supplied filter to appear (e.g. a newly opened window or popup), polling `list_windows` internally without taking a tree walk or screenshot. Returns early on the first round with a match; on timeout returns normally with `found: false` (not an error). Filters are ANDed: `pid` and `window_id` match exactly, `title_contains` is a case-insensitive substring of the window title, and `class_name` matches the window class exactly. Omit a filter to match any value for it; with no filters the first listed window matches immediately.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "title_contains": { "type": "string", "description": "Case-insensitive substring the window title must contain; omit to match any title." },
                "class_name": { "type": "string", "description": "Exact window class name (e.g. `Chrome_WidgetWin_1`); omit to match any class." },
                "pid": { "type": "integer", "description": "Target process ID; omit to match any process." },
                "window_id": { "type": "integer", "description": "Target HWND; omit to match any window." },
                "timeout_ms": { "type": "integer", "minimum": 0, "maximum": 30000, "default": 5000, "description": "Maximum wait in milliseconds (0-30000, default 5000)." },
                "poll_ms": { "type": "integer", "minimum": 250, "maximum": 2000, "default": 500, "description": "Poll interval in milliseconds (250-2000, default 500). The 250ms floor exists because every poll is a driver window enumeration." }
            }
        }
    })
}

/// JSON tool definition for `list_screens` (proxy `tools/list`).
pub fn synthetic_list_screens_tool_json() -> Value {
    json!({
        "name": "list_screens",
        "description": "List every monitor with its origin, size, work area, primary flag, DPI and scale factor (all coordinates in the virtual-screen pixel space shared by the monitors). Check this before coordinate clicking on mixed-DPI multi-monitor setups so each target is addressed on the correct screen at the correct scale.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {}
        }
    })
}

fn synthetic_mcp_info(server_id: &str, def: &Value) -> McpToolInfo {
    McpToolInfo {
        server_id: server_id.to_string(),
        name: def["name"].as_str().unwrap_or_default().to_string(),
        description: def["description"].as_str().map(str::to_string),
        input_schema: def["inputSchema"].clone(),
    }
}

/// `McpToolInfo` counterpart of `wait_for_change` for `McpManager`.
pub fn synthetic_wait_for_change_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_wait_for_change_tool_json())
}

/// `McpToolInfo` counterpart of `scroll_into_view` for `McpManager`.
pub fn synthetic_scroll_into_view_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_scroll_into_view_tool_json())
}

/// `McpToolInfo` counterpart of `wait_for_window` for `McpManager`.
pub fn synthetic_wait_for_window_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_wait_for_window_tool_json())
}

/// `McpToolInfo` counterpart of `list_screens` for `McpManager`.
pub fn synthetic_list_screens_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_list_screens_tool_json())
}

/// Augment a full MCP `tools/list` JSON-RPC response for a `computer-` server.
pub fn augment_tools_list_response(response: &mut Value, server_id: &str) {
    if !server_id.starts_with("computer-") {
        return;
    }
    let Some(tools) = response
        .get_mut("result")
        .and_then(|r| r.get_mut("tools"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let mut has_batch = false;
    let mut has_wait = false;
    let mut has_scroll_into_view = false;
    let mut has_wait_for_window = false;
    let mut has_list_screens = false;
    for tool in tools.iter_mut() {
        let Some(name) = tool.get("name").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if name == "batch_actions" {
            has_batch = true;
            continue;
        }
        if name == "wait_for_change" {
            has_wait = true;
            continue;
        }
        if name == "scroll_into_view" {
            has_scroll_into_view = true;
            continue;
        }
        if name == "wait_for_window" {
            has_wait_for_window = true;
            continue;
        }
        if name == "list_screens" {
            has_list_screens = true;
            continue;
        }
        let existing_desc = tool
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string);
        // Some servers spell the schema key `input_schema`; read either
        // spelling as the source and write the augmented schema back under
        // the spec `inputSchema` (and the snake key when present), so a
        // snake_case-reading client never sees the raw driver schema.
        let had_snake_schema = tool.get("input_schema").is_some();
        let mut schema = tool
            .get("inputSchema")
            .cloned()
            .or_else(|| tool.get("input_schema").cloned())
            .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
        let new_desc = augment_computer_tool_schema(&name, existing_desc.as_deref(), &mut schema);
        if let Some(obj) = tool.as_object_mut() {
            obj.insert("inputSchema".to_string(), schema.clone());
            if had_snake_schema {
                obj.insert("input_schema".to_string(), schema);
            }
            if let Some(desc) = new_desc {
                obj.insert("description".to_string(), Value::String(desc));
            }
        }
    }
    if !has_batch {
        tools.push(synthetic_batch_actions_tool_json());
    }
    if !has_wait {
        tools.push(synthetic_wait_for_change_tool_json());
    }
    if !has_scroll_into_view {
        tools.push(synthetic_scroll_into_view_tool_json());
    }
    if !has_wait_for_window {
        tools.push(synthetic_wait_for_window_tool_json());
    }
    if !has_list_screens {
        tools.push(synthetic_list_screens_tool_json());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_actions_schema_advertises_observe_screenshot_default_false() {
        let def = synthetic_batch_actions_tool_json();
        let prop = &def["inputSchema"]["properties"]["observe_screenshot"];
        assert_eq!(prop["type"], "boolean");
        assert_eq!(prop["default"], false);
    }

    #[test]
    fn augment_creates_properties_when_driver_schema_has_none() {
        let mut schema = json!({ "type": "object" });
        let desc = augment_computer_tool_schema("get_window_state", Some("Walk"), &mut schema);
        assert!(desc.as_deref().is_some_and(|d| d.contains("content_only")));
        assert_eq!(schema["properties"]["content_only"]["type"], "boolean");
        assert_eq!(schema["properties"]["content_only"]["default"], false);
        assert!(schema["properties"]["exclude_offscreen"].is_object());
    }

    #[test]
    fn synthetic_wait_and_scroll_schemas_pin_defaults() {
        let wait = synthetic_wait_for_change_tool_json();
        assert_eq!(wait["name"], "wait_for_change");
        assert_eq!(
            wait["inputSchema"]["properties"]["timeout_ms"]["default"],
            5000
        );
        assert_eq!(
            wait["inputSchema"]["properties"]["timeout_ms"]["maximum"],
            30000
        );
        // The default tick is a light `list_windows` revision/title probe, so
        // the 250ms full-walk floor dropped to 100ms.
        assert_eq!(
            wait["inputSchema"]["properties"]["poll_ms"]["default"],
            LIGHT_POLL_MS_DEFAULT
        );
        assert_eq!(
            wait["inputSchema"]["properties"]["poll_ms"]["minimum"],
            LIGHT_POLL_MS_FLOOR
        );
        assert!(
            wait["inputSchema"]["properties"]["poll_ms"]["description"]
                .as_str()
                .is_some_and(|d| d.contains("no tree walk") && d.contains("250ms floor")),
            "the poll floor rationale must be visible to the model: {wait}"
        );

        let scroll = synthetic_scroll_into_view_tool_json();
        assert_eq!(scroll["name"], "scroll_into_view");
        assert_eq!(scroll["inputSchema"]["required"], json!(["element_token"]));
        assert_eq!(
            scroll["inputSchema"]["properties"]["max_scrolls"]["default"],
            6
        );
        assert_eq!(
            scroll["inputSchema"]["properties"]["max_scrolls"]["maximum"],
            20
        );
        // Re-read screenshots are pre-downscaled to the 1280x720 class.
        assert_eq!(
            scroll["inputSchema"]["properties"]["max_width"]["default"],
            SCREENSHOT_WIDTH
        );
        assert_eq!(
            scroll["inputSchema"]["properties"]["max_height"]["default"],
            SCREENSHOT_HEIGHT
        );

        let info = synthetic_wait_for_change_mcp_info("computer-x");
        assert_eq!(info.name, "wait_for_change");
        let info = synthetic_scroll_into_view_mcp_info("computer-x");
        assert_eq!(info.name, "scroll_into_view");
    }

    #[test]
    fn batch_schema_advertises_first_choice_and_single_walk_observe() {
        let def = synthetic_batch_actions_tool_json();
        let desc = def["description"].as_str().unwrap_or_default();
        assert!(desc.contains("FIRST CHOICE"), "{desc}");
        assert!(
            desc.contains("ONE tree walk"),
            "the single-walk guarantee must be stated: {desc}"
        );
        let props = &def["inputSchema"]["properties"];
        assert_eq!(props["observe_after"]["default"], false);
        assert_eq!(props["observe_screenshot"]["default"], false);
        assert!(
            props["observe_after"]["description"]
                .as_str()
                .is_some_and(|d| d.contains("gate") && d.contains("post-state")),
            "observe_after must say it doubles as the gate's post-read: {props}"
        );
        assert_eq!(
            props["observe_max_width"]["maximum"], MAX_SCREENSHOT_LONG_EDGE,
            "observe bounds use the same clamp as the read path"
        );
        assert_eq!(props["observe_max_height"]["minimum"], MIN_SCREENSHOT_LONG_EDGE);
    }

    #[test]
    fn action_tools_advertise_the_multi_step_batch_default() {
        // Every tool a batch can wrap points at the batch, so planning a
        // multi-step task does not start with N separate calls.
        for tool in BATCH_ALLOWED_TOOLS {
            let mut schema = json!({ "type": "object" });
            let desc = augment_computer_tool_schema(tool, Some("Act"), &mut schema)
                .unwrap_or_default();
            assert!(desc.contains("MULTI-STEP:"), "{tool}: {desc}");
            assert!(desc.contains("batch_actions"), "{tool}: {desc}");
        }
        // Reads never advertise it.
        let mut schema = json!({ "type": "object", "properties": {} });
        let desc = augment_computer_tool_schema("get_window_state", Some("Walk"), &mut schema)
            .unwrap_or_default();
        assert!(!desc.contains("MULTI-STEP:"), "{desc}");
    }

    #[test]
    fn get_window_state_advertises_pre_downscale_bounds() {
        let mut schema = json!({ "type": "object", "properties": {} });
        augment_computer_tool_schema("get_window_state", Some("Walk"), &mut schema);
        let width = &schema["properties"]["max_width"];
        assert_eq!(width["type"], "integer");
        assert_eq!(width["minimum"], MIN_SCREENSHOT_LONG_EDGE);
        assert_eq!(width["maximum"], MAX_SCREENSHOT_LONG_EDGE);
        assert_eq!(schema["properties"]["max_height"]["type"], "integer");
        assert!(
            width["description"]
                .as_str()
                .is_some_and(|d| d.contains("1280x720") && d.contains("long-edge")),
            "{width}"
        );
        // The driver's own bound keeps its own default when documented.
        let mut driver_doc = json!({
            "type": "object",
            "properties": { "max_image_dimension": { "type": "integer", "default": 960 } }
        });
        augment_computer_tool_schema("get_window_state", Some("Walk"), &mut driver_doc);
        assert_eq!(
            driver_doc["properties"]["max_image_dimension"]["default"], 960,
            "additive only: the KumoBot box is a separate key"
        );
    }

    #[test]
    fn augment_click_schema_adds_auto_scroll_default_false() {
        let mut schema = json!({ "type": "object" });
        let desc = augment_computer_tool_schema("click", Some("Click"), &mut schema);
        assert!(desc.as_deref().is_some_and(|d| d.contains("auto_scroll")));
        assert_eq!(schema["properties"]["auto_scroll"]["type"], "boolean");
        assert_eq!(schema["properties"]["auto_scroll"]["default"], false);
    }

    #[test]
    fn augment_click_family_schemas_add_auto_scroll() {
        // `execute_click_with_auto_scroll` handles the whole click
        // family, so `double_click`/`right_click` schemas (including
        // the bare-`{"type":"object"}` properties-creation path) must
        // advertise `auto_scroll` too.
        for tool in ["double_click", "right_click"] {
            let mut schema = json!({ "type": "object" });
            let desc = augment_computer_tool_schema(tool, Some("Click"), &mut schema);
            assert!(
                desc.as_deref().is_some_and(|d| d.contains("auto_scroll")),
                "{tool}: {desc:?}"
            );
            assert_eq!(
                schema["properties"]["auto_scroll"]["type"], "boolean",
                "{tool}"
            );
            assert_eq!(
                schema["properties"]["auto_scroll"]["default"], false,
                "{tool}"
            );
        }
    }

    #[test]
    fn augment_tools_list_reads_snake_case_input_schema() {
        let mut resp = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "tools": [{
                    "name": "get_window_state",
                    "description": "Walk",
                    "input_schema": {
                        "type": "object",
                        "properties": { "pid": { "type": "integer" } }
                    }
                }]
            }
        });
        augment_tools_list_response(&mut resp, "computer-ccddeeff");
        let tool = &resp["result"]["tools"][0];
        assert!(tool["inputSchema"]["properties"]["content_only"].is_object());
        assert!(tool["input_schema"]["properties"]["content_only"].is_object());
        assert_eq!(tool["input_schema"]["properties"]["pid"]["type"], "integer");
    }

    #[test]
    fn get_window_state_description_advertises_output_compression() {
        // The tree compressor + `[output_hint: …]` note are invisible to a
        // caller unless the description says so; `content_only` and
        // `exclude_offscreen` must survive that wording change.
        let mut schema =
            json!({ "type": "object", "properties": { "pid": { "type": "integer" } } });
        let desc = augment_computer_tool_schema("get_window_state", Some("Walk"), &mut schema)
            .unwrap_or_default();
        assert!(desc.contains("compressed"), "{desc}");
        assert!(desc.contains("output_hint"), "{desc}");
        assert!(desc.contains("max_elements"), "{desc}");
        assert_eq!(schema["properties"]["content_only"]["type"], "boolean");
        assert_eq!(schema["properties"]["exclude_offscreen"]["type"], "boolean");
        assert_eq!(schema["properties"]["pid"]["type"], "integer");
    }

    #[test]
    fn augment_get_window_state_adds_compact_default_false() {
        let mut schema = json!({ "type": "object", "properties": {} });
        augment_computer_tool_schema("get_window_state", Some("Walk"), &mut schema);
        let prop = &schema["properties"]["compact"];
        assert_eq!(prop["type"], "boolean");
        assert_eq!(prop["default"], false);
        assert!(
            prop["description"]
                .as_str()
                .is_some_and(|d| d.contains("first body text per container is kept")),
            "{prop}"
        );
    }

    #[test]
    fn augment_get_window_state_max_elements_documents_budget_without_clobbering() {
        // The budget `get_window_state` really consumes is the driver's
        // `max_elements`. A bare driver schema advertises none, leaving the
        // model unable to plan a read size, so the augmentation must add a
        // documented one.
        let mut bare = json!({ "type": "object" });
        augment_computer_tool_schema("get_window_state", Some("Walk"), &mut bare);
        let prop = &bare["properties"]["max_elements"];
        assert_eq!(prop["type"], "integer");
        assert_eq!(prop["minimum"], 1);
        assert_eq!(prop["maximum"], MAX_DRIVER_ELEMENTS);
        assert_eq!(prop["default"], 250);
        assert!(
            prop["description"]
                .as_str()
                .is_some_and(|d| d.contains("content_only") && d.contains("compact")),
            "{prop}"
        );

        // A driver that documents its own budget keeps it: additive only,
        // no re-defaulting.
        let mut driver_doc = json!({
            "type": "object",
            "properties": { "max_elements": { "type": "integer", "default": 400 } }
        });
        augment_computer_tool_schema("get_window_state", Some("Walk"), &mut driver_doc);
        assert_eq!(driver_doc["properties"]["max_elements"]["default"], 400);
        assert_eq!(driver_doc["properties"]["content_only"]["default"], false);
    }

    #[test]
    fn augment_type_text_notes_foreground_retry_without_new_parameter() {
        // Bare schema (no `properties` object): the note must still land,
        // and no driver-visible parameter may be invented for it.
        let mut schema = json!({ "type": "object" });
        let desc = augment_computer_tool_schema("type_text", Some("Type"), &mut schema)
            .unwrap_or_default();
        assert!(
            desc.contains(
                "automatically retries once with foreground delivery if the background delivery is unavailable"
            ),
            "{desc}"
        );
        assert!(
            desc.contains("no need to set delivery_mode:foreground yourself"),
            "{desc}"
        );
        assert!(schema.get("properties").is_none_or(|p| p
            .as_object()
            .is_some_and(|o| !o.contains_key("foreground_fallback"))));
    }

    #[test]
    fn synthetic_wait_for_window_and_list_screens_schemas_pin_defaults() {
        let wait = synthetic_wait_for_window_tool_json();
        assert_eq!(wait["name"], "wait_for_window");
        let props = &wait["inputSchema"]["properties"];
        assert_eq!(props["title_contains"]["type"], "string");
        assert_eq!(props["class_name"]["type"], "string");
        assert_eq!(props["pid"]["type"], "integer");
        assert_eq!(props["window_id"]["type"], "integer");
        assert_eq!(props["timeout_ms"]["default"], 5000);
        assert_eq!(props["timeout_ms"]["minimum"], 0);
        assert_eq!(props["timeout_ms"]["maximum"], 30000);
        assert_eq!(props["poll_ms"]["default"], 500);
        assert_eq!(props["poll_ms"]["minimum"], 250);
        assert_eq!(props["poll_ms"]["maximum"], 2000);
        assert!(
            wait["description"]
                .as_str()
                .is_some_and(|d| d.contains("popup")),
            "{wait}"
        );

        let screens = synthetic_list_screens_tool_json();
        assert_eq!(screens["name"], "list_screens");
        assert_eq!(screens["inputSchema"]["properties"], json!({}));
        assert!(
            screens["description"]
                .as_str()
                .is_some_and(|d| d.contains("mixed-DPI")),
            "{screens}"
        );

        let info = synthetic_wait_for_window_mcp_info("computer-x");
        assert_eq!(info.name, "wait_for_window");
        let info = synthetic_list_screens_mcp_info("computer-x");
        assert_eq!(info.name, "list_screens");

        // `scroll_into_view` captions the final read's screenshot by default.
        let scroll = synthetic_scroll_into_view_tool_json();
        let shot = &scroll["inputSchema"]["properties"]["include_screenshot"];
        assert_eq!(shot["type"], "boolean");
        assert_eq!(shot["default"], true);
    }

    #[test]
    fn augment_tools_list_adds_wait_for_window_and_list_screens() {
        let mut resp = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "tools": [{
                "name": "get_window_state",
                "description": "Walk",
                "inputSchema": { "type": "object", "properties": {} }
            }] }
        });
        augment_tools_list_response(&mut resp, "computer-ccddeeff");
        let tools = resp["result"]["tools"].as_array().unwrap();
        for name in [
            "batch_actions",
            "wait_for_change",
            "scroll_into_view",
            "wait_for_window",
            "list_screens",
        ] {
            assert!(tools.iter().any(|t| t["name"] == name), "{name} missing");
        }
        let count_before = tools.len();
        // Idempotent: a second pass must not duplicate the synthetics.
        augment_tools_list_response(&mut resp, "computer-ccddeeff");
        assert_eq!(
            resp["result"]["tools"].as_array().unwrap().len(),
            count_before
        );
    }

    #[test]
    fn batch_step_schema_advertises_caption() {
        let def = synthetic_batch_actions_tool_json();
        let step_caption =
            &def["inputSchema"]["properties"]["steps"]["items"]["properties"]["caption"];
        assert_eq!(step_caption["type"], "string");
        assert!(
            step_caption["description"]
                .as_str()
                .is_some_and(|d| d.contains("agent cursor")),
            "step caption description must say where it is shown: {step_caption}"
        );
    }

    #[test]
    fn augment_adds_caption_to_action_tools_only() {
        // Every tool that really DOES something gains the optional
        // `caption` (including on a bare driver schema); pure reads and
        // cursor motion do not.
        for tool in CAPTION_ACTION_TOOLS {
            let mut schema = json!({ "type": "object" });
            augment_computer_tool_schema(tool, Some("Act"), &mut schema);
            assert_eq!(
                schema["properties"]["caption"]["type"], "string",
                "{tool} must advertise `caption`"
            );
        }
        for tool in ["get_window_state", "get_desktop_state", "move_cursor"] {
            let mut schema = json!({
                "type": "object",
                "properties": { "pid": { "type": "integer" } }
            });
            augment_computer_tool_schema(tool, Some("Read"), &mut schema);
            assert!(
                schema["properties"].get("caption").is_none(),
                "{tool} must not advertise `caption`"
            );
        }
    }
}
