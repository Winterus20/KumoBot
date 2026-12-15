//! Tool schema augmentation and synthetic `batch_actions` descriptor for
//! `computer-` (`cua-driver`) MCP servers.

use kumo_proto::{McpToolInfo, COMPUTER_TOOL_ALLOWLIST};
use serde_json::{json, Value};

use kumo_computer::semantic::{MAX_REPEAT, MAX_STEP_WAIT_MS, MAX_STEPS};

use super::{BATCH_ALLOWED_TOOLS, CAPTION_ACTION_TOOLS, MAX_DRIVER_ELEMENTS,
    MAX_REPEAT_COUNT, MAX_SCREENSHOT_LONG_EDGE, MAX_STEP_DELAY_MS, MIN_SCREENSHOT_LONG_EDGE};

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

/// One-line default-path note appended to every driver action tool: a
/// multi-step plan belongs in `computer_act`, not in a call per step.
///
/// The driver verbs themselves are engine-internal (withheld from the model
/// surface), so the note is what an internal caller and the schema-augmentation
/// tests still see.
const MULTI_STEP_HINT: &str = "MULTI-STEP: for two or more UI steps on the same window, prefer the semantic `computer_act` (one call, steps in order, first failure stops the batch, ONE consolidated observation at the end) instead of issuing one call per step. `computer_act` refuses to reuse a token whose last action left the tree revision unchanged (Unverified).";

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

/// UI verbs `computer_act` accepts (the engine's `StepVerb` vocabulary plus
/// the `tool` alias spelling).
const SEMANTIC_STEP_VERBS: &[&str] = &[
    "click",
    "double_click",
    "right_click",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "hotkey",
    "set_value",
    "wait",
    "focus",
    "invoke_menu",
    "launch_app",
];

/// The four semantic tool definitions, in the surface's stable order.
fn semantic_tool_defs() -> Vec<Value> {
    vec![
        synthetic_computer_act_tool_json(),
        synthetic_computer_find_tool_json(),
        synthetic_computer_check_tool_json(),
        synthetic_computer_say_tool_json(),
    ]
}

/// Schema description for the optional `window` object shared by the
/// semantic tools: the window the call is bound to.
const WINDOW_PARAM_DESCRIPTION: &str =
    "Bind this call to one window (`pid` + `window_id`). Defaults to the window of your last `computer_find`/`computer_act` read; the steps and the final observation then address exactly that window instead of whatever happens to have focus.";

/// The `window` object every semantic tool accepts.
fn window_param_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "pid": { "type": "integer", "description": "Target process id." },
            "window_id": { "type": "integer", "description": "Target window handle." }
        },
        "description": WINDOW_PARAM_DESCRIPTION
    })
}

/// JSON tool definition for `computer_act` (proxy `tools/list`).
pub fn synthetic_computer_act_tool_json() -> Value {
    json!({
        "name": "computer_act",
        "description": "Execute an ordered batch of UI steps on ONE window in a single call. Steps run in the given order; the first failure stops the batch, so the remaining steps never fire on a stale picture and the result names the step it stopped at. Exactly ONE consolidated observation (compact content tree + revision) is returned at the end, so a batch costs one tree walk instead of a walk per step. Every step is resolved before it runs: a `target` that is ambiguous returns the candidate list and executes nothing further, a token whose last action was Unverified (the tree revision did not change) is refused on reuse, sensitive/password fields and off-screen targets are refused before anything fires. Supported verbs: click, double_click, right_click, drag, scroll, type_text, press_key, hotkey, set_value, wait, focus, invoke_menu, launch_app. `risk` is the approval claim for this call (required in the automatic/Otomatik mode); `caption` is a short step narration shown beside the agent cursor.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["steps"],
            "properties": {
                "steps": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_STEPS,
                    "description": "Ordered steps (1-20). The first failing step stops the batch.",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "verb": {
                                "type": "string",
                                "enum": SEMANTIC_STEP_VERBS,
                                "description": "What this step does. `tool` is an accepted alias of this same field."
                            },
                            "tool": {
                                "type": "string",
                                "enum": SEMANTIC_STEP_VERBS,
                                "description": "Alias of `verb` (one of the two is required)."
                            },
                            "target": {
                                "type": "string",
                                "description": "Target as you name it: an element description (`\"Kaydet düğmesi\"`), a `650,560` coordinate pair, or an `element_token` from `computer_find`/the previous observation. A token the last read no longer holds is refused instead of guessed."
                            },
                            "text": {
                                "type": "string",
                                "description": "Text to type (`type_text`), value to set (`set_value`), drag destination coordinates (`drag`), or the menu path (`invoke_menu`)."
                            },
                            "keys": {
                                "type": "string",
                                "description": "Key or key combination (`press_key`: `Enter`; `hotkey`: `Ctrl+S`)."
                            },
                            "direction": {
                                "type": "string",
                                "enum": ["up", "down"],
                                "description": "Scroll direction (`scroll`)."
                            },
                            "repeat": {
                                "type": "integer",
                                "minimum": 1,
                                "maximum": MAX_REPEAT,
                                "default": 1,
                                "description": "Repeat count for this step (1-20)."
                            },
                            "wait_ms": {
                                "type": "integer",
                                "minimum": 0,
                                "maximum": MAX_STEP_WAIT_MS,
                                "default": 0,
                                "description": "Pause for this step (`wait` uses it as its duration; on a mutation it tells the adaptive settle to expect a load, upgrading the wait cap to the loading class)."
                            },
                            "risk": {
                                "type": "string",
                                "enum": ["low", "high"],
                                "description": RISK_PARAM_DESCRIPTION
                            },
                            "caption": {
                                "type": "string",
                                "description": CAPTION_PARAM_DESCRIPTION
                            }
                        }
                    }
                },
                "intent": {
                    "type": "string",
                    "description": "One line saying what the whole batch is for. Echoed back in the result; never forwarded to the driver."
                },
                "window": window_param_schema(),
                "risk": {
                    "type": "string",
                    "enum": ["low", "high"],
                    "description": RISK_PARAM_DESCRIPTION
                }
            }
        }
    })
}

/// JSON tool definition for `computer_find` (proxy `tools/list`).
pub fn synthetic_computer_find_tool_json() -> Value {
    json!({
        "name": "computer_find",
        "description": "Locate ONE target on the screen and get a fresh `element_token` for it. Reads the window once (compact content tree) and resolves your description against that tree: on a unique match it returns the `element_token`, its rect and window; when several elements are plausible it returns at most 24 scored candidates and NO token, so you narrow the description instead of acting on a guess. Sensitive/password fields and hard-class targets (send/delete/pay/share/publish/confirm/identity) are refused before scoring, and that rejected count is always reported. Use the returned token in the next `computer_act` step.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["target"],
            "properties": {
                "target": {
                    "type": "string",
                    "description": "What you are looking for, as the UI names it (`\"Kaydet düğmesi\"`, `\"şifre alanı\"`)."
                },
                "window": window_param_schema(),
                "content_only": {
                    "type": "boolean",
                    "default": true,
                    "description": "Read only the web document content of a browser window (skips tabs/bookmarks chrome). Defaults to true: a find is a narrowing read."
                }
            }
        }
    })
}

/// JSON tool definition for `computer_check` (proxy `tools/list`).
pub fn synthetic_computer_check_tool_json() -> Value {
    json!({
        "name": "computer_check",
        "description": "Answer a yes/no question about the screen. Reads the window once and answers deterministically ONLY when the question names an exact selector — `role=<Role>` together with `label=\"<Label>\"` (add `yok`/`absent`/`missing` to ask about absence). Anything else returns `answer: null` with `needs_decider: true`, because guessing an answer is worse than asking for a decider. Always returns a bounded digest (element count, interactive/offscreen/sensitive counts, a capped role histogram), never the whole tree.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["question"],
            "properties": {
                "question": {
                    "type": "string",
                    "description": "The question. Deterministic form: `role=Button label=\"Kaydet\" var mı?` or `role=Edit label=\"Ara\" yok mu?`."
                },
                "window": window_param_schema()
            }
        }
    })
}

/// JSON tool definition for `computer_say` (proxy `tools/list`).
pub fn synthetic_computer_say_tool_json() -> Value {
    json!({
        "name": "computer_say",
        "description": "Narrate one short line in the overlay beside the agent cursor. This NEVER mutates the desktop: no driver call, no click, no read. Text is trimmed and capped at 200 characters. Use it to tell the user what is happening (or what to do next) while the picture is on screen.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["text"],
            "properties": {
                "text": {
                    "type": "string",
                    "description": "The narration line (trimmed, at most 200 characters)."
                },
                "target_ref": {
                    "type": "string",
                    "description": "Optional `element_token`/ref this line is about; echoed back in the result, never resolved or acted on."
                }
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

/// `McpToolInfo` counterpart of `computer_act` for `McpManager`.
pub fn synthetic_computer_act_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_computer_act_tool_json())
}

/// `McpToolInfo` counterpart of `computer_find` for `McpManager`.
pub fn synthetic_computer_find_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_computer_find_tool_json())
}

/// `McpToolInfo` counterpart of `computer_check` for `McpManager`.
pub fn synthetic_computer_check_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_computer_check_tool_json())
}

/// `McpToolInfo` counterpart of `computer_say` for `McpManager`.
pub fn synthetic_computer_say_mcp_info(server_id: &str) -> McpToolInfo {
    synthetic_mcp_info(server_id, &synthetic_computer_say_tool_json())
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
/// server: the `computer-` driver gets the KumoBot parameters **and exactly
/// the four semantic tools** ([`COMPUTER_SEMANTIC_TOOLS`]); a `browser-`
/// (Playwright clone) server gets only the approval claim on its action tools
/// (its own tool set is not ours to extend).
///
/// The driver verbs themselves stay advertised on the wire (the driver
/// advertises them and KumoBot's internal door still calls them); the model
/// surface filter (`kumo_proto::is_model_visible_computer_tool`) is what
/// withholds them from the model.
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
    let mut present: Vec<String> = Vec::new();
    for tool in tools.iter_mut() {
        let Some(name) = tool.get("name").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        // Every semantic tool is a `computer-` driver addition; a `browser-`
        // server never serves them. A driver that already advertises one
        // (none does today) keeps its own entry: the augmentation is
        // additive, never a rewrite of a shipped schema.
        if !is_browser_surface && kumo_proto::is_computer_synthetic_tool(&name) {
            present.push(name);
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
    for def in semantic_tool_defs() {
        let name = def["name"].as_str().unwrap_or_default().to_string();
        if !present.iter().any(|known| known == &name) {
            tools.push(def);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_surface_is_exactly_the_four_tools() {
        let defs = semantic_tool_defs();
        let names: Vec<&str> = defs
            .iter()
            .filter_map(|def| def["name"].as_str())
            .collect();
        assert_eq!(
            names,
            kumo_proto::COMPUTER_SEMANTIC_TOOLS.to_vec(),
            "the model surface is the proto's four semantic tools, in that order"
        );
        assert_eq!(
            names.len(),
            4,
            "no driver verb and no pre-v2 synthetic is advertised"
        );
        // Every definition is a self-describing object schema.
        for def in &defs {
            assert_eq!(def["inputSchema"]["type"], "object", "{def}");
            assert!(
                def["description"]
                    .as_str()
                    .is_some_and(|desc| !desc.trim().is_empty()),
                "{def}"
            );
        }
    }

    #[test]
    fn computer_act_schema_pins_steps_order_failure_stop_and_unverified_rule() {
        let def = synthetic_computer_act_tool_json();
        let desc = def["description"].as_str().unwrap_or_default();
        assert!(desc.contains("first failure stops"), "{desc}");
        assert!(
            desc.contains("ONE consolidated observation"),
            "the single-observation guarantee must be stated: {desc}"
        );
        assert!(
            desc.contains("Unverified"),
            "the unverified-token reuse refusal must be stated: {desc}"
        );
        assert!(desc.contains("ordered"), "{desc}");

        let props = &def["inputSchema"]["properties"];
        let steps = &props["steps"];
        assert_eq!(steps["type"], "array");
        assert_eq!(steps["minItems"], 1);
        assert_eq!(
            steps["maxItems"],
            kumo_computer::semantic::MAX_STEPS,
            "the engine ceiling is the schema ceiling"
        );
        assert_eq!(steps["maxItems"], 20);
        let step = &steps["items"]["properties"];
        for key in [
            "verb", "tool", "target", "text", "keys", "direction", "repeat", "wait_ms", "risk",
            "caption",
        ] {
            assert!(step.get(key).is_some(), "step `{key}` missing: {step}");
        }
        assert_eq!(step["verb"]["enum"], json!(SEMANTIC_STEP_VERBS));
        assert_eq!(step["direction"]["enum"], json!(["up", "down"]));
        assert_eq!(step["repeat"]["maximum"], MAX_REPEAT);
        assert_eq!(step["wait_ms"]["maximum"], MAX_STEP_WAIT_MS);
        assert_eq!(
            step["risk"]["description"].as_str(),
            Some(RISK_PARAM_DESCRIPTION),
            "a step carries the same claim shape as a single action"
        );
        assert_eq!(
            step["caption"]["description"].as_str(),
            Some(CAPTION_PARAM_DESCRIPTION)
        );
        // The gate reads the claim from the call's own arguments, so the
        // batch also advertises it at the top level.
        assert_eq!(props["risk"]["enum"], json!(["low", "high"]));
        assert_eq!(
            props["risk"]["description"].as_str(),
            Some(RISK_PARAM_DESCRIPTION)
        );
        assert_eq!(props["intent"]["type"], "string");
        assert_eq!(props["window"]["type"], "object");
        assert_eq!(def["inputSchema"]["required"], json!(["steps"]));
    }

    #[test]
    fn find_check_and_say_schemas_carry_their_own_contracts() {
        let find = synthetic_computer_find_tool_json();
        assert_eq!(find["name"], "computer_find");
        assert_eq!(find["inputSchema"]["required"], json!(["target"]));
        assert_eq!(find["inputSchema"]["properties"]["target"]["type"], "string");
        assert_eq!(
            find["inputSchema"]["properties"]["content_only"]["default"],
            true
        );
        let find_desc = find["description"].as_str().unwrap_or_default();
        assert!(find_desc.contains("24 scored candidates"), "{find_desc}");
        assert!(
            find_desc.contains("element_token"),
            "the token is the point of a find: {find_desc}"
        );

        let check = synthetic_computer_check_tool_json();
        assert_eq!(check["name"], "computer_check");
        assert_eq!(check["inputSchema"]["required"], json!(["question"]));
        let check_desc = check["description"].as_str().unwrap_or_default();
        assert!(check_desc.contains("answer: null"), "{check_desc}");
        assert!(check_desc.contains("needs_decider"), "{check_desc}");
        assert!(
            check_desc.contains("role=<Role>") && check_desc.contains("label="),
            "the deterministic selector grammar must be stated: {check_desc}"
        );
        assert!(check_desc.contains("digest"), "{check_desc}");

        let say = synthetic_computer_say_tool_json();
        assert_eq!(say["name"], "computer_say");
        assert_eq!(say["inputSchema"]["required"], json!(["text"]));
        assert!(say["inputSchema"]["properties"]["target_ref"].is_object());
        let say_desc = say["description"].as_str().unwrap_or_default();
        assert!(
            say_desc.contains("NEVER mutates"),
            "say must be advertised as narration only: {say_desc}"
        );
        assert!(say_desc.contains("200"), "{say_desc}");
    }

    #[test]
    fn augment_tools_list_adds_the_four_semantic_tools_idempotently() {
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
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert_eq!(
            names,
            vec![
                "get_window_state",
                "computer_act",
                "computer_find",
                "computer_check",
                "computer_say"
            ],
            "the driver tool stays on the wire; the four semantic tools are appended"
        );
        let count_before = tools.len();
        augment_tools_list_response(&mut resp, "computer-ccddeeff");
        assert_eq!(
            resp["result"]["tools"].as_array().unwrap().len(),
            count_before,
            "a second pass must not duplicate the semantic tools"
        );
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
    fn action_tools_point_at_the_multi_step_semantic_tool() {
        for tool in BATCH_ALLOWED_TOOLS {
            let mut schema = json!({ "type": "object" });
            let desc = augment_computer_tool_schema(tool, Some("Act"), &mut schema)
                .unwrap_or_default();
            assert!(desc.contains("MULTI-STEP:"), "{tool}: {desc}");
            assert!(desc.contains("computer_act"), "{tool}: {desc}");
        }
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
    fn get_window_state_description_advertises_output_compression() {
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

        let mut driver_doc = json!({
            "type": "object",
            "properties": { "max_elements": { "type": "integer", "default": 400 } }
        });
        augment_computer_tool_schema("get_window_state", Some("Walk"), &mut driver_doc);
        assert_eq!(driver_doc["properties"]["max_elements"]["default"], 400);
        assert_eq!(driver_doc["properties"]["content_only"]["default"], false);
    }

    #[test]
    fn augment_click_family_schemas_add_auto_scroll() {
        for tool in ["click", "double_click", "right_click"] {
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
    fn augment_type_text_notes_foreground_retry_without_new_parameter() {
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
        // Semantic tools are not in the driver partition: `computer_act`
        // declares its claim in its own schema, not through this predicate.
        for semantic in kumo_proto::COMPUTER_SEMANTIC_TOOLS {
            assert!(!is_driver_action_tool(semantic), "{semantic}");
        }
    }

    #[test]
    fn action_tools_advertise_the_risk_claim_and_reads_do_not() {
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
    }

    #[test]
    fn risk_claim_description_states_the_gate_contract() {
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
    fn augment_adds_caption_to_action_tools_only() {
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
    fn browser_servers_advertise_the_risk_claim_on_actions_only() {
        // The gate covers `browser-` (Playwright clone) tools too, so the
        // claim must be visible there as well — on the action side of the
        // proto read partition only.
        let mut resp = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "tools": [
                { "name": "browser_click", "description": "Click", "inputSchema": { "type": "object" } },
                { "name": "browser_type", "description": "Type", "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } } } },
                { "name": "browser_fill_form", "description": "Fill", "inputSchema": { "type": "object" } },
                { "name": "browser_navigate", "description": "Go", "inputSchema": { "type": "object" } },
                { "name": "browser_press_key", "description": "Key", "inputSchema": { "type": "object" } },
                { "name": "browser_handle_dialog", "description": "Dialog", "inputSchema": { "type": "object" } },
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
            "a browser- server gains no semantic computer tool"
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
        assert_eq!(
            tools[0]["inputSchema"]["properties"]["risk"]["enum"],
            json!(["low", "high"]),
            "the properties-creation arm runs for browser actions too"
        );
        assert_eq!(tools[1]["inputSchema"]["properties"]["text"]["type"], "string");
        assert_eq!(tools[1]["inputSchema"]["properties"]["risk"]["type"], "string");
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
        assert!(!is_browser_action_tool("browserSnapshot"));
        assert!(is_browser_action_tool("browserClick"));

        let mut schema = json!({ "type": "object" });
        let desc = augment_browser_tool_schema("browser_click", Some("Click"), &mut schema)
            .unwrap_or_default();
        assert_eq!(desc.matches("KUMOBOT ENHANCEMENTS").count(), 1, "{desc}");
        let mut again = json!({ "type": "object" });
        let twice = augment_browser_tool_schema("browser_click", Some(desc.as_str()), &mut again)
            .unwrap_or_default();
        assert_eq!(twice.matches("KUMOBOT ENHANCEMENTS").count(), 1, "{twice}");
    }
}
