//! Tool schema augmentation and synthetic `batch_actions` descriptor for
//! `computer-` (`cua-driver`) MCP servers.

use kumo_proto::{McpToolInfo, COMPUTER_TOOL_ALLOWLIST};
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

/// The `// Reading.` prefix length of [`COMPUTER_TOOL_ALLOWLIST`] (proto
/// `mcp.rs`), the same boundary `kumo-mcp::proxy` and the agent policy gate
/// index with. The augmentation must not advertise the approval claim on a
/// read: reads are exempt from the gate, so a `risk` field there would ask
/// the model for a decision nothing consumes.
///
/// The boundary is pinned by `risk_claim_boundary_matches_the_proto_allowlist`
/// below, so a reordered proto list fails loudly instead of silently widening
/// or narrowing the advertised set.
const COMPUTER_READING_SECTION_LEN: usize = 17;

/// Whether `tool_name` is a `computer-` driver tool from the `// Actions.`
/// partition of [`COMPUTER_TOOL_ALLOWLIST`] — a tool that mutates the desktop
/// and therefore carries the KumoBot approval claim.
///
/// Exact whole-name match: this runs on the driver's own advertised names,
/// the same matching rule [`BATCH_ALLOWED_TOOLS`] and [`CAPTION_ACTION_TOOLS`]
/// use. Synthetics are not in the proto driver partition, so `batch_actions`
/// advertises its claim in its own schema instead.
fn is_driver_action_tool(tool_name: &str) -> bool {
    COMPUTER_TOOL_ALLOWLIST
        .iter()
        .skip(COMPUTER_READING_SECTION_LEN)
        .any(|action| *action == tool_name)
}

/// Schema description for the KumoBot-only `risk` approval claim.
///
/// This is the only place the model can learn what the gate expects, so the
/// wording states all three facts the gate acts on: the claim is required in
/// the automatic mode, a `low` claim never overrides the hard class, and a
/// missing claim is an approval request rather than an implicit pass. The
/// argument itself is stripped before the driver is called
/// (`kumo-agent::computer_gate::driver_dispatch_args`), which the text says
/// outright so the model does not expect the driver to read it.
const RISK_PARAM_DESCRIPTION: &str =
    "KumoBot approval claim (stripped before the driver call, so only KumoBot reads it): required in the automatic (Otomatik) approval mode — declare \"high\" when this action can have an irreversible or hard consequence (money, deletion, publishing, sending, sharing, signing in/out, changing the bot's own identity), \"low\" for a routine, harmless step. The hard class (send/delete/pay/share/publish/identity — gönder/sil/öde/paylaş/yayınla/kimlik) always asks in the asking modes whatever you declare, so a wrong \"low\" never widens that baseline. A call with no `risk` claim is treated as an approval request.";

/// One-line default-path note appended to every tool `batch_actions` can
/// wrap: multi-step work belongs in a batch, not in a call per step.
const MULTI_STEP_HINT: &str = "MULTI-STEP: for two or more UI steps on the same window, call `batch_actions` once (same gated steps, one tool call, and it ends with a single observation by default — `observe_after` defaults to true — instead of a follow-up `get_window_state`) instead of issuing one call per step. A cheap between-step check stops the batch at the first step whose assumed window/target no longer holds and returns partial results.";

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
    // hole). Create the object for the tools that insert params, which
    // includes every action tool (the bare ones there are exactly the tools
    // that would otherwise lose the `risk` claim).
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
        ) || is_driver_action_tool(tool_name),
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

        // The approval claim the gate reads from this call's own arguments.
        // Actions only: a read is exempt from the gate, so it advertises
        // nothing extra.
        if is_driver_action_tool(tool_name) {
            props.insert(
                "risk".to_string(),
                json!({
                    "type": "string",
                    "enum": ["low", "high"],
                    "description": RISK_PARAM_DESCRIPTION,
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
        "description": "FIRST CHOICE for any task that needs two or more UI steps on the same window: execute a whole sequence (click, double_click, right_click, drag, scroll, type_text, press_key, hotkey, set_value, move_cursor, bring_to_front) in ONE tool call instead of one call per step. Every step enforces KumoBot's takeover, offscreen/chrome-overlap, and sensitive-form guards. Maximum 20 steps (25 total expanded actions with repeat). The batch ends with a single fresh observation (`content_only` tree + revision) unless `observe_after: false`: that read IS the post-state read (the dispatch gate skips its own post-read when the batch already observed), so a batch costs exactly ONE tree walk rather than a walk plus a follow-up `get_window_state`. Before each step one cheap check confirms that step's own assumed window/target still holds: a `list_windows` enumeration (window list only, no tree walk) plus at most one OS window-visibility probe per window per batch; if the picture no longer holds, the batch stops there and returns partial results with `aborted_at_step` and `abort_reason` instead of firing the remaining steps on a stale picture. `executed` counts only actions that actually fired; a step a guard refused is reported in `rejected`. A batch is itself an action: declare its `risk` at the top level (required in the automatic approval mode, same rule as the single action tools).",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["steps"],
            "properties": {
                "pid": { "type": "integer", "description": "Default target process ID for steps that omit pid/element_token." },
                "window_id": { "type": "integer", "description": "Default target HWND for steps that omit window_id/element_token." },
                "session": { "type": "string", "description": "Optional session label passed through to steps." },
                "delay_ms": { "type": "integer", "minimum": 0, "maximum": MAX_STEP_DELAY_MS, "default": DEFAULT_BATCH_STEP_DELAY_MS, "description": "Default pause in milliseconds between expanded steps (0-2000)." },
                "stop_on_error": { "type": "boolean", "default": true, "description": "Stop immediately when a step fails (default true). A between-step predicate mismatch stops the batch regardless of this flag: the remaining steps were planned against a picture that no longer holds." },
                "risk": { "type": "string", "enum": ["low", "high"], "description": RISK_PARAM_DESCRIPTION },
                "foreground_fallback": { "type": "boolean", "default": false, "description": "If a step fails with `background_unavailable`, retry that step with `delivery_mode: \"foreground\"`." },
                "observe_after": { "type": "boolean", "default": true, "description": "Defaults to true: the batch ends with exactly ONE `get_window_state` (`content_only: true`; `include_screenshot` follows `observe_screenshot`) and returns the fresh revision and tree. This read is also the gate's post-state read, so the batch costs one tree walk total; that is why it is on by default and why a follow-up `get_window_state` is unnecessary. Set false only when no observation is wanted at all." },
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
                                "description": "Arguments for that tool. Declare the approval claim once, as the batch's top-level `risk` (`\"low\"`/`\"high\"`, the same rule as the single action tools): a `risk` key inside these args is tolerated for readability but is KumoBot's claim rather than a driver argument — it is stripped before the step reaches the driver, and the top-level claim is the one the approval gate reads."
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
                "risk": { "type": "string", "enum": ["low", "high"], "description": RISK_PARAM_DESCRIPTION },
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

/// JSON tool definition for `computer_goal_step` (proxy `tools/list`).
///
/// This is the **announcement** only: the body lives in the agent loop
/// (`kumo-agent`), so the middleware/relay dispatch arm fails closed instead
/// of forwarding. The prose has to carry three facts the model needs:
/// one call for a multi-step goal, a fast decision model picks each step's
/// element, and an unsure step clicks nothing and returns the candidates.
pub fn synthetic_goal_step_tool_json() -> Value {
    json!({
        "name": "computer_goal_step",
        "description": "Run a multi-step goal on the computer from ONE call: state the outcome (e.g. \"fill the support form and report the ticket id\") and the agent loop plans and executes the steps, with a fast decision model choosing each step's element. Prefer this over hand-written `batch_actions` when you cannot name every step up front: you give the goal, not the clicks. An unsure step clicks nothing and returns the candidates so the caller can re-aim; every fired step passes the same takeover, offscreen/chrome-overlap, sensitive-form and approval gates as a single action. It runs in the agent loop, not as a driver call, so a transport that only forwards to the driver cannot execute it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "goal": {
                    "type": "string",
                    "description": "The outcome to reach, in one or two sentences (\"submit the form and report the ticket id\"). Describe the target state, not a click list: the per-step element choice is the decision model's job."
                },
                "max_steps": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 8,
                    "default": 8,
                    "description": "Step budget for this goal (1-8, default 8). The run stops at the budget and reports what it reached; raise it only when a goal genuinely needs more than eight desktop steps."
                }
            },
            "required": ["goal"]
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

/// `McpToolInfo` counterpart of `computer_goal_step` for `McpManager`.
pub fn synthetic_goal_step_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_goal_step_tool_json())
}

/// Whether `raw_tool` on a `browser-` (Playwright clone) server changes page
/// or session state — the action side of the proto read partition.
///
/// The partition itself is [`kumo_proto::BROWSER_READ_TOOLS`] via
/// [`kumo_proto::is_browser_read_tool`]: navigation, clicks, typing, form
/// fills, key presses, uploads, dialog handling, tab/window actions and JS
/// evaluation are actions; the snapshot/screenshot/find/console/network/wait
/// family only observes. Reusing the proto predicate is what the approval
/// gate itself asks, so the advertised claim set and the gated set cannot
/// drift into two hand-kept name lists.
fn is_browser_action_tool(raw_tool: &str) -> bool {
    !kumo_proto::is_browser_read_tool(raw_tool)
}

/// Augment one `browser-` (Playwright clone) tool schema with the KumoBot
/// approval claim, in place; returns the description to write back.
///
/// Why this exists: the gate (`kumo-agent::policy`) gates `browser-` tools
/// too — a read is exempt, everything else asks or decides by the claim —
/// but a Playwright schema has no way to state that claim, so in the
/// automatic mode the model could not declare anything and every action
/// would have had to fall back to a prompt (or, before the claim existed,
/// pass silently). The claim is therefore advertised on exactly the action
/// side of the proto read partition.
///
/// `risk` is inserted in the same shape the `computer-` driver tools use
/// ([`RISK_PARAM_DESCRIPTION`]), including the `properties`-creation arm for
/// a tool that ships a bare `{"type": "object"}`.
pub fn augment_browser_tool_schema(
    tool_name: &str,
    description: Option<&str>,
    input_schema: &mut Value,
) -> Option<String> {
    let mut updated_desc = description.map(str::to_string);
    if !is_browser_action_tool(tool_name) {
        return updated_desc;
    }
    if let Some(obj) = input_schema.as_object_mut() {
        let props = obj.entry("properties").or_insert_with(|| json!({}));
        if !props.is_object() {
            *props = json!({});
        }
    }
    if let Some(props) = input_schema
        .get_mut("properties")
        .and_then(Value::as_object_mut)
    {
        props.insert(
            "risk".to_string(),
            json!({
                "type": "string",
                "enum": ["low", "high"],
                "description": RISK_PARAM_DESCRIPTION,
            }),
        );
    }
    // The claim is invisible in a Playwright description, so the prose
    // points at it once (idempotent: a re-augmentation must not stack it).
    const BROWSER_RISK_NOTE: &str = "KUMOBOT ENHANCEMENTS: pass `risk` (\"low\" or \"high\") in this call — the automatic (Otomatik) approval mode requires it, a call with no claim asks, and the hard class always asks whatever you declare.";
    let already = updated_desc
        .as_deref()
        .is_some_and(|d| d.contains("KUMOBOT ENHANCEMENTS: pass `risk`"));
    if !already {
        updated_desc = Some(match updated_desc {
            Some(d) if !d.trim().is_empty() => format!("{d}\n\n{BROWSER_RISK_NOTE}"),
            _ => BROWSER_RISK_NOTE.to_string(),
        });
    }
    updated_desc
}

/// Augment a full MCP `tools/list` JSON-RPC response for a computer-surface
/// server: the `computer-` driver gets the KumoBot parameters and the
/// synthetic tools, a `browser-` (Playwright clone) server gets only the
/// approval claim on its action tools (its own tool set is not ours to
/// extend).
pub fn augment_tools_list_response(response: &mut Value, server_id: &str) {
    if !kumo_proto::is_computer_surface_server(server_id) {
        return;
    }
    let is_browser_surface = server_id.starts_with("browser-");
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
    let mut has_goal_step = false;
    for tool in tools.iter_mut() {
        let Some(name) = tool.get("name").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        // Every synthetic below is a `computer-` driver addition; a
        // `browser-` server never serves them.
        if !is_browser_surface {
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
            if name == "computer_goal_step" {
                has_goal_step = true;
                continue;
            }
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
        let new_desc = if is_browser_surface {
            augment_browser_tool_schema(&name, existing_desc.as_deref(), &mut schema)
        } else {
            augment_computer_tool_schema(&name, existing_desc.as_deref(), &mut schema)
        };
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
    if is_browser_surface {
        return;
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
    if !has_goal_step {
        tools.push(synthetic_goal_step_tool_json());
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
        assert_eq!(
            props["observe_after"]["default"], true,
            "a batch observes by default: one walk per batch, not a walk + a follow-up read"
        );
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
            "computer_goal_step",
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
    fn goal_step_is_announced_with_its_full_schema() {
        // The announcement is the whole contract of this package: the model
        // has to see the goal tool on a `computer-` surface with `goal`
        // required and a bounded `max_steps`.
        let def = synthetic_goal_step_tool_json();
        assert_eq!(def["name"], "computer_goal_step");
        assert_eq!(def["inputSchema"]["type"], "object");
        let goal = &def["inputSchema"]["properties"]["goal"];
        assert_eq!(goal["type"], "string");
        assert!(
            goal["description"]
                .as_str()
                .is_some_and(|d| d.contains("outcome")),
            "the goal parameter must ask for an outcome, not a click list: {goal}"
        );
        let max_steps = &def["inputSchema"]["properties"]["max_steps"];
        assert_eq!(max_steps["type"], "integer");
        assert_eq!(max_steps["minimum"], 1);
        assert_eq!(max_steps["maximum"], 8);
        assert_eq!(max_steps["default"], 8);
        assert_eq!(def["inputSchema"]["required"], json!(["goal"]));
        assert_eq!(def["inputSchema"]["properties"].as_object().unwrap().len(), 2);
        // The prose has to carry the three facts the model needs to pick this
        // over a hand-written batch: one call per goal, a fast decision model
        // per step, and an unsure step that clicks nothing.
        let desc = def["description"].as_str().unwrap_or_default();
        for needle in ["ONE call", "fast decision model", "clicks nothing"] {
            assert!(desc.contains(needle), "missing {needle:?}: {desc}");
        }
        let info = synthetic_goal_step_mcp_info("computer-x");
        assert_eq!(info.name, "computer_goal_step");
        assert_eq!(info.server_id, "computer-x");
        assert_eq!(info.input_schema, def["inputSchema"]);

        // Augmented onto a real `tools/list` response (the advertisement path
        // the model reads), and only onto a `computer-` surface.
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
        let announced = resp["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "computer_goal_step")
            .unwrap_or_else(|| panic!("computer_goal_step must be announced: {resp}"));
        assert_eq!(announced["inputSchema"], def["inputSchema"]);
        let mut browser = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "tools": [{
                "name": "browser_navigate",
                "description": "Go",
                "inputSchema": { "type": "object", "properties": {} }
            }] }
        });
        augment_tools_list_response(&mut browser, "browser-ccddeeff");
        assert!(
            !browser["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "computer_goal_step"),
            "the goal tool is a driver surface addition, never a browser one: {browser}"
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

    #[test]
    fn risk_claim_boundary_matches_the_proto_allowlist() {
        // The claim set is derived from the proto `// Actions.` partition,
        // not from a private copy of names. Pinning the two boundary
        // neighbours makes a reordered proto list fail here instead of
        // silently advertising `risk` on a read (or losing it on an
        // action).
        assert_eq!(COMPUTER_READING_SECTION_LEN, 17);
        assert_eq!(
            COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN - 1],
            "clipboard_read"
        );
        assert_eq!(COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN], "click");
        for read in &COMPUTER_TOOL_ALLOWLIST[..COMPUTER_READING_SECTION_LEN] {
            assert!(!is_driver_action_tool(read), "{read} is a read");
        }
        for action in &COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN..] {
            assert!(is_driver_action_tool(action), "{action} is an action");
        }
        // Synthetics are not in the driver partition: `batch_actions`
        // declares its claim in its own schema, not through this predicate.
        assert!(!is_driver_action_tool("batch_actions"));
        assert!(!is_driver_action_tool("scroll_into_view"));
    }

    #[test]
    fn action_tools_advertise_the_risk_claim_and_reads_do_not() {
        // The approval claim is the heart of the gate and was invisible to
        // the model: every `computer-` action must advertise it, including
        // on a bare `{"type": "object"}` driver schema (the arm that creates
        // `properties`).
        for action in &COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN..] {
            let mut schema = json!({ "type": "object" });
            augment_computer_tool_schema(action, Some("Act"), &mut schema);
            let prop = &schema["properties"]["risk"];
            assert_eq!(prop["type"], "string", "{action} must advertise `risk`");
            assert_eq!(
                prop["enum"],
                json!(["low", "high"]),
                "{action}: the claim is exactly low|high"
            );
            assert_eq!(
                prop["description"].as_str(),
                Some(RISK_PARAM_DESCRIPTION),
                "{action}: one wording, no per-tool drift"
            );
        }

        // Reads are exempt from the gate, so they must not advertise a
        // claim nothing consumes — not even on the tools whose schema is
        // otherwise augmented.
        for read in &COMPUTER_TOOL_ALLOWLIST[..COMPUTER_READING_SECTION_LEN] {
            let mut schema = json!({ "type": "object" });
            augment_computer_tool_schema(read, Some("Read"), &mut schema);
            assert!(
                schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_none_or(|props| !props.contains_key("risk")),
                "{read} is a read and must not advertise `risk`: {schema}"
            );
        }
        let mut synthetic_read = json!({ "type": "object", "properties": {} });
        augment_computer_tool_schema("wait_for_change", Some("Wait"), &mut synthetic_read);
        assert!(
            synthetic_read["properties"].get("risk").is_none(),
            "synthetic reads are exempt too"
        );

        // `scroll_into_view` is an acting synthetic (it scrolls the desktop),
        // so the gate treats it as an action and it must let the model
        // declare the claim as well; the read synthetics above do not.
        let scroll = synthetic_scroll_into_view_tool_json();
        assert_eq!(
            scroll["inputSchema"]["properties"]["risk"]["enum"],
            json!(["low", "high"]),
            "the acting synthetic advertises the claim"
        );
        assert_eq!(
            scroll["inputSchema"]["properties"]["risk"]["description"].as_str(),
            Some(RISK_PARAM_DESCRIPTION)
        );
    }

    #[test]
    fn risk_claim_description_states_the_gate_contract() {
        // A model that cannot read the contract out of the description
        // still declares nothing, which is the hole this field closes.
        let desc = RISK_PARAM_DESCRIPTION;
        assert!(
            desc.contains("automatic") && desc.contains("Otomatik"),
            "the mode the claim is required in must be named: {desc}"
        );
        assert!(
            desc.contains("irreversible") && desc.contains("routine"),
            "high/low must be stated in consequence terms: {desc}"
        );
        for class in ["send", "delete", "pay", "share", "publish", "identity"] {
            assert!(
                desc.contains(class),
                "the hard class must be enumerable from the text: {class} missing in {desc}"
            );
        }
        assert!(
            desc.contains("whatever you declare"),
            "a wrong `low` must not be advertised as widening the baseline: {desc}"
        );
        assert!(
            desc.contains("no `risk` claim is treated as an approval request"),
            "missing must read as asking, not as a pass: {desc}"
        );
        assert!(
            desc.contains("stripped before the driver call"),
            "the model must not expect the driver to read the claim: {desc}"
        );
    }

    #[test]
    fn batch_actions_schema_advertises_the_risk_claim_top_level_and_per_step() {
        let def = synthetic_batch_actions_tool_json();
        let props = &def["inputSchema"]["properties"];
        assert_eq!(props["risk"]["type"], "string");
        assert_eq!(props["risk"]["enum"], json!(["low", "high"]));
        assert_eq!(
            props["risk"]["description"].as_str(),
            Some(RISK_PARAM_DESCRIPTION),
            "the batch reuses the single-action wording"
        );
        // Every batch step is an action too: the step's own args carry the
        // same claim shape, and the step-args description points at it.
        let step_args = &props["steps"]["items"]["properties"]["args"];
        assert_eq!(step_args["type"], "object");
        assert!(
            step_args["description"]
                .as_str()
                .is_some_and(|d| d.contains("risk") && d.contains("top-level")),
            "step args must document the per-step claim: {step_args}"
        );
        assert!(
            def["description"]
                .as_str()
                .is_some_and(|d| d.contains("risk") && d.contains("automatic")),
            "the batch description must name the claim too: {}",
            def["description"]
        );
        // The top-level claim rides no structural `required` list: in
        // `ask_all` every changing action asks anyway and `open` asks
        // nothing, so the mode rule lives in the description instead of
        // breaking those two modes' calls.
        assert_eq!(def["inputSchema"]["required"], json!(["steps"]));
    }

    #[test]
    fn browser_servers_advertise_the_risk_claim_on_actions_only() {
        // The gate covers `browser-` (Playwright clone) tools too, so the
        // claim must be visible there as well — on the action side of the
        // proto read partition only.
        let mut resp = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "tools": [
                // Actions: page/session state changes.
                { "name": "browser_click", "description": "Click", "inputSchema": { "type": "object" } },
                { "name": "browser_type", "description": "Type", "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } } } },
                { "name": "browser_fill_form", "description": "Fill", "inputSchema": { "type": "object" } },
                { "name": "browser_navigate", "description": "Go", "inputSchema": { "type": "object" } },
                { "name": "browser_press_key", "description": "Key", "inputSchema": { "type": "object" } },
                { "name": "browser_handle_dialog", "description": "Dialog", "inputSchema": { "type": "object" } },
                // Reads: every name in the proto partition, never claimed.
                { "name": "browser_snapshot", "description": "Snap", "inputSchema": { "type": "object" } },
                { "name": "browser_take_screenshot", "description": "Shot", "inputSchema": { "type": "object" } },
                { "name": "browser_find", "description": "Find", "inputSchema": { "type": "object" } },
                { "name": "browser_console_messages", "description": "Console", "inputSchema": { "type": "object" } },
                { "name": "browser_network_requests", "description": "Net", "inputSchema": { "type": "object" } },
                { "name": "browser_wait_for", "description": "Wait", "inputSchema": { "type": "object" } }
            ] }
        });
        augment_tools_list_response(&mut resp, "browser-ccddeeff");
        let tools = resp["result"]["tools"].as_array().unwrap();
        assert_eq!(
            tools.len(),
            12,
            "a browser- server gains no synthetic computer tools"
        );
        for tool in tools {
            let name = tool["name"].as_str().unwrap();
            if kumo_proto::is_browser_read_tool(name) {
                assert!(
                    tool["inputSchema"]["properties"].get("risk").is_none(),
                    "{name} is a browser read and must not advertise `risk`: {tool}"
                );
                continue;
            }
            let prop = &tool["inputSchema"]["properties"]["risk"];
            assert_eq!(prop["type"], "string", "{name} must advertise `risk`");
            assert_eq!(prop["enum"], json!(["low", "high"]), "{name}");
            assert_eq!(
                prop["description"].as_str(),
                Some(RISK_PARAM_DESCRIPTION),
                "{name}: the same wording as the driver tools"
            );
            assert!(
                tool["description"]
                    .as_str()
                    .is_some_and(|d| d.contains("KUMOBOT ENHANCEMENTS: pass `risk`")),
                "{name}: the description must point at the claim: {tool}"
            );
        }
        // A bare `{"type": "object"}` schema gains the properties object;
        // a driver property that already exists is untouched.
        assert_eq!(
            tools[0]["inputSchema"]["properties"]["risk"]["enum"],
            json!(["low", "high"]),
            "the properties-creation arm runs for browser actions too"
        );
        assert_eq!(tools[1]["inputSchema"]["properties"]["text"]["type"], "string");
        assert_eq!(tools[1]["inputSchema"]["properties"]["risk"]["type"], "string");
        // No synthetic tool is appended, and no `computer-` key is invented
        // on a Playwright schema (auto_scroll/content_only are driver-only).
        for tool in resp["result"]["tools"].as_array().unwrap() {
            for driver_key in ["content_only", "max_elements", "auto_scroll", "repeat"] {
                assert!(
                    tool["inputSchema"]["properties"].get(driver_key).is_none(),
                    "{} must not gain the driver-only `{driver_key}`",
                    tool["name"]
                );
            }
        }
    }

    #[test]
    fn browser_action_partition_reuses_the_proto_read_rule() {
        // One source: the proto read partition. No second name list here.
        for read in kumo_proto::BROWSER_READ_TOOLS {
            assert!(!is_browser_action_tool(read), "{read} is a browser read");
            let mut schema = json!({ "type": "object" });
            augment_browser_tool_schema(read, Some("Read"), &mut schema);
            assert!(
                schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_none_or(|props| !props.contains_key("risk")),
                "{read}: a read advertises no claim, and no `properties` is created"
            );
        }
        for action in [
            "browser_click",
            "browser_type",
            "browser_fill_form",
            "browser_navigate",
            "browser_press_key",
            "browser_handle_dialog",
            "browser_evaluate",
            "browser_drag",
            "browser_file_upload",
            "browser_tab_close",
        ] {
            assert!(is_browser_action_tool(action), "{action} is an action");
        }
        // The proto matcher folds camelCase, and the claim rule reuses it:
        // `browserSnapshot` is still the read, `browserClick` still the action.
        assert!(!is_browser_action_tool("browserSnapshot"));
        assert!(is_browser_action_tool("browserClick"));

        // The prose note is added once: re-augmentation must not stack it.
        let mut schema = json!({ "type": "object" });
        let desc =
            augment_browser_tool_schema("browser_click", Some("Click"), &mut schema)
                .unwrap_or_default();
        assert_eq!(desc.matches("KUMOBOT ENHANCEMENTS").count(), 1, "{desc}");
        let mut again = json!({ "type": "object" });
        let twice =
            augment_browser_tool_schema("browser_click", Some(desc.as_str()), &mut again)
                .unwrap_or_default();
        assert_eq!(twice.matches("KUMOBOT ENHANCEMENTS").count(), 1, "{twice}");
    }
}
