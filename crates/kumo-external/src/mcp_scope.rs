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

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use kumo_proto::{computer_surface_allowed, ComputerConfig, McpServerConfig};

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

/// Version tag of the signature layout.
///
/// A future rule change (new field, new ordering) must prepend its own tag
/// so a signature produced under the old rules can never be mistaken for
/// the new contract. The tag sits at the head of the encoding below.
const SIGNATURE_VERSION: &str = "v2";

/// Domain separator for every digest in a signature. Hashing is
/// domain-separated so the digest of one field can never be replayed as the
/// digest of another (`command` vs `args` vs `env`).
const SIGNATURE_DOMAIN: &str = "kumo.external.mcp-signature";

/// 64-bit lanes concatenated into the 32-byte per-field digest.
const HASH_LANES: u8 = 4;

/// Signature of one agent session's MCP surface, used to validate the
/// persistent ACP cache before reuse (Major-1 + F14 m1/m2):
///
/// - a layout version tag, then the **active** list only — never the raw
///   config (mode is deliberately *not* part of it, m1: a mode change that
///   leaves the same set of servers selected hands the agent the exact same
///   `mcpServers` list, so reusing the live session is correct and an evict
///   would only pay a cold spawn; when a mode change *does* drop a surface
///   server from the active list, the signature changes naturally), and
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
pub(crate) fn computer_signature(active: &[McpServerConfig]) -> String {
    let mut servers: Vec<&McpServerConfig> = active.iter().collect();
    servers.sort_by(|a, b| a.id.cmp(&b.id));
    let mut signature = String::new();
    push_field(&mut signature, SIGNATURE_VERSION);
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

    use super::*;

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
            computer_signature(&active),
            computer_signature(&active.clone())
        );

        let empty_a: Vec<McpServerConfig> = Vec::new();
        let empty_b: Vec<McpServerConfig> = Vec::new();
        assert_eq!(computer_signature(&empty_a), computer_signature(&empty_b));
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
            computer_signature(&off_active),
            computer_signature(&browser_active),
            "toggling the mode alone must not evict"
        );

        // When the mode change does add/remove a surface server, the active
        // list — and therefore the signature — changes naturally.
        let browser = computer(ComputerMode::Browser, &["browser-x"]);
        let with_surface = scope_mcp_configs(&browser, &candidates);
        assert_eq!(ids(&with_surface), vec!["alpha", "browser-x"]);
        assert_ne!(
            computer_signature(&off_active),
            computer_signature(&with_surface)
        );
    }

    #[test]
    fn signature_is_order_insensitive_over_the_active_list() {
        let a = vec![config("alpha", true), config("beta", true)];
        let mut b = a.clone();
        b.reverse();
        assert_eq!(computer_signature(&a), computer_signature(&b));
    }

    #[test]
    fn signature_changes_when_the_active_list_changes() {
        let base = vec![config("alpha", true)];
        let mut added = base.clone();
        added.push(config("beta", true));
        let none: Vec<McpServerConfig> = Vec::new();

        let base_sig = computer_signature(&base);
        assert_ne!(base_sig, computer_signature(&added));
        assert_ne!(base_sig, computer_signature(&none));
        // The `enabled` flag is deliberately not encoded: the active list
        // only ever contains enabled servers (`scope_mcp_configs` filters),
        // and the flag is not part of the ACP `mcpServers` shape handed to
        // the agent, so it cannot change what the session was created with.
        let mut same_shape = base.clone();
        same_shape[0].enabled = false;
        assert_eq!(base_sig, computer_signature(&same_shape));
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

        let base = computer_signature(&plain);
        for changed in [renamed, retargeted, rearged, reenv] {
            assert_ne!(base, computer_signature(&changed));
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

        let signature = computer_signature(&[server.clone()]);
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
            computer_signature(&[server]).len(),
            computer_signature(&[long_secret]).len(),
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
            computer_signature(&[args_only]),
            computer_signature(&[env_only])
        );
    }

    #[test]
    fn signature_cannot_be_confused_by_a_unit_separator_inside_an_id() {
        // MINOR-1: the old U+001F join encoded ["a","b"] and the single
        // id "a\u{1f}b" identically. Length prefixes make them distinct.
        let two_ids = vec![config("a", true), config("b", true)];
        let one_combined_id = vec![config("a\u{1f}b", true)];
        assert_ne!(
            computer_signature(&two_ids),
            computer_signature(&one_combined_id)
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
