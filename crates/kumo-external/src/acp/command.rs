use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use kumo_proto::{AcpPreset, ProviderConfig};
use tokio::process::{Child, Command};

use kumo_provider::resolve_cli_binary;

use crate::{ExternalError, ExternalResult};

/// Build the resolved executable path and CLI argument vector for an ACP preset.
///
/// NOTE: Never passes `--model`, `--effort`, or `--mode` CLI flags to `agy acp` or
/// `opencode acp`; those are negotiated over ACP JSON-RPC instead.
pub fn build_acp_command(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
) -> ExternalResult<(PathBuf, Vec<String>)> {
    match preset {
        AcpPreset::OpenCode => {
            let bin =
                resolve_cli_binary("opencode").ok_or_else(|| ExternalError::ProcessFailed {
                    code: None,
                    message: "opencode CLI not found on PATH".to_string(),
                })?;
            Ok((bin, vec!["acp".to_string()]))
        }
        AcpPreset::Antigravity => {
            let bin = resolve_cli_binary("agy").ok_or_else(|| ExternalError::ProcessFailed {
                code: None,
                message: "agy CLI (Antigravity) not found on PATH".to_string(),
            })?;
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
            Ok((bin, args))
        }
        AcpPreset::CommandCode => {
            // Priority: "command-code" first, then the short Windows alias
            // "cmdc". Never try bare "cmd": on Windows that resolves to the
            // built-in cmd.exe shell, which would be spawned instead of the
            // Command Code CLI (see provider-commandcode brief, section 4A).
            let bin = resolve_cli_binary("command-code")
                .or_else(|| resolve_cli_binary("cmdc"))
                .ok_or_else(|| ExternalError::ProcessFailed {
                    code: None,
                    message: "command-code CLI (CommandCode) not found on PATH".to_string(),
                })?;
            Ok((bin, vec!["acp".to_string()]))
        }
        AcpPreset::Cline => {
            let bin = resolve_cli_binary("cline").ok_or_else(|| ExternalError::ProcessFailed {
                code: None,
                message: "cline CLI not found on PATH".to_string(),
            })?;
            // NOTE: never add --auto-approve here; ACP permission prompts
            // stay on the default (off) and go through the approval gate.
            Ok((bin, vec!["--acp".to_string()]))
        }
        AcpPreset::ClaudeCode => {
            let bin = resolve_cli_binary("claude-agent-acp").ok_or_else(|| {
                ExternalError::ProcessFailed {
                    code: None,
                    message: "claude-agent-acp CLI (Claude Code adapter) not found on PATH"
                        .to_string(),
                }
            })?;
            // The adapter speaks ACP on stdio with no arguments. There is
            // no --acp flag on the claude binary itself; do not use it.
            Ok((bin, Vec::new()))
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
            let bin = resolve_cli_binary(cmd_name).ok_or_else(|| ExternalError::ProcessFailed {
                code: None,
                message: format!("custom ACP command '{cmd_name}' not found on PATH"),
            })?;
            let args = cfg.and_then(|c| c.acp_args.clone()).unwrap_or_default();
            Ok((bin, args))
        }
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
    cmd.envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = working_dir {
        if dir.exists() {
            cmd.current_dir(dir);
        }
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
