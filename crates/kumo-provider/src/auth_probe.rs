//! Cheap synchronous probes for whether an installed CLI is signed in.
//!
//! Every probe is bounded and cached: the provider catalog is rebuilt on each
//! `/api/providers` request, and an unbounded probe stalls that request for as
//! long as the CLI takes. `agy usage` refreshes quota over the network
//! (measured at 6.5 s here), so Antigravity answers from its local credential
//! file first and only falls back to the CLI.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::resolve_cli_binary;

/// Hard ceiling for one probe process.
const PROBE_TIMEOUT: Duration = Duration::from_millis(2_500);

/// `agy usage` performs a network quota round trip when signed in, which
/// the 2.5 s probe budget can miss (that budget only ever measured the
/// signed-out fast path, because the credential-file shortcut hid it).
const AGY_USAGE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a probe answer is reused before it is measured again. Long enough
/// that browsing the Providers tab never re-spawns a CLI, short enough that a
/// sign-in done outside KumoBot shows up on its own; the login/install paths
/// invalidate the cache explicitly so a state change is visible immediately.
const PROBE_CACHE_TTL: Duration = Duration::from_secs(300);

/// A remembered probe answer; `None` inside means "known to have no value".
type ProbeAnswer = Option<String>;
/// Probe answers keyed by probe, each with the instant it was measured.
type ProbeCache = HashMap<String, (Instant, ProbeAnswer)>;

static PROBE_CACHE: OnceLock<Mutex<ProbeCache>> = OnceLock::new();

fn probe_cache() -> &'static Mutex<ProbeCache> {
    PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Cached answer for `key`; `Some(None)` is a remembered "no value".
fn cache_get(key: &str) -> Option<Option<String>> {
    let guard = probe_cache().lock().ok()?;
    let (checked_at, value) = guard.get(key)?;
    (checked_at.elapsed() < PROBE_CACHE_TTL).then(|| value.clone())
}

fn cache_put(key: &str, value: Option<String>) {
    if let Ok(mut guard) = probe_cache().lock() {
        guard.insert(key.to_string(), (Instant::now(), value));
    }
}

/// Drop every cached probe answer.
///
/// Called after a sign-in or an install: those change exactly what the probes
/// report, and waiting out the TTL would show the user a stale setup step.
pub fn clear_probe_cache() {
    if let Ok(mut guard) = probe_cache().lock() {
        guard.clear();
    }
}

/// `true` when the Antigravity CLI has a Google account linked.
///
/// Cached: the catalog asks on every load and the answer changes only when the
/// user signs in or out.
pub fn antigravity_signed_in() -> bool {
    const KEY: &str = "antigravity_signed_in";
    if let Some(hit) = cache_get(KEY) {
        return hit.as_deref() == Some("1");
    }
    let signed_in = antigravity_signed_in_fresh();
    cache_put(KEY, Some(if signed_in { "1" } else { "0" }.to_string()));
    signed_in
}

/// Uncached variant for the login flow, which must observe a sign-in that
/// just completed instead of a value cached a minute ago.
///
/// The credential file is deliberately NOT consulted: `agy logout` clears
/// the CLI's own credential store but leaves `oauth_creds.json` with live
/// looking access/refresh tokens behind (verified 2026-12-12: tokens
/// present, `agy usage` already answering "Please sign in"). File
/// presence therefore proved a sign-in that no longer exists, and the
/// catalog kept the card Ready with no login button. `agy usage` is the
/// CLI's own honest answer, signed in or out.
pub fn antigravity_signed_in_fresh() -> bool {
    let Some(binary) = resolve_cli_binary("agy") else {
        return false;
    };
    run_bounded(&binary, &["usage"], AGY_USAGE_TIMEOUT).is_some_and(|output| output.success)
}

/// Google OAuth credential store the Antigravity/Gemini CLI writes on sign-in.
pub fn antigravity_creds_path() -> PathBuf {
    home_dir().join(".gemini").join("oauth_creds.json")
}

fn home_dir() -> PathBuf {
    ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.trim().is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// A credential file carrying an access or refresh token. Presence alone
/// no longer proves a live sign-in (`agy logout` leaves the file behind —
/// see `antigravity_signed_in_fresh`); kept for callers that need the raw
/// file signal, not as a signed-in verdict.
pub fn antigravity_has_credentials() -> bool {
    let Ok(text) = std::fs::read_to_string(antigravity_creds_path()) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    ["access_token", "refresh_token"].iter().any(|key| {
        value
            .get(*key)
            .and_then(|v| v.as_str())
            .is_some_and(|token| !token.trim().is_empty())
    })
}

/// `true` when `opencode models` prints at least one model id.
///
/// Cached: the probe spawns a Node CLI and costs a few hundred milliseconds.
pub fn opencode_lists_models() -> bool {
    const KEY: &str = "opencode_lists_models";
    if let Some(hit) = cache_get(KEY) {
        return hit.as_deref() == Some("1");
    }
    let lists_models = probe_opencode_models();
    cache_put(KEY, Some(if lists_models { "1" } else { "0" }.to_string()));
    lists_models
}

fn probe_opencode_models() -> bool {
    let Some(binary) = resolve_cli_binary("opencode") else {
        return false;
    };
    let Some(output) = run_bounded(&binary, &["models"], PROBE_TIMEOUT) else {
        return false;
    };
    if !output.success {
        return false;
    }
    output.stdout.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with('#') && !trimmed.contains(' ')
    })
}

/// Path to OpenCode's credential store (`~/.local/share/opencode/auth.json`).
pub fn opencode_auth_json_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_DATA_HOME") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("opencode").join("auth.json");
        }
    }
    // On Windows the daemon may run without HOME set; USERPROFILE is the
    // per-user home there, so it outranks the "." fallback.
    let home = ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.trim().is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local")
        .join("share")
        .join("opencode")
        .join("auth.json")
}

/// Non-empty `auth.json` means OpenCode has stored provider credentials.
pub fn opencode_has_auth_file() -> bool {
    let path = opencode_auth_json_path();
    std::fs::read_to_string(&path)
        .map(|s| {
            let trimmed = s.trim();
            trimmed.len() > 2 && trimmed != "{}" && trimmed != "null"
        })
        .unwrap_or(false)
}

/// Installed CLI version as reported by `<binary> --version`, parsed from
/// combined stdout/stderr (some CLIs print their version to stderr or exit
/// non-zero while still printing it). `None` when the binary is missing or
/// no dotted-numeric version appears in its output.
pub fn cli_version(binary_name: &str) -> Option<String> {
    let cache_key = format!("cli_version:{binary_name}");
    if let Some(hit) = cache_get(&cache_key) {
        return hit;
    }
    let version = probe_cli_version(binary_name);
    cache_put(&cache_key, version.clone());
    version
}

fn probe_cli_version(binary_name: &str) -> Option<String> {
    let binary = resolve_cli_binary(binary_name)?;
    let output = run_bounded(&binary, &["--version"], PROBE_TIMEOUT)?;
    parse_cli_version(&output.combined())
}

/// Extract the first dotted-numeric version token from CLI version output.
///
/// Handles the styles the supported CLIs print: `opencode v2.4.5`, a bare
/// `1.2.3`, and `agy version 1.0.0` (optional leading `v`). A token only
/// counts when, after an optional leading `v`, it starts with a digit and
/// the leading digit/dot run is at least two non-empty numeric components,
/// so prose numbers such as a year or a lone `1` are not mistaken for a
/// version. Trailing non-numeric suffixes (`-beta`, `,`) are dropped.
pub fn parse_cli_version(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let trimmed = token.trim_matches(|c| matches!(c, '(' | ')' | ',' | ';' | ':' | '"' | '\''));
        let candidate = match trimmed.strip_prefix(['v', 'V']) {
            Some(rest) if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) => rest,
            _ => trimmed,
        };
        if !candidate.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        let end = candidate
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(candidate.len());
        let version = candidate[..end].trim_end_matches('.');
        let mut parts = version.split('.');
        if parts.clone().count() >= 2
            && parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        {
            return Some(version.to_string());
        }
    }
    None
}

/// GitHub CLI sign-in that Copilot can actually reuse: an account is logged
/// in and the credential gh holds is not an installation token. A ghs_
/// token (GitHub App / Actions installation) is rejected by the Copilot API,
/// so treating binary presence or a bare login as ready would produce a
/// provider that looks connected and fails on the first request.
pub fn github_cli_signed_in_user() -> Option<String> {
    const KEY: &str = "github_cli_signed_in_user";
    if let Some(hit) = cache_get(KEY) {
        return hit;
    }
    let user = probe_github_cli_user();
    cache_put(KEY, user.clone());
    user
}

fn probe_github_cli_user() -> Option<String> {
    let binary = resolve_cli_binary("gh")?;
    let output = run_bounded(&binary, &["auth", "status"], PROBE_TIMEOUT)?;
    // gh auth status reports on stderr on some versions and stdout on
    // others; the parse below only cares about the combined text.
    parse_github_cli_status(&output.combined())
}

/// Extracts the logged-in account from gh auth status output, rejecting
/// installation tokens (ghs_...) that Copilot refuses.
pub fn parse_github_cli_status(text: &str) -> Option<String> {
    let mut account: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.split("Logged in to github.com account ").nth(1) {
            account = rest.split_whitespace().next().map(str::to_string);
        } else if let Some(rest) = trimmed.split("Logged in to github.com as ").nth(1) {
            account = rest.split_whitespace().next().map(str::to_string);
        }
        if let Some(rest) = trimmed.split("Token:").nth(1) {
            if let Some(kind) = rest.split_whitespace().next() {
                if kind.starts_with("ghs_") {
                    return None;
                }
            }
        }
    }
    account.filter(|a| !a.is_empty())
}

/// Result of a bounded probe run, with both pipes drained.
struct ProbeOutput {
    success: bool,
    stdout: String,
    stderr: String,
}

impl ProbeOutput {
    /// stdout followed by stderr, because some CLIs print their answer on
    /// stderr or print a version and then exit non-zero.
    fn combined(&self) -> String {
        let mut text = self.stdout.clone();
        text.push_str(&self.stderr);
        text
    }
}

/// Run a probe CLI under a hard timeout.
///
/// Both pipes are drained on their own threads, because waiting for exit
/// before reading deadlocks as soon as the CLI fills the OS pipe buffer. The
/// child is killed once `timeout` elapses, so a probe that blocks on the
/// network can never hold the caller (an HTTP handler) hostage. `None` means
/// the binary could not be spawned at all; a killed probe reports
/// `success: false`.
fn run_bounded(binary: &Path, args: &[&str], timeout: Duration) -> Option<ProbeOutput> {
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;

    fn drainable<T: Read + Send + 'static>(pipe: T) -> Box<dyn Read + Send> {
        Box::new(pipe)
    }

    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut raw = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut raw);
            }
            String::from_utf8_lossy(&raw).into_owned()
        })
    };
    let stdout_reader = drain(child.stdout.take().map(drainable));
    let stderr_reader = drain(child.stderr.take().map(drainable));

    let deadline = Instant::now() + timeout;
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(finished)) => {
                status = Some(finished);
                break;
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }

    Some(ProbeOutput {
        success: status.is_some_and(|finished| finished.success()),
        stdout: stdout_reader.join().unwrap_or_default(),
        stderr: stderr_reader.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_auth_path_is_under_home() {
        let path = opencode_auth_json_path();
        assert!(path.ends_with("opencode/auth.json"));
    }

    #[test]
    fn parse_github_cli_status_reads_modern_and_legacy_formats() {
        let modern = "  \u{2713} Logged in to github.com account Winterus20 (keyring)\n    - Active account: true\n    - Token: gho_************************************";
        assert_eq!(
            parse_github_cli_status(modern).as_deref(),
            Some("Winterus20")
        );

        let legacy = "github.com\n  \u{2713} Logged in to github.com as Winterus20 (keyring)";
        assert_eq!(
            parse_github_cli_status(legacy).as_deref(),
            Some("Winterus20")
        );
    }

    #[test]
    fn parse_github_cli_status_rejects_installation_tokens_and_logouts() {
        let installation = "  \u{2713} Logged in to github.com account Winterus20 (keyring)\n    - Token: ghs_************************************";
        assert_eq!(parse_github_cli_status(installation), None);

        let logged_out = "You are not logged into any GitHub hosts. Run gh auth login";
        assert_eq!(parse_github_cli_status(logged_out), None);
    }

    #[test]
    fn parse_cli_version_handles_supported_output_styles() {
        assert_eq!(
            parse_cli_version("opencode v2.4.5").as_deref(),
            Some("2.4.5")
        );
        assert_eq!(parse_cli_version("1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(
            parse_cli_version("agy version 1.0.0").as_deref(),
            Some("1.0.0")
        );
        // Leading prose and a later version: the first dotted token wins.
        assert_eq!(
            parse_cli_version("some cli\nrelease 2026 build v0.10.2 (abc)").as_deref(),
            Some("0.10.2")
        );
        // A trailing suffix does not hide the numeric version.
        assert_eq!(
            parse_cli_version("opencode v2.4.6-beta.1").as_deref(),
            Some("2.4.6")
        );
    }

    #[test]
    fn parse_cli_version_rejects_non_versions() {
        assert_eq!(parse_cli_version(""), None);
        assert_eq!(parse_cli_version("opencode"), None);
        assert_eq!(parse_cli_version("version 1 of the cli"), None);
        assert_eq!(parse_cli_version("no numbers at all"), None);
    }

    #[test]
    fn probes_return_false_when_binary_missing() {
        // These names should not resolve on a clean CI host unless installed;
        // the functions must not panic when the binary is absent.
        let _ = antigravity_signed_in();
        let _ = opencode_lists_models();
    }

    #[test]
    fn antigravity_creds_path_is_the_gemini_oauth_store() {
        let path = antigravity_creds_path();
        assert!(path.ends_with("oauth_creds.json"), "{}", path.display());
        assert_eq!(
            path.parent().and_then(|p| p.file_name()),
            Some(std::ffi::OsStr::new(".gemini"))
        );
    }

    #[test]
    fn probe_cache_remembers_hits_and_empty_answers() {
        let key = "unit_test_probe_cache_key";
        assert!(cache_get(key).is_none());
        cache_put(key, Some("value".to_string()));
        assert_eq!(cache_get(key), Some(Some("value".to_string())));
        // `Some(None)` is a cached "no value" and must stay distinguishable.
        cache_put(key, None);
        assert_eq!(cache_get(key), Some(None));
    }

    #[test]
    fn run_bounded_reports_none_for_a_missing_binary() {
        let missing = Path::new("kumo-probe-binary-that-does-not-exist");
        assert!(run_bounded(missing, &["--version"], PROBE_TIMEOUT).is_none());
    }

    #[test]
    fn run_bounded_kills_a_probe_that_exceeds_the_deadline() {
        // A probe that blocks far longer than the deadline must still return
        // promptly: this is the regression guard for the unbounded `agy usage`
        // probe that stalled the provider catalog.
        let Some(sleeper) = sleep_binary() else {
            return;
        };
        let started = Instant::now();
        let output = run_bounded(&sleeper.0, &sleeper.1, Duration::from_millis(300));
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(5), "probe ran {elapsed:?}");
        if let Some(output) = output {
            assert!(!output.success, "a killed probe cannot report success");
        }
    }

    /// A portable "sleep 10" invocation for the timeout test.
    fn sleep_binary() -> Option<(PathBuf, Vec<&'static str>)> {
        #[cfg(windows)]
        {
            Some((resolve_cli_binary("ping")?, vec!["-n", "10", "127.0.0.1"]))
        }
        #[cfg(not(windows))]
        {
            Some((resolve_cli_binary("sleep")?, vec!["10"]))
        }
    }
}
