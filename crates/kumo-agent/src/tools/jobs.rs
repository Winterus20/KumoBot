use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use serde_json::Value;
use tokio::process::Command;

use super::filesystem::resolve_workspace_path;
use super::shell::{check_secret_paths, sanitized_shell_env};

// ---------------------------------------------------------------------------
// Background shell jobs
// ---------------------------------------------------------------------------

/// Generates a job id. Short enough to type, unique enough that a collision is not a
/// practical concern for a single daemon's job table.
pub fn new_job_id() -> String {
    format!("sh-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
}

/// Returns `(output_log_path, exit_sentinel_path)` for a job.
///
/// Both live under `artifacts/jobs` in the workspace so the model can read the full log
/// with `fs_read` instead of pulling it through a tool result.
pub fn job_paths(workspace_root: &Path, job_id: &str) -> (PathBuf, PathBuf) {
    let dir = workspace_root.join("artifacts").join("jobs");
    (
        dir.join(format!("{job_id}.log")),
        dir.join(format!("{job_id}.exit")),
    )
}

/// Handle returned when a command is detached instead of waited on.
pub struct JobSpawn {
    pub pid: Option<u32>,
    pub pgid: Option<i64>,
}

#[cfg(windows)]
fn ps_single_quoted(path: &Path) -> String {
    let raw = path.to_string_lossy().replace("'", "''");
    format!("'{raw}'")
}

/// Launches a command that must outlive the tool call.
///
/// Differences from [`super::exec_shell_exec_capped`], each load-bearing:
/// - `kill_on_drop(false)`: the child must not die when this function returns.
/// - stdout/stderr go to a **file the child owns**, not a pipe the daemon holds. A pipe
///   dies with the daemon and takes buffered bytes with it; a file does not.
/// - The command is wrapped so the shell writes its exit code to a sentinel file. That
///   file is the authoritative completion signal, and it survives a daemon restart because
///   the shell that writes it is the child's own process.
///
/// A detached task reaps the child while this daemon lives. If the daemon dies first the
/// child is reparented and reaped by init, and the sentinel still carries the exit code.
pub async fn spawn_background_shell(
    workspace_root: &Path,
    args: &Value,
    job_id: &str,
    output_path: &Path,
    sentinel_path: &Path,
) -> Result<JobSpawn, String> {
    let command = args
        .get("command")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "shell_exec requires non-empty string 'command'".to_string())?;

    // Same fail-closed floor as the foreground path: `on_timeout="background"`
    // reaches this function without passing through `exec_shell_exec_capped`, so
    // the airlock has to be applied here as well or it is one argument away from
    // being optional.
    check_secret_paths(command)?;

    let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
        Some(rel) if !rel.trim().is_empty() => resolve_workspace_path(workspace_root, rel)?,
        _ => workspace_root.to_path_buf(),
    };

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create job dir {}: {e}", parent.display()))?;
    }
    // Remove a stale sentinel so a recycled id cannot report a previous run's exit code.
    let _ = std::fs::remove_file(sentinel_path);

    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(output_path)
        .map_err(|e| format!("failed to open job log {}: {e}", output_path.display()))?;
    let log_err = log
        .try_clone()
        .map_err(|e| format!("failed to duplicate job log handle: {e}"))?;

    // The wrapper records the exit code even when the command itself fails to parse: `sh`
    // exits non-zero and still reaches the sentinel write.
    //
    // The command runs in a *subshell* on purpose. Without it, a command containing `exit`
    // would terminate this shell before the sentinel was written, and the job would look
    // permanently "running" to every later probe. The subshell scopes that `exit`.
    #[cfg(not(windows))]
    let mut cmd = {
        let wrapped = format!(
            "(\n{command}\n)\n__kumo_rc=$?\nprintf '%s\\n' \"$__kumo_rc\" > \"$KUMO_JOB_SENTINEL\"\nexit $__kumo_rc"
        );
        let mut c = Command::new("sh");
        c.args(["-c", &wrapped]);
        c
    };

    // Windows has no subshell: `exit` inside a PowerShell scriptblock invoked with `&`
    // terminates the host process, so a sentinel write after it would never run
    // (verified on PowerShell 5.1 and 7.7). The isolation needs a process boundary:
    // the wrapper script runs the command script as a separate `powershell -File`
    // process, captures `$LASTEXITCODE`, writes the sentinel, and exits with the same
    // code. The command script ends with an explicit `exit $LASTEXITCODE` because a
    // bare `powershell -File` exits 0 when its last statement is a failing native
    // command. `-ExecutionPolicy Bypass` covers generated scripts on hosts whose
    // default policy refuses every `.ps1` file.
    #[cfg(windows)]
    let mut cmd = {
        let job_dir = sentinel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| workspace_root.join("artifacts").join("jobs"));
        std::fs::create_dir_all(&job_dir)
            .map_err(|e| format!("failed to create job dir {}: {e}", job_dir.display()))?;
        let inner_path = job_dir.join(format!("{job_id}.cmd.ps1"));
        let wrapper_path = job_dir.join(format!("{job_id}.wrapper.ps1"));
        let mut inner = String::with_capacity(command.len() + 64);
        inner.push_str(command);
        inner.push('\n');
        inner.push_str("if ($null -ne $LASTEXITCODE) { exit $LASTEXITCODE }");
        inner.push('\n');
        std::fs::write(&inner_path, inner).map_err(|e| {
            format!(
                "failed to write job command script {}: {e}",
                inner_path.display()
            )
        })?;
        let inner_literal = ps_single_quoted(&inner_path);
        let mut wrapper = String::with_capacity(inner_literal.len() + 256);
        wrapper.push_str(&format!(
            "& powershell -NoProfile -ExecutionPolicy Bypass -File {inner_literal}"
        ));
        wrapper.push('\n');
        wrapper.push_str("$__kumo_rc = $LASTEXITCODE");
        wrapper.push('\n');
        wrapper.push_str("if ($null -eq $__kumo_rc) { $__kumo_rc = 1 }");
        wrapper.push('\n');
        wrapper.push_str(&format!(
            "Remove-Item -LiteralPath {inner_literal} -ErrorAction SilentlyContinue"
        ));
        wrapper.push('\n');
        wrapper.push_str("$__kumo_rc | Out-File -FilePath $env:KUMO_JOB_SENTINEL -Encoding ascii");
        wrapper.push('\n');
        wrapper.push_str("exit $__kumo_rc");
        wrapper.push('\n');
        std::fs::write(&wrapper_path, wrapper).map_err(|e| {
            format!(
                "failed to write job wrapper script {}: {e}",
                wrapper_path.display()
            )
        })?;
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
        c.arg(&wrapper_path);
        c
    };
    cmd.current_dir(&cwd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::from(log));
    cmd.stderr(Stdio::from(log_err));
    // The whole point: this child must survive the tool call returning.
    cmd.kill_on_drop(false);
    cmd.env_clear();
    for (key, value) in sanitized_shell_env() {
        cmd.env(key, value);
    }
    cmd.env("KUMO_JOB_SENTINEL", sentinel_path);
    cmd.env("KUMO_JOB_ID", job_id);
    #[cfg(unix)]
    {
        // New process group so the job can be killed as a unit later.
        cmd.process_group(0);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn background command: {e}"))?;
    let pid = child.id();

    // Reap while we are alive so the child does not become a zombie. Detached on purpose:
    // the tool call must not wait for it.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });

    Ok(JobSpawn {
        pid,
        // `process_group(0)` makes the child its own group leader, so pgid == pid.
        pgid: pid.map(|p| p as i64),
    })
}

/// Outcome of inspecting a job without waiting on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobProbeStatus {
    /// Still alive; the sentinel has not been written.
    Running,
    /// Finished with this exit code.
    Exited(i32),
    /// No sentinel and no live process: it died without reporting, or the pid was reused.
    Lost,
}

/// A snapshot of a job's state, cheap enough to take on every poll.
#[derive(Debug, Clone)]
pub struct JobProbe {
    pub status: JobProbeStatus,
    pub tail: String,
    pub output_bytes: u64,
    /// How long since the log last grew. Distinguishes "working" from "hung", which are
    /// otherwise byte-identical from the outside.
    pub last_output_age: Option<Duration>,
}

/// Reads the current boot id, used to detect that a recorded pid belongs to a previous
/// boot and therefore cannot be trusted to identify the same process.
pub fn current_boot_id() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Identity token for a process, used together with the boot id to distinguish a live job
/// from a recycled pid. The token is only ever compared against a token recorded for the
/// same pid on the same OS, so equality (same process vs. pid reuse) is all that matters,
/// even though the units differ by platform:
///
/// - Unix: field 22 (`starttime`) of `/proc/<pid>/stat`, clock ticks since boot.
/// - Windows: the process creation time from `GetProcessTimes`, a `FILETIME` in 100ns
///   intervals since 1601-01-01, recombined into a single `i64`.
///
/// Returns `None` when no such process is running (or it cannot be inspected).
pub fn proc_starttime(pid: i64) -> Option<i64> {
    proc_starttime_impl(pid)
}

#[cfg(not(windows))]
fn proc_starttime_impl(pid: i64) -> Option<i64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // `comm` (field 2) may contain spaces and parentheses, so count from the last ')'.
    // Fields after comm begin at field 3, so starttime (22) is index 19.
    let close = stat.rfind(')')?;
    stat.get(close + 2..)?
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

#[cfg(windows)]
fn proc_starttime_impl(pid: i64) -> Option<i64> {
    // Windows pids are u32; a non-positive or out-of-range value cannot be a live process.
    if pid <= 0 {
        return None;
    }
    let pid = u32::try_from(pid).ok()?;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    // Declared directly against kernel32 so no extra crate dependency is needed:
    // `OpenProcess` with `PROCESS_QUERY_LIMITED_INFORMATION` is sufficient for
    // `GetProcessTimes`, and the creation time identifies the process instance.
    extern "system" {
        fn OpenProcess(
            desired_access: u32,
            inherit_handle: i32,
            process_id: u32,
        ) -> *mut std::ffi::c_void;
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    // SAFETY: `handle` is owned by this call and closed on every path below;
    // `creation` outlives the `GetProcessTimes` call that fills it.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut creation = FileTime { low: 0, high: 0 };
        let mut exit = FileTime { low: 0, high: 0 };
        let mut kernel = FileTime { low: 0, high: 0 };
        let mut user = FileTime { low: 0, high: 0 };
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let filetime = (u64::from(creation.high) << 32) | u64::from(creation.low);
        i64::try_from(filetime).ok()
    }
}

/// Returns true when `pid` is alive and, if a start time was recorded, is the same process.
pub fn pid_is_live(pid: i64, expected_starttime: Option<i64>) -> bool {
    match proc_starttime(pid) {
        // Live and, when we have a record, provably the same process.
        Some(actual) => expected_starttime.is_none_or(|expected| expected == actual),
        None => false,
    }
}

/// Reads the last `max_bytes` of a file on a char boundary.
pub(crate) fn read_tail(path: &Path, max_bytes: usize) -> (String, u64) {
    use std::io::{Read, Seek, SeekFrom};

    let Ok(mut file) = std::fs::File::open(path) else {
        return (String::new(), 0);
    };
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    if total == 0 {
        return (String::new(), 0);
    }
    let max_bytes = max_bytes.max(1) as u64;
    let start = total.saturating_sub(max_bytes);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return (String::new(), total);
    }
    let mut buf = Vec::with_capacity(max_bytes as usize);
    if file.read_to_end(&mut buf).is_err() {
        return (String::new(), total);
    }
    // A tail cut mid-sequence would render as U+FFFD; skip leading continuation bytes so
    // the output starts on a char boundary.
    if start > 0 {
        let skip = buf
            .iter()
            .position(|b| (*b & 0xC0) != 0x80)
            .unwrap_or(buf.len());
        buf.drain(..skip);
    }
    (String::from_utf8_lossy(&buf).into_owned(), total)
}

/// Inspects a job from its files and process identity, without needing the database.
pub fn probe_shell_job(
    output_path: &Path,
    sentinel_path: &Path,
    pid: Option<i64>,
    expected_starttime: Option<i64>,
    tail_bytes: usize,
) -> JobProbe {
    let (tail, output_bytes) = read_tail(output_path, tail_bytes);
    let last_output_age = std::fs::metadata(output_path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|m| std::time::SystemTime::now().duration_since(m).ok());

    // The sentinel is authoritative: the shell writes it whatever happens to the command,
    // and it survives a daemon restart because the child owns it.
    if let Some(code) = std::fs::read_to_string(sentinel_path)
        .ok()
        .and_then(|text| text.trim().parse::<i32>().ok())
    {
        return JobProbe {
            status: JobProbeStatus::Exited(code),
            tail,
            output_bytes,
            last_output_age,
        };
    }

    if let Some(pid) = pid {
        if pid_is_live(pid, expected_starttime) {
            return JobProbe {
                status: JobProbeStatus::Running,
                tail,
                output_bytes,
                last_output_age,
            };
        }
    }

    JobProbe {
        status: JobProbeStatus::Lost,
        tail,
        output_bytes,
        last_output_age,
    }
}

/// Sends a signal to a whole process group.
#[cfg(unix)]
async fn signal_group(pgid: i64, signal: &str) -> bool {
    let target = format!("-{pgid}");
    for kill_bin in ["/bin/kill", "/usr/bin/kill", "kill"] {
        if Command::new(kill_bin)
            .args([signal, "--", target.as_str()])
            .stderr(Stdio::null())
            .status()
            .await
            .is_ok_and(|status| status.success())
        {
            return true;
        }
    }
    false
}

/// Stops a background job: SIGTERM to the group, a grace period, then SIGKILL.
///
/// The grace period matters because a build tool flushing artifacts needs a chance to
/// finish; a bare SIGKILL leaves half-written output that the model then reasons about.
pub async fn kill_shell_job(pid: i64, grace: Duration) -> Result<(), String> {
    #[cfg(unix)]
    {
        let pgid = pid;
        if signal_group(pgid, "-TERM").await {
            let deadline = Instant::now() + grace;
            while Instant::now() < deadline {
                if proc_starttime(pid).is_none() {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        if signal_group(pgid, "-KILL").await {
            return Ok(());
        }
        Err(format!(
            "failed to signal process group {pgid}; the job may still be running"
        ))
    }
    #[cfg(not(unix))]
    {
        let _ = grace;
        Err(format!(
            "killing a background job is not supported on this platform (pid {pid})"
        ))
    }
}

#[cfg(test)]
mod background_airlock_tests {
    use super::*;
    use serde_json::json;

    /// The detached path (`on_timeout="background"`) never touches
    /// `exec_shell_exec_capped`, so its airlock needs its own proof: the call
    /// must fail before any job artifact — log, sentinel, generated script —
    /// reaches the workspace.
    #[tokio::test]
    async fn background_shell_refuses_a_credential_path_before_writing_artifacts() {
        let root = std::env::temp_dir().join(format!("kumo_job_airlock_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let job_id = "sh-airlock";
        let (log_path, sentinel_path) = job_paths(&root, job_id);

        let err = match spawn_background_shell(
            &root,
            &json!({ "command": "cat ~/.ssh/id_rsa" }),
            job_id,
            &log_path,
            &sentinel_path,
        )
        .await
        {
            Ok(_) => panic!("the background path must apply the same airlock"),
            Err(err) => err,
        };

        assert!(err.contains(".ssh"), "the path must be named: {err}");
        assert!(
            !err.contains("id_rsa"),
            "the refusal must not echo the command: {err}"
        );
        assert!(!log_path.exists(), "no job log for a refused command");
        assert!(!sentinel_path.exists(), "no job sentinel for a refused command");
        assert!(
            !root.join("artifacts").exists(),
            "the job directory must not be created for a refused command"
        );

        // The same entry point still accepts an ordinary command, so the check
        // rejects the path and not the tool.
        check_secret_paths("echo hello").expect("an ordinary command must pass");

        let _ = std::fs::remove_dir_all(&root);
    }
}
