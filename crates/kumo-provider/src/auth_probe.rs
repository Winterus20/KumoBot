//! Cheap synchronous probes for whether an installed CLI is signed in.
//!
//! Every probe is bounded and cached: the provider catalog is rebuilt on each
//! `/api/providers` request, and an unbounded probe stalls that request for as
//! long as the CLI takes. Antigravity answers with `agy login --status`
//! (measured 0.25 s, exit 0 only when an account is signed in) rather than
//! `agy usage`, which spends 6.5 s on a quota round trip.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::resolve_cli_binary;

/// Hard ceiling for one probe process.
const PROBE_TIMEOUT: Duration = Duration::from_millis(2_500);

/// How long the killed child's pipe readers may keep draining before their
/// output is discarded (M7): a grandchild process (the node behind an npm
/// shim) can outlive the killed child while holding the pipes open, and an
/// unbounded wait would stall the probe — and through it the catalog
/// request — past the timeout.
const DRAIN_GRACE: Duration = Duration::from_secs(1);

/// Bound for the Windows `taskkill` call in `kill_probe_tree` (MAJOR #1):
/// `taskkill` itself can wedge on a dying tree; past this the probe gives
/// up waiting (see the known boundary noted there).
#[cfg(windows)]
const TASKKILL_TIMEOUT: Duration = Duration::from_millis(500);

/// Per-pipe byte ceiling retained from a probe run (M1). Every consumer of
/// `ProbeOutput` reads only the head of the output (the version token, the
/// first `gh` account line, the cursor/claude JSON verdict, the first
/// `opencode models` lines), and measured probe outputs are a few KiB, so
/// 256 KiB is generous headroom that still stops a chatty (grand)child from
/// growing the drain thread's `Vec` without bound while it holds the pipes.
const PROBE_OUTPUT_CAP: usize = 256 * 1024;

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

/// Codex sign-in changes only through the user's own terminal (`codex login`
/// / `codex logout`); the daemon never observes that transition (ADR 0006),
/// so this probe re-checks far more often than the install-probe TTL rather
/// than trailing a terminal sign-in change by minutes (MINOR-7). The probe
/// itself is a sub-second `codex login status` spawn.
const CODEX_PROBE_TTL: Duration = Duration::from_secs(60);

/// Grok/Cursor sign-in also happens only in the user's terminal (`grok
/// login` / `cursor-agent login`), so the daemon sees it a beat late:
/// 60 s keeps the card honest without re-spawning on every catalog load.
const LOGIN_PROBE_TTL: Duration = Duration::from_secs(60);

/// How long an inconclusive cursor probe (no spawn, timeout kill, non-zero
/// exit: M5) is remembered before it is retried (MINOR #4): short enough
/// that a transient failure heals quickly, long enough that a burst of
/// catalog requests does not re-spawn a wedged CLI every time.
const CURSOR_INCONCLUSIVE_TTL: Duration = Duration::from_secs(5);

/// Cached answer for `key`; `Some(None)` is a remembered "no value".
fn cache_get(key: &str) -> Option<Option<String>> {
    cache_get_with_ttl(key, PROBE_CACHE_TTL)
}

fn cache_get_with_ttl(key: &str, ttl: Duration) -> Option<Option<String>> {
    let guard = probe_cache().lock().ok()?;
    let (checked_at, value) = guard.get(key)?;
    (checked_at.elapsed() < ttl).then(|| value.clone())
}

fn cache_put(key: &str, value: Option<String>) {
    if let Ok(mut guard) = probe_cache().lock() {
        guard.insert(key.to_string(), (Instant::now(), value));
    }
}

fn cache_remove(key: &str) {
    if let Ok(mut guard) = probe_cache().lock() {
        guard.remove(key);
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
/// `agy login --status` is the CLI's own verdict and the cheapest honest
/// one: exit 0 signed in, exit 1 with "not signed in" otherwise (measured
/// 0.25 s; `agy usage` needs 6.5 s because it refreshes quota over the
/// network). The credential file is deliberately NOT consulted: `agy logout`
/// clears the CLI's own credential store but leaves `oauth_creds.json` with
/// live looking access/refresh tokens behind (verified 2026-12-12: tokens
/// present, the CLI already answering "Please sign in"). File presence
/// therefore proved a sign-in that no longer exists, and the catalog kept the
/// card Ready with no login button.
pub fn antigravity_signed_in_fresh() -> bool {
    let Some(binary) = resolve_cli_binary("agy") else {
        return false;
    };
    run_bounded(&binary, &["login", "--status"], PROBE_TIMEOUT).is_some_and(|output| output.success)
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

/// `HOME`, else `USERPROFILE`, when set and non-blank; `None` when neither
/// is usable. Unlike [`home_dir`] there is no `"."` fallback: a relative
/// candidate would silently resolve against the daemon's cwd, so callers
/// that probe a per-user file must treat `None` as "no such file" (m3).
fn home_dir_opt() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"].iter().find_map(|key| {
        let value = std::env::var_os(key)?;
        let blank = value
            .to_str()
            .map(|s| s.trim().is_empty())
            .unwrap_or_else(|| value.is_empty());
        (!blank).then(|| PathBuf::from(value))
    })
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

/// Whether the user has their own Codex sign-in on this machine, probed
/// with `codex login status` (exit 0 = signed in). Cached like the other
/// CLI probes but with a shorter TTL (`CODEX_PROBE_TTL`): a `codex login`
/// / `codex logout` in the user's terminal is invisible to the daemon and
/// must not trail on the card for the full 300 s (MINOR-7). Per ADR 0006
/// the credential stays in Codex's own auth store: this probe only reads
/// the exit code, never the auth file.
pub fn codex_signed_in() -> bool {
    const KEY: &str = "codex_signed_in";
    if let Some(hit) = cache_get_with_ttl(KEY, CODEX_PROBE_TTL) {
        // Same "1"/"0" representation as the other boolean probes (m15):
        // a divergent sentinel invites a refactor to confuse the cached
        // "no value" with a miss.
        return hit.as_deref() == Some("1");
    }
    let signed_in = probe_codex_signed_in();
    cache_put(KEY, Some(if signed_in { "1" } else { "0" }.to_string()));
    signed_in
}

fn probe_codex_signed_in() -> bool {
    let Some(binary) = resolve_cli_binary("codex") else {
        return false;
    };
    run_bounded(&binary, &["login", "status"], PROBE_TIMEOUT)
        .map(|output| output.success)
        .unwrap_or(false)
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

/// Whether CommandCode's own CLI reports a signed-in identity, probed with
/// `command-code status` (exit 0 = signed in; provider-commandcode brief,
/// section 4A: "command-code status çıkış kodu", content never parsed).
/// Cached like the other CLI probes. The credential stays in the CLI's own
/// auth store; this probe reads only the exit code, never file contents.
pub fn command_code_signed_in() -> bool {
    const KEY: &str = "command_code_signed_in";
    if let Some(hit) = cache_get(KEY) {
        return hit.as_deref() == Some("1");
    }
    let signed_in = probe_command_code_signed_in();
    cache_put(KEY, Some(if signed_in { "1" } else { "0" }.to_string()));
    signed_in
}

fn probe_command_code_signed_in() -> bool {
    // Same resolution order as the ACP spawn: full name, then the short
    // Windows alias.
    let binary = resolve_cli_binary("command-code").or_else(|| resolve_cli_binary("cmdc"));
    let Some(binary) = binary else {
        return false;
    };
    run_bounded(&binary, &["status"], PROBE_TIMEOUT)
        .map(|output| output.success)
        .unwrap_or(false)
}

/// Whether the Claude CLI holds a usable sign-in, probed with
/// `claude auth status` (provider-claude brief, section 4B: exit 0 with
/// `authMethod` != `none`). Cached like the other CLI probes; the
/// credential stays in the CLI's own store and is never read here.
///
/// This checks the `claude` binary, not the `claude-agent-acp` adapter:
/// the adapter needs the Claude CLI beside it, and the sign-in lives in
/// the CLI.
pub fn claude_code_signed_in() -> bool {
    const KEY: &str = "claude_code_signed_in";
    if let Some(hit) = cache_get(KEY) {
        return hit.as_deref() == Some("1");
    }
    let signed_in = probe_claude_code_signed_in();
    cache_put(KEY, Some(if signed_in { "1" } else { "0" }.to_string()));
    signed_in
}

fn probe_claude_code_signed_in() -> bool {
    let Some(binary) = resolve_cli_binary("claude") else {
        return false;
    };
    let Some(output) = run_bounded(&binary, &["auth", "status"], PROBE_TIMEOUT) else {
        return false;
    };
    parse_claude_auth_status(output.success, &output.combined())
}

/// Interpret `claude auth status`: a non-zero exit means signed out; a
/// successful run is signed in unless the output explicitly reports
/// `authMethod: none` (the brief's signed-out value). An output without
/// the field stays signed-in on success rather than guessing a schema the
/// brief does not pin.
pub fn parse_claude_auth_status(success: bool, text: &str) -> bool {
    if !success {
        return false;
    }
    let Some((_, after)) = text.split_once("authMethod") else {
        return true;
    };
    let value: String = after
        .chars()
        .skip_while(|&c| !(c.is_ascii_alphanumeric() || c == '.'))
        .take_while(|&c| c.is_ascii_alphanumeric() || c == '.')
        .collect();
    !value.eq_ignore_ascii_case("none")
}

/// Whether the Cursor CLI is signed in, probed with
/// `cursor-agent status --format json`. Measured (2026-12-12): the CLI
/// exits 0 even while signed out, reporting
/// `{"status": "unauthenticated", "isAuthenticated": false, ...}`, so the
/// exit code alone is not proof — the JSON/text answer is parsed instead.
/// Cached with `LOGIN_PROBE_TTL`; the credential stays in Cursor's own
/// store and is never read here.
pub fn cursor_signed_in() -> bool {
    const KEY: &str = "cursor_signed_in";
    const INCONCLUSIVE_KEY: &str = "cursor_signed_in:inconclusive";
    if let Some(hit) = cache_get_with_ttl(KEY, LOGIN_PROBE_TTL) {
        return hit.as_deref() == Some("1");
    }
    // M5 + MINOR #4: an inconclusive probe (no spawn, timeout kill, or an
    // unexpected non-zero exit) reads signed out for this request. It is
    // remembered only briefly (`CURSOR_INCONCLUSIVE_TTL`): inside that
    // window a catalog burst reuses the "false" without re-spawning the
    // wedged CLI, and after it the next request retries instead of showing
    // a 60 s false "login required" for a transient failure. Only a
    // definitive parse (exit 0, output interpreted) enters the 60 s cache,
    // and recording one removes any inconclusive record.
    if cursor_inconclusive_hit(INCONCLUSIVE_KEY) {
        return false;
    }
    store_cursor_probe_result(KEY, INCONCLUSIVE_KEY, probe_cursor_signed_in())
}

/// `true` while an inconclusive cursor result is inside its short TTL.
fn cursor_inconclusive_hit(inconclusive_key: &str) -> bool {
    cache_get_with_ttl(inconclusive_key, CURSOR_INCONCLUSIVE_TTL).is_some()
}

/// Record a cursor probe outcome and return the verdict for this request:
/// definitive answers go to the 60 s cache and overwrite (remove) any
/// inconclusive record; inconclusive ones go only to the short-lived
/// inconclusive key and read signed out here.
fn store_cursor_probe_result(key: &str, inconclusive_key: &str, result: Option<bool>) -> bool {
    match result {
        Some(signed_in) => {
            cache_put(key, Some(if signed_in { "1" } else { "0" }.to_string()));
            cache_remove(inconclusive_key);
            signed_in
        }
        None => {
            cache_put(inconclusive_key, Some("inconclusive".to_string()));
            false
        }
    }
}

/// Definitive cursor verdict, or `None` when the probe could not produce
/// one: binary missing/unspawnable, killed at the timeout, or exited
/// non-zero (M5). The measured CLI exits 0 in both auth states, so
/// `success == false` never carries a trustworthy verdict — a timeout
/// kill and a stray failure are both inconclusive, not "signed out".
fn probe_cursor_signed_in() -> Option<bool> {
    let binary = resolve_cli_binary("cursor-agent")?;
    let output = run_bounded(&binary, &["status", "--format", "json"], PROBE_TIMEOUT)?;
    if !output.success {
        return None;
    }
    Some(parse_cursor_auth_status(&output.combined()))
}

/// Boolean JSON field, accepting the string forms `"true"`/`"false"`
/// some CLI builds emit instead of real bools (m1).
fn cursor_json_bool(value: &serde_json::Value) -> Option<bool> {
    if let Some(b) = value.as_bool() {
        return Some(b);
    }
    match value.as_str().map(|s| s.trim().to_lowercase()).as_deref() {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    }
}

/// Every balanced `{...}` span of `text`, in order (M2): tracks brace
/// depth and ignores braces inside strings (honouring `\"` escapes), so
/// log lines before/after a JSON verdict — or braces inside its string
/// values — cannot truncate or extend a slice, and successive objects in
/// the noise each yield their own span. An unterminated tail yields none.
fn balanced_json_objects(text: &str) -> Vec<&str> {
    let mut objects = Vec::new();
    let mut start: Option<usize> = None;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' if start.is_some() => in_string = true,
            '{' => {
                if start.is_none() {
                    start = Some(idx);
                }
                depth += 1;
            }
            '}' if start.is_some() => {
                depth -= 1;
                if depth == 0 {
                    if let Some(span) =
                        text.get(start.expect("depth>0 implies a start")..idx + ch.len_utf8())
                    {
                        objects.push(span);
                    }
                    start = None;
                }
            }
            _ => {}
        }
    }
    objects
}

/// Auth fields a cursor verdict object may carry (MINOR #2).
const CURSOR_AUTH_FIELDS: &[&str] = &[
    "isAuthenticated",
    "hasAccessToken",
    "hasRefreshToken",
    "status",
];

/// First *evaluable* JSON object among the balanced spans of `text`
/// (MINOR #2): the first span that both parses and carries an auth field
/// (`CURSOR_AUTH_FIELDS`), skipping parseable non-auth objects (log
/// noise such as `{"level":"info"}`) and unparseable spans. When no span
/// carries an auth field, the first parseable span is returned instead.
fn first_evaluable_json_value(text: &str) -> Option<serde_json::Value> {
    let mut first_parseable: Option<serde_json::Value> = None;
    for slice in balanced_json_objects(text) {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(slice) else {
            continue;
        };
        let carries_auth = value.as_object().is_some_and(|obj| {
            CURSOR_AUTH_FIELDS
                .iter()
                .any(|field| obj.contains_key(*field))
        });
        if carries_auth {
            return Some(value);
        }
        if first_parseable.is_none() {
            first_parseable = Some(value);
        }
    }
    first_parseable
}

/// Interpret `cursor-agent status` output. JSON is tried first
/// (measured logged-out shape: `{"status": "unauthenticated",
/// "isAuthenticated": false, "hasAccessToken": false,
/// "hasRefreshToken": false, "message": "Not logged in"}`), first as
/// the whole text and otherwise as the first *evaluable* balanced
/// `{...}` span embedded in log noise (M2/MINOR #2: successive spans are
/// scanned, and the first parseable one carrying an auth field wins over
/// earlier non-auth objects such as `{"level":"info"}`).
///
/// JSON priority (m1), highest first; string bools are case-insensitive
/// (`"TRUE"`/`"False"` count), via `cursor_json_bool`:
/// 1. Explicit negative — `isAuthenticated == false` or an
///    unauthenticated-family `status` (`unauth*`, `not_authenticated`) —
///    wins over everything, including `isAuthenticated == true` (locked
///    by test: true + `unauthenticated` reads signed out) and true token
///    flags: the CLI's own unauthenticated verdict must never be
///    overridden by token *presence*.
/// 2. `isAuthenticated == true` (bool or `"true"`).
/// 3. Any token-presence flag (`hasAccessToken`/`hasRefreshToken`,
///    bool or `"true"`). Locked priority: this precedes the rule-4
///    status handling, so token presence also overrides a `logged_out`/
///    `signed_out` status — but NOT the rule-1 negatives above.
/// 4. A positive `status` string. This deliberately can override
///    absent/false token flags (the documented asymmetry kept from the
///    original parser): token flags are a weaker, build-dependent
///    signal than the CLI's summary status, so their absence alone
///    must not veto an explicit positive status — while rule 1 keeps
///    the reverse override (unauthenticated status over tokens)
///    impossible. A `status` of `"false"` is neither a recognised
///    negative (rule 1) nor positive here, so it reads signed out.
///
/// Anything that is not recognisable JSON falls back to plain text,
/// where the negative markers are checked before the positive ones
/// (M3) and the bare word "authenticated" no longer counts (only the
/// JSON `status` path treats it as a verdict). Unknown shapes read as
/// signed out (the safe side).
pub fn parse_cursor_auth_status(text: &str) -> bool {
    let stripped = strip_ansi(text);
    let trimmed = stripped.trim();
    if trimmed.is_empty() {
        return false;
    }
    let json_value = serde_json::from_str::<serde_json::Value>(trimmed)
        .ok()
        .or_else(|| first_evaluable_json_value(trimmed));
    if let Some(value) = json_value {
        if let Some(obj) = value.as_object() {
            let status = obj
                .get("status")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_lowercase());
            let explicit_negative_status = status.as_deref().is_some_and(|s| {
                s.contains("unauth") || s == "not_authenticated" || s == "not authenticated"
            });
            if obj.get("isAuthenticated").and_then(cursor_json_bool) == Some(false)
                || explicit_negative_status
            {
                return false;
            }
            if obj.get("isAuthenticated").and_then(cursor_json_bool) == Some(true) {
                return true;
            }
            let has_token = ["hasAccessToken", "hasRefreshToken"]
                .iter()
                .any(|k| obj.get(*k).and_then(cursor_json_bool) == Some(true));
            if has_token {
                return true;
            }
            if let Some(lowered) = status.as_deref() {
                if matches!(lowered, "not" | "logged_out" | "signed_out" | "none") {
                    return false;
                }
                const SIGNED_IN: &[&str] = &[
                    "authenticated",
                    "logged_in",
                    "loggedin",
                    "signed_in",
                    "signedin",
                    "active",
                ];
                // "unauthenticated"/"not_authenticated" also contain
                // "authenticated"; rule 1 already returned for them,
                // and the guards keep this positive check honest if
                // that ordering ever changes.
                if SIGNED_IN.contains(&lowered)
                    || (lowered.contains("authenticated")
                        && !lowered.contains("unauth")
                        && !lowered.contains("not_authenticated"))
                {
                    return true;
                }
            }
            return false;
        }
    }
    let lowered = trimmed.to_lowercase();
    const NEGATIVE: &[&str] = &[
        "not logged in",
        "logged out",
        "not signed in",
        "not authenticated",
        "not_authenticated",
        "please log in",
        "sign in required",
        "unauthenticated",
    ];
    if NEGATIVE.iter().any(|m| lowered.contains(m)) {
        return false;
    }
    const POSITIVE: &[&str] = &["logged in as", "signed in as"];
    POSITIVE.iter().any(|m| lowered.contains(m))
}

/// Local ANSI strip for probe output (the login module's copy is not
/// visible from here). CSI sequences run to a final byte (0x40-0x7E);
/// OSC runs to BEL or ST.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for ch in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&ch) {
                        break;
                    }
                }
            }
            Some(']') => {
                let mut esc = false;
                for ch in chars.by_ref() {
                    if ch == '\u{7}' || (esc && ch == '\\') {
                        break;
                    }
                    esc = ch == '\u{1b}';
                }
            }
            _ => {}
        }
    }
    out
}

/// Path to the Grok CLI's credential cache (`~/.grok/auth.json`), or
/// `None` when no home env var is usable (m3): there is then no honest
/// path to probe, and a `"./.grok/auth.json"` cwd-relative guess must
/// never be consulted.
pub fn grok_auth_json_path() -> Option<PathBuf> {
    home_dir_opt().map(|home| home.join(".grok").join("auth.json"))
}

/// Whether the grok session file at `path` looks like a live sign-in:
///
/// - missing, or not a regular file (e.g. a directory), reads signed out;
/// - more than 8 bytes reads signed in, with one exception (MINOR #6):
///   the first 16 bytes are read solely to recognise a whitespace-padded
///   logout placeholder — content that, trimmed, is exactly `"{}"` or
///   `"null"` (starts with one of those, the rest whitespace within the
///   head) reads signed out. A real credential cache is far larger than
///   that head and token contents are never parsed or logged; content
///   past byte 16 is not inspected (known boundary of the head check).
///   An unreadable head keeps the metadata-only verdict (signed in);
/// - at most 8 bytes is read only to recognise the same empty
///   placeholders: trimmed `"{}"`/`"null"` (and anything not longer than
///   the old 2-byte floor) reads signed out.
fn grok_session_file_looks_signed_in(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    if metadata.len() > 8 {
        let mut head = Vec::new();
        let head_read = std::fs::File::open(path)
            .and_then(|mut file| file.by_ref().take(16).read_to_end(&mut head).map(|_| ()));
        if head_read.is_err() {
            return true;
        }
        let trimmed = String::from_utf8_lossy(&head);
        let trimmed = trimmed.trim();
        return trimmed != "{}" && trimmed != "null";
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let trimmed = text.trim();
    trimmed.len() > 2 && trimmed != "{}" && trimmed != "null"
}

/// Whether the Grok CLI has a usable sign-in. The official CLI has no
/// status/whoami command (docs.grok.com/build/cli/reference, fetched
/// 2026-12-12); its ACP authenticate methods are `xai.api_key` (env
/// `XAI_API_KEY`) and `cached_token` (a previous `grok login`). The
/// honest signal is therefore: `XAI_API_KEY` set in the environment, or
/// the CLI credential cache present — `grok logout` clears that cache.
/// A real cache is judged by size plus the 16-byte placeholder audit;
/// see `grok_session_file_looks_signed_in`.
/// Cached with `LOGIN_PROBE_TTL`.
pub fn grok_signed_in() -> bool {
    const KEY: &str = "grok_signed_in";
    if let Some(hit) = cache_get_with_ttl(KEY, LOGIN_PROBE_TTL) {
        return hit.as_deref() == Some("1");
    }
    let signed_in = probe_grok_signed_in();
    cache_put(KEY, Some(if signed_in { "1" } else { "0" }.to_string()));
    signed_in
}

fn probe_grok_signed_in() -> bool {
    if std::env::var("XAI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return true;
    }
    // No home env (m3): only the env signal above can prove a sign-in;
    // there is no honest session-file path to consult.
    let Some(path) = grok_auth_json_path() else {
        return false;
    };
    grok_session_file_looks_signed_in(&path)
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

/// Build a probe command. On Windows many CLIs (npm and similar
/// installers) are `.cmd`/`.bat` shims, which `Command::new` cannot
/// spawn directly; route those through `cmd.exe /C` (the same pattern
/// as `kumo-external`'s ACP `build_os_command`).
fn probe_command(binary: &Path, args: &[&str]) -> Command {
    #[cfg(windows)]
    {
        let is_batch = binary
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
            .unwrap_or(false);
        if is_batch {
            let mut cmd = Command::new("cmd.exe");
            cmd.arg("/C").arg(binary).args(args);
            return cmd;
        }
    }
    let mut cmd = Command::new(binary);
    cmd.args(args);
    cmd
}

/// Kill a probe child and, on Windows, its whole process tree.
///
/// Synchronous equivalent of the Codex app-server pattern in
/// `kumo-external` (`codex_appserver/client.rs`, BLOCKER-1): npm-installed
/// CLIs run as a grandchild (node behind `cmd.exe`), so killing only the
/// direct child orphans the real CLI. On Windows the tree is killed with
/// `taskkill /PID <pid> /T /F` first; the direct-child kill remains the
/// fallback everywhere, and is the only step off Windows.
///
/// The `taskkill` call is bounded (`TASKKILL_TIMEOUT`, MAJOR #1): it runs
/// on its own thread and the probe waits for it over an mpsc channel only
/// briefly. Honest known boundary: if `taskkill` itself wedges, that
/// thread stays behind in the background (detached, its late send
/// discarded) — the probe path is not locked, and the direct
/// `child.kill()` fallback below runs right after the timeout.
#[cfg(windows)]
fn kill_probe_tree(child: &mut std::process::Child) {
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .output();
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(TASKKILL_TIMEOUT);
    let _ = child.kill();
}

/// Off-Windows there is no process-tree kill: the direct child is killed,
/// and any grandchild it spawned is left to the shared drain deadline
/// below (its late pipe output is discarded, never awaited).
#[cfg(not(windows))]
fn kill_probe_tree(child: &mut std::process::Child) {
    let _ = child.kill();
}

/// Run a probe CLI under a hard timeout.
///
/// Both pipes are drained on their own threads, because waiting for exit
/// before reading deadlocks as soon as the CLI fills the OS pipe buffer. The
/// child is killed once `timeout` elapses, so a probe that blocks on the
/// network can never hold the caller (an HTTP handler) hostage. `None` means
/// the binary could not be spawned at all; a killed probe reports
/// `success: false`. The drain wait itself is bounded by one shared
/// `DRAIN_GRACE` deadline for both pipes (M1) because a grandchild process
/// can outlive the killed child while holding the pipes open (M7), and
/// each pipe's retained output is capped at `PROBE_OUTPUT_CAP` bytes.
fn run_bounded(binary: &Path, args: &[&str], timeout: Duration) -> Option<ProbeOutput> {
    let mut child = probe_command(binary, args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;

    fn drainable<T: Read + Send + 'static>(pipe: T) -> Box<dyn Read + Send> {
        Box::new(pipe)
    }

    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut raw = Vec::new();
            if let Some(pipe) = pipe {
                // Retain at most PROBE_OUTPUT_CAP bytes (M1): `take`
                // stops the Vec growing on a chatty (grand)child; the
                // first bytes are all any consumer parses.
                let _ = pipe.take(PROBE_OUTPUT_CAP as u64).read_to_end(&mut raw);
            }
            let _ = tx.send(String::from_utf8_lossy(&raw).into_owned());
        });
        rx
    };
    let stdout_rx = drain(child.stdout.take().map(drainable));
    let stderr_rx = drain(child.stderr.take().map(drainable));

    let deadline = Instant::now() + timeout;
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(finished)) => {
                status = Some(finished);
                break;
            }
            Ok(None) if Instant::now() >= deadline => {
                kill_probe_tree(&mut child);
                let _ = child.wait();
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                kill_probe_tree(&mut child);
                let _ = child.wait();
                break;
            }
        }
    }

    // Wait for the drained output under ONE shared `DRAIN_GRACE` deadline
    // (M1/M7): the second recv gets only whatever the first left, so a
    // wedged grandchild holding the pipes open cannot stretch the probe
    // to two grace periods. The reader threads are deliberately left to
    // finish in the background; late output is discarded.
    let drain_deadline = Instant::now() + DRAIN_GRACE;
    let recv_until = |rx: &std::sync::mpsc::Receiver<String>| {
        rx.recv_timeout(drain_deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_default()
    };
    Some(ProbeOutput {
        success: status.is_some_and(|finished| finished.success()),
        stdout: recv_until(&stdout_rx),
        stderr: recv_until(&stderr_rx),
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
        let _ = command_code_signed_in();
        let _ = claude_code_signed_in();
        // Grok also consults env/file signals, so on a developer machine
        // these may legitimately be true; the point is only "no panic".
        let _ = grok_signed_in();
        let _ = cursor_signed_in();
    }

    #[test]
    fn parse_cursor_auth_status_reads_measured_logged_out_json() {
        // Measured on this machine (2026-12-12): exit 0 while signed out.
        assert!(!parse_cursor_auth_status(
            "{\"status\": \"unauthenticated\", \"isAuthenticated\": false, \
             \"hasAccessToken\": false, \"hasRefreshToken\": false, \
             \"message\": \"Not logged in\"}"
        ));
    }

    #[test]
    fn parse_cursor_auth_status_reads_signed_in_shapes() {
        assert!(parse_cursor_auth_status("{\"isAuthenticated\": true}"));
        assert!(parse_cursor_auth_status("{\"hasAccessToken\": true}"));
        assert!(parse_cursor_auth_status("{\"status\": \"authenticated\"}"));
    }

    #[test]
    fn parse_cursor_auth_status_plain_text_fallback() {
        assert!(!parse_cursor_auth_status("Not logged in"));
        assert!(parse_cursor_auth_status("Logged in as user@example.com"));
        assert!(!parse_cursor_auth_status(""));
        assert!(!parse_cursor_auth_status("cursor-agent version 1.0"));
    }

    #[test]
    fn parse_cursor_auth_status_text_fallback_rejects_not_authenticated() {
        // M3: the bare word "authenticated" is no longer a text positive
        // (the JSON status path covers that verdict), and its negated
        // forms must win over any positive marker in the same text.
        assert!(!parse_cursor_auth_status("Not authenticated"));
        assert!(!parse_cursor_auth_status("not_authenticated"));
        assert!(!parse_cursor_auth_status("authenticated"));
        assert!(!parse_cursor_auth_status(
            "Not authenticated (run cursor-agent login); logged in as nobody"
        ));
        assert!(parse_cursor_auth_status("Logged in as x"));
    }

    #[test]
    fn parse_cursor_auth_status_reads_embedded_json_around_logs() {
        // M2: log noise before/after the JSON verdict.
        assert!(parse_cursor_auth_status(
            "2026-12-12 INFO cursor-agent starting\n{\"isAuthenticated\": true}\nINFO shutdown"
        ));
        assert!(!parse_cursor_auth_status(
            "INFO starting\n{\"isAuthenticated\": false}\nINFO done, not logged in"
        ));
        // Trailing log text after a signed-out verdict stays signed out.
        assert!(!parse_cursor_auth_status(
            "{\"isAuthenticated\": false} trailing log line"
        ));
        // Braces inside string values, and an escaped quote, do not end
        // the object early.
        assert!(parse_cursor_auth_status(
            "prefix {\"isAuthenticated\": true, \"message\": \"} not the end {\\\"\"} suffix"
        ));
        // Nested objects scan to their matching close brace.
        assert!(!parse_cursor_auth_status(
            "log {\"isAuthenticated\": false, \"detail\": {\"attempt\": 1}} log"
        ));
    }

    #[test]
    fn balanced_json_objects_scans_strings_nesting_and_successive_objects() {
        assert_eq!(
            balanced_json_objects("noise {\"a\": {\"b\": 1}} tail"),
            vec!["{\"a\": {\"b\": 1}}"]
        );
        assert_eq!(
            balanced_json_objects("{\"a\": \"} {\"} rest"),
            vec!["{\"a\": \"} {\"}"]
        );
        // Successive objects are each returned, in order (MINOR #2).
        assert_eq!(
            balanced_json_objects("{\"a\":1} mid {\"b\":2}"),
            vec!["{\"a\":1}", "{\"b\":2}"]
        );
        assert!(balanced_json_objects("no object here").is_empty());
        assert!(balanced_json_objects("{\"unterminated\": ").is_empty());
    }

    #[test]
    fn parse_cursor_auth_status_uses_first_evaluable_object() {
        // MINOR #2: a parseable non-auth object first does not shadow the
        // later auth-carrying verdict.
        assert!(parse_cursor_auth_status(
            "{\"level\":\"info\"} {\"isAuthenticated\":true}"
        ));
        assert!(!parse_cursor_auth_status(
            "{\"x\":1} garbage {\"status\":\"unauthenticated\"}"
        ));
        // An unparseable span is skipped the same way.
        assert!(parse_cursor_auth_status(
            "log {bad json} {\"isAuthenticated\":true}"
        ));
        // No auth field anywhere: the first parseable object is used
        // (no verdict fields, so signed out).
        assert!(!parse_cursor_auth_status(
            "{\"level\":\"info\"} {\"other\":1}"
        ));
    }

    #[test]
    fn parse_cursor_auth_status_json_priority_matrix() {
        // m1 rule 1: explicit negative overrides token presence,
        // in bool and string form, via both fields.
        assert!(!parse_cursor_auth_status(
            "{\"isAuthenticated\": false, \"hasAccessToken\": true}"
        ));
        assert!(!parse_cursor_auth_status(
            "{\"isAuthenticated\": \"false\", \"hasAccessToken\": true}"
        ));
        assert!(!parse_cursor_auth_status(
            "{\"status\": \"unauthenticated\", \"hasRefreshToken\": true}"
        ));
        assert!(!parse_cursor_auth_status(
            "{\"status\": \"not_authenticated\", \"hasAccessToken\": \"true\"}"
        ));
        // Rule 2/3: string bools count for the positive fields too.
        assert!(parse_cursor_auth_status("{\"isAuthenticated\": \"true\"}"));
        assert!(parse_cursor_auth_status("{\"hasAccessToken\": \"true\"}"));
        assert!(parse_cursor_auth_status("{\"hasRefreshToken\": true}"));
        // Rule 4 asymmetry: a positive status overrides absent/false
        // token flags, but a negative status without tokens is out.
        assert!(parse_cursor_auth_status(
            "{\"hasAccessToken\": false, \"status\": \"authenticated\"}"
        ));
        assert!(!parse_cursor_auth_status("{\"status\": \"logged_out\"}"));
        assert!(!parse_cursor_auth_status(
            "{\"hasAccessToken\": \"false\", \"hasRefreshToken\": false}"
        ));
    }

    #[test]
    fn parse_cursor_auth_status_priority_matrix_extra_combinations() {
        // MINOR #3 locks the current priorities the matrix above did not
        // pin (see the priority table on `parse_cursor_auth_status`):
        // rule 1's unauthenticated status beats even isAuthenticated true.
        assert!(!parse_cursor_auth_status(
            "{\"isAuthenticated\": true, \"status\": \"unauthenticated\"}"
        ));
        // Rule 3 precedes rule 4: token presence overrides logged_out /
        // signed_out statuses (but not the rule-1 negatives).
        assert!(parse_cursor_auth_status(
            "{\"hasAccessToken\": true, \"status\": \"logged_out\"}"
        ));
        assert!(parse_cursor_auth_status(
            "{\"hasRefreshToken\": true, \"status\": \"signed_out\"}"
        ));
        // A "false" status string is neither rule-1 negative nor a
        // recognised positive status, so it reads signed out.
        assert!(!parse_cursor_auth_status("{\"status\": \"false\"}"));
        // String bools are case-insensitive.
        assert!(parse_cursor_auth_status("{\"isAuthenticated\": \"TRUE\"}"));
        assert!(parse_cursor_auth_status("{\"hasAccessToken\": \"TRUE\"}"));
        assert!(!parse_cursor_auth_status(
            "{\"isAuthenticated\": \"FALSE\", \"hasAccessToken\": true}"
        ));
    }

    #[test]
    fn grok_auth_json_path_is_the_cli_cache() {
        // m3: without a usable home env the path is None, not a guess.
        let Some(path) = grok_auth_json_path() else {
            return;
        };
        assert!(path.ends_with(".grok/auth.json"), "{}", path.display());
        assert_eq!(
            path.parent().and_then(|p| p.file_name()),
            Some(std::ffi::OsStr::new(".grok"))
        );
    }

    #[test]
    fn grok_session_file_looks_signed_in_matrix() {
        let dir = std::env::temp_dir().join(format!("kumo-grok-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir created");

        // Missing file and a directory path both read signed out (m2).
        assert!(!grok_session_file_looks_signed_in(&dir.join("absent.json")));
        assert!(!grok_session_file_looks_signed_in(&dir));

        let write = |name: &str, contents: &str| {
            let path = dir.join(name);
            std::fs::write(&path, contents).expect("fixture written");
            path
        };
        // Logout placeholders (<= 8 bytes) read signed out.
        assert!(!grok_session_file_looks_signed_in(&write(
            "empty.json",
            "{}"
        )));
        assert!(!grok_session_file_looks_signed_in(&write(
            "empty.json",
            " {}\n"
        )));
        assert!(!grok_session_file_looks_signed_in(&write(
            "null.json",
            "null"
        )));
        assert!(!grok_session_file_looks_signed_in(&write(
            "blank.json",
            "  \n"
        )));
        // Whitespace-padded placeholders past 8 bytes (MINOR #6): the
        // 16-byte head audit still recognises them.
        assert!(!grok_session_file_looks_signed_in(&write(
            "padded-empty.json",
            "{}       \n"
        )));
        assert!(!grok_session_file_looks_signed_in(&write(
            "padded-null.json",
            "null    "
        )));
        assert!(!grok_session_file_looks_signed_in(&write(
            "padded-null-long.json",
            "null     \n"
        )));
        // A head that merely starts with "{}" but carries more than
        // whitespace after it is not a placeholder.
        assert!(grok_session_file_looks_signed_in(&write(
            "head-with-content.json",
            "{}x       \n"
        )));
        // Real cache contents (well past 8 bytes) read signed in.
        assert!(grok_session_file_looks_signed_in(&write(
            "real.json",
            "{\"access_token\":\"fixture-not-a-real-token\"}"
        )));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_claude_auth_status_rejects_failures_and_explicit_none() {
        // A failed run is signed out regardless of output.
        assert!(!parse_claude_auth_status(
            false,
            "{\"authMethod\": \"claude.ai\"}",
        ));
        // Success with a real auth method.
        assert!(parse_claude_auth_status(
            true,
            "{\"authMethod\": \"claude.ai\", \"configDirectory\": \"/x\"}",
        ));
        assert!(parse_claude_auth_status(true, "authMethod: oauth_token"));
        // The documented signed-out value.
        assert!(!parse_claude_auth_status(
            true,
            "{\"authMethod\": \"none\"}"
        ));
        assert!(!parse_claude_auth_status(true, "authMethod none"));
        // Unknown output shape on success stays signed-in (no invented schema).
        assert!(parse_claude_auth_status(true, ""));
        assert!(parse_claude_auth_status(true, "Logged in"));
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
    fn cursor_inconclusive_remembered_briefly_and_definitive_overwrites() {
        // MINOR #4: isolated keys, so this never touches the real
        // cursor cache entries other tests may read.
        let key = "unit_test_cursor_result_key";
        let inconclusive_key = "unit_test_cursor_result_key:inconclusive";
        cache_remove(key);
        cache_remove(inconclusive_key);
        assert!(!cursor_inconclusive_hit(inconclusive_key));

        // Inconclusive: signed out here, remembered for the short TTL.
        assert!(!store_cursor_probe_result(key, inconclusive_key, None));
        assert!(cursor_inconclusive_hit(inconclusive_key));
        assert!(cache_get_with_ttl(key, LOGIN_PROBE_TTL).is_none());

        // Definitive true overwrites: inconclusive record gone, 60 s
        // cache holds the verdict.
        assert!(store_cursor_probe_result(key, inconclusive_key, Some(true)));
        assert!(!cursor_inconclusive_hit(inconclusive_key));
        assert_eq!(
            cache_get_with_ttl(key, LOGIN_PROBE_TTL),
            Some(Some("1".to_string()))
        );

        // Definitive false likewise overwrites both records.
        assert!(!store_cursor_probe_result(key, inconclusive_key, None));
        assert!(cursor_inconclusive_hit(inconclusive_key));
        assert!(!store_cursor_probe_result(
            key,
            inconclusive_key,
            Some(false)
        ));
        assert!(!cursor_inconclusive_hit(inconclusive_key));
        assert_eq!(
            cache_get_with_ttl(key, LOGIN_PROBE_TTL),
            Some(Some("0".to_string()))
        );

        cache_remove(key);
        cache_remove(inconclusive_key);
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
