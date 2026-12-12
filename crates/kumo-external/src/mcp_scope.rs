//! Per-bot scoping for ACP `mcpServers` passthrough (Faz A computer-use).
//!
//! This module is the pure selection logic; `manager` wires it into the
//! `session/new` / `session/load` params. The production mode + allowlist
//! authority is `McpManager::enabled_configs_for_bot(&ComputerConfig)`
//! (kumo-mcp, single authority): [`scope_mcp_configs`] runs afterwards as
//! a defence-in-depth layer only. It narrows the client-provided
//! passthrough list handed to the agent; the agent's own MCP config (its
//! local files/settings) is outside this contract and is not governed
//! here.

use std::collections::HashSet;

use kumo_proto::{ComputerConfig, ComputerMode, McpServerConfig};

/// Defence-in-depth narrowing of the client-provided `mcpServers`
/// passthrough list for an ACP session under this computer config:
/// keeps only enabled servers whose **id** (never display name) is in
/// `computer.mcp_servers`, and nothing while the mode is `Off`. This
/// bounds only the list KumoBot hands the agent; the agent's own MCP
/// config is outside this contract.
///
/// Ordering contract: candidate order is preserved as given. In
/// production the candidates arrive id-sorted
/// (`McpManager::enabled_configs` / `enabled_configs_for_bot` sort by
/// id), so the production result is id-sorted too.
pub(crate) fn scope_mcp_configs(
    computer: &ComputerConfig,
    candidates: &[McpServerConfig],
) -> Vec<McpServerConfig> {
    // Positive exhaustive matching (no wildcard): a future mode must
    // fail compilation here rather than silently inherit a surface.
    let computer_off = match computer.mode {
        ComputerMode::Off => true,
        ComputerMode::Browser | ComputerMode::Computer | ComputerMode::Vm => false,
    };
    filter_scoped_configs(computer_off, &computer.mcp_servers, candidates)
}

/// Order-insensitive signature of a computer config's MCP surface:
/// the mode plus the allowlist treated as a *set* of server ids
/// (sorted copy, duplicates collapsed), so two allowlists naming the
/// same ids in a different order yield the same signature while
/// adding/removing an id or changing the mode yields a different one.
/// Pure; used to validate the persistent ACP cache before reuse.
pub(crate) fn computer_signature(computer: &ComputerConfig) -> String {
    let mode = match computer.mode {
        ComputerMode::Off => "off",
        ComputerMode::Browser => "browser",
        ComputerMode::Computer => "computer",
        ComputerMode::Vm => "vm",
    };
    let mut ids: Vec<&str> = computer.mcp_servers.iter().map(String::as_str).collect();
    ids.sort_unstable();
    ids.dedup();
    let capacity = mode.len() + ids.iter().map(|id| id.len() + 1).sum::<usize>();
    let mut signature = String::with_capacity(capacity);
    signature.push_str(mode);
    for id in ids {
        signature.push('\u{1f}');
        signature.push_str(id);
    }
    signature
}

fn filter_scoped_configs(
    computer_off: bool,
    allowlist: &[String],
    candidates: &[McpServerConfig],
) -> Vec<McpServerConfig> {
    if computer_off || allowlist.is_empty() {
        return Vec::new();
    }
    let allowed: HashSet<&str> = allowlist.iter().map(String::as_str).collect();
    candidates
        .iter()
        .filter(|config| config.enabled && allowed.contains(config.id.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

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

    fn ids(configs: &[McpServerConfig]) -> Vec<&str> {
        configs.iter().map(|c| c.id.as_str()).collect()
    }

    #[test]
    fn mode_off_returns_empty_even_with_allowlist_match() {
        let allowlist = vec!["alpha".to_string(), "beta".to_string()];
        assert!(filter_scoped_configs(true, &allowlist, &candidates()).is_empty());
    }

    #[test]
    fn empty_allowlist_returns_empty_when_mode_is_on() {
        assert!(filter_scoped_configs(false, &[], &candidates()).is_empty());
    }

    #[test]
    fn allowlist_partial_match_selects_only_named_servers() {
        let allowlist = vec!["beta".to_string()];
        let selected = filter_scoped_configs(false, &allowlist, &candidates());
        assert_eq!(ids(&selected), vec!["beta"]);
    }

    #[test]
    fn disabled_server_is_excluded_even_when_allowlisted() {
        let allowlist = vec!["alpha".to_string(), "gamma".to_string()];
        let selected = filter_scoped_configs(false, &allowlist, &candidates());
        assert_eq!(ids(&selected), vec!["alpha"]);
    }

    #[test]
    fn unknown_allowlist_id_is_ignored() {
        let allowlist = vec!["no-such-server".to_string(), "alpha".to_string()];
        let selected = filter_scoped_configs(false, &allowlist, &candidates());
        assert_eq!(ids(&selected), vec!["alpha"]);
    }

    #[test]
    fn scope_mcp_configs_off_mode_returns_empty() {
        let computer = ComputerConfig {
            mode: ComputerMode::Off,
            mcp_servers: vec!["alpha".to_string()],
            ..Default::default()
        };
        assert!(scope_mcp_configs(&computer, &candidates()).is_empty());
    }

    #[test]
    fn scope_mcp_configs_on_mode_applies_allowlist() {
        let computer = ComputerConfig {
            mode: ComputerMode::Browser,
            mcp_servers: vec!["beta".to_string(), "gamma".to_string()],
            ..Default::default()
        };
        let selected = scope_mcp_configs(&computer, &candidates());
        assert_eq!(ids(&selected), vec!["beta"]);
    }

    #[test]
    fn candidate_order_is_preserved() {
        let allowlist = vec!["beta".to_string(), "alpha".to_string()];
        let selected = filter_scoped_configs(false, &allowlist, &candidates());
        assert_eq!(ids(&selected), vec!["alpha", "beta"]);
    }

    fn computer(mode: ComputerMode, mcp_servers: &[&str]) -> ComputerConfig {
        ComputerConfig {
            mode,
            mcp_servers: mcp_servers.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn scope_mcp_configs_computer_mode_applies_allowlist() {
        let computer = computer(ComputerMode::Computer, &["beta", "gamma"]);
        let selected = scope_mcp_configs(&computer, &candidates());
        assert_eq!(ids(&selected), vec!["beta"]);
    }

    #[test]
    fn scope_mcp_configs_vm_mode_applies_allowlist() {
        let computer = computer(ComputerMode::Vm, &["beta", "gamma"]);
        let selected = scope_mcp_configs(&computer, &candidates());
        assert_eq!(ids(&selected), vec!["beta"]);
    }

    #[test]
    fn allowlist_entry_matching_display_name_does_not_select() {
        // `config("alpha", ..)` has id "alpha" and name "name-alpha":
        // the allowlist names ids, so the display name must not match.
        let computer = computer(ComputerMode::Browser, &["name-alpha"]);
        assert!(scope_mcp_configs(&computer, &candidates()).is_empty());
    }

    #[test]
    fn signature_same_set_different_order_matches() {
        let a = computer(ComputerMode::Browser, &["alpha", "beta"]);
        let b = computer(ComputerMode::Browser, &["beta", "alpha"]);
        assert_eq!(computer_signature(&a), computer_signature(&b));

        // Duplicates collapse: the allowlist is a set of ids.
        let c = computer(ComputerMode::Browser, &["beta", "alpha", "alpha"]);
        assert_eq!(computer_signature(&a), computer_signature(&c));
    }

    #[test]
    fn signature_changes_when_allowlist_element_added_or_removed() {
        let base = computer(ComputerMode::Browser, &["alpha", "beta"]);
        let added = computer(ComputerMode::Browser, &["alpha", "beta", "gamma"]);
        let removed = computer(ComputerMode::Browser, &["alpha"]);
        let base_sig = computer_signature(&base);
        assert_ne!(base_sig, computer_signature(&added));
        assert_ne!(base_sig, computer_signature(&removed));
    }

    #[test]
    fn signature_changes_with_mode() {
        let allowlist = &["alpha", "beta"];
        let browser = computer_signature(&computer(ComputerMode::Browser, allowlist));
        let computer_mode =
            computer_signature(&computer(ComputerMode::Computer, allowlist));
        let vm = computer_signature(&computer(ComputerMode::Vm, allowlist));
        let off = computer_signature(&computer(ComputerMode::Off, allowlist));
        assert_ne!(browser, computer_mode);
        assert_ne!(browser, vm);
        assert_ne!(browser, off);
    }

    #[tokio::test]
    async fn production_composition_off_mode_yields_empty() {
        // The exact production wiring: candidates come from the single
        // authority in kumo-mcp, then the defence-in-depth scope runs.
        // The command is deliberately unspawnable: `enabled_configs_*`
        // reports user intent regardless of connection outcome.
        let manager = kumo_mcp::McpManager::new();
        let mut server = config("alpha", true);
        server.command = "kumo-mcp-test-no-such-binary".to_string();
        manager.add_or_update_server(server).await;

        let computer = computer(ComputerMode::Off, &["alpha"]);
        let candidates = manager.enabled_configs_for_bot(&computer).await;
        assert!(scope_mcp_configs(&computer, &candidates).is_empty());
    }
}
