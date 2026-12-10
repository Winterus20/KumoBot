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
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use uuid::Uuid;

use kumo_security::Vault;

use super::auth_probe::{antigravity_signed_in_fresh, opencode_has_auth_file};
use super::catalog::find_first_secret;
use super::resolve_cli_binary;

const SESSION_TTL: Duration = Duration::from_secs(15 * 60);
const READ_IDLE_FAIL: Duration = Duration::from_secs(90);

// Muse device flow (RFC 8628 against github.com). The daemon polls
// the token endpoint itself, so no CLI binary and no PTY are involved; on
// approval the long-lived OAuth token is validated against the Copilot token
// exchange and stored in the Vault as github_copilot_token.
const COPILOT_DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const COPILOT_ACCESS_TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const COPILOT_TOKEN_EXCHANGE_URL: &str = "https://api.github.com/copilot_internal/v2/token";
const GITHUB_USER_URL: &str = "https://api.github.com/user";
/// OAuth client id used when the deployment has not registered its own
/// GitHub OAuth App. This is the well-known Copilot integration client id
/// (the VS Code Copilot app) that Copilot token fetchers use with the
/// read:user scope; KUMOBOT_COPILOT_OAUTH_CLIENT_ID overrides it so a
/// deployment can use its own registered OAuth App instead.
const COPILOT_DEFAULT_OAUTH_CLIENT_ID: &str = "Iv1.b507a08c87ecfe98";
const COPILOT_OAUTH_CLIENT_ID_ENV: &str = "KUMOBOT_COPILOT_OAUTH_CLIENT_ID";

fn copilot_oauth_client_id() -> String {
    match std::env::var(COPILOT_OAUTH_CLIENT_ID_ENV) {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => COPILOT_DEFAULT_OAUTH_CLIENT_ID.to_string(),
    }
}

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

        // `agy --print` writes the Google OAuth prompt to stderr. A *piped*
        // stdin makes this CLI exit immediately with a short "sign in" error
        // (verified against agy 1.5.x); `/dev/null` stdin shows the URL and
        // waits ~60s for the browser OAuth to complete. Paste-via-stdin is
        // therefore unavailable without a PTY — the UI must open the URL and
        // we poll `agy usage` until signed in.
        let mut child = match Command::new(&binary)
            .arg("--print")
            .arg("hi")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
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
                    error: Some(format!("failed to start agy login probe: {err}")),
                };
            }
        };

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
            agy_stdin: None,
            detail: Some(
                "Open the Google URL to finish sign-in. This CLI rejects piped stdin, so code paste is unavailable — complete the browser flow, then wait for Ready."
                    .to_string(),
            ),
            error: None,
        };

        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session_id.clone(), session);
        }

        if let Some(err) = stderr {
            let mgr_sessions = Arc::clone(&self.sessions);
            let sid = session_id.clone();
            tokio::spawn(async move {
                read_antigravity_prompts(mgr_sessions, sid, err).await;
            });
        }

        // Give the stderr reader a beat to catch the OAuth URL before the first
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

        session.refresh_completion().await;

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

        let _ = code;
        // Honest limitation: `agy` aborts when stdin is a pipe, so the daemon
        // starts login with stdin=/dev/null and cannot feed a pasted code
        // without a PTY. The browser OAuth URL + `agy usage` poll is the path.
        ProviderLoginResponse {
            ok: false,
            session_id: Some(session_id),
            phase: ProviderLoginPhase::Pending,
            authorization_url: session.authorization_url.clone(),
            user_code: None,
            setup_step: ProviderSetupStep::PasteOAuthCode,
            detail: session.detail.clone(),
            error: Some(
                "Antigravity rejects piped stdin for code paste. Open the authorization URL in a browser; this session polls until `agy usage` succeeds."
                    .to_string(),
            ),
        }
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

type SessionMap = Mutex<HashMap<String, LoginSession>>;

struct LoginSession {
    rail_id: String,
    phase: ProviderLoginPhase,
    authorization_url: Option<String>,
    user_code: Option<String>,
    // GitHub device flow only: polled by a background task, never exposed.
    device_code: Option<String>,
    started_at: Instant,
    child: Option<Child>,
    agy_stdin: Option<tokio::process::ChildStdin>,
    detail: Option<String>,
    error: Option<String>,
}

impl LoginSession {
    async fn kill_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
        }
        self.agy_stdin = None;
    }

    async fn refresh_completion(&mut self) {
        if self.phase == ProviderLoginPhase::Completed || self.phase == ProviderLoginPhase::Failed {
            return;
        }

        let signed_in = match self.rail_id.as_str() {
            "acp_opencode" => opencode_has_auth_file(),
            "acp_antigravity" => antigravity_signed_in_fresh(),
            _ => false,
        };

        if signed_in {
            self.phase = ProviderLoginPhase::Completed;
            self.detail = Some("Signed in successfully".to_string());
            self.error = None;
            self.kill_child().await;
            return;
        }

        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => {
                    self.phase = ProviderLoginPhase::Completed;
                    self.detail = Some("Login process finished".to_string());
                    self.error = None;
                    self.kill_child().await;
                }
                Ok(Some(_)) => {
                    if self.phase == ProviderLoginPhase::Pending {
                        self.phase = ProviderLoginPhase::Failed;
                        self.error =
                            Some("Login process exited before credentials were stored".to_string());
                    }
                    self.kill_child().await;
                }
                Ok(None) => {}
                Err(_) => {}
            }
        }

        if self.started_at.elapsed() > SESSION_TTL && self.phase == ProviderLoginPhase::Pending {
            self.phase = ProviderLoginPhase::Failed;
            self.error = Some("Login timed out".to_string());
            self.kill_child().await;
        }
    }
}

fn copilot_completed(detail: String) -> ProviderLoginResponse {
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
async fn gh_auth_token() -> Option<String> {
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
async fn validate_copilot_token(token: &str) -> Option<String> {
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
enum CopilotPoll {
    Token(String),
    Pending,
    SlowDown,
    Failed(String),
}

/// Maps one GitHub token-endpoint response onto the poll loop outcomes.
/// GitHub answers authorization_pending while the user is in the browser and
/// access_denied / expired_token when the flow can never succeed.
fn classify_copilot_token_poll(body: &Value) -> CopilotPoll {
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
async fn poll_copilot_device_flow(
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

async fn read_opencode_prompts(
    sessions: Arc<SessionMap>,
    session_id: String,
    stdout: tokio::process::ChildStdout,
    stderr: tokio::process::ChildStderr,
) {
    let mut lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let deadline = Instant::now() + READ_IDLE_FAIL;

    loop {
        if Instant::now() > deadline {
            break;
        }
        tokio::select! {
            line = lines.next_line() => {
                if let Ok(Some(raw)) = line {
                    ingest_opencode_line(&sessions, &session_id, &raw).await;
                } else {
                    break;
                }
            }
            err_line = err_lines.next_line() => {
                if let Ok(Some(raw)) = err_line {
                    ingest_opencode_line(&sessions, &session_id, &raw).await;
                }
            }
            () = tokio::time::sleep(Duration::from_millis(200)) => {
                let mut guard = sessions.lock().await;
                if let Some(s) = guard.get_mut(&session_id) {
                    s.refresh_completion().await;
                    if s.authorization_url.is_some() && s.user_code.is_some() {
                        break;
                    }
                }
            }
        }
    }
}

async fn ingest_opencode_line(sessions: &Arc<SessionMap>, session_id: &str, raw: &str) {
    let line = strip_ansi(raw);
    let (url, code) = parse_opencode_device_line(&line);
    if url.is_none() && code.is_none() {
        return;
    }
    let mut guard = sessions.lock().await;
    if let Some(s) = guard.get_mut(session_id) {
        if let Some(url) = url {
            s.authorization_url = Some(url);
        }
        if let Some(code) = code {
            s.user_code = Some(code);
        }
    }
}

/// Parse an OpenCode headless device-auth line into `(login_url, user_code)`.
fn parse_opencode_device_line(line: &str) -> (Option<String>, Option<String>) {
    let trimmed = line.trim();
    // OpenCode prints either plain `Go to:` / `Enter code:` or a bullet prefix.
    for prefix in ["●  Go to:", "Go to:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let url = rest.trim();
            if !url.is_empty() {
                return (Some(url.to_string()), None);
            }
        }
    }
    for prefix in ["●  Enter code:", "Enter code:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let code = rest.trim();
            if !code.is_empty() {
                return (None, Some(code.to_string()));
            }
        }
    }
    (None, None)
}

async fn read_antigravity_prompts(
    sessions: Arc<SessionMap>,
    session_id: String,
    stderr: tokio::process::ChildStderr,
) {
    let mut err_lines = BufReader::new(stderr).lines();
    let deadline = Instant::now() + READ_IDLE_FAIL;
    let mut saw_url = false;

    // Keep the stderr pipe open for the whole login session. Dropping it early
    // (once the URL is parsed) can SIGPIPE/`agy` into an immediate non-zero exit
    // and the UI then loses the chance to paste an authorization code.
    loop {
        if Instant::now() > deadline {
            break;
        }
        tokio::select! {
            err_line = err_lines.next_line() => {
                match err_line {
                    Ok(Some(raw)) => {
                        ingest_antigravity_line(&sessions, &session_id, &raw).await;
                        let guard = sessions.lock().await;
                        if guard
                            .get(&session_id)
                            .and_then(|s| s.authorization_url.as_ref())
                            .is_some()
                        {
                            saw_url = true;
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
            () = tokio::time::sleep(Duration::from_millis(300)) => {
                let mut guard = sessions.lock().await;
                let Some(s) = guard.get_mut(&session_id) else {
                    break;
                };
                s.refresh_completion().await;
                if matches!(
                    s.phase,
                    ProviderLoginPhase::Completed
                        | ProviderLoginPhase::Failed
                        | ProviderLoginPhase::Cancelled
                ) {
                    break;
                }
                if s.authorization_url.is_some() {
                    saw_url = true;
                }
                // Once we have the URL, stop actively parsing but keep this task
                // (and thus the stderr pipe) alive until the session ends.
                if saw_url {
                    drop(guard);
                    loop {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let mut guard = sessions.lock().await;
                        let Some(s) = guard.get_mut(&session_id) else {
                            return;
                        };
                        s.refresh_completion().await;
                        if matches!(
                            s.phase,
                            ProviderLoginPhase::Completed
                                | ProviderLoginPhase::Failed
                                | ProviderLoginPhase::Cancelled
                        ) {
                            return;
                        }
                        if s.started_at.elapsed() > SESSION_TTL {
                            return;
                        }
                    }
                }
            }
        }
    }
}

async fn ingest_antigravity_line(sessions: &Arc<SessionMap>, session_id: &str, raw: &str) {
    let line = strip_ansi(raw);
    if let Some(url) = extract_url(&line) {
        let mut guard = sessions.lock().await;
        if let Some(s) = guard.get_mut(session_id) {
            s.authorization_url = Some(url);
        }
    }
}

fn extract_url(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let rest = &line[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next() == Some('[') {
                for ch in chars.by_ref() {
                    if ch == 'm' {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_removes_color_codes() {
        let raw = "\u{1b}[0m\u{1b}[1mGo to: https://example.com\u{1b}[0m";
        assert!(strip_ansi(raw).contains("Go to:"));
    }

    #[test]
    fn extract_url_finds_https_segment() {
        let line = "visit https://accounts.google.com/o/oauth2/auth?x=1 now";
        assert!(extract_url(line)
            .unwrap()
            .starts_with("https://accounts.google.com"));
    }

    #[test]
    fn parse_opencode_device_lines_from_real_cli_output() {
        let colored = "\u{1b}[0m\n●  Go to: https://auth.openai.com/codex/device\n";
        let cleaned = strip_ansi(colored);
        let (url, code) =
            parse_opencode_device_line(cleaned.lines().find(|l| l.contains("Go to:")).unwrap());
        assert_eq!(url.as_deref(), Some("https://auth.openai.com/codex/device"));
        assert_eq!(code, None);

        let (url, code) = parse_opencode_device_line("●  Enter code: Q42T-WT5LD");
        assert_eq!(url, None);
        assert_eq!(code.as_deref(), Some("Q42T-WT5LD"));

        let (url, code) = parse_opencode_device_line("Go to: https://auth.openai.com/codex/device");
        assert_eq!(url.as_deref(), Some("https://auth.openai.com/codex/device"));
        assert_eq!(code, None);
    }

    #[test]
    fn parse_antigravity_oauth_url_from_prompt() {
        let line = "  https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=abc";
        assert_eq!(
            extract_url(line).as_deref(),
            Some("https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=abc")
        );
    }

    #[test]
    fn setup_step_after_install_matches_rail_auth_shape() {
        // Copilot never installs a CLI; the next step is GitHub device sign-in
        // (pasting a Vault token remains a fallback in the UI).
        assert_eq!(
            setup_step_after_install("copilot_sdk"),
            ProviderSetupStep::DeviceSignIn
        );
        // opencode needs no sign-in after install: the free tier is ready.
        assert_eq!(
            setup_step_after_install("acp_opencode"),
            ProviderSetupStep::Ready
        );
        assert_eq!(
            setup_step_after_install("token_harbor"),
            ProviderSetupStep::Ready
        );
    }

    #[test]
    fn classify_copilot_token_poll_maps_github_responses() {
        use serde_json::json;
        assert_eq!(
            classify_copilot_token_poll(&json!({"access_token": "gho_x"})),
            CopilotPoll::Token("gho_x".to_string())
        );
        assert_eq!(
            classify_copilot_token_poll(&json!({"error": "authorization_pending"})),
            CopilotPoll::Pending
        );
        assert_eq!(
            classify_copilot_token_poll(&json!({})),
            CopilotPoll::Pending
        );
        assert_eq!(
            classify_copilot_token_poll(&json!({"error": "slow_down"})),
            CopilotPoll::SlowDown
        );
        assert!(matches!(
            classify_copilot_token_poll(&json!({"error": "access_denied"})),
            CopilotPoll::Failed(_)
        ));
        assert!(matches!(
            classify_copilot_token_poll(&json!({"error": "expired_token"})),
            CopilotPoll::Failed(_)
        ));
    }

    #[test]
    fn copilot_oauth_client_id_prefers_env_override() {
        // The default is the well-known Copilot integration client id; the
        // env override path is exercised by setting a real value here.
        std::env::set_var(COPILOT_OAUTH_CLIENT_ID_ENV, "Ov-test-client");
        assert_eq!(copilot_oauth_client_id(), "Ov-test-client");
        std::env::remove_var(COPILOT_OAUTH_CLIENT_ID_ENV);
        assert_eq!(copilot_oauth_client_id(), COPILOT_DEFAULT_OAUTH_CLIENT_ID);
    }
    #[test]
    fn login_whitelist_is_closed() {
        assert!(login_rail_allowed("acp_opencode"));
        assert!(login_rail_allowed("acp_antigravity"));
        assert!(login_rail_allowed("copilot_sdk"));
        assert!(!login_rail_allowed("token_harbor"));
    }
}
