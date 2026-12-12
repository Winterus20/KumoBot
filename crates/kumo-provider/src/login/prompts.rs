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
                    // A poll tick stays free: only a user-visible status request
                // pays for the provider's own status probe.
                s.refresh_completion(false).await;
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

/// Drain an `agy login --no-browser` session for its whole life.
///
/// The consent URL arrives on stdout and the diagnostics (`Error: token
/// exchange failed: ...` on a rejected code) on stderr, so both pipes are
/// read here and neither may be dropped early: closing one turns the CLI's
/// next write into a broken pipe and kills the sign-in it was reporting on.
pub(super) async fn read_antigravity_prompts(
    sessions: Arc<SessionMap>,
    session_id: String,
    stdout: tokio::process::ChildStdout,
    stderr: tokio::process::ChildStderr,
) {
    let mut out_lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let deadline = Instant::now() + SESSION_TTL;
    let mut out_open = true;
    let mut err_open = true;

    loop {
        // A closed pipe must stop being polled: `next_line` would return
        // `None` immediately forever and starve the tick below.
        if Instant::now() > deadline || (!out_open && !err_open) {
            break;
        }
        tokio::select! {
            line = out_lines.next_line(), if out_open => {
                match line {
                    Ok(Some(raw)) => ingest_antigravity_line(&sessions, &session_id, &raw).await,
                    Ok(None) | Err(_) => out_open = false,
                }
            }
            line = err_lines.next_line(), if err_open => {
                match line {
                    Ok(Some(raw)) => ingest_antigravity_line(&sessions, &session_id, &raw).await,
                    Ok(None) | Err(_) => err_open = false,
                }
            }
            () = tokio::time::sleep(Duration::from_millis(400)) => {
                let mut guard = sessions.lock().await;
                let Some(session) = guard.get_mut(&session_id) else {
                    return;
                };
                session.refresh_completion(false).await;
                if matches!(
                    session.phase,
                    ProviderLoginPhase::Completed
                        | ProviderLoginPhase::Failed
                        | ProviderLoginPhase::Cancelled
                ) {
                    return;
                }
            }
        }
    }

    // Both pipes closed means the CLI finished; fold its exit status into the
    // session so a poll that lands after this task ends still sees the verdict.
    let mut guard = sessions.lock().await;
    if let Some(session) = guard.get_mut(&session_id) {
        session.refresh_completion(false).await;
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
    if let Some(text) = antigravity_error_line(&line) {
        // `agy` prints a glog line first (`unified_oauth.go:269] ...
        // token exchange failed`) and the user-facing `Error: ...` line
        // after it, so an explicit error outranks the earlier noise and
        // noise never overwrites an explicit error.
        let explicit = text.starts_with("Error:");
        let text = text.trim_start_matches("Error:").trim().to_string();
        let mut guard = sessions.lock().await;
        if let Some(s) = guard.get_mut(session_id) {
            let kept_explicit = s.error.as_deref().is_some_and(|e| e.starts_with("Error:"));
            if explicit || !kept_explicit {
                s.error = Some(if explicit {
                    format!("Error: {text}")
                } else {
                    text
                });
            }
        }
    }
}

/// A CLI diagnostic worth showing the user when the sign-in fails.
pub(super) fn antigravity_error_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let interesting = trimmed.starts_with("Error:")
        || lower.contains("token exchange failed")
        || lower.contains("invalid_grant");
    interesting.then(|| trimmed.to_string())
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
