//! Provider catalog, defaults, Vault resolution, and Windows-safe CLI binary detection.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kumo_proto::{
    AcpPreset, BotProfile, ProviderAuthKind, ProviderCatalogEntry, ProviderConfig, ProviderKind,
    WireProtocol,
};

use crate::security::Vault;

use super::{AnthropicProvider, ModelProvider, OpenAiCompatProvider};

pub const TOKENHARBOR_OPENAI_BASE_URL: &str = "https://tokenharbor.ai/v1";
pub const TOKENHARBOR_ANTHROPIC_BASE_URL: &str = "https://tokenharbor.ai/anthropic";
pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com/v1";

/// Locate a CLI binary on `PATH` (handling Windows `.exe`/`.cmd`/`.bat` extensions).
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

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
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
pub fn find_first_secret(vault: &Vault, candidates: &[&str]) -> crate::security::SecurityResult<Option<String>> {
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
        ProviderKind::OpenAiCompat => DEFAULT_OPENAI_BASE_URL.to_string(),
        _ => DEFAULT_OPENAI_BASE_URL.to_string(),
    }
}

/// Resolve the Vault secret candidates for a stateless API provider or optional bot override.
pub fn vault_candidates_for_provider(
    provider: ProviderKind,
    bot_id: Option<&str>,
) -> Vec<String> {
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
        ProviderKind::AcpExternal | ProviderKind::Mock => {}
    }
    keys
}

/// Build the live provider catalog summarizing Vault keys and locally installed CLIs.
pub fn build_provider_catalog(vault: &Vault) -> Vec<ProviderCatalogEntry> {
    let has_key = |candidates: &[&str]| -> bool {
        find_first_secret(vault, candidates)
            .ok()
            .flatten()
            .is_some()
    };

    let tokenharbor_has_key = has_key(&["tokenharbor_api_key", "tokenharbor"]);
    let openai_has_key = has_key(&[
        "openai_api_key",
        "openrouter_api_key",
        "deepseek_api_key",
        "openai",
    ]);
    let anthropic_has_key = has_key(&["anthropic_api_key", "anthropic"]);
    let copilot_has_key = has_key(&["github_copilot_token", "github_token"]);

    let opencode_bin = resolve_cli_binary("opencode");
    let agy_bin = resolve_cli_binary("agy");
    let gh_bin = resolve_cli_binary("gh");

    let copilot_detail = if copilot_has_key {
        Some("Official Rust copilot-sdk (Vault token configured)".to_string())
    } else if let Some(gh) = gh_bin {
        Some(format!(
            "Official Rust copilot-sdk (uses Copilot/gh auth: {})",
            gh.display()
        ))
    } else {
        Some("Official Rust copilot-sdk (uses local Copilot login or Vault token)".to_string())
    };

    vec![
        ProviderCatalogEntry {
            id: "token_harbor".to_string(),
            label: "TokenHarbor (API Key)".to_string(),
            provider: ProviderKind::TokenHarbor,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(TOKENHARBOR_OPENAI_BASE_URL.to_string()),
            vault_key_name: Some("tokenharbor_api_key".to_string()),
            has_vault_key: tokenharbor_has_key,
            available: tokenharbor_has_key,
            status_detail: Some(if tokenharbor_has_key {
                "Vault key tokenharbor_api_key configured".to_string()
            } else {
                "Add tokenharbor_api_key (thk_live_...) in Vault".to_string()
            }),
            default_model: Some("deepseek-v4.1-flash:free".to_string()),
        },
        ProviderCatalogEntry {
            id: "acp_opencode".to_string(),
            label: "OpenCode CLI (Free Tier / ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::OpenCode),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            available: opencode_bin.is_some(),
            status_detail: Some(match opencode_bin {
                Some(p) => format!("Detected: {}", p.display()),
                None => "opencode CLI not found on PATH".to_string(),
            }),
            default_model: Some("auto".to_string()),
        },
        ProviderCatalogEntry {
            id: "acp_antigravity".to_string(),
            label: "Antigravity CLI (Gemini / ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::Antigravity),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            available: agy_bin.is_some(),
            status_detail: Some(match agy_bin {
                Some(p) => format!("Detected: {}", p.display()),
                None => "agy CLI not found on PATH".to_string(),
            }),
            default_model: Some("auto".to_string()),
        },
        ProviderCatalogEntry {
            id: "copilot_sdk".to_string(),
            label: "GitHub Copilot (Official Rust SDK)".to_string(),
            provider: ProviderKind::CopilotSdk,
            acp_preset: None,
            auth_kind: ProviderAuthKind::CopilotSdk,
            default_base_url: None,
            vault_key_name: Some("github_copilot_token".to_string()),
            has_vault_key: copilot_has_key,
            available: true,
            status_detail: copilot_detail,
            default_model: Some("auto".to_string()),
        },
        ProviderCatalogEntry {
            id: "open_ai_compat".to_string(),
            label: "OpenAI-Compatible API".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(DEFAULT_OPENAI_BASE_URL.to_string()),
            vault_key_name: Some("openai_api_key".to_string()),
            has_vault_key: openai_has_key,
            available: openai_has_key,
            status_detail: Some(if openai_has_key {
                "Vault key configured".to_string()
            } else {
                "Set openai_api_key in Vault (or use localhost URL)".to_string()
            }),
            default_model: Some("gpt-4o".to_string()),
        },
        ProviderCatalogEntry {
            id: "anthropic".to_string(),
            label: "Anthropic API".to_string(),
            provider: ProviderKind::Anthropic,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(DEFAULT_ANTHROPIC_BASE_URL.to_string()),
            vault_key_name: Some("anthropic_api_key".to_string()),
            has_vault_key: anthropic_has_key,
            available: anthropic_has_key,
            status_detail: Some(if anthropic_has_key {
                "Vault key anthropic_api_key configured".to_string()
            } else {
                "Set anthropic_api_key in Vault".to_string()
            }),
            default_model: Some("claude-sonnet-4-20250514".to_string()),
        },
        ProviderCatalogEntry {
            id: "mock".to_string(),
            label: "Mock Provider (Testing)".to_string(),
            provider: ProviderKind::Mock,
            acp_preset: None,
            auth_kind: ProviderAuthKind::None,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            available: true,
            status_detail: Some("Deterministic offline test provider".to_string()),
            default_model: Some("mock-default".to_string()),
        },
    ]
}

/// Resolve a `BotProfile` into a stateless `ModelProvider` if it uses HTTP/Mock inference.
pub fn is_external_provider(kind: ProviderKind) -> bool {
    matches!(kind, ProviderKind::AcpExternal | ProviderKind::CopilotSdk)
}

#[allow(dead_code)]
fn _assert_bot_profile_usable(_b: &BotProfile) {}
