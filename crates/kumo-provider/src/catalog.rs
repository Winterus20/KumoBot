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
pub const KILOCODE_BASE_URL: &str = "https://ai-gateway.kilo.ai/api/v1";
pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com/v1";

/// Well-known per-user binary directories that installers target.
///
/// User-level installers (`agy`, `cargo install`, `pipx`, …) write into one of
/// these instead of `/usr/local/bin`, and a daemon started from a service
/// manager often has a `PATH` that predates them. Checking them explicitly keeps
/// a freshly installed CLI reachable without forcing the user to restart the
/// daemon with a new environment.
fn fallback_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
        dirs.push(home.join(".bun").join("bin"));
    }
    #[cfg(target_os = "macos")]
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    // The Antigravity PowerShell installer drops `agy` here and only sometimes
    // extends PATH; a daemon started before the install would miss it.
    #[cfg(windows)]
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local_app_data)
                .join("agy")
                .join("bin"),
        );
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
        if direct.is_file() {
            return Some(direct.to_path_buf());
        }
        #[cfg(windows)]
        if direct.extension().is_none() {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = direct.with_extension(ext);
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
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
        let candidate = dir.join(trimmed);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        if candidate.extension().is_none() {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{trimmed}.{ext}"));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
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
            if !val.trim().is_empty() {
                return Ok(Some(val));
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

/// Resolve the Vault secret candidates for a stateless API provider or optional bot override.
pub fn vault_candidates_for_provider(provider: ProviderKind, bot_id: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(id) = bot_id.map(str::trim).filter(|s| !s.is_empty()) {
        keys.push(format!("bot_{id}"));
    }
    match provider {
        ProviderKind::TokenHarbor => {
            keys.push("tokenharbor_api_key".into());
            keys.push("tokenharbor".into());
        }
        ProviderKind::OpenAiCompat => {
            keys.push("openai_api_key".into());
            keys.push("openrouter_api_key".into());
            keys.push("kilocode_api_key".into());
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
        ProviderKind::AcpExternal => {}
    }
    keys
}


/// Resolve a `BotProfile` into a stateless `ModelProvider` if it uses HTTP inference.
pub fn is_external_provider(kind: ProviderKind) -> bool {
    matches!(kind, ProviderKind::AcpExternal | ProviderKind::CopilotSdk)
}

#[allow(dead_code)]
fn _assert_bot_profile_usable(_b: &BotProfile) {}
