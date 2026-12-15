//! Per-bot cua-driver sidecar registration (computer-use Faz C, slice C1).
//!
//! Topology — **direct, single process** (switched from serve+shim after
//! PROBE-2, `%TEMP%\opencode\probe2\`): there is no `cua-driver serve`
//! daemon and no named pipe. The one and only child is the stdio MCP shim
//! itself, spawned by the `McpManager` as `cua-driver mcp --direct` and
//! owned RAII-style by `McpServerScope` (the existing manager pattern):
//! removing the server (or dropping the scope) kills the shim, and stdin
//! EOF shuts it down cleanly (PROBE-2 measured exit 0 on EOF). That keeps
//! ADR-0002 intact: external processes are reached exclusively through
//! stdio MCP. There is no pid file and no orphan-daemon concept left —
//! see [`sweep_orphan_computer_daemons`]. The shim is registered **only**
//! from an explicit ensure action (`ensure_computer_clone`, or the
//! resolve-then-register convenience [`ensure_computer_registered`]):
//! an explicit `start`, a mode-switch warm-up, or a turn bootstrap —
//! never at boot, and no tool call ever lazily spawns a shim.
//!
//! Readiness is measured through the shim with an allowed
//! `get_screen_size` tool call — never `status`, whose exit 0 hides an
//! incompatible driver (contract §7). The standalone health probe
//! ([`probe_direct_shim`]) spawns a short-lived ephemeral direct shim and
//! makes the same call over JSON-RPC; registration itself re-verifies the
//! call through the live registered shim before reporting `Registered`.
//!
//! Boundary note (PROBE-2 evidence limit): the direct-vs-serve equality
//! was measured on the UIA click surface only (background clicks,
//! minimize/closed refusals, with foreground and cursor unchanged).
//! Canvas/foreground delivery targets were **not** measured in direct
//! mode, so no direct-mode claim is made for them here.
//!
//! Isolation honesty (contract §1.3/§1.5 + O-11 rehearsal + PROBE-2 m3):
//! the per-bot `CUA_DRIVER_RS_HOME` scopes config/cache, but for
//! `version_check.json` it is **ineffective** — PROBE-2 (m3) isolated the
//! decisive variable: the cache home is `HOME` (falling back to
//! `USERPROFILE` when `HOME` is unset); with only `CUA_DRIVER_RS_HOME`
//! set, the write went to the **global** home, while `HOME`-only and
//! `USERPROFILE`-only both landed in the isolated home. The cache TTL is
//! 60 minutes (the driver's help text claiming 20 h is wrong — measured).
//! All three variables are still set together on the shim child
//! (harmless; belt and braces for any other driver path that does read
//! `CUA_DRIVER_RS_HOME`), and [`probe_direct_shim`] still reports where
//! the cache actually is instead of assuming. Kumod never triggers the
//! write itself: `check_for_update` is outside the model allowlist.
//!
//! Install-time rule (O-11, decision recorded): the stock `install.ps1`
//! alone is **not safe to run** — it is not process-neutral and
//! unconditionally stops every `cua-driver` process on the machine
//! (in direct mode: every live bot shim). Only the *guarded* flow is
//! safe: check for running driver processes first and defer/report
//! instead of installing while another bot's shim lives. No vendored
//! installer patch: a forked installer drifts from upstream SHA
//! verification, which is the very evidence the pin rests on. The
//! version pin is always explicit (`CUA_DRIVER_RS_VERSION=0.73.7`): the
//! tag installer bakes 0.73.6, and acceptance is verified with
//! `cua-driver --version` in [`resolve_driver`]. Removal must verify
//! shim exit and retry around the freshly-downloaded-exe lock (O-11);
//! `stop_computer_clone` removes the registration, whose scope drop
//! kills and reaps the shim child so the deleter can check exit first.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use kumo_proto::{
    computer_surface_forbidden_tool, frame_fingerprint, McpServerConfig, McpServerStatus,
    MCP_NONASCII_SEGMENT_MARKER,
};
use serde_json::json;
use tokio::process::Command;
use tracing::{debug, warn};

use super::browser_registration::browser_id_suffix;
use super::McpManager;
use crate::client::McpImageBlock;

/// Prefix every per-bot computer clone id carries (the deliberate sibling
/// of `browser_registration::BROWSER_SERVER_ID_PREFIX`).
pub const COMPUTER_SERVER_ID_PREFIX: &str = "computer-";

/// Environment override naming the cua-driver binary (absolute path, or a
/// relative path resolved against the shim's working directory).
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

/// Single (standalone) direct-shim health-probe budget (`get_screen_size`
/// through an ephemeral `mcp --direct` shim, contract §7: 3 s). The whole
/// ephemeral exchange — spawn, `initialize`, `tools/call`, EOF shutdown —
/// must fit inside it.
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

/// Per-bot driver home: `<home>/computer/<bot_id>/cua-driver-home`
/// (the runtime `CUA_DRIVER_RS_HOME`: config/cache — direct mode has no
/// pid file).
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

/// Standard user-profile install: `<profile>/.cua-driver/packages/current/cua-driver.exe`
/// (`current` is a junction to the active release, e.g. `0.73.7-…`). This
/// is **not** a pinned `<data_home>/tools` location: it is checked after
/// the pinned candidates and before PATH, with `identity_verified=false`.
pub fn profile_driver_path(profile_home: &Path) -> PathBuf {
    profile_home
        .join(".cua-driver")
        .join("packages")
        .join("current")
        .join("cua-driver.exe")
}

/// Standard per-user Programs install:
/// `<LOCALAPPDATA>/Programs/Cua/cua-driver/bin/cua-driver.exe`. Also an
/// unverified (non-pinned) candidate, after
/// [`profile_driver_path`] and before PATH.
pub fn localappdata_driver_path(local_appdata: &Path) -> PathBuf {
    local_appdata
        .join("Programs")
        .join("Cua")
        .join("cua-driver")
        .join("bin")
        .join("cua-driver.exe")
}

/// User-profile root: `HOME` first, `USERPROFILE` as fallback (the driver
/// home's own resolution order; an empty value counts as unset). Pure over
/// the env values so tests never mutate the process environment. This is
/// the *user profile* root, never the kumod data home.
pub(crate) fn profile_home_from_env(
    home: Option<&OsStr>,
    userprofile: Option<&OsStr>,
) -> Option<PathBuf> {
    home.filter(|v| !v.is_empty())
        .or_else(|| userprofile.filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

/// `LOCALAPPDATA` root, falling back to `<profile>/AppData/Local` when the
/// variable is unset/empty. Pure (see [`profile_home_from_env`]).
pub(crate) fn local_appdata_from_env(
    local_appdata: Option<&OsStr>,
    profile_home: Option<&Path>,
) -> Option<PathBuf> {
    local_appdata
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| profile_home.map(|profile| profile.join("AppData").join("Local")))
}

/// Live user-profile roots: (`HOME`→`USERPROFILE`, `LOCALAPPDATA` with the
/// `<profile>/AppData/Local` fallback).
fn live_profile_roots() -> (Option<PathBuf>, Option<PathBuf>) {
    let profile = profile_home_from_env(
        std::env::var_os("HOME").as_deref(),
        std::env::var_os("USERPROFILE").as_deref(),
    );
    let local = local_appdata_from_env(
        std::env::var_os("LOCALAPPDATA").as_deref(),
        profile.as_deref(),
    );
    (profile, local)
}

// ---------------------------------------------------------------------------
// Driver resolution (§1.4 + standard installs: env → pinned → user-profile
// standard install → PATH → none, fail-closed; the version probe in
// `apply_version_probe` applies to every selected candidate alike)
// ---------------------------------------------------------------------------

/// Where the resolved driver binary came from.
///
/// mcp-local mirror of the proto `ComputerDriverSource` (slice C2): the
/// variants are deliberately identical (`Env`, `Pinned`, `Path`) so the
/// single conversion point in `kumo-server` can match exhaustively —
/// adding a proto variant then fails compilation there instead of drifting.
/// A user-profile standard install therefore travels as `Path` (the same
/// unverified honesty class as a PATH hit: `identity_verified=false`),
/// with the `detail` line naming the exact profile path and stating it
/// is not a pinned install.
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
/// version probe. `identity_verified` is `false` for a PATH-resolved or
/// user-profile-standard-install binary (no runtime signature check is
/// performed — contract §1.4/O-7); the honest fact travels in `detail`
/// for the DTO.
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
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn resolve_driver_from(
    home: &Path,
    env_override: Option<&str>,
    path_var: Option<&OsStr>,
    path_ext: Option<&OsStr>,
) -> DriverResolution {
    // No user-profile roots injected: existing callers/tests stay hermetic
    // and never accidentally resolve the operator machine's real install.
    resolve_driver_from_with_profile(home, env_override, path_var, path_ext, None, None)
}

/// [`resolve_driver_from`] with explicit user-profile roots injected (pure,
/// so order/fallback tests never touch the process environment). Order:
/// env → pinned `<home>/tools` → user-profile standard installs
/// ([`profile_driver_path`], then [`localappdata_driver_path`]) → PATH.
/// Profile hits are **not** pinned: `source` is `Path` (the proto has no
/// profile variant), `identity_verified` is `false`, and the detail names
/// the exact path. The version probe ([`resolve_driver`]) applies to a
/// profile hit exactly as to any other candidate — fail-closed, no
/// fall-through to PATH on an out-of-range version.
pub(crate) fn resolve_driver_from_with_profile(
    home: &Path,
    env_override: Option<&str>,
    path_var: Option<&OsStr>,
    path_ext: Option<&OsStr>,
    profile_home: Option<&Path>,
    local_appdata: Option<&Path>,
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

    // User-profile standard installs (stock installer locations), after
    // pinned and before PATH. Not pinned: same honesty class as PATH —
    // source `Path`, identity unverified, detail names the exact path.
    let mut profile_candidates: Vec<PathBuf> = Vec::new();
    if let Some(profile) = profile_home {
        profile_candidates.push(profile_driver_path(profile));
    }
    if let Some(local) = local_appdata {
        profile_candidates.push(localappdata_driver_path(local));
    }
    if profile_candidates.is_empty() {
        checked.push("user-profile install (HOME/USERPROFILE unset)".to_string());
    }
    for candidate in profile_candidates {
        checked.push(format!("user-profile {}", candidate.display()));
        if candidate.is_file() {
            return DriverResolution {
                path: Some(candidate.clone()),
                source: Some(DriverSource::Path),
                version: None,
                reason: None,
                detail: Some(format!(
                    "driver resolved from user-profile standard install {}; \
                     identity not verified (no runtime signature check); \
                     not a pinned install",
                    candidate.display()
                )),
                identity_verified: false,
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
    // SEC-FIX-B: the version probe is an MCP child spawn like any other —
    // clear the daemon env and re-admit only the allowlist (no overlay:
    // `--version` needs no config env, and no operator secret may leak).
    let mut child = std::process::Command::new(path)
        .arg("--version")
        .env_clear()
        .envs(sanitized_child_env(&BTreeMap::new()))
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
/// user-profile standard installs (`HOME`→`USERPROFILE` profile, then
/// `LOCALAPPDATA`) → PATH → `MissingBinary`. The selected binary's
/// `--version` is probed once; out-of-range refuses (fail-closed, for
/// profile candidates exactly as for pinned/PATH).
pub fn resolve_driver(home: &Path) -> DriverResolution {
    let env_override = std::env::var(COMPUTER_DRIVER_BIN_ENV).ok();
    let path_var = std::env::var_os("PATH");
    let path_ext = std::env::var_os("PATHEXT");
    let (profile_home, local_appdata) = live_profile_roots();
    let selected = resolve_driver_from_with_profile(
        home,
        env_override.as_deref(),
        path_var.as_deref(),
        path_ext.as_deref(),
        profile_home.as_deref(),
        local_appdata.as_deref(),
    );
    apply_version_probe(selected)
}

// ---------------------------------------------------------------------------
// Direct shim (§1.2 as switched: single `mcp --direct` process, no daemon)
// ---------------------------------------------------------------------------
//
// There is deliberately no daemon handle type any more: the only
// cua-driver process is the MCP shim the `McpManager` spawns from the
// clone config ([`clone_config_for_bot`]) and owns via `McpServerScope`.
// Readiness is the `get_screen_size` probe through that shim —
// [`probe_direct_shim`] for a standalone check (ephemeral shim) and the
// post-registration call inside [`ensure_computer_clone_with_config`]
// for the live path. No `serve`, no `--socket`, no pid file.

/// The arguments of the one direct shim: exactly `["mcp", "--direct"]`.
/// `--socket` is absent (no daemon endpoint exists in direct mode) and
/// `--permission-mode`/`--text-only` are deliberately not passed
/// (Wave 2 standard tier; text-only would break frame capture).
pub const DIRECT_SHIM_ARGS: [&str; 2] = ["mcp", "--direct"];

/// Environment variables an MCP child may inherit from the daemon process
/// (SEC-FIX-B, AUDIT-SEC madde 1). Every MCP/probe/proxy child spawn clears
/// the inherited environment (`env_clear`) and re-admits only these keys
/// from the parent, plus the caller-supplied overlay verbatim (see
/// [`build_sanitized_child_env`]). Everything else in the daemon
/// environment — operator API keys, `*_SECRET`/`*_TOKEN` values, the
/// master key — never reaches a child; a server that legitimately needs
/// an extra variable gets it through its config `env` (the sanctioned
/// per-server channel), exactly like the ACP/Codex spawn allowlist.
///
/// Deliberately **excluded**: `HOME`/`USERPROFILE` (the computer driver's
/// isolated home must win over the operator's real home — for driver
/// children the triple arrives via the overlay, applied after the clear,
/// never by inheritance), `APPDATA`/`LOCALAPPDATA`/`USERNAME`/`USER`
/// (profile/identity paths a server can be handed explicitly via config
/// when it truly needs them), and every `KUMO_*` daemon knob. Matching is
/// case-insensitive (Windows env names are).
pub(crate) const MCP_CHILD_ENV_ALLOWLIST: &[&str] = &[
    // Executable lookup inside the child (helpers, `.cmd` shims).
    "PATH",
    // Windows bare-name extension resolution (`.EXE`/`.CMD`/…) by the child.
    "PATHEXT",
    // Windows system root + its drive half and legacy alias: the loader,
    // CRT and cmd plumbing read these even for absolute-path binaries.
    "SystemRoot",
    "SystemDrive",
    "WINDIR",
    // cmd.exe location, required to run `.bat`/`.cmd` shims.
    "ComSpec",
    // `"Windows_NT"` marker scripts and runtimes branch on.
    "OS",
    // Default scratch directories.
    "TEMP",
    "TMP",
    // Unix scratch directory (the `TEMP`/`TMP` equivalent on Linux CI).
    "TMPDIR",
    // Innocuous sizing/architecture hints runtimes branch on (no secret
    // value); mirrors the ACP child allowlist's treatment of both.
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];

/// Whether a daemon environment variable may pass through to an MCP child
/// (see [`MCP_CHILD_ENV_ALLOWLIST`]). Compared case-insensitively.
pub(crate) fn is_mcp_child_env_allowlisted(key: &str) -> bool {
    MCP_CHILD_ENV_ALLOWLIST
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(key))
}

/// Build a sanitized child environment: allowlisted parent variables
/// first, then `overlay` verbatim. Overlay keys are never filtered — the
/// config `env` is the operator-sanctioned per-server channel (it may
/// legitimately carry that one server's own credential) — and always win
/// on collisions, including case-variant collisions (`path` in the parent
/// vs `PATH` in the overlay collapse to the overlay entry; Windows env
/// names are case-insensitive). Pure over the parent pairs so tests never
/// mutate the shared process environment.
pub(crate) fn build_sanitized_child_env<I>(
    parent_vars: I,
    overlay: &BTreeMap<String, String>,
) -> BTreeMap<String, String>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut env = BTreeMap::new();
    for (key, value) in parent_vars {
        if is_mcp_child_env_allowlisted(&key) {
            env.insert(key, value);
        }
    }
    for (key, value) in overlay {
        env.retain(|existing, _| !existing.eq_ignore_ascii_case(key));
        env.insert(key.clone(), value.clone());
    }
    env
}

/// [`build_sanitized_child_env`] over this process's real environment.
/// Non-Unicode values are lossy — Windows environment values are UTF-16
/// in practice, and every allowlisted key carries a short OS token or a
/// path (the ACP spawn layer's documented tradeoff). Callers must apply
/// the result **after** `env_clear()` so nothing unfiltered survives.
pub(crate) fn sanitized_child_env(overlay: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    build_sanitized_child_env(
        std::env::vars_os().map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        }),
        overlay,
    )
}

/// Apply the isolated-home env triple to one shim child command. The
/// triple goes **only** to the shim child now (there is no daemon child):
/// `HOME` is the decisive variable for the driver's `version_check.json`
/// home (PROBE-2 m3: `HOME`, falling back to `USERPROFILE`), while
/// `CUA_DRIVER_RS_HOME` is ineffective for that file — all three are set
/// anyway (harmless; other driver paths may read it).
fn apply_driver_home_env(cmd: &mut Command, driver_home: &Path) {
    cmd.env("CUA_DRIVER_RS_HOME", driver_home)
        .env("HOME", driver_home)
        .env("USERPROFILE", driver_home)
        .env("DO_NOT_TRACK", "1");
}

// ---------------------------------------------------------------------------
// Health probe (§7: allowed `get_screen_size` call only; `status` exit
// code never trusted)
// ---------------------------------------------------------------------------

/// Verdict of one direct-shim health probe.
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
    // HOME first, USERPROFILE as fallback — the driver's own resolution
    // order (PROBE-2 m3; see the probe docs above).
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(".cua-driver"))
}

/// Probe the driver through a short-lived ephemeral direct shim with the
/// allowed `get_screen_size` tool call (3 s budget for the whole exchange).
///
/// There is no daemon to probe any more: the probe spawns
/// `cua-driver mcp --direct`, speaks JSON-RPC over stdio (`initialize`,
/// `notifications/initialized`, `tools/call get_screen_size`), then closes
/// stdin — PROBE-2 measured a clean exit 0 on EOF — and kills the child as
/// the backstop. `status` is never consulted (contract §7).
///
/// `isolated_home` is the bot's driver home; it is used both as the probe
/// environment (the env triple, via [`apply_driver_home_env`]) and to
/// answer the version-check question: the cache is reported from the
/// isolated home when present there, otherwise from the global home (with
/// a WARN) — the driver resolves that home from `HOME` (fallback
/// `USERPROFILE`), ignoring `CUA_DRIVER_RS_HOME` (PROBE-2 m3), and this
/// report must not claim isolation that does not exist.
pub async fn probe_direct_shim(
    driver_path: &Path,
    isolated_home: Option<&Path>,
) -> DriverProbeReport {
    probe_direct_shim_with_timeout(driver_path, isolated_home, PROBE_CALL_TIMEOUT).await
}

/// Where the driver's `version_check.json` cache actually is, relative to
/// the isolated home (contract V-R1 md.3).
fn version_check_report(isolated_home: Option<&Path>) -> (Option<PathBuf>, bool) {
    // With the env triple the cache lands under
    // `<isolated>/.cua-driver/version_check.json` (`HOME` is decisive);
    // a bare `<isolated>/version_check.json` is also accepted.
    let isolated_candidate = isolated_home.and_then(|home| {
        [
            home.join(".cua-driver").join("version_check.json"),
            home.join("version_check.json"),
        ]
        .into_iter()
        .find(|path| path.is_file())
    });
    match isolated_candidate {
        Some(path) => (Some(path), true),
        None => match global_driver_home()
            .map(|home| home.join("version_check.json"))
            .filter(|path| path.is_file())
        {
            Some(path) => {
                warn!(
                    path = %path.display(),
                    "driver version-check cache lives in the global home, \
                     not the isolated bot home (the driver resolves this \
                     file's home from HOME/USERPROFILE and ignores \
                     CUA_DRIVER_RS_HOME for it); kumod never triggers it \
                     (check_for_update is not exposed)"
                );
                (Some(path), false)
            }
            None => (None, false),
        },
    }
}

/// One line of JSON-RPC to the ephemeral shim's stdin.
async fn write_probe_line(
    stdin: &mut tokio::process::ChildStdin,
    value: &serde_json::Value,
) -> Result<(), String> {
    let mut line = serde_json::to_vec(value).map_err(|err| err.to_string())?;
    line.push(b'\n');
    stdin
        .write_all(&line)
        .await
        .map_err(|err| format!("writing to direct shim stdin failed: {err}"))?;
    stdin
        .flush()
        .await
        .map_err(|err| format!("flushing direct shim stdin failed: {err}"))
}

/// Read JSON-RPC lines until the response for `id` arrives (notifications
/// and foreign ids are skipped; a bounded line count stops a
/// misbehaving shim flooding the probe).
async fn read_probe_response(
    stdout: &mut BufReader<tokio::process::ChildStdout>,
    id: u64,
) -> Result<serde_json::Value, String> {
    for _ in 0..16 {
        let mut line = String::new();
        let read = stdout
            .read_line(&mut line)
            .await
            .map_err(|err| format!("reading direct shim stdout failed: {err}"))?;
        if read == 0 {
            return Err("direct shim closed stdout before answering".to_string());
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        if value.get("id").and_then(|v| v.as_u64()) == Some(id) {
            return Ok(value);
        }
    }
    Err(format!("direct shim never answered request {id}"))
}

/// Extract the text of a `tools/call` result (`content[].text` joined).
fn probe_result_text(response: &serde_json::Value) -> String {
    let Some(result) = response.get("result") else {
        return String::new();
    };
    let mut parts: Vec<&str> = Vec::new();
    if let Some(content) = result.get("content").and_then(|c| c.as_array()) {
        for item in content {
            if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                parts.push(text);
            }
        }
    }
    parts.join("\n")
}

/// [`probe_direct_shim`] with an explicit whole-exchange timeout.
async fn probe_direct_shim_with_timeout(
    driver_path: &Path,
    isolated_home: Option<&Path>,
    timeout: Duration,
) -> DriverProbeReport {
    if let Some(home) = isolated_home {
        let _ = std::fs::create_dir_all(home);
    }
    let exchange = async {
        let mut cmd = Command::new(driver_path);
        // SEC-FIX-B: cleared, allowlisted environment (no overlay here);
        // the isolated-home triple below is applied *after* the clear via
        // `apply_driver_home_env`, so it survives as explicit `.env()`
        // entries while no daemon variable is inherited.
        cmd.args(DIRECT_SHIM_ARGS)
            .env_clear()
            .envs(sanitized_child_env(&BTreeMap::new()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(home) = isolated_home {
            apply_driver_home_env(&mut cmd, home);
        } else {
            cmd.env("DO_NOT_TRACK", "1");
        }
        let mut child = cmd.spawn().map_err(|err| {
            format!(
                "could not start direct shim '{}': {err}",
                driver_path.display()
            )
        })?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| "direct shim has no stdin".to_string())?;
        let mut stdout = BufReader::new(
            child
                .stdout
                .take()
                .ok_or_else(|| "direct shim has no stdout".to_string())?,
        );

        // Same deliberately-empty capabilities as the real client: never
        // grant `roots` (see `client::rpc::initialize_params`).
        write_probe_line(
            &mut stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "kumobot", "version": env!("CARGO_PKG_VERSION") },
                },
            }),
        )
        .await?;
        let init = read_probe_response(&mut stdout, 1).await?;
        if init.get("error").is_some() {
            return Err(format!("direct shim rejected initialize: {init}"));
        }
        write_probe_line(
            &mut stdin,
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .await?;
        write_probe_line(
            &mut stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "get_screen_size", "arguments": {} },
            }),
        )
        .await?;
        let call = read_probe_response(&mut stdout, 2).await?;

        // EOF shutdown (measured exit 0) first: give the shim a short
        // grace window to exit on stdin EOF, then kill as the backstop
        // (an immediate kill would race the graceful EOF exit).
        drop(stdin);
        if tokio::time::timeout(Duration::from_millis(200), child.wait())
            .await
            .is_err()
        {
            let _ = child.start_kill();
        }

        if let Some(error) = call.get("error") {
            return Ok(classify_probe_output(
                Some(1),
                &format!("get_screen_size failed: {error}"),
                "",
            ));
        }
        let is_error = call
            .get("result")
            .and_then(|result| result.get("isError"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let text = probe_result_text(&call);
        // Reuse the pure classifier: a tool-level error reads as a failed
        // call, a clean answer as exit-0 output. The incompatibility and
        // empty-output closures apply identically.
        Ok(classify_probe_output(
            Some(if is_error { 1 } else { 0 }),
            &text,
            "",
        ))
    };

    let outcome = match tokio::time::timeout(timeout, exchange).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(detail)) => DriverProbeOutcome::Failed { detail },
        Err(_elapsed) => DriverProbeOutcome::Failed {
            detail: format!("direct shim health probe timed out after {timeout:?}"),
        },
    };
    let (version_check_path, version_check_isolated) = version_check_report(isolated_home);

    DriverProbeReport {
        outcome,
        version_check_path,
        version_check_isolated,
    }
}

// ---------------------------------------------------------------------------
// Clone registration (§1.2/§1.7: direct shim registration + audit)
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

/// The shim config for one bot: `cua-driver mcp --direct` — nothing else
/// ([`DIRECT_SHIM_ARGS`]). There is no `--socket` (direct mode has no
/// daemon endpoint; PROBE-2 measured the direct shim owning its runtime
/// in-process), and `--permission-mode`/`--text-only` are deliberately
/// absent (Wave 2 standard tier; text-only would break frame capture).
/// The env carries the isolated driver home as the full triple
/// (`HOME` + `USERPROFILE` + `CUA_DRIVER_RS_HOME`): `HOME` is decisive
/// for the driver's `version_check.json` home and `CUA_DRIVER_RS_HOME`
/// is ineffective for that file (PROBE-2 m3), but all three are set
/// (harmless) and go only to this shim child. Plus telemetry-off. The
/// MCP `roots` capability is likewise never granted (see
/// `client::rpc::initialize_params`).
pub fn clone_config_for_bot(home: &Path, bot_id: &str, driver_path: &Path) -> McpServerConfig {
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
        args: DIRECT_SHIM_ARGS.iter().map(|arg| arg.to_string()).collect(),
        env,
        enabled: true,
    }
}

/// Register the bot's computer clone: spawn the direct shim
/// (`cua-driver mcp --direct`, owned by the manager's `McpServerScope`)
/// and run the registration audit.
///
/// Registration-time audit (contract §1.7), fail-closed where the contract
/// demands it:
/// 1. handshake failure → clone removed, `NotReady` (never allowlisted);
/// 2. a missing **core** tool → clone removed, `NotReady`;
/// 3. a forbidden/code-exec tool merely *advertised* (the real driver
///    advertises `run_script` etc.) → loud WARN per tool, registration
///    proceeds, and every call is still default-denied by the allowlist
///    gate at dispatch and again in the manager. Refusing the whole clone
///    here would make the real pinned driver unregistrable;
/// 4. the readiness measure — an allowed `get_screen_size` call through
///    the live shim — fails or answers empty → clone removed, `NotReady`.
pub async fn ensure_computer_clone(
    mcp: &McpManager,
    bot_id: &str,
    home: &Path,
    driver_path: &Path,
) -> ComputerCloneOutcome {
    let driver_home = computer_driver_home(home, bot_id);
    if let Err(err) = std::fs::create_dir_all(&driver_home) {
        return ComputerCloneOutcome::NotReady {
            detail: format!(
                "could not create driver home {}: {err}",
                driver_home.display()
            ),
        };
    }
    let config = clone_config_for_bot(home, bot_id, driver_path);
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

    // Readiness (contract §7): the allowed `get_screen_size` call through
    // the live direct shim. A handshake plus a tools/list is not proof the
    // runtime answers; an empty answer is not proof either. Any failure
    // removes the clone again — `Registered` must mean the shim answered.
    //
    // The call goes through the **internal** (non-model) door: `get_screen_size`
    // is withheld from the model surface
    // (`kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS`), so the model gate would
    // refuse it — but the probe is KumoBot's own diagnostic, and a driver that
    // answers it is healthy whether or not the model may call it.
    match mcp
        .call_computer_internal_tool(&server_id, "get_screen_size", json!({}))
        .await
    {
        Ok(output) if !output.is_error && !output.text.trim().is_empty() => {}
        Ok(output) if output.is_error => {
            let detail = format!(
                "direct shim readiness probe get_screen_size failed: {}",
                output.text.trim()
            );
            warn!(bot_id = %bot_id, server_id = %server_id, detail = %detail,
                  "computer clone not registered");
            mcp.remove_server(&server_id).await;
            return ComputerCloneOutcome::NotReady { detail };
        }
        Ok(_) => {
            let detail = "direct shim readiness probe get_screen_size returned empty".to_string();
            warn!(bot_id = %bot_id, server_id = %server_id, detail = %detail,
                  "computer clone not registered");
            mcp.remove_server(&server_id).await;
            return ComputerCloneOutcome::NotReady { detail };
        }
        Err(err) => {
            let detail = format!("direct shim readiness probe failed: {err}");
            warn!(bot_id = %bot_id, server_id = %server_id, detail = %detail,
                  "computer clone not registered");
            mcp.remove_server(&server_id).await;
            return ComputerCloneOutcome::NotReady { detail };
        }
    }

    ComputerCloneOutcome::Registered { server_id }
}

/// Resolve the driver under `home`, then ensure the bot's clone is
/// registered; returns the clone server id. This is the lowest callable
/// ensure point in the crate graph: `kumo-external` (and `kumod`) depend
/// on `kumo-mcp`, so an ACP/turn-bootstrap slice can call it directly
/// without depending on `kumo-server`.
///
/// Scope limit (deliberate): registration only. The bot-profile allowlist
/// write (`computer.mcp_servers`) needs the `BotManager`, which lives in
/// the `kumo-server` layer above this crate — the server-side
/// `ensure_computer_registered` composes this registration with
/// [`resolve_driver`]'s verdict and that allowlist write. Callers at
/// this level must allowlist the returned id themselves (or go through
/// the server layer).
///
/// Idempotent: a healthy `Connected` clone whose surface still clears
/// the core audit comes back as the same id
/// ([`ComputerCloneOutcome::AlreadyRegistered`]) without a respawn.
/// Fail-closed: an unavailable driver (missing/out-of-range version) or
/// a refused registration audits as `Err` and registers/allowlist
/// nothing — the error string is the resolver/registration detail.
pub async fn ensure_computer_registered(
    mcp: &McpManager,
    bot_id: &str,
    home: &Path,
) -> Result<String, String> {
    let resolution = resolve_driver(home);
    if let Some(reason) = resolution.reason {
        let detail = resolution
            .detail
            .unwrap_or_else(|| format!("driver unavailable: {}", reason.slug()));
        // Diagnosable from the kumod log alone: bot + machine-readable
        // reason + the full probe detail (checked locations / version).
        // (Clone-registration failures below already warn with bot_id +
        // detail inside `ensure_computer_clone_with_config`.)
        warn!(
            bot_id = %bot_id,
            reason = %reason.slug(),
            detail = %detail,
            "computer driver unavailable; registration skipped"
        );
        return Err(detail);
    }
    let Some(driver_path) = resolution.path else {
        return Err(resolution
            .detail
            .unwrap_or_else(|| "driver unavailable: missing_binary".to_string()));
    };
    match ensure_computer_clone(mcp, bot_id, home, &driver_path).await {
        ComputerCloneOutcome::Registered { server_id }
        | ComputerCloneOutcome::AlreadyRegistered { server_id } => Ok(server_id),
        ComputerCloneOutcome::NotReady { detail } => Err(detail),
    }
}

/// Remove the bot's computer clone. In direct mode this *is* the whole
/// teardown: removing the registration drops the `McpServerScope`, which
/// kills the one `mcp --direct` child (stdin EOF would also exit it
/// cleanly). There is no separate daemon process to stop.
pub async fn stop_computer_clone(mcp: &McpManager, bot_id: &str) -> bool {
    mcp.remove_server(&computer_server_id(bot_id)).await
}

// ---------------------------------------------------------------------------
// Boot orphan sweep (contract §1.6 — no-op in direct mode)
// ---------------------------------------------------------------------------
//
// The signature is preserved for the existing boot caller, but the body is
// a deliberate no-op: in direct mode there is no daemon process, hence no
// orphan can exist and no pid file is ever written. (The O-6 gate constant
// that used to guard the old pid-file scan was unused outside this file
// and is removed with it.)

/// Boot sweep over per-bot computer daemons — a no-op in direct mode:
/// direct mode: no daemon to sweep, so no orphan can exist and the count
/// is always 0. Kept with its original signature for the boot caller;
/// never stops, starts, signals, creates, or removes anything.
pub fn sweep_orphan_computer_daemons(home: &Path) -> usize {
    debug!(
        home = %home.display(),
        "direct mode: no daemon to sweep"
    );
    0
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

/// Capture one frame through the bot's registered (direct) clone.
///
/// `seq` is the caller's counter (the session owner increments it only on
/// a fresh capture); this function never invents sequence numbers. The
/// desktop path is a real attempt whose failure modes surface as
/// `NoFrame` — not a pre-refusal: the C1 probe measured
/// `get_desktop_state` returning an image block during an open session,
/// and PROBE-2 measured the same image-bearing state replies through
/// `mcp --direct`. Boundary: that direct evidence covers the UIA click
/// surface; canvas/foreground delivery targets were not measured in
/// direct mode (see the module-level boundary note).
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
        FrameTarget::Window {
            pid,
            window_id,
            max_dim,
        } => (
            "get_window_state",
            json!({
                "pid": pid,
                "window_id": window_id,
                "include_screenshot": true,
                "include_accessibility_tree": false,
                "max_image_dimension": max_dim,
            }),
        ),
    };
    let output = match mcp.call_computer_frame_raw(&server_id, tool, args).await {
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
    use crate::manager::format_mcp_tool_name;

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
    /// 2 composite runners, 12 browser-channel tools, config ×2, update
    /// check, recording ×4, installers ×2, deprecated tree ×1.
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
    fn computer_clone_args_are_exact_direct_shim() {
        let home = temp_home("args");
        let driver = home.join("cua-driver.exe");
        let config = clone_config_for_bot(&home, "bot_args", &driver);
        assert_eq!(config.id, computer_server_id("bot_args"));
        assert_eq!(config.command, driver.display().to_string());
        // The direct topology, exactly: `mcp --direct` and nothing else.
        assert_eq!(config.args, vec!["mcp".to_string(), "--direct".to_string()]);
        assert_eq!(
            config.args,
            DIRECT_SHIM_ARGS
                .iter()
                .map(|a| a.to_string())
                .collect::<Vec<_>>()
        );
        assert!(
            !config.args.iter().any(|a| a == "--socket"
                || a == "--text-only"
                || a.starts_with("--permission-mode")),
            "no socket/text-only/bounded flags: {:?}",
            config.args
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
        assert!(!config.env.contains_key("CUA_DRIVER_RS_INSTALL_DIR"));
    }

    #[test]
    fn driver_resolution_order_env_pinned_path() {
        let home = temp_home("resolve");
        // PATH probing is platform-shaped: Windows resolves the bare name via
        // PATHEXT (`.EXE`), a case-sensitive filesystem needs the real file
        // name. Keep the fixture honest on both.
        let driver_file = if cfg!(windows) {
            "cua-driver.exe"
        } else {
            "cua-driver"
        };
        let env_bin = home.join("envdir").join("cua-driver.exe");
        let pinned = pinned_driver_path(&home);
        let path_dir = home.join("pathdir");
        let path_bin = path_dir.join(driver_file);
        write_file(&env_bin);
        write_file(&pinned);
        write_file(&path_bin);
        let path_var = std::env::join_paths([&path_dir]).unwrap();
        // Windows PATH lookup needs PATHEXT to see `cua-driver.exe`.
        let path_ext_os = std::ffi::OsString::from(".EXE");
        let path_ext = if cfg!(windows) {
            Some(path_ext_os.as_os_str())
        } else {
            None
        };

        // env wins over pinned and PATH.
        let got = resolve_driver_from(
            &home,
            Some(env_bin.to_string_lossy().as_ref()),
            Some(path_var.as_os_str()),
            path_ext,
        );
        assert_eq!(got.source, Some(DriverSource::Env));
        assert_eq!(got.path.as_deref(), Some(env_bin.as_path()));

        // Empty env counts as unset: pinned wins over PATH.
        let got = resolve_driver_from(&home, Some("  "), Some(path_var.as_os_str()), path_ext);
        assert_eq!(got.source, Some(DriverSource::Pinned));
        assert_eq!(got.path.as_deref(), Some(pinned.as_path()));

        // No pinned file: PATH wins, identity unverified.
        std::fs::remove_file(&pinned).unwrap();
        let got = resolve_driver_from(&home, None, Some(path_var.as_os_str()), path_ext);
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
    fn driver_resolution_profile_after_pinned_before_path() {
        let home = temp_home("resolve_profile");
        let pinned = pinned_driver_path(&home);
        let profile_home = home.join("profile");
        let profile_bin = profile_driver_path(&profile_home);
        let local_appdata = home.join("localappdata");
        let local_bin = localappdata_driver_path(&local_appdata);
        let path_dir = home.join("pathdir");
        let path_bin = path_dir.join("cua-driver.exe");
        write_file(&profile_bin);
        write_file(&local_bin);
        write_file(&path_bin);
        let path_var = std::env::join_paths([&path_dir]).unwrap();
        let path_ext = std::ffi::OsString::from(".EXE");
        let resolve = |home: &Path| {
            resolve_driver_from_with_profile(
                home,
                None,
                Some(path_var.as_os_str()),
                Some(path_ext.as_os_str()),
                Some(&profile_home),
                Some(&local_appdata),
            )
        };

        // Profile standard install beats PATH, loses to nothing else here:
        // unverified (Path honesty class), detail names the exact path,
        // and `checked` narrates pinned → profile → PATH order.
        let got = resolve(&home);
        assert_eq!(got.source, Some(DriverSource::Path));
        assert_eq!(got.path.as_deref(), Some(profile_bin.as_path()));
        assert!(!got.identity_verified, "profile install must be unverified");
        let detail = got.detail.as_deref().unwrap_or("");
        assert!(detail.contains("user-profile"), "detail: {detail}");
        assert!(detail.contains("not verified"), "detail: {detail}");
        assert!(detail.contains("not a pinned install"), "detail: {detail}");
        let pos = |needle: &str| {
            got.checked
                .iter()
                .position(|entry| entry.contains(needle))
                .unwrap_or_else(|| panic!("checked lacks {needle:?}: {:?}", got.checked))
        };
        // `checked` stops at the hit (PATH is never reached — that is the
        // precedence proof: a PATH binary exists yet the profile path won).
        assert!(
            pos("cua-driver-0.73.7") < pos(".cua-driver"),
            "checked order pinned < profile: {:?}",
            got.checked
        );

        // LOCALAPPDATA Programs install is the second profile candidate.
        std::fs::remove_file(&profile_bin).unwrap();
        let got = resolve(&home);
        assert_eq!(got.path.as_deref(), Some(local_bin.as_path()));
        assert!(!got.identity_verified);

        // Pinned still wins over both profile candidates.
        write_file(&profile_bin);
        write_file(&pinned);
        let got = resolve(&home);
        assert_eq!(got.source, Some(DriverSource::Pinned));
        assert_eq!(got.path.as_deref(), Some(pinned.as_path()));
        assert!(got.identity_verified);

        // No profile roots injected: hermetic (no real-machine profile),
        // and the checked list says so honestly.
        let got = resolve_driver_from(
            &home,
            None,
            Some(path_var.as_os_str()),
            Some(path_ext.as_os_str()),
        );
        assert_eq!(got.path.as_deref(), Some(pinned.as_path()));
        std::fs::remove_file(&pinned).unwrap();
        let got = resolve_driver_from(&home, None, None, None);
        assert_eq!(got.path, None);
        assert!(got
            .checked
            .iter()
            .any(|entry| entry.contains("HOME/USERPROFILE unset")));

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn profile_roots_home_then_userprofile_fallback() {
        let home_dir = std::env::temp_dir().join("kumo_profile_home");
        let user_dir = std::env::temp_dir().join("kumo_profile_user");
        let home_os = home_dir.as_os_str();
        let user_os = user_dir.as_os_str();
        let empty = std::ffi::OsStr::new("");

        // HOME wins; empty HOME falls back to USERPROFILE (the driver
        // home's own order); both unset/empty → no profile root.
        assert_eq!(
            profile_home_from_env(Some(home_os), Some(user_os)),
            Some(home_dir.clone())
        );
        assert_eq!(
            profile_home_from_env(Some(empty), Some(user_os)),
            Some(user_dir.clone())
        );
        assert_eq!(
            profile_home_from_env(None, Some(user_os)),
            Some(user_dir.clone())
        );
        assert_eq!(profile_home_from_env(Some(empty), Some(empty)), None);
        assert_eq!(profile_home_from_env(None, None), None);

        // LOCALAPPDATA set wins; unset falls back under the profile.
        let local_dir = std::env::temp_dir().join("kumo_localappdata");
        assert_eq!(
            local_appdata_from_env(Some(local_dir.as_os_str()), Some(&user_dir)),
            Some(local_dir.clone())
        );
        assert_eq!(
            local_appdata_from_env(None, Some(&user_dir)),
            Some(user_dir.join("AppData").join("Local"))
        );
        assert_eq!(
            local_appdata_from_env(Some(empty), Some(&user_dir)),
            Some(user_dir.join("AppData").join("Local"))
        );
        assert_eq!(local_appdata_from_env(None, None), None);
    }

    #[test]
    fn sanitized_child_env_blocks_operator_secrets_keeps_allowlist_and_config() {
        // SEC-FIX-B: the daemon environment must not leak into a child.
        // Parent pairs are injected (pure builder) — no process-env
        // mutation, so this cannot race parallel tests.
        let parent: Vec<(String, String)> = [
            ("SENTINEL_SECRET", "do-not-leak"),
            ("SOME_API_KEY", "sk-operator"),
            ("KUMO_MASTER_KEY", "master"),
            ("HOME", r"C:\Users\operator"),
            ("APPDATA", r"C:\Users\operator\AppData\Roaming"),
            ("path", "parent-path"), // lowercase on purpose: matching is case-insensitive
            ("SystemRoot", r"C:\Windows"),
            ("TEMP", r"C:\Temp"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let overlay: BTreeMap<String, String> = [
            // Config env is the sanctioned per-server channel: the isolated
            // HOME triple (and even a server-scoped credential) passes
            // verbatim and wins over the parent's values.
            ("HOME", r"C:\home\computer\bot\cua-driver-home"),
            ("USERPROFILE", r"C:\home\computer\bot\cua-driver-home"),
            (
                "CUA_DRIVER_RS_HOME",
                r"C:\home\computer\bot\cua-driver-home",
            ),
            ("SERVER_API_KEY", "server-only"),
            ("PATH", "config-path"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        let built = build_sanitized_child_env(parent, &overlay);

        // Operator secrets and non-allowlisted daemon vars are gone.
        for leaked in [
            "SENTINEL_SECRET",
            "SOME_API_KEY",
            "KUMO_MASTER_KEY",
            "APPDATA",
        ] {
            assert!(
                !built.contains_key(leaked),
                "daemon variable {leaked} must not reach the child"
            );
        }
        assert!(
            !built.values().any(|v| v == "do-not-leak"),
            "the sentinel value must not survive anywhere: {built:?}"
        );
        // Allowlisted parent vars pass through.
        assert_eq!(built["SystemRoot"], r"C:\Windows");
        assert_eq!(built["TEMP"], r"C:\Temp");
        // Config overlay wins — including over the case-variant parent
        // `path`, with exactly one PATH-ish key left.
        assert_eq!(built["PATH"], "config-path");
        assert_eq!(
            built
                .keys()
                .filter(|k| k.eq_ignore_ascii_case("PATH"))
                .count(),
            1,
            "overlay must collapse the case-variant parent PATH: {built:?}"
        );
        // The blocked parent HOME is replaced by the overlay's isolated
        // home (the driver triple arrives via config, not inheritance).
        assert_eq!(built["HOME"], r"C:\home\computer\bot\cua-driver-home");
        assert_eq!(
            built["CUA_DRIVER_RS_HOME"],
            r"C:\home\computer\bot\cua-driver-home"
        );
        // A credential that is *explicitly* in this server's config env is
        // the sanctioned channel and passes (unlike the daemon's own).
        assert_eq!(built["SERVER_API_KEY"], "server-only");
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
    async fn direct_probe_failure_is_honest() {
        // A nonexistent binary must fail the ephemeral direct-shim probe
        // honestly — and direct mode writes no pid file and leaks no
        // daemon process to clean up after.
        let home = temp_home("spawnfail");
        let missing = home.join("no-such-driver.exe");
        let driver_home = computer_driver_home(&home, "bot_spawnfail");
        let report = probe_direct_shim(&missing, Some(&driver_home)).await;
        let DriverProbeOutcome::Failed { detail } = &report.outcome else {
            panic!(
                "a nonexistent binary must fail the probe, got {:?}",
                report.outcome
            );
        };
        assert!(detail.contains("could not start direct shim"), "{detail}");
        assert!(detail.contains("no-such-driver.exe"), "{detail}");
        assert!(
            !driver_home.join("daemon.pid").exists(),
            "direct mode has no pid file to leak"
        );
        let _ = std::fs::remove_dir_all(&home);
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
        assert_eq!(allow.len(), 39);
        assert_eq!(deny.len(), 24);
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
    async fn direct_probe_reports_version_check_path() {
        let home = computer_driver_home(&temp_home("vc"), "bot_vc");
        std::fs::create_dir_all(&home).unwrap();
        let vc = home.join("version_check.json");
        std::fs::write(&vc, "{}").unwrap();

        let report = probe_direct_shim(Path::new("kumo-c1-no-such-driver.exe"), Some(&home)).await;
        assert!(matches!(report.outcome, DriverProbeOutcome::Failed { .. }));
        assert_eq!(report.version_check_path.as_deref(), Some(vc.as_path()));
        assert!(report.version_check_isolated);
    }

    #[test]
    fn probe_classification_prefers_call_over_status() {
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
    fn boot_sweep_is_noop_in_direct_mode() {
        // Direct mode spawns no daemon process and writes no pid file, so
        // there is never an orphan to count — even a stale pid file left
        // by an old serve-mode install is neither counted nor touched.
        let home = temp_home("orphan");
        let pid_file = computer_driver_home(&home, "bot_orphan").join("daemon.pid");
        std::fs::create_dir_all(pid_file.parent().unwrap()).unwrap();
        std::fs::write(&pid_file, "4242").unwrap();

        let found = sweep_orphan_computer_daemons(&home);
        assert_eq!(found, 0, "direct mode: no daemon to sweep");
        assert!(
            pid_file.exists(),
            "the no-op sweep stops nothing and removes nothing"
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
            // Mirrors the real direct shim argv (`mcp --direct` follows the
            // script): node leaves them in `process.argv`, which the mock
            // ignores — i.e. the mock accepts the direct-mode arguments.
            args: vec![
                "-e".to_string(),
                FAKE_TOOLS_JS.to_string(),
                "mcp".to_string(),
                "--direct".to_string(),
            ],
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

    // Thread-local tracing subscriber: keep the future on this thread so the
    // captured WARN cannot land on a worker without the capture installed.
    #[tokio::test(flavor = "current_thread")]
    async fn registration_warns_but_registers_when_driver_advertises_gated_tools() {
        // The real pinned driver advertises run_script & friends. Contract
        // §1.7 audit item 3: WARN loudly, register, and keep every call
        // default-denied — refusing the clone would make the real driver
        // unregistrable. The manager gate is what stops the call.
        let mcp = McpManager::with_timeout(Duration::from_secs(5));
        let bot_id = "bot_gated_tools";
        let config = fake_driver_config(
            bot_id,
            "get_window_state,get_desktop_state,list_windows,click,type_text,get_screen_size,run_script",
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
    async fn readiness_probe_runs_on_the_internal_door_for_a_withheld_tool() {
        // `get_screen_size` is withheld from the model surface, yet the clone
        // still registers: the readiness probe goes through
        // `McpManager::call_computer_internal_tool`, not the model gate. This
        // is the regression lock — moving the probe back onto `call_tool` (or
        // folding the probe tool back into the mask check) must turn this red.
        let mcp = McpManager::with_timeout(Duration::from_secs(5));
        let bot_id = "bot_hidden_probe";
        let core =
            "get_window_state,get_desktop_state,list_windows,click,type_text,get_screen_size";
        let outcome =
            ensure_computer_clone_with_config(&mcp, bot_id, fake_driver_config(bot_id, core)).await;
        assert_eq!(
            outcome,
            ComputerCloneOutcome::Registered {
                server_id: computer_server_id(bot_id)
            },
            "the withheld probe tool must not block registration"
        );

        // The same tool on the model path is refused — default-deny, one
        // honest line naming the model surface.
        let fqn = format_mcp_tool_name(&computer_server_id(bot_id), "get_screen_size");
        let refused = mcp
            .call_tool(&fqn, serde_json::json!({}))
            .await
            .expect_err("the model surface must not reach a withheld tool");
        let text = refused.to_string();
        assert!(
            text.contains("not exposed to the model surface"),
            "honest refusal: {text}"
        );
        assert!(!text.contains("called:"), "never reached the driver: {text}");
        assert!(!text.contains('\n'), "one line: {text}");

        // The internal door answers the identical raw tool.
        let internal = mcp
            .call_computer_internal_tool(
                &computer_server_id(bot_id),
                "get_screen_size",
                serde_json::json!({}),
            )
            .await
            .expect("the internal readiness door answers");
        assert!(internal.text.contains("called:get_screen_size"), "{internal:?}");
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
        let core =
            "get_window_state,get_desktop_state,list_windows,click,type_text,get_screen_size";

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
        let core =
            "get_window_state,get_desktop_state,list_windows,click,type_text,get_screen_size";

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

    #[tokio::test]
    async fn ensure_registered_without_a_driver_errors_and_registers_nothing() {
        // The resolve step fails closed before any registration: the env
        // override is authoritative, so a bogus absolute path can never
        // silently fall through to some other install. (No other test in
        // this binary resolves the live driver — the field tests below
        // are ignored — so the process-wide override cannot race them.)
        struct DriverBinGuard(Option<std::ffi::OsString>);
        impl DriverBinGuard {
            fn set_to(path: &std::path::Path) -> Self {
                let prior = std::env::var_os(COMPUTER_DRIVER_BIN_ENV);
                std::env::set_var(COMPUTER_DRIVER_BIN_ENV, path.as_os_str());
                Self(prior)
            }
        }
        impl Drop for DriverBinGuard {
            fn drop(&mut self) {
                match &self.0 {
                    Some(value) => std::env::set_var(COMPUTER_DRIVER_BIN_ENV, value),
                    None => std::env::remove_var(COMPUTER_DRIVER_BIN_ENV),
                }
            }
        }

        let mcp = McpManager::with_timeout(Duration::from_secs(5));
        let bot_id = "bot_ensure_missing";
        let home = temp_home("ensure_missing");
        let _guard = DriverBinGuard::set_to(&home.join("no-such-cua-driver.exe"));

        let err = ensure_computer_registered(&mcp, bot_id, &home)
            .await
            .expect_err("a missing driver must refuse registration");
        assert!(err.contains("not found"), "{err}");
        assert!(
            mcp.get_server(&computer_server_id(bot_id)).await.is_none(),
            "fail-closed: nothing registered without a driver"
        );
        mcp.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Field test (ignored in CI): the real pinned driver's `tools/list`
    /// must equal the 63-name fixture.
    ///
    /// Run with:
    /// `KUMO_COMPUTER_DRIVER_BIN=<abs path to cua-driver 0.73.7> cargo test -p kumo-mcp --lib driver_surface_matches_fixture -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "field test: needs a real cua-driver 0.73.7 binary (KUMO_COMPUTER_DRIVER_BIN)"]
    async fn driver_surface_matches_fixture() {
        let bot_id = "bot_fieldcycle_surface";
        let (mcp, home, bin) = field_setup();
        let outcome = ensure_computer_clone(&mcp, bot_id, &home, &bin).await;
        assert!(
            outcome.server_id().is_some(),
            "clone registers: {outcome:?}"
        );
        let summary = mcp
            .get_server(&computer_server_id(bot_id))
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
    }

    /// Field test (ignored in CI): full cycle against the real driver —
    /// direct shim register, `get_screen_size`, desktop frame, clean
    /// shutdown (clone removal kills the one shim process).
    ///
    /// Run with:
    /// `KUMO_COMPUTER_DRIVER_BIN=<abs path to cua-driver 0.73.7> cargo test -p kumo-mcp --lib real_driver_full_cycle -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "field test: needs a real cua-driver 0.73.7 binary (KUMO_COMPUTER_DRIVER_BIN)"]
    async fn real_driver_full_cycle() {
        let bot_id = "bot_fieldcycle_full";
        let (mcp, home, bin) = field_setup();
        let outcome = ensure_computer_clone(&mcp, bot_id, &home, &bin).await;
        assert!(
            outcome.server_id().is_some(),
            "clone registers: {outcome:?}"
        );

        let size_text = mcp
            .call_computer_internal_tool(&computer_server_id(bot_id), "get_screen_size", serde_json::json!({}))
            .await
            .expect("get_screen_size through the shim (internal diagnostic door)")
            .text;
        assert!(
            size_text.contains("1920") || size_text.contains("width"),
            "{size_text}"
        );

        let frame = capture_frame(&mcp, bot_id, FrameTarget::Desktop { max_dim: 480 }, 1).await;
        assert!(
            matches!(frame, FrameOutcome::Frame { .. }),
            "the direct shim must yield a desktop frame, got {frame:?}"
        );

        // Direct mode: removing the clone is the whole teardown — the
        // scope drop kills the one `mcp --direct` child.
        assert!(stop_computer_clone(&mcp, bot_id).await);
        mcp.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Field-test setup: manager + isolated home + resolved driver path.
    /// No daemon is spawned — registration itself starts the direct shim.
    fn field_setup() -> (McpManager, PathBuf, PathBuf) {
        let bin = std::env::var(COMPUTER_DRIVER_BIN_ENV)
            .expect("KUMO_COMPUTER_DRIVER_BIN=<abs path to cua-driver 0.73.7>");
        let home = temp_home("field");
        (
            McpManager::with_timeout(Duration::from_secs(30)),
            home,
            PathBuf::from(bin),
        )
    }
}
