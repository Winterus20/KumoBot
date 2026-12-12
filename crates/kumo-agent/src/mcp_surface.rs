//! Dispatch-side gate for computer-surface MCP servers on the native bot path.
//!
//! A computer-surface server is an MCP server whose id starts with
//! `browser-` or `computer-` (the Wave 2 registration pattern: browser
//! clones are born with the `browser-` prefix and a short bot-derived
//! suffix). Every other MCP server is general-purpose and is never affected
//! by this gate, so existing general MCP usage keeps working unchanged.
//!
//! Tool names reaching the external provider are the manager's exposed
//! namespaced names, `mcp__<server_id>__<tool_name>`
//! (`kumo_proto::format_mcp_tool_name`): both segments are sanitized to
//! `[A-Za-z0-9_-]` with `__` collapsed, so a well-formed name carries
//! exactly one `__` after the `mcp__` prefix and the server segment can be
//! attributed without guessing. Hyphens and single underscores survive
//! verbatim (`browser-ccddeeff`, `mock-tools`, `browser_navigate`).
//!
//! Parsing is fail-closed (m1): more than one separator, a separator fused
//! with a boundary underscore, or a missing segment yields no server. Such a
//! name cannot be attributed, so it is never split at the first (or last)
//! `__` — an id like `browser-a__evil` must not be read as server `browser-a`.
//! Names the format stage can no longer produce are treated as hostile input:
//! if the leading segment *claims* a surface prefix, the call is rejected
//! ([`crate::mcp_surface::computer_surface_denial`] via
//! [`kumo_proto::mcp_surface_claim_from_tool_name`]) instead of reaching the
//! provider un-gated.
//!
//! The gate is single-sourced from `kumo-proto`: this module defines only the
//! rejection message, while the id predicate, the mode rule, the allow rule,
//! the formatter and the parser live in the proto crate and are shared with
//! `kumo-mcp` and `kumo-external`.
//!
//! The module serves both sides of the gate: `tool_exec` rejects a call
//! before it reaches the external provider, and
//! `support::collect_tools_for_bot` hides a disallowed server from the
//! advertised tool list with the same helpers, so the model is never shown
//! a tool it could not call.

pub(crate) use kumo_proto::{
    computer_surface_allowed, mcp_server_id_from_tool_name, MCP_TOOL_PREFIX,
};
use kumo_proto::{computer_surface_is_on, mcp_surface_claim_from_tool_name, ComputerConfig};

/// The rejection reason for a tool call this gate refuses, or `None` when
/// the call may proceed (not an MCP-shaped name, a general-purpose server,
/// or an allowed computer-surface server).
///
/// The reason is a single line naming the server and the cause, so the
/// model gets an honest rejection instead of a pretend "unknown tool".
///
/// Fail-closed (m1): a **surface-shaped** name the strict parser refuses
/// (`mcp__browser-a__evil__navigate`, `mcp__browser-`, a fused boundary
/// underscore) is rejected here rather than passed down to the provider,
/// because an unattributable name could otherwise bypass the allowlist.
pub(crate) fn computer_surface_denial(
    computer: &ComputerConfig,
    tool_name: &str,
) -> Option<String> {
    if let Some(server_id) = mcp_server_id_from_tool_name(tool_name) {
        if computer_surface_allowed(computer, server_id) {
            return None;
        }
        let cause = if computer_surface_is_on(computer.mode) {
            "server is not in the computer.mcp_servers allowlist"
        } else {
            "computer mode is Off"
        };
        return Some(format!(
            "Computer-surface MCP server '{server_id}' is not allowed for this bot: {cause} \
             (tool '{tool_name}' rejected)"
        ));
    }
    let claim = mcp_surface_claim_from_tool_name(tool_name)?;
    Some(format!(
        "Computer-surface MCP tool name '{tool_name}' is malformed or ambiguous \
         (claimed server '{claim}'): rejected instead of dispatching un-gated"
    ))
}

#[cfg(test)]
mod tests {
    use kumo_proto::{format_mcp_tool_name, is_computer_surface_server, ComputerMode};

    use super::*;

    fn computer(mode: ComputerMode, allowlist: &[&str]) -> ComputerConfig {
        ComputerConfig {
            mode,
            mcp_servers: allowlist.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    /// Exactly what `support::collect_tools_for_bot` decides before inserting
    /// an MCP tool into the advertised registry: parse the server segment,
    /// then apply the allow rule. Unparseable names fall through (they are
    /// never produced by `format_mcp_tool_name`, see the manager invariant
    /// test), so the advertise and dispatch sides agree on every name the
    /// provider can actually list.
    fn advertised(computer: &ComputerConfig, tool_name: &str) -> bool {
        match mcp_server_id_from_tool_name(tool_name) {
            Some(server_id) => computer_surface_allowed(computer, server_id),
            None => true,
        }
    }

    fn callable(computer: &ComputerConfig, tool_name: &str) -> bool {
        computer_surface_denial(computer, tool_name).is_none()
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
        // The tool remainder is verbatim only when it carries no separator;
        // a second `__` is ambiguous (id or tool?), so the parse fails closed
        // instead of guessing a server segment (m1).
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-1__tool__with__doubles"),
            None,
            "ambiguous double separator must not be split"
        );
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-a__evil__navigate"),
            None,
            "an id containing '__' (browser-a__evil) must not resolve as browser-a"
        );
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-a__evil"),
            Some("browser-a"),
            "one separator is unambiguous by construction"
        );
        // A `_` fused with the separator is ambiguous in the same way.
        assert_eq!(
            mcp_server_id_from_tool_name("mcp__browser-1___tool"),
            None,
            "fused boundary underscore must not be split"
        );
        // Not MCP-shaped names yield no server.
        assert_eq!(mcp_server_id_from_tool_name("fs_read"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp__noseparator"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp____tool"), None);
        assert_eq!(mcp_server_id_from_tool_name("mcp__browser-1__"), None);
        assert_eq!(mcp_server_id_from_tool_name(""), None);
        assert_eq!(mcp_server_id_from_tool_name("browser-a__evil"), None);
    }

    #[test]
    fn short_clone_ids_gate_by_exact_allowlist_entry() {
        let cfg = computer(ComputerMode::Browser, &["browser-ccddeeff"]);
        let tool = "mcp__browser-ccddeeff__browser_take_screenshot";
        assert!(computer_surface_allowed(&cfg, "browser-ccddeeff"));
        assert!(computer_surface_denial(&cfg, tool).is_none());

        // A second clone (different short suffix) never inherits the entry.
        assert!(!computer_surface_allowed(&cfg, "browser-11112222"));
        let denial = computer_surface_denial(&cfg, "mcp__browser-11112222__browser_navigate")
            .expect("other clone must be denied");
        assert!(denial.contains("browser-11112222"), "{denial}");
        assert!(denial.contains("allowlist"), "{denial}");

        // Off denies the allowlisted clone even with the short id.
        let off = computer(ComputerMode::Off, &["browser-ccddeeff"]);
        let denial = computer_surface_denial(&off, tool).expect("Off must deny");
        assert!(denial.contains("Off"), "{denial}");
    }

    #[test]
    fn surface_on_is_positive_and_exhaustive() {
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
    fn off_mode_rejects_computer_surface_even_when_allowlisted() {
        let cfg = computer(ComputerMode::Off, &["browser-x"]);
        assert!(!computer_surface_allowed(&cfg, "browser-x"));
        let denial = computer_surface_denial(&cfg, "mcp__browser-x__navigate").expect("must deny");
        assert!(
            denial.contains("browser-x"),
            "denial names server: {denial}"
        );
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
        let denial = computer_surface_denial(&cfg, "mcp__browser-x__navigate").expect("must deny");
        assert!(
            denial.contains("browser-x"),
            "denial names server: {denial}"
        );
        assert!(denial.contains("allowlist"), "denial names cause: {denial}");
        assert!(!denial.contains('\n'), "denial is one line: {denial}");

        // An empty allowlist under an on mode also rejects.
        let empty = computer(ComputerMode::Computer, &[]);
        assert!(!computer_surface_allowed(&empty, "computer-y"));
        assert!(computer_surface_denial(&empty, "mcp__computer-y__click").is_some());
    }

    #[test]
    fn on_modes_allow_allowlisted_computer_surface_servers() {
        for mode in [
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ] {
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
        assert!(computer_surface_denial(&cfg, "fs_read").is_none());
        // A general server's tool whose raw name starts with a surface-ish
        // word is still attributed to its own (general) server.
        let general = format_mcp_tool_name("alpha", "browser-x");
        assert_eq!(
            mcp_server_id_from_tool_name(&general),
            Some("alpha"),
            "{general}"
        );
        assert!(computer_surface_denial(&cfg, &general).is_none());
    }

    #[test]
    fn unparseable_surface_names_are_denied_before_dispatch() {
        // m1: hostile/invented names that look like a surface server but
        // cannot be attributed are refused at dispatch instead of flowing
        // to the provider un-gated.
        let off = computer(ComputerMode::Off, &["browser-x"]);
        for hostile in [
            "mcp__browser-a__evil__navigate",
            "mcp__browser-a__evil__navigate__again",
            "mcp__computer-y__a__b",
            "mcp__browser-x___fused",
            "mcp__browser-x",
            "mcp__browser-",
        ] {
            let denial = computer_surface_denial(&off, hostile)
                .unwrap_or_else(|| panic!("{hostile} must be rejected"));
            assert!(
                denial.contains("malformed or ambiguous"),
                "honest rejection for {hostile}: {denial}"
            );
            assert!(!denial.contains('\n'), "one line: {denial}");
            assert!(
                !denial.contains("allowlist"),
                "not an allowlist verdict: {denial}"
            );
        }

        // Under an on mode with the allowlist the same names stay refused:
        // they are unattributable, so no allowlist entry can certify them.
        let browser = computer(ComputerMode::Browser, &["browser-a", "computer-y"]);
        assert!(computer_surface_denial(&browser, "mcp__browser-a__evil__navigate").is_some());

        // Non-surface ambiguity is not this gate's business: the name falls
        // through and the provider reports "unknown tool" honestly.
        assert!(computer_surface_denial(&off, "mcp__alpha__tool__extra").is_none());
        assert!(computer_surface_denial(&off, "mcp__browserx__t__e").is_none());
        assert!(computer_surface_denial(&off, "mcp____x").is_none());
    }

    #[test]
    fn sanitized_surface_tool_names_are_visible_and_callable_together() {
        // The m1 fail-open case: a surface server tool whose raw name
        // carries `__`. The format stage collapses it, so advertise and
        // dispatch reach the same verdict instead of one splitting the
        // name and the other refusing it.
        let raw_tools = [
            "browser_navigate",
            "foo__bar",
            "__leading",
            "trailing__",
            "ünïcode__tool",
        ];

        let off = computer(ComputerMode::Off, &["browser-x"]);
        let allowed = computer(ComputerMode::Browser, &["browser-x"]);
        let not_listed = computer(ComputerMode::Browser, &["browser-other"]);

        for tool in raw_tools {
            let fqn = format_mcp_tool_name("browser-x", tool);
            assert_eq!(
                mcp_server_id_from_tool_name(&fqn),
                Some("browser-x"),
                "{fqn} must attribute to the surface server"
            );

            // Off: neither advertised nor callable.
            assert!(!advertised(&off, &fqn), "Off must hide {fqn}");
            assert!(!callable(&off, &fqn), "Off must deny {fqn}");

            // Browser + allowlisted id: advertised and callable.
            assert!(advertised(&allowed, &fqn), "allowlisted must show {fqn}");
            assert!(callable(&allowed, &fqn), "allowlisted must call {fqn}");

            // Browser + another id allowlisted: hidden and denied.
            assert!(!advertised(&not_listed, &fqn), "unlisted must hide {fqn}");
            assert!(!callable(&not_listed, &fqn), "unlisted must deny {fqn}");

            // General servers in the same shape stay untouched in every mode.
            let general = format_mcp_tool_name("alpha", tool);
            assert_eq!(mcp_server_id_from_tool_name(&general), Some("alpha"));
            assert!(
                advertised(&off, &general),
                "general stays visible: {general}"
            );
            assert!(
                callable(&off, &general),
                "general stays callable: {general}"
            );
        }
    }
}
