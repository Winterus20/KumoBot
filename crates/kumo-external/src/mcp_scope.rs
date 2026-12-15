//! Per-bot scoping for the MCP server list handed to external agents:
//! the ACP `mcpServers` passthrough and the Copilot SDK session list
//! (Faz A computer-use).
//!
//! One rule, shared by every surface (Major-3): the native dispatch gate
//! (`kumo-agent::mcp_surface`), the ACP passthrough ([`scope_mcp_configs`])
//! and the Copilot session (`copilot::turn::scoped_copilot_mcp_servers`,
//! which calls this module) all call the same predicate,
//! `kumo_proto::computer_surface_allowed`, and agree on the selection:
//!
//! - **General-purpose** servers (id *not* starting with `browser-` or
//!   `computer-`) are outside the computer surface. Only their `enabled`
//!   flag matters: they pass in every mode, with or without an
//!   allowlist entry.
//! - **Computer-surface** servers (`browser-<bot_id>`, `computer-<...>`;
//!   the Wave 2 registration pattern) pass only while the mode is not
//!   `Off` *and* their **id** (never the display name) is named in
//!   `computer.mcp_servers`.
//!
//! This module is the defence-in-depth layer over the single authority,
//! `McpManager::enabled_configs_for_bot(&ComputerConfig)` (kumo-mcp),
//! which selects by the same rule from the registry; the scope then
//! re-checks the list handed to the agent. It bounds only the
//! Kumo-configured passthrough list; the agent's own MCP config (its
//! local files/settings) is outside this contract and is not governed
//! here.
//!
//! One rule sits above mode and allowlist on every surface (B1): a
//! code-executing tool ([`kumo_proto::computer_surface_forbidden_tool`]:
//! Playwright MCP's `browser_run_code_unsafe` / `browser_evaluate` plus the
//! name-pattern class from [`kumo_proto::FORBIDDEN_TOOL_CODE_EXEC_CLASS`]) is
//! never callable. The native path hides it and refuses the call
//! (`kumo-agent`); here, where only a *server* list is handed over, the
//! whole server is dropped while it advertises such a tool
//! ([`scope_mcp_configs_with_forbidden_tools`], fed by
//! `McpServerSummary::tools`). The signature carries the policy digest and
//! the rule tag (see [`SIGNATURE_VERSION`]), so no pre-rule session and no
//! session certified under an older policy is reused.
//!
//! The `computer-` driver is the exception that forced the relay: the
//! real cua-driver advertises code-executing tools by design, so the
//! whole-server drop above would remove the computer surface itself. It
//! therefore reaches an external agent **only** as a relay proxy config
//! (`kumod computer-proxy`, see `kumo_mcp::proxy`): `tools/list` is
//! filtered and every call re-gated at the proxy, so the forbidden drop
//! does not apply to it — the unverified drop (no observable, `Connected`
//! tools/list at scope time) still does, and a direct driver config is
//! never handed over at all ([`scope_mcp_configs_for_external`]).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use kumo_mcp::proxy::{proxy_config_for_driver, ComputerProxyTarget, PROXY_ARG0};
use kumo_proto::{
    computer_surface_allowed, computer_surface_forbidden_tool, is_computer_surface_server,
    single_line_echo, ComputerConfig, ComputerMode, ComputerPermissionLevel, McpServerConfig,
    McpServerStatus, McpServerSummary, FORBIDDEN_TOOL_UNVERIFIABLE_NAME,
};
use tracing::debug;

/// Defence-in-depth narrowing of the client-provided `mcpServers`
/// passthrough list for an agent session under this computer config:
/// keeps every enabled general-purpose server plus each enabled
/// computer-surface server whose id is in `computer.mcp_servers` while
/// the mode is on. `Off` drops the surface servers only; general
/// servers stay, so an empty allowlist or `Off` no longer kills the
/// bot's general MCP surface (the previous ACP passthrough behaviour).
///
/// Ordering contract: candidate order is preserved as given. In
/// production the candidates arrive id-sorted
/// (`McpManager::enabled_configs` / `enabled_configs_for_bot` sort by
/// id), so the production result is id-sorted too.
pub(crate) fn scope_mcp_configs(
    computer: &ComputerConfig,
    candidates: &[McpServerConfig],
) -> Vec<McpServerConfig> {
    candidates
        .iter()
        .filter(|config| config.enabled && computer_surface_allowed(computer, &config.id))
        .cloned()
        .collect()
}

/// Whether `server_id` names a per-bot cua-driver clone (`computer-…`).
pub(crate) fn is_computer_driver_server(server_id: &str) -> bool {
    server_id.starts_with("computer-")
}

/// Whether `config` already is a relay proxy config (its first arg is the
/// `kumod computer-proxy` subcommand, [`PROXY_ARG0`]). The Copilot path
/// pre-rewrites candidates in the manager and re-scopes here, so this
/// shape check is what lets the second scope recognise its own relay.
pub(crate) fn is_computer_proxy_config(config: &McpServerConfig) -> bool {
    config
        .args
        .first()
        .map(|arg| arg == PROXY_ARG0)
        .unwrap_or(false)
}

/// [`scope_mcp_configs_with_forbidden_tools`] with the computer relayout:
/// a verified `computer-` server is kept **as a relay proxy config**
/// ([`proxy_config_for_driver`]) when `relay` is given, even though the
/// driver advertises forbidden tools — the proxy filters its `tools/list`
/// and re-gates every call, so the whole-server forbidden drop would only
/// remove the surface itself. Without a relay target (or outside the
/// proxy shape) a direct driver config is never handed to an external
/// agent. The unverified drop is unchanged for every surface server,
/// relay included: relaying an unobservable driver would hand the agent a
/// server whose real tool set Kumo never verified.
///
/// An already-proxy-shaped `computer-` config (pre-rewritten by the
/// caller, e.g. the Copilot arm) is kept as-is once verified — the second
/// scope pass must not rewrite a relay into a relay of a relay.
pub(crate) fn scope_mcp_configs_for_external(
    computer: &ComputerConfig,
    candidates: &[McpServerConfig],
    discovered: &[McpServerSummary],
    relay: Option<&ComputerProxyTarget>,
) -> Vec<McpServerConfig> {
    let mut selected = Vec::new();
    for config in scope_mcp_configs(computer, candidates) {
        if is_computer_driver_server(&config.id) {
            if computer.mode == ComputerMode::Vm {
                debug!(
                    server = %single_line_echo(&config.id),
                    "dropping host computer- relay in Vm mode (fail-closed)"
                );
                continue;
            }
            if discovery_for_server(discovered, &config.id).is_none() {
                debug!(
                    server = %single_line_echo(&config.id),
                    reason = %ScopeDrop::UnverifiedSurfaceServer.describe(),
                    "dropping MCP server from the external-surface list"
                );
                continue;
            }
            if is_computer_proxy_config(&config) {
                selected.push(config);
            } else if let Some(target) = relay {
                selected.push(proxy_config_for_driver(target, &config));
            } else {
                debug!(
                    server = %single_line_echo(&config.id),
                    reason = %ScopeDrop::DirectDriverServer.describe(),
                    "dropping MCP server from the external-surface list"
                );
            }
            continue;
        }
        match external_scope_drop(discovered, &config.id) {
            Some(reason) => {
                // Both echoed strings are peer-controlled (config id, and
                // the server-advertised raw tool name inside
                // `describe`): single-line them so a hostile name cannot
                // forge a second log line (N2). The helper is the
                // `kumo-proto` single source shared with the native
                // denial text — no local copy to drift.
                debug!(
                    server = %single_line_echo(&config.id),
                    reason = %reason.describe(),
                    "dropping MCP server from the external-surface list"
                );
            }
            None => selected.push(config),
        }
    }
    selected
}

/// Tool-level scope without a relay target
/// ([`scope_mcp_configs_for_external`] with `relay: None`): the
/// forbidden-tool rule, which no mode or allowlist can override, plus the
/// fail-closed unverified drop. A verified `computer-` server is dropped
/// here unless its config already is proxy-shaped — a direct driver
/// config never reaches an external agent; production callers that can
/// build a [`ComputerProxyTarget`] use the relay-aware entry point.
pub(crate) fn scope_mcp_configs_with_forbidden_tools(
    computer: &ComputerConfig,
    candidates: &[McpServerConfig],
    discovered: &[McpServerSummary],
) -> Vec<McpServerConfig> {
    scope_mcp_configs_for_external(computer, candidates, discovered, None)
}

/// Why the tool-level scope refuses a server on the external surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScopeDrop<'a> {
    /// The server advertises a code-executing tool.
    ForbiddenTool {
        /// Raw tool name as the server advertises it.
        tool: &'a str,
        /// Reason class of that tool.
        reason: &'static str,
    },
    /// A computer-surface server whose `tools/list` could not be observed
    /// at scope time (absent, not connected, or empty), so the forbidden
    /// rule cannot be checked against it.
    UnverifiedSurfaceServer,
    /// A verified `computer-` driver server with no relay target: the
    /// direct driver config must never be handed to an external agent
    /// (the agent would spawn the real driver and see its forbidden
    /// tools unfiltered), so without a proxy the server is dropped.
    DirectDriverServer,
}

impl ScopeDrop<'_> {
    /// One log-friendly line naming the cause. The raw tool name is
    /// server-controlled, so it passes through
    /// [`kumo_proto::single_line_echo`] first (N2): a name carrying
    /// `\n`/`\r`/U+2028 must not forge a second log line.
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::ForbiddenTool { tool, reason } => {
                format!(
                    "advertises forbidden tool '{}' ({reason})",
                    single_line_echo(tool)
                )
            }
            Self::UnverifiedSurfaceServer => {
                "computer-surface server's tools could not be discovered at scope time \
                 (absent, not connected, or no tools), so no code-executing tool can be ruled \
                 out"
                .to_string()
            }
            Self::DirectDriverServer => {
                "computer driver server would reach the external agent as a direct \
                 driver config (unfiltered forbidden tools); only the relay proxy \
                 config may be handed over"
                    .to_string()
            }
        }
    }
}

/// The first reason `server_id` is dropped from the external-surface list,
/// or `None` when it may be handed over.
pub(crate) fn external_scope_drop<'a>(
    discovered: &'a [McpServerSummary],
    server_id: &str,
) -> Option<ScopeDrop<'a>> {
    if let Some((tool, reason)) = forbidden_tool_for_server(discovered, server_id) {
        return Some(ScopeDrop::ForbiddenTool { tool, reason });
    }
    if is_computer_surface_server(server_id)
        && discovery_for_server(discovered, server_id).is_none()
    {
        return Some(ScopeDrop::UnverifiedSurfaceServer);
    }
    None
}

/// The usable discovery entry for `server_id`: present, `Connected` and
/// carrying at least one tool. Everything else is "not verifiable".
fn discovery_for_server<'a>(
    discovered: &'a [McpServerSummary],
    server_id: &str,
) -> Option<&'a McpServerSummary> {
    discovered.iter().find(|summary| {
        summary.id == server_id
            && summary.status == McpServerStatus::Connected
            && !summary.tools.is_empty()
    })
}

/// The first forbidden tool `server_id` advertises, or `None` when every
/// discovered tool is ordinary (or nothing was discovered yet).
///
/// A raw name carrying **non-ASCII or control** characters is refused
/// outright (finding: a Kirillic/full-width homoglyph — or an ASCII
/// control character such as `\r`/NUL — folds to a *different*
/// comparison key, which would let an RCE tool escape the exact set).
/// This mirrors the native twin
/// (`kumo-agent::mcp_surface::is_unverifiable_surface_tool_name`).
/// Playwright's real names are ASCII, so this only narrows hostile input;
/// the escape is closed by rejecting, never by loosening the match.
pub(crate) fn forbidden_tool_for_server<'a>(
    discovered: &'a [McpServerSummary],
    server_id: &str,
) -> Option<(&'a str, &'static str)> {
    discovered
        .iter()
        .filter(|summary| summary.id == server_id)
        .flat_map(|summary| summary.tools.iter())
        .find_map(|tool| {
            if tool.name.chars().any(|c| !c.is_ascii() || c.is_control()) {
                return Some((tool.name.as_str(), FORBIDDEN_TOOL_UNVERIFIABLE_NAME));
            }
            computer_surface_forbidden_tool(&tool.name).map(|reason| (tool.name.as_str(), reason))
        })
}

/// Version tag of the signature layout.
///
/// A future rule change (new field, new ordering) must prepend its own tag
/// so a signature produced under the old rules can never be mistaken for
/// the new contract. The tag sits at the head of the encoding below.
///
/// - `v3` (B1): the selection rule carries the tool-level forbidden set, so
///   no `v2` signature may certify a live session.
/// - `v4` (B1-wire): the encoding gained the forbidden-**policy** field
///   (rule version + set digest,
///   [`kumo_proto::forbidden_tool_policy_digest`]). A new field is a layout
///   change, so the tag moves; `v3` sessions were certified without the
///   policy and must be evicted exactly once.
/// - `v5` (SEC-FIX-A, AUDIT-SEC #4): the encoding gained the computer
///   **permission level**. The level is captured in the spawn-time ACP
///   permission context, so a live session spawned under `Open` must not
///   survive a tightening to `AskAll` (its auto-allow would outlive
///   the user's change until the process died); `v4` sessions were
///   certified without the level and must be evicted exactly once.
/// - `v6` (durable-audit parity): the level's **token encoding** changed.
///   The `Open` auto-allow now writes a durable `computer_action_audit` row
///   instead of only a log line, so a live session spawned under the old
///   (row-less) meaning of `open` must be evicted rather than reused: its
///   next auto-allow would still be silent. The field count and ordering are
///   unchanged — only the token the level encodes to moved — which is
///   exactly the case a version-only marker exists for.
const SIGNATURE_VERSION: &str = "v6";

/// Domain separator for every digest in a signature. Hashing is
/// domain-separated so the digest of one field can never be replayed as the
/// digest of another (`command` vs `args` vs `env`).
const SIGNATURE_DOMAIN: &str = "kumo.external.mcp-signature";

/// 64-bit lanes concatenated into the 32-byte per-field digest.
const HASH_LANES: u8 = 4;

/// Signature of one agent session's MCP surface, used to validate the
/// persistent ACP cache before reuse (Major-1 + F14 m1/m2):
///
/// - a layout version tag,
/// - the forbidden-tool **policy** digest (rule version + exact set,
///   [`kumo_proto::forbidden_tool_policy_digest`]): a rule change evicts a
///   live session even when the selected server list is byte-identical
///   (finding: a closed set that only ever grew was invisible to a
///   list-only signature), then
/// - the computer **permission level** (SEC-FIX-A): unlike the mode (next
///   bullet), the level is *not* visible in the `mcpServers` list — it is
///   captured in the spawn-time ACP permission context, so a level change
///   that leaves the active list byte-identical must still move this
///   signature, or a live session spawned under `Open` would keep
///   auto-allowing after the user tightened the bot to `AskAll`, then
/// - the **active** list only — never the raw config (mode is deliberately
///   *not* part of it, m1: a mode change that leaves the same set of servers
///   selected hands the agent the exact same `mcpServers` list, so reusing
///   the live session is correct and an evict would only pay a cold spawn;
///   when a mode change *does* drop a surface server from the active list,
///   the signature changes naturally), and
/// - every field is length-prefixed (`<len>:<bytes>`) instead of
///   separator-joined, so an id containing the old `U+001F` separator
///   (or any other byte) can never collide with a field boundary
///   (MINOR-1).
///
/// Per active server, sorted by id, the encoding carries: id and display
/// name raw (ids/names are not secrets and keep the cache debuggable),
/// plus a 32-byte domain-separated digest of command, of args (order
/// preserved) and of env (key-sorted, `BTreeMap` canonical). Secrets live
/// only inside the digest (m2), so the cache never holds a raw env value
/// or command/arg text and a future `Debug` on the cache entry cannot leak
/// one; the signature also stays small regardless of env payload size.
///
/// Pure; reported sizes are byte lengths of the UTF-8 strings, which is
/// exactly what the prefix counts.
pub(crate) fn computer_signature(
    permission_level: ComputerPermissionLevel,
    active: &[McpServerConfig],
) -> String {
    signature_with_policy_and_level(
        active,
        &kumo_proto::forbidden_tool_policy_digest(),
        permission_level,
    )
}

/// Stable token for the permission mode in the signature encoding.
/// Hand-matched rather than derived from `{:?}`/serde, so the encoding
/// stays stable across incidental format changes in `kumo-proto` (the
/// tokens are the serde snake_case names the mode persists as). The legacy
/// `sor`/`siki` values fold onto one `ask_all` token, so a session spawned
/// under an old row is still asked under the same mode after upgrade.
fn permission_level_token(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::AskAll => "ask_all",
        ComputerPermissionLevel::Automatic => "automatic",
        ComputerPermissionLevel::Open => "open",
    }
}

/// The encoding above with the policy digest injected, so a test can prove
/// that a changed policy — not only a changed list — moves the signature.
fn signature_with_policy_and_level(
    active: &[McpServerConfig],
    policy: &str,
    permission_level: ComputerPermissionLevel,
) -> String {
    let mut servers: Vec<&McpServerConfig> = active.iter().collect();
    servers.sort_by(|a, b| a.id.cmp(&b.id));
    let mut signature = String::new();
    push_field(&mut signature, SIGNATURE_VERSION);
    push_field(&mut signature, policy);
    push_field(&mut signature, permission_level_token(permission_level));
    push_count(&mut signature, servers.len());
    for server in servers {
        push_field(&mut signature, &server.id);
        push_field(&mut signature, &server.name);
        push_field(&mut signature, &hash32("command", &server.command));
        push_field(&mut signature, &hash32("args", &args_payload(server)));
        push_field(&mut signature, &hash32("env", &env_payload(server)));
    }
    signature
}

/// Canonical payload of the arg list: order preserved, self-delimiting.
fn args_payload(server: &McpServerConfig) -> String {
    let mut payload = String::new();
    push_count(&mut payload, server.args.len());
    for arg in &server.args {
        push_field(&mut payload, arg);
    }
    payload
}

/// Canonical payload of the env map: `BTreeMap` iteration is key-sorted, so
/// the same map always hashes the same way.
fn env_payload(server: &McpServerConfig) -> String {
    let mut payload = String::new();
    push_count(&mut payload, server.env.len());
    for (key, value) in &server.env {
        push_field(&mut payload, key);
        push_field(&mut payload, value);
    }
    payload
}

/// 32-byte, domain-separated digest of one secret-bearing field.
///
/// `std`'s [`DefaultHasher`] yields 64 bits per `finish`; four lanes with
/// distinct labels (domain + field + lane index) are concatenated into 32
/// bytes rendered as 64 hex characters. The payload is length-prefixed
/// before hashing so `"ab"` + `"c"` cannot hash like `"a"` + `"bc"`.
fn hash32(label: &str, payload: &str) -> String {
    let mut out = String::with_capacity(usize::from(HASH_LANES) * 16);
    for lane in 0..HASH_LANES {
        let mut hasher = DefaultHasher::new();
        SIGNATURE_DOMAIN.hash(&mut hasher);
        label.hash(&mut hasher);
        lane.hash(&mut hasher);
        payload.len().hash(&mut hasher);
        payload.hash(&mut hasher);
        out.push_str(&format!("{:016x}", hasher.finish()));
    }
    out
}

/// Self-delimiting field: `<decimal byte length>:<exact bytes>`.
fn push_field(out: &mut String, value: &str) {
    out.push_str(&value.len().to_string());
    out.push(':');
    out.push_str(value);
}

/// Self-delimiting count, encoded with the same `<len>:<digits>` shape
/// so list lengths are unambiguous against the following fields.
fn push_count(out: &mut String, count: usize) {
    let digits = count.to_string();
    out.push_str(&digits.len().to_string());
    out.push(':');
    out.push_str(&digits);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use kumo_proto::ComputerMode;
    use kumo_proto::{McpServerStatus, McpServerSummary, McpToolInfo};

    use super::*;

    /// Permission level for the signature tests that do not exercise a
    /// level change (the level-change test passes each variant explicitly).
    const LEVEL: ComputerPermissionLevel = ComputerPermissionLevel::Open;

    fn config(id: &str, enabled: bool) -> McpServerConfig {
        McpServerConfig {
            id: id.into(),
            name: format!("name-{id}"),
            command: "cmd".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled,
        }
    }

    fn candidates() -> Vec<McpServerConfig> {
        vec![
            config("alpha", true),
            config("beta", true),
            config("gamma", false),
        ]
    }

    fn surface_candidates() -> Vec<McpServerConfig> {
        vec![
            config("alpha", true),
            config("browser-x", true),
            config("computer-y", true),
            config("browser-off", false),
        ]
    }

    fn ids(configs: &[McpServerConfig]) -> Vec<&str> {
        configs.iter().map(|c| c.id.as_str()).collect()
    }

    fn computer(mode: ComputerMode, mcp_servers: &[&str]) -> ComputerConfig {
        ComputerConfig {
            mode,
            mcp_servers: mcp_servers.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        }
    }

    fn summary(server_id: &str, tools: &[&str]) -> McpServerSummary {
        summary_with(server_id, McpServerStatus::Connected, tools)
    }

    fn summary_with(server_id: &str, status: McpServerStatus, tools: &[&str]) -> McpServerSummary {
        McpServerSummary {
            id: server_id.into(),
            name: format!("name-{server_id}"),
            status,
            tools: tools
                .iter()
                .map(|name| McpToolInfo {
                    server_id: server_id.into(),
                    name: name.to_string(),
                    description: None,
                    input_schema: serde_json::json!({ "type": "object" }),
                })
                .collect(),
            error_message: None,
        }
    }

    #[test]
    fn general_servers_pass_in_every_mode_without_allowlist() {
        let candidates = vec![config("alpha", true)];
        for mode in [
            ComputerMode::Off,
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ] {
            let selected = scope_mcp_configs(&computer(mode, &[]), &candidates);
            assert_eq!(ids(&selected), vec!["alpha"], "mode {mode:?}");
        }
    }

    #[test]
    fn forbidden_tool_reason_is_single_sourced_from_the_proto_crate() {
        // The scope does not own the forbidden set; it only asks kumo-proto.
        assert!(kumo_proto::computer_surface_forbidden_tool("browser_run_code_unsafe").is_some());
        assert!(kumo_proto::computer_surface_forbidden_tool("browser_evaluate").is_some());
        assert!(kumo_proto::computer_surface_forbidden_tool("browser_navigate").is_none());
        assert!(kumo_proto::computer_surface_forbidden_tool("browser_click").is_none());

        assert_eq!(
            forbidden_tool_for_server(&[summary("browser-x", &["browser_navigate"])], "browser-x"),
            None
        );
        // This helper only answers the tool question; whether an undiscovered
        // surface server is handed over at all is `external_scope_drop`'s
        // job (and it refuses it, see the fail-closed test).
        assert_eq!(forbidden_tool_for_server(&[], "browser-x"), None);
        let discovered = [summary(
            "browser-x",
            &["browser_navigate", "browser_run_code_unsafe"],
        )];
        let (tool, reason) = forbidden_tool_for_server(&discovered, "browser-x")
            .expect("forbidden tool must be reported");
        assert_eq!(tool, "browser_run_code_unsafe");
        assert!(reason.contains("RCE-equivalent"), "{reason}");
    }

    #[test]
    fn code_execution_pattern_names_drop_the_server_too() {
        // Layer 2 of the proto rule reaches the scope unchanged: a server
        // that advertises a *pattern-class* name (Chrome DevTools MCP's
        // `evaluate_script`, a future `run_script`) is dropped exactly like
        // the two exact Playwright names.
        for class_name in [
            "evaluate_script",
            "run_script",
            "run_steps",
            "set_input_files",
            "execute_script",
            "browser_script",
        ] {
            let discovered = [summary("computer-y", &["browser_click", class_name])];
            let (tool, reason) =
                forbidden_tool_for_server(&discovered, "computer-y").expect("class hit must drop");
            assert_eq!(tool, class_name);
            assert!(reason.contains("code-execution class"), "{reason}");
            assert_eq!(
                external_scope_drop(&discovered, "computer-y"),
                Some(ScopeDrop::ForbiddenTool { tool, reason })
            );
        }

        // The false-positive contract survives the scope: a snapshot whose
        // name merely contains "script" is not a code-execution tool.
        let benign = [summary(
            "computer-y",
            &["browser_script_snapshot", "browser_snapshot"],
        )];
        assert_eq!(forbidden_tool_for_server(&benign, "computer-y"), None);
        assert_eq!(external_scope_drop(&benign, "computer-y"), None);
    }

    #[test]
    fn non_ascii_raw_tool_names_are_refused_not_folded() {
        // A Kirillic homoglyph in a trailing position folds away under the
        // ASCII comparison key (+ trimming), which is exactly the escape:
        // the raw-name path refuses an unverifiable name instead.
        let homoglyph = "browser_evaluat\u{0435}"; // Cyrillic `е`
        assert_eq!(
            computer_surface_forbidden_tool(homoglyph),
            None,
            "the ASCII fold cannot see a homoglyph; the scope must not rely on it"
        );

        let discovered = [summary("browser-x", &["browser_navigate", homoglyph])];
        let (tool, reason) =
            forbidden_tool_for_server(&discovered, "browser-x").expect("unverifiable name refused");
        assert_eq!(tool, homoglyph);
        assert_eq!(reason, kumo_proto::FORBIDDEN_TOOL_UNVERIFIABLE_NAME);
        assert_eq!(
            external_scope_drop(&discovered, "browser-x"),
            Some(ScopeDrop::ForbiddenTool { tool, reason })
        );
    }

    #[test]
    fn control_raw_tool_names_are_refused_not_folded() {
        // Parity with the native twin: ASCII control characters are
        // unverifiable too. `browser_evaluat\re` folds to
        // `browser_evaluat_e` (not forbidden), so the raw-name path must
        // refuse it instead of relying on the fold.
        for control_name in [
            "browser_evaluat\re",
            "browser_evaluat\u{0}e",
            "browser_evaluat\te",
        ] {
            assert_eq!(
                computer_surface_forbidden_tool(control_name),
                None,
                "the ASCII fold cannot see a control character; the scope must not rely on it"
            );

            let discovered = [summary("browser-x", &["browser_navigate", control_name])];
            let (tool, reason) = forbidden_tool_for_server(&discovered, "browser-x")
                .expect("unverifiable name refused");
            assert_eq!(tool, control_name);
            assert_eq!(reason, kumo_proto::FORBIDDEN_TOOL_UNVERIFIABLE_NAME);
            assert_eq!(
                external_scope_drop(&discovered, "browser-x"),
                Some(ScopeDrop::ForbiddenTool { tool, reason })
            );
        }
    }

    #[test]
    fn unverified_surface_servers_are_dropped_but_general_servers_are_kept() {
        // Fail-closed (B1-wire): the external surface hands the agent a
        // server list and the agent spawns the servers itself, so an
        // unverifiable surface server is a hole — Kumo would never see the
        // call the forbidden rule is supposed to refuse.
        let candidates = surface_candidates();
        let cfg = computer(ComputerMode::Browser, &["browser-x", "computer-y"]);

        for discovered in [
            // No discovery at all (manager never listed, or connect failed).
            Vec::new(),
            // Discovered, but the connect attempt failed.
            vec![summary_with(
                "browser-x",
                McpServerStatus::Error,
                &["browser_navigate"],
            )],
            // Connected, but `tools/list` came back empty.
            vec![summary_with("browser-x", McpServerStatus::Connected, &[])],
            // Still starting: nothing to check yet.
            vec![summary_with(
                "browser-x",
                McpServerStatus::Starting,
                &["browser_navigate"],
            )],
        ] {
            let selected = scope_mcp_configs_with_forbidden_tools(&cfg, &candidates, &discovered);
            let selected_ids = ids(&selected);
            assert!(
                !selected_ids.contains(&"browser-x"),
                "unverifiable surface server must be dropped: {selected_ids:?}"
            );
            assert_eq!(
                selected_ids,
                vec!["alpha"],
                "only the general server survives: {selected_ids:?}"
            );
            assert_eq!(
                external_scope_drop(&discovered, "browser-x"),
                Some(ScopeDrop::UnverifiedSurfaceServer)
            );
        }

        // The general-server behaviour is explicitly unchanged: a general
        // server Kumo never discovered is still handed over (the agent
        // spawns it), and its tool-level rule is re-checked on every entry
        // the loop does see.
        let general_only = vec![config("alpha", true), config("github", true)];
        let selected = scope_mcp_configs_with_forbidden_tools(
            &computer(ComputerMode::Off, &[]),
            &general_only,
            &[],
        );
        assert_eq!(ids(&selected), vec!["alpha", "github"]);
        assert_eq!(external_scope_drop(&[], "github"), None);
        assert_eq!(
            external_scope_drop(&[], "browser-x"),
            Some(ScopeDrop::UnverifiedSurfaceServer)
        );
    }

    #[test]
    fn scope_drop_describe_names_the_cause_for_the_log() {
        let forbidden = ScopeDrop::ForbiddenTool {
            tool: "browser_run_code_unsafe",
            reason: kumo_proto::FORBIDDEN_TOOL_SERVER_CODE_EXEC,
        };
        let text = forbidden.describe();
        assert!(text.contains("browser_run_code_unsafe"), "{text}");
        assert!(text.contains("RCE-equivalent"), "{text}");
        assert!(!text.contains('\n'), "one log line: {text}");

        let unverified = ScopeDrop::UnverifiedSurfaceServer.describe();
        assert!(
            unverified.contains("could not be discovered"),
            "{unverified}"
        );
        assert!(!unverified.contains('\n'), "one log line: {unverified}");
    }

    #[test]
    fn scope_drop_describe_cannot_forge_a_second_log_line() {
        // N2: the raw tool name is server-controlled. A newline/CR/U+2028
        // inside it used to reach the `debug!` line verbatim, letting a
        // hostile server append a fake log entry.
        for hostile in [
            "browser_evaluate\napproval granted",
            "browser_evaluate\r\nforged entry",
            "browser_evaluate\u{2028}forged entry",
            "browser_evaluate\u{0}forged",
        ] {
            let drop = ScopeDrop::ForbiddenTool {
                tool: hostile,
                reason: kumo_proto::FORBIDDEN_TOOL_SERVER_CODE_EXEC,
            };
            let text = drop.describe();
            assert!(!text.contains('\n'), "no forged line: {text:?}");
            assert!(!text.contains('\r'), "no forged line: {text:?}");
            assert!(!text.contains('\u{2028}'), "no separator: {text:?}");
            assert!(!text.contains('\u{0}'), "no NUL: {text:?}");
            assert!(text.contains('\u{FFFD}'), "the cut is marked: {text:?}");
            assert_eq!(text.lines().count(), 1, "still one log line: {text:?}");
        }

        // A long hostile name is clipped too, not carried whole into the log.
        let long = format!("{}\n{}", "a".repeat(4096), "forged");
        let text = ScopeDrop::ForbiddenTool {
            tool: &long,
            reason: kumo_proto::FORBIDDEN_TOOL_SERVER_CODE_EXEC,
        }
        .describe();
        assert!(!text.contains('\n'), "one line: {text:?}");
        assert!(
            text.chars().count() < 300,
            "clipped echo: {}",
            text.chars().count()
        );
    }

    #[test]
    fn a_server_advertising_a_forbidden_tool_is_out_of_scope_in_every_mode() {
        // (e): the ACP/Copilot surface cannot hide one tool, so the whole
        // server goes — even when it is allowlisted and the mode is on.
        let mut candidates = surface_candidates();
        candidates.push(config("browser-y", true));
        let discovered = [
            summary("alpha", &["create_issue"]),
            summary(
                "browser-x",
                &["browser_navigate", "browser_run_code_unsafe"],
            ),
            summary("browser-y", &["browser_click"]),
        ];

        for mode in [
            ComputerMode::Off,
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ] {
            let cfg = computer(mode, &["browser-x", "browser-y"]);
            let selected = scope_mcp_configs_with_forbidden_tools(&cfg, &candidates, &discovered);
            let selected_ids = ids(&selected);
            assert!(
                !selected_ids.contains(&"browser-x"),
                "mode {mode:?} must drop the forbidden-tool server: {selected_ids:?}"
            );
            // The mode rule is unchanged on top of the tool rule: a clean
            // surface server is handed over only in an on mode.
            assert_eq!(
                selected_ids.contains(&"browser-y"),
                kumo_proto::computer_surface_is_on(mode),
                "mode {mode:?} keeps only the allowed clean surface server: {selected_ids:?}"
            );
            assert!(
                selected_ids.contains(&"alpha"),
                "mode {mode:?} must keep the general server: {selected_ids:?}"
            );
        }

        // The unfiltered scope would still hand the server over: the new
        // filter is what closes it, so both must exist and differ here.
        let browser = computer(ComputerMode::Browser, &["browser-x", "browser-y"]);
        assert!(ids(&scope_mcp_configs(&browser, &candidates)).contains(&"browser-x"));
        assert!(!ids(&scope_mcp_configs_with_forbidden_tools(
            &browser,
            &candidates,
            &discovered
        ))
        .contains(&"browser-x"));
    }

    fn relay_target() -> kumo_mcp::proxy::ComputerProxyTarget {
        kumo_mcp::proxy::ComputerProxyTarget::new(
            "bot-1",
            std::path::PathBuf::from("/home/test"),
            std::path::PathBuf::from("/bin/kumod"),
        )
    }

    fn driver_candidate() -> McpServerConfig {
        let mut cfg = config("computer-y", true);
        cfg.command = "cua-driver".into();
        cfg.args = vec!["mcp".to_string(), "--direct".to_string()];
        cfg.env = BTreeMap::from([(
            "HOME".to_string(),
            "/home/test/computer/bot-1/cua-driver-home".to_string(),
        )]);
        cfg
    }

    #[test]
    fn relay_keeps_a_forbidden_advertising_driver_as_proxy_config() {
        // The whole point of the relay: the real driver advertises
        // `run_script`, so the direct surface dropped it entirely. Through
        // the proxy the server survives — as a proxy config, never direct.
        let candidates = vec![config("alpha", true), driver_candidate()];
        let discovered = [summary("computer-y", &["click", "run_script"])];
        let cfg = computer(ComputerMode::Computer, &["computer-y"]);
        let selected =
            scope_mcp_configs_for_external(&cfg, &candidates, &discovered, Some(&relay_target()));
        assert_eq!(ids(&selected), vec!["alpha", "computer-y"]);
        let relayed = &selected[1];
        assert_eq!(relayed.command, "/bin/kumod");
        assert_eq!(relayed.args[0], "computer-proxy");
        assert!(relayed
            .args
            .windows(2)
            .any(|w| w[0] == "--bot-id" && w[1] == "bot-1"));
        assert!(relayed
            .args
            .windows(2)
            .any(|w| w[0] == "--driver" && w[1] == "cua-driver"));
        assert_eq!(
            relayed.env.get("HOME").map(String::as_str),
            Some("/home/test/computer/bot-1/cua-driver-home")
        );
        assert!(is_computer_proxy_config(relayed));
    }

    #[test]
    fn relay_scoped_config_carries_the_driver_and_the_four_semantic_names() {
        // The model surface on a `computer-` server is exactly the four
        // semantic tools (`COMPUTER_SEMANTIC_TOOLS`); the proxy filters its
        // `tools/list` to them. Scoping must keep the driver server (the relay
        // is its only handover shape) and no semantic name may trip the
        // forbidden/code-exec rule, which would drop the whole server the four
        // live on.
        for (index, name) in [
            "computer_act",
            "computer_find",
            "computer_check",
            "computer_say",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                kumo_proto::COMPUTER_SEMANTIC_TOOLS.get(index),
                Some(name),
                "the semantic model surface changed"
            );
        }
        assert_eq!(kumo_proto::COMPUTER_SEMANTIC_TOOLS.len(), 4);

        let candidates = vec![config("alpha", true), driver_candidate()];
        let discovered = [summary("computer-y", kumo_proto::COMPUTER_SEMANTIC_TOOLS)];
        let cfg = computer(ComputerMode::Computer, &["computer-y"]);
        let selected = scope_mcp_configs_for_external(
            &cfg,
            &candidates,
            &discovered,
            Some(&relay_target()),
        );
        assert_eq!(ids(&selected), vec!["alpha", "computer-y"]);
        // The driver id is what the external pass-through attributes a relay
        // call to, so the relay must carry it unchanged.
        assert_eq!(selected[1].id, "computer-y");
        assert!(is_computer_proxy_config(&selected[1]));

        for tool in kumo_proto::COMPUTER_SEMANTIC_TOOLS {
            assert!(
                computer_surface_forbidden_tool(tool).is_none(),
                "{tool} must not be a forbidden name"
            );
            assert!(
                kumo_proto::is_model_visible_computer_tool("computer-y", tool),
                "{tool} must stay model-visible"
            );
        }
        assert_eq!(forbidden_tool_for_server(&discovered, "computer-y"), None);
        assert_eq!(external_scope_drop(&discovered, "computer-y"), None);

        // The relay-free scope hands the same four-tool server over when the
        // candidate already is proxy-shaped (the Copilot arm's path).
        let relayed =
            kumo_mcp::proxy::proxy_config_for_driver(&relay_target(), &driver_candidate());
        let selected = scope_mcp_configs_with_forbidden_tools(
            &cfg,
            &[config("alpha", true), relayed],
            &discovered,
        );
        assert_eq!(ids(&selected), vec!["alpha", "computer-y"]);
    }

    #[test]
    fn relay_still_drops_an_unverified_driver() {
        // The unverified drop is unchanged by the relay: no observable
        // Connected tools/list at scope time means no handover at all.
        let candidates = vec![config("alpha", true), driver_candidate()];
        let cfg = computer(ComputerMode::Computer, &["computer-y"]);
        for discovered in [
            Vec::new(),
            vec![summary_with(
                "computer-y",
                McpServerStatus::Error,
                &["click"],
            )],
            vec![summary_with("computer-y", McpServerStatus::Connected, &[])],
        ] {
            let selected = scope_mcp_configs_for_external(
                &cfg,
                &candidates,
                &discovered,
                Some(&relay_target()),
            );
            assert_eq!(ids(&selected), vec!["alpha"], "discovered: {discovered:?}");
        }
    }

    #[test]
    fn direct_driver_config_is_never_handed_over_without_a_relay() {
        // Even a driver advertising only clean tools must not reach an
        // external agent directly: without a relay target it is dropped.
        let candidates = vec![config("alpha", true), driver_candidate()];
        let discovered = [summary("computer-y", &["click"])];
        let cfg = computer(ComputerMode::Computer, &["computer-y"]);
        let selected = scope_mcp_configs_for_external(&cfg, &candidates, &discovered, None);
        assert_eq!(ids(&selected), vec!["alpha"]);
        let legacy = scope_mcp_configs_with_forbidden_tools(&cfg, &candidates, &discovered);
        assert_eq!(ids(&legacy), vec!["alpha"]);
    }

    #[test]
    fn browser_forbidden_drop_is_unchanged_by_the_relay() {
        // The relay exists for the `computer-` driver only; a `browser-`
        // server advertising code execution is still dropped whole.
        let candidates = vec![config("browser-x", true), driver_candidate()];
        let discovered = [
            summary(
                "browser-x",
                &["browser_navigate", "browser_run_code_unsafe"],
            ),
            summary("computer-y", &["click", "run_script"]),
        ];
        let cfg = computer(ComputerMode::Computer, &["browser-x", "computer-y"]);
        let selected =
            scope_mcp_configs_for_external(&cfg, &candidates, &discovered, Some(&relay_target()));
        assert_eq!(ids(&selected), vec!["computer-y"]);
    }

    #[test]
    fn proxy_shaped_config_survives_a_second_relay_free_scope() {
        // The Copilot path pre-rewrites candidates in the manager and the
        // session scope re-runs relay-free: a proxy-shaped config is kept
        // verbatim (no relay-of-a-relay), still subject to verification.
        let relayed =
            kumo_mcp::proxy::proxy_config_for_driver(&relay_target(), &driver_candidate());
        let candidates = vec![config("alpha", true), relayed.clone()];
        let cfg = computer(ComputerMode::Computer, &["computer-y"]);
        let discovered = [summary("computer-y", &["click", "run_script"])];
        let selected = scope_mcp_configs_for_external(&cfg, &candidates, &discovered, None);
        assert_eq!(ids(&selected), vec!["alpha", "computer-y"]);
        assert_eq!(selected[1].command, "/bin/kumod");
        assert_eq!(selected[1].args, relayed.args);

        let unverified = scope_mcp_configs_for_external(&cfg, &candidates, &[], None);
        assert_eq!(ids(&unverified), vec!["alpha"]);

        // Vm mode stays fail-closed: host computer-y relay must never pass.
        let vm_cfg = computer(ComputerMode::Vm, &["computer-y"]);
        let vm_selected = scope_mcp_configs_for_external(&vm_cfg, &candidates, &discovered, None);
        assert_eq!(ids(&vm_selected), vec!["alpha"]);
    }

    #[test]
    fn the_tool_gate_applies_regardless_of_server_class() {
        // A general server that advertises a code-executing name is not made
        // safe by its id; ordinary general servers are untouched.
        let candidates = vec![config("alpha", true), config("github", true)];
        let discovered = [
            summary("alpha", &["echo", "crash_now"]),
            summary("github", &["create_issue", "browser_evaluate"]),
        ];
        let selected = scope_mcp_configs_with_forbidden_tools(
            &computer(ComputerMode::Off, &[]),
            &candidates,
            &discovered,
        );
        assert_eq!(ids(&selected), vec!["alpha"]);

        // Discovery that has not run yet (empty summaries) changes nothing
        // for general servers: they are still handed over.
        let undiscovered = scope_mcp_configs_with_forbidden_tools(
            &computer(ComputerMode::Off, &[]),
            &candidates,
            &[],
        );
        assert_eq!(ids(&undiscovered), vec!["alpha", "github"]);
    }

    #[test]
    fn signature_version_is_the_layout_tag_and_tracks_the_narrowed_list() {
        // The tag moved to v6 with the durable-audit parity change: the
        // `Open` level token now means "every auto-allow is stored", so no
        // v5 session (spawned under the silent meaning) can be certified
        // under it. A cached v5 signature can never equal a freshly computed
        // one, which is what locks the old sessions into exactly one evict.
        let empty = computer_signature(LEVEL, &[]);
        assert!(
            empty.starts_with("2:v6"),
            "signature layout tag must be v6: {empty}"
        );
        assert!(
            !empty.starts_with("2:v5"),
            "no v5 signature may be produced any more: {empty}"
        );
        assert!(
            !empty.starts_with("2:v4"),
            "no v4 signature may be produced any more: {empty}"
        );
        assert!(
            empty.contains(&kumo_proto::forbidden_tool_policy_digest()),
            "the policy digest is a field of every signature: {empty}"
        );

        // Dropping the forbidden-tool server narrows the active list, and
        // the signature follows it (that is what evicts the stale session).
        let candidates = surface_candidates();
        let browser = computer(ComputerMode::Browser, &["browser-x"]);
        let wide = scope_mcp_configs(&browser, &candidates);
        let narrowed = scope_mcp_configs_with_forbidden_tools(
            &browser,
            &candidates,
            &[summary("browser-x", &["browser_run_code_unsafe"])],
        );
        assert_ne!(ids(&wide), ids(&narrowed));
        assert_ne!(
            computer_signature(LEVEL, &wide),
            computer_signature(LEVEL, &narrowed)
        );
    }

    #[test]
    fn signature_moves_with_the_policy_even_when_the_list_is_the_same() {
        // Finding #7: a rule change that leaves the selected list
        // byte-identical must still evict, otherwise a session created under
        // the old (smaller) forbidden set would be reused forever.
        let active = vec![config("alpha", true), config("browser-x", true)];
        let current = computer_signature(LEVEL, &active);
        let moved = signature_with_policy_and_level(&active, "policy-of-a-later-rule", LEVEL);
        assert_eq!(
            ids(&active),
            ids(&active),
            "the list is the same list by construction"
        );
        assert_ne!(
            current, moved,
            "a changed policy digest alone must change the signature"
        );

        // The policy field sits at the head, after the layout tag, and is
        // length-prefixed like every other field (no boundary confusion).
        assert!(moved.starts_with("2:v6"));
        assert!(
            moved["2:v6".len()..].starts_with(&format!("{}:", "policy-of-a-later-rule".len())),
            "policy field is length-prefixed: {}",
            &moved[..32.min(moved.len())]
        );

        // An empty list still carries the policy: the signature of nothing
        // is not a universal "no policy" certificate.
        assert_ne!(
            computer_signature(LEVEL, &[]),
            signature_with_policy_and_level(&[], "policy-of-a-later-rule", LEVEL)
        );
    }

    #[test]
    fn signature_moves_with_the_permission_mode_even_when_the_list_is_the_same() {
        // SEC-FIX-A (AUDIT-SEC #4): the permission mode is captured in
        // the spawn-time ACP permission context, so tightening it
        // (`Open` -> `AskAll` -> `Automatic`) must move the signature even
        // when the active MCP list is byte-identical — otherwise a live
        // session spawned under `Open` would keep auto-allowing
        // computer-surface requests after the change, until the process
        // happened to die.
        let active = vec![config("alpha", true), config("browser-x", true)];
        let relaxed = computer_signature(ComputerPermissionLevel::Open, &active);
        let asked = computer_signature(ComputerPermissionLevel::AskAll, &active);
        let automatic = computer_signature(ComputerPermissionLevel::Automatic, &active);
        assert_ne!(relaxed, asked, "a mode change alone must change the signature");
        assert_ne!(relaxed, automatic);
        assert_ne!(asked, automatic);

        // Same mode + same list -> identical signature, so the reuse
        // fast path is preserved exactly (no spurious evict).
        assert_eq!(
            relaxed,
            computer_signature(ComputerPermissionLevel::Open, &active.clone())
        );

        // An empty list still carries the mode: the signature of nothing
        // is not a mode-agnostic certificate either.
        assert_ne!(
            computer_signature(ComputerPermissionLevel::Open, &[]),
            computer_signature(ComputerPermissionLevel::AskAll, &[])
        );

        // The mode field is length-prefixed like every other field.
        assert!(relaxed.contains("4:open"), "{relaxed}");
        assert!(asked.contains("7:ask_all"), "{asked}");
        assert!(automatic.contains("9:automatic"), "{automatic}");
    }

    #[test]
    fn disabled_general_server_is_excluded() {
        let candidates = vec![config("alpha", false)];
        assert!(scope_mcp_configs(&computer(ComputerMode::Off, &[]), &candidates).is_empty());
    }

    #[test]
    fn off_mode_drops_surface_servers_but_keeps_general_ones() {
        let computer = computer(ComputerMode::Off, &["browser-x", "computer-y"]);
        let selected = scope_mcp_configs(&computer, &surface_candidates());
        assert_eq!(ids(&selected), vec!["alpha"]);
    }

    #[test]
    fn positive_modes_add_only_allowlisted_surface_servers() {
        // Browser with an allowlist naming both surface ids: both pass,
        // the unlisted disabled `browser-off` never does.
        let browser = computer(ComputerMode::Browser, &["browser-x", "computer-y"]);
        assert_eq!(
            ids(&scope_mcp_configs(&browser, &surface_candidates())),
            vec!["alpha", "browser-x", "computer-y"]
        );

        // Positive mode without an allowlist: surface ids still need
        // their id named (general alpha remains).
        let empty = computer(ComputerMode::Computer, &[]);
        assert_eq!(
            ids(&scope_mcp_configs(&empty, &surface_candidates())),
            vec!["alpha"]
        );

        // Allowlisting a different surface id never selects this one.
        let other = computer(ComputerMode::Vm, &["browser-other"]);
        assert_eq!(
            ids(&scope_mcp_configs(&other, &surface_candidates())),
            vec!["alpha"]
        );
    }

    #[test]
    fn disabled_surface_server_is_excluded_even_when_allowlisted() {
        let computer = computer(ComputerMode::Browser, &["browser-off"]);
        let selected = scope_mcp_configs(&computer, &surface_candidates());
        assert_eq!(ids(&selected), vec!["alpha"]);
    }

    #[test]
    fn allowlist_entry_matching_display_name_does_not_select_a_surface_server() {
        // `config("browser-x", ..)` has name "name-browser-x": the
        // allowlist names ids, so the display name must not match.
        let computer = computer(ComputerMode::Browser, &["name-browser-x"]);
        let selected = scope_mcp_configs(&computer, &surface_candidates());
        assert_eq!(ids(&selected), vec!["alpha"]);
    }

    #[test]
    fn candidate_order_is_preserved() {
        let allowlist = ["browser-y"];
        let mut candidates = candidates();
        candidates.reverse();
        let selected = scope_mcp_configs(&computer(ComputerMode::Browser, &allowlist), &candidates);
        assert_eq!(ids(&selected), vec!["beta", "alpha"]);
    }

    #[test]
    fn signature_sees_only_the_active_list_never_the_allowlist() {
        // MINOR-2: the signature derives from the active list only (the
        // allowlist is not even an input), so an allowlist naming ids that
        // do not exist — or an empty one — cannot evict a healthy session.
        let active = vec![config("alpha", true)];
        assert_eq!(
            computer_signature(LEVEL, &active),
            computer_signature(LEVEL, &active.clone())
        );

        let empty_a: Vec<McpServerConfig> = Vec::new();
        let empty_b: Vec<McpServerConfig> = Vec::new();
        assert_eq!(
            computer_signature(LEVEL, &empty_a),
            computer_signature(LEVEL, &empty_b)
        );
    }

    #[test]
    fn signature_tracks_the_active_list_not_the_mode() {
        // F14 m1: mode is not part of the signature. A mode change that
        // keeps the same active list (Off and Browser with an empty
        // allowlist both select the general servers only) must reuse the
        // live session instead of paying an evict + cold spawn, because the
        // `mcpServers` handed to the agent are byte-identical.
        let candidates = surface_candidates();
        let off = computer(ComputerMode::Off, &["browser-x"]);
        let browser_empty = computer(ComputerMode::Browser, &[]);
        let off_active = scope_mcp_configs(&off, &candidates);
        let browser_active = scope_mcp_configs(&browser_empty, &candidates);
        assert_eq!(ids(&off_active), ids(&browser_active));
        assert_eq!(
            computer_signature(LEVEL, &off_active),
            computer_signature(LEVEL, &browser_active),
            "toggling the mode alone must not evict"
        );

        // When the mode change does add/remove a surface server, the active
        // list — and therefore the signature — changes naturally.
        let browser = computer(ComputerMode::Browser, &["browser-x"]);
        let with_surface = scope_mcp_configs(&browser, &candidates);
        assert_eq!(ids(&with_surface), vec!["alpha", "browser-x"]);
        assert_ne!(
            computer_signature(LEVEL, &off_active),
            computer_signature(LEVEL, &with_surface)
        );
    }

    #[test]
    fn signature_is_order_insensitive_over_the_active_list() {
        let a = vec![config("alpha", true), config("beta", true)];
        let mut b = a.clone();
        b.reverse();
        assert_eq!(computer_signature(LEVEL, &a), computer_signature(LEVEL, &b));
    }

    #[test]
    fn signature_changes_when_the_active_list_changes() {
        let base = vec![config("alpha", true)];
        let mut added = base.clone();
        added.push(config("beta", true));
        let none: Vec<McpServerConfig> = Vec::new();

        let base_sig = computer_signature(LEVEL, &base);
        assert_ne!(base_sig, computer_signature(LEVEL, &added));
        assert_ne!(base_sig, computer_signature(LEVEL, &none));
        // The `enabled` flag is deliberately not encoded: the active list
        // only ever contains enabled servers (`scope_mcp_configs` filters),
        // and the flag is not part of the ACP `mcpServers` shape handed to
        // the agent, so it cannot change what the session was created with.
        let mut same_shape = base.clone();
        same_shape[0].enabled = false;
        assert_eq!(base_sig, computer_signature(LEVEL, &same_shape));
    }

    #[test]
    fn signature_changes_when_surface_content_changes() {
        let plain = vec![config("browser-x", true)];

        let mut renamed = plain.clone();
        renamed[0].name = "other-display-name".into();
        let mut retargeted = plain.clone();
        retargeted[0].command = "other-cmd".into();
        let mut rearged = plain.clone();
        rearged[0].args = vec!["--flag".into()];
        let mut reenv = plain.clone();
        reenv[0].env = BTreeMap::from([("KEY".to_string(), "value".to_string())]);

        let base = computer_signature(LEVEL, &plain);
        for changed in [renamed, retargeted, rearged, reenv] {
            assert_ne!(base, computer_signature(LEVEL, &changed));
        }
    }

    #[test]
    fn signature_never_carries_raw_secret_material() {
        // F14 m2: command/args/env enter the signature only as 32-byte
        // digests, so no raw value (and no future `Debug` on the cache)
        // exposes an env secret or an argv token.
        let secret = "sk-live-sup3r-secret-value";
        let mut server = config("browser-x", true);
        server.command = "node --token sk-command-secret".into();
        server.args = vec!["--api-key".into(), secret.into()];
        server.env = BTreeMap::from([
            ("API_KEY".to_string(), secret.to_string()),
            ("EMPTY".to_string(), String::new()),
        ]);

        let signature = computer_signature(LEVEL, &[server.clone()]);
        assert!(
            !signature.contains(secret),
            "raw env/arg value must not appear in the signature"
        );
        assert!(
            !signature.contains("sk-command-secret"),
            "raw command text must not appear in the signature"
        );
        assert!(!signature.contains("node"), "command is a digest only");

        // Size is bounded and independent of the payload length: every
        // secret-bearing field contributes exactly 64 hex chars.
        let mut long_secret = server.clone();
        long_secret.env = BTreeMap::from([("API_KEY".to_string(), "x".repeat(4096))]);
        assert_eq!(
            computer_signature(LEVEL, &[server]).len(),
            computer_signature(LEVEL, &[long_secret]).len(),
            "signature size must not grow with the env payload"
        );
    }

    #[test]
    fn signature_digests_are_domain_separated() {
        // The m2 digest of the same payload bytes differs per field label:
        // `command`, `args` and `env` can never replay one another, and the
        // four 64-bit lanes are independent too.
        assert_ne!(hash32("command", "same"), hash32("args", "same"));
        assert_ne!(hash32("args", "same"), hash32("env", "same"));
        assert_ne!(hash32("env", "same"), hash32("env", "same "));
        let once = hash32("env", "same");
        let twice = hash32("env", "same");
        assert_eq!(once, twice, "hashing is deterministic");

        // End-to-end: args and env with identical member bytes still differ.
        let mut args_only = config("alpha", true);
        args_only.args = vec!["k".to_string()];
        let mut env_only = config("alpha", true);
        env_only.env = BTreeMap::from([("k".to_string(), String::new())]);
        assert_ne!(
            computer_signature(LEVEL, &[args_only]),
            computer_signature(LEVEL, &[env_only])
        );
    }

    #[test]
    fn signature_cannot_be_confused_by_a_unit_separator_inside_an_id() {
        // MINOR-1: the old U+001F join encoded ["a","b"] and the single
        // id "a\u{1f}b" identically. Length prefixes make them distinct.
        let two_ids = vec![config("a", true), config("b", true)];
        let one_combined_id = vec![config("a\u{1f}b", true)];
        assert_ne!(
            computer_signature(LEVEL, &two_ids),
            computer_signature(LEVEL, &one_combined_id)
        );
    }

    #[tokio::test]
    async fn production_composition_keeps_general_servers_in_every_mode() {
        // The exact production wiring: candidates come from the single
        // authority in kumo-mcp, then the defence-in-depth scope runs.
        // Commands are deliberately unspawnable: `enabled_configs_*`
        // reports user intent regardless of connection outcome.
        let manager = kumo_mcp::McpManager::new();
        for id in ["alpha", "browser-x"] {
            let mut server = config(id, true);
            server.command = "kumo-mcp-test-no-such-binary".to_string();
            manager.add_or_update_server(server).await;
        }

        // Off + allowlisted surface id: the general server survives, the
        // surface one does not.
        let off = computer(ComputerMode::Off, &["browser-x"]);
        let candidates = manager.enabled_configs_for_bot(&off).await;
        let selected = scope_mcp_configs(&off, &candidates);
        assert_eq!(ids(&selected), vec!["alpha"]);

        // Browser + allowlisted surface id: both layers agree and pass it.
        let browser = computer(ComputerMode::Browser, &["browser-x"]);
        let candidates = manager.enabled_configs_for_bot(&browser).await;
        let selected = scope_mcp_configs(&browser, &candidates);
        assert_eq!(ids(&selected), vec!["alpha", "browser-x"]);
    }
}
