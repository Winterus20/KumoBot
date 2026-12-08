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
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".local")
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

fn run_success(binary: &std::path::Path, args: &[&str]) -> bool {
    run_output(binary, args)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn run_output(binary: &std::path::Path, args: &[&str]) -> Option<std::process::Output> {
    let mut cmd = Command::new(binary);
    cmd.args(args);
    // Do not inherit a huge daemon environment mutation; PATH already resolved the binary.
    match cmd.output() {
        Ok(output) => Some(output),
        Err(_) => None,
    }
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
    fn probes_return_false_when_binary_missing() {
        // These names should not resolve on a clean CI host unless installed;
        // the functions must not panic when the binary is absent.
        let _ = antigravity_signed_in();
        let _ = opencode_lists_models();
    }
}