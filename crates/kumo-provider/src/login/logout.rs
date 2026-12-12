//! Whitelisted account sign-out for provider CLIs (`POST /api/providers/logout`).
//!
//! Only rails whose account the daemon actually manages get a sign-out:
//! Copilot (the Vault token copy plus the GitHub CLI session the SDK falls
//! back to) and Antigravity (`agy logout`, the official sign-out that
//! clears the CLI's own credential store). Everything else keeps its
//! existing removal path (Vault key delete for API-key rails).

use std::process::Stdio;
use std::time::Duration;

use kumo_proto::ProviderLogoutResponse;
use kumo_security::Vault;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::copilot::gh_auth_token;
use super::resolve_cli_binary;

const LOGOUT_TIMEOUT: Duration = Duration::from_secs(15);

/// Sign the account out of one whitelisted rail. Never panics; every
/// failure comes back as `ok: false` with a human-readable error so the
/// card can show exactly which step failed.
pub async fn sign_out_provider(vault: &Vault, rail_id: &str) -> ProviderLogoutResponse {
    match rail_id.trim() {
        "copilot_sdk" => sign_out_copilot(vault).await,
        "acp_antigravity" => sign_out_antigravity().await,
        other => ProviderLogoutResponse {
            ok: false,
            detail: None,
            error: Some(format!(
                "Sign-out is not available for provider '{other}'."
            )),
        },
    }
}

async fn sign_out_copilot(vault: &Vault) -> ProviderLogoutResponse {
    let mut notes: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    match vault.delete_secret("github_copilot_token") {
        Ok(true) => notes.push("Removed the Copilot token from the KumoBot vault".into()),
        Ok(false) => {}
        Err(err) => errors.push(format!("Could not remove the vault token: {err}")),
    }

    // The SDK falls back to the GitHub CLI's signed-in account, so a
    // sign-out that only clears our vault copy would silently come back
    // on the next catalog load. `gh auth token` (uncached) decides
    // whether a session exists to end.
    if gh_auth_token().await.is_some() {
        match gh_auth_logout().await {
            Ok(()) => notes.push("Signed the GitHub CLI out".into()),
            Err(err) => errors.push(format!("GitHub CLI sign-out failed: {err}")),
        }
    }

    if notes.is_empty() && errors.is_empty() {
        notes.push("Already signed out".into());
    }
    ProviderLogoutResponse {
        ok: errors.is_empty(),
        detail: (!notes.is_empty()).then(|| notes.join("; ")),
        error: (!errors.is_empty()).then(|| errors.join("; ")),
    }
}

/// `gh auth logout`, feeding the confirmation prompt its `y` on stdin
/// (with a pipe for stdin gh asks; hitting EOF would abort instead).
async fn gh_auth_logout() -> Result<(), String> {
    let binary = resolve_cli_binary("gh").ok_or_else(|| "gh was not found on PATH".to_string())?;
    let mut child = Command::new(binary)
        .args(["auth", "logout", "--hostname", "github.com"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| err.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"y\n").await;
    }
    let output = tokio::time::timeout(LOGOUT_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| "gh auth logout timed out".to_string())?
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if detail.is_empty() {
            format!("gh exited with {}", output.status)
        } else {
            detail
        })
    }
}

async fn sign_out_antigravity() -> ProviderLogoutResponse {
    let Some(binary) = resolve_cli_binary("agy") else {
        return ProviderLogoutResponse {
            ok: false,
            detail: None,
            error: Some("agy was not found on PATH".to_string()),
        };
    };
    let outcome = tokio::time::timeout(
        LOGOUT_TIMEOUT,
        Command::new(binary)
            .arg("logout")
            .stdin(Stdio::null())
            .output(),
    )
    .await;
    match outcome {
        Ok(Ok(output)) if output.status.success() => {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let detail = combined
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("Signed out")
                .to_string();
            ProviderLogoutResponse {
                ok: true,
                detail: Some(detail),
                error: None,
            }
        }
        Ok(Ok(output)) => {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            ProviderLogoutResponse {
                ok: false,
                detail: None,
                error: Some(if detail.is_empty() {
                    format!("agy exited with {}", output.status)
                } else {
                    format!("agy logout failed ({}): {detail}", output.status)
                }),
            }
        }
        Ok(Err(err)) => ProviderLogoutResponse {
            ok: false,
            detail: None,
            error: Some(format!("Failed to run agy logout: {err}")),
        },
        Err(_) => ProviderLogoutResponse {
            ok: false,
            detail: None,
            error: Some("agy logout timed out".to_string()),
        },
    }
}
