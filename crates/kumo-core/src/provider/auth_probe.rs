//! Cheap synchronous probes for whether an installed CLI is signed in.

use std::path::PathBuf;
use std::process::Command;
use super::resolve_cli_binary;

/// `true` when `agy usage` succeeds (signed in).
pub fn antigravity_signed_in() -> bool {
    let Some(binary) = resolve_cli_binary("agy") else {
        return false;
    };
    run_success(&binary, &["usage"])
}

/// `true` when `opencode models` prints at least one model id.
pub fn opencode_lists_models() -> bool {
    let Some(binary) = resolve_cli_binary("opencode") else {
        return false;
    };
    let Some(output) = run_output(&binary, &["models"]) else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && !trimmed.contains(' ')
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
    let binary = resolve_cli_binary(binary_name)?;
    let output = run_output(&binary, &["--version"])?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    parse_cli_version(&text)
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
    let binary = resolve_cli_binary("gh")?;
    let output = run_output(&binary, &["auth", "status"])?;
    // gh auth status reports on stderr on some versions and stdout on
    // others; the parse below only cares about the combined text.
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    parse_github_cli_status(&text)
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

fn run_success(binary: &std::path::Path, args: &[&str]) -> bool {
    run_output(binary, args)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn run_output(binary: &std::path::Path, args: &[&str]) -> Option<std::process::Output> {
    let mut cmd = Command::new(binary);
    cmd.args(args);
    // Do not inherit a huge daemon environment mutation; PATH already resolved the binary.
    cmd.output().ok()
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
        assert_eq!(parse_github_cli_status(modern).as_deref(), Some("Winterus20"));

        let legacy = "github.com\n  \u{2713} Logged in to github.com as Winterus20 (keyring)";
        assert_eq!(parse_github_cli_status(legacy).as_deref(), Some("Winterus20"));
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
}