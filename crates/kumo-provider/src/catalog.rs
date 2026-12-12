//! Provider catalog, defaults, Vault resolution, and Windows-safe CLI binary detection.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kumo_proto::{BotProfile, ProviderConfig, ProviderKind, WireProtocol};

use kumo_security::Vault;

use super::{AnthropicProvider, ModelProvider, OpenAiCompatProvider};

mod build;
mod context_window;
#[cfg(test)]
mod context_window_tests;

pub use build::build_provider_catalog;
pub use context_window::{context_window_for, resolve_context_window};

pub const TOKENHARBOR_OPENAI_BASE_URL: &str = "https://tokenharbor.ai/v1";
pub const TOKENHARBOR_ANTHROPIC_BASE_URL: &str = "https://tokenharbor.ai/anthropic";
pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
pub const XAI_GROK_BASE_URL: &str = "https://api.x.ai/v1";
pub const KILOCODE_BASE_URL: &str = "https://ai-gateway.kilo.ai/api/v1";
pub const CLINE_API_BASE_URL: &str = "https://api.cline.bot/api/v1";
pub const COMMANDCODE_API_BASE_URL: &str = "https://api.commandcode.ai/provider/v1";
pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com/v1";

/// Per-user dir from an env value, unless the value is blank.
///
/// Blank-or-whitespace env vars (stripped service environments) must not
/// produce relative fallback dirs resolved against the daemon's cwd
/// (m4). The emptiness check trims, but an accepted value is used as-is.
fn env_dir_if_non_blank(value: &std::ffi::OsStr) -> Option<PathBuf> {
    let blank = value
        .to_str()
        .map(|s| s.trim().is_empty())
        .unwrap_or_else(|| value.is_empty());
    if blank {
        return None;
    }
    Some(PathBuf::from(value))
}

#[cfg(windows)]
fn appdata_npm_dir(app_data: &std::ffi::OsStr) -> Option<PathBuf> {
    env_dir_if_non_blank(app_data).map(|dir| dir.join("npm"))
}

/// Well-known per-user binary directories that installers target.
///
/// User-level installers (`agy`, `cargo install`, `pipx`, …) write into one of
/// these instead of `/usr/local/bin`, and a daemon started from a service
/// manager often has a `PATH` that predates them. Checking them explicitly keeps
/// a freshly installed CLI reachable without forcing the user to restart the
/// daemon with a new environment.
fn fallback_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME").and_then(|v| env_dir_if_non_blank(&v)) {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
        dirs.push(home.join(".bun").join("bin"));
    }
    #[cfg(target_os = "macos")]
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    // The Antigravity PowerShell installer drops `agy` here and only sometimes
    // extends PATH; a daemon started before the install would miss it.
    // npm global installs (cline, kilo, command-code, codex, ...) land
    // in %APPDATA%\npm; a daemon started outside an updated shell PATH
    // cannot resolve those CLIs without this fallback (live smoke:
    // installs worked once the directory was added to PATH).
    #[cfg(windows)]
    if let Some(app_data) = std::env::var_os("APPDATA") {
        if let Some(npm_dir) = appdata_npm_dir(&app_data) {
            dirs.push(npm_dir);
        }
    }
    // Windows installers drop `grok` into %USERPROFILE%\.grok\bin and
    // `cursor-agent` into %LOCALAPPDATA%\cursor-agent (B1); neither updates
    // the PATH of an already-running daemon, which keeps the environment it
    // started with, so both dirs are checked explicitly. Linux/macOS need
    // no grok entry: the HOME-gated ~/.local/bin above already covers the
    // grok installer target there.
    #[cfg(windows)]
    if let Some(user_profile) =
        std::env::var_os("USERPROFILE").and_then(|v| env_dir_if_non_blank(&v))
    {
        dirs.push(user_profile.join(".grok").join("bin"));
    }
    #[cfg(windows)]
    if let Some(local_app_data) =
        std::env::var_os("LOCALAPPDATA").and_then(|v| env_dir_if_non_blank(&v))
    {
        dirs.push(local_app_data.join("agy").join("bin"));
        dirs.push(local_app_data.join("cursor-agent"));
    }
    dirs
}

/// Locate a CLI binary on `PATH` (handling Windows `.exe`/`.cmd`/`.bat` extensions).
///
/// Falls back to well-known per-user install directories, because user-level
/// installers frequently target a directory the daemon's `PATH` does not carry.
pub fn resolve_cli_binary(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    let direct = Path::new(trimmed);
    if direct.components().count() > 1 || direct.is_absolute() {
        #[cfg(windows)]
        if direct.extension().is_none() {
            // Prefer runnable siblings (M5/MINOR-9): npm installs leave an
            // extensionless shim next to `codex.cmd`, and CreateProcess
            // cannot execute the shim — picking it first made every probe
            // report "missing" for a working CLI.
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = direct.with_extension(ext);
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
        if direct.is_file() {
            return Some(direct.to_path_buf());
        }
        return None;
    }

    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path_var| std::env::split_paths(&path_var).collect())
        .unwrap_or_default();
    for fallback in fallback_bin_dirs() {
        if !dirs.contains(&fallback) {
            dirs.push(fallback);
        }
    }

    for dir in dirs {
        #[cfg(windows)]
        if Path::new(trimmed).extension().is_none() {
            // Same runnable-sibling preference as the direct path (M5).
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{trimmed}.{ext}"));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
        let candidate = dir.join(trimmed);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Find the first non-empty secret in the Vault matching `candidates`.
pub fn find_first_secret(
    vault: &Vault,
    candidates: &[&str],
) -> kumo_security::SecurityResult<Option<String>> {
    for key in candidates {
        if let Some(val) = vault.get_secret(key)? {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                // Trim at this single read point (m3): a pasted leading or
                // trailing space must not turn the chat path into a 401
                // while the model-list path (which trims separately) works.
                return Ok(Some(trimmed.to_string()));
            }
        }
    }
    Ok(None)
}

/// Resolve TokenHarbor `ModelProvider` using OpenAI-compat (`/v1`) or Anthropic (`/anthropic`) wire protocol.
pub fn build_tokenharbor_provider(
    api_key: String,
    base_url: Option<&str>,
    provider_config: Option<&ProviderConfig>,
) -> Arc<dyn ModelProvider> {
    let wire = provider_config
        .and_then(|c| c.wire_protocol)
        .unwrap_or(WireProtocol::OpenAi);

    match wire {
        WireProtocol::Anthropic => {
            let url = base_url
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .unwrap_or(TOKENHARBOR_ANTHROPIC_BASE_URL)
                .to_string();
            Arc::new(
                AnthropicProvider::new(api_key, Some(url))
                    .with_kind(ProviderKind::TokenHarbor)
                    .with_name("tokenharbor"),
            )
        }
        WireProtocol::OpenAi => {
            let url = base_url
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .unwrap_or(TOKENHARBOR_OPENAI_BASE_URL)
                .to_string();
            Arc::new(
                OpenAiCompatProvider::new(api_key, Some(url))
                    .with_kind(ProviderKind::TokenHarbor)
                    .with_name("tokenharbor"),
            )
        }
    }
}

/// Effective base URL for an OpenAI-compatible HTTP model listing call.
pub fn resolve_models_base_url(provider: ProviderKind, custom_base_url: Option<&str>) -> String {
    if let Some(url) = custom_base_url.map(str::trim).filter(|u| !u.is_empty()) {
        return url.trim_end_matches('/').to_string();
    }
    match provider {
        ProviderKind::TokenHarbor => TOKENHARBOR_OPENAI_BASE_URL.to_string(),
        ProviderKind::Anthropic => DEFAULT_ANTHROPIC_BASE_URL.to_string(),
        ProviderKind::OpenAiCompat => DEFAULT_OPENAI_BASE_URL.to_string(),
        _ => DEFAULT_OPENAI_BASE_URL.to_string(),
    }
}

/// Prepend the bot-scoped override key when `bot_id` is set. Shared by every
/// candidate list so the override always stays first.
fn push_bot_scoped_key(keys: &mut Vec<String>, bot_id: Option<&str>) {
    if let Some(id) = bot_id.map(str::trim).filter(|s| !s.is_empty()) {
        keys.push(format!("bot_{id}"));
    }
}

/// Resolve the Vault secret candidates for a stateless API provider or optional bot override.
///
/// For `ProviderKind::OpenAiCompat` prefer [`vault_candidates_for_openai_base`]
/// when the effective base URL is known: this kind-level list tries every
/// OpenAI-compatible rail's key in turn, which must never decide where a
/// bearer goes (B2).
pub fn vault_candidates_for_provider(provider: ProviderKind, bot_id: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    push_bot_scoped_key(&mut keys, bot_id);
    match provider {
        ProviderKind::TokenHarbor => {
            keys.push("tokenharbor_api_key".into());
            keys.push("tokenharbor".into());
        }
        ProviderKind::OpenAiCompat => {
            keys.push("openai_api_key".into());
            keys.push("openrouter_api_key".into());
            keys.push("kilocode_api_key".into());
            keys.push("cline_api_key".into());
            keys.push("commandcode_api_key".into());
            keys.push("xai_api_key".into());
            keys.push("deepseek_api_key".into());
            keys.push("openai".into());
        }
        ProviderKind::Anthropic => {
            keys.push("anthropic_api_key".into());
            keys.push("anthropic".into());
        }
        ProviderKind::CopilotSdk => {
            keys.push("github_copilot_token".into());
            keys.push("github_token".into());
        }
        // Codex keeps its credential in its own auth store (ADR 0006):
        // the Vault never holds a Codex token.
        ProviderKind::CodexAppServer => {}
        ProviderKind::AcpExternal => {}
    }
    keys
}

/// The Vault key that owns the API rail a base URL points at (B2), with the
/// rail's legacy key-name aliases.
///
/// Matched by host, case-insensitively and scheme/port-insensitively —
/// the same host-based matching the Cline header and CommandCode rail
/// identification use: an `http://` or `:443` variant that missed an
/// exact-match table would silently fall back to the wrong rail's key and
/// leak it. `None` = a user-chosen custom endpoint outside every known rail
/// host.
fn openai_rail_keys_for_base(base_url: &str) -> Option<(&'static str, &'static [&'static str])> {
    let host = reqwest::Url::parse(base_url.trim())
        .ok()?
        .host_str()?
        .to_ascii_lowercase();
    Some(match host.as_str() {
        "api.openai.com" => ("openai_api_key", &["openai"]),
        "tokenharbor.ai" => ("tokenharbor_api_key", &["tokenharbor"]),
        "openrouter.ai" => ("openrouter_api_key", &[]),
        "ai-gateway.kilo.ai" => ("kilocode_api_key", &[]),
        "api.x.ai" => ("xai_api_key", &[]),
        "api.cline.bot" => ("cline_api_key", &[]),
        "api.commandcode.ai" => ("commandcode_api_key", &[]),
        _ => return None,
    })
}

/// The Vault key that owns the API rail `base_url` points at, or `None` when
/// the base points outside every known rail host. The single place that
/// decides which credential may travel with which base URL (B2).
pub fn vault_key_for_openai_base(base_url: &str) -> Option<&'static str> {
    openai_rail_keys_for_base(base_url).map(|(key, _)| key)
}

/// Vault secret candidates for an OpenAI-compatible call to the effective
/// `base_url` (B2): a rail's key is only ever a candidate for its own API
/// host, so `openai_api_key` can no longer be the bearer for an OpenRouter
/// request or `cline_api_key` for the OpenAI API. `bot_{id}` stays first
/// (bot-scoped override). A custom host outside every known rail keeps the
/// historical generic OpenAI-compatible keys — the pre-catalog behavior for
/// hand-typed base URLs.
pub fn vault_candidates_for_openai_base(base_url: &str, bot_id: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    push_bot_scoped_key(&mut keys, bot_id);
    match openai_rail_keys_for_base(base_url) {
        Some((key, aliases)) => {
            keys.push(key.into());
            keys.extend(aliases.iter().map(|alias| (*alias).into()));
        }
        None => {
            keys.push("openai_api_key".into());
            keys.push("openai".into());
            keys.push("deepseek_api_key".into());
        }
    }
    keys
}

/// Resolve a `BotProfile` into a stateless `ModelProvider` if it uses HTTP inference.
pub fn is_external_provider(kind: ProviderKind) -> bool {
    matches!(
        kind,
        ProviderKind::AcpExternal | ProviderKind::CopilotSdk | ProviderKind::CodexAppServer
    )
}

#[allow(dead_code)]
fn _assert_bot_profile_usable(_b: &BotProfile) {}

#[cfg(all(test, windows))]
mod fallback_tests {
    use super::appdata_npm_dir;
    use std::path::Path;

    #[test]
    fn appdata_npm_dir_joins_npm_under_roaming() {
        let dir = appdata_npm_dir(std::ffi::OsStr::new(r"C:\Users\x\AppData\Roaming"))
            .expect("non-empty APPDATA yields the npm dir");
        assert!(dir.ends_with(Path::new("Roaming").join("npm")));
    }

    #[test]
    fn appdata_npm_dir_rejects_empty_appdata() {
        assert!(appdata_npm_dir(std::ffi::OsStr::new("")).is_none());
    }
}

#[cfg(all(test, windows))]
mod cli_resolve_tests {
    use super::resolve_cli_binary;

    #[test]
    fn absolute_extensionless_command_prefers_runnable_siblings() {
        // M5/MINOR-9 regression: the npm shim layout (an extensionless
        // `codex` file next to `codex.cmd`) must resolve to the runnable
        // .cmd, not to the shim CreateProcess cannot execute — the probe
        // otherwise silently reports "missing" for a working CLI.
        let dir = std::env::temp_dir().join(format!("kumo-cli-resolve-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir created");
        let shim = dir.join("kumotestprobe");
        std::fs::write(&shim, "not an executable").expect("shim written");
        let cmd = dir.join("kumotestprobe.cmd");
        std::fs::write(&cmd, "@echo off\r\nexit /b 0\r\n").expect("cmd sibling written");

        let resolved = resolve_cli_binary(shim.to_str().expect("utf-8 temp path"))
            .expect("runnable sibling resolves");
        assert_eq!(resolved, cmd);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod vault_base_tests {
    use super::*;
    use kumo_proto::SetVaultKeyRequest;

    #[test]
    fn known_rail_hosts_map_to_their_own_key() {
        assert_eq!(
            vault_key_for_openai_base("https://api.openai.com/v1"),
            Some("openai_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("https://openrouter.ai/api/v1"),
            Some("openrouter_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("https://ai-gateway.kilo.ai/api/v1"),
            Some("kilocode_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("https://api.cline.bot/api/v1"),
            Some("cline_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("https://api.commandcode.ai/provider/v1"),
            Some("commandcode_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("https://api.x.ai/v1"),
            Some("xai_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("https://tokenharbor.ai/v1"),
            Some("tokenharbor_api_key")
        );
    }

    #[test]
    fn rail_mapping_tolerates_scheme_port_case_and_slash_variants() {
        // Key selection must be host-based: an exact-URL table (the M4
        // shape) would miss these variants and fall back to the wrong
        // rail's key.
        assert_eq!(
            vault_key_for_openai_base(" HTTP://API.OPENAI.COM:443/v1/ "),
            Some("openai_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("https://OpenRouter.AI/api/v1"),
            Some("openrouter_api_key")
        );
        assert_eq!(
            vault_key_for_openai_base("http://api.cline.bot:443/api/v1"),
            Some("cline_api_key")
        );
    }

    #[test]
    fn a_rails_candidates_never_include_another_rails_key() {
        // B2 bearer-leak regression: whichever rail the base points at, no
        // foreign rail's key may appear in the candidate list, so the wrong
        // provider can never receive the bearer.
        for (base, own_key) in [
            ("https://api.openai.com/v1", "openai_api_key"),
            ("https://openrouter.ai/api/v1", "openrouter_api_key"),
            ("https://ai-gateway.kilo.ai/api/v1", "kilocode_api_key"),
            ("https://api.cline.bot/api/v1", "cline_api_key"),
            (
                "https://api.commandcode.ai/provider/v1",
                "commandcode_api_key",
            ),
            ("https://api.x.ai/v1", "xai_api_key"),
        ] {
            let candidates = vault_candidates_for_openai_base(base, None);
            assert_eq!(
                candidates.first().map(String::as_str),
                Some(own_key),
                "base {base}"
            );
        }
        let openrouter = vault_candidates_for_openai_base("https://openrouter.ai/api/v1", None);
        assert!(
            !openrouter
                .iter()
                .any(|k| k == "openai_api_key" || k == "openai"),
            "OpenAI keys must not ride along to OpenRouter: {openrouter:?}"
        );
        let openai = vault_candidates_for_openai_base("https://api.openai.com/v1", None);
        assert!(
            !openai.iter().any(|k| k == "openrouter_api_key"
                || k == "cline_api_key"
                || k == "kilocode_api_key"),
            "rail keys must not ride along to OpenAI: {openai:?}"
        );
    }

    #[test]
    fn bot_scoped_key_stays_first_and_custom_bases_keep_the_generic_bucket() {
        let scoped = vault_candidates_for_openai_base("https://api.cline.bot/api/v1", Some(" b7 "));
        assert_eq!(scoped.first().map(String::as_str), Some("bot_b7"));
        assert_eq!(scoped.get(1).map(String::as_str), Some("cline_api_key"));

        let custom = vault_candidates_for_openai_base("https://llm.example.internal/v1", None);
        assert_eq!(
            custom,
            vec![
                "openai_api_key".to_string(),
                "openai".to_string(),
                "deepseek_api_key".to_string(),
            ]
        );
    }

    #[test]
    fn vault_selection_sends_no_bearer_key_across_rails() {
        // The live chain is resolve base -> candidates -> find_first_secret
        // -> Bearer. With only a Cline key stored, the OpenAI base must
        // select nothing (a cross-provider bearer becomes impossible),
        // while the Cline base selects exactly that key.
        let dir = std::env::temp_dir().join(format!("kumo-catalog-test-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(dir.join("vault.json"), None).expect("test vault opens");
        vault
            .set_secret(SetVaultKeyRequest {
                key_name: "cline_api_key".to_string(),
                secret_value: "sk-cline-test".to_string(),
                provider_hint: None,
            })
            .expect("secret stored");

        let for_openai = {
            let candidates = vault_candidates_for_openai_base("https://api.openai.com/v1", None);
            let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            find_first_secret(&vault, &refs).expect("vault read")
        };
        assert!(
            for_openai.is_none(),
            "OpenAI base must not see the Cline key, got {for_openai:?}"
        );

        let for_cline = {
            let candidates = vault_candidates_for_openai_base("https://api.cline.bot/api/v1", None);
            let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
            find_first_secret(&vault, &refs).expect("vault read")
        };
        assert_eq!(for_cline.as_deref(), Some("sk-cline-test"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn catalog_ids_are_unique_and_acp_presets_do_not_collide() {
        // m5: the card list is hand-maintained; a copy-pasted duplicate id
        // silently wins the UI's id-keyed maps, and a duplicate ACP preset
        // doubles the same rail in the header picker. Lock both.
        let dir = std::env::temp_dir().join(format!("kumo-catalog-ids-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(dir.join("vault.json"), None).expect("test vault opens");
        let entries = build_provider_catalog(&vault).await;
        assert!(!entries.is_empty(), "catalog builds");

        let mut ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        let id_count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), id_count, "duplicate catalog ids: {ids:?}");

        let mut acp_pairs: Vec<String> = entries
            .iter()
            .filter(|e| e.provider == ProviderKind::AcpExternal)
            .map(|e| format!("{:?}/{:?}", e.provider, e.acp_preset))
            .collect();
        let pair_count = acp_pairs.len();
        acp_pairs.sort();
        acp_pairs.dedup();
        assert_eq!(
            acp_pairs.len(),
            pair_count,
            "ACP (provider, preset) collision: {acp_pairs:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
