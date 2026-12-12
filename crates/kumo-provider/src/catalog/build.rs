use kumo_proto::{
    AcpPreset, ProviderAuthKind, ProviderCatalogEntry, ProviderInstallState, ProviderKind,
    ProviderSetupStep,
};
use kumo_security::Vault;

use crate::auth_probe::{
    antigravity_signed_in, claude_code_signed_in, cli_version, codex_signed_in,
    command_code_signed_in, cursor_signed_in, github_cli_signed_in_user, grok_signed_in,
    opencode_lists_models,
};
use crate::install::{latest_cli_version, version_is_newer};

use super::{
    find_first_secret, resolve_cli_binary, CLINE_API_BASE_URL, COMMANDCODE_API_BASE_URL,
    DEFAULT_ANTHROPIC_BASE_URL, DEFAULT_OPENAI_BASE_URL, KILOCODE_BASE_URL, OPENROUTER_BASE_URL,
    TOKENHARBOR_OPENAI_BASE_URL, XAI_GROK_BASE_URL,
};

/// Answers of the CLI probes gathered off the async runtime in one
/// `spawn_blocking` task (MINOR #7: named fields instead of an anonymous
/// 9-tuple). `Default` is the no-answers value used when that task fails.
#[derive(Default)]
struct CatalogProbes {
    copilot_gh_user: Option<String>,
    opencode_version: Option<String>,
    opencode_lists: bool,
    antigravity_in: bool,
    codex_in: bool,
    command_code_in: bool,
    claude_code_in: bool,
    grok_in: bool,
    cursor_in: bool,
}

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
    let cline_api_has_key = has_key(&["cline_api_key"]);
    let commandcode_api_has_key = has_key(&["commandcode_api_key"]);
    let xai_grok_has_key = has_key(&["xai_api_key"]);
    let anthropic_has_key = has_key(&["anthropic_api_key", "anthropic"]);
    let copilot_has_key = has_key(&["github_copilot_token", "github_token"]);

    // The probes below spawn external CLIs (`gh auth status` ~1 s, `opencode
    // --version`/`models` a few hundred ms, `agy` more) and the upstream
    // version check is a network call. Run the probes off the async runtime
    // in a single `spawn_blocking` task — the closure itself runs them
    // sequentially, so its wall-clock is their sum, but the async runtime
    // thread is never blocked — and let that one task run concurrently
    // with the upstream-version warm-up via `tokio::join!`. The entry
    // fields built below destructure their answers from that
    // `CatalogProbes` (m4/MINOR #7). Honest scope note: later stages still
    // call *cached* probes on this async thread — `apply_setup_state`
    // re-asks `opencode_lists_models`/`antigravity_signed_in`, and the
    // enrichment loop below asks `cli_version` per install spec — usually
    // cache hits because the blocking task just populated them, but a
    // miss or expired entry would spawn there. Those calls are not moved
    // by this change.
    let probes = tokio::task::spawn_blocking(|| CatalogProbes {
        copilot_gh_user: github_cli_signed_in_user(),
        opencode_version: cli_version("opencode"),
        opencode_lists: opencode_lists_models(),
        antigravity_in: antigravity_signed_in(),
        codex_in: codex_signed_in(),
        command_code_in: command_code_signed_in(),
        claude_code_in: claude_code_signed_in(),
        grok_in: grok_signed_in(),
        cursor_in: cursor_signed_in(),
    });
    let warm_versions = async {
        latest_cli_version("acp_opencode").await;
        latest_cli_version("acp_antigravity").await;
        latest_cli_version("acp_commandcode").await;
        latest_cli_version("acp_kilocode").await;
        latest_cli_version("cline").await;
        latest_cli_version("codex_appserver").await;
        latest_cli_version("acp_grok").await;
        latest_cli_version("acp_claude_code").await;
    };
    let (probe_results, ()) = tokio::join!(probes, warm_versions);
    let CatalogProbes {
        copilot_gh_user,
        opencode_version: opencode_cli_version,
        opencode_lists: _opencode_lists_models,
        antigravity_in: _antigravity_signed_in,
        codex_in,
        command_code_in,
        claude_code_in,
        grok_in,
        cursor_in,
    } = match probe_results {
        Ok(results) => results,
        Err(err) => {
            tracing::warn!(
                error = %err,
                "provider probe task failed; catalog built without probe answers"
            );
            CatalogProbes::default()
        }
    };

    let commandcode_bin =
        resolve_cli_binary("command-code").or_else(|| resolve_cli_binary("cmdc"));
    let cline_bin = resolve_cli_binary("cline");
    let claude_acp_bin = resolve_cli_binary("claude-agent-acp");
    let claude_bin = resolve_cli_binary("claude");
    let kilocode_bin = resolve_cli_binary("kilo");
    let grok_bin = resolve_cli_binary("grok");
    let cursor_bin = resolve_cli_binary("cursor-agent");
    let codex_bin = resolve_cli_binary("codex");
    let ori_bin = resolve_cli_binary("ori");
    let opencode_bin = resolve_cli_binary("opencode");
    let agy_bin = resolve_cli_binary("agy");
    let gh_bin = resolve_cli_binary("gh");
    // Zen and Go share one OpenCode console API key; it lives in the Vault
    // and is injected as OPENCODE_API_KEY into opencode processes.
    let opencode_has_vault_key = has_key(&["opencode_api_key"]);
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
            uninstall_command: None,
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
            uninstall_command: None,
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
            uninstall_command: None,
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
            uninstall_command: None,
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
            uninstall_command: None,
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
            uninstall_command: None,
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
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "openrouter_ori".to_string(),
            label: "OpenRouter Ori CLI (bilgi)".to_string(),
            // INFO-ONLY meta entry, not a runnable preset: Ori has no
            // native ACP stdio server (2026-12-12 verify brief), so no
            // spawn path backs this rail. available stays false in both
            // branches so the entry never looks like a usable provider;
            // install_state still follows the ori binary probe via
            // install_spec("openrouter_ori").
            provider: ProviderKind::AcpExternal,
            acp_preset: None,
            auth_kind: ProviderAuthKind::None,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: false,
            status_detail: Some(match &ori_bin {
                Some(p) => format!("Detected: {} - Ori ACP sunmaz; KumoBot uzerinden kosulamaz. Kendi terminalinde ori login ile kullanilir. Guncelleme: ori update. Kurulum: irm https://openrouter.ai/labs/ori/install.ps1 | iex", p.display()),
                None => "ori CLI not found on PATH - Ori ACP sunmaz; KumoBot uzerinden kosulamaz. Kendi terminalinde ori login ile kullanilir. Guncelleme: ori update. Kurulum: irm https://openrouter.ai/labs/ori/install.ps1 | iex".to_string(),
            }),
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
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
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "xai_grok_api".to_string(),
            label: "xAI Grok (API Key)".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(XAI_GROK_BASE_URL.to_string()),
            vault_key_name: Some("xai_api_key".to_string()),
            has_vault_key: xai_grok_has_key,
            vault_key_masked_preview: masked_preview_for(&["xai_api_key"]),
            // Models probe is the OpenAI-schema GET /v1/models on the
            // xAI base (brief section 3.1); availability follows the
            // Vault key only. No install spec: install_state stays
            // NotRequired (no CLI dependency).
            available: xai_grok_has_key,
            status_detail: Some(if xai_grok_has_key {
                "Vault key xai_api_key configured (management-key usage endpoint is Phase 2; a SuperGrok/X Premium subscription is not API credit)".to_string()
            } else {
                "Add xai_api_key in Vault (management-key usage endpoint is Phase 2; a SuperGrok/X Premium subscription is not API credit)".to_string()
            }),
            default_model: Some("grok-4.7".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "cline_api".to_string(),
            label: "Cline API (ClinePass / API Key)".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(CLINE_API_BASE_URL.to_string()),
            vault_key_name: Some("cline_api_key".to_string()),
            has_vault_key: cline_api_has_key,
            vault_key_masked_preview: masked_preview_for(&["cline_api_key"]),
            available: cline_api_has_key,
            // The rail sends X-Response-Format: openai automatically (see
            // openai::provider::base_url_extra_headers). The /models listing
            // is unverified live (contradictory reports), so no default
            // model is pinned.
            status_detail: Some(if cline_api_has_key {
                "Vault key cline_api_key configured (sends X-Response-Format: openai; live /models listing unverified)".to_string()
            } else {
                "Add cline_api_key in Vault (sends X-Response-Format: openai; live /models listing unverified)".to_string()
            }),
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "commandcode_api".to_string(),
            label: "Command Code (Provider API Key)".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: Some(COMMANDCODE_API_BASE_URL.to_string()),
            vault_key_name: Some("commandcode_api_key".to_string()),
            has_vault_key: commandcode_api_has_key,
            vault_key_masked_preview: masked_preview_for(&["commandcode_api_key"]),
            available: commandcode_api_has_key,
            // Tool-calling on this rail is documented as format-compatible
            // but was NOT live-verified (no tools/tool_calls test run yet);
            // do not present the rail as agent-ready until that passes.
            // Model listing keeps only models whose supported_endpoints
            // advertise a chat endpoint (see fetch_openai_models).
            status_detail: Some(if commandcode_api_has_key {
                "Vault key commandcode_api_key configured (tool-calling not yet live-verified; only models advertising a chat endpoint are listed)".to_string()
            } else {
                "Add commandcode_api_key in Vault (tool-calling not yet live-verified; only models advertising a chat endpoint are listed)".to_string()
            }),
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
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
            // Identity probe: `command-code status` exit code (brief section
            // 4A - CommandCode requires login, unlike the OpenCode free-tier
            // exception). The credential stays in the CLI's own auth store,
            // never the Vault.
            available: commandcode_bin.is_some() && command_code_in,
            status_detail: Some(match (&commandcode_bin, command_code_in) {
                (Some(p), true) => format!("Detected: {} (signed in via 'command-code status'; login: 'command-code login' is user-run, the credential is NOT moved into the Vault)", p.display()),
                (Some(p), false) => format!("Detected: {} — login required: run 'command-code login' yourself (probe: 'command-code status'); KumoBot does not drive the login flow and the credential is NOT moved into the Vault", p.display()),
                (None, _) => "command-code CLI not found on PATH (probe: 'command-code status' runs once the CLI is installed; login: 'command-code login' is user-run)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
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
            // Honest gate (audit-acp MAJOR-1): no verified login probe
            // exists for the Cline CLI (`cline auth status` parses
            // "status" as a provider id — checked live 2026-12-12), so
            // binary presence alone must not read as ready. Available
            // stays false; apply_setup_state uses the Ready step only
            // as the "installed" marker (the grok signed-out
            // rendering). The credential stays in the CLI's own auth
            // store, never the Vault.
            available: false,
            // Spawned as cline --acp only. Never add --auto-approve: ACP
            // permission prompts go through the approval gate.
            status_detail: Some(match &cline_bin {
                Some(p) => format!("Detected: {} (installed; sign-in inside the Cline CLI itself required — no login probe available, so this rail is not offered as ready)", p.display()),
                None => "cline CLI not found on PATH (spawn: cline --acp; sign in with cline itself)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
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
            // Adapter + Claude CLI + `claude auth status` (brief section 4B):
            // the adapter needs the claude binary beside it, and a signed-out
            // claude fails the first request. Install is the automatic two-step
            // recipe (winget Anthropic.ClaudeCode + adapter release archive).
            available: claude_acp_bin.is_some() && claude_bin.is_some() && claude_code_in,
            status_detail: Some(match (&claude_acp_bin, &claude_bin, claude_code_in) {
                (Some(p), _, true) => format!("Detected: {} (signed in via 'claude auth status'; install: winget Anthropic.ClaudeCode + adapter release archive, both run automatically by the Install button)", p.display()),
                (Some(p), Some(_), false) => format!("Detected: {} — login required: sign in with the claude CLI itself (probe: 'claude auth status'); install: winget Anthropic.ClaudeCode + adapter release archive", p.display()),
                (Some(p), None, false) => format!("Detected: {} but the claude CLI was not found (the adapter needs the claude binary beside it; install: winget Anthropic.ClaudeCode + adapter release archive)", p.display()),
                (None, _, _) => "claude-agent-acp not found on PATH (install: winget Anthropic.ClaudeCode, then the adapter release archive - the Install button runs both)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "codex_appserver".to_string(),
            label: "ChatGPT (Codex CLI / Abonelik)".to_string(),
            provider: ProviderKind::CodexAppServer,
            acp_preset: None,
            auth_kind: ProviderAuthKind::CodexAppServer,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            // Login probe: `codex login status` exit 0 (auth_probe).
            // The credential stays in Codex's own auth store; nothing
            // is copied into the Vault (ADR 0006).
            available: codex_bin.is_some() && codex_in,
            status_detail: Some(match (&codex_bin, codex_in) {
                (Some(p), true) => format!("Detected: {} (signed in via 'codex login status'; ADR 0006: own 'codex login' on this machine only; auth file never read or copied to Vault; KumoBot offers no login flow; single-user/local use only)", p.display()),
                (Some(p), false) => format!("Detected: {} but not signed in (run 'codex login status' yourself; sign in with your own 'codex login'; ADR 0006: own 'codex login' on this machine only; auth file never read or copied to Vault; KumoBot offers no login flow; single-user/local use only)", p.display()),
                (None, _) => "codex CLI not found on PATH (install: npm install -g @openai/codex; ADR 0006: own 'codex login' on this machine only; auth file never read or copied to Vault; KumoBot offers no login flow; single-user/local use only)".to_string(),
            }),
            // Model list comes from the app-server model/list at runtime;
            // no slug is pinned here (a packaged catalogue is not proof
            // of entitlement).
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "acp_kilocode".to_string(),
            label: "Kilo Code CLI (ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::KiloCode),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            // Windows gate (verified live 2026-12-12 on this host,
            // @kilocode/cli 7.7.7): `kilo acp` answers `initialize`
            // and `session/new` but stdio `session/prompt` never
            // responds (upstream issue #10768) — a chat turn hangs
            // until the ACP prompt timeout with nothing streamed
            // back. Available is therefore false on Windows even
            // when the binary resolves; the Gateway entry above is
            // the working Kilo rail there.
            available: kilocode_bin.is_some() && !cfg!(windows),
            // Login probe is manual: the user runs `kilo auth login`
            // themself; KumoBot does not drive the login flow and the
            // Kilo credential is NOT moved into the Vault (it stays in
            // the CLI's own auth file).
            status_detail: Some(match (&kilocode_bin, cfg!(windows)) {
                (Some(p), true) => format!("Detected: {} (disabled on Windows: 'kilo acp' stdio session/prompt never answers — verified live 2026-12-12 on @kilocode/cli 7.7.7, upstream issue #10768; use the 'Kilo Code Gateway (API Key)' entry instead)", p.display()),
                (Some(p), false) => format!("Detected: {} (login: run 'kilo auth login' yourself; KumoBot does not drive the login flow and the credential is NOT moved into the Vault)", p.display()),
                (None, true) => "kilo CLI not found on PATH (note: this rail is disabled on Windows — 'kilo acp' stdio session/prompt never answers, upstream issue #10768; use the 'Kilo Code Gateway (API Key)' entry instead)".to_string(),
                (None, false) => "kilo CLI not found on PATH (login: run 'kilo auth login' yourself; KumoBot does not drive the login flow and the credential is NOT moved into the Vault)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "acp_grok".to_string(),
            label: "Grok Build CLI (ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::Grok),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: grok_bin.is_some() && grok_in,
            // Spawn: grok agent stdio. Login probe: the official CLI has
            // no status/whoami command (docs.grok.com/build/cli/reference),
            // so the signal is XAI_API_KEY in the env (the ACP
            // `xai.api_key` method) or the CLI credential cache
            // ~/.grok/auth.json (`grok logout` clears it); the token
            // contents are never read. Login itself stays user-run
            // (browser OIDC or grok login --device-auth); KumoBot does
            // not drive it and the credential is NOT moved into the
            // Vault. Pool + legal transparency per
            // brain/research/2026-12-12-provider-grok-limits.md section 2
            // and -grok-legal.md sections 2c/202: subscription-session
            // ACP runs draw from the seat's weekly pool; XAI_API_KEY
            // switches to the separate API-key pool; hosted/multi-user
            // serving is prohibited by the xAI ToS. Install is the
            // official unified installer (see install_spec("acp_grok")).
            status_detail: Some(match (&grok_bin, grok_in) {
                (Some(p), true) => format!("Detected: {} (signed in (session cache or XAI_API_KEY); spawn: grok agent stdio; subscription-session ACP runs draw from the seat's weekly pool - with XAI_API_KEY set, the separate API-key pool is used instead; hosted/multi-user serving is prohibited by the xAI ToS; credential is NOT moved into the Vault)", p.display()),
                (Some(p), false) => format!("Detected: {} — login required: run 'grok login' yourself (browser OIDC or 'grok login --device-auth'; probe: XAI_API_KEY env or ~/.grok/auth.json cache); KumoBot does not drive the login flow and the credential is NOT moved into the Vault; subscription sessions draw from the weekly pool, XAI_API_KEY uses the separate API-key pool; hosted/multi-user serving is prohibited by the xAI ToS", p.display()),
                (None, _) => "grok CLI not found on PATH (spawn: grok agent stdio; login: run 'grok login' yourself - browser OIDC or 'grok login --device-auth'; probe: XAI_API_KEY env or ~/.grok/auth.json cache; credential is NOT moved into the Vault; subscription ACP draws from the weekly pool (XAI_API_KEY: separate API-key pool); hosted/multi-user serving is prohibited by the xAI ToS)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        },
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: "cursor_acp".to_string(),
            label: "Cursor CLI (ACP)".to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::Cursor),
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            // Spawn: cursor-agent acp (official ACP registry entry "id:
            // cursor"). Login probe: `cursor-agent status --format json`,
            // measured 2026-12-12 — the JSON carries `status`,
            // `isAuthenticated`, `hasAccessToken`, `hasRefreshToken` and
            // `message`, and the CLI exits 0 even while signed out, so
            // the parser reads the JSON, not the exit code. Login itself
            // stays user-run; the credential stays in Cursor's own local
            // store, NOT moved into the Vault. Only `cursor-agent` is
            // resolved - the generic `agent` alias is never tried
            // (collision risk).
            available: cursor_bin.is_some() && cursor_in,
            status_detail: Some(match (&cursor_bin, cursor_in) {
                (Some(p), true) => format!("Detected: {} (signed in via 'cursor-agent status --format json'; spawn: cursor-agent acp; credential stays in Cursor's own store, NOT moved into the Vault; only 'cursor-agent' is resolved, never the generic 'agent' alias)", p.display()),
                (Some(p), false) => format!("Detected: {} — login required: run 'cursor-agent login' yourself (probe: 'cursor-agent status --format json' isAuthenticated); KumoBot does not drive the login flow and the credential is NOT moved into the Vault; only 'cursor-agent' is resolved, never the generic 'agent' alias", p.display()),
                (None, _) => "cursor-agent CLI not found on PATH (spawn: cursor-agent acp; login: run 'cursor-agent login' yourself after installing; probe: 'cursor-agent status --format json' isAuthenticated; KumoBot does not drive the login flow and the credential is NOT moved into the Vault; only 'cursor-agent' is resolved, never the generic 'agent' alias)".to_string(),
            }),
            default_model: Some("auto".to_string()),
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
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
        // Wave-1 uninstall advertising: only an installed rail whose spec
        // has an unattended removal path (the five npm rails) gets the
        // display command; every other rail keeps `None` (button hidden).
        entry.uninstall_command = spec.uninstall_command();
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
        "acp_commandcode" => {
            // CommandCode login is required (brief section 4A): available
            // already encodes binary + `command-code status`, so a signed-out
            // install renders "installed, login required" (Unavailable with
            // the detail) instead of a false Ready or an Install suggestion.
            entry.device_sign_in_available = false;
            let has_bin = resolve_cli_binary("command-code").is_some()
                || resolve_cli_binary("cmdc").is_some();
            if !has_bin {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::InstallCli;
            } else {
                entry.setup_step = ProviderSetupStep::Ready;
            }
        }
        "acp_claude_code" => {
            // Two binaries and the `claude auth status` probe gate this rail
            // (brief section 4B): missing adapter -> InstallCli; adapter
            // present but signed out -> "installed, login required".
            entry.device_sign_in_available = false;
            let has_adapter = resolve_cli_binary("claude-agent-acp").is_some();
            if !has_adapter {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::InstallCli;
            } else {
                entry.setup_step = ProviderSetupStep::Ready;
            }
        }
        "codex_appserver" => {
            // codex audit MAJOR-5: with the binary present, a signed-out
            // `codex login status` must read "installed, login required",
            // not fall into InstallCli where the install suggestion mixes
            // with the login guidance.
            entry.device_sign_in_available = false;
            let has_bin = resolve_cli_binary("codex").is_some();
            if !has_bin {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::InstallCli;
            } else {
                entry.setup_step = ProviderSetupStep::Ready;
            }
        }
        "cline" => {
            // No verified login probe (see the entry in
            // build_provider_catalog): binary presence proves only
            // "installed", never signed in. Keep available=false and
            // use the Ready step purely as the installed marker (the
            // grok signed-out rendering) instead of a false ready.
            entry.device_sign_in_available = false;
            entry.available = false;
            entry.setup_step = if resolve_cli_binary("cline").is_some() {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::InstallCli
            };
        }
        "acp_kilocode" => {
            // Windows: the build-time gate already forced available
            // false (stdio session/prompt never answers, issue
            // #10768, verified live 2026-12-12); binary presence only
            // chooses Ready (installed) vs InstallCli here and must
            // never flip available back on. Elsewhere availability
            // stays binary presence (sign-in happens inside the CLI
            // itself, never via Vault).
            entry.device_sign_in_available = false;
            let has_bin = resolve_cli_binary("kilo").is_some();
            entry.available = has_bin && !cfg!(windows);
            entry.setup_step = if has_bin {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::InstallCli
            };
        }
        "acp_grok" => {
            // Login probe (XAI_API_KEY env or ~/.grok/auth.json cache) is
            // encoded in `available` at build time: a signed-out install
            // renders "installed, login required" (Unavailable with the
            // detail) instead of InstallCli or a false Ready.
            entry.device_sign_in_available = false;
            if resolve_cli_binary("grok").is_some() {
                entry.setup_step = ProviderSetupStep::Ready;
            } else {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::InstallCli;
            }
        }
        "cursor_acp" => {
            // Login probe (`cursor-agent status --format json`,
            // isAuthenticated) is encoded in `available` at build time:
            // a signed-out install renders "installed, login required"
            // instead of InstallCli or a false Ready.
            entry.device_sign_in_available = false;
            if resolve_cli_binary("cursor-agent").is_some() {
                entry.setup_step = ProviderSetupStep::Ready;
            } else {
                entry.available = false;
                entry.setup_step = ProviderSetupStep::InstallCli;
            }
        }
        "openrouter_ori" => {
            // Info-only meta entry: never available/runnable, but the
            // binary probe still drives InstallCli vs Ready so the UI
            // shows the manual install command when ori is missing.
            entry.device_sign_in_available = false;
            entry.available = false;
            entry.setup_step = if resolve_cli_binary("ori").is_some() {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::InstallCli
            };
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

#[cfg(all(test, windows))]
mod windows_gate_tests {
    use super::*;

    fn fabricated_entry(id: &str) -> ProviderCatalogEntry {
        ProviderCatalogEntry {
            setup_step: ProviderSetupStep::default(),
            device_sign_in_available: false,
            id: id.to_string(),
            label: id.to_string(),
            provider: ProviderKind::AcpExternal,
            acp_preset: None,
            auth_kind: ProviderAuthKind::AcpCli,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: true,
            status_detail: None,
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::default(),
        }
    }

    #[test]
    fn kilo_acp_is_never_available_on_windows() {
        // Live-verified 2026-12-12 on this host: `kilo acp` answers
        // initialize/session-new but stdio session/prompt never
        // responds (@kilocode/cli 7.7.7, upstream issue #10768).
        // Whatever the binary state, the rail must not offer itself
        // as usable; the step only distinguishes installed vs missing.
        let out = apply_setup_state(fabricated_entry("acp_kilocode"));
        assert!(
            !out.available,
            "acp_kilocode must stay unavailable on Windows"
        );
        let has_bin = resolve_cli_binary("kilo").is_some();
        assert_eq!(
            out.setup_step,
            if has_bin {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::InstallCli
            }
        );
    }

    #[test]
    fn cline_without_a_login_probe_is_installed_but_never_ready() {
        // `cline auth status` is not a probe (it parses "status" as a
        // provider id — checked live 2026-12-12), so binary presence
        // alone must never flip availability on.
        let out = apply_setup_state(fabricated_entry("cline"));
        assert!(!out.available, "binary-only cline must not read as ready");
        let has_bin = resolve_cli_binary("cline").is_some();
        assert_eq!(
            out.setup_step,
            if has_bin {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::InstallCli
            }
        );
    }
}
