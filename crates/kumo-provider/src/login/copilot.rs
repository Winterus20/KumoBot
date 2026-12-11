use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::{
    ProviderLoginPhase, ProviderLoginResponse, ProviderSetupStep, SetVaultKeyRequest,
};
use kumo_security::Vault;
use serde_json::Value;
use tokio::process::Command;

use crate::resolve_cli_binary;

use super::session::SessionMap;
use super::SESSION_TTL;

// Muse device flow (RFC 8628 against github.com). The daemon polls
// the token endpoint itself, so no CLI binary and no PTY are involved; on
// approval the long-lived OAuth token is validated against the Copilot token
// exchange and stored in the Vault as github_copilot_token.
pub(super) const COPILOT_DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const COPILOT_ACCESS_TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const COPILOT_TOKEN_EXCHANGE_URL: &str = "https://api.github.com/copilot_internal/v2/token";
const GITHUB_USER_URL: &str = "https://api.github.com/user";
/// OAuth client id used when the deployment has not registered its own
/// GitHub OAuth App. This is the well-known Copilot integration client id
/// (the VS Code Copilot app) that Copilot token fetchers use with the
/// read:user scope; KUMOBOT_COPILOT_OAUTH_CLIENT_ID overrides it so a
/// deployment can use its own registered OAuth App instead.
pub(super) const COPILOT_DEFAULT_OAUTH_CLIENT_ID: &str = "Iv1.b507a08c87ecfe98";
pub(super) const COPILOT_OAUTH_CLIENT_ID_ENV: &str = "KUMOBOT_COPILOT_OAUTH_CLIENT_ID";

pub(super) fn copilot_oauth_client_id() -> String {
    match std::env::var(COPILOT_OAUTH_CLIENT_ID_ENV) {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => COPILOT_DEFAULT_OAUTH_CLIENT_ID.to_string(),
    }
}

pub(super) fn copilot_completed(detail: String) -> ProviderLoginResponse {
    ProviderLoginResponse {
        ok: true,
        session_id: None,
        phase: ProviderLoginPhase::Completed,
        authorization_url: None,
        user_code: None,
        setup_step: ProviderSetupStep::Ready,
        detail: Some(detail),
        error: None,
    }
}

/// The token the GitHub CLI holds for its signed-in account, if any.
pub(super) async fn gh_auth_token() -> Option<String> {
    let binary = resolve_cli_binary("gh")?;
    let output = Command::new(binary)
        .args(["auth", "token"])
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!token.is_empty()).then_some(token)
}

/// Proves a GitHub token is usable for Copilot: the short-lived Copilot
/// token exchange must succeed (HTTP 200), which also implies the account
/// has an active Copilot entitlement. Returns the account login when GitHub
/// reports it, for display in the completion detail.
pub(super) async fn validate_copilot_token(token: &str) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let exchanged = client
        .get(COPILOT_TOKEN_EXCHANGE_URL)
        .bearer_auth(token.trim())
        .header("Accept", "application/json")
        .header("User-Agent", "GitHubCopilotChat/0.26.7")
        .header("Editor-Version", "vscode/1.99.3")
        .header("Editor-Plugin-Version", "copilot-chat/0.26.7")
        .header("Copilot-Integration-Id", "vscode-chat")
        .send()
        .await
        .ok()?;
    if !exchanged.status().is_success() {
        return None;
    }
    let _: Value = exchanged.json().await.ok()?;

    let login = match client
        .get(GITHUB_USER_URL)
        .bearer_auth(token.trim())
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "KumoBot")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp
            .json::<Value>()
            .await
            .ok()
            .and_then(|b| b.get("login").and_then(Value::as_str).map(str::to_string)),
        _ => None,
    };
    Some(login.unwrap_or_else(|| "your GitHub account".to_string()))
}

#[derive(Debug, PartialEq)]
pub(super) enum CopilotPoll {
    Token(String),
    Pending,
    SlowDown,
    Failed(String),
}

/// Maps one GitHub token-endpoint response onto the poll loop outcomes.
/// GitHub answers authorization_pending while the user is in the browser and
/// access_denied / expired_token when the flow can never succeed.
pub(super) fn classify_copilot_token_poll(body: &Value) -> CopilotPoll {
    if let Some(token) = body
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return CopilotPoll::Token(token.to_string());
    }
    match body.get("error").and_then(Value::as_str) {
        Some("authorization_pending") | None => CopilotPoll::Pending,
        Some("slow_down") => CopilotPoll::SlowDown,
        Some("access_denied") => CopilotPoll::Failed(
            "GitHub sign-in was denied. Start sign-in again and approve access to continue."
                .to_string(),
        ),
        Some("expired_token") => CopilotPoll::Failed(
            "The GitHub device code expired before it was approved. Start sign-in again."
                .to_string(),
        ),
        Some(other) => CopilotPoll::Failed(format!(
            "GitHub sign-in failed ({other}). Start sign-in again."
        )),
    }
}

async fn set_copilot_session_phase(
    sessions: &Arc<SessionMap>,
    session_id: &str,
    phase: ProviderLoginPhase,
    detail: Option<String>,
    error: Option<String>,
) {
    let mut guard = sessions.lock().await;
    if let Some(session) = guard.get_mut(session_id) {
        // A cancel removes the session, so a still-pending phase here means
        // nobody owns the session anymore; never resurrect a finished one.
        if session.phase == ProviderLoginPhase::Pending {
            session.phase = phase;
            session.detail = detail;
            session.error = error;
        }
    }
}

/// Background poller for one Copilot device-flow session. Runs until GitHub
/// issues a token, the user denies or lets the code expire, or the session
/// TTL passes; the UI only polls status and never holds this loop open.
pub(super) async fn poll_copilot_device_flow(
    sessions: Arc<SessionMap>,
    vault: Vault,
    session_id: String,
    client_id: String,
    initial_interval: u64,
) {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut interval = initial_interval.max(1);
    let deadline = Instant::now() + SESSION_TTL;

    loop {
        let device_code = {
            let guard = sessions.lock().await;
            match guard.get(&session_id) {
                Some(s) if s.phase == ProviderLoginPhase::Pending => s.device_code.clone(),
                _ => return,
            }
        };
        let Some(device_code) = device_code else {
            return;
        };
        if Instant::now() >= deadline {
            set_copilot_session_phase(
                &sessions,
                &session_id,
                ProviderLoginPhase::Failed,
                None,
                Some("Timed out waiting for GitHub approval. Start sign-in again.".to_string()),
            )
            .await;
            return;
        }
        tokio::time::sleep(Duration::from_secs(interval)).await;

        let send = client
            .post(COPILOT_ACCESS_TOKEN_URL)
            .header("Accept", "application/json")
            .header("User-Agent", "GitHubCopilotChat/0.26.7")
            .json(&serde_json::json!({
                "client_id": client_id,
                "device_code": device_code,
                "grant_type": "urn:ietf:params:oauth:grant-type:device_code"
            }))
            .send()
            .await;
        let body: Value = match send {
            Ok(resp) if resp.status().is_success() => match resp.json().await {
                Ok(b) => b,
                Err(_) => continue,
            },
            // Transient network failure: the deadline above bounds the loop.
            _ => continue,
        };

        match classify_copilot_token_poll(&body) {
            CopilotPoll::Pending => continue,
            CopilotPoll::SlowDown => interval += 5,
            CopilotPoll::Failed(message) => {
                set_copilot_session_phase(
                    &sessions,
                    &session_id,
                    ProviderLoginPhase::Failed,
                    None,
                    Some(message),
                )
                .await;
                return;
            }
            CopilotPoll::Token(token) => {
                match validate_copilot_token(&token).await {
                    Some(login) => {
                        match vault.set_secret(SetVaultKeyRequest {
                            key_name: "github_copilot_token".to_string(),
                            secret_value: token,
                            provider_hint: Some("copilot_sdk".to_string()),
                        }) {
                            Ok(_) => {
                                set_copilot_session_phase(
                                    &sessions,
                                    &session_id,
                                    ProviderLoginPhase::Completed,
                                    Some(format!(
                                        "Signed in as {login} with GitHub; Copilot token saved to the Vault."
                                    )),
                                    None,
                                )
                                .await;
                            }
                            Err(err) => {
                                set_copilot_session_phase(
                                    &sessions,
                                    &session_id,
                                    ProviderLoginPhase::Failed,
                                    None,
                                    Some(format!(
                                        "GitHub sign-in succeeded but the token could not be saved to the Vault: {err}"
                                    )),
                                )
                                .await;
                            }
                        }
                    }
                    None => {
                        set_copilot_session_phase(
                            &sessions,
                            &session_id,
                            ProviderLoginPhase::Failed,
                            None,
                            Some(
                                "GitHub sign-in was approved, but the issued token was rejected: this GitHub account has no active Muse subscription, or Copilot is disabled for it by organization policy. Visit https://github.com/settings/copilot, enable Copilot, then sign in again."
                                    .to_string(),
                            ),
                        )
                        .await;
                    }
                }
                return;
            }
        }
    }
}
