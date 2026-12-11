use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::ProviderLoginPhase;
use tokio::io::{AsyncBufReadExt, BufReader};

use super::session::SessionMap;
use super::{READ_IDLE_FAIL, SESSION_TTL};

pub(super) async fn read_opencode_prompts(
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
pub(super) fn parse_opencode_device_line(line: &str) -> (Option<String>, Option<String>) {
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

pub(super) async fn read_antigravity_prompts(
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

pub(super) fn extract_url(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let rest = &line[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

pub(super) fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI runs to a final byte (0x40-0x7E), not only the `m` of SGR:
            // cursor/show/hide sequences (`ESC[999D`, `ESC[?25h`) ending at
            // that `m` would swallow the text after them.
            Some('[') => {
                for ch in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&ch) {
                        break;
                    }
                }
            }
            // OSC runs until BEL or ST (ESC \\).
            Some(']') => {
                let mut esc = false;
                for ch in chars.by_ref() {
                    if ch == '\u{7}' || (esc && ch == '\\') {
                        break;
                    }
                    esc = ch == '\u{1b}';
                }
            }
            Some(_) | None => {}
        }
    }
    out
}
