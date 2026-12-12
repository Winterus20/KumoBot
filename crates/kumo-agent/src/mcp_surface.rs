//! Dispatch-side gate for computer-surface MCP servers on the native bot path.
//!
//! A computer-surface server is an MCP server whose id starts with
//! `browser-` or `computer-` (the Wave 2 registration pattern:
//! `browser-<bot_id>` clones are born with that prefix). Every other MCP
//! server is general-purpose and is never affected by this gate, so existing
//! general MCP usage keeps working unchanged.
//!
//! Tool names reaching the external provider are the manager's exposed
//! namespaced names, `mcp__<server_id>__<tool_name>`
//! (`kumo-mcp/src/manager.rs`, `format_mcp_tool_name`): the server id and
//! tool name are sanitized to `[A-Za-z0-9_-]`, so hyphens inside a server id
//! (e.g. `browser-<uuid>`, `mock-tools`) survive verbatim and the separator
//! is the double underscore. Parsing therefore strips the `mcp__` prefix
//! and splits on the *first* `__`: the server segment is everything before
//! it (single `_` and `-` belong to the segment), and the tool remainder is
//! taken verbatim. Server ids containing `__` are not representable under
//! this scheme; Wave 2 ids (`browser-`/`computer-` + bot id) never do.
//!
//! The module serves both sides of the gate: `tool_exec` rejects a call
//! before it reaches the external provider, and
//! `support::collect_tools_for_bot` hides a disallowed server from the
//! advertised tool list with the same helpers, so the model is never shown
//! a tool it could not call.

use kumo_proto::{ComputerConfig, ComputerMode};

/// Whether `server_id` names a computer-surface MCP server.
///
/// Only the `browser-` and `computer-` prefixes count; ids that merely
/// contain those words (`my-browser-1`, `browserx`) are general-purpose.
pub(crate) fn is_computer_surface_server(server_id: &str) -> bool {
    server_id.starts_with("browser-") || server_id.starts_with("computer-")
}

/// Extract the server id segment from an exposed MCP tool name
/// (`mcp__<server_id>__<tool_name>`), or `None` when the name is not a
/// well-formed MCP namespaced name (no `mcp__` prefix, no `__` separator,
/// or an empty server/tool segment).
pub(crate) fn mcp_server_id_from_tool_name(tool_name: &str) -> Option<&str> {
    let rest = tool_name.strip_prefix("mcp__")?;
    let (server_id, tool) = rest.split_once("__")?;
    if server_id.is_empty() || tool.is_empty() {
        return None;
    }
    Some(server_id)
}

/// Whether `server_id` may be called under `computer`.
///
/// General-purpose servers are always allowed. A computer-surface server
/// requires the bot's computer mode to be on (`!= Off`) *and* the server id
/// to be named in the bot's `computer.mcp_servers` allowlist.
pub(crate) fn computer_surface_allowed(computer: &ComputerConfig, server_id: &str) -> bool {
    if !is_computer_surface_server(server_id) {
        return true;
    }
    !matches!(computer.mode, ComputerMode::Off)
        && computer
            .mcp_servers
            .iter()
            .any(|allowed| allowed == server_id)
}

/// The rejection reason for a tool call this gate refuses, or `None` when
/// the call may proceed (not an MCP-shaped name, a general-purpose server,
/// or an allowed computer-surface server).
///
/// The reason is a single line naming the server and the cause, so the
/// model gets an honest rejection instead of a pretend "unknown tool".
pub(crate) fn computer_surface_denial(
    computer: &ComputerConfig,
    tool_name: &str,
) -> Option<String> {
    let server_id = mcp_server_id_from_tool_name(tool_name)?;
    if computer_surface_allowed(computer, server_id) {
        return None;
    }
    let cause = if matches!(computer.mode, ComputerMode::Off) {
        "computer mode is Off"
    } else {
        "server is not in the computer.mcp_servers allowlist"
    };
    Some(format!(
        "Computer-surface MCP server '{server_id}' is not allowed for this bot: {cause} \
         (tool '{tool_name}' rejected)"
    ))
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
    fn computer_surface_prefix_classification() {
        assert!(is_computer_surface_server("browser-x"));
        assert!(is_computer_surface_server("computer-y"));
        assert!(is_computer_surface_server(
            "browser-550e8400-e29b-41d4-a716-446655440000"
        ));
        assert!(!is_computer_surface_server("github"));
        assert!(!is_computer_surface_server("files"));
        // The prefix must be at the start and include the hyphen.
        assert!(!is_computer_surface_server("my-browser-1"));
        assert!(!is_computer_surface_server("browserx"));
        assert!(!is_computer_surface_server("browser"));
        assert!(!is_computer_surface_server(""));
    }

    #[test]
    fn tool_name_server_id_extraction_including_hyphenated_ids() {
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-123__navigate"),
            Some("browser-123")
        );
        assert_eq!(
            mcp_server_id_from_tool_name(
                "mcp__browser-550e8400-e29b-41d4-a716-446655440000__browser_navigate"
            ),
            Some("browser-550e8400-e29b-41d4-a716-446655440000")
        );
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__mock-tools__crash_now"),
            Some("mock-tools")
        );
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__alpha__echo"),
            Some("alpha")
        );
        // The tool remainder is verbatim: a `__` inside the tool name does
        // not move the server segment.
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-1__tool__with__doubles"),
            Some("browser-1")
        );
        // Not MCP-shaped names yield no server.
        assert_eq!(mcp_server_id_from_tool_name("fs_read"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp__noseparator"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp____tool"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp__browser-1__"), None);
        assert_eq!(mcp_server_id_from_tool_name(""), None);
    }

    #[test]
    fn off_mode_rejects_computer_surface_even_when_allowlisted() {
        let cfg = computer(ComputerMode::Off, &["browser-x"]);
        assert!(!computer_surface_allowed(&cfg, "browser-x"));
        let denial =
            computer_surface_denial(&cfg, "mcp__browser-x__navigate").expect("must deny");
        assert!(denial.contains("browser-x"), "denial names server: {denial}");
        assert!(denial.contains("Off"), "denial names cause: {denial}");
        assert!(!denial.contains('\n'), "denial is one line: {denial}");
    }

    #[test]
    fn browser_mode_allows_allowlisted_computer_surface_server() {
        let cfg = computer(ComputerMode::Browser, &["browser-x"]);
        assert!(computer_surface_allowed(&cfg, "browser-x"));
        assert!(computer_surface_denial(&cfg, "mcp__browser-x__navigate").is_none());
    }

    #[test]
    fn browser_mode_rejects_computer_surface_server_not_in_allowlist() {
        let cfg = computer(ComputerMode::Browser, &["browser-other"]);
        assert!(!computer_surface_allowed(&cfg, "browser-x"));
        let denial =
            computer_surface_denial(&cfg, "mcp__browser-x__navigate").expect("must deny");
        assert!(denial.contains("browser-x"), "denial names server: {denial}");
        assert!(
            denial.contains("allowlist"),
            "denial names cause: {denial}"
        );
        assert!(!denial.contains('\n'), "denial is one line: {denial}");

        // An empty allowlist under an on mode also rejects.
        let empty = computer(ComputerMode::Computer, &[]);
        assert!(!computer_surface_allowed(&empty, "computer-y"));
        assert!(computer_surface_denial(&empty, "mcp__computer-y__click").is_some());
    }

    #[test]
    fn on_modes_allow_allowlisted_computer_surface_servers() {
        for mode in [ComputerMode::Browser, ComputerMode::Computer, ComputerMode::Vm] {
            let cfg = computer(mode, &["computer-y"]);
            assert!(
                computer_surface_allowed(&cfg, "computer-y"),
                "mode {mode:?} must allow allowlisted server"
            );
            assert!(computer_surface_denial(&cfg, "mcp__computer-y__click").is_none());
        }
    }

    #[test]
    fn general_purpose_servers_are_allowed_in_every_mode() {
        let modes = [
            ComputerMode::Off,
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ];
        let allowlists: &[&[&str]] = &[&[], &["github"]];
        for mode in modes {
            for allowlist in allowlists {
                let cfg = computer(mode, allowlist);
                assert!(
                    computer_surface_allowed(&cfg, "github"),
                    "mode {mode:?} must not gate general servers"
                );
                assert!(computer_surface_denial(&cfg, "mcp__github__create_issue").is_none());
                assert!(computer_surface_allowed(&cfg, "files"));
            }
        }
    }

    #[test]
    fn non_mcp_tool_names_are_not_gated() {
        let cfg = computer(ComputerMode::Off, &[]);
        assert!(computer_surface_denial(&cfg, "some_unknown_tool").is_none());
        assert!(computer_surface_denial(&cfg, "mcp__browser-x").is_none());
    }
}
