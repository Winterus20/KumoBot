//! Provider catalog, defaults, Vault resolution, and Windows-safe CLI binary detection.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kumo_proto::{
    AcpPreset, BotProfile, ProviderAuthKind, ProviderCatalogEntry, ProviderConfig, ProviderKind,
    ProviderSetupStep, WireProtocol,
};

use super::auth_probe::{
    antigravity_signed_in, cli_version, github_cli_signed_in_user, opencode_lists_models,
};
use super::install::{latest_cli_version, version_is_newer};

use kumo_security::Vault;

use super::{AnthropicProvider, ModelProvider, OpenAiCompatProvider};

pub const TOKENHARBOR_OPENAI_BASE_URL: &str = "https://tokenharbor.ai/v1";
pub const TOKENHARBOR_ANTHROPIC_BASE_URL: &str = "https://tokenharbor.ai/anthropic";
pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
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

/// Build the live provider catalog summarizing Vault keys and locally installed CLIs.
///
/// Async because enriching installed CLIs with their newest upstream
/// version may check the network (cached for an hour in the install module).
pub async fn build_provider_catalog(vault: &Vault) -> Vec<ProviderCatalogEntry> {
    let has_key = |candidates: &[&str]| -> bool {
        find_first_secret(vault, candidates)
            .ok()
            .flatten()
            .is_some()
    };
    // Masked previews are metadata persisted at save time (never the
    // secret itself); list_keys reads them without decrypting values.
    let masked_preview_for = |candidates: &[&str]| -> Option<String> {
        let keys = vault.list_keys().ok()?;
        candidates
            .iter()
            .find_map(|name| keys.iter().find(|key| key.key_name == *name))
            .map(|key| key.masked_preview.clone())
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

    // The probes below spawn external CLIs (`gh auth status` ~1 s, `opencode
    // --version`/`models` a few hundred ms, `agy` more) and the upstream
    // version check is a network call. Run them off the async runtime and
    // concurrently, so the first catalog build after a daemon start costs the
    // slowest probe instead of their sum. Everything downstream reads the
    // same cached answers.
    let probes = tokio::task::spawn_blocking(|| {
        (
            github_cli_signed_in_user(),
            cli_version("opencode"),
            opencode_lists_models(),
            antigravity_signed_in(),
        )
    });
    let warm_versions = async {
        latest_cli_version("acp_opencode").await;
        latest_cli_version("acp_antigravity").await;
    };
    let _ = tokio::join!(probes, warm_versions);

    let opencode_bin = resolve_cli_binary("opencode");
    let agy_bin = resolve_cli_binary("agy");
    let gh_bin = resolve_cli_binary("gh");
    // Zen and Go share one OpenCode console API key; it lives in the Vault
    // and is injected as OPENCODE_API_KEY into opencode processes.
    let opencode_has_vault_key = has_key(&["opencode_api_key"]);
    let opencode_cli_version = cli_version("opencode");
    let opencode_detail = match (&opencode_bin, &opencode_cli_version) {
        (Some(path), Some(version)) => format!(
            "Detected: {} (opencode {version}) - ready on the free tier, no sign-in required",
            path.display()
        ),
        (Some(path), None) => format!(
            "Detected: {} - ready on the free tier, no sign-in required",
            path.display()
        ),
        (None, _) => "opencode CLI not found on PATH".to_string(),
    };

    // Copilot's runtime is compiled into the daemon, so there is nothing to
    // install; what it needs is a credential. Detect every case we can see
    // without a network call, most automatic first: a Vault token, a GitHub
    // token in the environment (the SDK checks COPILOT_GITHUB_TOKEN, then
    // GH_TOKEN, then GITHUB_TOKEN), or an existing gh CLI sign-in whose
    // token is not an installation token. The login flow re-validates any
    // of these against the Copilot token exchange before trusting it.
    let copilot_env_token = ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|k| {
            std::env::var(k)
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
        });
    let copilot_gh_user = github_cli_signed_in_user();

    let copilot_detail = if copilot_has_key {
        Some("Official Rust copilot-sdk (Vault token configured)".to_string())
    } else if copilot_env_token {
        Some("Official Rust copilot-sdk (GitHub token in environment)".to_string())
    } else if let Some(user) = copilot_gh_user.as_ref() {
        Some(format!(
            "Official Rust copilot-sdk (GitHub CLI signed in as {user}; Copilot reuses that sign-in)"
        ))
    } else if let Some(gh) = gh_bin.as_ref() {
        Some(format!(
            "Official Rust copilot-sdk — sign in with GitHub in one click, no token to copy (gh: {})",
            gh.display()
        ))
    } else {
        Some(
            "Official Rust copilot-sdk — sign in with GitHub in one click, no token to copy"
                .to_string(),
        )
    };

    // Copilot's runtime needs a credential, not a download: it is linked into the
    // daemon. A resolvable gh binary alone is *not* proof of a usable credential
    // (it may hold an installation token Copilot rejects), but a signed-in gh
    // account with a user token is: github_cli_signed_in_user rejects ghs_ tokens.
    // Otherwise the UI offers GitHub device sign-in instead of a token paste.
    let copilot_needs_auth = !copilot_has_key && !copilot_env_token && copilot_gh_user.is_none();

    let entries = vec![
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "token_harbor".to_string(),
            label: "TokenHarbor (API Key)".to_string(),
            provider: ProviderKind::TokenHarbor,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(TOKENHARBOR_OPENAI_BASE_URL.to_string()),
            vault_key_name: Some("tokenharbor_api_key".to_string()),
            has_vault_key: tokenharbor_has_key,
            vault_key_masked_preview: masked_preview_for(&["tokenharbor_api_key", "tokenharbor"]),
            available: tokenharbor_has_key,
            status_detail: Some(if tokenharbor_has_key {
                "Vault key tokenharbor_api_key configured".to_string()
            } else {
                "Add tokenharbor_api_key (thk_live_...) in Vault".to_string()
            }),
            default_model: Some("deepseek-v4.1-flash:free".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "acp_opencode".to_string(),
            label: "OpenCode CLI (Free Tier / ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::OpenCode),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: Some("opencode_api_key".to_string()),
            has_vault_key: opencode_has_vault_key,
            vault_key_masked_preview: masked_preview_for(&["opencode_api_key"]),
            available: opencode_bin.is_some(),
            status_detail: Some(opencode_detail),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: opencode_cli_version.clone(),
            latest_cli_version: None,
            update_available: false,
            update_command: None,
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "acp_antigravity".to_string(),
            label: "Antigravity CLI (Gemini / ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::Antigravity),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: agy_bin.is_some(),
            status_detail: Some(match agy_bin {
                Some(p) => format!("Detected: {}", p.display()),
                None => "agy CLI not found on PATH".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "copilot_sdk".to_string(),
            label: "GitHub Copilot (Official Rust SDK)".to_string(),
            provider: ProviderKind::CopilotSdk,
            acp_preset: None,
            auth_kind: ProviderAuthKind::CopilotSdk,
            default_base_url: None,
            vault_key_name: Some("github_copilot_token".to_string()),
            has_vault_key: copilot_has_key,
            vault_key_masked_preview: masked_preview_for(&["github_copilot_token", "github_token"]),
            available: !copilot_needs_auth,
            status_detail: copilot_detail,
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "open_ai_compat".to_string(),
            label: "OpenAI-Compatible API".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(DEFAULT_OPENAI_BASE_URL.to_string()),
            vault_key_name: Some("openai_api_key".to_string()),
            has_vault_key: openai_has_key,
            vault_key_masked_preview: masked_preview_for(&[
                "openai_api_key",
                "openrouter_api_key",
                "deepseek_api_key",
                "openai",
            ]),
            available: openai_has_key,
            status_detail: Some(if openai_has_key {
                "Vault key configured".to_string()
            } else {
                "Set openai_api_key in Vault (or use localhost URL)".to_string()
            }),
            default_model: Some("gpt-4o".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "anthropic".to_string(),
            label: "Anthropic API".to_string(),
            provider: ProviderKind::Anthropic,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(DEFAULT_ANTHROPIC_BASE_URL.to_string()),
            vault_key_name: Some("anthropic_api_key".to_string()),
            has_vault_key: anthropic_has_key,
            vault_key_masked_preview: masked_preview_for(&["anthropic_api_key", "anthropic"]),
            available: anthropic_has_key,
            status_detail: Some(if anthropic_has_key {
                "Vault key anthropic_api_key configured".to_string()
            } else {
                "Set anthropic_api_key in Vault".to_string()
            }),
            default_model: Some("claude-sonnet-4-20250514".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
        },
    ];

    let mut entries: Vec<ProviderCatalogEntry> =
        entries.into_iter().map(apply_setup_state).collect();

    // Generic CLI update enrichment: every rail with an install spec whose
    // binary is present gets its installed version, the newest upstream
    // version, and -- when behind -- an actionable update. The update is
    // advertised through the existing install fields (kind/command) so the
    // UI can reuse its Install button for Update, plus the dedicated
    // update_command. Rails without a spec (API-key/SDK) are skipped.
    for entry in &mut entries {
        let Some(spec) = super::install::install_spec(&entry.id) else {
            continue;
        };
        if !spec.is_installed() {
            continue;
        }
        if entry.cli_version.is_none() {
            entry.cli_version = cli_version(spec.binary);
        }
        entry.latest_cli_version = latest_cli_version(&entry.id).await;
        let installed_version = entry.cli_version.clone();
        let latest_version = entry.latest_cli_version.clone();
        if let (Some(installed), Some(latest)) = (installed_version, latest_version) {
            if version_is_newer(&installed, &latest) {
                let update_command = spec
                    .upgrade_command
                    .clone()
                    .unwrap_or_else(|| spec.command_display.clone());
                entry.update_available = true;
                entry.install_kind = Some(spec.kind);
                entry.install_command = Some(update_command.clone());
                entry.update_command = Some(update_command);
            }
        }
    }

    entries
}

fn apply_setup_state(mut entry: ProviderCatalogEntry) -> ProviderCatalogEntry {
    match entry.id.as_str() {
        "acp_opencode" => {
            // A freshly installed opencode is Ready on the free tier with
            // no sign-in: free models are listed without auth. Presence of
            // the binary is enough; the models probe only appends a warning.
            let has_bin = resolve_cli_binary("opencode").is_some();
            entry.device_sign_in_available = false;
            if !has_bin {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::InstallCli;
            } else {
                entry.available = true;
                entry.setup_step = ProviderSetupStep::Ready;
                if !opencode_lists_models() {
                    let warning = "warning: opencode models returned no models yet (the free tier may still be provisioning)";
                    let detail = entry.status_detail.take().unwrap_or_default();
                    entry.status_detail = Some(if detail.is_empty() {
                        warning.to_string()
                    } else {
                        format!("{detail} - {warning}")
                    });
                }
            }
        }
        "acp_antigravity" => {
            entry.device_sign_in_available = false;
            let has_bin = resolve_cli_binary("agy").is_some();
            if !has_bin {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::InstallCli;
            } else if antigravity_signed_in() {
                entry.available = true;
                entry.setup_step = ProviderSetupStep::Ready;
            } else {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::PasteOAuthCode;
                if let Some(path) = resolve_cli_binary("agy") {
                    entry.status_detail = Some(format!(
                        "Detected: {} — Google sign-in required",
                        path.display()
                    ));
                }
            }
        }
        "copilot_sdk" => {
            // The daemon can run the GitHub device flow itself, so sign-in is
            // always available; pasting a Vault token stays as the fallback.
            entry.device_sign_in_available = !entry.available;
            entry.setup_step = if entry.available {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::DeviceSignIn
            };
        }
        _ => {
            entry.device_sign_in_available = false;
            entry.setup_step = if entry.available {
                ProviderSetupStep::Ready
            } else if entry.vault_key_name.is_some() {
                ProviderSetupStep::VaultToken
            } else {
                ProviderSetupStep::Ready
            };
        }
    }

    entry.install_kind = None;
    entry.install_command = None;
    if entry.setup_step == ProviderSetupStep::InstallCli {
        if let Some(spec) = super::install::install_spec(&entry.id) {
            entry.install_kind = Some(spec.kind);
            entry.install_command = Some(spec.command_display);
        }
    }

    entry
}

/// Resolve a `BotProfile` into a stateless `ModelProvider` if it uses HTTP inference.
pub fn is_external_provider(kind: ProviderKind) -> bool {
    matches!(kind, ProviderKind::AcpExternal | ProviderKind::CopilotSdk)
}

/// Conservative context window defaults per model family, used only when the provider did not
/// report a window for the model.
///
/// These are deliberately the *smallest* window a family commonly ships with: under-estimating
/// makes the memory layer compact earlier (safe), while over-estimating overflows the request.
fn family_default_context_window(model: &str) -> Option<u64> {
    let id = model.trim().to_ascii_lowercase();
    if id.is_empty() {
        return None;
    }
    // Strip a vendor prefix such as `anthropic/` or `openrouter/openai/`.
    let leaf = id.rsplit('/').next().unwrap_or(id.as_str());

    if leaf.contains("claude") {
        return Some(200_000);
    }
    if leaf.contains("gemini") {
        return Some(1_000_000);
    }
    if leaf.contains("deepseek") {
        return Some(128_000);
    }
    // Reasoning families (`o1`, `o3`, `o4-mini`) share a 200k window.
    if is_reasoning_family(leaf) {
        return Some(200_000);
    }
    if leaf.contains("gpt-3.5") || leaf.contains("gpt-35") {
        return Some(16_385);
    }
    if leaf.contains("gpt") {
        return Some(128_000);
    }
    if leaf == "auto" || leaf.starts_with("auto") || leaf.contains("copilot") {
        // Copilot `auto` routes to the account's default model; assume the smallest common window.
        return Some(128_000);
    }
    None
}

/// True for OpenAI reasoning ids such as `o1`, `o3-mini`, `o4-mini`.
fn is_reasoning_family(leaf: &str) -> bool {
    let mut chars = leaf.chars();
    if chars.next() != Some('o') {
        return false;
    }
    matches!(chars.next(), Some(digit) if digit.is_ascii_digit())
}

/// Resolves a model id to a usable context window for budgeting.
///
/// Returns `None` for unknown families instead of guessing: the caller must then fall back to
/// the legacy `compact_after_tokens` behaviour rather than inventing a window.
pub fn context_window_for(model_id: &str) -> Option<u64> {
    family_default_context_window(model_id)
}

/// Resolves the context window to budget against, preferring the window the provider reported.
pub fn resolve_context_window(model_id: &str, reported: Option<u64>) -> Option<u64> {
    reported
        .filter(|w| *w > 0)
        .or_else(|| context_window_for(model_id))
}

#[allow(dead_code)]
fn _assert_bot_profile_usable(_b: &BotProfile) {}

#[cfg(test)]
mod context_window_tests {
    use super::{context_window_for, resolve_context_window};

    #[test]
    fn claude_family_resolves_to_a_sane_window() {
        for id in [
            "claude-sonnet-4-20250514",
            "claude-opus-4-6",
            "anthropic/claude-3-5-haiku-latest",
            "CLAUDE-SONNET-4-5",
        ] {
            let window = context_window_for(id).unwrap_or_else(|| panic!("{id} must resolve"));
            assert!(
                (100_000..=1_000_000).contains(&window),
                "{id} -> {window} is not a sane claude window"
            );
        }
    }

    #[test]
    fn other_known_families_resolve() {
        assert_eq!(
            context_window_for("deepseek-v4.1-flash:free"),
            Some(128_000)
        );
        assert_eq!(context_window_for("openai/gpt-5.2"), Some(128_000));
        assert_eq!(context_window_for("gpt-4o"), Some(128_000));
        assert_eq!(context_window_for("gpt-3.5-turbo"), Some(16_385));
        assert_eq!(context_window_for("o4-mini"), Some(200_000));
        assert_eq!(context_window_for("o1-preview"), Some(200_000));
        assert_eq!(context_window_for("gemini-2.5-pro"), Some(1_000_000));
        assert_eq!(context_window_for("auto"), Some(128_000));
        assert_eq!(context_window_for("copilot/gpt-4.1"), Some(128_000));
    }

    #[test]
    fn unknown_model_resolves_to_none_instead_of_a_guess() {
        assert_eq!(context_window_for("totally-unknown"), None);
        assert_eq!(context_window_for("unknown-default"), None);
        assert_eq!(context_window_for(""), None);
        assert_eq!(context_window_for("   "), None);
        // `o` followed by a non-digit is not a reasoning model.
        assert_eq!(context_window_for("orca-7b"), None);
    }

    #[test]
    fn reported_window_wins_over_the_family_default() {
        assert_eq!(
            resolve_context_window("claude-sonnet-4-20250514", Some(500_000)),
            Some(500_000)
        );
        // A zero/absent report falls back to the family table.
        assert_eq!(
            resolve_context_window("claude-sonnet-4-20250514", Some(0)),
            Some(200_000)
        );
        assert_eq!(resolve_context_window("totally-unknown", None), None);
    }
}
