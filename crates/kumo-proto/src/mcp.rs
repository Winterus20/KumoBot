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

/// Format an OpenAI/Anthropic-compatible tool identifier
/// (`^[a-zA-Z0-9_-]+$`) as `mcp__<server_id>__<tool_name>`.
///
/// Every segment is sanitized so the exposed name carries **exactly one**
/// `__` separator by construction, which is what lets the dispatch gate
/// attribute a call to its server without guessing (F14 m1):
///
/// - characters outside the registry alphabet become `_`;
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
    Some(server_id)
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
fn sanitize_segment(raw: &str, server_side: bool) -> String {
    let mut collapsed = String::with_capacity(raw.len());
    for c in raw.chars() {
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
