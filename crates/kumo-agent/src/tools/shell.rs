use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use super::core::{cap_tool_output, DEFAULT_SHELL_TIMEOUT_SECS, DEFAULT_TOOL_OUTPUT_MAX_BYTES};
use super::filesystem::{resolve_workspace_path, utf8_safe_prefix_len};

// ---------------------------------------------------------------------------
// shell_exec
// ---------------------------------------------------------------------------

/// Structured result of a capped shell invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub timed_out: bool,
    pub duration_ms: u64,
}

/// Environment variables carried into tool shells. Everything else is dropped
/// by `Command::env_clear`; sensitive names are filtered even if allowlisted.
const SHELL_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "TMP",
    "TEMP",
    "PWD",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_NUMERIC",
    "LC_TIME",
    "TZ",
    "TERM",
    "COLORTERM",
    // Windows
    "SYSTEMROOT",
    "COMSPEC",
    "PATHEXT",
    "WINDIR",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMFILES",
    "PROGRAMDATA",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    // Toolchain locations (paths, never credentials)
    "CARGO_HOME",
    "RUSTUP_HOME",
];

/// Returns true when an environment variable name looks like a credential.
pub fn is_sensitive_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    if upper == "KUMO_MASTER_KEY" {
        return true;
    }
    const MARKERS: &[&str] = &[
        "SECRET",
        "TOKEN",
        "KEY",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
    ];
    MARKERS.iter().any(|marker| upper.contains(marker))
}

/// The explicit allowlist of inherited environment variables for tool shells.
pub fn sanitized_shell_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    for (key, value) in std::env::vars_os() {
        let Some(key) = key.to_str() else {
            continue;
        };
        if is_sensitive_env_name(key) {
            continue;
        }
        if !SHELL_ENV_ALLOWLIST
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(key))
        {
            continue;
        }
        env.push((key.to_string(), value.to_string_lossy().into_owned()));
    }
    env
}

/// Backwards-compatible wrapper around [`exec_shell_exec_capped`] using the
/// default timeout and output budget.
///
/// Both streams are capped at half the budget so the serialized result (which
/// carries `stdout` and `stderr` plus JSON framing and markers) still fits in
/// [`super::DEFAULT_TOOL_OUTPUT_MAX_BYTES`].
/// Fixed-budget wrapper used by tests and embedders; the dispatcher calls the capped form
/// with the timeout from `AgentConfig`.
#[allow(dead_code)]
pub async fn exec_shell_exec(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let budget = DEFAULT_TOOL_OUTPUT_MAX_BYTES;
    // Reserve room for JSON framing and one marker per stream.
    let per_stream = budget.saturating_sub(1024).max(2) / 2;
    let output = exec_shell_exec_capped(
        workspace_root,
        args,
        Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS),
        per_stream,
    )
    .await?;
    Ok(shell_output_to_json_capped(
        &output,
        budget,
        Some(Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS)),
    ))
}

/// Serializes a [`ShellOutput`] into the JSON tool result shape, echoing the deadline that
/// actually applied.
///
/// A request above the ceiling is clamped, so without this field the model would reason
/// about a timeout value that never took effect — the failure mode observed in Claude Code,
/// where clamping is silent and only a telemetry event records it.
pub fn shell_output_to_json(output: &ShellOutput, applied: Option<Duration>) -> String {
    let mut value = json!({
        "exit_code": output.exit_code,
        "success": output.exit_code == 0 && !output.timed_out,
        "stdout": output.stdout,
        "stderr": output.stderr,
        "truncated": output.truncated,
        "timed_out": output.timed_out,
        "duration_ms": output.duration_ms,
    });

    if let Some(obj) = value.as_object_mut() {
        if let Some(applied) = applied {
            obj.insert(
                "timeout_applied_seconds".to_string(),
                json!(applied.as_secs()),
            );
        }
        // Steer the next action: a timeout is a deadline the caller chose, not evidence
        // that the command is broken.
        obj.insert(
            "next".to_string(),
            json!(if output.timed_out {
                "The command was killed at its deadline. If it needed longer, call again with a larger timeout_seconds (a ceiling applies) or on_timeout=\"background\". Before re-running, check whether the killed command left a partial file, a held lock, or a half-written build directory."
            } else if output.exit_code == 0 {
                "Finished within its deadline."
            } else {
                "Finished with a non-zero exit code. Read stderr before changing anything."
            }),
        );
    }

    value.to_string()
}

/// Like [`shell_output_to_json`] but guarantees the result fits `budget` by
/// shrinking the streams *before* serialization, so the returned string stays
/// parseable JSON (and each shrunk stream carries its own truncation marker).
pub fn shell_output_to_json_capped(
    output: &ShellOutput,
    budget: usize,
    applied: Option<Duration>,
) -> String {
    let full = shell_output_to_json(output, applied);
    if full.len() <= budget {
        return full;
    }
    let mut limit = output.stdout.len().max(output.stderr.len());
    loop {
        limit /= 2;
        let shrunk = ShellOutput {
            stdout: cap_tool_output(output.stdout.clone(), limit),
            stderr: cap_tool_output(output.stderr.clone(), limit),
            truncated: output.truncated
                || output.stdout.len() > limit
                || output.stderr.len() > limit,
            ..output.clone()
        };
        let text = shell_output_to_json(&shrunk, applied);
        if text.len() <= budget {
            return text;
        }
        if limit < 512 {
            // JSON escaping (e.g. NUL -> "\\u0000") can outgrow the raw bytes,
            // so fall back to a marker-only result that is certainly parseable.
            return shell_output_to_json(
                &ShellOutput {
                    stdout: String::new(),
                    stderr: format!(
                        "[output omitted: stdout and stderr exceeded the {budget}-byte tool budget even after truncation. Redirect output to a file (e.g. `cmd > out.log 2>&1`) and read it with fs_read using a line range.]"
                    ),
                    truncated: true,
                    ..output.clone()
                },
                applied,
            );
        }
    }
}

#[derive(Debug, Default, Clone)]
struct CappedOutput {
    text: String,
    truncated: bool,
}

/// Runs a shell command with incremental, byte-capped output collection and a
/// hard timeout that kills the whole process group.
pub async fn exec_shell_exec_capped(
    workspace_root: &Path,
    args: &Value,
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<ShellOutput, String> {
    let command = args
        .get("command")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "shell_exec requires non-empty string 'command'".to_string())?;

    let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
        Some(rel) if !rel.trim().is_empty() => resolve_workspace_path(workspace_root, rel)?,
        _ => workspace_root.to_path_buf(),
    };

    let max_output_bytes = max_output_bytes.max(1);
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    cmd.current_dir(&cwd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);
    cmd.env_clear();
    for (key, value) in sanitized_shell_env() {
        cmd.env(key, value);
    }
    #[cfg(unix)]
    {
        // New process group so a timeout can kill grandchildren too.
        cmd.process_group(0);
    }

    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn shell command: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "failed to capture shell stdout".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "failed to capture shell stderr".to_string())?;

    // Drain both pipes concurrently so the child never blocks on a full pipe.
    let stdout_task = tokio::spawn(drain_capped(stdout, max_output_bytes));
    let stderr_task = tokio::spawn(drain_capped(stderr, max_output_bytes));

    let mut timed_out = false;
    let mut exit_status: Option<std::process::ExitStatus> = None;
    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => {
            exit_status =
                Some(status.map_err(|e| format!("failed to wait for shell command: {e}"))?);
        }
        Err(_) => {
            timed_out = true;
            kill_child_tree(&mut child).await;
        }
    }

    let duration_ms = started.elapsed().as_millis() as u64;
    // Pipes are closed now (child reaped / group killed), so draining ends at
    // EOF; the grace period only guards against a straggler that inherited the
    // pipe (e.g. `daemon &`) and would otherwise hang the tool call.
    let drain_grace = Duration::from_secs(2);
    let mut out = join_drain(stdout_task, drain_grace, "stdout").await;
    let err = join_drain(stderr_task, drain_grace, "stderr").await;

    if out.truncated {
        out.text
            .push_str(&stream_truncation_marker("stdout", max_output_bytes));
    }
    let mut stderr_out = err.text;
    if err.truncated {
        stderr_out.push_str(&stream_truncation_marker("stderr", max_output_bytes));
    }
    if timed_out {
        if !stderr_out.is_empty() {
            stderr_out.push('\n');
        }
        stderr_out.push_str(&format!(
            "[timed out after {duration_ms} ms; the command and its child processes were killed]"
        ));
    }

    let exit_code = exit_status.and_then(|status| status.code()).unwrap_or(-1);

    Ok(ShellOutput {
        exit_code,
        stdout: out.text,
        stderr: stderr_out,
        truncated: out.truncated || err.truncated,
        timed_out,
        duration_ms,
    })
}

async fn join_drain(
    task: tokio::task::JoinHandle<std::io::Result<CappedOutput>>,
    grace: Duration,
    stream: &str,
) -> CappedOutput {
    match tokio::time::timeout(grace, task).await {
        Ok(Ok(Ok(output))) => output,
        Ok(Ok(Err(err))) => {
            tracing::warn!(%err, stream, "shell_exec: failed to read {stream}");
            CappedOutput::default()
        }
        Ok(Err(join_err)) => {
            tracing::warn!(%join_err, stream, "shell_exec: drain task failed");
            CappedOutput::default()
        }
        Err(_) => CappedOutput {
            text: format!("[{stream} still open after the command exited; reader abandoned]"),
            truncated: false,
        },
    }
}

pub(crate) fn stream_truncation_marker(stream: &str, cap: usize) -> String {
    format!(
        "\n\n[truncated: {stream} capped at {cap} bytes; the remaining output was discarded. Redirect output to a file (e.g. `cmd > out.log 2>&1`) and read it with fs_read using a line range.]"
    )
}

/// Reads a child pipe to EOF, keeping at most `cap` bytes and draining the rest
/// so the child never blocks on a full pipe.
async fn drain_capped<R>(mut reader: R, cap: usize) -> std::io::Result<CappedOutput>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf = [0u8; 8192];
    let mut kept: Vec<u8> = Vec::with_capacity(cap.min(64 * 1024));
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buf).await?;
        if read == 0 {
            break;
        }
        let room = cap.saturating_sub(kept.len());
        if room == 0 {
            truncated = true;
            continue;
        }
        let take = room.min(read);
        kept.extend_from_slice(&buf[..take]);
        if take < read {
            truncated = true;
        }
    }

    // Trim a sequence the cap chopped in half, then decode lossily so real
    // invalid/binary bytes still render (as U+FFFD) instead of dropping the rest.
    if truncated {
        kept.truncate(utf8_safe_prefix_len(&kept));
    }
    let text = String::from_utf8_lossy(&kept).into_owned();
    Ok(CappedOutput { text, truncated })
}

async fn kill_child_tree(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Negative pid targets the whole process group created by process_group(0).
        let target = format!("-{pid}");
        let mut sent = false;
        for kill_bin in ["/bin/kill", "/usr/bin/kill", "kill"] {
            if Command::new(kill_bin)
                .args(["-KILL", "--", target.as_str()])
                .stderr(Stdio::null())
                .status()
                .await
                .is_ok_and(|status| status.success())
            {
                sent = true;
                break;
            }
        }
        if !sent {
            tracing::warn!(
                pid,
                "shell_exec: process-group kill failed; only the direct child will die"
            );
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}
