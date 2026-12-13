//! Tool schema augmentation and synthetic `batch_actions` descriptor for
//! `computer-` (`cua-driver`) MCP servers.

use kumo_proto::McpToolInfo;
use serde_json::{json, Value};

use super::{
    BATCH_ALLOWED_TOOLS, DEFAULT_BATCH_STEP_DELAY_MS, MAX_BATCH_STEPS, MAX_REPEAT_COUNT,
    MAX_STEP_DELAY_MS,
};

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
            "get_window_state" | "scroll" | "click" | "double_click" | "right_click"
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
            let extra = "KUMOBOT ENHANCEMENTS: `ui_tree_revision` is a small monotonic counter (1, 2, 3...). Pass `content_only: true` on browsers to skip toolbar/bookmarks chrome and read web content directly; offscreen web elements are tagged `[offscreen:above_toolbar]` / `[offscreen:below]` (pass `exclude_offscreen: true` to omit them). Output is compressed: empty structural wrapper rows (a `Group`/`Pane` with no label, value or own action) are dropped and their children re-indented in place, keeping every index and `[offscreen:…]` tag, and a large surviving tree gains an `[output_hint: …]` line pointing at `content_only: true` and a smaller `max_elements`.";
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

    updated_desc
}

/// JSON tool definition for `batch_actions` (proxy `tools/list`).
pub fn synthetic_batch_actions_tool_json() -> Value {
    json!({
        "name": "batch_actions",
        "description": "Execute a sequence of gated UI actions (click, double_click, right_click, drag, scroll, type_text, press_key, hotkey, set_value, move_cursor, bring_to_front) in one tool call. Every step enforces KumoBot's takeover, offscreen/chrome-overlap, and sensitive-form guards. Maximum 20 steps (25 total expanded actions with repeat).",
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
                "observe_after": { "type": "boolean", "default": false, "description": "If true, runs one `get_window_state` (`content_only: true`; `include_screenshot` follows `observe_screenshot`) after the batch and returns the fresh revision and tree." },
                "observe_screenshot": { "type": "boolean", "default": false, "description": "If true and `observe_after` is true, the post-batch `get_window_state` also requests a screenshot (`include_screenshot: true`) so a following `zoom` can use its latest read. Default false keeps the screenshot-free observe read." },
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
        "description": "Wait until the target window's ui_tree_revision or title changes (page load, navigation, new window), polling `get_window_state` internally without screenshots. Returns early on change; on timeout returns normally with `changed: false` (not an error). Target defaults to the last `get_window_state` window; pass `pid`/`window_id` to wait on a specific window.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "timeout_ms": { "type": "integer", "minimum": 0, "maximum": 30000, "default": 5000, "description": "Maximum wait in milliseconds (0-30000, default 5000)." },
                "poll_ms": { "type": "integer", "minimum": 250, "maximum": 2000, "default": 250, "description": "Poll interval in milliseconds (250-2000, default 250). The 250ms floor exists because every poll is a full `get_window_state` tree walk: at 100ms a 30s wait would issue ~300 full walks (heavy churn on the target app and the driver). A lightweight read is separate future work; until then the floor keeps polling honest." },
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
                "session": { "type": "string", "description": "Optional session label passed through to scrolls/reads." }
            }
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
        assert_eq!(wait["inputSchema"]["properties"]["poll_ms"]["default"], 250);
        assert_eq!(wait["inputSchema"]["properties"]["poll_ms"]["minimum"], 250);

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

        let info = synthetic_wait_for_change_mcp_info("computer-x");
        assert_eq!(info.name, "wait_for_change");
        let info = synthetic_scroll_into_view_mcp_info("computer-x");
        assert_eq!(info.name, "scroll_into_view");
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
}
