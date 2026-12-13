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
            let extra = "KUMOBOT ENHANCEMENTS: `ui_tree_revision` is a small monotonic counter (1, 2, 3...). Pass `content_only: true` on browsers to skip toolbar/bookmarks chrome and read web content directly; offscreen web elements are tagged `[offscreen:above_toolbar]` / `[offscreen:below]` (pass `exclude_offscreen: true` to omit them).";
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
                "observe_after": { "type": "boolean", "default": false, "description": "If true, runs one `get_window_state` (`content_only: true`, `include_screenshot: false`) after the batch and returns the fresh revision and tree." },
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
    for tool in tools.iter_mut() {
        let Some(name) = tool.get("name").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if name == "batch_actions" {
            has_batch = true;
            continue;
        }
        let existing_desc = tool
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut schema = tool
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
        let new_desc = augment_computer_tool_schema(&name, existing_desc.as_deref(), &mut schema);
        if let Some(obj) = tool.as_object_mut() {
            obj.insert("inputSchema".to_string(), schema);
            if let Some(desc) = new_desc {
                obj.insert("description".to_string(), Value::String(desc));
            }
        }
    }
    if !has_batch {
        tools.push(synthetic_batch_actions_tool_json());
    }
}
