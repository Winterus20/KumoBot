use kumo_proto::{
    AcpPreset, ProviderAuthKind, ProviderCatalogEntry, ProviderInstallState, ProviderKind,
    ProviderSetupStep,
};
use kumo_security::Vault;

use crate::auth_probe::{
    antigravity_signed_in, cli_version, github_cli_signed_in_user, opencode_lists_models,
};
use crate::install::{latest_cli_version, version_is_newer};

use super::{
    find_first_secret, resolve_cli_binary, DEFAULT_ANTHROPIC_BASE_URL, DEFAULT_OPENAI_BASE_URL,
    KILOCODE_BASE_URL, OPENROUTER_BASE_URL, TOKENHARBOR_OPENAI_BASE_URL,
};

/// Build the live provider catalog summarizing Vault keys and locally installed CLIs.
///
/// Async because enriching installed CLIs with their newest upstream
/// version may check the network (cached for an hour in the install module).
pub async fn build_provider_catalog(vault: &Vault) -> Vec<ProviderCatalogEntry> {
    let has_key = |candidates: &[&str]| -> bool {
        match find_first_secret(vault, candidates) {
            Ok(found) => found.is_some(),
            Err(err) => {
                // A broken Vault must not masquerade as "no key saved"
                // (the card would invite overwriting the credential):
                // log it, then fall through to the missing-key state.
                tracing::warn!(
                    error = %err,
                    candidates = ?candidates,
                    "vault key lookup failed while building the provider catalog"
                );
                false
            }
        }
    };
    // Masked previews are metadata persisted at save time (never the
    // secret itself); list_keys reads them without decrypting values.
    let masked_preview_for = |candidates: &[&str]| -> Option<String> {
        let keys = match vault.list_keys() {
            Ok(keys) => keys,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "vault key listing failed while building the provider catalog"
                );
                return None;
            }
        };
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
    let openrouter_has_key = has_key(&["openrouter_api_key"]);
    let kilocode_has_key = has_key(&["kilocode_api_key"]);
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

    let commandcode_bin =
        resolve_cli_binary("command-code").or_else(|| resolve_cli_binary("cmdc"));
    let cline_bin = resolve_cli_binary("cline");
    let claude_acp_bin = resolve_cli_binary("claude-agent-acp");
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
            install_state: ProviderInstallState::default(),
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
            install_state: ProviderInstallState::default(),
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
            install_state: ProviderInstallState::default(),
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
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "open_ai_compat".to_string(),
            label: "OpenAI (API Key)".to_string(),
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
                "Set openai_api_key in Vault (ChatGPT subscription / Codex are separate rails; or use localhost URL)"
                    .to_string()
            }),
            default_model: Some("gpt-4o".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            install_state: ProviderInstallState::default(),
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
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "openrouter".to_string(),
            label: "OpenRouter (API Key)".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(OPENROUTER_BASE_URL.to_string()),
            vault_key_name: Some("openrouter_api_key".to_string()),
            has_vault_key: openrouter_has_key,
            vault_key_masked_preview: masked_preview_for(&["openrouter_api_key"]),
            available: openrouter_has_key,
            status_detail: Some(if openrouter_has_key {
                "Vault key openrouter_api_key configured (per-key spending limit recommended)".to_string()
            } else {
                "Add openrouter_api_key in Vault (per-key spending limit recommended)".to_string()
            }),
            default_model: Some("openrouter/free".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "kilocode".to_string(),
            label: "Kilo Code Gateway (API Key)".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(KILOCODE_BASE_URL.to_string()),
            vault_key_name: Some("kilocode_api_key".to_string()),
            has_vault_key: kilocode_has_key,
            vault_key_masked_preview: masked_preview_for(&["kilocode_api_key"]),
            // /models answers without auth, so availability follows the key only.
            available: kilocode_has_key,
            status_detail: Some(if kilocode_has_key {
                "Vault key kilocode_api_key configured".to_string()
            } else {
                "Add kilocode_api_key in Vault".to_string()
            }),
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "acp_commandcode".to_string(),
            label: "Command Code CLI (ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::CommandCode),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: commandcode_bin.is_some(),
            status_detail: Some(match &commandcode_bin {
                Some(p) => format!("Detected: {} (login probe: command-code status)", p.display()),
                None => "command-code CLI not found on PATH (login probe: command-code status)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "cline".to_string(),
            label: "Cline CLI (ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::Cline),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: cline_bin.is_some(),
            // Spawned as cline --acp only. Never add --auto-approve: ACP
            // permission prompts go through the approval gate.
            status_detail: Some(match &cline_bin {
                Some(p) => format!("Detected: {} (spawn: cline --acp; sign in with cline itself)", p.display()),
                None => "cline CLI not found on PATH (spawn: cline --acp; sign in with cline itself)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "acp_claude_code".to_string(),
            label: "Claude Code CLI (ACP adapter)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::ClaudeCode),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: claude_acp_bin.is_some(),
            // Adapter archive extraction has no install recipe yet (manual-only);
            // see install_spec("acp_claude_code").
            status_detail: Some(match &claude_acp_bin {
                Some(p) => format!("Detected: {} (adapter archive install is manual; Claude itself via winget Anthropic.ClaudeCode)", p.display()),
                None => "claude-agent-acp not found on PATH (install Claude via winget Anthropic.ClaudeCode, then the adapter archive manually)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            install_state: ProviderInstallState::default(),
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
        let Some(spec) = crate::install::install_spec(&entry.id) else {
            // No installable CLI dependency: nothing for the UI to install.
            entry.install_state = ProviderInstallState::NotRequired;
            continue;
        };
        if !spec.is_installed() {
            entry.install_state = ProviderInstallState::Missing;
            continue;
        }
        entry.install_state = ProviderInstallState::Installed;
        if entry.cli_version.is_none() {
            entry.cli_version = cli_version(spec.binary);
        }
        entry.latest_cli_version = latest_cli_version(&entry.id).await;
        let installed_version = entry.cli_version.clone();
        let latest_version = entry.latest_cli_version.clone();
        if let (Some(installed), Some(latest)) = (installed_version.clone(), latest_version.clone()) {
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
        // Latest version unknown (Antigravity has no machine-readable
        // feed): advertise nothing. The CLI self-updates on its own
        // (`agy update`/auto-update), and an always-visible update button
        // at the newest version read as a false "outdated" signal.
        // `update_command` therefore means exactly "a known-newer
        // release exists".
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
        "acp_commandcode" | "cline" | "acp_claude_code" => {
            // ACP presets: binary presence is the gate (sign-in happens
            // inside each CLI itself, never via Vault). Missing binary
            // surfaces InstallCli so the UI shows the install spec.
            entry.device_sign_in_available = false;
            let has_bin = entry.available;
            if !has_bin {
                entry.setup_step = ProviderSetupStep::InstallCli;
            } else {
                entry.setup_step = ProviderSetupStep::Ready;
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
        if let Some(spec) = crate::install::install_spec(&entry.id) {
            entry.install_kind = Some(spec.kind);
            entry.install_command = Some(spec.command_display);
        }
    }

    entry
}
