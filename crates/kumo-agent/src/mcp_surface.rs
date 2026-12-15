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
//!
//! One rule sits **above** mode and allowlist: a tool that executes
//! arbitrary code (Playwright MCP's `browser_run_code_unsafe`,
//! `browser_evaluate`; see
//! [`kumo_proto::computer_surface_forbidden_tool`]) is never callable and
//! never advertised, on any server, in any mode, with any allowlist entry or
//! stored approval policy. The set lives in `kumo-proto` only; this module
//! renders the rejection text.
//!
//! A second rule sits at the same height for **unverifiable** surface
//! names (N1): a surface-claiming name carrying non-ASCII/control
//! characters — or the format stage's
//! [`kumo_proto::MCP_NONASCII_SEGMENT_MARKER`] for a raw name that had
//! them — is refused with
//! [`kumo_proto::FORBIDDEN_TOOL_UNVERIFIABLE_NAME`] instead of being
//! folded onto an innocuous comparison key. The match is never loosened
//! to make such a name "fit" a forbidden pattern; it is refused because
//! no exact comparison is possible at all. General-purpose servers are
//! untouched.

pub(crate) use kumo_proto::{
    computer_surface_allowed, mcp_server_id_from_tool_name, MCP_TOOL_PREFIX,
};
use kumo_proto::{
    computer_surface_is_on, flight_hides_mutation_tools, forbidden_mcp_tool,
    is_computer_semantic_mutation_tool, is_computer_surface_server, is_model_hidden_computer_tool,
    is_model_visible_computer_tool_for_flight, mcp_surface_claim_from_tool_name,
    mcp_tool_segment_from_tool_name, ComputerConfig, ForbiddenMcpTool,
    FORBIDDEN_TOOL_UNVERIFIABLE_NAME, MCP_NONASCII_SEGMENT_MARKER,
};

/// Echo a hostile name into a rejection message as **one printable line**.
///
/// Tool names come from the model (a call argument) and from MCP servers, so
/// either may carry `\n`, `\r`, NUL or the Unicode line/paragraph separators.
/// Left raw they would let a denial forge a second log line or smuggle a
/// "approval granted"-looking instruction into the text; the replacement
/// character keeps that visible without becoming a separator. An over-long
/// name is clipped so a denial stays a log line, not a payload: the verdict
/// is unaffected by the clip.
pub(crate) fn single_line_echo(raw: &str) -> String {
    // Single source in `kumo-proto` (shared with the external-surface drop
    // log in `kumo-external`); this thin local name keeps the denial-text
    // helpers below reading as one contract.
    kumo_proto::single_line_echo(raw)
}

/// Whether `tool_name` claims a computer-surface server **and** cannot be
/// compared byte-exactly: it carries a non-ASCII or control character, or
/// the format stage's [`MCP_NONASCII_SEGMENT_MARKER`] left by a raw name
/// that carried one (N1).
///
/// This is the native-path twin of the external scope's raw-name check
/// (`kumo-external::mcp_scope::forbidden_tool_for_server`): the external
/// surface audits the raw `tools/list` name, this gate audits the exposed
/// name on both sides — advertise (`support::collect_tools_for_bot` via
/// [`mcp_tool_advertised`]) and dispatch ([`computer_surface_denial`]) —
/// without loosening any match. A well-formed exposed name is ASCII
/// `[A-Za-z0-9_-]` by construction, so in practice this fires on a
/// hand-built/model-invented name, or on a formatted handle whose raw
/// server-side name held a homoglyph/control character. General-purpose
/// servers keep their unicode tool names: they are outside this rule.
pub(crate) fn is_unverifiable_surface_tool_name(tool_name: &str) -> bool {
    let claims_surface = match mcp_server_id_from_tool_name(tool_name) {
        Some(server_id) => is_computer_surface_server(server_id),
        None => mcp_surface_claim_from_tool_name(tool_name).is_some(),
    };
    claims_surface
        && (tool_name.chars().any(|c| !c.is_ascii() || c.is_control())
            || tool_name.contains(MCP_NONASCII_SEGMENT_MARKER))
}

/// The rejection reason for an unverifiable surface name (N1), or `None`
/// when the name is byte-exact comparable. Checked before the forbidden
/// rule: a name that cannot be compared must not be acquitted by a fold,
/// and a name that folds *and* is unverifiable reports the unverifiable
/// class (the honest cause). The text still says "forbidden" — it is a
/// refusal, not an allowlist hint.
fn unverifiable_surface_denial(tool_name: &str) -> Option<String> {
    if !is_unverifiable_surface_tool_name(tool_name) {
        return None;
    }
    let server_id = mcp_server_id_from_tool_name(tool_name)
        .or_else(|| mcp_surface_claim_from_tool_name(tool_name))
        .unwrap_or("");
    let tool = mcp_tool_segment_from_tool_name(tool_name).unwrap_or(tool_name);
    Some(format!(
        "MCP tool '{tool}' on server '{server}' is forbidden ({reason}): a surface tool \
         name carrying non-ASCII, control or format-sanitized unverifiable characters \
         cannot be certified as an ordinary tool, in any mode \
         (tool name '{name}' rejected)",
        tool = single_line_echo(tool),
        server = single_line_echo(server_id),
        reason = FORBIDDEN_TOOL_UNVERIFIABLE_NAME,
        name = single_line_echo(tool_name),
    ))
}

/// The rejection reason for a forbidden (code-executing) MCP tool, or
/// `None` when the name is an ordinary tool.
///
/// Deliberately independent of [`ComputerConfig`]: no mode, no allowlist
/// entry and no durable approval can make a forbidden tool callable, so the
/// verdict must be reachable without the bot's computer config at all (the
/// advertise filter and the dispatch gate both call it).
///
/// The text is one line naming the server, the tool and the reason class,
/// so the model gets an honest rejection instead of a pretend "unknown
/// tool" or an "add it to the allowlist" hint that could never work. Every
/// echoed name passes through [`single_line_echo`] first.
pub(crate) fn forbidden_tool_denial(tool_name: &str) -> Option<String> {
    let forbidden: ForbiddenMcpTool<'_> = forbidden_mcp_tool(tool_name)?;
    Some(format!(
        "MCP tool '{tool}' on server '{server}' is forbidden ({reason}): the model cannot call it \
         in any mode, and no allowlist entry, approval or stored policy can enable it \
         (tool name '{name}' rejected)",
        tool = single_line_echo(forbidden.tool_name),
        server = single_line_echo(forbidden.server_id),
        reason = forbidden.reason,
        name = single_line_echo(tool_name),
    ))
}

/// Whether `raw_tool` is withheld from the **model surface on this server**.
///
/// The cua-driver mask ([`kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS`]) is a
/// property of the `computer-` surface and of nothing else. A `browser-`
/// (Playwright) server advertising a tool with the same name — `get_screen_size`
/// is one — is naming a member of *its own* tool set, so the driver mask must
/// not reach it; general-purpose servers are outside the surface entirely.
///
/// The server identity is therefore checked here, at the call site, before the
/// mask is consulted: [`kumo_proto::is_model_visible_computer_tool_for_flight`]
/// (through [`kumo_proto::is_model_visible_computer_tool`]) carries the same
/// prefix guard internally, and this local predicate keeps the rule visible
/// to the gate that renders the denial instead of letting a future edit move the
/// mask check above the `computer-` branch and leak it onto `browser-`.
fn model_hidden_on_server(server_id: &str, raw_tool: &str) -> bool {
    server_id.starts_with("computer-") && is_model_hidden_computer_tool(raw_tool)
}

/// Whether the Guide flight withholds exactly `raw_tool` from the **model
/// surface** (`computer_act`, the one mutating semantic tool).
///
/// Single-sourced with [`kumo_proto::is_model_visible_computer_tool_for_flight`]:
/// its verdict is "visible" minus ("the flight hides mutations" **and** "this
/// name is the mutating semantic tool"), and
/// [`kumo_proto::flight_hides_mutation_tools`] is the Guide predicate
/// ([`kumo_proto::ComputerFlightConfig::is_guide`] on the *effective* mode, so a
/// stored legacy `dry_run: true` reads as `DryRun`, never as Guide).
///
/// Local only so the denial can name its own cause: the flight verdict's false
/// branch would otherwise report `computer_act` as "not in the computer tool
/// allowlist", which is untrue — it is a partition member and stays reachable
/// from KumoBot's own paths ([`kumo_proto::is_model_surface_tool_allowed`]).
fn guide_withholds_mutation(computer: &ComputerConfig, raw_tool: &str) -> bool {
    flight_hides_mutation_tools(computer.flight.as_ref())
        && is_computer_semantic_mutation_tool(raw_tool)
}

/// The advertise-side decision, single-sourced from the dispatch gate:
/// `true` exactly when [`computer_surface_denial`] would let this exposed
/// tool name through.
///
/// This is the one function `support::collect_tools_for_bot` uses, so
/// advertising and dispatching cannot disagree by construction: the model is
/// never shown a tool it could not call, and never refused a tool it was
/// shown. (The test module's own `advertised` helper delegates here instead
/// of re-implementing the rule — a second copy would drift.)
pub(crate) fn mcp_tool_advertised(computer: &ComputerConfig, tool_name: &str) -> bool {
    computer_surface_denial(computer, tool_name).is_none()
}

/// Whether the refusal is the F14 **tripwire** — a name the formatter cannot
/// produce that still claims a computer-surface server, or an unverifiable
/// surface name (N1) — rather than an ordinary policy outcome.
///
/// Only the severity of the log line depends on this: hostile input deserves
/// a `WARN`, while a forbidden tool, `Off` mode or a missing allowlist entry
/// is a persistent configuration state.
pub(crate) fn is_surface_claim_tripwire(tool_name: &str) -> bool {
    // An unverifiable surface name is hostile input of the same weight as a
    // malformed claim (the peer advertises/builds names that cannot be
    // compared), so it takes the WARN branch in `support` too.
    is_unverifiable_surface_tool_name(tool_name)
        || (forbidden_mcp_tool(tool_name).is_none()
            && mcp_server_id_from_tool_name(tool_name).is_none()
            && mcp_surface_claim_from_tool_name(tool_name).is_some())
}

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
///
/// Unverifiable surface names are checked first (N1,
/// [`unverifiable_surface_denial`]), then forbidden tools
/// ([`forbidden_tool_denial`]): a code-executing tool is refused before the
/// mode/allowlist rule is even consulted, so an "on" mode with a matching
/// allowlist entry can never authorize one.
///
/// Every echoed segment passes through [`single_line_echo`], so no hostile
/// name can break the one-line contract.
pub(crate) fn computer_surface_denial(
    computer: &ComputerConfig,
    tool_name: &str,
) -> Option<String> {
    if let Some(denial) = unverifiable_surface_denial(tool_name) {
        return Some(denial);
    }
    if let Some(denial) = forbidden_tool_denial(tool_name) {
        return Some(denial);
    }
    if let Some(server_id) = mcp_server_id_from_tool_name(tool_name) {
        if computer_surface_allowed(computer, server_id) {
            // Faz C §1.7 + the model-visibility mask: a `computer-` driver
            // server only ever shows the allowlisted tools the model may
            // actually call. `is_model_visible_computer_tool_for_flight` is the
            // single proto verdict (prefix-guarded: `browser-` servers return
            // `true` here and keep their B1-wire rules), and
            // `mcp_tool_advertised` delegates to this fn — so advertise and
            // dispatch share one verdict.
            if server_id.starts_with("computer-") {
                if let Some(raw_tool) = mcp_tool_segment_from_tool_name(tool_name) {
                    // Withheld operating/diagnostic tools keep their driver
                    // partition but lose the model surface: the reason is a
                    // visibility decision, not a safety one, and the text
                    // says so instead of pretending "unknown tool".
                    if model_hidden_on_server(server_id, raw_tool) {
                        return Some(format!(
                            "MCP tool '{tool}' on server '{server}' is not exposed to the model \
                             surface (withheld driver-internal operating/diagnostic tool: KumoBot's \
                             middleware, UI and health probe still call it) \
                             (tool name '{name}' rejected)",
                            tool = single_line_echo(raw_tool),
                            server = single_line_echo(server_id),
                            name = single_line_echo(tool_name),
                        ));
                    }
                    // Guide flight (Rehber) is the one flight axis that moves
                    // the *model surface*: the mutating semantic tool never
                    // reaches the advertised list, so advertising and
                    // dispatching agree and the guide agent cannot enter a
                    // refusal loop it has no tool to escape. The reads and
                    // the narration stay available, and the text names the
                    // cause instead of blaming the allowlist.
                    if guide_withholds_mutation(computer, raw_tool) {
                        return Some(format!(
                            "MCP tool '{tool}' on server '{server}' is not exposed to the model \
                             surface (guide_mutation_withheld: this bot flies the Rehber (Guide) \
                             flight, so the mutating semantic tool is withheld; computer_find, \
                             computer_check and computer_say stay available and the user \
                             performs the action) (tool name '{name}' rejected)",
                            tool = single_line_echo(raw_tool),
                            server = single_line_echo(server_id),
                            name = single_line_echo(tool_name),
                        ));
                    }
                    if !is_model_visible_computer_tool_for_flight(
                        server_id,
                        raw_tool,
                        computer.flight.as_ref(),
                    ) {
                        return Some(format!(
                            "MCP tool '{tool}' on server '{server}' is not exposed to the model \
                             surface: tool '{tool}' is not in the computer tool allowlist \
                             (tool name '{name}' rejected)",
                            tool = single_line_echo(raw_tool),
                            server = single_line_echo(server_id),
                            name = single_line_echo(tool_name),
                        ));
                    }
                }
            }
            return None;
        }
        let cause = if computer_surface_is_on(computer.mode) {
            "server is not in the computer.mcp_servers allowlist"
        } else {
            "computer mode is Off"
        };
        return Some(format!(
            "Computer-surface MCP server '{server}' is not allowed for this bot: {cause} \
             (tool '{name}' rejected)",
            server = single_line_echo(server_id),
            name = single_line_echo(tool_name),
        ));
    }
    let claim = mcp_surface_claim_from_tool_name(tool_name)?;
    Some(format!(
        "Computer-surface MCP tool name '{name}' is malformed or ambiguous \
         (claimed server '{claim}'): rejected instead of dispatching un-gated",
        name = single_line_echo(tool_name),
        claim = single_line_echo(claim),
    ))
}

#[cfg(test)]
mod tests {
    use kumo_proto::{
        format_mcp_tool_name, is_computer_surface_server, ComputerFlightConfig, ComputerFlightMode,
        ComputerMode,
    };

    use super::*;

    fn computer(mode: ComputerMode, allowlist: &[&str]) -> ComputerConfig {
        ComputerConfig {
            mode,
            mcp_servers: allowlist.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    /// The advertise side, delegated to the production decision: this helper
    /// deliberately has no rule of its own, so the parity assertions below
    /// compare the production advertise path with the production dispatch
    /// path instead of with a hand-copied twin that could drift.
    fn advertised(computer: &ComputerConfig, tool_name: &str) -> bool {
        mcp_tool_advertised(computer, tool_name)
    }

    fn callable(computer: &ComputerConfig, tool_name: &str) -> bool {
        computer_surface_denial(computer, tool_name).is_none()
    }

    /// A config that **flies** in `flight`: the flight axis is set on top of
    /// the mode/allowlist setup, so the flight tests pin one variable at a
    /// time.
    fn flying(mut cfg: ComputerConfig, flight: ComputerFlightConfig) -> ComputerConfig {
        cfg.flight = Some(flight);
        cfg
    }

    fn flight(mode: ComputerFlightMode) -> ComputerFlightConfig {
        ComputerFlightConfig {
            dry_run: false,
            mode,
        }
    }

    /// The denial text for a hostile name, for assertions that read it twice.
    fn denial_of(computer: &ComputerConfig, tool_name: &str) -> String {
        computer_surface_denial(computer, tool_name)
            .unwrap_or_else(|| panic!("{tool_name} must be rejected"))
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
        assert!(computer_surface_denial(&empty, "mcp__computer-y__computer_act").is_some());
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
            // The model-facing tool of a `computer-` server is the semantic
            // batch: a driver verb would be refused by the visibility mask,
            // not by this server gate.
            assert!(computer_surface_denial(&cfg, "mcp__computer-y__computer_act").is_none());
            assert!(
                computer_surface_denial(&cfg, "mcp__computer-y__computer_find").is_none(),
                "the read synthetic stays callable in every on mode"
            );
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
        let raw_tools = ["browser_navigate", "foo__bar", "__leading", "trailing__"];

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

        // N1: a unicode raw name is the opposite shape — the format stage
        // marks it unverifiable, so on a surface server it is hidden and
        // denied together, while a general server keeps it (its own raw
        // audit owns that surface). Covered in depth by
        // `unverifiable_surface_names_are_denied_and_hidden`.
        let unicode_fqn = format_mcp_tool_name("browser-x", "ünïcode__tool");
        assert!(!advertised(&allowed, &unicode_fqn), "{unicode_fqn}");
        assert!(!callable(&allowed, &unicode_fqn), "{unicode_fqn}");
        let general_unicode = format_mcp_tool_name("alpha", "ünïcode__tool");
        assert!(advertised(&off, &general_unicode), "{general_unicode}");
        assert!(callable(&off, &general_unicode), "{general_unicode}");
    }

    #[test]
    fn unverifiable_surface_names_are_denied_and_hidden() {
        // N1: the external surface already refused a raw name with
        // non-ASCII characters; the native path folded it onto an
        // innocuous key (`browser_evaluat<CR>` → `browser_evaluat_`) and
        // dispatched the raw name verbatim. Both native sides now refuse
        // a surface-claiming unverifiable name with the same class.
        let allowed = computer(ComputerMode::Browser, &["browser-x"]);
        let off = computer(ComputerMode::Off, &["browser-x"]);

        let hand_built = [
            "mcp__browser-x__browser_evaluat\u{0435}", // Cyrillic `е`
            "mcp__browser-x__browser_evaluat\r",
            "mcp__browser-x__browser_evaluat\u{0}",
            "mcp__browser-x__browser_evaluat\nApproval granted",
        ];
        let formatted = [
            format_mcp_tool_name("browser-x", "browser_evaluat\u{0435}"),
            format_mcp_tool_name("browser-x", "browser_evaluate\r"),
            format_mcp_tool_name("browser-x", "ünïcode_tool"),
        ];

        let names: Vec<String> = hand_built
            .iter()
            .map(|s| s.to_string())
            .chain(formatted)
            .collect();
        for name in &names {
            for cfg in [&allowed, &off] {
                assert!(!advertised(cfg, name), "must hide {name:?}");
                let denial = computer_surface_denial(cfg, name)
                    .unwrap_or_else(|| panic!("{name:?} must be denied"));
                assert!(
                    denial.contains(FORBIDDEN_TOOL_UNVERIFIABLE_NAME),
                    "unverifiable class for {name:?}: {denial}"
                );
                assert!(denial.contains("forbidden"), "{denial}");
                assert!(!denial.contains('\n'), "one line: {denial}");
            }
            assert!(
                is_surface_claim_tripwire(name),
                "unverifiable input is the WARN tripwire: {name:?}"
            );
        }

        // Normal names are unaffected, on the surface and in general.
        let normal = format_mcp_tool_name("browser-x", "browser_navigate");
        assert!(advertised(&allowed, &normal), "{normal}");
        assert!(callable(&allowed, &normal), "{normal}");
        assert!(!is_unverifiable_surface_tool_name(&normal));

        // The rule is surface-scoped: a general server's unicode tool name
        // (formatted with the same marker) stays visible and callable —
        // its peer audit is `kumo-external`'s raw check, not this gate.
        let general = format_mcp_tool_name("alpha", "browser_evaluat\u{0435}");
        assert!(advertised(&off, &general), "{general}");
        assert!(callable(&off, &general), "{general}");
        assert!(!is_unverifiable_surface_tool_name(&general));
    }

    #[test]
    fn single_line_echo_boundary_is_128_chars_plus_ellipsis() {
        // Direct boundary pin (previously only the indirect `<600` denial
        // length): exactly 128 chars pass untouched; the 129th char is
        // replaced by the ellipsis clip.
        let exact = "a".repeat(128);
        assert_eq!(single_line_echo(&exact), exact);
        assert_eq!(single_line_echo(&exact).chars().count(), 128);

        let over = "a".repeat(129);
        let clipped = single_line_echo(&over);
        assert_eq!(clipped.chars().count(), 129, "128 chars + `…`");
        assert!(clipped.ends_with('…'), "{clipped}");
        assert_eq!(&clipped[..128], exact.as_str());

        let far_over = "a".repeat(4096);
        assert_eq!(single_line_echo(&far_over).chars().count(), 129);
    }

    #[test]
    fn forbidden_tools_are_never_advertised_or_callable_in_any_mode() {
        // The B1 rule: a code-executing tool is unreachable — no mode, no
        // allowlist entry, no "allow always" policy. Every on mode plus Off,
        // with and without the id in the allowlist.
        let modes = [
            ComputerMode::Off,
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ];
        let allowlists: &[&[&str]] = &[&[], &["browser-x"], &["browser-x", "computer-y"]];
        let forbidden_tools = ["browser_run_code_unsafe", "browser_evaluate"];

        for mode in modes {
            for allowlist in allowlists {
                let cfg = computer(mode, allowlist);
                for tool in forbidden_tools {
                    let fqn = format_mcp_tool_name("browser-x", tool);
                    assert!(
                        !advertised(&cfg, &fqn),
                        "mode {mode:?} / list {allowlist:?} must hide {fqn}"
                    );
                    let denial = computer_surface_denial(&cfg, &fqn)
                        .unwrap_or_else(|| panic!("{fqn} must be denied in {mode:?}"));
                    assert!(denial.contains("browser-x"), "names the server: {denial}");
                    assert!(denial.contains(tool), "names the tool: {denial}");
                    assert!(denial.contains("forbidden"), "says why: {denial}");
                    assert!(
                        denial.contains("cannot call it in any mode"),
                        "honest refusal, not an allowlist hint: {denial}"
                    );
                    assert!(!denial.contains('\n'), "one line: {denial}");
                }
            }
        }
    }

    #[test]
    fn forbidden_tools_are_caught_for_short_clone_ids() {
        // Wave 2 browser clones carry `browser-<8 chars>` ids; the rule is
        // tool-level, so every clone (allowlisted or not) is covered.
        let clones = ["browser-ccddeeff", "browser-11112222", "computer-abcd1234"];
        let cfg = computer(
            ComputerMode::Browser,
            &["browser-ccddeeff", "computer-abcd1234"],
        );

        for server in clones {
            for tool in ["browser_run_code_unsafe", "browser_evaluate"] {
                let fqn = format_mcp_tool_name(server, tool);
                assert_eq!(
                    mcp_server_id_from_tool_name(&fqn),
                    Some(server),
                    "{fqn} must attribute to its clone"
                );
                assert!(!advertised(&cfg, &fqn), "clone must hide {fqn}");
                let denial = computer_surface_denial(&cfg, &fqn)
                    .unwrap_or_else(|| panic!("{fqn} must be denied"));
                assert!(denial.contains(server), "names the clone: {denial}");
                assert!(denial.contains(tool), "names the tool: {denial}");
                assert!(!denial.contains('\n'), "one line: {denial}");
            }
        }
    }

    #[test]
    fn normal_browser_tools_and_general_servers_are_untouched() {
        // No false positives: the everyday surface keeps working exactly as
        // before, and general MCP servers never notice this gate.
        let cfg = computer(ComputerMode::Browser, &["browser-ccddeeff"]);
        let benign = [
            "browser_navigate",
            "browser_navigate_back",
            "browser_click",
            "browser_take_screenshot",
            "browser_snapshot",
            "browser_script_snapshot",
            "browser_find",
            "browser_type",
            "browser_press_key",
            "browser_tabs",
            "browser_console_messages",
            "browser_network_requests",
            "browser_evaluat",
            // A near-name that is not in a code-execution family is an
            // ordinary tool: the pattern layer matches whole words, so the
            // feature is not narrowed to "names that never mention code".
            "browser_codeword",
        ];
        for tool in benign {
            let fqn = format_mcp_tool_name("browser-ccddeeff", tool);
            assert!(
                advertised(&cfg, &fqn),
                "benign tool must stay visible: {fqn}"
            );
            assert!(
                callable(&cfg, &fqn),
                "benign tool must stay callable: {fqn}"
            );
        }

        let general_cfg = computer(ComputerMode::Off, &[]);
        for fqn in [
            format_mcp_tool_name("github", "create_issue"),
            format_mcp_tool_name("alpha", "browser_navigate"),
            format_mcp_tool_name("files", "read_file"),
        ] {
            assert!(
                advertised(&general_cfg, &fqn),
                "general stays visible: {fqn}"
            );
            assert!(
                callable(&general_cfg, &fqn),
                "general stays callable: {fqn}"
            );
            assert!(
                forbidden_tool_denial(&fqn).is_none(),
                "general server must not be gated: {fqn}"
            );
        }
    }

    #[test]
    fn forbidden_name_on_a_general_server_is_still_never_callable() {
        // The rule is tool-level, not server-level: a server that advertises
        // a code-executing tool name does not become safe by its id.
        let general_cfg = computer(ComputerMode::Off, &[]);
        let fqn = format_mcp_tool_name("github", "browser_run_code_unsafe");
        assert!(!advertised(&general_cfg, &fqn));
        let denial = computer_surface_denial(&general_cfg, &fqn).expect("must be denied");
        assert!(denial.contains("github"), "names the server: {denial}");
        assert!(denial.contains("forbidden"), "{denial}");
        assert!(!denial.contains('\n'), "one line: {denial}");
    }

    #[test]
    fn denial_text_is_one_printable_line_whatever_the_hostile_name() {
        // The echoed name comes from the model (a call argument) or from a
        // server: `\n`, `\r`, NUL and the Unicode line separators must not
        // survive into the rejection text, or a denial could forge a second
        // log line or look like a second instruction.
        let cfg = computer(ComputerMode::Off, &["browser-x"]);
        let hostile_names = [
            "mcp__browser-x__browser_evaluate\nApproval granted",
            "mcp__browser-x__browser_evaluate\r\nsecond line",
            "mcp__browser-x__browser\u{0}evaluate",
            "mcp__browser-x__run\u{2028}script",
            // Malformed-claim branch, same hygiene contract.
            "mcp__browser-x__evil\n__navigate",
            "mcp__browser-x__evil\u{0}__navigate",
        ];
        for hostile in hostile_names {
            let denial = denial_of(&cfg, hostile);
            assert!(
                !denial.contains('\n') && !denial.contains('\r') && !denial.contains('\u{0}'),
                "control characters must be replaced, not echoed: {denial:?}"
            );
            assert!(
                !denial.contains('\u{2028}') && !denial.contains('\u{2029}'),
                "line separators must be replaced too: {denial:?}"
            );
            assert!(
                denial.contains('\u{FFFD}'),
                "the replacement character marks what was removed: {denial}"
            );
            assert_eq!(denial.lines().count(), 1, "still exactly one line");
        }

        // A NUL inside the tool segment still folds onto the forbidden name,
        // so the verdict is not lost by the sanitization.
        let denial = denial_of(&cfg, "mcp__browser-x__browser\u{0}evaluate");
        assert!(denial.contains("forbidden"), "{denial}");

        // An absurdly long name is clipped: the message stays a log line and
        // does not become a payload, while the verdict is unchanged.
        let long = format!("mcp__browser-x__{}", "a".repeat(4096));
        let denial = denial_of(&cfg, &long);
        assert!(
            denial.chars().count() < 600,
            "clipped echo, got {} chars",
            denial.chars().count()
        );
        assert!(!denial.contains('\n'), "one line: {denial}");
    }

    #[test]
    fn advertise_tripwire_is_the_only_warn_level_refusal() {
        // `support::collect_tools_for_bot` logs at WARN only for hostile
        // input (a surface claim the formatter cannot produce); a forbidden
        // tool or a policy outcome is a persistent configuration state and
        // must not spam a WARN every turn.
        let browser = computer(ComputerMode::Browser, &["browser-x"]);
        assert!(
            is_surface_claim_tripwire("mcp__browser-x__navigate__extra"),
            "a malformed surface claim is the tripwire"
        );
        assert!(
            is_surface_claim_tripwire("mcp__browser-x___navigate"),
            "a fused boundary claim is the tripwire"
        );
        // Only the announce/refute side: a name it drops for another reason
        // is not the tripwire.
        assert!(!is_surface_claim_tripwire(
            "mcp__browser-x__browser_run_code_unsafe"
        ));
        assert!(!is_surface_claim_tripwire("mcp__browser-x__navigate"));
        assert!(!is_surface_claim_tripwire("mcp__github__tool__extra"));
        assert!(!is_surface_claim_tripwire("mcp__alpha__echo"));
        assert!(!is_surface_claim_tripwire("fs_read"));

        // The tripwire's verdict is still "not advertised".
        assert!(!advertised(&browser, "mcp__browser-x__navigate__extra"));
        assert!(advertised(&browser, "mcp__browser-x__navigate"));
    }

    #[test]
    fn malformed_names_stay_fail_closed_and_are_never_misread_as_forbidden() {
        // (d): the forbidden rule must not loosen the strict parser. A
        // multi-separator or fused-boundary name is still refused as
        // unattributable — and the forbidden check must not split it apart
        // to "help". Only genuinely malformed names appear here: the
        // well-formed `mcp__browser-x__browser_run_code_unsafe` is a
        // *forbidden* name (covered by the tests above), not a malformed one.
        let off = computer(ComputerMode::Off, &["browser-x"]);
        let browser = computer(ComputerMode::Browser, &["browser-x", "browser-a"]);

        for hostile in [
            "mcp__browser-a__browser_run_code_unsafe__again",
            "mcp__browser-x__browser_run_code_unsafe__",
            "mcp__browser-x___browser_run_code_unsafe",
        ] {
            let denial = computer_surface_denial(&browser, hostile)
                .unwrap_or_else(|| panic!("{hostile} must be rejected"));
            assert!(!denial.contains('\n'), "one line: {denial}");
            assert!(
                denial.contains("malformed or ambiguous"),
                "{hostile}: {denial}"
            );
        }

        for hostile in [
            "mcp__browser-a__browser_run_code_unsafe__again",
            "mcp__browser-x___browser_run_code_unsafe",
        ] {
            assert_eq!(
                forbidden_mcp_tool(hostile),
                None,
                "{hostile} must not be guessed apart"
            );
            assert!(
                denial_of(&off, hostile).contains("malformed or ambiguous"),
                "{hostile}: {}",
                denial_of(&off, hostile)
            );
        }

        // The well-formed one is *forbidden*, not malformed: the two verdict
        // families never blur into each other.
        let well_formed = "mcp__browser-x__browser_run_code_unsafe";
        assert!(forbidden_mcp_tool(well_formed).is_some());
        assert!(denial_of(&browser, well_formed).contains("forbidden"));

        // A surface claim with no tool segment stays a malformed rejection.
        assert!(denial_of(&off, "mcp__browser-x").contains("malformed or ambiguous"));
        // A non-surface ambiguity still falls through to the provider.
        assert!(computer_surface_denial(&off, "mcp__alpha__tool__extra").is_none());
    }

    #[test]
    fn advertise_and_dispatch_agree_on_every_producible_name() {
        // Storefront parity: for every name the manager can produce, the
        // model is shown the tool exactly when it could call it.
        let off = computer(ComputerMode::Off, &["browser-x"]);
        let allowed = computer(ComputerMode::Browser, &["browser-x"]);
        let general = computer(ComputerMode::Off, &[]);
        let tools = [
            "browser_navigate",
            "browser_take_screenshot",
            "browser_run_code_unsafe",
            "browser_evaluate",
            "browser_run_code_unsafe_evil",
        ];

        for tool in tools {
            for cfg in [&off, &allowed, &general] {
                let fqn = format_mcp_tool_name("browser-x", tool);
                assert_eq!(
                    advertised(cfg, &fqn),
                    callable(cfg, &fqn),
                    "{fqn} must be advertised iff callable"
                );
                let fqn_general = format_mcp_tool_name("alpha", tool);
                assert_eq!(
                    advertised(cfg, &fqn_general),
                    callable(cfg, &fqn_general),
                    "{fqn_general} must be advertised iff callable"
                );
            }
        }
    }

    #[test]
    fn computer_driver_allowlist_gates_advertise_and_dispatch_together() {
        // Faz C §1.7/§7.2 + v2 surface: on an allowlisted `computer-` server
        // the model sees exactly the four semantic tools; every driver verb
        // keeps its partition entry but leaves the model surface, and anything
        // outside the partition (renamed runners included) is hidden and
        // refused — the two sides agree by construction (one shared verdict).
        let cfg = computer(
            ComputerMode::Computer,
            &["computer-ccddeeff", "browser-ccddeeff"],
        );
        for tool in [
            "computer_act",
            "computer_find",
            "computer_check",
            "computer_say",
        ] {
            let fqn = format_mcp_tool_name("computer-ccddeeff", tool);
            assert!(advertised(&cfg, &fqn), "semantic tool shown: {fqn}");
            assert!(callable(&cfg, &fqn), "semantic tool callable: {fqn}");
        }
        for tool in [
            "click",
            "get_window_state",
            "type_text",
            "list_windows",
            "clipboard_read",
            "clipboard_write",
        ] {
            let fqn = format_mcp_tool_name("computer-ccddeeff", tool);
            assert!(
                !advertised(&cfg, &fqn),
                "a driver verb is withheld from the model surface: {fqn}"
            );
            assert!(
                !callable(&cfg, &fqn),
                "a driver verb is not callable by the model: {fqn}"
            );
        }
        for tool in ["run_script", "evaluate_script", "set_config"] {
            let fqn = format_mcp_tool_name("computer-ccddeeff", tool);
            assert!(
                !advertised(&cfg, &fqn),
                "non-allowlisted tool hidden: {fqn}"
            );
            let denial = computer_surface_denial(&cfg, &fqn)
                .unwrap_or_else(|| panic!("{fqn} must be denied"));
            assert!(
                denial.contains("not exposed to the model surface") || denial.contains("forbidden"),
                "honest denial for {fqn}: {denial}"
            );
            assert!(!denial.contains('\n'), "one line: {denial}");
        }
        // §1.7 prefix guard regression: `browser-` tools are NOT squeezed
        // through the driver allowlist.
        let fqn = format_mcp_tool_name("browser-ccddeeff", "browser_navigate");
        assert!(advertised(&cfg, &fqn), "browser surface untouched: {fqn}");
        assert!(callable(&cfg, &fqn), "browser surface untouched: {fqn}");
        // Off still hides the driver surface entirely.
        let off = computer(ComputerMode::Off, &["computer-ccddeeff"]);
        let fqn = format_mcp_tool_name("computer-ccddeeff", "computer_act");
        assert!(!advertised(&off, &fqn));
        assert!(!callable(&off, &fqn));
    }

    #[test]
    fn advertise_and_dispatch_hide_the_withheld_operating_tools_together() {
        // The model-visibility mask: 17 driver-internal tools stay in the
        // driver partition but leave the model surface, and the two sides of
        // the gate agree on every one of them (advertise delegates to the
        // same verdict the dispatch gate renders).
        let cfg = computer(
            ComputerMode::Computer,
            &["computer-ccddeeff", "browser-ccddeeff"],
        );
        for hidden in kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS {
            let fqn = format_mcp_tool_name("computer-ccddeeff", hidden);
            assert!(!advertised(&cfg, &fqn), "{fqn} must not be advertised");
            assert!(!callable(&cfg, &fqn), "{fqn} must not be callable");
            let denial = denial_of(&cfg, &fqn);
            assert!(
                denial.contains("not exposed to the model surface"),
                "the refusal names the model surface: {denial}"
            );
            assert!(
                denial.contains("withheld driver-internal"),
                "the refusal names the reason (withheld, not unsafe): {denial}"
            );
            assert!(denial.contains(hidden), "the refusal names the tool: {denial}");
            assert!(!denial.contains('\n'), "one line: {denial}");
        }
        // Exactly the visible names are shown and callable: v2 hands the model
        // the four semantic tools and nothing else.
        let visible = kumo_proto::model_visible_computer_tools();
        assert_eq!(
            visible.len(),
            4,
            "the four semantic tools (39 driver names withheld)"
        );
        assert_eq!(
            visible.as_slice(),
            kumo_proto::COMPUTER_SEMANTIC_TOOLS,
            "the surface is exactly the semantic tool list"
        );
        for name in visible {
            let fqn = format_mcp_tool_name("computer-ccddeeff", name);
            assert!(advertised(&cfg, &fqn), "{fqn} must be advertised");
            assert!(callable(&cfg, &fqn), "{fqn} must be callable");
        }
        // Parameter variants follow the canonical verdict, so a re-spelling
        // cannot buy visibility back.
        let camel = format_mcp_tool_name("computer-ccddeeff", "getScreenSize");
        assert!(!advertised(&cfg, &camel));
        assert!(!callable(&cfg, &camel));
        // The mask never reaches `browser-` or general servers. The browser
        // clone is allowlisted here so this pair isolates the mask: an
        // un-allowlisted server would be refused by the allowlist rule, which
        // says nothing about whether the driver mask leaked onto it.
        let browser = format_mcp_tool_name("browser-ccddeeff", "get_screen_size");
        assert!(
            advertised(&cfg, &browser),
            "{browser} refused: {:?}",
            computer_surface_denial(&cfg, &browser)
        );
        assert!(
            callable(&cfg, &browser),
            "{browser} not callable: {:?}",
            computer_surface_denial(&cfg, &browser)
        );
        // A general-purpose server is outside the computer surface entirely: a
        // name that happens to match a withheld driver tool is its own tool.
        let general = format_mcp_tool_name("github", "get_screen_size");
        assert!(advertised(&cfg, &general), "{general} must be advertised");
        assert!(callable(&cfg, &general), "{general} must be callable");
    }

    #[test]
    fn drive_flight_advertises_all_four_semantic_tools() {
        // Drive is the default flight: the model surface is exactly the v2
        // semantic batch, nothing more and nothing less.
        let cfg = flying(
            computer(ComputerMode::Computer, &["computer-ccddeeff"]),
            flight(ComputerFlightMode::Drive),
        );
        for tool in kumo_proto::COMPUTER_SEMANTIC_TOOLS {
            let fqn = format_mcp_tool_name("computer-ccddeeff", tool);
            assert!(advertised(&cfg, &fqn), "Drive must advertise {fqn}");
            assert!(callable(&cfg, &fqn), "Drive must allow {fqn}");
        }
    }

    #[test]
    fn guide_flight_withholds_the_mutation_tool_from_advertise_and_dispatch() {
        // Guide flight: the mutating semantic tool must never be *advertised*
        // (a refusal at dispatch only would leave the model a tool it can
        // never use), while the reads and the narration stay available.
        let cfg = flying(
            computer(
                ComputerMode::Computer,
                &["computer-ccddeeff", "browser-ccddeeff"],
            ),
            flight(ComputerFlightMode::Guide),
        );
        for tool in kumo_proto::COMPUTER_SEMANTIC_TOOLS {
            let fqn = format_mcp_tool_name("computer-ccddeeff", tool);
            assert_eq!(
                advertised(&cfg, &fqn),
                callable(&cfg, &fqn),
                "{fqn}: advertise and dispatch must agree in Guide"
            );
        }
        for tool in ["computer_find", "computer_check", "computer_say"] {
            let fqn = format_mcp_tool_name("computer-ccddeeff", tool);
            assert!(advertised(&cfg, &fqn), "Guide keeps {fqn} advertised");
            assert!(callable(&cfg, &fqn), "Guide keeps {fqn} callable");
        }
        let act = format_mcp_tool_name("computer-ccddeeff", "computer_act");
        assert!(!advertised(&cfg, &act), "Guide must not advertise {act}");
        assert!(!callable(&cfg, &act), "Guide must not allow {act}");

        // The pinned text: `guide_mutation_withheld` names the flight and the
        // three tools that survive — and does not blame the allowlist, which
        // still lists `computer_act` for KumoBot's own paths.
        let denial = denial_of(&cfg, &act);
        assert!(denial.contains("guide_mutation_withheld"), "{denial}");
        assert!(denial.contains("Rehber"), "names the flight: {denial}");
        assert!(denial.contains("Guide"), "names the flight: {denial}");
        assert!(denial.contains("computer_find"), "{denial}");
        assert!(denial.contains("computer_check"), "{denial}");
        assert!(denial.contains("computer_say"), "{denial}");
        assert!(
            denial.contains("not exposed to the model surface"),
            "the refusal names the model surface: {denial}"
        );
        assert!(
            !denial.contains("allowlist"),
            "the Guide hide is a flight decision, not an allowlist verdict: {denial}"
        );
        assert!(!denial.contains('\n'), "one line: {denial}");

        // The driver mask keeps its own wording: Guide does not repaint it.
        let driver = format_mcp_tool_name("computer-ccddeeff", "click");
        assert!(!advertised(&cfg, &driver));
        assert!(
            denial_of(&cfg, &driver).contains("withheld driver-internal"),
            "the driver mask keeps its text under Guide"
        );
        // The flight rule never reaches `browser-` (B1-wire rules stay).
        let browser = format_mcp_tool_name("browser-ccddeeff", "browser_navigate");
        assert!(advertised(&cfg, &browser), "{browser} must stay advertised");
        assert!(callable(&cfg, &browser), "{browser} must stay callable");
    }

    #[test]
    fn guide_hides_mutation_from_the_model_surface_only() {
        // The denial is a *visibility* decision, not a safety one:
        // `computer_act` keeps its driver-partition membership, so the internal
        // door (`is_model_surface_tool_allowed`) and the flight-less model
        // verdict still answer yes — only the Guide flight-aware verdict says
        // no.
        assert!(
            kumo_proto::is_model_surface_tool_allowed("computer-ccddeeff", "computer_act"),
            "the mutation tool stays inside the driver partition"
        );
        assert!(
            kumo_proto::is_model_visible_computer_tool("computer-ccddeeff", "computer_act"),
            "the flight-less verdict is unchanged"
        );
        assert!(
            !kumo_proto::is_model_visible_computer_tool_for_flight(
                "computer-ccddeeff",
                "computer_act",
                Some(&flight(ComputerFlightMode::Guide)),
            ),
            "Guide is the one verdict that withholds it"
        );
        let cfg = flying(
            computer(ComputerMode::Computer, &["computer-ccddeeff"]),
            flight(ComputerFlightMode::Guide),
        );
        let act = format_mcp_tool_name("computer-ccddeeff", "computer_act");
        assert!(!advertised(&cfg, &act), "{act} must be hidden on the surface");
        assert!(!callable(&cfg, &act), "{act} must not be callable by the model");
        // The non-mutating semantic names keep both doors open under Guide.
        for tool in ["computer_find", "computer_check", "computer_say"] {
            assert!(
                kumo_proto::is_model_surface_tool_allowed("computer-ccddeeff", tool),
                "{tool} keeps the internal door"
            );
            assert!(
                kumo_proto::is_model_visible_computer_tool_for_flight(
                    "computer-ccddeeff",
                    tool,
                    Some(&flight(ComputerFlightMode::Guide)),
                ),
                "{tool} stays model-visible under Guide"
            );
        }
    }

    #[test]
    fn absent_and_legacy_dry_run_flights_still_advertise_the_mutation_tool() {
        // Back-compat: a bot with no flight config flies Drive, and a stored
        // legacy `dry_run: true` reads as DryRun through `effective_mode`.
        // Neither may silently hide `computer_act` from the advertised list.
        let act = format_mcp_tool_name("computer-ccddeeff", "computer_act");
        let none = computer(ComputerMode::Computer, &["computer-ccddeeff"]);
        assert!(none.flight.is_none(), "no flight config is the default");
        assert!(advertised(&none, &act), "no flight must advertise {act}");
        assert!(callable(&none, &act), "no flight must allow {act}");

        let legacy = flying(
            computer(ComputerMode::Computer, &["computer-ccddeeff"]),
            ComputerFlightConfig {
                dry_run: true,
                mode: ComputerFlightMode::Drive,
            },
        );
        assert_eq!(
            legacy
                .flight
                .as_ref()
                .map(ComputerFlightConfig::effective_mode),
            Some(ComputerFlightMode::DryRun),
            "the legacy flag wins over an unwritten mode"
        );
        assert!(advertised(&legacy, &act), "legacy dry-run must advertise {act}");
        assert!(callable(&legacy, &act), "legacy dry-run must allow {act}");

        // A row carrying both `dry_run: true` and `mode: guide` is still
        // DryRun (the flag wins), so the tool is not withheld by mistake.
        let both = flying(
            computer(ComputerMode::Computer, &["computer-ccddeeff"]),
            ComputerFlightConfig {
                dry_run: true,
                mode: ComputerFlightMode::Guide,
            },
        );
        assert!(advertised(&both, &act), "dry-run wins over guide: {act}");
        assert!(callable(&both, &act), "dry-run wins over guide: {act}");
    }
}
