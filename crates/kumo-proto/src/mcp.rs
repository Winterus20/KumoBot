use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{ComputerConfig, ComputerMode};

/// Namespace prefix of every exposed MCP tool name
/// (`mcp__<server_id>__<tool_name>`).
pub const MCP_TOOL_PREFIX: &str = "mcp__";

/// Namespace separator between the server-id and tool-name segments.
pub const MCP_TOOL_SEPARATOR: &str = "__";

/// Runtime connection status of a configured stdio MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum McpServerStatus {
    Connected,
    Disconnected,
    Starting,
    Error,
}

/// Configuration for spawning an external MCP stdio JSON-RPC 2.0 server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub enabled: bool,
}

/// Tool schema discovered from an MCP server via `tools/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct McpToolInfo {
    pub server_id: String,
    pub name: String,
    pub description: Option<String>,
    pub input_schema: serde_json::Value,
}

/// Live summary of an MCP server and its discovered tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct McpServerSummary {
    pub id: String,
    pub name: String,
    pub status: McpServerStatus,
    pub tools: Vec<McpToolInfo>,
    pub error_message: Option<String>,
}

/// Whether `server_id` names a computer-surface MCP server.
///
/// Only the `browser-` and `computer-` prefixes count (the Wave 2
/// registration pattern `browser-<bot_id>`); ids that merely contain those
/// words (`my-browser-1`, `browserx`) are general-purpose.
///
/// This is the single source of the id contract: the native dispatch gate
/// (`kumo-agent::mcp_surface`), the ACP/Copilot scope (`kumo-external`),
/// the MCP manager's per-bot selection and the browser clone registration
/// all call this function, so no surface can drift from another.
pub fn is_computer_surface_server(server_id: &str) -> bool {
    server_id.starts_with("browser-") || server_id.starts_with("computer-")
}

/// Whether the bot's computer surface is switched on.
///
/// Positive exhaustive match: a future [`ComputerMode`] variant must fail
/// compilation here and force an explicit decision instead of silently
/// inheriting a surface through a `!matches!(.., Off)` shortcut.
pub fn computer_surface_is_on(mode: ComputerMode) -> bool {
    match mode {
        ComputerMode::Browser | ComputerMode::Computer | ComputerMode::Vm => true,
        ComputerMode::Off => false,
    }
}

/// Whether `server_id` may be called under `computer`.
///
/// General-purpose servers are always allowed. A computer-surface server
/// requires the bot's computer mode to be on *and* the server id to be named
/// in the bot's `computer.mcp_servers` allowlist (ids, never display names).
pub fn computer_surface_allowed(computer: &ComputerConfig, server_id: &str) -> bool {
    if !is_computer_surface_server(server_id) {
        return true;
    }
    computer_surface_is_on(computer.mode)
        && computer
            .mcp_servers
            .iter()
            .any(|allowed| allowed == server_id)
}

/// Reason class: the tool runs arbitrary code inside the tooling's own
/// process, which is remote code execution on the host.
pub const FORBIDDEN_TOOL_SERVER_CODE_EXEC: &str =
    "RCE-equivalent: executes arbitrary code inside the MCP server process";

/// Reason class: the tool runs arbitrary developer-supplied code inside the
/// page/browser context.
pub const FORBIDDEN_TOOL_PAGE_CODE_EXEC: &str =
    "executes arbitrary JavaScript supplied by the model";

/// Reason class: the name is not one of the exact closed-set names but
/// matches the code-execution **pattern family** (run-code / evaluate / eval /
/// execute-script / execute-code / run-steps / run-js), or it injects script
/// files on the host.
pub const FORBIDDEN_TOOL_CODE_EXEC_CLASS: &str =
    "code-execution class: the name matches the run-code/evaluate/eval/execute-script/\
     execute-code/run-js pattern family, which executes model-supplied code or writes \
     script files on the host";

/// Reason class: the advertised name cannot be compared byte-exactly
/// (it carries non-ASCII characters), so it cannot be verified against the
/// forbidden set at all.
///
/// A Kirillic or full-width homoglyph (`browser_evaluatе` with a Cyrillic
/// `е`) folds to a *different* key — the escape this closes. Kumo's own
/// Playwright tool names are ASCII, so refusing an unverifiable raw name is
/// only a narrowing of hostile input, never of a real browser tool.
pub const FORBIDDEN_TOOL_UNVERIFIABLE_NAME: &str =
    "unverifiable tool name: non-ASCII characters make an exact policy comparison \
     impossible, so the name cannot be certified as an ordinary tool";

/// Marker [`sanitize_segment`] emits (once per run) for raw characters that
/// cannot survive formatting verbatim: every non-ASCII or control character.
///
/// The exposed handle must stay inside `[A-Za-z0-9_-]`, so a raw Cyrillic or
/// CR cannot be carried byte-exact — but folding it to a plain `_` would
/// erase the one fact a policy gate needs (that the raw name was
/// unverifiable, see [`FORBIDDEN_TOOL_UNVERIFIABLE_NAME`]). The marker keeps
/// that fact visible in the formatted name: a computer-surface gate refuses
/// a formatted name carrying it. The marker check runs on the **whole**
/// exposed name, not only the tool segment: the word is reserved in every
/// formatted segment, so a real tool literally named with `nonascii` in it
/// is rejected on a surface server, and a real surface server id that
/// itself contains `nonascii` (e.g. `browser-nonascii`) has **all** of its
/// tools rejected too (fail-closed, harmless — never loosened to a
/// substring match on one segment).
pub const MCP_NONASCII_SEGMENT_MARKER: &str = "nonascii";

/// Echo a hostile name into a log/rejection line as **one printable line**.
///
/// Names come from models and MCP servers, so either may carry `\n`, `\r`,
/// NUL or the Unicode line/paragraph separators; left raw they would forge a
/// second log line. Control/separator characters become U+FFFD, and an
/// over-long name is clipped to 128 characters plus a trailing `…`, so the
/// echo stays a log line, not a payload. This is the single source shared by
/// the native denial text (`kumo-agent`) and the external-surface drop log
/// (`kumo-external`).
pub fn single_line_echo(raw: &str) -> String {
    /// Enough for the longest real exposed name (a hyphenated server id plus
    /// a browser tool), far below a log-flooding payload.
    const MAX_CHARS: usize = 128;
    let mut out = String::with_capacity(raw.len().min(MAX_CHARS));
    for (idx, c) in raw.chars().enumerate() {
        if idx == MAX_CHARS {
            out.push('…');
            break;
        }
        if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
            out.push('\u{FFFD}');
        } else {
            out.push(c);
        }
    }
    out
}

/// Tools that no Kumo surface may ever call, on **any** server, in **any**
/// mode, with **any** allowlist entry.
///
/// This is the **first** layer: a closed, exact set — not an allowlist and
/// not a pattern — of the code-executing tools reported by Playwright MCP
/// 0.0.87 `tools/list` (25 tools, evidence: the `pw-spike` capture), i.e.
///
/// - `browser_run_code_unsafe` — "Run a Playwright code snippet. Unsafe:
///   executes arbitrary JavaScript in the Playwright server process and is
///   RCE-equivalent." (RCE on the host, the reason this gate exists);
/// - `browser_evaluate` — "Evaluate JavaScript expression on page or
///   element" (arbitrary model-supplied code, page context).
///
/// Normal browser tools (`browser_navigate`, `browser_click`,
/// `browser_take_screenshot`, `browser_snapshot`, `browser_find`, ...) are
/// deliberately **absent**: they are the whole point of the computer
/// surface. Matching is by normalized **whole** name — never a prefix or a
/// substring — so `browser_run_code_unsafe_evil` is a different tool here,
/// while `browser.run.code.unsafe` folds to the same name and is caught.
///
/// The set alone cannot cover a *different* tooling with the same risk
/// (Chrome DevTools MCP names its JavaScript runner `evaluate_script`, a
/// future server may ship `run_script`/`run_steps`), so it is backed by the
/// word-segment pattern layer in [`forbidden_code_exec_class`]. Both layers
/// return a reason: the exact names keep their specific class, pattern hits
/// are attributed to the generic code-execution class.
const FORBIDDEN_MCP_TOOL_NAMES: &[(&str, &str)] = &[
    ("browser_run_code_unsafe", FORBIDDEN_TOOL_SERVER_CODE_EXEC),
    ("browser_evaluate", FORBIDDEN_TOOL_PAGE_CODE_EXEC),
];

/// The reason class for a tool that is forbidden everywhere, or `None` when
/// the name is an ordinary tool.
///
/// `tool_name` is the server's own (raw) tool name — what `tools/list`
/// returns — and the comparison is on the normalized name: camelCase word
/// boundaries are split first (`evaluateScript` → `evaluate_script`, so a
/// camelCase export lands in the same word patterns as its snake_case twin),
/// then ASCII letters are lowercased, `-`/`_` and every other
/// non-alphanumeric byte fold to a single `_`, and leading/trailing `_` are
/// trimmed. That folding **covers**
/// the [`format_mcp_tool_name`] normalization — so a raw name and the
/// exposed handle it became always agree — and is **wider** than it: the
/// format stage preserves case and `-`, while this key additionally
/// lowercases and folds those to `_`. The folding is comparison-only: an
/// unknown name is never assumed forbidden.
///
/// Two layers decide:
///
/// 1. the closed exact set ([`FORBIDDEN_MCP_TOOL_NAMES`]), which keeps its
///    specific reason class;
/// 2. the word-segment pattern family ([`forbidden_code_exec_class`]), which
///    catches the same risk under a different tooling's name
///    (Chrome DevTools MCP's `evaluate_script`, a future `run_script`,
///    `run_steps`, `set_input_files`) with the generic
///    [`FORBIDDEN_TOOL_CODE_EXEC_CLASS`] reason.
///
/// The pattern layer matches **whole underscore-delimited words**, never a
/// substring, so `browser_script_snapshot` (a plain snapshot whose name
/// happens to contain "script") stays callable — pinned by the false-
/// positive tests.
pub fn computer_surface_forbidden_tool(tool_name: &str) -> Option<&'static str> {
    let key = forbidden_match_key(tool_name);
    if let Some((_, reason)) = FORBIDDEN_MCP_TOOL_NAMES
        .iter()
        .find(|(name, _)| *name == key.as_str())
    {
        return Some(*reason);
    }
    forbidden_code_exec_class(&key)
}

/// Second layer: the code-execution pattern family, matched on **word
/// segments** of the normalized key (`forbidden_match_key` output split on
/// `_`). A family matches a whole word (or an adjacent word run), never a
/// substring inside a word:
///
/// | Pattern | Catches | Deliberately not |
/// |---|---|---|
/// | word `evaluate` (either boundary) | `browser_evaluate`, `evaluate_script` (Chrome DevTools MCP), `evaluate`, `evaluateScript` | `browser_evaluat`, `evaluator`, `evaluation_report` |
/// | word `eval` (either boundary) | `eval`, `browser_eval`, `evalScript` | `evaluator`, `evaluation_report` |
/// | adjacent `run`+`code` | `browser_run_code`, `browser_run_code_unsafe`, `run_code_unsafe_evil`, `runCode` | `browser_run`, `runaway_code` |
/// | adjacent `execute`+`script` | `execute_script`, `browser_execute_script` | `execute_plan` |
/// | adjacent `execute`+`code` | `execute_code`, `browser_execute_code`, `executeCode` | `execute_plan` |
/// | adjacent `run`+`script` | `run_script`, `browser_run_script` | `run_step` |
/// | adjacent `script`+`run` | `script_run`, `browser_script_run` | `script_snapshot` |
/// | adjacent `run`+`steps` | `run_steps`, `browser_run_steps` | `steps` |
/// | adjacent `run`+`js` | `run_js`, `browser_run_js`, `runJs` | `browser_run` |
/// | adjacent `set`+`input`+`files` | `set_input_files`, `browser_set_input_files` | `set_input_lock`, `input_files_list` |
/// | trailing word `script` | `browser_script`, `upload_script` | `browser_script_snapshot`, `script_snapshot` |
///
/// `script_run` is the reversed word order of `run_script` (same semantics,
/// so it must not escape by ordering) and `run_js` is the JavaScript-runner
/// spelling of the run-code family; both are whole-word patterns, so they
/// cost nothing on ordinary names. CamelCase inputs reach this table already
/// split by [`forbidden_match_key`] (`runCode` → `run_code`).
///
/// Its job is to close the "a different tooling names it differently" hole,
/// not to enumerate a single vendor's catalogue: a hit costs a refused tool
/// call, a miss costs code execution on the host.
fn forbidden_code_exec_class(key: &str) -> Option<&'static str> {
    let words: Vec<&str> = key.split('_').filter(|word| !word.is_empty()).collect();
    let matches = |needle: &[&str]| words.windows(needle.len()).any(|window| window == needle);

    if words.contains(&"evaluate")
        || words.contains(&"eval")
        || matches(&["run", "code"])
        || matches(&["execute", "script"])
        || matches(&["execute", "code"])
        || matches(&["run", "script"])
        || matches(&["script", "run"])
        || matches(&["run", "steps"])
        || matches(&["run", "js"])
        || matches(&["set", "input", "files"])
        || words.last() == Some(&"script")
    {
        return Some(FORBIDDEN_TOOL_CODE_EXEC_CLASS);
    }
    None
}

/// The exact cua-driver (0.73.7) tools a `computer-` server may serve at all
/// (39 names: 17 Reading + 22 Actions; Faz C contract §1.7) — the driver
/// partition, not the model surface.
///
/// The model surface is the four semantic tools in [`COMPUTER_SEMANTIC_TOOLS`]:
/// every name in this partition is withheld from it by
/// [`MODEL_HIDDEN_COMPUTER_TOOLS`] and stays reachable only through KumoBot's
/// own internal door (`McpManager::call_computer_internal_tool`).
///
/// This is policy data, not driver configuration: the driver still advertises
/// its full 63-tool surface and the dispatch gate plus the MCP manager's
/// last-line check enforce this list (default-deny). Matching is by
/// normalized **whole** name, the same rule as [`FORBIDDEN_MCP_TOOL_NAMES`]
/// — never a prefix or substring. The list must never intersect
/// [`computer_surface_forbidden_tool`]; that invariant is pinned by test so
/// an editing mistake here cannot silently open code execution.
pub const COMPUTER_TOOL_ALLOWLIST: &[&str] = &[
    // Reading.
    "list_windows",
    "list_apps",
    "get_window_state",
    "get_desktop_state",
    "zoom",
    "get_screen_size",
    "get_cursor_position",
    "get_agent_cursor_state",
    "check_permissions",
    "health_report",
    "debug_window_info",
    "get_session",
    "list_sessions",
    "verify_state",
    "get_guide",
    "parse_visual_regions",
    "clipboard_read",
    // Actions.
    "click",
    "double_click",
    "right_click",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "hotkey",
    "set_value",
    "invoke_menu",
    "bring_to_front",
    "launch_app",
    "kill_app",
    "set_window_frame",
    "move_cursor",
    "set_agent_cursor_enabled",
    "set_agent_cursor_badge",
    "set_agent_cursor_motion",
    "set_agent_cursor_theme",
    "start_session",
    "end_session",
    "clipboard_write",
];

/// The four semantic tools the model actually sees on a `computer-` server
/// (`COMPUTER_SEMANTIC_TOOLS`, pinned below). The pre-v2 model menu (allowlisted
/// driver verbs plus five middleware synthetics such as `batch_actions`) is
/// replaced by four intent-level tools; low-level driver verbs stay inside
/// the engine's step executor and never reach the model surface.
///
/// [`COMPUTER_TOOL_ALLOWLIST`] above stays the exact 39-name cua-driver
/// partition (17 Reading + 22 Actions): synthetics join the model surface
/// through the chain in [`is_model_surface_tool_allowed`] instead of inflating
/// the driver partition, and every driver name is withheld from the model by
/// [`MODEL_HIDDEN_COMPUTER_TOOLS`].
///
/// Class split: `computer_find` and `computer_check` read (free under
/// `AskAll`), `computer_say` narrates without mutating the desktop, and
/// `computer_act` is the only mutating semantic tool.
pub const COMPUTER_SYNTHETIC_TOOLS: &[&str] = &[
    "computer_act",
    "computer_find",
    "computer_check",
    "computer_say",
];

/// KumoBot-synthesized tools that only read (never mutate the desktop):
/// `computer_find` locates a target, `computer_check` answers a question about
/// the screen. `computer_say` narrates through the overlay without mutating
/// either, but it is not a read of the desktop state, and `computer_act` is the
/// one mutating semantic tool — neither belongs here.
pub const COMPUTER_SYNTHETIC_READ_TOOLS: &[&str] = &["computer_find", "computer_check"];

/// Playwright tools that only observe the browser: the read partition of a
/// `browser-` server.
///
/// The computer-surface read split is normally derived from the
/// `// Reading.` prefix of [`COMPUTER_TOOL_ALLOWLIST`], but that list is the
/// cua-driver partition: a `browser-` server (the per-bot Playwright clone)
/// is deliberately never squeezed through it, so it needs its own single
/// source. Only tools that leave page and session state untouched belong
/// here: navigation, clicks, typing, form fills, key presses, uploads,
/// dialog handling, tab actions, resizing, media emulation and JS evaluation
/// all stay on the asking side.
///
/// Matching is the normalized whole name (`forbidden_match_key`), the same
/// rule as every other name list in this module (`browserSnapshot` folds to
/// `browser_snapshot`), never a prefix or substring. This is a read
/// exemption for the approval modes only: the forbidden-tool layer
/// ([`computer_surface_forbidden_tool`]) already runs before it, so a
/// code-exec name can never be listed here and still be refused.
pub const BROWSER_READ_TOOLS: &[&str] = &[
    "browser_snapshot",
    "browser_take_screenshot",
    "browser_find",
    "browser_console_messages",
    "browser_network_requests",
    "browser_network_request",
    "browser_wait_for",
];

/// Whether `raw_tool` names a read-only `browser-` tool (see
/// [`BROWSER_READ_TOOLS`]). Attributed by name only; the caller decides on
/// which server the name is being called.
pub fn is_browser_read_tool(raw_tool: &str) -> bool {
    let key = forbidden_match_key(raw_tool);
    BROWSER_READ_TOOLS
        .iter()
        .any(|allowed| forbidden_match_key(allowed) == key)
}

/// Every cua-driver tool KumoBot **withholds from the model surface** (all 39
/// allowlisted driver names) while the driver still serves them.
///
/// The model surface is exactly the four semantic tools in
/// [`COMPUTER_SEMANTIC_TOOLS`]; low-level verbs are engine-internal.
///
/// This is a **visibility mask above** [`COMPUTER_TOOL_ALLOWLIST`], never an
/// edit of it: every name here stays in the driver partition, so the
/// `// Reading.` / `// Actions.` section split that `crates/kumo-mcp/src/proxy.rs`
/// indexes with its own `COMPUTER_READING_SECTION_LEN = 17` and the 39-name
/// pin both keep their exact positions. The driver still advertises these
/// tools, KumoBot's middleware/UI/health probe still call them (the
/// non-model door is `McpManager::call_computer_internal_tool`), and only the
/// model's selection surface loses them.
///
/// Matching is the same normalized whole-name rule the allowlist uses
/// ([`is_model_hidden_computer_tool`]); [`is_model_visible_computer_tool`] is
/// the single model-surface verdict both the advertise filter and the dispatch
/// gate consume, so the mask cannot drift between the two sides. The list is
/// disjoint from [`COMPUTER_SYNTHETIC_TOOLS`] and must never intersect
/// [`computer_surface_forbidden_tool`]; both invariants are pinned by test.
pub const MODEL_HIDDEN_COMPUTER_TOOLS: &[&str] = &[
    // Reading.
    "list_windows",
    "list_apps",
    "get_window_state",
    "get_desktop_state",
    "zoom",
    "get_screen_size",
    "get_cursor_position",
    "get_agent_cursor_state",
    "check_permissions",
    "health_report",
    "debug_window_info",
    "get_session",
    "list_sessions",
    "verify_state",
    "get_guide",
    "parse_visual_regions",
    "clipboard_read",
    // Actions.
    "click",
    "double_click",
    "right_click",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "hotkey",
    "set_value",
    "invoke_menu",
    "bring_to_front",
    "launch_app",
    "kill_app",
    "set_window_frame",
    "move_cursor",
    "set_agent_cursor_enabled",
    "set_agent_cursor_badge",
    "set_agent_cursor_motion",
    "set_agent_cursor_theme",
    "start_session",
    "end_session",
    "clipboard_write",
];

/// Whether `raw_tool` names a computer tool withheld from the model surface
/// (see [`MODEL_HIDDEN_COMPUTER_TOOLS`]); normalized whole-name match.
pub fn is_model_hidden_computer_tool(raw_tool: &str) -> bool {
    let key = forbidden_match_key(raw_tool);
    MODEL_HIDDEN_COMPUTER_TOOLS
        .iter()
        .any(|hidden| forbidden_match_key(hidden) == key)
}

/// The names the model actually sees on a `computer-` server: the
/// [`COMPUTER_TOOL_ALLOWLIST`] partition plus [`COMPUTER_SYNTHETIC_TOOLS`],
/// minus [`MODEL_HIDDEN_COMPUTER_TOOLS`] (4 names today: the semantic tools
/// only — every driver verb is masked).
///
/// Order is stable (allowlist order, then synthetics) so tests can pin the
/// exact surface. The returned list is *names only*: a caller still has to
/// confirm the driver advertised each one.
pub fn model_visible_computer_tools() -> Vec<&'static str> {
    COMPUTER_TOOL_ALLOWLIST
        .iter()
        .chain(COMPUTER_SYNTHETIC_TOOLS.iter())
        .copied()
        .filter(|name| !is_model_hidden_computer_tool(name))
        .collect()
}

/// The single **model-surface** verdict for a computer tool: may the model be
/// *shown and allowed to call* `raw_tool` on `server_id`?
///
/// This is [`is_model_surface_tool_allowed`] (the driver partition plus the
/// prefix/unverifiable/forbidden floor) with the visibility mask applied
/// ([`is_model_hidden_computer_tool`]).
///
/// Advertise and dispatch both consume exactly this function —
/// `kumo-agent::mcp_surface::computer_surface_denial` (which
/// `mcp_tool_advertised` delegates to), the manager's last-line
/// `computer_surface_gate` and the relay's `proxy_call_refusal` — so no
/// side can show a tool the other refuses.
///
/// [`is_model_surface_tool_allowed`] stays the *unmasked* partition member
/// check on purpose: KumoBot's own internal paths need it (the executor's
/// defence-in-depth re-check uses it as a safety floor, and activity
/// attribution asks whether a name is a computer tool at all), while the
/// model's visibility rule is this narrower predicate. A hidden tool is
/// therefore never "forbidden", only "not exposed to the model surface".
pub fn is_model_visible_computer_tool(server_id: &str, raw_tool: &str) -> bool {
    if !server_id.starts_with("computer-") {
        // General-purpose and `browser-` servers keep their own rules
        // (`is_model_surface_tool_allowed` is prefix-guarded, and the
        // generic forbidden-tool layer is applied by the callers).
        return true;
    }
    is_model_surface_tool_allowed(server_id, raw_tool) && !is_model_hidden_computer_tool(raw_tool)
}

/// Whether `raw_tool` names a KumoBot-synthesized computer tool.
pub fn is_computer_synthetic_tool(raw_tool: &str) -> bool {
    let key = forbidden_match_key(raw_tool);
    COMPUTER_SYNTHETIC_TOOLS
        .iter()
        .any(|allowed| forbidden_match_key(allowed) == key)
}

/// Whether `raw_tool` names a read-only KumoBot-synthesized computer tool
/// (see [`COMPUTER_SYNTHETIC_READ_TOOLS`]).
pub fn is_computer_synthetic_read_tool(raw_tool: &str) -> bool {
    let key = forbidden_match_key(raw_tool);
    COMPUTER_SYNTHETIC_READ_TOOLS
        .iter()
        .any(|allowed| forbidden_match_key(allowed) == key)
}

/// The four semantic tools the model sees on a `computer-` server.
///
/// [`Self`] is the intent-level surface that replaced the pre-v2 model menu
/// (driver verbs plus middleware synthetics): `computer_act` mutates (a batch
/// of typed steps), `computer_find` locates a target and returns a fresh
/// `element_token`, `computer_check` answers a yes/no question about the
/// screen, and `computer_say` narrates through the overlay without mutating
/// anything.
pub const COMPUTER_SEMANTIC_TOOLS: &[&str] = COMPUTER_SYNTHETIC_TOOLS;

/// Whether `raw_tool` names one of the semantic tools.
pub fn is_computer_semantic_tool(raw_tool: &str) -> bool {
    is_computer_synthetic_tool(raw_tool)
}

/// Whether `raw_tool` is the one **mutating** semantic tool (`computer_act`).
///
/// `computer_say` narrates but never changes the desktop, so it is not a
/// mutation for takeover/approval purposes; `computer_act` is — a batch of
/// steps may click, type or scroll.
pub fn is_computer_semantic_mutation_tool(raw_tool: &str) -> bool {
    forbidden_match_key(raw_tool) == forbidden_match_key("computer_act")
}

/// Whether a flight config withholds the mutating semantic tool
/// ([`ComputerFlightConfig::is_guide`]).
pub fn flight_hides_mutation_tools(flight: Option<&crate::ComputerFlightConfig>) -> bool {
    flight.is_some_and(crate::ComputerFlightConfig::is_guide)
}

/// Flight-aware model-surface verdict: [`is_model_visible_computer_tool`] plus
/// the `Guide` rule, which hides `computer_act` entirely so a guide-flight
/// agent cannot mutate and can never enter a refusal loop.
pub fn is_model_visible_computer_tool_for_flight(
    server_id: &str,
    raw_tool: &str,
    flight: Option<&crate::ComputerFlightConfig>,
) -> bool {
    is_model_visible_computer_tool(server_id, raw_tool)
        && !(flight_hides_mutation_tools(flight) && is_computer_semantic_mutation_tool(raw_tool))
}

/// Whether `raw_tool` passes the **driver-partition** layer for `server_id`:
/// allowlisted on a `computer-` server, non-ASCII-free and not a forbidden
/// code-exec name.
///
/// This is the layer *below* model visibility: the full model-surface verdict
/// is [`is_model_visible_computer_tool`], which adds
/// [`MODEL_HIDDEN_COMPUTER_TOOLS`] on top and is what advertise + dispatch
/// share. This function is kept as the driver-partition question because
/// KumoBot's own paths legitimately ask it — the executor's defence-in-depth
/// re-check (`kumo-agent::computer_gate`) is a safety floor for any dispatch
/// path, activity attribution asks "is this a computer tool at all", and the
/// relay derives its takeover mutation class from the partition.
///
/// Applies **only** to `computer-` servers (the cua-driver surface, whose
/// allowlist is [`COMPUTER_TOOL_ALLOWLIST`]). Every other server — including
/// `browser-` servers, whose tools must not be squeezed through the driver
/// allowlist — returns `true` here and is governed by
/// [`computer_surface_forbidden_tool`] instead. This prefix guard is the
/// regression the contract pins: `browser_navigate` on a `browser-` server
/// passes, `run_script` on a `computer-` server is refused.
///
/// On a `computer-` server the verdict is default-deny: the normalized
/// whole name must be in the allowlist, must not hit the forbidden-tool
/// layers (exact set or word-pattern family), and must not carry the
/// non-ASCII [`MCP_NONASCII_SEGMENT_MARKER`] (an unverifiable raw name).
pub fn is_model_surface_tool_allowed(server_id: &str, raw_tool: &str) -> bool {
    if !server_id.starts_with("computer-") {
        return true;
    }
    if raw_tool.contains(MCP_NONASCII_SEGMENT_MARKER) {
        return false;
    }
    if computer_surface_forbidden_tool(raw_tool).is_some() {
        return false;
    }
    let key = forbidden_match_key(raw_tool);
    COMPUTER_TOOL_ALLOWLIST
        .iter()
        .chain(COMPUTER_SYNTHETIC_TOOLS.iter())
        .any(|allowed| forbidden_match_key(allowed) == key)
}

/// FNV-1a 64-bit fingerprint of frame bytes: pure, no I/O.
///
/// The single source shared by the server (frame slot / DTO) and the agent
/// gate (post-state comparison): the same bytes always yield the same
/// value, and a one-byte change yields a different one. It is a change
/// detector, not a security hash.
pub fn frame_fingerprint(bytes: &[u8]) -> u64 {
    const FNV1A64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV1A64_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = FNV1A64_OFFSET;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV1A64_PRIME);
    }
    hash
}

/// Whole key segments (after camelCase/snake_case splitting, lowercased)
/// whose values never belong on a durable approval row: model-typed free
/// text and every credential-shaped field. Matching is by whole segment,
/// never a substring, so `fingerprint` does not trip on `pin` — while
/// `access_token`, `apiKey`, `client_secret` and `verification_code` all do
/// trip on their `token`/`key`/`secret`/`code` segment.
const APPROVAL_PAYLOAD_MASKED_KEY_SEGMENTS: &[&str] = &[
    "text",
    "value",
    "input",
    "password",
    "passphrase",
    "passwd",
    "pwd",
    "secret",
    "token",
    "key",
    "code",
    "auth",
    "authorization",
    "bearer",
    "credential",
    "credentials",
    "private",
    "pin",
    "otp",
    "args",
];

/// Compact key forms (segments joined, separators/case folded away) whose
/// values stay readable on the approval card: envelope and identity fields
/// plus the action-defining arguments a reviewer must see to consent
/// informedly (`element_token`, `url`, coordinates, `command`, `path`).
/// Checked before the masked-segment rule, so `element_token` — a snapshot
/// handle, not a credential — survives even though it carries a `token`
/// segment.
const APPROVAL_PAYLOAD_SAFE_KEYS: &[&str] = &[
    "action",
    "button",
    "command",
    "count",
    "cwd",
    "decision",
    "delay",
    "destination",
    "elementtoken",
    "element",
    "filename",
    "fingerprint",
    "fullcommandtext",
    "height",
    "href",
    "hardclass",
    "id",
    "kind",
    "label",
    "mcpservername",
    "name",
    "operation",
    "optionid",
    "options",
    "path",
    "permission",
    "permissionlevel",
    "reason",
    "ref",
    "risk",
    "selector",
    "server",
    "serverdisplayname",
    "servername",
    "sessionid",
    "source",
    "status",
    "summary",
    "title",
    "tool",
    "toolcall",
    "toolcallid",
    "toolname",
    "tooltitle",
    "type",
    "url",
    "width",
    "x",
    "y",
];

/// Argument-bag containers that are walked rather than masked wholesale:
/// the bag itself is not a secret, its entries are judged one by one (so a
/// safe `element_token`/`url` inside `args` stays readable while a typed
/// `text`/`secret` beside it is masked). Compound keys carrying an `args`
/// segment (`tool_args`) still mask wholesale via the segment rule.
const APPROVAL_PAYLOAD_TRANSPARENT_ARG_KEYS: &[&str] = &["args", "arguments", "rawinput"];

/// SEC-MASK: the mask replacing one sensitive value in a persisted or
/// broadcast approval payload. Neither the value nor its **length** stays
/// visible: the key still tells the approval card what kind of action is
/// being asked about, and a fixed marker means the size of a typed password
/// is not leaked either (a stored length is a fingerprint of the secret,
/// small but useless to the reader).
fn masked_approval_payload_value(_value: &serde_json::Value) -> serde_json::Value {
    serde_json::Value::String("••• (masked)".to_string())
}

/// Split an object key into lowercased whole segments on separators and
/// camelCase boundaries (`accessToken` → `["access", "token"]`,
/// `raw_input` → `["raw", "input"]`).
fn approval_payload_key_segments(key: &str) -> Vec<String> {
    let chars: Vec<char> = key.chars().collect();
    let mut segments = Vec::new();
    let mut current = String::new();
    for (idx, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                segments.push(std::mem::take(&mut current));
            }
            continue;
        }
        if c.is_ascii_uppercase() && idx > 0 {
            let prev = chars[idx - 1];
            if prev.is_alphanumeric() {
                let next_is_lower = chars
                    .get(idx + 1)
                    .is_some_and(|next| next.is_ascii_lowercase());
                let boundary = prev.is_ascii_lowercase()
                    || prev.is_ascii_digit()
                    || (prev.is_ascii_uppercase() && next_is_lower);
                if boundary && !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
            }
        }
        current.extend(c.to_lowercase());
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

fn mask_approval_payload_entry(key: &str, value: &serde_json::Value) -> serde_json::Value {
    let segments = approval_payload_key_segments(key);
    let compact = segments.concat();
    if APPROVAL_PAYLOAD_SAFE_KEYS.contains(&compact.as_str()) {
        return mask_approval_payload_at(value, true);
    }
    if APPROVAL_PAYLOAD_TRANSPARENT_ARG_KEYS.contains(&compact.as_str()) {
        return mask_approval_payload_at(value, false);
    }
    if segments
        .iter()
        .any(|segment| APPROVAL_PAYLOAD_MASKED_KEY_SEGMENTS.contains(&segment.as_str()))
    {
        return masked_approval_payload_value(value);
    }
    mask_approval_payload_at(value, false)
}

fn mask_approval_payload_at(value: &serde_json::Value, trusted: bool) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.iter()
                .map(|(key, entry)| (key.clone(), mask_approval_payload_entry(key, entry)))
                .collect(),
        ),
        serde_json::Value::Array(items) => serde_json::Value::Array(
            items
                .iter()
                .map(|item| mask_approval_payload_at(item, trusted))
                .collect(),
        ),
        other => {
            if trusted {
                other.clone()
            } else {
                masked_approval_payload_value(other)
            }
        }
    }
}

/// Returns `value` with every sensitive entry masked, recursively through
/// nested objects and arrays — the single mask shared by the native
/// computer-action payload (`kumo-agent`), the ACP permission payload and
/// the Copilot permission payload (`kumo-external`), so no surface can
/// drift from another.
///
/// The rule is a deliberate hybrid of the two pure shapes:
///
/// - a pure key **blocklist** (list the secret-shaped names) misses novel
///   key spellings in untrusted external payloads, so it cannot stand
///   alone on the ACP/Copilot surfaces where the adapter invents the keys;
/// - a pure key **allowlist** (mask everything unlisted) would blind the
///   approval card: the action-defining fields (`command`, `title`,
///   `url`, …) are exactly what the reviewer consents to.
///
/// So: sensitive whole segments ([`APPROVAL_PAYLOAD_MASKED_KEY_SEGMENTS`],
/// case-insensitive, any depth, arrays included) always mask; known-safe
/// envelope/action keys ([`APPROVAL_PAYLOAD_SAFE_KEYS`]) stay readable;
/// and every other scalar — a key nobody recognises — masks by default
/// (allowlist-safe for scalars), while unknown containers are recursed
/// into so their safe/sensitive entries are still judged individually.
/// Argument bags (`args`/`arguments`/`rawInput`) are transparent
/// containers: walked entry by entry, never kept raw. Non-string sensitive
/// values mask without echoing them. Only the returned copy is masked;
/// the caller keeps the original value for dispatch.
pub fn mask_approval_payload_value(value: &serde_json::Value) -> serde_json::Value {
    mask_approval_payload_at(value, false)
}

/// Version tag of the forbidden-tool **rule** itself: the exact set plus the
/// pattern families above.
///
/// Bump it whenever the rule changes in a way the name list cannot express —
/// a new pattern family, a narrowed exclusion for a false positive. The
/// external-surface signature embeds [`forbidden_tool_policy_digest`], so a
/// rule change alone evicts a live ACP/Copilot session even when the server
/// list is byte-identical (a fixed set used to be invisible to the
/// signature: the same list certified a session under the old rules).
///
/// - `v2`: the original exact set plus word patterns.
/// - `v3` (B1-wirefix): camelCase word splitting before folding, plus the
///   `eval` whole-word, `execute_code`, `run_js` and `script_run` families.
const FORBIDDEN_TOOL_RULE_VERSION: &str = "forbidden-rule/v3";

/// Domain separator for the policy digest, so it can never collide with the
/// digest of another field elsewhere in the codebase.
const POLICY_DIGEST_DOMAIN: &str = "kumo.proto.mcp-forbidden-policy";

/// Stable digest of the forbidden-tool policy in force: the rule version
/// plus every exact name and its reason class, folded into 64 hex characters.
///
/// Callers embed it as a *field* (never only as a layout tag), so adding,
/// removing or re-classifying one name changes the digest and therefore the
/// signature the external surfaces key their sessions on.
pub fn forbidden_tool_policy_digest() -> String {
    policy_digest(FORBIDDEN_TOOL_RULE_VERSION, FORBIDDEN_MCP_TOOL_NAMES)
}

/// The digest construction, generic over the rule and set so a test can
/// prove that a changed set changes the digest (the production set is a
/// compiled constant, not something a test may mutate).
fn policy_digest(rule: &str, names: &[(&str, &str)]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut out = String::with_capacity(64);
    for lane in 0..4u8 {
        let mut hasher = DefaultHasher::new();
        POLICY_DIGEST_DOMAIN.hash(&mut hasher);
        rule.hash(&mut hasher);
        lane.hash(&mut hasher);
        names.hash(&mut hasher);
        out.push_str(&format!("{:016x}", hasher.finish()));
    }
    out
}

/// An exposed MCP tool name that is forbidden everywhere, attributed to the
/// server it came from and carrying its reason class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForbiddenMcpTool<'a> {
    /// Server segment of the exposed name (`mcp__<server_id>__<tool>`).
    pub server_id: &'a str,
    /// Tool segment of the exposed name.
    pub tool_name: &'a str,
    /// Reason class from [`computer_surface_forbidden_tool`].
    pub reason: &'static str,
}

/// The forbidden-tool verdict for an exposed MCP tool name
/// (`mcp__<server_id>__<tool_name>`), or `None` when the name is not
/// forbidden or is not a well-formed exposed name.
///
/// Both the advertise filter (`kumo-agent::support::collect_tools_for_bot`)
/// and the dispatch gate (`kumo-agent::mcp_surface::computer_surface_denial`)
/// call this one function, so the two sides can never disagree about a
/// tool: hiding a callable tool and advertising an uncallable one are both
/// impossible. The name is parsed with the same fail-closed rules as
/// [`mcp_server_id_from_tool_name`]; a name the strict parser refuses is
/// left to that gate (`mcp_surface_claim_from_tool_name`), never guessed
/// apart here.
pub fn forbidden_mcp_tool(tool_name: &str) -> Option<ForbiddenMcpTool<'_>> {
    let (server_id, tool) = split_exposed_tool_name(tool_name)?;
    let reason = computer_surface_forbidden_tool(tool)?;
    Some(ForbiddenMcpTool {
        server_id,
        tool_name: tool,
        reason,
    })
}

/// Comparison key of a tool name: camelCase boundaries split to `_` first,
/// then lowercase ASCII, `_`/`-`/punctuation folded to one `_`, boundary `_`
/// trimmed.
///
/// The split runs on the raw case, before lowercasing erases it: a boundary
/// is an uppercase letter preceded by a lowercase letter/digit
/// (`evaluateScript`), or by an uppercase letter and followed by a lowercase
/// one (the acronym-to-word edge in `runJSCode` → `run_js_code`). All-caps
/// runs get no split, so `BROWSER-EVALUATE` still folds to `browser_evaluate`
/// instead of one-letter words.
fn forbidden_match_key(raw: &str) -> String {
    let raw_chars: Vec<char> = raw.chars().collect();
    let mut key = String::with_capacity(raw.len());
    for (idx, &c) in raw_chars.iter().enumerate() {
        if c.is_ascii_uppercase() && idx > 0 {
            let prev = raw_chars[idx - 1];
            let next_is_lower = raw_chars
                .get(idx + 1)
                .is_some_and(|next| next.is_ascii_lowercase());
            let camel_boundary = prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_is_lower);
            if camel_boundary
                && key
                    .chars()
                    .last()
                    .is_some_and(|last| last.is_ascii_alphanumeric())
            {
                key.push('_');
            }
        }
        let mapped = if c.is_ascii_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            '_'
        };
        if mapped == '_' && key.ends_with('_') {
            continue;
        }
        key.push(mapped);
    }
    key.trim_matches('_').to_string()
}

/// Format an OpenAI/Anthropic-compatible tool identifier
/// (`^[a-zA-Z0-9_-]+$`) as `mcp__<server_id>__<tool_name>`.
///
/// Every segment is sanitized so the exposed name carries **exactly one**
/// `__` separator by construction, which is what lets the dispatch gate
/// attribute a call to its server without guessing (F14 m1):
///
/// - characters outside the registry alphabet become `_`, except
///   non-ASCII/control runs, which become
///   [`MCP_NONASCII_SEGMENT_MARKER`] once per run so the formatted handle
///   still shows the raw name was unverifiable (a plain `_` would erase
///   that fact and let `browser_evaluat<CR>` slip past the native gate as
///   the innocuous-looking `browser_evaluat_`);
/// - runs of `__` collapse to a single `_` (a tool literally named
///   `foo__bar` is exposed as `mcp__server__foo_bar` instead of a name the
///   strict parser would have to refuse);
/// - an underscore fused with the separator is folded away: the server
///   segment loses trailing underscores and the tool segment loses leading
///   ones, because `server-_` + `tool` and `server-` + `_tool` would format
///   to the same bytes and could not be told apart again.
///
/// The raw server id and raw tool name are never lost — callers (the MCP
/// manager's tool index) keep the pair and dispatch by it — so the exposed
/// name is only a handle. Two raw tool names that sanitize to the same
/// handle therefore share it, and the first/last one wins in that index.
pub fn format_mcp_tool_name(server_id: &str, tool_name: &str) -> String {
    format!(
        "{MCP_TOOL_PREFIX}{}{MCP_TOOL_SEPARATOR}{}",
        sanitize_segment(server_id, true),
        sanitize_segment(tool_name, false)
    )
}

/// Extract the server id segment from an exposed MCP tool name
/// (`mcp__<server_id>__<tool_name>`), or `None` when the name is not a
/// well-formed MCP namespaced name.
///
/// Parsing is fail-closed: no `mcp__` prefix, no `__` separator, an empty
/// server/tool segment, more than one separator, or a separator fused with
/// a boundary underscore all yield `None`. Such a name cannot be attributed
/// to a server without guessing (an id like `browser-a__evil` must never be
/// read as server `browser-a` plus a tool named `evil`), so the dispatch
/// gate treats it as unattributable instead of splitting at the first (or
/// last) separator. Use [`mcp_surface_claim_from_tool_name`] to still fail
/// closed on a malformed name that *claims* a computer-surface server.
pub fn mcp_server_id_from_tool_name(tool_name: &str) -> Option<&str> {
    split_exposed_tool_name(tool_name).map(|(server_id, _)| server_id)
}

/// Tool segment of an exposed MCP tool name
/// (`mcp__<server_id>__<tool_name>`), or `None` when the name is not
/// well-formed (the same fail-closed rules as
/// [`mcp_server_id_from_tool_name`]).
pub fn mcp_tool_segment_from_tool_name(tool_name: &str) -> Option<&str> {
    split_exposed_tool_name(tool_name).map(|(_, tool)| tool)
}

/// Attribute an exposed MCP tool name to its server and tool segment,
/// fail-closed on every ambiguity described in
/// [`mcp_server_id_from_tool_name`].
fn split_exposed_tool_name(tool_name: &str) -> Option<(&str, &str)> {
    let rest = tool_name.strip_prefix(MCP_TOOL_PREFIX)?;
    // Fail-closed: exactly one separator may follow the prefix.
    if rest.matches(MCP_TOOL_SEPARATOR).count() != 1 {
        return None;
    }
    let (server_id, tool) = rest.split_once(MCP_TOOL_SEPARATOR)?;
    if server_id.is_empty() || tool.is_empty() {
        return None;
    }
    // A `_` fused with the separator is ambiguous: `server-___tool` can be
    // either (`server-_`,`tool`) or (`server-`,`_tool`) — refuse it instead
    // of attributing one of them.
    if server_id.ends_with('_') || tool.starts_with('_') {
        return None;
    }
    Some((server_id, tool))
}

/// Best-effort computer-surface attribution for a name the strict parser
/// refuses, or `None` when the leading segment is not a surface server.
///
/// The returned segment is **not** a routing claim — it is only used to
/// decide a fail-closed rejection. A name such as
/// `mcp__browser-a__evil__navigate` (two separators, refused by
/// [`mcp_server_id_from_tool_name`]) still clearly claims the `browser-a`
/// surface prefix, so the dispatch gate must reject it instead of letting it
/// reach the external provider un-gated (F14 m1).
pub fn mcp_surface_claim_from_tool_name(tool_name: &str) -> Option<&str> {
    let rest = tool_name.strip_prefix(MCP_TOOL_PREFIX)?;
    let head = rest.split(MCP_TOOL_SEPARATOR).next()?;
    if is_computer_surface_server(head) {
        Some(head)
    } else {
        None
    }
}

/// Sanitize one segment into `[A-Za-z0-9_-]` with no `__` and no underscore
/// fused with the separator (`server_side` selects which boundary is folded).
///
/// A run of non-ASCII/control characters becomes one
/// `_<marker>_` ([`MCP_NONASCII_SEGMENT_MARKER`]) instead of a plain `_`:
/// the marker is what lets a later gate tell "raw name was unverifiable"
/// apart from "raw name happened to hold punctuation".
fn sanitize_segment(raw: &str, server_side: bool) -> String {
    let mut collapsed = String::with_capacity(raw.len());
    let mut in_unverifiable_run = false;
    for c in raw.chars() {
        if !c.is_ascii() || c.is_control() {
            if !in_unverifiable_run {
                for marker_char in format!("_{MCP_NONASCII_SEGMENT_MARKER}_").chars() {
                    if marker_char == '_' && collapsed.ends_with('_') {
                        continue;
                    }
                    collapsed.push(marker_char);
                }
                in_unverifiable_run = true;
            }
            continue;
        }
        in_unverifiable_run = false;
        let mapped = if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            c
        } else {
            '_'
        };
        // Collapse runs of `_` (the separator byte) into one.
        if mapped == '_' && collapsed.ends_with('_') {
            continue;
        }
        collapsed.push(mapped);
    }
    let trimmed = if server_side {
        collapsed.trim_end_matches('_')
    } else {
        collapsed.trim_start_matches('_')
    };
    // An empty segment would make the name unparseable; `-` keeps the
    // separator unambiguous without pretending a `_` boundary exists. It
    // is not a valid server/tool name in practice (registration refuses an
    // empty id and `tools/list` never returns an empty tool name), so it
    // only ever appears for hostile input and stays fail-closed.
    if trimmed.is_empty() {
        "-".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(mode: ComputerMode, allowlist: &[&str]) -> ComputerConfig {
        ComputerConfig {
            mode,
            mcp_servers: allowlist.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn surface_prefix_classification_is_single_sourced() {
        assert!(is_computer_surface_server("browser-x"));
        assert!(is_computer_surface_server("computer-y"));
        assert!(!is_computer_surface_server("my-browser-1"));
        assert!(!is_computer_surface_server("browserx"));
        assert!(!is_computer_surface_server("github"));
        assert!(!is_computer_surface_server(""));
    }

    #[test]
    fn mode_predicate_is_positive_and_exhaustive() {
        assert!(!computer_surface_is_on(ComputerMode::Off));
        for mode in [
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ] {
            assert!(computer_surface_is_on(mode), "mode {mode:?} is on");
        }
    }

    #[test]
    fn surface_allowed_needs_mode_and_allowlisted_id() {
        let on = computer(ComputerMode::Browser, &["browser-x"]);
        assert!(computer_surface_allowed(&on, "browser-x"));
        assert!(!computer_surface_allowed(&on, "browser-other"));

        let off = computer(ComputerMode::Off, &["browser-x"]);
        assert!(!computer_surface_allowed(&off, "browser-x"));

        // General-purpose servers never consult the surface config.
        assert!(computer_surface_allowed(&off, "github"));
    }

    #[test]
    fn forbidden_exact_set_names_the_two_code_executing_playwright_tools() {
        // Layer 1: the two code-executing tools of Playwright MCP 0.0.87
        // (pw-spike `tools/list`) are forbidden, with their own reason
        // classes.
        assert_eq!(
            computer_surface_forbidden_tool("browser_run_code_unsafe"),
            Some(FORBIDDEN_TOOL_SERVER_CODE_EXEC)
        );
        assert_eq!(
            computer_surface_forbidden_tool("browser_evaluate"),
            Some(FORBIDDEN_TOOL_PAGE_CODE_EXEC)
        );
        assert_ne!(
            FORBIDDEN_TOOL_SERVER_CODE_EXEC, FORBIDDEN_TOOL_PAGE_CODE_EXEC,
            "the reason class is honest about which risk applies"
        );

        // Normal browser tools are never forbidden: the surface exists for
        // them, and a false positive here would kill the feature. The names
        // are the real 0.0.87 tools (a made-up one would prove nothing).
        for benign in [
            "browser_navigate",
            "browser_navigate_back",
            "browser_click",
            "browser_take_screenshot",
            "browser_snapshot",
            "browser_find",
            "browser_console_messages",
            "browser_network_requests",
            "browser_file_upload",
            "browser_press_key",
            "browser_tabs",
            "browser_close",
            "browser_resize",
            "browser_handle_dialog",
            "browser_emulate_media",
            "browser_fill_form",
            "browser_select_option",
            "browser_drag",
            "browser_hover",
            "browser_wait_for",
            "browser_drop",
            "browser_type",
            "browser_network_request",
            "computer_click",
            "computer_type",
            "echo",
            "",
        ] {
            assert_eq!(
                computer_surface_forbidden_tool(benign),
                None,
                "{benign} must stay callable"
            );
        }
    }

    #[test]
    fn code_execution_pattern_family_catches_other_toolings() {
        // Layer 2: a hidden closed set cannot cover a different tooling with
        // the same risk. Chrome DevTools MCP names its JS runner
        // `evaluate_script`; other servers ship `run_script`, `run_steps`,
        // `set_input_files`. Every hit carries the generic class reason.
        for name in [
            "evaluate_script", // Chrome DevTools MCP
            "browser_evaluate_script",
            "evaluate",
            "_evaluate",
            "evaluate_",
            "browser_run_script",
            "run_script",
            "browser_run_steps",
            "run_steps",
            "set_input_files",
            "browser_set_input_files",
            "execute_script",
            "browser_execute_script",
            "browser_script",
            "upload_script",
            "execute_code",
            "browser_execute_code",
            "eval",
            "browser_eval",
            "run_js",
            "browser_run_js",
            "script_run",
            "browser_script_run",
        ] {
            assert_eq!(
                computer_surface_forbidden_tool(name),
                Some(FORBIDDEN_TOOL_CODE_EXEC_CLASS),
                "{name} is in the code-execution class"
            );
        }

        // A run-code name the exact set does not carry still lands in the
        // class, with the class reason rather than the Playwright one.
        for name in [
            "browser_run_code",
            "browser_run_code_unsafe_evil",
            "evil_browser_run_code_unsafe",
        ] {
            assert_eq!(
                computer_surface_forbidden_tool(name),
                Some(FORBIDDEN_TOOL_CODE_EXEC_CLASS),
                "{name} runs code"
            );
        }

        // The exact names keep their specific class even though the pattern
        // layer also covers them: the more precise reason wins.
        assert_eq!(
            computer_surface_forbidden_tool("browser_run_code_unsafe"),
            Some(FORBIDDEN_TOOL_SERVER_CODE_EXEC)
        );
        assert_ne!(
            FORBIDDEN_TOOL_CODE_EXEC_CLASS,
            FORBIDDEN_TOOL_SERVER_CODE_EXEC
        );
    }

    #[test]
    fn code_execution_patterns_match_whole_words_never_substrings() {
        // The false-positive contract: a word that merely *contains* one of
        // the families must stay callable, otherwise a plain snapshot named
        // `..._script_snapshot` or a `snapshot`/`runaway` tool would be
        // refused for no reason.
        for benign in [
            "browser_script_snapshot",
            "script_snapshot",
            "browser_scripts",
            "snapshot",
            "browser_snapshot",
            "browser_evaluat",
            "browser_evaluator",
            "evaluation_report",
            "browser_code",
            "code_search",
            "runaway",
            "browser_run",
            "run_step",
            "steps_list",
            "execute_plan",
            "input_files_list",
            "set_input_lock",
            "browser_type_scripted",
            // CamelCase twins of the benign names above stay benign: the
            // split produces whole words (`browser_snapshot`), never a hit.
            "browserSnapshot",
            "evaluatorTool",
            "evaluationReport",
            "scriptSnapshot",
            "codeRunner",
            "browserEvaluat",
        ] {
            assert_eq!(
                computer_surface_forbidden_tool(benign),
                None,
                "{benign} does not execute code and must stay callable"
            );
        }
    }

    #[test]
    fn camel_case_names_split_onto_the_same_verdict() {
        // B1-wirefix #3: folding used to lowercase camelCase into one word
        // (`evaluateScript` → `evaluatescript`), escaping every pattern.
        // The boundary split runs before lowercasing, so camelCase twins
        // land on the snake_case verdict — exact set included.
        assert_eq!(
            computer_surface_forbidden_tool("browserEvaluate"),
            Some(FORBIDDEN_TOOL_PAGE_CODE_EXEC),
            "camelCase twin of the exact name keeps the exact reason"
        );
        assert_eq!(
            computer_surface_forbidden_tool("browserRunCodeUnsafe"),
            Some(FORBIDDEN_TOOL_SERVER_CODE_EXEC)
        );
        for name in [
            "evaluateScript",
            "runCode",
            "executeCode",
            "executeScript",
            "runJs",
            "scriptRun",
            "evalScript",
            "runJSCode",
        ] {
            assert_eq!(
                computer_surface_forbidden_tool(name),
                Some(FORBIDDEN_TOOL_CODE_EXEC_CLASS),
                "{name} splits onto a code-execution pattern"
            );
        }
        // All-caps runs are not split into one-letter words: the existing
        // case-folding verdicts are unchanged.
        assert_eq!(
            computer_surface_forbidden_tool("BROWSER-EVALUATE"),
            Some(FORBIDDEN_TOOL_PAGE_CODE_EXEC)
        );
    }

    #[test]
    fn sanitize_marks_non_ascii_and_control_runs_instead_of_erasing_them() {
        // N1: a raw homoglyph/CR used to fold to a plain `_`, producing an
        // innocuous ASCII handle the native gate could not tell from a real
        // ordinary tool. The formatted handle now carries the marker.
        for raw in [
            "browser_evaluat\u{0435}", // Cyrillic `е`
            "browser_evaluat\r",
            "browser_evaluat\u{0}",
            "browser_evaluat\u{2028}",
        ] {
            let fqn = format_mcp_tool_name("browser-x", raw);
            assert!(
                fqn.contains(MCP_NONASCII_SEGMENT_MARKER),
                "{raw:?} must stay visibly unverifiable: {fqn}"
            );
            assert_eq!(
                mcp_server_id_from_tool_name(&fqn),
                Some("browser-x"),
                "{fqn} must still attribute to its server"
            );
            assert!(
                fqn.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{fqn} stays inside the registry alphabet"
            );
        }
        // Ordinary names are untouched by the marker.
        assert_eq!(
            format_mcp_tool_name("browser-ccddeeff", "browser_take_screenshot"),
            "mcp__browser-ccddeeff__browser_take_screenshot"
        );
        assert!(!format_mcp_tool_name("browser-x", "browser_navigate")
            .contains(MCP_NONASCII_SEGMENT_MARKER));
        // Printable ASCII punctuation keeps the old folding (no marker):
        // the comparison fold, not the marker, owns that verdict.
        assert!(
            !format_mcp_tool_name("browser-x", "browser.run.code.unsafe")
                .contains(MCP_NONASCII_SEGMENT_MARKER)
        );
    }

    #[test]
    fn single_line_echo_clips_at_128_chars_with_ellipsis() {
        let exact = "a".repeat(128);
        assert_eq!(single_line_echo(&exact), exact, "128 chars pass unclipped");
        let over = "a".repeat(129);
        let clipped = single_line_echo(&over);
        assert_eq!(clipped.chars().count(), 129, "128 chars + the ellipsis");
        assert!(clipped.ends_with('…'), "{clipped}");
        assert_eq!(&clipped[..128], exact.as_str());
        assert_eq!(
            single_line_echo("a\nb\rc\u{2028}d"),
            "a\u{FFFD}b\u{FFFD}c\u{FFFD}d"
        );
    }

    #[test]
    fn forbidden_matching_folds_separators_onto_the_same_verdict() {
        // Comparison folding: case, `-`, `_` runs and hostile punctuation
        // all collapse to the same key, so a renamed export cannot dodge the
        // gate.
        for variant in [
            "browser_run_code_unsafe",
            "Browser_Run_Code_Unsafe",
            "browser-run-code-unsafe",
            "browser.run.code.unsafe",
            "browser__run__code__unsafe",
            " browser_run_code_unsafe ",
            "browser_run_code_unsafe\n",
        ] {
            assert_eq!(
                computer_surface_forbidden_tool(variant),
                Some(FORBIDDEN_TOOL_SERVER_CODE_EXEC),
                "{variant:?} must fold to the forbidden key"
            );
        }
        for variant in ["BROWSER-EVALUATE", "_browser_evaluate_", "browser evaluate"] {
            assert_eq!(
                computer_surface_forbidden_tool(variant),
                Some(FORBIDDEN_TOOL_PAGE_CODE_EXEC),
                "{variant:?} must fold to the forbidden key"
            );
        }
        // The fold is comparison-only: it never turns a word into a
        // different family (`evaluat` stays `evaluat`).
        for variant in ["BROWSER-EVALUAT", "browser.evaluat"] {
            assert_eq!(
                computer_surface_forbidden_tool(variant),
                None,
                "{variant:?}"
            );
        }
    }

    #[test]
    fn forbidden_exposed_name_is_attributed_to_its_server() {
        let exposed = format_mcp_tool_name("browser-x", "browser_run_code_unsafe");
        assert_eq!(exposed, "mcp__browser-x__browser_run_code_unsafe");
        let forbidden = forbidden_mcp_tool(&exposed).expect("exposed name must be forbidden");
        assert_eq!(forbidden.server_id, "browser-x");
        assert_eq!(forbidden.tool_name, "browser_run_code_unsafe");
        assert_eq!(forbidden.reason, FORBIDDEN_TOOL_SERVER_CODE_EXEC);

        // Short clone ids (`browser-<8 chars>`) and the `computer-` family
        // are the same rule.
        let clone = format_mcp_tool_name("browser-ccddeeff", "browser_evaluate");
        assert_eq!(
            forbidden_mcp_tool(&clone)
                .expect("clone id fails to attribute")
                .server_id,
            "browser-ccddeeff"
        );
        let computer = format_mcp_tool_name("computer-y", "browser_evaluate");
        assert_eq!(
            forbidden_mcp_tool(&computer)
                .expect("computer id fails to attribute")
                .server_id,
            "computer-y"
        );

        // The rule is tool-level, not server-level: a forbidden name on a
        // general server is still forbidden (a tool that says "run arbitrary
        // code unsafe" is not made safe by its server's id).
        let general = format_mcp_tool_name("github", "browser_run_code_unsafe");
        assert_eq!(
            forbidden_mcp_tool(&general)
                .expect("general server forbidden tool must be caught")
                .server_id,
            "github"
        );
    }

    #[test]
    fn forbidden_verdict_is_none_for_normal_and_unattributable_names() {
        for benign in [
            "mcp__browser-x__browser_navigate",
            "mcp__browser-x__browser_click",
            "mcp__github__create_issue",
            "mcp__alpha__echo",
            // The pattern layer is comparison-only as well: a near-name that
            // is not in a code-execution family stays an ordinary tool.
            "mcp__browser-x__browser_evaluat",
            "mcp__browser-x__browser_script_snapshot",
            // Not MCP-shaped / unattributable: never guessed apart here.
            "browser_run_code_unsafe",
            "mcp__browser-x__browser_run_code_unsafe__again",
            "mcp____browser_run_code_unsafe",
            "mcp__browser-x____browser_run_code_unsafe",
            "mcp__browser-x__",
            "",
        ] {
            assert_eq!(
                forbidden_mcp_tool(benign),
                None,
                "{benign} must not be attributed here"
            );
        }

        // A well-formed name the pattern layer catches is attributed to its
        // server with the class reason (`run_code` under a different name).
        let class_name = format_mcp_tool_name("browser-x", "browser_run_code_unsafe_evil");
        assert_eq!(
            forbidden_mcp_tool(&class_name)
                .expect("class hit must be attributed")
                .reason,
            FORBIDDEN_TOOL_CODE_EXEC_CLASS
        );
    }

    #[test]
    fn tool_segment_accessor_agrees_with_the_server_parser() {
        assert_eq!(
            mcp_tool_segment_from_tool_name("mcp__browser-x__browser_navigate"),
            Some("browser_navigate")
        );
        assert_eq!(
            mcp_tool_segment_from_tool_name("mcp__browser-x__tool__extra"),
            None
        );
        assert_eq!(
            mcp_tool_segment_from_tool_name("mcp__browser-x___tool"),
            None
        );
        assert_eq!(mcp_tool_segment_from_tool_name("fs_read"), None);
        // Both accessors agree on the same parse.
        for name in [
            "mcp__browser-x__browser_navigate",
            "mcp__alpha__tool",
            "mcp__browser-x__a__b",
        ] {
            assert_eq!(
                mcp_server_id_from_tool_name(name).is_some(),
                mcp_tool_segment_from_tool_name(name).is_some(),
                "{name}"
            );
        }
    }

    #[test]
    fn forbidden_tool_rule_version_is_pinned() {
        // Pin: quietly reverting the production constant to v2 would
        // silently re-certify sessions under the old rule; bumping it
        // must be a conscious change that updates this assertion too.
        assert_eq!(FORBIDDEN_TOOL_RULE_VERSION, "forbidden-rule/v3");
    }

    #[test]
    fn policy_digest_changes_with_the_rule_or_the_set() {
        // The external-surface signature embeds this digest, so it is the
        // thing that must move when the policy moves — independently of the
        // server list.
        let in_force = forbidden_tool_policy_digest();
        assert_eq!(in_force.len(), 64, "four 64-bit lanes, hex-rendered");
        assert!(in_force.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(
            in_force,
            forbidden_tool_policy_digest(),
            "the digest is deterministic"
        );

        let base = [("browser_evaluate", FORBIDDEN_TOOL_PAGE_CODE_EXEC)];
        let rule = "forbidden-rule/v2";
        let digest = policy_digest(rule, &base);

        // Adding a name (the exact set growing) changes the digest.
        let mut grown = base.to_vec();
        grown.push(("browser_run_script", FORBIDDEN_TOOL_CODE_EXEC_CLASS));
        assert_ne!(digest, policy_digest(rule, &grown));

        // Re-classifying one name changes it too: the reason is part of the
        // policy, not decoration.
        let reclassified = [("browser_evaluate", FORBIDDEN_TOOL_SERVER_CODE_EXEC)];
        assert_ne!(digest, policy_digest(rule, &reclassified));

        // A rule change with an identical set (a new pattern family) is
        // caught by the rule version alone.
        assert_ne!(digest, policy_digest("forbidden-rule/v3", &base));
    }

    #[test]
    fn formatted_names_always_carry_exactly_one_separator() {
        // Hostile raw segments: separators in the tool, in the server id,
        // unicode, boundary underscores and empty segments.
        let cases = [
            ("browser-x", "navigate"),
            ("browser-x", "foo__bar"),
            ("browser-x", "foo___bar"),
            ("browser-x", "__leading"),
            ("browser-x", "trailing__"),
            ("browser-x__evil", "navigate"),
            ("browser-x_", "navigate"),
            ("_browser-x", "navigate"),
            ("browser.x", "na:vigate"),
            ("browser-ünïcode", "tool_ünï"),
            ("", ""),
            ("__", "___"),
        ];
        for (server, tool) in cases {
            let name = format_mcp_tool_name(server, tool);
            assert!(
                name.starts_with(MCP_TOOL_PREFIX),
                "{name} keeps the namespace prefix"
            );
            let parsed = mcp_server_id_from_tool_name(&name)
                .unwrap_or_else(|| panic!("{name} must stay parseable"));
            assert!(
                parsed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{name} stays inside the registry alphabet"
            );
            // Surface attribution survives sanitization: a surface id is
            // still a surface id after folding.
            if is_computer_surface_server(server) {
                assert!(
                    is_computer_surface_server(parsed),
                    "{name}: surface prefix must survive sanitization"
                );
            }
        }
    }

    #[test]
    fn double_underscore_tool_names_are_collapsed_not_ambiguous() {
        assert_eq!(
            format_mcp_tool_name("browser-x", "foo__bar"),
            "mcp__browser-x__foo_bar"
        );
        assert_eq!(
            format_mcp_tool_name("browser-x", "foo___bar"),
            "mcp__browser-x__foo_bar"
        );
        assert_eq!(
            format_mcp_tool_name("browser-x__evil", "foo"),
            "mcp__browser-x_evil__foo"
        );
        // Normal names stay byte-identical (the clone registry depends on it).
        assert_eq!(
            format_mcp_tool_name("browser-ccddeeff", "browser_take_screenshot"),
            "mcp__browser-ccddeeff__browser_take_screenshot"
        );
    }

    #[test]
    fn parse_is_fail_closed_on_ambiguous_boundaries() {
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__alpha__echo"),
            Some("alpha")
        );
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-a__evil__navigate"),
            None
        );
        // `server-_` + `tool` and `server-` + `_tool` format to the same
        // bytes; neither interpretation may win.
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-1___tool"),
            None,
            "a `_` fused with the separator is ambiguous"
        );
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-1__tool_"),
            Some("browser-1"),
            "a trailing underscore in the tool segment is unambiguous"
        );
        assert_eq!(mcp_server_id_from_tool_name("mcp__browser-1__"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp____tool"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp__noseparator"), None);
        assert_eq!(mcp_server_id_from_tool_name("fs_read"), None);
        assert_eq!(mcp_server_id_from_tool_name(""), None);
    }

    #[test]
    fn allowlist_never_contains_a_forbidden_tool() {
        assert_eq!(COMPUTER_TOOL_ALLOWLIST.len(), 39);
        let mut sorted: Vec<&&str> = COMPUTER_TOOL_ALLOWLIST.iter().collect();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 39, "allowlist names are unique");
        for name in COMPUTER_TOOL_ALLOWLIST {
            assert_eq!(
                computer_surface_forbidden_tool(name),
                None,
                "allowlisted {name} must never be a code-exec class tool"
            );
            assert!(is_model_surface_tool_allowed("computer-ccddeeff", name));
        }
    }

    #[test]
    fn model_visibility_mask_withholds_every_driver_tool() {
        // The mask now covers the whole 39-name driver partition: the model
        // surface is the four semantic tools only. It sits ABOVE the allowlist
        // and never edits it; none is a KumoBot synthetic or code-exec class.
        assert_eq!(MODEL_HIDDEN_COMPUTER_TOOLS.len(), 39);
        let mut unique = MODEL_HIDDEN_COMPUTER_TOOLS.to_vec();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 39, "hidden names are unique");
        for name in MODEL_HIDDEN_COMPUTER_TOOLS {
            assert!(
                COMPUTER_TOOL_ALLOWLIST.contains(name),
                "{name} must stay in the 39-name driver partition"
            );
            assert!(
                !COMPUTER_SYNTHETIC_TOOLS.contains(name),
                "{name} must not be a KumoBot synthetic"
            );
            assert_eq!(
                computer_surface_forbidden_tool(name),
                None,
                "{name} is withheld for surface economy, not for being unsafe"
            );
            assert!(is_model_hidden_computer_tool(name), "{name}");
        }
        // Normalized whole-name matching, exactly like the allowlist.
        assert!(is_model_hidden_computer_tool("GetScreenSize"));
        assert!(is_model_hidden_computer_tool("setAgentCursorEnabled"));
        assert!(is_model_hidden_computer_tool("health-report"));
        assert!(is_model_hidden_computer_tool("click"));
        assert!(!is_model_hidden_computer_tool("computer_act"));
        assert!(!is_model_hidden_computer_tool(""));
    }

    #[test]
    fn model_visible_surface_is_the_four_semantic_tools() {
        // 39 driver tools + 4 semantic = 43; minus the 39-name mask = 4.
        // Pinned name by name: this is the whole model menu now, so an
        // accidental extra/missing entry must fail loudly.
        let visible = model_visible_computer_tools();
        assert_eq!(
            visible,
            vec![
                "computer_act",
                "computer_find",
                "computer_check",
                "computer_say",
            ]
        );
        assert_eq!(visible.len(), 4);
        // The partition is closed under the mask: every allowlisted driver
        // tool or synthetic is either visible or hidden, never neither.
        for name in COMPUTER_TOOL_ALLOWLIST
            .iter()
            .chain(COMPUTER_SYNTHETIC_TOOLS.iter())
        {
            assert!(
                visible.contains(name) || MODEL_HIDDEN_COMPUTER_TOOLS.contains(name),
                "{name} must be visible or hidden"
            );
            assert!(
                !(visible.contains(name) && MODEL_HIDDEN_COMPUTER_TOOLS.contains(name)),
                "{name} cannot be both"
            );
        }
        assert_eq!(
            visible.len() + MODEL_HIDDEN_COMPUTER_TOOLS.len(),
            COMPUTER_TOOL_ALLOWLIST.len() + COMPUTER_SYNTHETIC_TOOLS.len(),
            "43 = 4 visible + 39 hidden"
        );
        for synthetic in COMPUTER_SYNTHETIC_TOOLS {
            assert!(visible.contains(synthetic), "{synthetic} must stay visible");
        }
        // Guide flight withholds the one mutating semantic tool; the other
        // three stay so the agent can still look, check and narrate.
        let guide = crate::ComputerFlightConfig {
            mode: crate::ComputerFlightMode::Guide,
            ..Default::default()
        };
        assert!(!is_model_visible_computer_tool_for_flight(
            "computer-ccddeeff",
            "computer_act",
            Some(&guide)
        ));
        assert!(is_model_visible_computer_tool_for_flight(
            "computer-ccddeeff",
            "computer_find",
            Some(&guide)
        ));
        let drive = crate::ComputerFlightConfig::default();
        assert!(is_model_visible_computer_tool_for_flight(
            "computer-ccddeeff",
            "computer_act",
            Some(&drive)
        ));
        // Legacy `dry_run: true` with no written mode folds to DryRun, which
        // still exposes the mutating tool (it refuses at execution instead).
        let legacy = crate::ComputerFlightConfig {
            dry_run: true,
            ..Default::default()
        };
        assert_eq!(
            legacy.effective_mode(),
            crate::ComputerFlightMode::DryRun
        );
        assert!(legacy.is_dry_run());
        assert!(!legacy.is_guide());
    }

    #[test]
    fn model_visibility_never_shifts_the_reading_action_boundary() {
        // The relay derives its takeover holder class from this exact split
        // (`crates/kumo-mcp/src/proxy.rs`: COMPUTER_READING_SECTION_LEN = 17),
        // so the mask must not move any allowlist entry.
        assert_eq!(COMPUTER_TOOL_ALLOWLIST.len(), 39);
        assert_eq!(COMPUTER_TOOL_ALLOWLIST[16], "clipboard_read");
        assert_eq!(COMPUTER_TOOL_ALLOWLIST[17], "click");
        // The whole Reading section is withheld, not just part of it.
        let reading_hidden = COMPUTER_TOOL_ALLOWLIST[..17]
            .iter()
            .filter(|name| is_model_hidden_computer_tool(name))
            .count();
        let action_hidden = COMPUTER_TOOL_ALLOWLIST[17..]
            .iter()
            .filter(|name| is_model_hidden_computer_tool(name))
            .count();
        assert_eq!(reading_hidden, 17, "17 Reading tools are withheld");
        assert_eq!(action_hidden, 22, "22 Actions tools are withheld");
    }

    #[test]
    fn partition_membership_and_model_visibility_are_two_layers() {
        // Layer 1 (is_model_surface_tool_allowed) is driver-partition
        // membership: KumoBot's own internal paths need it (executor safety
        // floor, activity attribution, relay mutation class). Layer 2
        // (is_model_visible_computer_tool) is the model's rule, and it is the
        // one advertise + dispatch share.
        for name in COMPUTER_TOOL_ALLOWLIST
            .iter()
            .chain(COMPUTER_SYNTHETIC_TOOLS.iter())
        {
            assert!(is_model_surface_tool_allowed("computer-ccddeeff", name));
            assert_eq!(
                is_model_visible_computer_tool("computer-ccddeeff", name),
                !is_model_hidden_computer_tool(name),
                "{name}: visibility = partition membership minus the mask"
            );
        }
        // Monotonicity: visible implies partitioned; never the other way.
        for hidden in MODEL_HIDDEN_COMPUTER_TOOLS {
            assert!(!is_model_visible_computer_tool("computer-ccddeeff", hidden));
            assert!(is_model_surface_tool_allowed("computer-ccddeeff", hidden));
        }
        // Every driver verb is partitioned *and* masked, so the model surface
        // carries none of them: `getWindowState` is an engine-internal read
        // now, and so is the whole action section (`click`).
        for driver in ["getWindowState", "getScreenSize", "click", "Click"] {
            assert!(
                is_model_surface_tool_allowed("computer-ccddeeff", driver),
                "{driver} stays in the driver partition"
            );
            assert!(
                !is_model_visible_computer_tool("computer-ccddeeff", driver),
                "{driver} is withheld from the model surface"
            );
        }
        // The four semantic tools are the visible half of the surface: each one
        // is partition-allowed, not masked, and visible under any normalized
        // spelling.
        for semantic in COMPUTER_SEMANTIC_TOOLS {
            assert!(
                is_model_surface_tool_allowed("computer-ccddeeff", semantic),
                "{semantic} joins through the synthetic chain"
            );
            assert!(
                !is_model_hidden_computer_tool(semantic),
                "{semantic} is never masked"
            );
            assert!(
                is_model_visible_computer_tool("computer-ccddeeff", semantic),
                "{semantic} is the model surface"
            );
        }
        assert!(is_model_visible_computer_tool(
            "computer-ccddeeff",
            "computerAct"
        ));
        assert!(is_model_visible_computer_tool(
            "computer-ccddeeff",
            "ComputerCheck"
        ));
        // Non-`computer-` servers are untouched by the mask: `browser-` keeps
        // its own rules, general servers are never gated here.
        assert!(is_model_visible_computer_tool(
            "browser-ccddeeff",
            "browser_navigate"
        ));
        assert!(is_model_visible_computer_tool("github", "anything"));
        // A hidden name is still never visible on an unknown `computer-` id.
        assert!(!is_model_visible_computer_tool(
            "computer-00000000",
            "health_report"
        ));
    }

    #[test]
    fn browser_prefix_is_not_gated_by_the_computer_allowlist() {
        // Regression (contract §1.7): the allowlist is the cua-driver
        // surface only. A `browser-` server keeps its own tools; a
        // `computer-` server is default-denied outside the list.
        assert!(is_model_surface_tool_allowed(
            "browser-ccddeeff",
            "browser_navigate"
        ));
        assert!(!is_model_surface_tool_allowed(
            "computer-ccddeeff",
            "browser_navigate"
        ));
        assert!(!is_model_surface_tool_allowed(
            "computer-ccddeeff",
            "run_script"
        ));
        assert!(is_model_surface_tool_allowed("computer-ccddeeff", "click"));
        // Normalized whole-name matching: case/separator variants of an
        // allowed name pass, variants of a forbidden one still refuse.
        assert!(is_model_surface_tool_allowed("computer-ccddeeff", "Click"));
        assert!(!is_model_surface_tool_allowed(
            "computer-ccddeeff",
            "runScript"
        ));
        // General servers are never gated by this function.
        assert!(is_model_surface_tool_allowed("github", "anything"));
    }

    #[test]
    fn synthetic_computer_act_is_allowed_while_raw_run_steps_stays_forbidden() {
        // `computer_act` is the one mutating semantic tool: its payload is a
        // batch of typed steps, so the raw step/script runners stay refused
        // while the intent-level tool is partitioned and visible.
        assert_eq!(computer_surface_forbidden_tool("computer_act"), None);
        assert!(is_computer_synthetic_tool("computer_act"));
        assert!(is_computer_synthetic_tool("computerAct"));
        assert!(is_computer_semantic_tool("computer_act"));
        assert!(is_computer_semantic_mutation_tool("computer_act"));
        assert!(is_model_surface_tool_allowed(
            "computer-ccddeeff",
            "computer_act"
        ));
        assert!(is_model_visible_computer_tool(
            "computer-ccddeeff",
            "computer_act"
        ));
        // The raw runners stay out, whatever order the words take.
        for raw in ["run_steps", "run_script", "script_run", "browser_run_steps"] {
            assert!(
                !is_model_surface_tool_allowed("computer-ccddeeff", raw),
                "{raw} executes model-supplied code"
            );
            assert!(
                computer_surface_forbidden_tool(raw).is_some(),
                "{raw} carries a code-exec reason class"
            );
        }
        // `batch_actions` (the pre-v2 middleware synthetic that wrapped the step
        // batch) is retired: it is not forbidden, it simply is not a tool any
        // more — the same payload rides inside `computer_act` now.
        assert_eq!(computer_surface_forbidden_tool("batch_actions"), None);
        assert!(!is_computer_synthetic_tool("batch_actions"));
        assert!(!is_computer_semantic_tool("batch_actions"));
        assert!(!is_computer_semantic_mutation_tool("batch_actions"));
        assert!(!is_model_surface_tool_allowed(
            "computer-ccddeeff",
            "batch_actions"
        ));
    }

    #[test]
    fn semantic_tools_are_allowed_and_not_forbidden() {
        // The model surface is exactly these four names; the driver allowlist
        // partition they replaced is unchanged at 39 so the reading/action
        // split the relay indexes keeps its positions.
        assert_eq!(COMPUTER_SEMANTIC_TOOLS, COMPUTER_SYNTHETIC_TOOLS);
        assert_eq!(COMPUTER_SEMANTIC_TOOLS.len(), 4);
        assert_eq!(COMPUTER_TOOL_ALLOWLIST.len(), 39);
        for name in COMPUTER_SEMANTIC_TOOLS {
            assert_eq!(computer_surface_forbidden_tool(name), None, "{name}");
            assert!(is_computer_synthetic_tool(name), "{name}");
            assert!(is_computer_semantic_tool(name), "{name}");
            assert!(
                is_model_surface_tool_allowed("computer-ccddeeff", name),
                "{name}"
            );
            assert!(
                !COMPUTER_TOOL_ALLOWLIST.contains(name),
                "{name} stays out of the 39-name driver partition"
            );
        }
        // Normalized whole-name matching, like every list in this module.
        assert!(is_computer_synthetic_tool("computerAct"));
        assert!(is_computer_synthetic_tool("computerFind"));
        assert!(is_computer_synthetic_tool("computerCheck"));
        assert!(is_computer_synthetic_tool("computerSay"));
        assert!(is_computer_synthetic_tool("COMPUTER-SAY"));
        // Read synthetics are exactly the two intent-level reads; `computer_say`
        // narrates without mutating the desktop, and `computer_act` is the one
        // mutating semantic tool.
        assert_eq!(
            COMPUTER_SYNTHETIC_READ_TOOLS,
            &["computer_find", "computer_check"]
        );
        assert!(is_computer_synthetic_read_tool("computer_find"));
        assert!(is_computer_synthetic_read_tool("computerFind"));
        assert!(is_computer_synthetic_read_tool("computer_check"));
        assert!(!is_computer_synthetic_read_tool("computer_act"));
        assert!(!is_computer_synthetic_read_tool("computer_say"));
        assert!(!is_computer_synthetic_read_tool("click"));
        assert!(is_computer_semantic_mutation_tool("computer_act"));
        assert!(is_computer_semantic_mutation_tool("computerAct"));
        for read_or_narrate in ["computer_find", "computer_check", "computer_say"] {
            assert!(
                !is_computer_semantic_mutation_tool(read_or_narrate),
                "{read_or_narrate} does not mutate the desktop"
            );
        }
        // Flight is the only extra withhold: `Guide` drops the mutating tool.
        assert!(flight_hides_mutation_tools(Some(
            &crate::ComputerFlightConfig {
                mode: crate::ComputerFlightMode::Guide,
                ..Default::default()
            }
        )));
        assert!(!flight_hides_mutation_tools(None));
        assert!(!flight_hides_mutation_tools(Some(
            &crate::ComputerFlightConfig::default()
        )));
        assert!(!is_model_visible_computer_tool_for_flight(
            "computer-ccddeeff",
            "computer_act",
            Some(&crate::ComputerFlightConfig {
                mode: crate::ComputerFlightMode::Guide,
                ..Default::default()
            })
        ));
        assert!(is_model_visible_computer_tool_for_flight(
            "computer-ccddeeff",
            "computer_say",
            Some(&crate::ComputerFlightConfig {
                mode: crate::ComputerFlightMode::Guide,
                ..Default::default()
            })
        ));
    }

    #[test]
    fn browser_read_tools_are_observations_only() {
        // The `browser-` read partition exists because the driver allowlist
        // prefix cannot cover the Playwright clone; the two decisions must
        // not drift, so both sides are pinned here.
        for name in [
            "browser_snapshot",
            "browser_take_screenshot",
            "browser_find",
            "browser_console_messages",
            "browser_network_requests",
            "browser_network_request",
            "browser_wait_for",
        ] {
            assert!(is_browser_read_tool(name), "{name} reads");
            // Every read name is a real, callable Playwright tool: the
            // forbidden layer must leave it alone, otherwise the read
            // exemption would be dead policy data.
            assert_eq!(computer_surface_forbidden_tool(name), None, "{name}");
        }
        // Driver spellings normalize like the rest of this module.
        assert!(is_browser_read_tool("browserSnapshot"));
        assert!(is_browser_read_tool("BROWSER_SNAPSHOT"));

        // Everything that changes page or session state stays on the
        // asking side, including look-alikes of a read name.
        for name in [
            "browser_click",
            "browser_type",
            "browser_navigate",
            "browser_navigate_back",
            "browser_fill_form",
            "browser_press_key",
            "browser_select_option",
            "browser_drag",
            "browser_hover",
            "browser_drop",
            "browser_file_upload",
            "browser_handle_dialog",
            "browser_tabs",
            "browser_resize",
            "browser_emulate_media",
            "browser_close",
            "browser_snapshot_action",
            "snapshot",
            "",
        ] {
            assert!(!is_browser_read_tool(name), "{name} is not a read");
        }
        // A read name never leaks into the driver partition: the list only
        // describes `browser-` tools, and the 39-name allowlist is untouched.
        assert_eq!(COMPUTER_TOOL_ALLOWLIST.len(), 39);
        for name in BROWSER_READ_TOOLS {
            assert!(
                !COMPUTER_TOOL_ALLOWLIST.contains(name),
                "{name} must not join the cua-driver allowlist"
            );
        }
    }

    #[test]
    fn forbidden_pattern_layer_catches_devtools_names() {
        for name in [
            "run_code",
            "evaluate_script",
            "execute_script",
            "set_input_files",
        ] {
            assert!(
                computer_surface_forbidden_tool(name).is_some(),
                "{name} is a code-exec class name"
            );
        }
        assert_eq!(
            computer_surface_forbidden_tool("browser_script_snapshot"),
            None
        );
    }

    #[test]
    fn approval_payload_mask_covers_sensitive_segments_at_any_depth() {
        // SEC-MASK: the shared mask (native + ACP + Copilot) — sensitive
        // whole segments match case-insensitively at any depth, including
        // inside argument bags and arrays; the raw values never survive.
        let payload = serde_json::json!({
            "sessionId": "sess-1",
            "toolCall": {
                "toolCallId": "tc-1",
                "kind": "execute",
                "title": "Type the thing",
                "rawInput": {
                    "text": "typed-secret-1",
                    "Password": "typed-secret-2",
                    "accessToken": "typed-secret-3",
                    "api_key": "typed-secret-4",
                    "verificationCode": "typed-secret-5",
                    "args": ["typed-secret-6", { "client_secret": "typed-secret-7" }],
                    "element_token": "s1:0",
                    "url": "https://example.invalid/form",
                    "x": 10,
                },
            },
            "options": [{ "optionId": "once-id", "kind": "allow_once" }],
        });

        let masked = mask_approval_payload_value(&payload);
        let rendered = masked.to_string();
        for raw in [
            "typed-secret-1",
            "typed-secret-2",
            "typed-secret-3",
            "typed-secret-4",
            "typed-secret-5",
            "typed-secret-6",
            "typed-secret-7",
        ] {
            assert!(
                !rendered.contains(raw),
                "raw value must be masked: {raw} — {rendered}"
            );
        }
        assert!(rendered.contains("•••"), "the mask is stored: {rendered}");

        // Safe identity/action keys stay readable for the reviewer —
        // `element_token` is a snapshot handle despite its `token` part.
        assert_eq!(
            masked["toolCall"]["rawInput"]["element_token"],
            serde_json::json!("s1:0")
        );
        assert_eq!(
            masked["toolCall"]["rawInput"]["url"],
            serde_json::json!("https://example.invalid/form")
        );
        assert_eq!(masked["toolCall"]["rawInput"]["x"], serde_json::json!(10));
        assert_eq!(
            masked["toolCall"]["title"],
            serde_json::json!("Type the thing")
        );
        assert_eq!(
            masked["options"][0]["optionId"],
            serde_json::json!("once-id")
        );

        // Labels stay visible; neither the secret nor its length does — a
        // stored length would still fingerprint the typed value.
        assert_eq!(
            masked["toolCall"]["rawInput"]["text"],
            serde_json::json!("••• (masked)")
        );
        let lengths = mask_approval_payload_value(&serde_json::json!({
            "text": "short",
            "secret": "a-much-longer-secret-value",
        }));
        assert_eq!(
            lengths["text"], lengths["secret"],
            "two secrets of different lengths mask to the identical marker: {lengths}"
        );
        assert!(
            !lengths.to_string().contains("length"),
            "the mask never reports a length: {lengths}"
        );
        let numeric = mask_approval_payload_value(&serde_json::json!({ "token": 12345678 }));
        assert!(
            !numeric.to_string().contains("12345678"),
            "numeric secret never echoes: {numeric}"
        );

        // Substring lookalikes are not segments: `fingerprint` stays open.
        let lookalike = mask_approval_payload_value(&serde_json::json!({
            "fingerprint": "fp-visible",
            "url": "https://example.invalid",
        }));
        assert_eq!(lookalike["fingerprint"], serde_json::json!("fp-visible"));

        // The caller's original payload is untouched (dispatch keeps it).
        assert_eq!(
            payload["toolCall"]["rawInput"]["text"],
            serde_json::json!("typed-secret-1")
        );
    }

    #[test]
    fn frame_fingerprint_is_stable_and_change_sensitive() {
        assert_eq!(frame_fingerprint(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(
            frame_fingerprint(b"frame-bytes"),
            frame_fingerprint(b"frame-bytes")
        );
        assert_ne!(
            frame_fingerprint(b"frame-bytes"),
            frame_fingerprint(b"frame-bytez")
        );
    }

    #[test]
    fn unparseable_names_claim_a_surface_prefix_when_they_have_one() {
        assert_eq!(
            mcp_surface_claim_from_tool_name("mcp__browser-a__evil__navigate"),
            Some("browser-a")
        );
        assert_eq!(
            mcp_surface_claim_from_tool_name("mcp__computer-y__a__b"),
            Some("computer-y")
        );
        assert_eq!(
            mcp_surface_claim_from_tool_name("mcp__browser-x"),
            Some("browser-x"),
            "a surface-shaped name without a tool segment still claims"
        );
        // General and non-MCP-shaped names claim nothing: they stay
        // ungated and fall through to the provider (which reports
        // "unknown tool" honestly).
        assert_eq!(
            mcp_surface_claim_from_tool_name("mcp__alpha__tool__extra"),
            None
        );
        assert_eq!(
            mcp_surface_claim_from_tool_name("mcp__browserx__t__e"),
            None
        );
        assert_eq!(mcp_surface_claim_from_tool_name("mcp____x"), None);
        assert_eq!(mcp_surface_claim_from_tool_name("fs_read"), None);
        assert_eq!(mcp_surface_claim_from_tool_name(""), None);
    }
}
