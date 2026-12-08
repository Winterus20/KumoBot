//! Whitelisted interactive login sessions for provider CLIs (OpenCode device
//! flow, Antigravity OAuth code paste).

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::{
    ProviderLoginAction, ProviderLoginPhase, ProviderLoginRequest, ProviderLoginResponse,
    ProviderSetupStep,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::auth_probe::{antigravity_signed_in, opencode_has_auth_file, opencode_lists_models};
use super::resolve_cli_binary;

const SESSION_TTL: Duration = Duration::from_secs(15 * 60);
const READ_IDLE_FAIL: Duration = Duration::from_secs(90);

/// Rails the login endpoint may manage. Everything else must use Vault/manual steps.
pub fn login_rail_allowed(rail_id: &str) -> bool {
    matches!(rail_id.trim(), "acp_opencode" | "acp_antigravity")
}

/// Setup step to surface right after a successful CLI install.
pub fn setup_step_after_install(rail_id: &str) -> ProviderSetupStep {
    match rail_id.trim() {
        "acp_opencode" => {
            if opencode_lists_models() {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::DeviceSignIn
            }
        }
        "acp_antigravity" => {
            if antigravity_signed_in() {
                ProviderSetupStep::Ready
            } else {
                ProviderSetupStep::PasteOAuthCode
            }
        }
        "copilot_sdk" => ProviderSetupStep::VaultToken,
        _ => ProviderSetupStep::Ready,
    }
}

#[derive(Clone)]
pub struct ProviderLoginManager {
    sessions: Arc<Mutex<HashMap<String, LoginSession>>>,
}

impl Default for ProviderLoginManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderLoginManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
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
                error: Some(format!(
                    "'{rail_id}' does not support daemon-managed login"
                )),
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
        if rail_id == "acp_antigravity" && antigravity_signed_in() {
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

    async fn status(
        &self,
        rail_id: &str,
        session_id: Option<String>,
    ) -> ProviderLoginResponse {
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
                error: Some("code submission is only supported for Antigravity".to_string()),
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
        if self.phase == ProviderLoginPhase::Completed || self.phase == ProviderLoginPhase::Failed
        {
            return;
        }

        let signed_in = match self.rail_id.as_str() {
            "acp_opencode" => opencode_has_auth_file(),
            "acp_antigravity" => antigravity_signed_in(),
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
                        self.error = Some("Login process exited before credentials were stored".to_string());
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

async fn ingest_opencode_line(sessions: &Arc<SessionMap>,
    session_id: &str,
    raw: &str,
) {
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

async fn ingest_antigravity_line(sessions: &Arc<SessionMap>,
    session_id: &str,
    raw: &str,
) {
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
        let (url, code) = parse_opencode_device_line(
            cleaned
                .lines()
                .find(|l| l.contains("Go to:"))
                .unwrap(),
        );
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
            Some(
                "https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=abc"
            )
        );
    }

    #[test]
    fn setup_step_after_install_matches_rail_auth_shape() {
        // Copilot never installs a CLI — install response still points at Vault.
        assert_eq!(
            setup_step_after_install("copilot_sdk"),
            ProviderSetupStep::VaultToken
        );
        assert_eq!(
            setup_step_after_install("token_harbor"),
            ProviderSetupStep::Ready
        );
    }

    #[test]
    fn login_whitelist_is_closed() {
        assert!(login_rail_allowed("acp_opencode"));
        assert!(login_rail_allowed("acp_antigravity"));
        assert!(!login_rail_allowed("copilot_sdk"));
        assert!(!login_rail_allowed("token_harbor"));
    }
}