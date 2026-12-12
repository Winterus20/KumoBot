//! Per-bot cua-driver sidecar registration (computer-use Faz C, slice C1).
//!
//! Topology (contract §1.2): the daemon is kumod's child and kumod itself
//! never speaks to it — it only hands the daemon's pipe name to the stdio
//! MCP shim (`cua-driver mcp --socket …`), which the `McpManager` owns.
//! That keeps ADR-0002 intact: external processes are reached exclusively
//! through stdio MCP; the daemon is process supervision, not a channel.
//! The shim is registered **only** from an explicit start action
//! (`ensure_computer_clone`): nothing here runs at boot, and no tool call
//! ever lazily spawns a daemon.
//!
//! Readiness is measured with an allowed `call get_screen_size` probe —
//! never `status`, whose exit 0 hides an incompatible daemon (contract §7).
//!
//! Isolation honesty (contract §1.3/§1.5 + O-11 rehearsal): the per-bot
//! `CUA_DRIVER_RS_HOME` scopes config/pid/cache, but that variable alone
//! does **not** scope `version_check.json` — with only it set, the C1 probe
//! (2026-12-13) measured the cache rewritten in the **global** home while
//! the isolated home stayed empty. The O-11 rehearsal set the env
//! **triple** (`HOME` + `USERPROFILE` + `CUA_DRIVER_RS_HOME`, all pointed
//! at the isolated home) and the write went to the isolated home with the
//! real home untouched (`%TEMP%\opencode\o11-rehearsal\evidence\`); which
//! of the three variables is decisive was **not** isolated by that
//! rehearsal, so all three are set together (belt and braces) and no claim
//! is made that any single one is the mechanism. Daemon children here
//! always receive the triple; `probe_daemon` still reports where the cache
//! actually is instead of assuming. Kumod never triggers the write itself:
//! `check_for_update` is outside the model allowlist.
//!
//! Install-time rule (O-11, decision recorded): the stock `install.ps1`
//! alone is **not safe to run** — it is not daemon-neutral and
//! unconditionally stops every `cua-driver` process on the machine. Only
//! the *guarded* flow is safe: check for running daemons first and
//! defer/report instead of installing while another bot's daemon lives.
//! No vendored installer patch: a forked installer drifts
//! from upstream SHA verification, which is the very evidence the pin
//! rests on. The version pin is always explicit
//! (`CUA_DRIVER_RS_VERSION=0.73.7`): the tag installer bakes 0.73.6, and
//! acceptance is verified with `cua-driver --version` in
//! [`resolve_driver`]. Removal must verify daemon exit and retry around
//! the freshly-downloaded-exe lock (O-11); [`ComputerDaemon::shutdown`]
//! reaps the child so the deleter can check exit first.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex as StdMutex;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use kumo_proto::{
    computer_surface_forbidden_tool, frame_fingerprint, McpServerConfig, McpServerStatus,
    MCP_NONASCII_SEGMENT_MARKER,
};
use serde_json::json;
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use super::browser_registration::browser_id_suffix;
use super::manager::format_mcp_tool_name;
use super::McpManager;
use crate::client::McpImageBlock;

/// Prefix every per-bot computer clone id carries (the deliberate sibling
/// of `browser_registration::BROWSER_SERVER_ID_PREFIX`).
pub const COMPUTER_SERVER_ID_PREFIX: &str = "computer-";

/// Environment override naming the cua-driver binary (absolute path, or a
/// relative path resolved against the daemon's working directory).
pub const COMPUTER_DRIVER_BIN_ENV: &str = "KUMO_COMPUTER_DRIVER_BIN";

/// The pinned cua-driver version this slice is written against.
pub const PINNED_CUA_DRIVER_VERSION: &str = "0.73.7";

/// Install-time pin variable (O-11): the tag installer bakes 0.73.6, so an
/// out-of-band install must always pass `CUA_DRIVER_RS_VERSION=0.73.7`
/// explicitly and verify with `cua-driver --version`.
pub const CUA_DRIVER_RS_VERSION_ENV: &str = "CUA_DRIVER_RS_VERSION";

/// Display name shown in the MCP panel for every computer clone.
pub const COMPUTER_SERVER_NAME: &str = "Bilgisayar (cua-driver)";

/// Core driver tools that must be advertised for a clone to register
/// (contract §1.7 registration audit): a driver whose surface shrank below
/// these is not silently reported as working.
pub const CORE_COMPUTER_TOOLS: &[&str] = &[
    "get_window_state",
    "get_desktop_state",
    "list_windows",
    "click",
    "type_text",
];

/// Accepted driver version range: `0.73.7 ≤ v < 0.74.0`.
const ACCEPTED_MAJOR_MINOR: (u64, u64) = (0, 73);
const ACCEPTED_MIN_PATCH: u64 = 7;

/// Total readiness budget for a freshly spawned daemon (contract §1.2:
/// 3 s budget). The retry cadence is 250 ms ([`DAEMON_READY_POLL_INTERVAL`],
/// nominally 20 attempts — [`DAEMON_READY_MAX_ATTEMPTS`]); the 3 s deadline
/// is authoritative, so a slow probe cuts the loop before attempt 20.
const DAEMON_READY_BUDGET: Duration = Duration::from_secs(3);
/// Poll cadence between readiness probes (contract §1.2: 20×250 ms).
const DAEMON_READY_POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Nominal readiness attempt cap (contract §1.2: 20×250 ms); the
/// [`DAEMON_READY_BUDGET`] deadline may cut the loop earlier.
const DAEMON_READY_MAX_ATTEMPTS: usize = 20;
/// Per-attempt probe timeout while spawning. Lower than the standalone
/// probe budget so several readiness attempts fit inside
/// [`DAEMON_READY_BUDGET`]; a single 3 s probe would eat the whole window.
const READINESS_PROBE_TIMEOUT: Duration = Duration::from_millis(500);
/// Single (standalone) health-probe budget (`call get_screen_size`,
/// contract §7: 3 s, once at `start`).
const PROBE_CALL_TIMEOUT: Duration = Duration::from_secs(3);
/// Version probe budget (`cua-driver --version`).
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Frame byte cap after JPEG re-encode (contract §3.1 hard bound).
const FRAME_MAX_BYTES: usize = 256 * 1024;
/// Cap on the retry dimension when a frame exceeds [`FRAME_MAX_BYTES`]
/// (V-C1 #6): the actual retry bound is `min(FRAME_RETRY_MAX_DIM, max_dim/2)`.
const FRAME_RETRY_MAX_DIM: u32 = 640;

/// Short deterministic server id for one bot: `computer-` + the same
/// 8-character suffix rule as the browser clone (single source:
/// [`browser_id_suffix`]). `bot_…ccddeeff` → `computer-ccddeeff` (17 chars:
/// the 9-char `computer-` prefix plus the 8-char suffix).
pub fn computer_server_id(bot_id: &str) -> String {
    format!("{COMPUTER_SERVER_ID_PREFIX}{}", browser_id_suffix(bot_id))
}

/// Named-pipe endpoint of one bot's daemon: `\\.\pipe\kumo-computer-<8>`.
pub fn computer_pipe_name(bot_id: &str) -> String {
    format!(r"\\.\pipe\kumo-computer-{}", browser_id_suffix(bot_id))
}

/// Per-bot driver home: `<home>/computer/<bot_id>/cua-driver-home`
/// (the runtime `CUA_DRIVER_RS_HOME`: config/pid/cache).
pub fn computer_driver_home(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join("cua-driver-home")
}

/// Pinned install path: `<home>/tools/cua-driver-0.73.7/cua-driver.exe`.
pub fn pinned_driver_path(home: &Path) -> PathBuf {
    home.join("tools")
        .join(format!("cua-driver-{PINNED_CUA_DRIVER_VERSION}"))
        .join("cua-driver.exe")
}

/// Contract §1.4 junction path: `<home>/tools/cua-driver/bin/cua-driver.exe`
/// (the isolated install's `CUA_DRIVER_RS_INSTALL_DIR`). Checked as a
/// second pinned candidate, after [`pinned_driver_path`].
pub fn pinned_driver_bin_path(home: &Path) -> PathBuf {
    home.join("tools")
        .join("cua-driver")
        .join("bin")
        .join("cua-driver.exe")
}

// ---------------------------------------------------------------------------
// Driver resolution (§1.4: env → pinned → PATH → none, fail-closed)
// ---------------------------------------------------------------------------

/// Where the resolved driver binary came from.
///
/// mcp-local mirror of the proto `ComputerDriverSource` (slice C2): the
/// variants are deliberately identical (`Env`, `Pinned`, `Path`) so the
/// single conversion point in `kumo-server` can match exhaustively —
/// adding a proto variant then fails compilation there instead of drifting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverSource {
    Env,
    Pinned,
    Path,
}

impl DriverSource {
    /// Stable short slug for logs/details.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Pinned => "pinned",
            Self::Path => "path",
        }
    }
}

/// Why the driver cannot be used. mcp-local mirror of the proto
/// `ComputerDriverUnavailableReason` (slice C2), same 1:1 conversion rule
/// as [`DriverSource`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputerDriverUnavailableReason {
    MissingBinary,
    UnsupportedVersion,
    UnsupportedPlatform,
    Incompatible,
    SpawnFailed,
    HandshakeFailed,
    NotStarted,
}

impl ComputerDriverUnavailableReason {
    /// Stable snake-case slug for DTO/details.
    pub fn slug(self) -> &'static str {
        match self {
            Self::MissingBinary => "missing_binary",
            Self::UnsupportedVersion => "unsupported_version",
            Self::UnsupportedPlatform => "unsupported_platform",
            Self::Incompatible => "incompatible",
            Self::SpawnFailed => "spawn_failed",
            Self::HandshakeFailed => "handshake_failed",
            Self::NotStarted => "not_started",
        }
    }
}

/// Outcome of driver resolution: candidate selection plus the one-shot
/// version probe. `identity_verified` is `false` for a PATH-resolved binary
/// (no runtime signature check is performed — contract §1.4/O-7); the
/// honest fact travels in `detail` for the DTO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverResolution {
    pub path: Option<PathBuf>,
    pub source: Option<DriverSource>,
    pub version: Option<String>,
    pub reason: Option<ComputerDriverUnavailableReason>,
    pub detail: Option<String>,
    pub identity_verified: bool,
    /// Every location probed, for the honest missing-binary detail line.
    pub checked: Vec<String>,
}

fn missing_resolution(checked: Vec<String>, detail: String) -> DriverResolution {
    DriverResolution {
        path: None,
        source: None,
        version: None,
        reason: Some(ComputerDriverUnavailableReason::MissingBinary),
        detail: Some(detail),
        identity_verified: false,
        checked,
    }
}

/// Absolute form of `path` (same helper rule as the browser resolvers).
fn absolute_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// First existing `name` (+ `PATHEXT` extensions on Windows) on `PATH`.
fn find_on_path(path_var: Option<&OsStr>, path_ext: Option<&OsStr>, name: &str) -> Option<PathBuf> {
    let path_var = path_var?;
    let extensions: Vec<&str> = path_ext
        .and_then(OsStr::to_str)
        .map(|value| value.split(';').filter(|ext| !ext.is_empty()).collect())
        .unwrap_or_default();
    std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| {
            let direct = dir.join(name);
            if direct.is_file() {
                return Some(direct);
            }
            extensions.iter().find_map(|ext| {
                let candidate = dir.join(format!("{name}{ext}"));
                candidate.is_file().then_some(candidate)
            })
        })
}

/// Pure candidate selection (no process execution): env override first —
/// authoritative when set and non-empty, so a stale override fails closed
/// instead of silently running a different install — then the pinned
/// candidates, then PATH. The version probe is applied by
/// [`resolve_driver`].
pub(crate) fn resolve_driver_from(
    home: &Path,
    env_override: Option<&str>,
    path_var: Option<&OsStr>,
    path_ext: Option<&OsStr>,
) -> DriverResolution {
    let mut checked: Vec<String> = Vec::new();

    if let Some(raw) = env_override.map(str::trim).filter(|v| !v.is_empty()) {
        let path = absolute_path(Path::new(raw));
        checked.push(format!("env {COMPUTER_DRIVER_BIN_ENV}={}", path.display()));
        if path.is_file() {
            return DriverResolution {
                path: Some(path),
                source: Some(DriverSource::Env),
                version: None,
                reason: None,
                detail: None,
                identity_verified: true,
                checked,
            };
        }
        return missing_resolution(
            checked,
            format!(
                "driver binary from {COMPUTER_DRIVER_BIN_ENV} not found: {}",
                path.display()
            ),
        );
    }
    checked.push(format!("env {COMPUTER_DRIVER_BIN_ENV} (unset)"));

    for candidate in [pinned_driver_path(home), pinned_driver_bin_path(home)] {
        checked.push(candidate.display().to_string());
        if candidate.is_file() {
            return DriverResolution {
                path: Some(candidate),
                source: Some(DriverSource::Pinned),
                version: None,
                reason: None,
                detail: None,
                identity_verified: true,
                checked,
            };
        }
    }

    checked.push("PATH (cua-driver)".to_string());
    if let Some(found) = find_on_path(path_var, path_ext, "cua-driver") {
        return DriverResolution {
            path: Some(found),
            source: Some(DriverSource::Path),
            version: None,
            reason: None,
            detail: Some(
                "driver resolved from PATH; identity not verified \
                 (no runtime signature check)"
                    .to_string(),
            ),
            identity_verified: false,
            checked,
        };
    }

    missing_resolution(
        checked.clone(),
        format!("cua-driver not found; checked: {}", checked.join(" | ")),
    )
}

/// Parse a `cua-driver --version` output (`cua-driver 0.73.7`) into
/// `(major, minor, patch)`.
pub(crate) fn parse_driver_version(output: &str) -> Option<(u64, u64, u64)> {
    for token in output.split_whitespace() {
        let token = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
        let mut parts = token.split('.');
        let (Some(major), Some(minor), Some(patch)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if parts.next().is_some() {
            continue;
        }
        if let (Ok(major), Ok(minor), Ok(patch)) = (
            major.parse::<u64>(),
            minor.parse::<u64>(),
            patch.parse::<u64>(),
        ) {
            return Some((major, minor, patch));
        }
    }
    None
}

/// Whether a parsed version is inside `0.73.7 ≤ v < 0.74.0`.
pub(crate) fn driver_version_accepted(version: (u64, u64, u64)) -> bool {
    (version.0, version.1) == ACCEPTED_MAJOR_MINOR && version.2 >= ACCEPTED_MIN_PATCH
}

/// Run `<binary> --version` once with a hard timeout; returns stdout text.
fn probe_driver_version_string(path: &Path) -> Result<String, String> {
    let mut child = std::process::Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("could not run {} --version: {err}", path.display()))?;
    let deadline = Instant::now() + VERSION_PROBE_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "{} --version did not answer within {}s",
                        path.display(),
                        VERSION_PROBE_TIMEOUT.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => return Err(format!("waiting for --version failed: {err}")),
        }
    };
    let output = child
        .wait_with_output()
        .map_err(|err| format!("collecting --version output failed: {err}"))?;
    let _ = status;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Apply the one-shot version probe to a selected candidate: an
/// out-of-range version refuses (`UnsupportedVersion`), never a downgrade
/// to some other candidate.
fn apply_version_probe(mut resolution: DriverResolution) -> DriverResolution {
    let Some(path) = resolution.path.clone() else {
        return resolution;
    };
    match probe_driver_version_string(&path) {
        Ok(text) => match parse_driver_version(&text) {
            Some(version) => {
                let rendered = format!("{}.{}.{}", version.0, version.1, version.2);
                resolution.version = Some(rendered.clone());
                if !driver_version_accepted(version) {
                    resolution.reason = Some(ComputerDriverUnavailableReason::UnsupportedVersion);
                    resolution.detail = Some(format!(
                        "unsupported driver version {rendered}; \
                         {PINNED_CUA_DRIVER_VERSION} required (0.73.7 ≤ v < 0.74.0)"
                    ));
                }
            }
            None => {
                resolution.reason = Some(ComputerDriverUnavailableReason::UnsupportedVersion);
                resolution.detail = Some(format!(
                    "could not parse driver version from `{}`",
                    text.trim()
                ));
            }
        },
        Err(err) => {
            resolution.reason = Some(ComputerDriverUnavailableReason::SpawnFailed);
            resolution.detail = Some(err);
        }
    }
    resolution
}

/// Resolve the driver using the live process environment (contract §1.4):
/// env `KUMO_COMPUTER_DRIVER_BIN` → pinned `<home>/tools` candidates →
/// PATH → `MissingBinary`. The selected binary's `--version` is probed
/// once; out-of-range refuses.
pub fn resolve_driver(home: &Path) -> DriverResolution {
    let env_override = std::env::var(COMPUTER_DRIVER_BIN_ENV).ok();
    let path_var = std::env::var_os("PATH");
    let path_ext = std::env::var_os("PATHEXT");
    let selected = resolve_driver_from(
        home,
        env_override.as_deref(),
        path_var.as_deref(),
        path_ext.as_deref(),
    );
    apply_version_probe(selected)
}

// ---------------------------------------------------------------------------
// Daemon process (§1.2: serve first, ready by call probe, RAII)
// ---------------------------------------------------------------------------

/// Poll `probe` until it reports ready, the child dies, or `budget` runs
/// out. Extracted so the timeout path is unit-testable without a real
/// driver.
async fn wait_until_ready<P, Fut, A>(
    mut probe: P,
    mut alive: A,
    budget: Duration,
) -> Result<(), String>
where
    P: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
    A: FnMut() -> bool,
{
    let deadline = Instant::now() + budget;
    let mut attempts = 0usize;
    loop {
        if !alive() {
            return Err("computer daemon exited before becoming ready".to_string());
        }
        attempts += 1;
        if probe().await {
            return Ok(());
        }
        if attempts >= DAEMON_READY_MAX_ATTEMPTS || Instant::now() >= deadline {
            return Err(format!(
                "computer daemon did not become ready within {}s ({attempts} probes)",
                budget.as_secs()
            ));
        }
        tokio::time::sleep(DAEMON_READY_POLL_INTERVAL).await;
    }
}

/// The per-bot `cua-driver serve` child. RAII: `Drop` kills it;
/// [`Self::shutdown`] asks it to stop first (`stop --socket`), then kills.
pub struct ComputerDaemon {
    child: StdMutex<Option<Child>>,
    stderr_task: StdMutex<Option<JoinHandle<()>>>,
    pipe: String,
    driver_path: PathBuf,
    home: PathBuf,
    driver_home: PathBuf,
    bot_id: String,
}

impl std::fmt::Debug for ComputerDaemon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ComputerDaemon")
            .field("pipe", &self.pipe)
            .field("driver_path", &self.driver_path)
            .field("bot_id", &self.bot_id)
            .field("alive", &self.is_alive())
            .finish()
    }
}

fn child_is_alive(child: &StdMutex<Option<Child>>) -> bool {
    match child.lock() {
        Ok(mut guard) => match guard.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        },
        Err(_) => false,
    }
}

impl ComputerDaemon {
    /// Start `serve --socket <pipe> --pid-file <driver_home>/daemon.pid`
    /// with the isolated per-bot home, then wait until the daemon answers
    /// the allowed `call get_screen_size` probe. `status` is never used
    /// for readiness (contract §7). No autostart surface is touched and no
    /// `--permission-mode` is passed (Wave 2 standard tier).
    pub async fn spawn(driver_path: &Path, home: &Path, bot_id: &str) -> Result<Self, String> {
        let driver_home = computer_driver_home(home, bot_id);
        std::fs::create_dir_all(&driver_home)
            .map_err(|err| format!("could not create {}: {err}", driver_home.display()))?;
        let pipe = computer_pipe_name(bot_id);
        let pid_file = driver_home.join("daemon.pid");

        let mut cmd = Command::new(driver_path);
        cmd.args(["serve", "--socket", &pipe, "--pid-file"])
            .arg(&pid_file)
            .env("CUA_DRIVER_RS_HOME", &driver_home)
            .env("HOME", &driver_home)
            .env("USERPROFILE", &driver_home)
            .env("DO_NOT_TRACK", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|err| {
            format!(
                "failed to start computer daemon '{}': {err}",
                driver_path.display()
            )
        })?;
        let stderr_task = child.stderr.take().map(|stream| {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        debug!(daemon_stderr = %trimmed, "computer daemon stderr");
                    }
                }
            })
        });
        let child_slot = StdMutex::new(Some(child));

        let probe_driver = driver_path.to_path_buf();
        let probe_pipe = pipe.clone();
        let probe_home = driver_home.clone();
        let alive_slot = &child_slot;
        wait_until_ready(
            || {
                let drv = probe_driver.clone();
                let pipe = probe_pipe.clone();
                let home = probe_home.clone();
                async move {
                    matches!(
                        probe_daemon_with_timeout(
                            &drv,
                            &pipe,
                            Some(&home),
                            READINESS_PROBE_TIMEOUT,
                        )
                        .await
                        .outcome,
                        DriverProbeOutcome::Healthy { .. }
                    )
                }
            },
            || child_is_alive(alive_slot),
            DAEMON_READY_BUDGET,
        )
        .await
        .map_err(|err| {
            if let Ok(mut guard) = child_slot.lock() {
                if let Some(mut child) = guard.take() {
                    let _ = child.start_kill();
                }
            }
            format!("computer daemon spawn failed: {err}")
        })?;

        Ok(Self {
            child: child_slot,
            stderr_task: StdMutex::new(stderr_task),
            pipe,
            driver_path: driver_path.to_path_buf(),
            home: home.to_path_buf(),
            driver_home,
            bot_id: bot_id.to_string(),
        })
    }

    /// This daemon's named-pipe endpoint.
    pub fn pipe(&self) -> &str {
        &self.pipe
    }

    /// The resolved driver binary this daemon runs.
    pub fn driver_path(&self) -> &Path {
        &self.driver_path
    }

    /// The daemon data home (`<home>` passed to [`Self::spawn`]).
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// The isolated per-bot driver home (`CUA_DRIVER_RS_HOME`).
    pub fn driver_home(&self) -> &Path {
        &self.driver_home
    }

    /// Whether the daemon child is still running.
    pub fn is_alive(&self) -> bool {
        child_is_alive(&self.child)
    }

    /// Ask the daemon to stop (`stop --socket <pipe>`), then kill and reap
    /// the child. The stop request is best-effort: the kill is the backstop.
    pub async fn shutdown(self) {
        let mut stop_cmd = Command::new(&self.driver_path);
        stop_cmd
            .args(["stop", "--socket", &self.pipe])
            .env("CUA_DRIVER_RS_HOME", &self.driver_home)
            .env("HOME", &self.driver_home)
            .env("USERPROFILE", &self.driver_home)
            .env("DO_NOT_TRACK", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(Ok(output)) =
            tokio::time::timeout(Duration::from_secs(5), stop_cmd.output()).await
        {
            if !output.status.success() {
                debug!(
                    pipe = %self.pipe,
                    status = %output.status,
                    "computer daemon stop request was not successful; killing"
                );
            }
        }
        let child = self.child.lock().ok().and_then(|mut guard| guard.take());
        if let Some(mut child) = child {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        if let Ok(mut guard) = self.stderr_task.lock() {
            if let Some(task) = guard.take() {
                task.abort();
            }
        }
        // V-C1 #5: a graceful stop may leave the daemon pid file behind,
        // which the boot sweep would later report as a false orphan WARN.
        // Remove it only after the child is reaped (best-effort: a failed
        // removal resurfaces as one sweep WARN, never as an error here).
        let pid_file = self.driver_home.join("daemon.pid");
        if let Err(err) = std::fs::remove_file(&pid_file) {
            if err.kind() != std::io::ErrorKind::NotFound {
                debug!(
                    pid_file = %pid_file.display(),
                    error = %err,
                    "could not remove daemon pid file on shutdown"
                );
            }
        }
    }
}

impl Drop for ComputerDaemon {
    fn drop(&mut self) {
        // NOTE (V-C1 #5, documented limitation): dropping only kills the
        // direct `serve` child synchronously (`start_kill`). Any
        // grandchildren the driver itself spawns are not job-object
        // managed and can outlive this handle; no field test covers that
        // yet, so no containment is claimed. The boot sweep (§1.6) only
        // warns about the leftover pid file by design.
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.start_kill();
            }
        }
        if let Ok(mut guard) = self.stderr_task.lock() {
            if let Some(task) = guard.take() {
                task.abort();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Health probe (§7: allowed `call` only; `status` exit code never trusted)
// ---------------------------------------------------------------------------

/// Verdict of one daemon health probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverProbeOutcome {
    Healthy { contract: String },
    NotRunning,
    Incompatible { detail: String },
    Failed { detail: String },
}

/// Full probe report, including where the driver's version-check cache
/// actually lives (contract V-R1 md.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverProbeReport {
    pub outcome: DriverProbeOutcome,
    /// Path of the driver's `version_check.json` cache, if it exists either
    /// in the isolated home or in the global home.
    pub version_check_path: Option<PathBuf>,
    /// `true` when `version_check_path` is inside the isolated home.
    pub version_check_isolated: bool,
}

/// Classify one `call get_screen_size` probe result. Pure so the
/// `status`-exit-0 trap is testable: only the `call` verdict counts.
pub(crate) fn classify_probe_output(
    exit_code: Option<i32>,
    stdout: &str,
    stderr: &str,
) -> DriverProbeOutcome {
    // Cheap exit-0 closure (V-C1 #3): even on exit 0 the output is scanned —
    // an incompatible daemon can print its mismatch and still exit 0 (the
    // `status` trap in milder form), and empty stdout is never proof of
    // health. The healthy payload is ordinary screen-size text.
    let mut combined = String::new();
    combined.push_str(stderr);
    combined.push('\n');
    combined.push_str(stdout);
    let detail = combined.trim().to_string();
    let lowered = detail.to_ascii_lowercase();
    if lowered.contains("incompatible") || lowered.contains("does not match") {
        return DriverProbeOutcome::Incompatible { detail };
    }
    if exit_code == Some(0) {
        let contract = stdout.trim().to_string();
        return if contract.is_empty() {
            DriverProbeOutcome::Failed {
                detail: "health probe exited 0 with empty stdout".to_string(),
            }
        } else {
            DriverProbeOutcome::Healthy { contract }
        };
    }
    if lowered.contains("not running") {
        DriverProbeOutcome::NotRunning
    } else {
        DriverProbeOutcome::Failed { detail }
    }
}

/// The user's global driver home (`~/.cua-driver`), if determinable.
fn global_driver_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".cua-driver"))
}

/// Probe a daemon with the allowed `call get_screen_size` (3 s budget).
///
/// `isolated_home` is the bot's `CUA_DRIVER_RS_HOME`; it is used both as
/// the probe environment and to answer the version-check question: the
/// cache is reported from the isolated home when present there, otherwise
/// from the global home (with a WARN) — the driver writes the global file
/// regardless of `CUA_DRIVER_RS_HOME` (C1 probe measurement), and this
/// report must not claim isolation that does not exist.
pub async fn probe_daemon(
    driver_path: &Path,
    pipe: &str,
    isolated_home: Option<&Path>,
) -> DriverProbeReport {
    probe_daemon_with_timeout(driver_path, pipe, isolated_home, PROBE_CALL_TIMEOUT).await
}

/// [`probe_daemon`] with an explicit per-attempt timeout (readiness polling
/// uses a shorter budget so several attempts fit the 3 s readiness window).
async fn probe_daemon_with_timeout(
    driver_path: &Path,
    pipe: &str,
    isolated_home: Option<&Path>,
    timeout: Duration,
) -> DriverProbeReport {
    let mut cmd = Command::new(driver_path);
    cmd.args(["call", "--socket", pipe, "get_screen_size", "{}"])
        .stdin(Stdio::null())
        .env("DO_NOT_TRACK", "1");
    if let Some(home) = isolated_home {
        cmd.env("CUA_DRIVER_RS_HOME", home)
            .env("HOME", home)
            .env("USERPROFILE", home);
    }
    let outcome = match tokio::time::timeout(timeout, cmd.output()).await {
        Ok(Ok(output)) => classify_probe_output(
            output.status.code(),
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
        ),
        Ok(Err(err)) => DriverProbeOutcome::Failed {
            detail: format!("could not run health probe: {err}"),
        },
        Err(_elapsed) => DriverProbeOutcome::Failed {
            detail: format!("health probe timed out after {timeout:?}"),
        },
    };

    // With the O-11 env triple the cache lands under
    // `<isolated>/.cua-driver/version_check.json`; a bare
    // `<isolated>/version_check.json` is also accepted (direct writers).
    let isolated_candidate = isolated_home.and_then(|home| {
        [
            home.join(".cua-driver").join("version_check.json"),
            home.join("version_check.json"),
        ]
        .into_iter()
        .find(|path| path.is_file())
    });
    let (version_check_path, version_check_isolated) = match isolated_candidate {
        Some(path) => (Some(path), true),
        None => match global_driver_home()
            .map(|home| home.join("version_check.json"))
            .filter(|path| path.is_file())
        {
            Some(path) => {
                warn!(
                    path = %path.display(),
                    "driver version-check cache lives in the global home, \
                     not the isolated bot home (driver ignores \
                     CUA_DRIVER_RS_HOME for this file); kumod never triggers \
                     it (check_for_update is not exposed)"
                );
                (Some(path), false)
            }
            None => (None, false),
        },
    };

    DriverProbeReport {
        outcome,
        version_check_path,
        version_check_isolated,
    }
}

// ---------------------------------------------------------------------------
// Clone registration (§1.2/§1.7: shim only after daemon is ready; audit)
// ---------------------------------------------------------------------------

/// Outcome of [`ensure_computer_clone`]. Only the `Registered` /
/// `AlreadyRegistered` arms carry a server id the caller may allowlist;
/// `NotReady` guarantees no usable registration and no allowlist write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputerCloneOutcome {
    Registered { server_id: String },
    AlreadyRegistered { server_id: String },
    NotReady { detail: String },
}

impl ComputerCloneOutcome {
    /// The clone id the caller may allowlist, or `None` when not ready.
    pub fn server_id(&self) -> Option<&str> {
        match self {
            Self::Registered { server_id } | Self::AlreadyRegistered { server_id } => {
                Some(server_id.as_str())
            }
            Self::NotReady { .. } => None,
        }
    }
}

/// The shim config for one bot: `cua-driver mcp --socket <pipe>` — nothing
/// else. In particular `--direct` and `--text-only` are deliberately absent
/// (contract §1.2/O-1, §1.7/O-3), and the env carries only the isolated
/// driver home (the full O-11 env triple — V-C1 #8 belt-and-braces: the
/// shim never starts a daemon, but the triple keeps any shim-side cache
/// write inside the isolated home too) plus telemetry-off. The MCP `roots`
/// capability is likewise never granted (see `client::rpc::initialize_params`).
pub fn clone_config_for_bot(
    home: &Path,
    bot_id: &str,
    pipe: &str,
    driver_path: &Path,
) -> McpServerConfig {
    let mut env = BTreeMap::new();
    let driver_home = computer_driver_home(home, bot_id).display().to_string();
    env.insert("CUA_DRIVER_RS_HOME".to_string(), driver_home.clone());
    env.insert("HOME".to_string(), driver_home.clone());
    env.insert("USERPROFILE".to_string(), driver_home);
    env.insert("DO_NOT_TRACK".to_string(), "1".to_string());
    McpServerConfig {
        id: computer_server_id(bot_id),
        name: COMPUTER_SERVER_NAME.to_string(),
        command: driver_path.display().to_string(),
        args: vec!["mcp".to_string(), "--socket".to_string(), pipe.to_string()],
        env,
        enabled: true,
    }
}

/// Register the bot's computer clone now that its daemon is ready.
///
/// Registration-time audit (contract §1.7), fail-closed where the contract
/// demands it:
/// 1. handshake failure → clone removed, `NotReady` (never allowlisted);
/// 2. a missing **core** tool → clone removed, `NotReady`;
/// 3. a forbidden/code-exec tool merely *advertised* (the real driver
///    advertises `run_script` etc.) → loud WARN per tool, registration
///    proceeds, and every call is still default-denied by the allowlist
///    gate at dispatch and again in the manager. Refusing the whole clone
///    here would make the real pinned driver unregistrable.
pub async fn ensure_computer_clone(
    mcp: &McpManager,
    bot_id: &str,
    daemon: &ComputerDaemon,
) -> ComputerCloneOutcome {
    let config = clone_config_for_bot(daemon.home(), bot_id, daemon.pipe(), daemon.driver_path());
    ensure_computer_clone_with_config(mcp, bot_id, config).await
}

/// [`ensure_computer_clone`] body with an explicit config, split out so the
/// audit is testable with a fake MCP server.
pub(crate) async fn ensure_computer_clone_with_config(
    mcp: &McpManager,
    bot_id: &str,
    config: McpServerConfig,
) -> ComputerCloneOutcome {
    let server_id = computer_server_id(bot_id);
    // V-C1 ORTA #1 (contract §1.7): a tracked row is not proof of readiness.
    // A dead shim leaves an `Error` row behind, and re-ensuring must not
    // skip the handshake/core audit — only a genuinely `Connected` row
    // whose advertised surface still clears the core audit below may be
    // reported as already registered. Anything else is removed first so
    // the fresh registration (and its audit) runs from a clean slate.
    if let Some(existing) = mcp.get_server(&server_id).await {
        if existing.status == McpServerStatus::Connected {
            let advertised: Vec<&str> = existing
                .tools
                .iter()
                .map(|tool| tool.name.as_str())
                .collect();
            if CORE_COMPUTER_TOOLS
                .iter()
                .all(|core| advertised.contains(core))
            {
                return ComputerCloneOutcome::AlreadyRegistered { server_id };
            }
        }
        mcp.remove_server(&server_id).await;
    }

    let summary = mcp.add_or_update_server(config).await;
    if summary.status == McpServerStatus::Error {
        let detail = format!(
            "driver MCP handshake failed: {}",
            summary.error_message.as_deref().unwrap_or("unknown error")
        );
        warn!(bot_id = %bot_id, server_id = %server_id, detail = %detail,
              "computer clone not registered");
        mcp.remove_server(&server_id).await;
        return ComputerCloneOutcome::NotReady { detail };
    }

    let advertised: Vec<&str> = summary
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    let missing_core: Vec<&str> = CORE_COMPUTER_TOOLS
        .iter()
        .filter(|core| !advertised.contains(core))
        .copied()
        .collect();
    if !missing_core.is_empty() {
        let detail = format!(
            "driver tools missing core tools: {}",
            missing_core.join(", ")
        );
        warn!(bot_id = %bot_id, server_id = %server_id, detail = %detail,
              "computer clone not registered");
        mcp.remove_server(&server_id).await;
        return ComputerCloneOutcome::NotReady { detail };
    }

    for tool in &advertised {
        if computer_surface_forbidden_tool(tool).is_some()
            || tool.contains(MCP_NONASCII_SEGMENT_MARKER)
        {
            warn!(
                bot_id = %bot_id,
                server_id = %server_id,
                tool = %tool,
                "unexpected code-exec tool advertised by computer driver clone; \
                 the tool stays gated (default-deny) at call time"
            );
        }
    }

    ComputerCloneOutcome::Registered { server_id }
}

/// Remove the bot's computer clone (kills the MCP shim child). The daemon
/// itself is stopped by its owner (`ComputerDaemon::shutdown`); this never
/// touches the process by pipe name.
pub async fn stop_computer_clone(mcp: &McpManager, bot_id: &str) -> bool {
    mcp.remove_server(&computer_server_id(bot_id)).await
}

// ---------------------------------------------------------------------------
// Boot orphan sweep gate (contract §1.6 / O-6 — CLOSED in this slice)
// ---------------------------------------------------------------------------

/// O-6 boot-sweep gate. The `stop --socket` semantics against a daemon
/// kumod did not spawn are **not** probed in this slice, so the gate stays
/// closed and boot reconciliation only warns. Opening it requires the O-6
/// probe evidence first (contract O-6); `taskkill` is never used.
pub const O6_BOOT_SWEEP_GATE_OPEN: bool = false;

/// Count orphaned per-bot daemon pid files under `<home>/computer/*` and
/// WARN about each one. Never stops, starts, or signals anything: with the
/// O-6 gate closed this is the whole behaviour, and it is pinned by test
/// (`boot_orphan_sweep_is_gated_by_o6`).
pub fn sweep_orphan_computer_daemons(home: &Path) -> usize {
    let mut found = 0;
    let Ok(entries) = std::fs::read_dir(home.join("computer")) else {
        return 0;
    };
    for entry in entries.flatten() {
        let pid_file = entry.path().join("cua-driver-home").join("daemon.pid");
        if pid_file.is_file() {
            found += 1;
            if O6_BOOT_SWEEP_GATE_OPEN {
                // Unreachable until the O-6 probe evidences `stop --socket`
                // against a foreign daemon; kept as the single future seam.
                warn!(
                    pid_file = %pid_file.display(),
                    "orphan computer daemon may still be running (O-6 probe pending)"
                );
            } else {
                warn!(
                    pid_file = %pid_file.display(),
                    "orphan computer daemon may still be running (O-6 probe pending)"
                );
            }
        }
    }
    found
}

// ---------------------------------------------------------------------------
// Frame capture (§5/O-3: image blocks kept off the model path; PNG→JPEG
// re-encode happens here only, never in the generic client)
// ---------------------------------------------------------------------------

/// What `capture_frame` should photograph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameTarget {
    Desktop {
        max_dim: u32,
    },
    Window {
        pid: u32,
        window_id: i64,
        max_dim: u32,
    },
}

impl FrameTarget {
    /// Longest-edge bound for the re-encoded frame.
    pub fn max_dim(self) -> u32 {
        match self {
            Self::Desktop { max_dim } | Self::Window { max_dim, .. } => max_dim,
        }
    }
}

/// Result of one capture attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameOutcome {
    Frame {
        bytes: Vec<u8>,
        mime: String,
        width: u32,
        height: u32,
        fingerprint: u64,
        seq: u64,
    },
    /// The driver answered but produced no usable frame (no image block,
    /// tool error, or over the byte cap after re-encode).
    NoFrame { reason: String },
    /// The call itself failed (transport/process/gate).
    Failed { reason: String },
}

/// Re-encode one captured PNG/JPEG block to a bounded JPEG (quality 80).
/// Returns `(bytes, width, height)`; the caller applies the byte cap.
fn reencode_frame(bytes: &[u8], max_dim: u32) -> Result<(Vec<u8>, u32, u32), String> {
    let image = image::load_from_memory(bytes)
        .map_err(|err| format!("captured frame is not a decodable image: {err}"))?;
    let (width, height) = (image.width(), image.height());
    let image = if width.max(height) > max_dim {
        image.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let (out_width, out_height) = (image.width(), image.height());
    let mut encoded: Vec<u8> = Vec::new();
    {
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 80);
        image
            .write_with_encoder(encoder)
            .map_err(|err| format!("could not JPEG-encode captured frame: {err}"))?;
    }
    Ok((encoded, out_width, out_height))
}

/// Retry dimension for the over-cap re-encode (V-C1 #6):
/// `min(FRAME_RETRY_MAX_DIM, max_dim / 2)`, so a retry is always strictly
/// smaller than the first attempt (longest edge) but never above the cap.
fn frame_retry_max_dim(max_dim: u32) -> u32 {
    FRAME_RETRY_MAX_DIM.min(max_dim / 2)
}

/// Turn one kept image block into a [`FrameOutcome`]: decode, re-encode to
/// bounded JPEG, enforce the 256 KiB hard cap (one retry at
/// `min(FRAME_RETRY_MAX_DIM, max_dim/2)` — see [`frame_retry_max_dim`] —
/// then honest `NoFrame`).
///
/// This PNG→JPEG step runs **only** here (frame path); the generic MCP
/// client never re-encodes image blocks.
pub(crate) fn frame_from_image_block(
    block: &McpImageBlock,
    max_dim: u32,
    seq: u64,
) -> FrameOutcome {
    let raw = match STANDARD.decode(block.data_base64.as_bytes()) {
        Ok(bytes) => bytes,
        Err(err) => {
            return FrameOutcome::NoFrame {
                reason: format!("captured image block is not valid base64: {err}"),
            };
        }
    };
    let over_cap = |bytes: &[u8]| bytes.len() > FRAME_MAX_BYTES;
    match reencode_frame(&raw, max_dim) {
        Ok((bytes, width, height)) if !over_cap(&bytes) => FrameOutcome::Frame {
            fingerprint: frame_fingerprint(&bytes),
            bytes,
            mime: "image/jpeg".to_string(),
            width,
            height,
            seq,
        },
        Ok(_) => match reencode_frame(&raw, frame_retry_max_dim(max_dim)) {
            Ok((bytes, width, height)) if !over_cap(&bytes) => FrameOutcome::Frame {
                fingerprint: frame_fingerprint(&bytes),
                bytes,
                mime: "image/jpeg".to_string(),
                width,
                height,
                seq,
            },
            _ => FrameOutcome::NoFrame {
                reason: format!(
                    "frame too large after JPEG re-encode (>{} KiB cap)",
                    FRAME_MAX_BYTES / 1024
                ),
            },
        },
        Err(err) => FrameOutcome::NoFrame { reason: err },
    }
}

/// Capture one frame through the bot's registered clone.
///
/// `seq` is the caller's counter (the session owner increments it only on
/// a fresh capture); this function never invents sequence numbers. The
/// C1 probe (2026-12-13) measured `get_desktop_state` returning an image
/// block during an open session via the serve+shim path (480px capture,
/// overlay excluded), so the desktop path is a real attempt whose failure
/// modes surface as `NoFrame` — not a pre-refusal. `--direct` was probed
/// for overlay state only (enabled, position tracked); a background click
/// in direct mode was **not** measured, so serve+shim stays the topology.
pub async fn capture_frame(
    mcp: &McpManager,
    bot_id: &str,
    target: FrameTarget,
    seq: u64,
) -> FrameOutcome {
    let server_id = computer_server_id(bot_id);
    let (tool, args) = match target {
        FrameTarget::Desktop { max_dim } => (
            "get_desktop_state",
            json!({ "max_image_dimension": max_dim }),
        ),
        FrameTarget::Window { pid, window_id, .. } => (
            "get_window_state",
            json!({ "pid": pid, "window_id": window_id, "include_screenshot": true }),
        ),
    };
    let fqn = format_mcp_tool_name(&server_id, tool);
    let output = match mcp.call_tool_with_images(&fqn, args).await {
        Ok(output) => output,
        Err(err) => {
            return FrameOutcome::Failed {
                reason: err.to_string(),
            }
        }
    };
    if output.is_error {
        let reason = output.text.trim();
        return FrameOutcome::NoFrame {
            reason: if reason.is_empty() {
                format!("{tool} returned an error with no detail")
            } else {
                reason.chars().take(300).collect()
            },
        };
    }
    match output.images.first() {
        Some(block) => frame_from_image_block(block, target.max_dim(), seq),
        None => FrameOutcome::NoFrame {
            reason: format!("{tool} returned no image block"),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use kumo_proto::{format_mcp_tool_name as proto_format, COMPUTER_TOOL_ALLOWLIST};

    use super::*;

    const DRIVER_FIXTURE: &str = include_str!("../tests/fixtures/cua-driver-tools-0.73.7.txt");

    /// `Visit` sink collecting every recorded field as `name=value`
    /// (copied from the browser registration tests).
    struct CaptureVisitor(Vec<String>);

    impl tracing::field::Visit for CaptureVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push(format!("{}={value}", field.name()));
        }
    }

    /// Minimal subscriber capturing every event, for WARN-line assertions
    /// without a `tracing-subscriber` dependency or process-env mutation
    /// (same pattern as `browser_registration`).
    struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for CaptureSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = CaptureVisitor(Vec::new());
            event.record(&mut visitor);
            if let Ok(mut events) = self.0.lock() {
                events.extend(visitor.0);
            }
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    /// The forbidden complement of the allowlist (contract §1.7 table):
    /// 2 composite runners, 12 browser-channel tools, clipboard ×2, config
    /// ×2, update check, recording ×4, installers ×2, deprecated tree ×1.
    const DRIVER_DENYLIST: &[&str] = &[
        "run_script",
        "run_steps",
        "browser_click",
        "browser_dialog",
        "browser_download",
        "browser_motion_policy",
        "browser_navigate",
        "browser_pointer",
        "browser_prepare",
        "browser_select",
        "browser_set_input_files",
        "browser_type",
        "get_browser_state",
        "page",
        "clipboard_read",
        "clipboard_write",
        "set_config",
        "get_config",
        "check_for_update",
        "start_recording",
        "stop_recording",
        "get_recording_state",
        "replay_trajectory",
        "install_extension",
        "install_ffmpeg",
        "get_accessibility_tree",
    ];

    fn temp_home(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "kumo_c1_probe_{label}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    fn write_file(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"fake-driver").unwrap();
    }

    #[test]
    fn computer_server_id_matches_browser_rule() {
        let bot_id = "bot_00112233445566778899aabbccddeeff";
        let id = computer_server_id(bot_id);
        assert_eq!(id, "computer-ccddeeff");
        // `computer-` is 9 chars (one more than `browser-`), so 9 + 8 = 17.
        assert_eq!(id.len(), 17);
        assert!(!id.contains("__"));
        assert_eq!(id, computer_server_id(bot_id), "same bot, same id");
        assert_eq!(computer_server_id("__"), "computer-0");
    }

    #[test]
    fn computer_tool_names_fit_registry_limit() {
        let id = computer_server_id("bot_00112233445566778899aabbccddeeff");
        let longest = proto_format(&id, "set_agent_cursor_enabled");
        // mcp__ (5) + id (17) + __ (2) + tool (24) = 48 ≤ 64.
        assert_eq!(longest.len(), 48);
        assert!(longest.len() <= 64);
    }

    #[test]
    fn computer_clone_args_are_exact() {
        let home = temp_home("args");
        let driver = home.join("cua-driver.exe");
        let pipe = computer_pipe_name("bot_args");
        let config = clone_config_for_bot(&home, "bot_args", &pipe, &driver);
        assert_eq!(config.id, computer_server_id("bot_args"));
        assert_eq!(config.command, driver.display().to_string());
        assert_eq!(
            config.args,
            vec!["mcp".to_string(), "--socket".to_string(), pipe.clone()]
        );
        assert_eq!(
            config.env.len(),
            4,
            "env carries only the isolated home triple + telemetry-off"
        );
        assert_eq!(config.env["DO_NOT_TRACK"], "1");
        let driver_home = computer_driver_home(&home, "bot_args")
            .display()
            .to_string();
        assert_eq!(config.env["CUA_DRIVER_RS_HOME"], driver_home);
        assert_eq!(config.env["HOME"], driver_home);
        assert_eq!(config.env["USERPROFILE"], driver_home);
        assert!(
            !config.args.iter().any(|a| a == "--direct"
                || a == "--text-only"
                || a.starts_with("--permission-mode")),
            "no direct/text-only/bounded flags: {:?}",
            config.args
        );
        assert!(!config.env.contains_key("CUA_DRIVER_RS_INSTALL_DIR"));
    }

    #[test]
    fn driver_resolution_order_env_pinned_path() {
        let home = temp_home("resolve");
        let env_bin = home.join("envdir").join("cua-driver.exe");
        let pinned = pinned_driver_path(&home);
        let path_dir = home.join("pathdir");
        let path_bin = path_dir.join("cua-driver.exe");
        write_file(&env_bin);
        write_file(&pinned);
        write_file(&path_bin);
        let path_var = std::env::join_paths([&path_dir]).unwrap();
        // Windows PATH lookup needs PATHEXT to see `cua-driver.exe`.
        let path_ext = std::ffi::OsString::from(".EXE");

        // env wins over pinned and PATH.
        let got = resolve_driver_from(
            &home,
            Some(env_bin.to_string_lossy().as_ref()),
            Some(path_var.as_os_str()),
            Some(path_ext.as_os_str()),
        );
        assert_eq!(got.source, Some(DriverSource::Env));
        assert_eq!(got.path.as_deref(), Some(env_bin.as_path()));

        // Empty env counts as unset: pinned wins over PATH.
        let got = resolve_driver_from(
            &home,
            Some("  "),
            Some(path_var.as_os_str()),
            Some(path_ext.as_os_str()),
        );
        assert_eq!(got.source, Some(DriverSource::Pinned));
        assert_eq!(got.path.as_deref(), Some(pinned.as_path()));

        // No pinned file: PATH wins, identity unverified.
        std::fs::remove_file(&pinned).unwrap();
        let got = resolve_driver_from(
            &home,
            None,
            Some(path_var.as_os_str()),
            Some(path_ext.as_os_str()),
        );
        assert_eq!(got.source, Some(DriverSource::Path));
        // `find_on_path` appends the PATHEXT entry verbatim (`.EXE` on
        // Windows), so the resolved name carries that case; compare
        // case-insensitively when the platform is case-insensitive.
        assert_eq!(
            got.path
                .as_deref()
                .map(|p| p.to_string_lossy().to_ascii_lowercase()),
            Some(path_bin.to_string_lossy().to_ascii_lowercase())
        );
        assert!(!got.identity_verified);
        assert!(got.detail.as_deref().unwrap_or("").contains("not verified"));

        // Nothing anywhere: MissingBinary, checked list narrates the search.
        std::fs::remove_file(&path_bin).unwrap();
        let empty_path = std::env::join_paths([home.join("nowhere")]).unwrap();
        let got = resolve_driver_from(&home, None, Some(empty_path.as_os_str()), None);
        assert_eq!(got.path, None);
        assert_eq!(got.source, None);
        assert_eq!(
            got.reason,
            Some(ComputerDriverUnavailableReason::MissingBinary)
        );
        assert!(!got.checked.is_empty());

        // A stale env override fails closed instead of falling through.
        let stale = home.join("missing").join("cua-driver.exe");
        let got = resolve_driver_from(
            &home,
            Some(stale.to_string_lossy().as_ref()),
            Some(path_var.as_os_str()),
            None,
        );
        assert_eq!(got.path, None);
        assert_eq!(
            got.reason,
            Some(ComputerDriverUnavailableReason::MissingBinary)
        );

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn driver_version_floor_fails_closed() {
        assert_eq!(parse_driver_version("cua-driver 0.73.7"), Some((0, 73, 7)));
        assert!(!driver_version_accepted((0, 73, 6)));
        assert!(driver_version_accepted((0, 73, 7)));
        assert!(driver_version_accepted((0, 73, 9)));
        assert!(!driver_version_accepted((0, 74, 0)));
        assert!(!driver_version_accepted((1, 0, 0)));
        assert_eq!(parse_driver_version("no version here"), None);
    }

    #[tokio::test]
    async fn daemon_spawn_failure_is_honest() {
        let home = temp_home("spawnfail");
        let missing = home.join("no-such-driver.exe");
        let err = ComputerDaemon::spawn(&missing, &home, "bot_spawnfail")
            .await
            .expect_err("a nonexistent binary must fail spawn honestly");
        assert!(err.contains("failed to start"), "{err}");
        assert!(
            !computer_driver_home(&home, "bot_spawnfail")
                .join("daemon.pid")
                .exists(),
            "no process may leak from a failed spawn"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn daemon_ready_probe_times_out() {
        let err = wait_until_ready(|| async { false }, || true, Duration::from_millis(300))
            .await
            .expect_err("a probe that never answers must time out");
        assert!(err.contains("did not become ready"), "{err}");

        let err = wait_until_ready(|| async { true }, || false, Duration::from_secs(1))
            .await
            .expect_err("a dead child must fail before readiness");
        assert!(err.contains("exited before becoming ready"), "{err}");
    }

    #[test]
    fn computer_allowlist_partitions_the_driver_surface() {
        let fixture: BTreeSet<&str> = DRIVER_FIXTURE
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(fixture.len(), 63, "the 0.73.7 fixture has 63 tool names");

        let allow: BTreeSet<&str> = COMPUTER_TOOL_ALLOWLIST.iter().copied().collect();
        let deny: BTreeSet<&str> = DRIVER_DENYLIST.iter().copied().collect();
        assert_eq!(allow.len(), 37);
        assert_eq!(deny.len(), 26);
        assert!(
            allow.is_disjoint(&deny),
            "allowlist ∩ denylist must be empty"
        );
        let union: BTreeSet<&str> = allow.union(&deny).copied().collect();
        assert_eq!(
            union, fixture,
            "allowlist ∪ denylist partitions the surface"
        );
    }

    #[tokio::test]
    async fn probe_reports_version_check_path() {
        let home = computer_driver_home(&temp_home("vc"), "bot_vc");
        std::fs::create_dir_all(&home).unwrap();
        let vc = home.join("version_check.json");
        std::fs::write(&vc, "{}").unwrap();

        let report = probe_daemon(
            Path::new("kumo-c1-no-such-driver.exe"),
            r"\\.\pipe\kumo-computer-test",
            Some(&home),
        )
        .await;
        assert!(matches!(report.outcome, DriverProbeOutcome::Failed { .. }));
        assert_eq!(report.version_check_path.as_deref(), Some(vc.as_path()));
        assert!(report.version_check_isolated);
    }

    #[test]
    fn probe_daemon_prefers_call_over_status() {
        // Contract §7: `status` may exit 0 on an incompatible daemon; the
        // `call` probe is the only health verdict. Classification sees the
        // call result only.
        let incompatible = classify_probe_output(
            Some(1),
            "",
            "incompatible daemon: contract version 0.5.0 does not match SDK 0.9.0",
        );
        assert!(
            matches!(incompatible, DriverProbeOutcome::Incompatible { .. }),
            "call exit 1 with a contract mismatch is Incompatible, got {incompatible:?}"
        );
        let healthy = classify_probe_output(Some(0), "{\"width\":1920}", "");
        assert!(matches!(healthy, DriverProbeOutcome::Healthy { .. }));

        // V-C1 #3 exit-0 closure: exit 0 is never unconditional health — an
        // incompatible mismatch in the output still refuses, and empty
        // stdout proves nothing.
        let exit0_incompatible = classify_probe_output(
            Some(0),
            "incompatible daemon: contract version 0.5.0 does not match SDK 0.9.0",
            "",
        );
        assert!(
            matches!(exit0_incompatible, DriverProbeOutcome::Incompatible { .. }),
            "exit 0 with a mismatch payload is Incompatible, got {exit0_incompatible:?}"
        );
        let exit0_empty = classify_probe_output(Some(0), "  \n", "");
        assert!(
            matches!(exit0_empty, DriverProbeOutcome::Failed { .. }),
            "exit 0 with empty stdout is not Healthy, got {exit0_empty:?}"
        );

        let not_running = classify_probe_output(Some(1), "", "Cua Driver daemon is not running");
        assert_eq!(not_running, DriverProbeOutcome::NotRunning);
    }

    #[test]
    fn frame_retry_dimension_shrinks_relative_to_max_dim() {
        // V-C1 #6: retry is min(640, max_dim/2), never a fixed upscale.
        assert_eq!(frame_retry_max_dim(480), 240);
        assert_eq!(frame_retry_max_dim(960), 480);
        assert_eq!(frame_retry_max_dim(1280), 640);
        assert_eq!(frame_retry_max_dim(1920), 640);
        assert!(frame_retry_max_dim(480) < 480, "retry is strictly smaller");
    }

    #[test]
    fn frame_over_limit_is_refused() {
        // Deterministic noise compresses badly as JPEG, so the 256 KiB cap
        // keeps refusing even after the retry. The fixture must stay
        // over-cap at the retry dimension too: measured at quality 80 on
        // this fixture's own xorshift noise, the first attempt at 960px
        // is ~823 KiB and the retry at 480px is ~111 KiB — under the
        // 256 KiB cap, so the 960-call path correctly *passes* via the
        // retry (the retry is doing its job). The refusal has to be
        // forced where both attempts stay over: at max_dim 1920 the
        // retry is 640px at ~305 KiB, still over, so the honest outcome
        // is NoFrame. (Source size matters only via downscale smoothing:
        // 2400² -> 640 smooths to under the cap; 1200² does not.)
        let size = 1200u32;
        let mut pixels = vec![0u8; (size * size * 3) as usize];
        let mut state: u32 = 0x1234_5678;
        for byte in &mut pixels {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = (state >> 24) as u8;
        }
        let img = image::RgbImage::from_raw(size, size, pixels).expect("noise image");
        let mut png: Vec<u8> = Vec::new();
        {
            let encoder = image::codecs::png::PngEncoder::new(&mut png);
            use image::ImageEncoder as _;
            encoder
                .write_image(img.as_raw(), size, size, image::ExtendedColorType::Rgb8)
                .expect("png encode");
        }
        let block = McpImageBlock {
            mime: "image/png".to_string(),
            data_base64: STANDARD.encode(&png),
        };
        let outcome = frame_from_image_block(&block, 1920, 7);
        assert!(
            matches!(outcome, FrameOutcome::NoFrame { .. }),
            "an over-limit frame must be refused, got {outcome:?}"
        );

        // A small frame passes and is re-encoded to JPEG with a fingerprint.
        let small = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 40]));
        let mut small_png: Vec<u8> = Vec::new();
        {
            let encoder = image::codecs::png::PngEncoder::new(&mut small_png);
            use image::ImageEncoder as _;
            encoder
                .write_image(small.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
                .expect("png encode");
        }
        let block = McpImageBlock {
            mime: "image/png".to_string(),
            data_base64: STANDARD.encode(&small_png),
        };
        match frame_from_image_block(&block, 960, 3) {
            FrameOutcome::Frame {
                bytes,
                mime,
                width,
                height,
                fingerprint,
                seq,
            } => {
                assert_eq!(mime, "image/jpeg");
                assert_eq!((width, height), (8, 8));
                assert_eq!(seq, 3);
                assert_eq!(fingerprint, frame_fingerprint(&bytes));
                assert!(bytes.starts_with(&[0xFF, 0xD8]), "JPEG magic");
            }
            other => panic!("small frame must pass, got {other:?}"),
        }
    }

    #[test]
    fn boot_orphan_sweep_is_gated_by_o6() {
        const {
            assert!(!O6_BOOT_SWEEP_GATE_OPEN, "the O-6 gate starts closed");
        }
        let home = temp_home("orphan");
        let pid_file = computer_driver_home(&home, "bot_orphan").join("daemon.pid");
        std::fs::create_dir_all(pid_file.parent().unwrap()).unwrap();
        std::fs::write(&pid_file, "4242").unwrap();

        let found = sweep_orphan_computer_daemons(&home);
        assert_eq!(found, 1);
        assert!(
            pid_file.exists(),
            "with the gate closed the sweep stops nothing and removes nothing"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    const FAKE_TOOLS_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
function reply(id, result) {
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
}
rl.on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  if (msg.method === "initialize") {
    reply(msg.id, { protocolVersion: "2024-11-05", capabilities: { tools: {} },
      serverInfo: { name: "fake-driver", version: "0" } });
  } else if (msg.method === "tools/list") {
    const names = (process.env.KUMO_MOCK_TOOLS || "").split(",").filter(Boolean);
    reply(msg.id, { tools: names.map((name) => ({
      name, description: name, inputSchema: { type: "object", properties: {} } })) });
  } else if (msg.method === "tools/call") {
    reply(msg.id, { content: [{ type: "text", text: "called:" + msg.params.name }],
      isError: false });
  }
});
if (process.env.KUMO_MOCK_DIE_AFTER_LIST === "1") {
  setTimeout(() => process.exit(0), 50);
}
"#;

    fn fake_driver_config(bot_id: &str, tools_csv: &str) -> McpServerConfig {
        fake_driver_config_with(bot_id, tools_csv, false)
    }

    /// Like [`fake_driver_config`], but the fake shim exits shortly after
    /// `tools/list` — the "dead shim leaves an `Error` row" state.
    fn fake_dying_driver_config(bot_id: &str, tools_csv: &str) -> McpServerConfig {
        fake_driver_config_with(bot_id, tools_csv, true)
    }

    fn fake_driver_config_with(
        bot_id: &str,
        tools_csv: &str,
        die_after_list: bool,
    ) -> McpServerConfig {
        let mut env = BTreeMap::new();
        env.insert("KUMO_MOCK_TOOLS".to_string(), tools_csv.to_string());
        if die_after_list {
            env.insert("KUMO_MOCK_DIE_AFTER_LIST".to_string(), "1".to_string());
        }
        McpServerConfig {
            id: computer_server_id(bot_id),
            name: COMPUTER_SERVER_NAME.to_string(),
            command: "node".to_string(),
            args: vec!["-e".to_string(), FAKE_TOOLS_JS.to_string()],
            env,
            enabled: true,
        }
    }

    #[tokio::test]
    async fn registration_refuses_a_clone_that_needs_core_tools_missing() {
        let mcp = McpManager::with_timeout(Duration::from_secs(5));
        let bot_id = "bot_core_missing";
        let config = fake_driver_config(bot_id, "echo");
        let outcome = ensure_computer_clone_with_config(&mcp, bot_id, config).await;
        let ComputerCloneOutcome::NotReady { detail } = &outcome else {
            panic!("missing core tools must refuse registration, got {outcome:?}");
        };
        assert!(detail.contains("get_window_state"), "{detail}");
        assert!(detail.contains("click"), "{detail}");
        assert!(
            mcp.get_server(&computer_server_id(bot_id)).await.is_none(),
            "a refused clone is not left registered"
        );
        mcp.shutdown_all().await;
    }

    #[tokio::test]
    async fn registration_warns_but_registers_when_driver_advertises_gated_tools() {
        // The real pinned driver advertises run_script & friends. Contract
        // §1.7 audit item 3: WARN loudly, register, and keep every call
        // default-denied — refusing the clone would make the real driver
        // unregistrable. The manager gate is what stops the call.
        let mcp = McpManager::with_timeout(Duration::from_secs(5));
        let bot_id = "bot_gated_tools";
        let config = fake_driver_config(
            bot_id,
            "get_window_state,get_desktop_state,list_windows,click,type_text,run_script",
        );
        // V-C1 ORTA #2: capture the WARN lines — deleting the audit WARN
        // must turn this test red (browser `CaptureSubscriber` pattern).
        let events = Arc::new(Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(CaptureSubscriber(events.clone()));
        let outcome = ensure_computer_clone_with_config(&mcp, bot_id, config).await;
        drop(guard);
        let captured = events.lock().unwrap().clone();
        assert!(
            captured
                .iter()
                .any(|event| event.contains("tool=run_script")),
            "the WARN must name the gated tool: {captured:?}"
        );

        assert_eq!(
            outcome,
            ComputerCloneOutcome::Registered {
                server_id: computer_server_id(bot_id)
            }
        );
        let fqn = format_mcp_tool_name(&computer_server_id(bot_id), "run_script");
        let refused = mcp
            .call_tool(&fqn, serde_json::json!({}))
            .await
            .expect_err("advertised-but-gated tool must still be refused at call time");
        assert!(refused.to_string().contains("not exposed"), "{refused}");
        mcp.shutdown_all().await;
    }

    #[tokio::test]
    async fn second_ensure_after_shim_death_does_not_skip_the_audit() {
        // V-C1 ORTA #1: a dead shim leaves an `Error` row behind. The
        // second ensure must not return `AlreadyRegistered` without
        // re-running handshake/core audit — it removes the stale row and
        // re-registers (audited), or refuses honestly. It must never come
        // back as a Ready-equivalent `server_id`.
        let mcp = McpManager::with_timeout(Duration::from_secs(5));
        let bot_id = "bot_dead_shim";
        let core = "get_window_state,get_desktop_state,list_windows,click,type_text";

        let first =
            ensure_computer_clone_with_config(&mcp, bot_id, fake_driver_config(bot_id, core)).await;
        assert_eq!(
            first,
            ComputerCloneOutcome::Registered {
                server_id: computer_server_id(bot_id)
            }
        );

        // Second ensure while healthy: the fast path is allowed — but only
        // because the row is `Connected` and its surface re-clears the
        // core audit (the condition is asserted on the registry state).
        let healthy_row = mcp
            .get_server(&computer_server_id(bot_id))
            .await
            .expect("clone tracked");
        assert_eq!(healthy_row.status, McpServerStatus::Connected);
        let second =
            ensure_computer_clone_with_config(&mcp, bot_id, fake_driver_config(bot_id, core)).await;
        assert_eq!(
            second,
            ComputerCloneOutcome::AlreadyRegistered {
                server_id: computer_server_id(bot_id)
            }
        );

        // Death arm: replace the row with a shim that dies right after
        // `tools/list`. The manager's liveness sweep (inside
        // `get_server`) now reports the row as `Error` with tools cleared
        // — exactly the state a crashed real shim leaves behind. The next
        // ensure must not return `AlreadyRegistered`; it removes the
        // stale row and re-audits, and with a now-bad config it honestly
        // refuses (`NotReady`) instead of laundering the dead row into
        // Ready for C2 to allowlist.
        mcp.remove_server(&computer_server_id(bot_id)).await;
        mcp.add_or_update_server(fake_dying_driver_config(bot_id, core))
            .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let dead_row = mcp
            .get_server(&computer_server_id(bot_id))
            .await
            .expect("dead clone row is still tracked");
        assert_eq!(dead_row.status, McpServerStatus::Error);
        assert!(dead_row.tools.is_empty(), "tools cleared on shim death");

        let third =
            ensure_computer_clone_with_config(&mcp, bot_id, fake_driver_config(bot_id, "echo"))
                .await;
        assert!(
            matches!(third, ComputerCloneOutcome::NotReady { .. }),
            "a dead shim row must be re-audited, not AlreadyRegistered: {third:?}"
        );
        assert!(
            mcp.get_server(&computer_server_id(bot_id)).await.is_none(),
            "the refused re-audit leaves nothing registered"
        );
        mcp.shutdown_all().await;
    }

    #[tokio::test]
    async fn second_ensure_reaudits_a_connected_row_that_lost_core_tools() {
        // ORTA #1, second arm: even a `Connected` row is only
        // AlreadyRegistered when its surface still clears the core
        // audit. A connected-but-core-less row is removed and honestly
        // refused by the fresh audit instead of short-circuiting.
        let mcp = McpManager::with_timeout(Duration::from_secs(5));
        let bot_id = "bot_connected_thin";
        let core = "get_window_state,get_desktop_state,list_windows,click,type_text";

        let first =
            ensure_computer_clone_with_config(&mcp, bot_id, fake_driver_config(bot_id, core)).await;
        assert!(matches!(first, ComputerCloneOutcome::Registered { .. }));

        // Re-register the same id through the manager directly with a
        // thin surface: row is Connected but no longer carries core tools.
        mcp.add_or_update_server(fake_driver_config(bot_id, "echo"))
            .await;
        let thin_row = mcp
            .get_server(&computer_server_id(bot_id))
            .await
            .expect("clone tracked");
        assert_eq!(thin_row.status, McpServerStatus::Connected);

        let second =
            ensure_computer_clone_with_config(&mcp, bot_id, fake_driver_config(bot_id, "echo"))
                .await;
        assert!(
            matches!(second, ComputerCloneOutcome::NotReady { .. }),
            "a core-less connected row must be re-audited, not AlreadyRegistered: {second:?}"
        );
        assert!(
            mcp.get_server(&computer_server_id(bot_id)).await.is_none(),
            "the refused re-audit leaves nothing registered"
        );
        mcp.shutdown_all().await;
    }

    /// Field test (ignored in CI): the real pinned driver's `tools/list`
    /// must equal the 63-name fixture.
    ///
    /// Run with:
    /// `KUMO_COMPUTER_DRIVER_BIN=<abs path to cua-driver 0.73.7> cargo test -p kumo-mcp --lib driver_surface_matches_fixture -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "field test: needs a real cua-driver 0.73.7 binary (KUMO_COMPUTER_DRIVER_BIN)"]
    async fn driver_surface_matches_fixture() {
        let (mcp, daemon, _home) = field_daemon().await;
        let bot_id = daemon.bot_id.clone();
        let outcome = ensure_computer_clone(&mcp, &bot_id, &daemon).await;
        assert!(
            outcome.server_id().is_some(),
            "clone registers: {outcome:?}"
        );
        let summary = mcp
            .get_server(&computer_server_id(&bot_id))
            .await
            .expect("clone tracked");
        let advertised: BTreeSet<String> =
            summary.tools.iter().map(|tool| tool.name.clone()).collect();
        let fixture: BTreeSet<String> = DRIVER_FIXTURE
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        assert_eq!(
            advertised, fixture,
            "real 0.73.7 surface differs from fixture"
        );
        mcp.shutdown_all().await;
        daemon.shutdown().await;
    }

    /// Field test (ignored in CI): full cycle against the real driver —
    /// daemon start, clone register, `get_screen_size`, desktop frame,
    /// clean shutdown.
    ///
    /// Run with:
    /// `KUMO_COMPUTER_DRIVER_BIN=<abs path to cua-driver 0.73.7> cargo test -p kumo-mcp --lib real_driver_full_cycle -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "field test: needs a real cua-driver 0.73.7 binary (KUMO_COMPUTER_DRIVER_BIN)"]
    async fn real_driver_full_cycle() {
        let (mcp, daemon, home) = field_daemon().await;
        let bot_id = daemon.bot_id.clone();
        let outcome = ensure_computer_clone(&mcp, &bot_id, &daemon).await;
        assert!(
            outcome.server_id().is_some(),
            "clone registers: {outcome:?}"
        );

        let size_fqn = format_mcp_tool_name(&computer_server_id(&bot_id), "get_screen_size");
        let size_text = mcp
            .call_tool(&size_fqn, serde_json::json!({}))
            .await
            .expect("get_screen_size through the shim");
        assert!(
            size_text.contains("1920") || size_text.contains("width"),
            "{size_text}"
        );

        let frame = capture_frame(&mcp, &bot_id, FrameTarget::Desktop { max_dim: 480 }, 1).await;
        assert!(
            matches!(frame, FrameOutcome::Frame { .. }),
            "isolated daemon must yield a desktop frame, got {frame:?}"
        );

        assert!(stop_computer_clone(&mcp, &bot_id).await);
        mcp.shutdown_all().await;
        daemon.shutdown().await;
        let _ = std::fs::remove_dir_all(&home);
    }

    async fn field_daemon() -> (McpManager, ComputerDaemon, PathBuf) {
        let bin = std::env::var(COMPUTER_DRIVER_BIN_ENV)
            .expect("KUMO_COMPUTER_DRIVER_BIN=<abs path to cua-driver 0.73.7>");
        let home = temp_home("field");
        let daemon = ComputerDaemon::spawn(Path::new(&bin), &home, "bot_fieldcycle")
            .await
            .expect("isolated daemon starts");
        (
            McpManager::with_timeout(Duration::from_secs(30)),
            daemon,
            home,
        )
    }
}
