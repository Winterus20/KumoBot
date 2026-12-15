//! Identity of a verified **single-authority pass-through**: the semantic
//! computer tool names a KumoBot `computer-` relay call may carry.
//!
//! One rule, shared by both external permission bridges (the ACP
//! `session/request_permission` handler and the Copilot SDK permission
//! handler), so the two adapters cannot disagree about what counts as a
//! relay call. `kumod computer-proxy` routes a recognised call over Named
//! Pipe directly into `ComputerEngine`, which owns approval
//! (`AskAll`/`Automatic`/`Open`), the `Guide` flight refusal, `HardClass`,
//! tri-state `PasswordFlag` and durable v22 audit — so this layer answers
//! "go ahead" once and records nothing: a second approval card or a second
//! `hard_class: None` audit row would be exactly the duplicate the
//! single-authority design removes.
//!
//! Detection is limited to two evidence families, and a title verb is
//! never one of them (the retired `title_has_surface_verb` heuristic is the
//! false-positive source that made ordinary bash/file titles take the
//! computer path):
//!
//! 1. **a semantic name** ([`kumo_proto::COMPUTER_SEMANTIC_TOOLS`]:
//!    `computer_act`, `computer_find`, `computer_check`, `computer_say`) in
//!    any shape a real adapter sends: the whole name (`Computer Act`,
//!    `computer-act`, `computerAct` — the proto fold is the normalizer), an
//!    `MCP Tool <name>` label, a whitespace token of a prose title, or the
//!    tool segment of a well-formed exposed name
//!    (`mcp__computer-y__computer_act`). This is required: the model
//!    surface is exactly those four, so a driver verb (`get_window_state`),
//!    a `computer-<id>` id on its own, or any other compound title is not a
//!    relay call here.
//! 2. **the registered relay id**, when the request carries one
//!    (`computer-<id>`, `mcp__computer-<id>__…`, or a malformed name still
//!    claiming one). It is what the flight verdict is attributed to; it is
//!    not required, because an adapter that titles MCP calls
//!    `MCP Tool computer_act` sends no server field at all — that form used
//!    to be double-asked.
//!
//! Playwright `browser-` servers are **not** relay calls: the browser
//! surface keeps its own rule (`kumo_proto::is_computer_surface_server`,
//! applied by the permission layers), so a `browser_*` name stays on the
//! asking side exactly as before.
//!
//! Residual risk, honestly: an adapter's **own** MCP server exposure named
//! exactly like one of Kumo's four reserved semantic tools would be passed
//! through although the engine never sees the call. The names are Kumo's
//! reserved surface, the relay proxy is the only server Kumo hands over
//! that serves them, and each caller additionally excludes the
//! adapter-local shell/filesystem claims it can see — but a deliberately
//! mis-named MCP tool remains indistinguishable at this layer, exactly as a
//! bare `computer-<id>` token already was.

use kumo_proto::{
    is_computer_semantic_mutation_tool, is_computer_semantic_tool, mcp_server_id_from_tool_name,
    mcp_surface_claim_from_tool_name, mcp_tool_segment_from_tool_name,
};

/// Server id handed to the flight verdict when a verified relay call names
/// no `computer-` server of its own (the adapter titled it
/// `MCP Tool computer_act` and nothing else). The verdict reads the tool
/// name; a `computer-` id keeps the visibility arm on the computer-surface
/// rule, where a general-server id answers "visible" for every tool and the
/// `Guide` refusal would silently disappear.
pub(crate) const RELAY_FLIGHT_SERVER_ID: &str = "computer-relay";

/// Label an adapter puts in front of a bare MCP tool title
/// (`MCP Tool computer_act`). Case-insensitive and only ever leading: the
/// label is not part of the tool name, so it is stripped before the name is
/// normalized.
const MCP_TOOL_TITLE_LABEL: &str = "mcp tool ";

/// The class of the semantic tool a verified relay call names.
///
/// `computer_act` is the one **mutating** semantic tool; `computer_find`,
/// `computer_check` and `computer_say` observe and narrate only, and every
/// rule this layer applies treats those three identically, so they share
/// one variant with a canonical representative name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RelayTool {
    /// `computer_act`: the one mutating semantic tool.
    Act,
    /// `computer_find` / `computer_check` / `computer_say`.
    Observation,
}

impl RelayTool {
    /// A canonical member of the class, for the `kumo_proto` verdicts that
    /// take a tool name
    /// ([`kumo_proto::is_model_visible_computer_tool_for_flight`]).
    pub(crate) fn canonical_name(self) -> &'static str {
        match self {
            Self::Act => "computer_act",
            // `computer_find` stands in for the observation class: it is a
            // model-visible, non-mutating semantic tool exactly like
            // `computer_check` and `computer_say`.
            Self::Observation => "computer_find",
        }
    }
}

/// A verified relay call: the semantic tool the request names plus, when it
/// carries one, the `computer-` relay id it was called on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VerifiedRelayCall {
    /// The semantic tool class the request names.
    pub(crate) tool: RelayTool,
    /// Lowercased `computer-<id>` relay id parsed from the request.
    relay_id: Option<String>,
}

impl VerifiedRelayCall {
    /// The server id the flight verdict reads ([`RELAY_FLIGHT_SERVER_ID`]
    /// when the request carries none).
    pub(crate) fn flight_server_id(&self) -> &str {
        self.relay_id
            .as_deref()
            .unwrap_or(RELAY_FLIGHT_SERVER_ID)
    }
}

/// The verified relay call these name-shaped candidates describe, or `None`
/// when the request is not one.
///
/// `candidates` is every name-shaped string the adapter payload carries
/// (tool-name fields, titles, the policy identity); the caller owns that
/// shape because it differs per adapter. This function only applies the
/// shared rule documented in the module header.
pub(crate) fn verified_relay_call(candidates: &[&str]) -> Option<VerifiedRelayCall> {
    let tool = candidates
        .iter()
        .find_map(|candidate| semantic_relay_tool(candidate))?;
    let relay_id = candidates
        .iter()
        .find_map(|candidate| relay_server_id_in(candidate));
    Some(VerifiedRelayCall { tool, relay_id })
}

/// The semantic tool class a candidate names, in the shapes listed in the
/// module header; `None` when it names none of the four.
///
/// Matching is `kumo_proto`'s single whole-name rule
/// ([`is_computer_semantic_tool`]), the same fold the driver allowlist uses,
/// so this layer cannot drift from the model surface's own name authority.
fn semantic_relay_tool(candidate: &str) -> Option<RelayTool> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_computer_semantic_tool(trimmed) {
        return Some(classify_relay_tool(trimmed));
    }
    if let Some(rest) = strip_mcp_tool_title_label(trimmed) {
        if is_computer_semantic_tool(rest) {
            return Some(classify_relay_tool(rest));
        }
    }
    // Tokens of a prose title, and the tool segment an exposed
    // `mcp__<server>__<tool>` name hides behind its server id.
    trimmed.split_whitespace().find_map(|token| {
        if is_computer_semantic_tool(token) {
            return Some(classify_relay_tool(token));
        }
        let lower = token.to_ascii_lowercase();
        let segment = mcp_tool_segment_from_tool_name(&lower)?;
        if is_computer_semantic_tool(segment) {
            return Some(classify_relay_tool(segment));
        }
        None
    })
}

/// Classify a name already known to be a semantic tool name. Only
/// `computer_act` mutates.
fn classify_relay_tool(name: &str) -> RelayTool {
    if is_computer_semantic_mutation_tool(name) {
        RelayTool::Act
    } else {
        RelayTool::Observation
    }
}

/// The remainder of an `MCP Tool <name>` adapter label, or `None` when the
/// candidate does not start with that label. Byte-safe: `get` refuses a
/// slice that is not a char boundary, so a non-ASCII title is never cut
/// mid-character.
fn strip_mcp_tool_title_label(candidate: &str) -> Option<&str> {
    let head = candidate.get(..MCP_TOOL_TITLE_LABEL.len())?;
    if !head.eq_ignore_ascii_case(MCP_TOOL_TITLE_LABEL) {
        return None;
    }
    candidate.get(MCP_TOOL_TITLE_LABEL.len()..).map(str::trim)
}

/// The `computer-` relay server id a candidate names, lowercased because the
/// proto parsers are byte-exact (a hostile adapter may shout
/// `MCP__COMPUTER-Y__COMPUTER_ACT`): a well-formed exposed name
/// (`mcp__computer-<id>__<tool>`), a malformed name still claiming such a
/// server, or a bare `computer-<id>` token. `None` when no candidate names
/// one.
fn relay_server_id_in(candidate: &str) -> Option<String> {
    candidate.split_whitespace().find_map(|token| {
        let token = token.trim_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        });
        if token.is_empty() {
            return None;
        }
        let lower = token.to_ascii_lowercase();
        if let Some(server_id) = mcp_server_id_from_tool_name(&lower) {
            if server_id.starts_with("computer-") && server_id.len() > "computer-".len() {
                return Some(server_id.to_string());
            }
        }
        if let Some(claim) = mcp_surface_claim_from_tool_name(&lower) {
            if claim.starts_with("computer-") && claim.len() > "computer-".len() {
                return Some(claim.to_string());
            }
        }
        (lower.starts_with("computer-") && lower.len() > "computer-".len()).then_some(lower)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_semantic_tool_survives_the_name_fold() {
        // The four names are the whole authority; a fold that lost one would
        // silently drop that tool from pass-through (and re-introduce the
        // double approval this module exists to remove).
        for name in kumo_proto::COMPUTER_SEMANTIC_TOOLS {
            assert!(is_computer_semantic_tool(name), "{name}");
            let expected = if *name == "computer_act" {
                RelayTool::Act
            } else {
                RelayTool::Observation
            };
            assert_eq!(semantic_relay_tool(name), Some(expected), "{name}");
        }
        assert_eq!(semantic_relay_tool("computer_act"), Some(RelayTool::Act));
        for observation in ["computer_find", "computer_check", "computer_say"] {
            assert_eq!(
                semantic_relay_tool(observation),
                Some(RelayTool::Observation),
                "{observation}"
            );
        }
    }

    #[test]
    fn bare_and_labelled_shapes_are_recognized() {
        // The shapes a real adapter payload actually carries.
        for (candidate, expected) in [
            ("computer_act", RelayTool::Act),
            ("Computer Act", RelayTool::Act),
            ("computer-act", RelayTool::Act),
            ("computerAct", RelayTool::Act),
            ("MCP Tool computer_act", RelayTool::Act),
            ("MCP Tool: computer_act", RelayTool::Act),
            ("MCP Tool Computer Act", RelayTool::Act),
            ("run MCP Tool computer_find now", RelayTool::Observation),
            ("MCP Tool computer_check", RelayTool::Observation),
            ("tarayıcı (playwright): computer_say", RelayTool::Observation),
            ("mcp__computer-y__computer_act", RelayTool::Act),
            ("MCP__COMPUTER-Y__COMPUTER_FIND", RelayTool::Observation),
        ] {
            assert_eq!(
                semantic_relay_tool(candidate),
                Some(expected),
                "candidate {candidate:?}"
            );
        }
    }

    #[test]
    fn driver_verbs_other_names_and_prose_are_not_relay_calls() {
        // The model surface is the four semantic names; a driver verb, a
        // browser tool, an ordinary title and an invented compound name are
        // all outside the pass-through set (they keep the ask/open path).
        for candidate in [
            "get_window_state",
            "MCP Tool get_window_state",
            "batch_actions",
            "mcp__computer-y__click",
            "browser_navigate",
            "mcp__browser-b1__browser_click",
            "computer-y",
            "computer-foo",
            "Create an issue",
            "Run cargo test",
            "Navigate to the settings page",
            "Click the save button",
            "MCP Tool create_issue",
            "computer_action",
            "computers_act",
            "act",
            "",
        ] {
            assert_eq!(semantic_relay_tool(candidate), None, "candidate {candidate:?}");
        }
    }

    #[test]
    fn relay_id_is_attributed_when_the_request_carries_one() {
        let call = verified_relay_call(&["mcp__computer-y__computer_act"]).expect("relay call");
        assert_eq!(call.tool, RelayTool::Act);
        assert_eq!(call.flight_server_id(), "computer-y");

        // Case-insensitive: the proto parser runs on a lowercased copy.
        let call = verified_relay_call(&["MCP__COMPUTER-Y__COMPUTER_FIND"]).expect("relay call");
        assert_eq!(call.flight_server_id(), "computer-y");

        // A bare server id beside the semantic name is the relay identity.
        let call = verified_relay_call(&["computer-y", "computer_act"]).expect("relay call");
        assert_eq!(call.flight_server_id(), "computer-y");

        // A malformed name still claiming a computer server keeps the
        // attribution when the semantic name is carried elsewhere ...
        let relayed =
            verified_relay_call(&["mcp__computer-y__evil__navigate", "computer_act"])
                .expect("relay call");
        assert_eq!(relayed.tool, RelayTool::Act);
        assert_eq!(relayed.flight_server_id(), "computer-y");

        // ... and on its own it is not a pass-through call at all: the
        // ambiguous exposed name keeps the ordinary ask path (fail-closed,
        // exactly like the surface claim it raises there).
        assert_eq!(
            semantic_relay_tool("mcp__computer-y__evil__computer_act"),
            None
        );
        assert_eq!(
            verified_relay_call(&["mcp__computer-y__evil__computer_say"]),
            None
        );

        // No server field at all: the placeholder keeps the flight verdict on
        // the computer-surface rule instead of the general-server one.
        let call = verified_relay_call(&["MCP Tool computer_act"]).expect("relay call");
        assert_eq!(call.flight_server_id(), RELAY_FLIGHT_SERVER_ID);
        assert_eq!(RELAY_FLIGHT_SERVER_ID, "computer-relay");
    }

    #[test]
    fn mcp_tool_label_stripping_is_byte_safe_on_non_ascii_titles() {
        // `get(..)` refuses a slice that is not a char boundary, so a
        // non-ASCII title can never be cut mid-character (a panic path in
        // the expose-or-panic sense would kill the permission bridge).
        for title in ["☃☃☃☃☃", "üç aşama", "MCP Töl computer_act"] {
            assert_eq!(strip_mcp_tool_title_label(title), None, "{title:?}");
        }
        assert_eq!(strip_mcp_tool_title_label("MCP Tool  "), Some(""));
        assert_eq!(
            strip_mcp_tool_title_label("mcp tool computer_act"),
            Some("computer_act")
        );
    }
}
