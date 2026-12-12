use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use kumo_proto::{AcpPreset, ProviderConfig};
use tokio::process::{Child, Command};

use kumo_provider::resolve_cli_binary;

use crate::{ExternalError, ExternalResult};

/// Pure spawn plan for an ACP preset: the binary names to resolve (in order)
/// and the CLI arguments, without touching `PATH`.
///
/// NOTE: Never passes `--model`, `--effort`, or `--mode` CLI flags to `agy acp` or
/// `opencode acp`; those are negotiated over ACP JSON-RPC instead. Keeping the
/// plan free of PATH resolution lets tests pin the spawn shape on hosts without
/// the CLIs installed (audit 2026-12-12 MAJOR-2: every preset test used to
/// silently pass on a clean CI host the moment the binary was missing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpCommandPlan {
    /// Binary resolved first.
    pub primary: String,
    /// Fallback binary names, tried in order when the primary does not resolve.
    pub fallbacks: Vec<String>,
    /// Arguments passed to the spawned process.
    pub args: Vec<String>,
    /// Error message when no candidate resolves (keeps the per-preset wording).
    pub not_found_message: String,
}

/// Build the spawn plan for an ACP preset.
pub fn plan_acp_command(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
) -> ExternalResult<AcpCommandPlan> {
    let plan = |primary: &str, fallbacks: &[&str], args: Vec<String>, not_found: String| {
        Ok(AcpCommandPlan {
            primary: primary.to_string(),
            fallbacks: fallbacks.iter().map(|s| (*s).to_string()).collect(),
            args,
            not_found_message: not_found,
        })
    };
    match preset {
        AcpPreset::OpenCode => plan(
            "opencode",
            &[],
            vec!["acp".to_string()],
            "opencode CLI not found on PATH".to_string(),
        ),
        AcpPreset::Antigravity => {
            let mut args = vec!["acp".to_string()];
            if let Some(c) = cfg {
                if c.acp_sandbox == Some(true) {
                    args.push("--sandbox".to_string());
                }
                if let Some(agent) = c
                    .acp_agent
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    args.push("--agent".to_string());
                    args.push(agent.to_string());
                }
            }
            plan(
                "agy",
                &[],
                args,
                "agy CLI (Antigravity) not found on PATH".to_string(),
            )
        }
        AcpPreset::CommandCode => {
            // Priority: "command-code" first, then the short Windows alias
            // "cmdc". Never try bare "cmd": on Windows that resolves to the
            // built-in cmd.exe shell, which would be spawned instead of the
            // Command Code CLI (see provider-commandcode brief, section 4A).
            plan(
                "command-code",
                &["cmdc"],
                vec!["acp".to_string()],
                "command-code CLI (CommandCode) not found on PATH".to_string(),
            )
        }
        AcpPreset::Cline => {
            // NOTE: never add --auto-approve here; ACP permission prompts
            // stay on the default (off) and go through the approval gate.
            plan(
                "cline",
                &[],
                vec!["--acp".to_string()],
                "cline CLI not found on PATH".to_string(),
            )
        }
        AcpPreset::ClaudeCode => {
            // The adapter speaks ACP on stdio with no arguments. There is
            // no --acp flag on the claude binary itself; do not use it.
            plan(
                "claude-agent-acp",
                &[],
                Vec::new(),
                "claude-agent-acp CLI (Claude Code adapter) not found on PATH".to_string(),
            )
        }
        AcpPreset::KiloCode => {
            // RISK (brief section 5): on Windows, `kilo acp` stdio
            // `session/prompt` is recorded broken (issue #10768,
            // @kilocode/cli 7.2.x); `initialize`/`session/new` answer but
            // `session/prompt` stays silent. Do not treat this preset as
            // working on current versions until re-tested live. Binary
            // resolution follows the shared `resolve_cli_binary` pattern
            // (npm `.cmd` shim on Windows, spawned via cmd.exe /C in
            // `build_os_command`); no Kilo-specific spawn invention.
            plan(
                "kilo",
                &[],
                vec!["acp".to_string()],
                "kilo CLI (KiloCode) not found on PATH".to_string(),
            )
        }
        AcpPreset::Grok => {
            // Official Grok Build CLI (xAI): grok agent stdio speaks
            // ACP (JSON-RPC 2.0) on stdio (grok brief section 2.4).
            // Login is the CLI own (grok login browser OIDC, or
            // grok login --device-auth); its credential stays in the
            // CLI cache and is never moved into the Vault.
            plan(
                "grok",
                &[],
                vec!["agent".to_string(), "stdio".to_string()],
                "grok CLI (Grok Build) not found on PATH".to_string(),
            )
        }
        AcpPreset::Cursor => {
            // Official ACP registry entry ("id: cursor"): ACP on stdio is
            // `cursor-agent acp`. Only `cursor-agent` is resolved; the generic
            // `agent` alias is never tried — a jeneric name other CLIs (Grok
            // agent-host) may shadow, and the installer itself rewrites PATH
            // around that collision (provider-cursor brief, sections 2 and 4).
            plan(
                "cursor-agent",
                &[],
                vec!["acp".to_string()],
                "cursor-agent CLI (Cursor) not found on PATH".to_string(),
            )
        }
        AcpPreset::Custom => {
            let cmd_name = cfg
                .and_then(|c| c.acp_command.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ExternalError::ProcessFailed {
                    code: None,
                    message: "custom ACP preset requires provider_config.acp_command".to_string(),
                })?;
            // Bare `cmd`/`cmd.exe` is the Windows shell, never an ACP
            // agent: spawning it would hang until the initialize
            // timeout with no diagnostic. Refuse it up front (the
            // CommandCode arm above carries the same lesson for `cmd`).
            let shell_name = cmd_name
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(cmd_name)
                .to_ascii_lowercase();
            if shell_name == "cmd" || shell_name == "cmd.exe" {
                return Err(ExternalError::ProcessFailed {
                    code: None,
                    message: format!(
                        "custom ACP command '{cmd_name}' is the Windows shell (cmd.exe), not an ACP agent; refusing to spawn it"
                    ),
                });
            }
            plan(
                cmd_name,
                &[],
                cfg.and_then(|c| c.acp_args.clone()).unwrap_or_default(),
                format!("custom ACP command '{cmd_name}' not found on PATH"),
            )
        }
    }
}

/// Build the resolved executable path and CLI argument vector for an ACP preset.
pub fn build_acp_command(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
) -> ExternalResult<(PathBuf, Vec<String>)> {
    build_acp_command_with(preset, cfg, &resolve_cli_binary)
}

/// Resolve the planned binaries through an injectable resolver; tests pass a
/// fake map so the primary/fallback order is provable without touching PATH.
pub fn build_acp_command_with(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
) -> ExternalResult<(PathBuf, Vec<String>)> {
    let AcpCommandPlan {
        primary,
        fallbacks,
        args,
        not_found_message,
    } = plan_acp_command(preset, cfg)?;
    for name in std::iter::once(primary.as_str()).chain(fallbacks.iter().map(String::as_str)) {
        if let Some(path) = resolve(name) {
            return Ok((path, args));
        }
    }
    Err(ExternalError::ProcessFailed {
        code: None,
        message: not_found_message,
    })
}

/// Environment keys an ACP child legitimately inherits from the daemon.
/// Mirrors the Codex app-server allowlist (`codex_appserver/client.rs`),
/// which already runs an npm `.cmd` shim under exactly this regime, plus
/// the `XDG_*` prefix, CLI home/dir redirect variables, and two
/// non-secret extras (`SystemDrive`, `NODE_EXTRA_CA_CERTS`) that cmd.exe
/// shims and Node-based CLIs may read. Everything else in the daemon
/// environment — Vault material, master keys, other providers' secrets —
/// never reaches the child; sanctioned values arrive through the overlay
/// instead (see `build_child_env`). Compared case-insensitively.
const ACP_CHILD_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "PATHEXT",
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "SystemRoot",
    "WINDIR",
    "SystemDrive",
    "TEMP",
    "TMP",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "SHELL",
    "COMSPEC",
    "USERNAME",
    "USER",
    "OS",
    "HOMEDRIVE",
    "HOMEPATH",
    "CODEX_HOME",
    "GROK_HOME",
    "CLAUDE_CONFIG_DIR",
    "CURSOR_CONFIG_DIR",
    "CLINE_DIR",
    "CLINE_DATA_DIR",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];

/// Whether a daemon environment variable may pass through to an ACP
/// child process. Pure decision function: the allowlist above plus any
/// `XDG_*` variable (config/data/cache/state dirs live there by
/// convention). Overlay keys are never judged here — the caller applies
/// them last, so an overlay value always wins over a daemon one.
pub(crate) fn is_allowlisted_child_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if upper.starts_with("XDG_") && upper.len() > "XDG_".len() {
        return true;
    }
    ACP_CHILD_ENV_ALLOWLIST
        .iter()
        .any(|a| a.eq_ignore_ascii_case(key))
}

/// Build the environment for an ACP child: allowlisted daemon variables
/// first, then the overlay verbatim (vault injections such as
/// `OPENCODE_API_KEY`, isolated-profile redirects). The overlay wins on
/// key collisions; matching here is exact-string, and the spawn layer
/// applies every entry after `env_clear`, so profile values always
/// replace the daemon's own `XDG_*`/`CODEX_HOME`/etc.
pub(crate) fn build_child_env<I>(
    daemon_vars: I,
    overlay: &BTreeMap<String, String>,
) -> BTreeMap<String, String>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut env = BTreeMap::new();
    for (key, value) in daemon_vars {
        if is_allowlisted_child_env_key(&key) {
            env.insert(key, value);
        }
    }
    for (key, value) in overlay {
        env.insert(key.clone(), value.clone());
    }
    env
}

/// Clear the inherited environment on `cmd` and apply `build_child_env`
/// over the daemon's real variables. Non-Unicode values are lossy —
/// Windows environment values are UTF-16 in practice, and every
/// allowlisted key carries a path or a short OS token.
pub(crate) fn apply_allowlisted_env(cmd: &mut Command, overlay: &BTreeMap<String, String>) {
    cmd.env_clear();
    let daemon_vars = std::env::vars_os().map(|(key, value)| {
        (
            key.to_string_lossy().into_owned(),
            value.to_string_lossy().into_owned(),
        )
    });
    for (key, value) in build_child_env(daemon_vars, overlay) {
        cmd.env(key, value);
    }
}

/// Spawn a subprocess safely across Windows (`.cmd`/`.bat` via `cmd.exe /C`) and Unix.
pub fn spawn_acp_child(
    binary: &Path,
    args: &[String],
    working_dir: Option<&Path>,
    env: &BTreeMap<String, String>,
) -> std::io::Result<Child> {
    let mut cmd = build_os_command(binary, args);
    // Cleared, allowlisted environment (Codex client.rs pattern): the
    // child must not inherit daemon secrets; `env` is the sanctioned
    // overlay (vault injections + isolated-profile redirects).
    apply_allowlisted_env(&mut cmd, env);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = working_dir {
        // A missing working directory must fail loudly instead of silently
        // spawning in the daemon's current_dir: the session params already
        // name this cwd, so a diverged process cwd would answer from a
        // different workspace than the thread claims (codex audit MINOR-9).
        if !dir.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("ACP working directory does not exist: {}", dir.display()),
            ));
        }
        cmd.current_dir(dir);
    }
    cmd.spawn()
}

pub(crate) fn build_os_command(binary: &Path, args: &[String]) -> Command {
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

/// Normalize a workspace directory into a clean absolute path without Windows `\\?\` prefixes.
pub(crate) fn normalize_absolute_cwd(cwd: &Path) -> PathBuf {
    let candidate = if cwd.is_absolute() {
        cwd.to_path_buf()
    } else if let Ok(current) = std::env::current_dir() {
        current.join(cwd)
    } else {
        cwd.to_path_buf()
    };

    let resolved = std::fs::canonicalize(&candidate).unwrap_or(candidate);

    #[cfg(windows)]
    {
        let raw = resolved.to_string_lossy();
        if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        if let Some(stripped) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }

    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn allowlist_keeps_os_home_and_xdg_and_drops_daemon_secrets() {
        let overlay = BTreeMap::from([
            ("OPENCODE_API_KEY".to_string(), "vault-key".to_string()),
            (
                "XDG_CONFIG_HOME".to_string(),
                "/profile/config".to_string(),
            ),
        ]);
        let env = build_child_env(
            pairs(&[
                ("PATH", "C:\\bin"),
                ("AppData", "C:\\Users\\u\\AppData\\Roaming"),
                ("SystemRoot", "C:\\Windows"),
                ("PATHEXT", ".CMD;.EXE"),
                ("XDG_DATA_HOME", "/daemon/data"),
                ("XDG_CONFIG_HOME", "/daemon/config"),
                ("CODEX_HOME", "/daemon/.codex"),
                ("GROK_HOME", "/daemon/.grok"),
                ("KUMO_MASTER_KEY", "must-not-leak"),
                ("ANTHROPIC_API_KEY", "must-not-leak"),
                ("GH_TOKEN", "must-not-leak"),
            ]),
            &overlay,
        );

        // Allowlisted daemon values pass through (case-insensitive match).
        assert_eq!(env.get("PATH").map(String::as_str), Some("C:\\bin"));
        assert_eq!(
            env.get("AppData").map(String::as_str),
            Some("C:\\Users\\u\\AppData\\Roaming")
        );
        assert_eq!(
            env.get("XDG_DATA_HOME").map(String::as_str),
            Some("/daemon/data")
        );
        assert_eq!(
            env.get("CODEX_HOME").map(String::as_str),
            Some("/daemon/.codex")
        );
        assert_eq!(
            env.get("GROK_HOME").map(String::as_str),
            Some("/daemon/.grok")
        );

        // Daemon secrets never reach the child.
        assert!(!env.contains_key("KUMO_MASTER_KEY"));
        assert!(!env.contains_key("ANTHROPIC_API_KEY"));
        assert!(!env.contains_key("GH_TOKEN"));

        // Overlay applies verbatim even for non-allowlisted keys, and wins
        // over the daemon value for allowlisted ones (profile override).
        assert_eq!(
            env.get("OPENCODE_API_KEY").map(String::as_str),
            Some("vault-key")
        );
        assert_eq!(
            env.get("XDG_CONFIG_HOME").map(String::as_str),
            Some("/profile/config")
        );
    }

    #[test]
    fn allowlist_key_matching_covers_case_and_xdg_prefix() {
        for key in [
            "path",
            "Path",
            "USERPROFILE",
            "userprofile",
            "appdata",
            "LOCALAPPDATA",
            "SystemRoot",
            "windir",
            "TEMP",
            "SystemDrive",
            "COMSPEC",
            "PATHEXT",
            "USERNAME",
            "XDG_CONFIG_HOME",
            "xdg_cache_home",
            "XDG_STATE_HOME",
            "CODEX_HOME",
        ] {
            assert!(is_allowlisted_child_env_key(key), "{key} must pass");
        }
        for key in [
            "KUMO_MASTER_KEY",
            "OPENCODE_API_KEY",
            "COMMAND_CODE_API_KEY",
            "ANTHROPIC_API_KEY",
            "XDG",
            "XDG_",
            "PATHS",
        ] {
            assert!(!is_allowlisted_child_env_key(key), "{key} must not pass");
        }
    }

    #[test]
    fn build_child_env_with_empty_overlay_keeps_only_allowlisted() {
        let env = build_child_env(
            pairs(&[("PATH", "p"), ("SECRET_TOKEN", "s")]),
            &BTreeMap::new(),
        );
        assert_eq!(
            env,
            BTreeMap::from([("PATH".to_string(), "p".to_string())])
        );
    }
}
