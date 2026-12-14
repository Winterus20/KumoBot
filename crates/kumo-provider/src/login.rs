//! Whitelisted interactive login sessions for provider CLIs (OpenCode device
//! flow, Antigravity OAuth code paste, Muse device flow).

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::{
    ProviderLoginAction, ProviderLoginPhase, ProviderLoginRequest, ProviderLoginResponse,
    ProviderSetupStep, SetVaultKeyRequest,
};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Mutex;
use uuid::Uuid;

use kumo_security::Vault;

use super::auth_probe::{antigravity_signed_in_fresh, opencode_has_auth_file};
use super::catalog::find_first_secret;
use super::resolve_cli_binary;

const SESSION_TTL: Duration = Duration::from_secs(15 * 60);
const READ_IDLE_FAIL: Duration = Duration::from_secs(90);
/// How long a submitted authorization code may take to answer. The token
/// exchange itself needs under a second; this only covers a slow network.
const SUBMIT_WAIT: Duration = Duration::from_secs(20);

mod copilot;
mod logout;
mod prompts;
mod session;

pub use logout::sign_out_provider;
#[cfg(test)]
mod tests;

use copilot::{
    copilot_completed, copilot_oauth_client_id, gh_auth_token, poll_copilot_device_flow,
    validate_copilot_token, COPILOT_DEVICE_CODE_URL,
};
#[cfg(test)]
use copilot::{
    classify_copilot_token_poll, CopilotPoll, COPILOT_DEFAULT_OAUTH_CLIENT_ID,
    COPILOT_OAUTH_CLIENT_ID_ENV,
};
use prompts::{read_antigravity_prompts, read_opencode_prompts};
#[cfg(test)]
use prompts::{antigravity_error_line, extract_url, parse_opencode_device_line, strip_ansi};
use session::LoginSession;

/// Rails the login endpoint may manage. Everything else must use Vault/manual steps.
pub fn login_rail_allowed(rail_id: &str) -> bool {
    matches!(
        rail_id.trim(),
        "acp_opencode" | "acp_antigravity" | "copilot_sdk"
    )
}

/// Setup step to surface right after a successful CLI install.
pub fn setup_step_after_install(rail_id: &str) -> ProviderSetupStep {
    match rail_id.trim() {
        "acp_opencode" => {
            // A fresh opencode install lists free-tier models without any
            // auth, so it is Ready immediately; no device sign-in follows.
            ProviderSetupStep::Ready
        }
        "acp_antigravity" => {
            if antigravity_signed_in_fresh() {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::PasteOAuthCode
            }
        }
        // Copilot has no CLI to install; the primary path is GitHub device
        // sign-in. Pasting a token into the Vault stays as a fallback.
        "copilot_sdk" => ProviderSetupStep::DeviceSignIn,
        _ => ProviderSetupStep::Ready,
    }
}

#[derive(Clone)]
pub struct ProviderLoginManager {
    sessions: Arc<Mutex<HashMap<String, LoginSession>>>,
    // Copilot device sign-in completes inside the daemon, so the manager
    // must be able to persist the issued token into the same Vault the
    // catalog and the SDK client read from.
    vault: Vault,
}

impl ProviderLoginManager {
    pub fn new(vault: Vault) -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            vault,
        }
    }

    pub async fn handle(&self, req: ProviderLoginRequest) -> ProviderLoginResponse {
        let rail_id = req.rail_id.trim().to_string();
        if !login_rail_allowed(&rail_id) {
            return ProviderLoginResponse {
                ok: false,
                session_id: req.session_id,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::Ready,
                detail: None,
                error: Some(format!("'{rail_id}' does not support daemon-managed login")),
            };
        }

        self.purge_stale().await;

        match req.action {
            ProviderLoginAction::Cancel => self.cancel(req.session_id).await,
            ProviderLoginAction::Status => self.status(&rail_id, req.session_id).await,
            ProviderLoginAction::SubmitCode => {
                self.submit_code(&rail_id, req.session_id, req.auth_code)
                    .await
            }
            ProviderLoginAction::Start => self.start(&rail_id).await,
        }
    }

    async fn purge_stale(&self) {
        let mut guard = self.sessions.lock().await;
        let now = Instant::now();
        let stale: Vec<String> = guard
            .iter()
            .filter(|(_, s)| now.duration_since(s.started_at) > SESSION_TTL)
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale {
            if let Some(mut session) = guard.remove(&id) {
                session.kill_child().await;
            }
        }
    }

    async fn start(&self, rail_id: &str) -> ProviderLoginResponse {
        self.cancel_existing_for_rail(rail_id).await;

        if rail_id == "acp_opencode" && opencode_has_auth_file() {
            return ProviderLoginResponse {
                ok: true,
                session_id: None,
                phase: ProviderLoginPhase::Completed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::Ready,
                detail: Some("OpenCode credentials already configured".to_string()),
                error: None,
            };
        }
        if rail_id == "acp_antigravity" && antigravity_signed_in_fresh() {
            return ProviderLoginResponse {
                ok: true,
                session_id: None,
                phase: ProviderLoginPhase::Completed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::Ready,
                detail: Some("Antigravity is already signed in".to_string()),
                error: None,
            };
        }

        match rail_id {
            "acp_opencode" => self.start_opencode().await,
            "acp_antigravity" => self.start_antigravity().await,
            "copilot_sdk" => self.start_copilot().await,
            _ => ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::Ready,
                detail: None,
                error: Some("unsupported rail".to_string()),
            },
        }
    }

    async fn cancel_existing_for_rail(&self, rail_id: &str) {
        let mut guard = self.sessions.lock().await;
        let ids: Vec<String> = guard
            .iter()
            .filter(|(_, s)| s.rail_id == rail_id)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Some(mut session) = guard.remove(&id) {
                session.kill_child().await;
            }
        }
    }

    /// Copilot sign-in, most automatic first: an existing Vault token, then
    /// a validated environment token, then a validated gh CLI token (copied
    /// into the Vault), and only then the GitHub device flow in the browser.
    /// A token that fails validation never blocks the flow; it falls through
    /// to the next option instead of producing a dead-end error.
    async fn start_copilot(&self) -> ProviderLoginResponse {
        if let Ok(Some(existing)) =
            find_first_secret(&self.vault, &["github_copilot_token", "github_token"])
        {
            if !existing.trim().is_empty() {
                return copilot_completed(
                    "GitHub Copilot token is already configured in the Vault".to_string(),
                );
            }
        }

        // Official SDK env priority: COPILOT_GITHUB_TOKEN, then GH_TOKEN,
        // then GITHUB_TOKEN. Env tokens stay in the environment; the SDK
        // runtime picks them up automatically, so nothing is copied.
        for env_key in ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"] {
            if let Ok(val) = std::env::var(env_key) {
                let token = val.trim();
                if !token.is_empty() && validate_copilot_token(token).await.is_some() {
                    return copilot_completed(format!(
                        "GitHub token found in the {env_key} environment variable; the Copilot SDK will use it automatically"
                    ));
                }
            }
        }

        // A gh sign-in on this host is the closest thing to zero-click:
        // validate the token gh holds, then persist a copy in the Vault so
        // the SDK client uses it deterministically. Installation tokens
        // (ghs_) are rejected by the Copilot API and fall through.
        if let Some(token) = gh_auth_token().await {
            if !token.starts_with("ghs_") {
                if let Some(login) = validate_copilot_token(&token).await {
                    let _ = self.vault.set_secret(SetVaultKeyRequest {
                        key_name: "github_copilot_token".to_string(),
                        secret_value: token,
                        provider_hint: Some("copilot_sdk".to_string()),
                    });
                    return copilot_completed(format!(
                        "Signed in as {login} via the GitHub CLI (gh); token saved to the Vault"
                    ));
                }
            }
        }

        self.start_copilot_device_flow().await
    }

    async fn start_copilot_device_flow(&self) -> ProviderLoginResponse {
        let client_id = copilot_oauth_client_id();
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
        {
            Ok(c) => c,
            Err(err) => {
                return ProviderLoginResponse {
                    ok: false,
                    session_id: None,
                    phase: ProviderLoginPhase::Failed,
                    authorization_url: None,
                    user_code: None,
                    setup_step: ProviderSetupStep::DeviceSignIn,
                    detail: None,
                    error: Some(format!("failed to build GitHub HTTP client: {err}")),
                };
            }
        };

        let send = client
            .post(COPILOT_DEVICE_CODE_URL)
            .header("Accept", "application/json")
            .header("User-Agent", "GitHubCopilotChat/0.26.7")
            .json(&serde_json::json!({
                "client_id": client_id,
                "scope": "read:user"
            }))
            .send()
            .await;
        let resp = match send {
            Ok(r) => r,
            Err(err) => {
                return ProviderLoginResponse {
                    ok: false,
                    session_id: None,
                    phase: ProviderLoginPhase::Failed,
                    authorization_url: None,
                    user_code: None,
                    setup_step: ProviderSetupStep::DeviceSignIn,
                    detail: None,
                    error: Some(format!(
                        "Could not reach GitHub to start sign-in: {err}. Check the daemon network connection and try again."
                    )),
                };
            }
        };
        let status = resp.status();
        if !status.is_success() {
            return ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::DeviceSignIn,
                detail: None,
                error: Some(format!(
                    "GitHub device-code endpoint returned HTTP {}; try again in a moment.",
                    status.as_u16()
                )),
            };
        }
        let body: Value = match resp.json().await {
            Ok(b) => b,
            Err(err) => {
                return ProviderLoginResponse {
                    ok: false,
                    session_id: None,
                    phase: ProviderLoginPhase::Failed,
                    authorization_url: None,
                    user_code: None,
                    setup_step: ProviderSetupStep::DeviceSignIn,
                    detail: None,
                    error: Some(format!(
                        "GitHub returned an unreadable device-code response: {err}"
                    )),
                };
            }
        };

        let device_code = body
            .get("device_code")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let user_code = body
            .get("user_code")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let verification_url = body
            .get("verification_uri_complete")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| body.get("verification_uri").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string();
        if device_code.is_empty() || user_code.is_empty() || verification_url.is_empty() {
            return ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::DeviceSignIn,
                detail: None,
                error: Some(
                    "GitHub did not return a usable device code. Try again in a moment."
                        .to_string(),
                ),
            };
        }
        let interval = body
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(1);

        let session_id = Uuid::new_v4().to_string();
        let session = LoginSession {
            rail_id: "copilot_sdk".to_string(),
            phase: ProviderLoginPhase::Pending,
            authorization_url: Some(verification_url),
            user_code: Some(user_code),
            device_code: Some(device_code),
            started_at: Instant::now(),
            child: None,
            agy_stdin: None,
            detail: Some(
                "Open the GitHub URL, enter the device code, and approve access. KumoBot detects completion automatically; there is no token to copy or paste."
                    .to_string(),
            ),
            error: None,
        };
        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session_id.clone(), session);
        }

        tokio::spawn(poll_copilot_device_flow(
            Arc::clone(&self.sessions),
            self.vault.clone(),
            session_id.clone(),
            client_id,
            interval,
        ));

        self.status("copilot_sdk", Some(session_id)).await
    }

    async fn start_opencode(&self) -> ProviderLoginResponse {
        let Some(binary) = resolve_cli_binary("opencode") else {
            return ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::InstallCli,
                detail: None,
                error: Some("opencode CLI not found on PATH".to_string()),
            };
        };

        let mut child = match Command::new(&binary)
            .args([
                "auth",
                "login",
                "-p",
                "openai",
                "-m",
                "ChatGPT Pro/Plus (headless)",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                return ProviderLoginResponse {
                    ok: false,
                    session_id: None,
                    phase: ProviderLoginPhase::Failed,
                    authorization_url: None,
                    user_code: None,
                    setup_step: ProviderSetupStep::DeviceSignIn,
                    detail: None,
                    error: Some(format!("failed to start opencode auth login: {err}")),
                };
            }
        };

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let session_id = Uuid::new_v4().to_string();

        let session = LoginSession {
            rail_id: "acp_opencode".to_string(),
            phase: ProviderLoginPhase::Pending,
            authorization_url: None,
            user_code: None,
            device_code: None,
            started_at: Instant::now(),
            child: Some(child),
            agy_stdin: None,
            detail: Some("Waiting for OpenCode device authorization".to_string()),
            error: None,
        };

        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session_id.clone(), session);
        }

        if let (Some(out), Some(err)) = (stdout, stderr) {
            let mgr_sessions = Arc::clone(&self.sessions);
            let sid = session_id.clone();
            tokio::spawn(async move {
                read_opencode_prompts(mgr_sessions, sid, out, err).await;
            });
        }

        // Return immediately; UI polls for URL/code.
        self.status("acp_opencode", Some(session_id)).await
    }

    async fn start_antigravity(&self) -> ProviderLoginResponse {
        let Some(binary) = resolve_cli_binary("agy") else {
            return ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::InstallCli,
                detail: None,
                error: Some("agy CLI not found on PATH".to_string()),
            };
        };

        // The CLI's own paste flow: `agy login --no-browser` prints the Google
        // consent URL and then reads the authorization code (or the whole
        // callback URL) from stdin, which is exactly what a daemon can drive.
        // `agy --print hi` cannot: it hands the browser the redirect and has
        // no code to give back, so a sign-in started that way never finished
        // (and stdin=/dev/null only ever produced the paste prompt).
        let mut child = match Command::new(&binary)
            .args(["login", "--no-browser"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                return ProviderLoginResponse {
                    ok: false,
                    session_id: None,
                    phase: ProviderLoginPhase::Failed,
                    authorization_url: None,
                    user_code: None,
                    setup_step: ProviderSetupStep::PasteOAuthCode,
                    detail: None,
                    error: Some(format!("failed to start agy login: {err}")),
                };
            }
        };

        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let session_id = Uuid::new_v4().to_string();

        let session = LoginSession {
            rail_id: "acp_antigravity".to_string(),
            phase: ProviderLoginPhase::Pending,
            authorization_url: None,
            user_code: None,
            device_code: None,
            started_at: Instant::now(),
            child: Some(child),
            agy_stdin: stdin,
            detail: Some(
                "Waiting for the Google authorization code for the URL above".to_string(),
            ),
            error: None,
        };

        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session_id.clone(), session);
        }

        if let (Some(out), Some(err)) = (stdout, stderr) {
            let mgr_sessions = Arc::clone(&self.sessions);
            let sid = session_id.clone();
            tokio::spawn(async move {
                read_antigravity_prompts(mgr_sessions, sid, out, err).await;
            });
        }

        // Give the reader a beat to catch the OAuth URL before the first
        // status snapshot the UI sees.
        tokio::time::sleep(Duration::from_millis(400)).await;
        self.status("acp_antigravity", Some(session_id)).await
    }

    async fn status(&self, rail_id: &str, session_id: Option<String>) -> ProviderLoginResponse {
        let Some(session_id) = session_id.filter(|s| !s.trim().is_empty()) else {
            return ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: setup_step_after_install(rail_id),
                detail: None,
                error: Some("session_id is required for status".to_string()),
            };
        };

        let mut guard = self.sessions.lock().await;
        let Some(session) = guard.get_mut(&session_id) else {
            return ProviderLoginResponse {
                ok: false,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: setup_step_after_install(rail_id),
                detail: None,
                error: Some("login session not found or expired".to_string()),
            };
        };

        if session.rail_id != rail_id {
            return ProviderLoginResponse {
                ok: false,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: setup_step_after_install(rail_id),
                detail: None,
                error: Some("session_id does not match rail_id".to_string()),
            };
        }

        // A user-visible status request may pay for the provider's own
        // status probe; the background poll ticks do not.
        session.refresh_completion(true).await;

        ProviderLoginResponse {
            ok: session.phase != ProviderLoginPhase::Failed,
            session_id: Some(session_id),
            phase: session.phase,
            authorization_url: session.authorization_url.clone(),
            user_code: session.user_code.clone(),
            setup_step: if session.phase == ProviderLoginPhase::Completed {
                ProviderSetupStep::Ready
            } else {
                match rail_id {
                    "acp_opencode" => ProviderSetupStep::DeviceSignIn,
                    "acp_antigravity" => ProviderSetupStep::PasteOAuthCode,
                    "copilot_sdk" => ProviderSetupStep::DeviceSignIn,
                    _ => ProviderSetupStep::Ready,
                }
            },
            detail: session.detail.clone(),
            error: session.error.clone(),
        }
    }

    async fn submit_code(
        &self,
        rail_id: &str,
        session_id: Option<String>,
        auth_code: Option<String>,
    ) -> ProviderLoginResponse {
        let Some(session_id) = session_id.filter(|s| !s.trim().is_empty()) else {
            return ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::PasteOAuthCode,
                detail: None,
                error: Some("session_id is required".to_string()),
            };
        };
        let code = auth_code.unwrap_or_default().trim().to_string();
        if code.is_empty() {
            return ProviderLoginResponse {
                ok: false,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::PasteOAuthCode,
                detail: None,
                error: Some("auth_code is required".to_string()),
            };
        }

        let mut guard = self.sessions.lock().await;
        let Some(session) = guard.get_mut(&session_id) else {
            return ProviderLoginResponse {
                ok: false,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::PasteOAuthCode,
                detail: None,
                error: Some("login session not found or expired".to_string()),
            };
        };

        if session.rail_id != rail_id || rail_id != "acp_antigravity" {
            return ProviderLoginResponse {
                ok: false,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::PasteOAuthCode,
                detail: None,
                error: Some(
                    "No code paste is needed for this provider: finish the browser sign-in and the daemon polls until it completes."
                        .to_string(),
                ),
            };
        }

        // `agy login --no-browser` reads exactly one line from stdin: the
        // authorization code, or the whole callback URL (the CLI accepts
        // either). Hand it over and close the pipe so the CLI stops waiting.
        let Some(mut stdin) = session.agy_stdin.take() else {
            let authorization_url = session.authorization_url.clone();
            let detail = session.detail.clone();
            return ProviderLoginResponse {
                ok: false,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Pending,
                authorization_url,
                user_code: None,
                setup_step: ProviderSetupStep::PasteOAuthCode,
                detail,
                error: Some(
                    "The agy sign-in process is no longer waiting for a code; start sign-in again to get a fresh URL."
                        .to_string(),
                ),
            };
        };
        if let Err(err) = stdin.write_all(format!("{code}\n").as_bytes()).await {
            return ProviderLoginResponse {
                ok: false,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Failed,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::PasteOAuthCode,
                detail: None,
                error: Some(format!("Could not hand the code to agy: {err}")),
            };
        }
        let _ = stdin.flush().await;
        drop(stdin);
        drop(guard);

        // The token exchange answers in well under a second (measured 0.7 s
        // for a rejected code), so wait for it here: the UI then shows the
        // real verdict — signed in, or the CLI's own `Error: ...` line —
        // instead of a spinner that resolves on the next poll tick.
        let deadline = Instant::now() + SUBMIT_WAIT;
        loop {
            {
                let mut guard = self.sessions.lock().await;
                let Some(session) = guard.get_mut(&session_id) else {
                    return ProviderLoginResponse {
                        ok: false,
                        session_id: Some(session_id),
                        phase: ProviderLoginPhase::Failed,
                        authorization_url: None,
                        user_code: None,
                        setup_step: ProviderSetupStep::PasteOAuthCode,
                        detail: None,
                        error: Some("login session not found or expired".to_string()),
                    };
                };
                session.refresh_completion(false).await;
                if session.phase != ProviderLoginPhase::Pending {
                    break;
                }
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }

        self.status(rail_id, Some(session_id)).await
    }

    async fn cancel(&self, session_id: Option<String>) -> ProviderLoginResponse {
        let Some(session_id) = session_id.filter(|s| !s.trim().is_empty()) else {
            return ProviderLoginResponse {
                ok: false,
                session_id: None,
                phase: ProviderLoginPhase::Cancelled,
                authorization_url: None,
                user_code: None,
                setup_step: ProviderSetupStep::Ready,
                detail: None,
                error: Some("session_id is required".to_string()),
            };
        };

        let mut guard = self.sessions.lock().await;
        let rail_id = guard
            .get(&session_id)
            .map(|s| s.rail_id.clone())
            .unwrap_or_default();
        if let Some(mut session) = guard.remove(&session_id) {
            session.phase = ProviderLoginPhase::Cancelled;
            session.kill_child().await;
            let step = setup_step_after_install(&rail_id);
            return ProviderLoginResponse {
                ok: true,
                session_id: Some(session_id),
                phase: ProviderLoginPhase::Cancelled,
                authorization_url: None,
                user_code: None,
                setup_step: step,
                detail: Some("Login cancelled".to_string()),
                error: None,
            };
        }

        ProviderLoginResponse {
            ok: false,
            session_id: Some(session_id),
            phase: ProviderLoginPhase::Failed,
            authorization_url: None,
            user_code: None,
            setup_step: ProviderSetupStep::Ready,
            detail: None,
            error: Some("login session not found".to_string()),
        }
    }
}
