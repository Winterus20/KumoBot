//! Computer-driver relay proxy: a stdio MCP server (`kumod computer-proxy`)
//! that the ACP/Copilot external surfaces hand to the agent **instead of**
//! the real cua-driver config.
//!
//! Why a relay exists at all: the pinned driver advertises code-executing
//! tools (`run_script`, …) alongside the ordinary surface. The native path
//! can hide those per tool (advertise filter + dispatch gate), but an
//! external agent receives only a *server* list and runs its own
//! `tools/list` against the server it spawns — so the old surface rule
//! dropped the whole `computer-` server whenever it advertised a forbidden
//! tool, Start or not. The relay restores per-tool filtering on that
//! surface: the agent spawns `kumod computer-proxy`, the proxy spawns the
//! one per-bot `cua-driver mcp --direct` child (RAII-killed with the proxy
//! process), and every exchange passes the same two gates the manager
//! applies last (`McpManager::computer_surface_gate`):
//!
//! - `tools/list` → the driver's list minus every tool the call gate would
//!   refuse (forbidden code-exec class, outside the model allowlist, or an
//!   unverifiable name). The agent only ever sees callable tools.
//! - `tools/call` → the same verdict re-checked on the raw name; a refusal
//!   never reaches the driver child (it is not even spawned for a refused
//!   first call) and comes back as a tool-level `isError` result naming the
//!   refusal. An allowed call is forwarded and the driver's result is
//!   returned verbatim (only the JSON-RPC id is swapped back).
//!
//! Boundary notes: park/epoch and the permission level still live in the
//! *agent's* permission flow on the external surfaces — the ACP/Copilot
//! permission handlers see the agent's tool requests exactly as before.
//! The relay owns the advertise/call tool gate plus, since SEC-D, a
//! takeover *holder* gate: before forwarding a mutating call it probes
//! the server-written takeover flag file (see [`probe_takeover_holder`])
//! and refuses the call while the user holds control, or when a present
//! flag cannot be verified (`Unknown`: fail-closed for mutations; reads
//! always pass — the native gate *parks* reads and mutations alike
//! until hand-back, the relay refuses mutations and lets reads through,
//! a deliberate divergence: the relay cannot park, it can only answer).
//! A *missing* flag is not `Unknown` — it reads `Bot` by design (see
//! the probe doc): the server writes the flag before applying a take
//! and refuses the take when that write fails, so absence means no
//! takeover was ever applied. Epoch,
//! fresh-read, UWP and secure-form rules have no relay counterpart and
//! remain native-only. The relay is not a permission or session
//! authority. The driver
//! child always runs `mcp --direct` (the direct-shim args via
//! [`clone_config_for_bot`]) with the isolated-home env triple
//! (`HOME` + `USERPROFILE` + `CUA_DRIVER_RS_HOME`, plus `DO_NOT_TRACK`)
//! computed from `home` + `bot_id` and set explicitly on the child.
//!
//! stdout is the protocol channel: this module never prints to it except
//! JSON-RPC responses. Diagnostics go to stderr (`eprintln!`); the caller
//! (`kumod computer-proxy`) routes tracing to stderr as well.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{OnceLock, RwLock as StdRwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use kumo_computer::engine::{ComputerEngineHandler, ComputerToolCall, ComputerToolResult};
use kumo_computer::ipc::{read_nonce_file, IpcClient};
use kumo_proto::{
    computer_surface_forbidden_tool, is_computer_semantic_mutation_tool, is_computer_synthetic_tool,
    is_model_hidden_computer_tool, is_model_surface_tool_allowed, is_model_visible_computer_tool,
    single_line_echo, McpServerConfig, COMPUTER_TOOL_ALLOWLIST, MCP_NONASCII_SEGMENT_MARKER,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::computer_middleware::{
    augment_tools_list_response, execute_computer_tool, ComputerMiddlewareState, RawDriverInvoker,
};
use crate::computer_registration::{
    clone_config_for_bot, computer_server_id, resolve_driver, sanitized_child_env,
};

/// Protocol version answered when the client does not state one (the same
/// pin the client handshake uses).
const FALLBACK_PROTOCOL_VERSION: &str = "2024-11-05";
/// Budget for the driver child's `initialize` exchange.
const DRIVER_INIT_TIMEOUT: Duration = Duration::from_secs(10);
/// Budget for one forwarded request. Tool calls against the driver can
/// legitimately take longer than a handshake; this stays above the
/// manager's default request timeout so the relay is never the tighter
/// bound on an ordinary call.
const DRIVER_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// Bounded line scan while waiting for one response id (notifications and
/// foreign ids are skipped; a flooding child cannot loop the proxy).
const MAX_SKIPPED_LINES: usize = 64;

/// Poll interval while `ComputerProxyHandler` parks on an active user takeover.
const TAKEOVER_PARK_POLL_INTERVAL: Duration = Duration::from_millis(200);
/// Bounded wait before returning a `user_took_control` tool error while parked.
const DEFAULT_TAKEOVER_PARK_TIMEOUT: Duration = Duration::from_secs(60);
/// First argument of every relay config: the `kumod` subcommand the agent
/// must run. The external scope recognises a relay config by this exact
/// first arg ([`super`] consumers must not spell their own copy).
pub const PROXY_ARG0: &str = "computer-proxy";

/// Where the relay lives: the `kumod` binary the agent spawns, the bot it
/// serves, and the daemon data home the driver's isolated home and pinned
/// install resolve under. Built by the external surface from its own
/// `current_exe` + data dir; carried into [`proxy_config_for_driver`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerProxyTarget {
    pub bot_id: String,
    pub home: PathBuf,
    pub proxy_exe: PathBuf,
}

impl ComputerProxyTarget {
    pub fn new(
        bot_id: impl Into<String>,
        home: impl Into<PathBuf>,
        proxy_exe: impl Into<PathBuf>,
    ) -> Self {
        Self {
            bot_id: bot_id.into(),
            home: home.into(),
            proxy_exe: proxy_exe.into(),
        }
    }
}

/// The MCP server config handed to an external agent for one bot's
/// `computer-` driver: same id and display name as the registered driver
/// config (the agent's tool names and the surface allowlist keep matching
/// by id), but the command is the relay binary and the args carry
/// bot/home/driver. The driver's env triple rides along in `env` so the
/// home isolation is visible in the config itself; the proxy additionally
/// computes and sets the triple explicitly on the driver child.
///
/// The driver path travels as `--driver` (the registered config's
/// `command`, i.e. `cua-driver mcp --direct`'s binary): the proxy always
/// spawns it with [`crate::computer_registration::DIRECT_SHIM_ARGS`], which
/// is the only shape a registered clone config ever has.
static DAEMON_IPC_TARGET: OnceLock<StdRwLock<Option<(String, PathBuf)>>> = OnceLock::new();

fn daemon_ipc_store() -> &'static StdRwLock<Option<(String, PathBuf)>> {
    DAEMON_IPC_TARGET.get_or_init(|| StdRwLock::new(None))
}

/// Publish the running daemon's Named-Pipe IPC endpoint and nonce file path
/// so [`proxy_config_for_driver`] emits `--pipe` + `--nonce-file` args instead
/// of spawning a local `cua-driver` child.
pub fn publish_daemon_ipc_target(pipe: String, nonce_file: PathBuf) {
    if let Ok(mut guard) = daemon_ipc_store().write() {
        *guard = Some((pipe, nonce_file));
    }
}

/// Returns the currently published daemon Named-Pipe IPC target, if any.
pub fn daemon_ipc_target() -> Option<(String, PathBuf)> {
    daemon_ipc_store().read().ok().and_then(|g| g.clone())
}

pub fn proxy_config_for_driver(
    target: &ComputerProxyTarget,
    driver: &McpServerConfig,
) -> McpServerConfig {
    if let Some((pipe, nonce_file)) = daemon_ipc_target() {
        return McpServerConfig {
            id: driver.id.clone(),
            name: driver.name.clone(),
            command: target.proxy_exe.display().to_string(),
            args: vec![
                PROXY_ARG0.to_string(),
                "--bot-id".to_string(),
                target.bot_id.clone(),
                "--home".to_string(),
                target.home.display().to_string(),
                "--pipe".to_string(),
                pipe,
                "--nonce-file".to_string(),
                nonce_file.display().to_string(),
            ],
            env: std::collections::BTreeMap::new(),
            enabled: true,
        };
    }

    McpServerConfig {
        id: driver.id.clone(),
        name: driver.name.clone(),
        command: target.proxy_exe.display().to_string(),
        args: vec![
            PROXY_ARG0.to_string(),
            "--bot-id".to_string(),
            target.bot_id.clone(),
            "--home".to_string(),
            target.home.display().to_string(),
            "--driver".to_string(),
            driver.command.clone(),
        ],
        env: driver.env.clone(),
        enabled: true,
    }
}

/// Whether `name` may be advertised/called through the relay for
/// `server_id`: the exact twin of the manager's last-line gate
/// (`McpManager::computer_surface_gate`) — an unverifiable raw name
/// (non-ASCII/control, or carrying the non-ASCII segment marker) is
/// refused, a forbidden code-exec name is refused, a tool withheld from the
/// model surface (`kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS`) is refused, and
/// on a `computer-` server anything outside the model-visible allowlist is
/// refused (default-deny).
pub fn proxy_tool_allowed(server_id: &str, name: &str) -> bool {
    proxy_call_refusal(server_id, name).is_none()
}

/// The refusal text for a relay call to `name`, or `None` when the call may
/// proceed. Single-sourced so the advertise filter and the call gate can
/// never disagree (advertise hides exactly what this refuses).
pub fn proxy_call_refusal(server_id: &str, name: &str) -> Option<String> {
    if name.chars().any(|c| !c.is_ascii() || c.is_control())
        || name.contains(MCP_NONASCII_SEGMENT_MARKER)
    {
        return Some(format!(
            "tool '{}' is not exposed to the model surface through the KumoBot computer relay \
             (unverifiable tool name)",
            single_line_echo(name)
        ));
    }
    if let Some(reason) = computer_surface_forbidden_tool(name) {
        return Some(format!(
            "tool '{}' is not exposed to the model surface through the KumoBot computer relay: {}",
            single_line_echo(name),
            reason
        ));
    }
    // The visibility mask (driver-internal operating/diagnostic tools): the
    // driver still serves them and KumoBot's own diagnostics still call them,
    // but the model surface does not. Refused before the takeover-holder gate
    // so a hidden name never even parks the relay.
    if server_id.starts_with("computer-") && is_model_hidden_computer_tool(name) {
        return Some(format!(
            "tool '{}' is not exposed to the model surface through the KumoBot computer relay \
             (withheld driver-internal operating/diagnostic tool)",
            single_line_echo(name)
        ));
    }
    if !is_model_visible_computer_tool(server_id, name) {
        return Some(format!(
            "tool '{}' is not exposed to the model surface through the KumoBot computer relay \
             (not in the computer tool allowlist)",
            single_line_echo(name)
        ));
    }
    None
}

/// File name of the server-written takeover flag, under
/// `<home>/computer/<bot_id>/` (next to the driver's isolated home).
pub const TAKEOVER_FLAG_FILE: &str = "takeover.flag";

/// File name of the relay's activity heartbeat + last target stamp,
/// written alongside [`TAKEOVER_FLAG_FILE`] under `<home>/computer/<bot_id>/`
/// whenever an external agent invokes a computer tool through `kumod computer-proxy`.
pub const ACTIVITY_STAMP_FILE: &str = "activity.stamp";

/// File name of the relay's step-caption stamp, written alongside
/// [`ACTIVITY_STAMP_FILE`] under `<home>/computer/<bot_id>/` whenever an
/// external agent captions a computer action through `kumod computer-proxy`.
/// Format: line 1 unix ms, line 2 streaming (`0`/`1`), the rest (possibly
/// multi-line) the caption text. An empty caption writes `streaming=0`
/// with no text lines (finish).
pub const CAPTION_STAMP_FILE: &str = "caption.stamp";

/// Upper bound on takeover-flag age the relay still honours. The server
/// writes the flag only at `take` (there is no heartbeat refresh), so a
/// flag older than this is treated as orphaned by a crashed daemon —
/// whose in-memory holder reset to `Bot` on restart — and ignored.
/// 24 h keeps a legitimate takeover covered while bounding how long a
/// crash-orphaned flag can block mutations (fail-closed until expiry,
/// cleared sooner by a take → hand-back cycle).
pub const TAKEOVER_FLAG_MAX_AGE_SECS: i64 = 24 * 60 * 60;

/// Seconds of future skew tolerated in a flag timestamp before the probe
/// degrades to `Unknown` (same-machine writers share one clock, so a
/// future timestamp means the file was not written by the server).
const TAKEOVER_FLAG_MAX_FUTURE_SKEW_SECS: i64 = 300;

/// Number of leading `Reading` entries in
/// [`COMPUTER_TOOL_ALLOWLIST`] (proto `mcp.rs`: the `// Reading.` section
/// above the `// Actions.` section). Pinned by tests at the boundary
/// names so an allowlist edit that shifts the sections fails loudly here
/// instead of silently misclassifying tools.
const COMPUTER_READING_SECTION_LEN: usize = 17;

/// Who holds computer control, as far as the relay can prove from the
/// takeover flag file. `Unknown` covers every *present-but-unverifiable*
/// state (no holder source wired, unreadable/malformed/future-dated
/// flag, unsafe `bot_id`): the holder gate refuses mutations on
/// `Unknown` and lets reads through, because guessing `Bot` there could
/// drive the user's desktop while they hold it, while a refused read
/// only costs the agent one observation. A *missing* flag is
/// deliberately NOT `Unknown` — it proves `Bot` by absence (see
/// [`probe_takeover_holder`]): the server's write-first gate is what
/// makes that absence trustworthy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeoverHolderProbe {
    /// No (fresh) flag: the bot holds control.
    Bot,
    /// A fresh, well-formed flag: the user holds control.
    User,
    /// Control cannot be verified; fail closed for mutations.
    Unknown,
}

fn safe_bot_segment(bot_id: &str) -> bool {
    !bot_id.is_empty()
        && bot_id != "."
        && bot_id != ".."
        && !bot_id.contains(['/', '\\'])
        && !bot_id.chars().any(|c| c.is_control())
}

/// The takeover flag path for one bot under the daemon data home. This is
/// the single path definition: the server writes through
/// [`write_takeover_flag`] and the relay reads through
/// [`probe_takeover_holder`], both over this path, so the two sides can
/// never disagree about where the flag lives.
pub fn takeover_flag_path(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join(TAKEOVER_FLAG_FILE)
}

/// The relay activity-stamp path for one bot under the daemon data home.
pub fn activity_stamp_path(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join(ACTIVITY_STAMP_FILE)
}

/// The relay caption-stamp path for one bot under the daemon data home.
pub fn caption_stamp_path(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join(CAPTION_STAMP_FILE)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyActivityStamp {
    pub unix_ms: u64,
    pub pid: Option<u32>,
    pub window_id: Option<i64>,
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Write `<unix_ms>\n<bot_id>\n<pid_or_0>\n<window_id_or_0>\n` via a temp rename so the
/// daemon never reads a half-written stamp.
pub fn write_activity_stamp(
    home: &Path,
    bot_id: &str,
    pid: Option<u32>,
    window_id: Option<i64>,
) -> std::io::Result<()> {
    write_activity_stamp_at(home, bot_id, now_unix_ms(), pid, window_id)
}

fn write_activity_stamp_at(
    home: &Path,
    bot_id: &str,
    unix_ms: u64,
    pid: Option<u32>,
    window_id: Option<i64>,
) -> std::io::Result<()> {
    if !safe_bot_segment(bot_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "bot_id is not a safe path segment",
        ));
    }
    let path = activity_stamp_path(home, bot_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let pid_val = pid.unwrap_or(0);
    let wid_val = window_id.unwrap_or(0);
    let body = format!("{unix_ms}\n{bot_id}\n{pid_val}\n{wid_val}\n");
    let tmp = path.with_extension("stamp.tmp");
    if std::fs::write(&tmp, &body).is_ok() {
        if std::fs::rename(&tmp, &path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp);
    }
    std::fs::write(&path, body)
}

pub fn read_activity_stamp(home: &Path, bot_id: &str) -> Option<ProxyActivityStamp> {
    if !safe_bot_segment(bot_id) {
        return None;
    }
    let content = std::fs::read_to_string(activity_stamp_path(home, bot_id)).ok()?;
    let mut lines = content.lines();
    let unix_ms = lines.next()?.trim().parse::<u64>().ok()?;
    let file_bot = lines.next()?.trim();
    if file_bot != bot_id {
        return None;
    }
    let pid = lines
        .next()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&p| p > 0);
    let window_id = lines
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|&w| w != 0);
    Some(ProxyActivityStamp {
        unix_ms,
        pid,
        window_id,
    })
}

pub fn clear_activity_stamp(home: &Path, bot_id: &str) {
    if safe_bot_segment(bot_id) {
        let _ = std::fs::remove_file(activity_stamp_path(home, bot_id));
    }
}

/// Write `<unix_ms>\n<streaming>\n<caption text>` via a temp rename so the
/// daemon never reads a half-written caption stamp (same discipline as
/// [`write_activity_stamp`]). An empty caption writes `streaming=0` with
/// no text lines — the finish stamp that supersedes any earlier caption.
pub fn write_caption_stamp(home: &Path, bot_id: &str, caption: &str) -> std::io::Result<()> {
    write_caption_stamp_at(home, bot_id, now_unix_ms(), caption)
}

fn write_caption_stamp_at(
    home: &Path,
    bot_id: &str,
    unix_ms: u64,
    caption: &str,
) -> std::io::Result<()> {
    if !safe_bot_segment(bot_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "bot_id is not a safe path segment",
        ));
    }
    let path = caption_stamp_path(home, bot_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let streaming = if caption.is_empty() { 0 } else { 1 };
    let body = if caption.is_empty() {
        format!("{unix_ms}\n{streaming}\n")
    } else {
        format!("{unix_ms}\n{streaming}\n{caption}\n")
    };
    let tmp = path.with_extension("stamp.tmp");
    if std::fs::write(&tmp, &body).is_ok() {
        if std::fs::rename(&tmp, &path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp);
    }
    std::fs::write(&path, body)
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Write (or overwrite) the takeover flag for `bot_id` at `now_unix_secs`.
/// Content: line 1 the unix timestamp, line 2 the bot id — the probe
/// re-checks both, so a copied or renamed flag degrades to `Unknown`
/// instead of silently applying another bot's takeover.
fn write_takeover_flag_at(home: &Path, bot_id: &str, now_unix_secs: i64) -> std::io::Result<()> {
    if !safe_bot_segment(bot_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "bot_id is not a safe path segment",
        ));
    }
    let path = takeover_flag_path(home, bot_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, format!("{now_unix_secs}\n{bot_id}\n"))
}

/// Server-side takeover write: stamp the flag at the current time. Called
/// by the session manager BEFORE applying a `take` (write-first gate:
/// an `Err` here means the take is refused and the holder stays `Bot`),
/// and again on every replayed `take` so a transient earlier failure is
/// retried rather than leaving the proxy reading a missing flag as
/// `Bot` while the user holds control.
pub fn write_takeover_flag(home: &Path, bot_id: &str) -> std::io::Result<()> {
    write_takeover_flag_at(home, bot_id, now_unix_secs())
}

/// Server-side hand-back: remove the flag. A missing flag is success
/// (already handed back / never taken). Called by the session manager on
/// an applied `hand_back`, on its replay (retrying a previously failed
/// clear), and on session stop (stop returns the holder to `Bot`).
pub fn clear_takeover_flag(home: &Path, bot_id: &str) -> std::io::Result<()> {
    if !safe_bot_segment(bot_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "bot_id is not a safe path segment",
        ));
    }
    match std::fs::remove_file(takeover_flag_path(home, bot_id)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// Probe who holds control from the takeover flag file under `home`.
///
/// - missing file → [`TakeoverHolderProbe::Bot`] (no takeover in flight).
///   This is a *conscious acceptance*, not fail-closed: the normal
///   bot-driving state has no flag, so missing cannot refuse. It is
///   sound only because the server writes the flag BEFORE applying a
///   take and refuses the take when the write fails — absence then
///   means "no takeover was applied". Residual risk, accepted: a flag
///   deleted/lost while the server holder is `User` is indistinguishable
///   from "never taken" here, and an over-age flag lapses to `Bot` the
///   same way (see [`TAKEOVER_FLAG_MAX_AGE_SECS`]);
/// - fresh, well-formed flag for exactly this bot →
///   [`TakeoverHolderProbe::User`];
/// - flag older than [`TAKEOVER_FLAG_MAX_AGE_SECS`] →
///   [`TakeoverHolderProbe::Bot`] (crash-orphaned; see the constant);
/// - anything else (unreadable, malformed, wrong bot, future-dated, or an
///   unsafe `bot_id` segment) → [`TakeoverHolderProbe::Unknown`]
///   (fail-closed for mutations).
pub fn probe_takeover_holder(home: &Path, bot_id: &str, now_unix_secs: i64) -> TakeoverHolderProbe {
    if !safe_bot_segment(bot_id) {
        return TakeoverHolderProbe::Unknown;
    }
    let content = match std::fs::read_to_string(takeover_flag_path(home, bot_id)) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return TakeoverHolderProbe::Bot;
        }
        Err(_) => return TakeoverHolderProbe::Unknown,
    };
    let mut lines = content.lines();
    let stamped: i64 = match lines.next().and_then(|line| line.trim().parse().ok()) {
        Some(stamped) => stamped,
        None => return TakeoverHolderProbe::Unknown,
    };
    if lines.next().map(str::trim) != Some(bot_id) {
        return TakeoverHolderProbe::Unknown;
    }
    if stamped > now_unix_secs + TAKEOVER_FLAG_MAX_FUTURE_SKEW_SECS {
        return TakeoverHolderProbe::Unknown;
    }
    if now_unix_secs - stamped > TAKEOVER_FLAG_MAX_AGE_SECS {
        return TakeoverHolderProbe::Bot;
    }
    TakeoverHolderProbe::User
}

/// Normalized whole-name key mirroring proto's private
/// `forbidden_match_key` (`kumo-proto/src/mcp.rs`): camelCase boundaries
/// become `_`, everything non-alphanumeric becomes `_`, runs collapse,
/// ASCII lowercased. The relay needs the same normalization the proto
/// allowlist check uses, or a `Click`/`clickMouse`-style spelling could
/// pass `is_model_surface_tool_allowed` yet miss the mutation class
/// below. Keep in sync with proto.
fn normalized_tool_key(raw: &str) -> String {
    let raw_chars: Vec<char> = raw.chars().collect();
    let mut key = String::with_capacity(raw.len());
    for (idx, &c) in raw_chars.iter().enumerate() {
        if c.is_ascii_uppercase() && idx > 0 {
            let prev = raw_chars[idx - 1];
            let next_is_lower = raw_chars
                .get(idx + 1)
                .is_some_and(|next| next.is_ascii_lowercase());
            let camel_boundary = prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_is_lower);
            if camel_boundary
                && key
                    .chars()
                    .last()
                    .is_some_and(|last| last.is_ascii_alphanumeric())
            {
                key.push('_');
            }
        }
        let mapped = if c.is_ascii_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            '_'
        };
        if mapped == '_' && key.ends_with('_') {
            continue;
        }
        key.push(mapped);
    }
    key.trim_matches('_').to_string()
}

/// Whether `name` on `server_id` is a mutating computer tool for holder
/// purposes, derived from the proto allowlist — never a copied name list.
///
/// The agent gate's mutation list (`is_mutation_tool` in `kumo-agent`) is
/// `pub(crate)` there and `kumo-mcp` cannot depend on `kumo-agent`
/// (cycle through `kumo-external`), so the relay derives the class from
/// the single source both already share: [`COMPUTER_TOOL_ALLOWLIST`]
/// split at its proto-declared `Reading`/`Actions` boundary
/// ([`COMPUTER_READING_SECTION_LEN`]). A name is a holder-gated mutation
/// iff it is allowlisted on this `computer-` server
/// ([`is_model_surface_tool_allowed`], normalized) and sits in the
/// Actions section. That is a conservative superset of the gate's
/// 13-name list: it also covers `move_cursor`, `bring_to_front`, the
/// agent-cursor setters and session lifecycle, which the native gate
/// treats as non-mutations for post-read/fresh-read purposes but which
/// still act on the desktop/session — refusing them while the user
/// holds control is the safe direction, and every gate mutation is
/// covered (pinned by test).
pub fn proxy_is_mutation_tool(server_id: &str, name: &str) -> bool {
    if !server_id.starts_with("computer-") {
        return false;
    }
    // Partition membership, deliberately *not* the model-visibility mask: a
    // withheld tool is still an acting tool for holder purposes, and the mask
    // is a selection decision (its call is refused before this gate anyway).
    if !is_model_surface_tool_allowed(server_id, name) {
        return false;
    }
    // Synthetics: the proto class split is the single source
    // (`is_computer_semantic_mutation_tool`). Only `computer_act` mutates the
    // desktop; `computer_find`/`computer_check` read and `computer_say`
    // narrates without touching it.
    if is_computer_synthetic_tool(name) {
        return is_computer_semantic_mutation_tool(name);
    }
    let key = normalized_tool_key(name);
    COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN..]
        .iter()
        .any(|allowed| normalized_tool_key(allowed) == key)
}

/// The holder-gate refusal for one call, or `None` when the call may
/// proceed past this gate. While the user holds control (`User`) or the
/// takeover state cannot be verified (`Unknown`), ALL `computer-` tools
/// (mutations, `bring_to_front`, `launch_app`, `batch_actions`, AND reads)
/// are refused so external agents freeze immediately and never read,
/// click, or steal focus under the user's hands.
pub fn holder_gate_refusal(
    server_id: &str,
    name: &str,
    probe: TakeoverHolderProbe,
) -> Option<String> {
    if !server_id.starts_with("computer-") {
        return None;
    }
    match probe {
        TakeoverHolderProbe::Bot => None,
        TakeoverHolderProbe::User => Some(format!(
            "user_took_control: tool '{}' was not executed: user took control of this computer \
             (takeover); all computer tools are blocked while the user holds control.",
            single_line_echo(name)
        )),
        TakeoverHolderProbe::Unknown => Some(format!(
            "takeover_state_unavailable: tool '{}' was not executed: KumoBot could not verify who holds \
             computer control (takeover state unavailable); the call was not executed.",
            single_line_echo(name)
        )),
    }
}

/// Filter one driver `tools/list` response: every tool the call gate would
/// refuse is removed; the rest of the payload (descriptions, schemas,
/// cursor fields) is preserved verbatim. A malformed payload passes
/// through untouched — the shape checks belong to the client, and hiding
/// tools is the only transformation this function owns. The relay handler
/// runs `augment_tools_list_response` on the filtered payload afterwards
/// (see the `tools/list` arm of `ComputerProxyHandler::handle`), so the
/// relay advertises the same KumoBot-only params (`content_only`, …) and
/// the synthetic `batch_actions` as the native manager surface.
pub fn filter_tools_list_response(response: &Value, server_id: &str) -> Value {
    let mut out = response.clone();
    let Some(tools) = out
        .get_mut("result")
        .and_then(|r| r.get_mut("tools"))
        .and_then(|t| t.as_array_mut())
    else {
        return out;
    };
    tools.retain(|tool| {
        tool.get("name")
            .and_then(|n| n.as_str())
            .map(|name| proxy_tool_allowed(server_id, name))
            .unwrap_or(false)
    });
    out
}

/// The one `cua-driver mcp --direct` child of a proxy process, owned
/// RAII-style: dropping it (proxy exit, EOF, spawn replacement) kills and
/// reaps the child via `kill_on_drop` plus an explicit `start_kill`.
struct DriverChild {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Drop for DriverChild {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

impl DriverChild {
    async fn write_line(&mut self, value: &Value) -> Result<(), String> {
        let mut line = serde_json::to_vec(value).map_err(|err| err.to_string())?;
        line.push(b'\n');
        self.stdin
            .write_all(&line)
            .await
            .map_err(|err| format!("writing to driver stdin failed: {err}"))?;
        self.stdin
            .flush()
            .await
            .map_err(|err| format!("flushing driver stdin failed: {err}"))
    }

    /// Read lines until the response for `id` arrives (notifications and
    /// foreign ids are skipped, bounded by [`MAX_SKIPPED_LINES`]).
    async fn read_response(&mut self, id: u64) -> Result<Value, String> {
        for _ in 0..MAX_SKIPPED_LINES {
            let mut line = String::new();
            let read = self
                .stdout
                .read_line(&mut line)
                .await
                .map_err(|err| format!("reading driver stdout failed: {err}"))?;
            if read == 0 {
                return Err("driver closed stdout before answering".to_string());
            }
            let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if value.get("id").and_then(|v| v.as_u64()) == Some(id) {
                return Ok(value);
            }
        }
        Err(format!("driver never answered request {id}"))
    }
}

/// Transport + holder-probe state for [`ComputerProxyHandler`], split out so
/// the handler can borrow transport and [`ComputerMiddlewareState`] disjointly.
struct ProxyTransport {
    driver_config: Option<McpServerConfig>,
    driver: Option<DriverChild>,
    next_id: u64,
    /// Takeover-flag source for the holder gate: the daemon data home and
    /// bot id the flag file resolves from. `None` (direct construction
    /// without [`ComputerProxyHandler::with_takeover_flag_source`]) probes as
    /// `Unknown`, so mutations fail closed instead of guessing.
    holder_home: Option<PathBuf>,
    holder_bot_id: Option<String>,
    last_target: Option<(u32, i64)>,
}

impl ProxyTransport {
    fn stamp_activity(&self, target: Option<(u32, i64)>) {
        if let (Some(home), Some(bot_id)) = (&self.holder_home, &self.holder_bot_id) {
            let (pid, wid) = match target {
                Some((p, w)) if p > 0 && w != 0 => (Some(p), Some(w)),
                _ => (None, None),
            };
            let _ = write_activity_stamp(home, bot_id, pid, wid);
        }
    }
    /// Probe the current holder from the flag file (fresh read per call —
    /// a takeover between two calls must be seen by the second).
    fn holder_probe(&self) -> TakeoverHolderProbe {
        match (&self.holder_home, &self.holder_bot_id) {
            (Some(home), Some(bot_id)) => probe_takeover_holder(home, bot_id, now_unix_secs()),
            _ => TakeoverHolderProbe::Unknown,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Spawn the driver child from the resolved clone config and run the
    /// MCP handshake on it (deliberately empty capabilities — the proxy
    /// never grants `roots`, exactly like the in-daemon client).
    async fn ensure_driver(&mut self) -> Result<(), String> {
        if self.driver.is_some() {
            return Ok(());
        }
        let config = self
            .driver_config
            .as_ref()
            .ok_or_else(|| "no driver binary is configured for this relay".to_string())?;
        // SEC-FIX-B: same cleared/allowlisted regime as the manager's
        // transport spawn. The isolated-home triple
        // (`HOME`/`USERPROFILE`/`CUA_DRIVER_RS_HOME` + `DO_NOT_TRACK`)
        // survives because it rides in `config.env` — `run_computer_proxy_stdio`
        // builds this config via `clone_config_for_bot`, and
        // `proxy_config_for_driver` carries the same env to the agent-facing
        // proxy config — i.e. via the overlay applied after `env_clear`,
        // never by inheriting the proxy process's own home/secret env.
        let mut child = Command::new(&config.command)
            .args(&config.args)
            .env_clear()
            .envs(sanitized_child_env(&config.env))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| format!("could not start driver '{}': {err}", config.command))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "driver has no stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "driver has no stdout".to_string())?;
        let mut driver = DriverChild {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        };
        let init_id = 1;
        driver
            .write_line(&json!({
                "jsonrpc": "2.0",
                "id": init_id,
                "method": "initialize",
                "params": {
                    "protocolVersion": FALLBACK_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "kumo-computer-proxy", "version": env!("CARGO_PKG_VERSION") },
                },
            }))
            .await?;
        let init = tokio::time::timeout(DRIVER_INIT_TIMEOUT, driver.read_response(init_id))
            .await
            .map_err(|_| format!("driver initialize timed out after {DRIVER_INIT_TIMEOUT:?}"))??;
        if init.get("error").is_some() {
            return Err(format!("driver rejected initialize: {init}"));
        }
        driver
            .write_line(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await?;
        self.driver = Some(driver);
        self.next_id = self.next_id.max(2);
        Ok(())
    }

    /// Forward one request to the driver and return its full response
    /// value (driver-side id; the caller swaps the client id back in).
    async fn forward(&mut self, method: &str, params: Option<Value>) -> Result<Value, String> {
        self.ensure_driver().await?;
        let id = self.alloc_id();
        let driver = self
            .driver
            .as_mut()
            .expect("ensure_driver populated the child");
        let mut request = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if let Some(params) = params {
            request["params"] = params;
        }
        driver.write_line(&request).await?;
        let response = tokio::time::timeout(DRIVER_REQUEST_TIMEOUT, driver.read_response(id))
            .await
            .map_err(|_| {
                format!("driver request '{method}' timed out after {DRIVER_REQUEST_TIMEOUT:?}")
            })??;
        Ok(response)
    }
}

struct ProxyDriverInvoker<'a> {
    server_id: &'a str,
    transport: &'a mut ProxyTransport,
}

#[async_trait]
impl RawDriverInvoker for ProxyDriverInvoker<'_> {
    async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
        let params = json!({
            "name": tool_name,
            "arguments": args,
        });
        let response = self.transport.forward("tools/call", Some(params)).await?;
        if let Some(err) = response.get("error") {
            return Err(format!("driver JSON-RPC error: {err}"));
        }
        response
            .get("result")
            .cloned()
            .ok_or_else(|| "driver response missing `result`".to_string())
    }

    fn check_takeover(&self, tool_name: &str) -> Option<String> {
        holder_gate_refusal(self.server_id, tool_name, self.transport.holder_probe())
    }

    fn note_caption(&self, caption: &str) {
        if let (Some(home), Some(bot_id)) =
            (&self.transport.holder_home, &self.transport.holder_bot_id)
        {
            let _ = write_caption_stamp(home, bot_id, caption);
        }
    }
}

/// Stateful handler for one proxy process: answers `initialize` itself,
/// lazily spawns + initializes the driver child on the first permitted
/// request, then relays sequentially (one in-flight request at a time —
/// the stdio shape the external agents use).
pub struct ComputerProxyHandler {
    server_id: String,
    transport: ProxyTransport,
    middleware: ComputerMiddlewareState,
    takeover_park_timeout: Duration,
    eof_rx: Option<tokio::sync::watch::Receiver<bool>>,
}

impl ComputerProxyHandler {
    pub fn new(server_id: impl Into<String>, driver_config: Option<McpServerConfig>) -> Self {
        Self {
            server_id: server_id.into(),
            transport: ProxyTransport {
                driver_config,
                driver: None,
                next_id: 1,
                holder_home: None,
                holder_bot_id: None,
                last_target: None,
            },
            middleware: ComputerMiddlewareState::new(),
            takeover_park_timeout: DEFAULT_TAKEOVER_PARK_TIMEOUT,
            eof_rx: None,
        }
    }

    /// Override the bounded park duration when waiting for `takeover.flag` to clear.
    pub fn with_takeover_park_timeout(mut self, timeout: Duration) -> Self {
        self.takeover_park_timeout = timeout;
        self
    }

    fn with_eof_watch(mut self, eof_rx: tokio::sync::watch::Receiver<bool>) -> Self {
        self.eof_rx = Some(eof_rx);
        self
    }

    async fn wait_takeover_clear(&mut self) -> TakeoverHolderProbe {
        let mut probe = self.transport.holder_probe();
        if probe != TakeoverHolderProbe::User || self.takeover_park_timeout.is_zero() {
            return probe;
        }
        let deadline = tokio::time::Instant::now() + self.takeover_park_timeout;
        while probe == TakeoverHolderProbe::User {
            if self.eof_rx.as_ref().is_some_and(|rx| *rx.borrow()) {
                break;
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break;
            }
            let sleep_dur = TAKEOVER_PARK_POLL_INTERVAL.min(deadline - now);
            if let Some(eof_rx) = self.eof_rx.as_mut() {
                tokio::select! {
                    biased;
                    res = eof_rx.changed() => {
                        if res.is_err() || *eof_rx.borrow() {
                            break;
                        }
                    }
                    _ = tokio::time::sleep(sleep_dur) => {}
                }
            } else {
                tokio::time::sleep(sleep_dur).await;
            }
            probe = self.transport.holder_probe();
        }
        probe
    }

    /// Wire the takeover-flag source (daemon data home + bot id). The
    /// stdio runner always wires this from its `--home`/`--bot-id` args.
    pub fn with_takeover_flag_source(
        mut self,
        home: impl Into<PathBuf>,
        bot_id: impl Into<String>,
    ) -> Self {
        self.transport.holder_home = Some(home.into());
        self.transport.holder_bot_id = Some(bot_id.into());
        self
    }

    /// Whether the driver child has been spawned (tests pin that a refused
    /// call never reaches — or even starts — the driver).
    pub fn driver_started(&self) -> bool {
        self.transport.driver.is_some()
    }

    /// Handle one client JSON-RPC message. `None` means "no response"
    /// (notifications and id-less input).
    pub async fn handle(&mut self, request: &Value) -> Option<Value> {
        let client_id = request.get("id")?.clone();
        let method = request.get("method").and_then(|m| m.as_str()).unwrap_or("");
        match method {
            "initialize" => {
                let version = request
                    .get("params")
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(|v| v.as_str())
                    .unwrap_or(FALLBACK_PROTOCOL_VERSION);
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": client_id,
                    "result": {
                        "protocolVersion": version,
                        "capabilities": { "tools": {} },
                        "serverInfo": {
                            "name": "kumo-computer-proxy",
                            "version": env!("CARGO_PKG_VERSION"),
                        },
                    },
                }))
            }
            "ping" => Some(json!({ "jsonrpc": "2.0", "id": client_id, "result": {} })),
            "tools/list" => {
                let params = request.get("params").cloned();
                match self.transport.forward("tools/list", params).await {
                    Ok(mut response) => {
                        response = filter_tools_list_response(&response, &self.server_id);
                        augment_tools_list_response(&mut response, &self.server_id);
                        response["id"] = client_id;
                        Some(response)
                    }
                    Err(detail) => {
                        eprintln!("kumo-computer-proxy: tools/list unavailable: {detail}");
                        // Honest empty surface: the session survives and no
                        // uncallable tool is advertised.
                        Some(json!({
                            "jsonrpc": "2.0",
                            "id": client_id,
                            "result": { "tools": [] },
                        }))
                    }
                }
            }
            "tools/call" => {
                let params = request.get("params").cloned();
                let name = params
                    .as_ref()
                    .and_then(|p| p.get("name"))
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string();
                let arguments = params
                    .as_ref()
                    .and_then(|p| p.get("arguments"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                // The call gate runs BEFORE the driver is even spawned: a
                // refusal here can never reach the driver process.
                if let Some(refusal) = proxy_call_refusal(&self.server_id, &name) {
                    return Some(tool_error_result(&client_id, refusal));
                }
                // SEC-D holder gate: while the user holds control (fresh flag)
                // or a present flag cannot be verified (`Unknown`), block ALL
                // computer tool calls (mutations, bring_to_front, launch_app,
                // batch_actions, AND reads). When `User` holds control, park
                // polling `takeover.flag` every 200ms up to `takeover_park_timeout`
                // (or stdin EOF) before returning a `user_took_control` error.
                let probe = self.wait_takeover_clear().await;
                if let Some(refusal) = holder_gate_refusal(&self.server_id, &name, probe) {
                    return Some(tool_error_result(&client_id, refusal));
                }
                if let Some((pid, wid)) =
                    self.middleware.resolve_explicit_window_for_args(&arguments)
                {
                    if pid > 0 && wid != 0 {
                        self.transport.last_target = Some((pid, wid));
                    }
                }
                self.transport.stamp_activity(self.transport.last_target);
                let mut invoker = ProxyDriverInvoker {
                    server_id: &self.server_id,
                    transport: &mut self.transport,
                };
                match execute_computer_tool(
                    &mut self.middleware,
                    &mut invoker,
                    &name,
                    arguments,
                    true,
                )
                .await
                {
                    Ok(result) => {
                        if let Some((pid, wid)) = structured_target(&result) {
                            self.transport.last_target = Some((pid, wid));
                        }
                        self.transport.stamp_activity(self.transport.last_target);
                        Some(json!({
                            "jsonrpc": "2.0",
                            "id": client_id,
                            "result": result,
                        }))
                    }
                    Err(detail) => Some(tool_error_result(
                        &client_id,
                        format!("computer driver unavailable: {detail}"),
                    )),
                }
            }
            other => Some(json!({
                "jsonrpc": "2.0",
                "id": client_id,
                "error": {
                    "code": -32601,
                    "message": format!("method not found: {}", single_line_echo(other)),
                },
            })),
        }
    }
}

fn target_from_obj(obj: &serde_json::Map<String, Value>) -> Option<(u32, i64)> {
    let pid = obj
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&p| p > 0)?;
    let wid = obj
        .get("window_id")
        .or_else(|| obj.get("windowId"))
        .or_else(|| obj.get("hwnd"))
        .and_then(Value::as_i64)
        .filter(|&w| w != 0)?;
    Some((pid, wid))
}

fn structured_target(result: &Value) -> Option<(u32, i64)> {
    let sc = result.get("structuredContent")?.as_object()?;
    target_from_obj(sc)
        .or_else(|| {
            sc.get("observation")
                .and_then(Value::as_object)
                .and_then(target_from_obj)
        })
        .or_else(|| {
            sc.get("state")
                .and_then(Value::as_object)
                .and_then(target_from_obj)
        })
}

/// A tool-level refusal/unavailable result (visible to the model, never a
/// transport failure): the manager gate's refusal text as `isError`.
fn tool_error_result(id: &Value, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": message }],
            "isError": true,
        },
    })
}

/// Run the relay on this process's stdio until EOF (the agent disconnecting
/// drops the driver child with the handler). `driver_path` is the resolved
/// cua-driver binary from the scope config; without it the driver is
/// resolved under `home` here (pinned candidates → PATH, version-probed) —
/// a missing driver still answers `initialize` and advertises no tools.
pub async fn run_computer_proxy_stdio(
    bot_id: &str,
    home: &Path,
    driver_path: Option<&Path>,
) -> Result<(), String> {
    let resolved_driver = match driver_path {
        Some(path) => Some(path.to_path_buf()),
        None => {
            let resolution = resolve_driver(home);
            match (resolution.path, resolution.reason) {
                (Some(path), None) => Some(path),
                (path, Some(_)) => {
                    eprintln!(
                        "kumo-computer-proxy: driver unavailable under {}: {:?}",
                        home.display(),
                        path
                    );
                    None
                }
                (None, None) => None,
            }
        }
    };
    let driver_config = resolved_driver
        .as_deref()
        .map(|path| clone_config_for_bot(home, bot_id, path));
    let (eof_tx, eof_rx) = tokio::sync::watch::channel(false);
    let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<Result<String, String>>(16);
    tokio::spawn(async move {
        let mut input = BufReader::new(tokio::io::stdin());
        loop {
            let mut line = String::new();
            match input.read_line(&mut line).await {
                Ok(0) => {
                    let _ = eof_tx.send(true);
                    break;
                }
                Ok(_) => {
                    if line_tx.send(Ok(line)).await.is_err() {
                        break;
                    }
                }
                Err(err) => {
                    let _ = eof_tx.send(true);
                    let _ = line_tx
                        .send(Err(format!("reading relay stdin failed: {err}")))
                        .await;
                    break;
                }
            }
        }
    });

    let mut handler = ComputerProxyHandler::new(computer_server_id(bot_id), driver_config)
        .with_takeover_flag_source(home.to_path_buf(), bot_id.to_string())
        .with_eof_watch(eof_rx);

    let mut output = tokio::io::stdout();
    while let Some(item) = line_rx.recv().await {
        let line = item?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(request) = serde_json::from_str::<Value>(trimmed) else {
            eprintln!("kumo-computer-proxy: ignoring non-JSON input line");
            continue;
        };
        if let Some(response) = handler.handle(&request).await {
            let mut out = serde_json::to_vec(&response).map_err(|err| err.to_string())?;
            out.push(b'\n');
            output
                .write_all(&out)
                .await
                .map_err(|err| format!("writing relay response failed: {err}"))?;
            output
                .flush()
                .await
                .map_err(|err| format!("flushing relay response failed: {err}"))?;
        }
    }
    Ok(())
}

/// Adapter exposing a connected [`IpcClient`] as a [`ComputerEngineHandler`].
struct IpcClientEngineAdapter {
    client: tokio::sync::Mutex<IpcClient>,
}

#[async_trait]
impl ComputerEngineHandler for IpcClientEngineAdapter {
    async fn list_tools(&self, _bot_id: &str) -> Result<Value, String> {
        let mut guard = self.client.lock().await;
        guard.list_tools().await.map_err(|err| err.to_string())
    }

    async fn call_tool(&self, req: ComputerToolCall) -> Result<ComputerToolResult, String> {
        let mut guard = self.client.lock().await;
        guard
            .call_tool(&req.tool_name, req.arguments, req.action_id)
            .await
            .map_err(|err| err.to_string())
    }
}

/// Handle one JSON-RPC 2.0 MCP request against a [`ComputerEngineHandler`]
/// (used by [`run_ipc_proxy`] and directly testable with mock handlers).
pub async fn handle_ipc_mcp_request(
    request: &Value,
    bot_id: &str,
    engine: &dyn ComputerEngineHandler,
) -> Option<Value> {
    let method = request.get("method").and_then(Value::as_str)?;
    let id = request.get("id").cloned();

    match method {
        "notifications/initialized" | "notifications/cancelled" => None,
        "initialize" => {
            let id = id?;
            let protocol_version = request
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or(FALLBACK_PROTOCOL_VERSION);
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": protocol_version,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "kumo-computer-proxy",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }))
        }
        "ping" => {
            let id = id?;
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {}
            }))
        }
        "tools/list" => {
            let id = id?;
            match engine.list_tools(bot_id).await {
                Ok(tools) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "tools": tools
                    }
                })),
                Err(message) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32000,
                        "message": message
                    }
                })),
            }
        }
        "tools/call" => {
            let id = id?;
            let params = request.get("params").and_then(Value::as_object);
            let Some(tool_name) = params
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                return Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": "missing params.name"
                    }
                }));
            };
            let arguments = params
                .and_then(|p| p.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let action_id = params
                .and_then(|p| p.get("action_id"))
                .and_then(Value::as_str)
                .map(str::to_string);

            let call = ComputerToolCall {
                bot_id: bot_id.to_string(),
                tool_name,
                arguments,
                action_id,
            };

            match engine.call_tool(call).await {
                Ok(res) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": res.content,
                        "isError": res.is_error
                    }
                })),
                Err(message) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": message }],
                        "isError": true
                    }
                })),
            }
        }
        other => {
            let id = id?;
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": format!("method not found: {other}")
                }
            }))
        }
    }
}

/// Thin Named-Pipe MCP relay: connects to the daemon's `kumo-computer` IPC
/// server using `pipe` + `nonce_file`, answers MCP `initialize` locally, and
/// forwards `tools/list` / `tools/call` over the Named Pipe with no 180s
/// timeout, no local `cua-driver` spawn, and no `takeover.flag` polling.
pub async fn run_ipc_proxy(bot_id: &str, pipe: &str, nonce_file: &Path) -> Result<(), String> {
    let nonce = read_nonce_file(nonce_file).map_err(|err| {
        format!(
            "failed to read IPC nonce file {}: {err}",
            nonce_file.display()
        )
    })?;
    let client = IpcClient::connect(pipe, &nonce, bot_id)
        .await
        .map_err(|err| format!("failed to connect to daemon IPC pipe {pipe}: {err}"))?;
    let engine = IpcClientEngineAdapter {
        client: tokio::sync::Mutex::new(client),
    };

    let mut input = BufReader::new(tokio::io::stdin());
    let mut output = tokio::io::stdout();
    loop {
        let mut line = String::new();
        let n = input
            .read_line(&mut line)
            .await
            .map_err(|err| format!("reading relay stdin failed: {err}"))?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(request) = serde_json::from_str::<Value>(trimmed) else {
            eprintln!("kumo-computer-proxy: ignoring non-JSON input line");
            continue;
        };
        if let Some(response) = handle_ipc_mcp_request(&request, bot_id, &engine).await {
            let mut out = serde_json::to_vec(&response).map_err(|err| err.to_string())?;
            out.push(b'\n');
            output
                .write_all(&out)
                .await
                .map_err(|err| format!("writing relay response failed: {err}"))?;
            output
                .flush()
                .await
                .map_err(|err| format!("flushing relay response failed: {err}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn server_id() -> String {
        computer_server_id("bot_1234567890abcdef")
    }

    fn tools_list_fixture() -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 7,
            "result": {
                "tools": [
                    { "name": "click", "description": "click", "inputSchema": { "type": "object" } },
                    { "name": "list_windows", "inputSchema": { "type": "object" } },
                    { "name": "get_screen_size", "inputSchema": { "type": "object" } },
                    { "name": "run_script", "description": "code exec", "inputSchema": { "type": "object" } },
                    { "name": "evaluate_script", "inputSchema": { "type": "object" } },
                    { "name": "browser_run_code_unsafe", "inputSchema": { "type": "object" } },
                    { "name": "some_unlisted_tool", "inputSchema": { "type": "object" } },
                    { "name": "click_nonascii", "inputSchema": { "type": "object" } },
                ]
            }
        })
    }

    #[test]
    fn tools_list_filter_keeps_allowlist_and_removes_forbidden() {
        // Driver verbs are all withheld from the model surface now, so the
        // relay's filter drops every one of them (the semantic tools are
        // appended by the augmentation, never by the filter).
        let filtered = filter_tools_list_response(&tools_list_fixture(), &server_id());
        let names: Vec<&str> = filtered["result"]["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .filter_map(|tool| tool.get("name").and_then(|n| n.as_str()))
            .collect();
        assert!(
            names.is_empty(),
            "every driver verb is masked: {names:?}"
        );
        // The forbidden code-exec names never survive either.
        for forbidden in ["run_script", "evaluate_script", "browser_run_code_unsafe"] {
            assert!(!names.contains(&forbidden), "{forbidden}");
        }
    }

    #[test]
    fn relay_tools_list_pipeline_augments_raw_driver_schema() {
        // The handler pipeline (filter, then augment) must advertise the
        // KumoBot-only `content_only` on the relay surface from a raw
        // driver payload, exactly like the native manager surface.
        let raw = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "result": {
                "tools": [
                    {
                        "name": "get_window_state",
                        "description": "Walk tree",
                        "inputSchema": {
                            "type": "object",
                            "properties": { "pid": { "type": "integer" } }
                        }
                    },
                    {
                        "name": "run_script",
                        "description": "code exec",
                        "inputSchema": { "type": "object" }
                    }
                ]
            }
        });
        // The raw driver payload carries none of the KumoBot-only read
        // controls (probed live: the bundled 0.73.7 shim advertises bare
        // `{"type": "object"}` schemas), so the augmentation below is what
        // adds them.
        assert!(
            raw["result"]["tools"][0]["inputSchema"]["properties"]
                .get("content_only")
                .is_none(),
            "the pre-augmentation driver schema must not carry content_only"
        );
        assert!(
            raw["result"]["tools"][0]["inputSchema"]["properties"]
                .get("max_elements")
                .is_none(),
            "the pre-augmentation driver schema must not carry max_elements"
        );
        let mut relayed = filter_tools_list_response(&raw, &server_id());
        augment_tools_list_response(&mut relayed, &server_id());
        let tools = relayed["result"]["tools"].as_array().expect("tools array");
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str))
            .collect();
        // A relayed `computer-` surface is exactly the four semantic tools:
        // the driver verbs are masked and the pre-v2 synthetics are gone.
        assert_eq!(
            names,
            kumo_proto::COMPUTER_SEMANTIC_TOOLS.to_vec(),
            "the relay advertises the model surface only"
        );
        for withheld in ["get_window_state", "run_script", "click"] {
            assert!(!names.contains(&withheld), "{withheld} must be masked");
        }
        let act = tools
            .iter()
            .find(|tool| tool["name"] == "computer_act")
            .expect("computer_act advertised");
        let steps = &act["inputSchema"]["properties"]["steps"];
        assert_eq!(steps["maxItems"], 20);
        assert_eq!(
            act["inputSchema"]["properties"]["risk"]["enum"],
            json!(["low", "high"]),
            "the relayed batch carries the approval claim the gate reads"
        );
        let find = tools
            .iter()
            .find(|tool| tool["name"] == "computer_find")
            .expect("computer_find advertised");
        assert_eq!(find["inputSchema"]["required"], json!(["target"]));
        let say = tools
            .iter()
            .find(|tool| tool["name"] == "computer_say")
            .expect("computer_say advertised");
        assert!(
            say["description"]
                .as_str()
                .is_some_and(|d| d.contains("NEVER mutates")),
            "{say}"
        );
    }

    #[test]
    fn call_gate_refuses_forbidden_and_unlisted_names() {
        let id = server_id();
        for forbidden in [
            "run_script",
            "evaluate_script",
            "browser_run_code_unsafe",
            "execute_code",
            "run_steps",
        ] {
            let refusal = proxy_call_refusal(&id, forbidden)
                .unwrap_or_else(|| panic!("{forbidden} must be refused"));
            assert!(refusal.contains(forbidden), "{refusal}");
            assert!(!proxy_tool_allowed(&id, forbidden));
        }
        // Outside the allowlist: refused default-deny, not just forbidden.
        assert!(proxy_call_refusal(&id, "some_unlisted_tool").is_some());
        // The non-ASCII marker word and raw non-ASCII/control names are
        // unverifiable and refused even when they spell an allowed tool.
        assert!(proxy_call_refusal(&id, "click_nonascii").is_some());
        assert!(proxy_call_refusal(&id, "click\u{0435}").is_some());
        assert!(proxy_call_refusal(&id, "click\r").is_some());
        // Withheld operating/diagnostic tools: refused for visibility, with
        // the reason named — the driver still serves them to KumoBot's own
        // middleware and health probe.
        for hidden in kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS {
            let refusal = proxy_call_refusal(&id, hidden)
                .unwrap_or_else(|| panic!("{hidden} must be refused"));
            assert!(
                refusal.contains("not exposed to the model surface"),
                "{refusal}"
            );
            assert!(refusal.contains("withheld"), "{refusal}");
            assert!(refusal.contains(hidden), "{refusal}");
            assert!(!refusal.contains('\n'), "one line: {refusal}");
            assert!(!proxy_tool_allowed(&id, hidden));
        }
        // Allowlisted, model-visible tools pass: the four semantic tools
        // (driver verbs are withheld, see the mask loop above).
        for allowed in kumo_proto::COMPUTER_SEMANTIC_TOOLS {
            assert_eq!(proxy_call_refusal(&id, allowed), None, "{allowed}");
            assert!(proxy_tool_allowed(&id, allowed));
        }
        // Pre-v2 synthetics are no longer part of the surface.
        for retired in ["batch_actions", "scroll_into_view", "list_screens"] {
            assert!(
                proxy_call_refusal(&id, retired).is_some(),
                "{retired} must be refused"
            );
        }
        // The mask never touches `browser-` or general servers.
        assert_eq!(
            proxy_call_refusal("browser-x", "get_screen_size"),
            None,
            "the browser surface keeps its own tools"
        );
    }

    #[tokio::test]
    async fn refused_call_never_starts_the_driver() {
        // No driver config at all: an allowed call would fail unavailable,
        // a forbidden one must be refused before any spawn attempt.
        let mut handler = ComputerProxyHandler::new(server_id(), None);
        let response = handler
            .handle(&json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "run_script", "arguments": { "code": "echo pwned" } },
            }))
            .await
            .expect("a refusal still answers");
        assert_eq!(response["id"], 3);
        assert_eq!(response["result"]["isError"], true);
        let text = response["result"]["content"][0]["text"]
            .as_str()
            .expect("refusal text");
        assert!(text.contains("run_script"), "{text}");
        assert!(text.contains("code-execution"), "{text}");
        assert!(
            !handler.driver_started(),
            "refused call must not spawn the driver"
        );
    }

    #[tokio::test]
    async fn initialize_answers_capabilities_without_a_driver() {
        let mut handler = ComputerProxyHandler::new(server_id(), None);
        let response = handler
            .handle(&json!({
                "jsonrpc": "2.0",
                "id": "init-1",
                "method": "initialize",
                "params": { "protocolVersion": "2025-01-01", "capabilities": {} },
            }))
            .await
            .expect("initialize answers");
        assert_eq!(response["id"], "init-1");
        assert_eq!(response["result"]["protocolVersion"], "2025-01-01");
        assert_eq!(response["result"]["capabilities"]["tools"], json!({}));
        assert_eq!(
            response["result"]["serverInfo"]["name"],
            "kumo-computer-proxy"
        );
        // Notifications get no response; an unavailable driver advertises
        // an empty (never forbidden) tool list.
        assert!(handler
            .handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await
            .is_none());
        let list = handler
            .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }))
            .await
            .expect("tools/list answers");
        assert_eq!(list["result"]["tools"], json!([]));
    }

    #[test]
    fn driver_child_env_keeps_isolated_home_triple_and_drops_operator_env() {
        // SEC-FIX-B: the proxy's driver child runs under the same
        // cleared/allowlisted regime as the manager transport. The
        // isolated-home triple survives because `clone_config_for_bot`
        // puts it in the driver config's `env` (the overlay applied after
        // `env_clear` in `ensure_driver`) — the proxy process's own
        // HOME/secrets are not inherited.
        use crate::computer_registration::{build_sanitized_child_env, computer_driver_home};

        let home = Path::new(r"C:\home");
        let driver =
            clone_config_for_bot(home, "bot_x", Path::new(r"C:\home\tools\cua-driver.exe"));
        let parent: Vec<(String, String)> = [
            ("SENTINEL_SECRET", "do-not-leak"),
            ("PATH", "parent-path"),
            ("HOME", r"C:\Users\operator"),
            ("USERPROFILE", r"C:\Users\operator"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        let built = build_sanitized_child_env(parent, &driver.env);

        assert!(
            !built.contains_key("SENTINEL_SECRET"),
            "operator secret must not reach the driver child: {built:?}"
        );
        let driver_home = computer_driver_home(home, "bot_x").display().to_string();
        assert_eq!(built["HOME"], driver_home, "isolated HOME from config env");
        assert_eq!(built["USERPROFILE"], driver_home);
        assert_eq!(built["CUA_DRIVER_RS_HOME"], driver_home);
        assert_eq!(built["DO_NOT_TRACK"], "1");
        assert_eq!(built["PATH"], "parent-path", "allowlisted PATH inherited");
    }

    #[test]
    fn proxy_config_rewrites_command_and_carries_bot_home_driver_and_env() {
        let driver = McpServerConfig {
            id: server_id(),
            name: "Bilgisayar (cua-driver)".to_string(),
            command: r"C:\home\tools\cua-driver.exe".to_string(),
            args: vec!["mcp".to_string(), "--direct".to_string()],
            env: BTreeMap::from([
                (
                    "HOME".to_string(),
                    r"C:\home\computer\bot\cua-driver-home".to_string(),
                ),
                (
                    "USERPROFILE".to_string(),
                    r"C:\home\computer\bot\cua-driver-home".to_string(),
                ),
                (
                    "CUA_DRIVER_RS_HOME".to_string(),
                    r"C:\home\computer\bot\cua-driver-home".to_string(),
                ),
            ]),
            enabled: true,
        };
        let target =
            ComputerProxyTarget::new("bot_1234567890abcdef", r"C:\home", r"C:\bin\kumod.exe");
        let proxy = proxy_config_for_driver(&target, &driver);
        assert_eq!(proxy.id, driver.id, "server id is unchanged");
        assert_eq!(proxy.command, r"C:\bin\kumod.exe");
        assert_eq!(
            proxy.args,
            vec![
                "computer-proxy",
                "--bot-id",
                "bot_1234567890abcdef",
                "--home",
                r"C:\home",
                "--driver",
                r"C:\home\tools\cua-driver.exe",
            ]
        );
        assert_eq!(
            proxy.env.get("CUA_DRIVER_RS_HOME"),
            driver.env.get("CUA_DRIVER_RS_HOME"),
            "the driver's home env triple still rides along"
        );
        assert_eq!(proxy.env.get("HOME"), driver.env.get("HOME"));
        assert!(proxy.enabled);
    }

    const HOLDER_BOT: &str = "bot_1234567890abcdef";

    fn holder_temp_home(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "kumo_proxy_holder_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp home");
        dir
    }

    #[test]
    fn mutation_classification_derives_from_proto_allowlist_sections() {
        // Boundary pin: the Reading/Actions split index must keep pointing
        // at the proto sections (last Reading name, first Actions name).
        assert_eq!(COMPUTER_TOOL_ALLOWLIST.len(), 39);
        assert_eq!(
            COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN - 1],
            "clipboard_read"
        );
        assert_eq!(
            COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN],
            "click"
        );

        let id = server_id();
        // Every gate mutation (§6.1 list in kumo-agent) is covered.
        for mutation in [
            "click",
            "double_click",
            "right_click",
            "drag",
            "scroll",
            "type_text",
            "press_key",
            "hotkey",
            "set_value",
            "invoke_menu",
            "launch_app",
            "kill_app",
            "set_window_frame",
            "clipboard_write",
            // The one mutating semantic tool.
            "computer_act",
        ] {
            assert!(proxy_is_mutation_tool(&id, mutation), "{mutation}");
        }
        // The whole Reading section is not a mutation.
        for read in &COMPUTER_TOOL_ALLOWLIST[..COMPUTER_READING_SECTION_LEN] {
            assert!(!proxy_is_mutation_tool(&id, read), "{read} must read-pass");
        }
        // The semantic reads/narration are not mutations either.
        for non_mutation in ["computer_find", "computer_check", "computer_say"] {
            assert!(
                !proxy_is_mutation_tool(&id, non_mutation),
                "{non_mutation} must not be classed as a mutation"
            );
        }
        // All computer- tools (including reads and the semantic tools) are
        // blocked while the user holds control.
        assert!(
            holder_gate_refusal(&id, "computer_find", TakeoverHolderProbe::User).is_some(),
            "computer_find is also blocked while the user holds control"
        );
        assert!(
            holder_gate_refusal(&id, "computer_act", TakeoverHolderProbe::User).is_some(),
            "computer_act is refused while the user holds control"
        );
        assert!(
            holder_gate_refusal(&id, "computer_say", TakeoverHolderProbe::User).is_some(),
            "computer_say is refused while the user holds control"
        );
        assert!(
            holder_gate_refusal(&id, "bring_to_front", TakeoverHolderProbe::User).is_some(),
            "bring_to_front is refused while the user holds control"
        );
        // Normalized spellings classify like their canonical names.
        assert!(
            proxy_is_mutation_tool(&id, "Click"),
            "case variant of a mutation"
        );
        assert!(
            !proxy_is_mutation_tool(&id, "getScreenSize"),
            "camelCase read"
        );
        // Documented conservative superset over the gate list: desktop /
        // session acting tools the native gate exempts from post-read
        // still refuse while the user holds control.
        for superset in [
            "move_cursor",
            "bring_to_front",
            "set_agent_cursor_enabled",
            "start_session",
            "end_session",
        ] {
            assert!(proxy_is_mutation_tool(&id, superset), "{superset}");
        }
        // Non-allowlisted and non-computer names are never mutations here
        // (the call gate refuses them on its own rule).
        assert!(!proxy_is_mutation_tool(&id, "run_script"));
        assert!(!proxy_is_mutation_tool("github", "click"));
    }

    #[test]
    fn takeover_flag_probe_covers_missing_fresh_stale_and_malformed() {
        let home = holder_temp_home("probe");
        let now = 1_700_000_000_i64;

        // No flag: bot holds.
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now),
            TakeoverHolderProbe::Bot
        );

        // Fresh flag for this bot: user holds.
        write_takeover_flag_at(&home, HOLDER_BOT, now).expect("write flag");
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now),
            TakeoverHolderProbe::User
        );
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now + 60),
            TakeoverHolderProbe::User
        );
        // Crash-orphaned: older than the honoured age, the flag lapses.
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now + TAKEOVER_FLAG_MAX_AGE_SECS + 1),
            TakeoverHolderProbe::Bot
        );

        // Malformed content: unverifiable → Unknown (fail-closed).
        let flag = takeover_flag_path(&home, HOLDER_BOT);
        std::fs::write(&flag, "not-a-timestamp\n").expect("write garbage");
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now),
            TakeoverHolderProbe::Unknown
        );
        // A flag stamped for another bot must not apply here.
        std::fs::write(&flag, format!("{now}\nsome_other_bot\n")).expect("write foreign flag");
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now),
            TakeoverHolderProbe::Unknown
        );
        // Future-dated beyond skew: not server-written → Unknown.
        std::fs::write(&flag, format!("{}\n{HOLDER_BOT}\n", now + 100_000))
            .expect("write future flag");
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now),
            TakeoverHolderProbe::Unknown
        );

        // Hand-back clears; clearing twice still succeeds; probe is Bot.
        write_takeover_flag_at(&home, HOLDER_BOT, now).expect("rewrite flag");
        clear_takeover_flag(&home, HOLDER_BOT).expect("clear flag");
        clear_takeover_flag(&home, HOLDER_BOT).expect("clearing a missing flag is success");
        assert_eq!(
            probe_takeover_holder(&home, HOLDER_BOT, now),
            TakeoverHolderProbe::Bot
        );

        // Unsafe bot segments never resolve to a filesystem path.
        assert_eq!(
            probe_takeover_holder(&home, "../escape", now),
            TakeoverHolderProbe::Unknown
        );
        assert!(write_takeover_flag_at(&home, "../escape", now).is_err());

        let _ = std::fs::remove_dir_all(&home);
    }

    fn call_params(name: &str) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": { "name": name, "arguments": {} },
        })
    }

    /// A `computer_act` call carrying one coordinate click: enough for the
    /// planner to reach the driver, so a holder/park verdict is what decides
    /// the answer (an empty step list would be refused by the parser first).
    fn act_call(id: u64) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": "computer_act",
                "arguments": {
                    "window": { "pid": 7700, "window_id": 132144 },
                    "steps": [{ "verb": "wait", "wait_ms": 0 }]
                }
            },
        })
    }

    fn result_text(response: &Value) -> &str {
        response["result"]["content"][0]["text"]
            .as_str()
            .expect("result text")
    }

    #[tokio::test]
    async fn holder_user_blocks_all_calls_including_reads_and_unparks_on_clear() {
        let home = holder_temp_home("user");
        write_takeover_flag_at(&home, HOLDER_BOT, now_unix_secs()).expect("user flag");
        let mut handler = ComputerProxyHandler::new(server_id(), None)
            .with_takeover_flag_source(home.clone(), HOLDER_BOT)
            .with_takeover_park_timeout(Duration::from_millis(50));

        // Mutation, bring_to_front, and reads while the user holds: all refused, driver never started.
        for tool in ["computer_act", "computer_find", "computer_check"] {
            let refused = handler.handle(&call_params(tool)).await.expect("answers");
            assert_eq!(refused["result"]["isError"], true, "{tool}");
            let text = result_text(&refused);
            assert!(text.contains("user took control"), "{tool}: {text}");
            assert!(text.contains("not executed"), "{tool}: {text}");
            assert!(
                !handler.driver_started(),
                "refused {tool} must not spawn the driver"
            );
        }

        // Clearing the flag mid-park wakes the proxy and lets the call proceed.
        let home_bg = home.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            let _ = clear_takeover_flag(&home_bg, HOLDER_BOT);
        });
        let mut unpark_handler = ComputerProxyHandler::new(server_id(), None)
            .with_takeover_flag_source(home.clone(), HOLDER_BOT)
            .with_takeover_park_timeout(Duration::from_secs(2));
        let after_clear = unpark_handler.handle(&act_call(12)).await.expect("answers");
        let text = result_text(&after_clear);
        assert!(text.contains("computer driver unavailable"), "{text}");

        // A withheld diagnostic tool is refused *before* the holder gate: it
        // never parks on a takeover, because the model surface cannot see it.
        let mut hidden_handler = ComputerProxyHandler::new(server_id(), None)
            .with_takeover_flag_source(home.clone(), HOLDER_BOT);
        let refusal = hidden_handler
            .handle(&call_params("get_screen_size"))
            .await
            .expect("answers");
        assert_eq!(refusal["result"]["isError"], true);
        let text = result_text(&refusal);
        assert!(text.contains("not exposed to the model surface"), "{text}");
        assert!(!hidden_handler.driver_started(), "{text}");

        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn holder_bot_passes_mutations_to_the_driver_gate() {
        let home = holder_temp_home("bot");
        let mut handler = ComputerProxyHandler::new(server_id(), None)
            .with_takeover_flag_source(home.clone(), HOLDER_BOT);
        // No flag file: bot holds, the mutation passes the holder gate and
        // fails only at the (unconfigured) driver.
        let response = handler.handle(&act_call(13)).await.expect("answers");
        let text = result_text(&response);
        assert!(text.contains("computer driver unavailable"), "{text}");
        assert!(!text.contains("not executed"), "{text}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn unverifiable_holder_fails_closed_for_all_computer_tools() {
        let home = holder_temp_home("unknown");
        // Malformed flag → Unknown.
        let flag = takeover_flag_path(&home, HOLDER_BOT);
        std::fs::create_dir_all(flag.parent().expect("flag parent")).expect("flag dir");
        std::fs::write(&flag, "garbage\n").expect("malformed flag");
        let mut handler = ComputerProxyHandler::new(server_id(), None)
            .with_takeover_flag_source(home.clone(), HOLDER_BOT)
            .with_takeover_park_timeout(Duration::from_millis(50));

        for tool in ["computer_act", "computer_find", "computer_check"] {
            let refused = handler.handle(&call_params(tool)).await.expect("answers");
            assert_eq!(refused["result"]["isError"], true, "{tool}");
            let text = result_text(&refused);
            assert!(text.contains("could not verify"), "{tool}: {text}");
            assert!(text.contains("not executed"), "{tool}: {text}");
            assert!(
                !handler.driver_started(),
                "fail-closed refusal must not spawn the driver ({tool})"
            );
        }

        // No holder source wired at all is also Unknown, never a guess.
        let mut unwired = ComputerProxyHandler::new(server_id(), None);
        let refused = unwired
            .handle(&call_params("computer_act"))
            .await
            .expect("answers");
        let text = result_text(&refused);
        assert!(text.contains("could not verify"), "{text}");
        assert!(!unwired.driver_started());

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn structured_target_extracts_nested_batch_observation() {
        let batch_res = json!({
            "structuredContent": {
                "executed": 1,
                "observation": {
                    "pid": 7700,
                    "window_id": 132144
                }
            }
        });
        assert_eq!(structured_target(&batch_res), Some((7700, 132144)));
    }

    #[tokio::test]
    async fn computer_act_is_holder_gated_and_refuses_non_verbs_without_spawning() {
        let home = holder_temp_home("act");
        let id = server_id();
        assert!(proxy_is_mutation_tool(&id, "computer_act"));
        assert_eq!(proxy_call_refusal(&id, "computer_act"), None);

        // User holding control refuses computer_act before spawning.
        write_takeover_flag_at(&home, HOLDER_BOT, now_unix_secs()).expect("flag");
        let mut held = ComputerProxyHandler::new(id.clone(), None)
            .with_takeover_flag_source(home.clone(), HOLDER_BOT);
        let refused = held
            .handle(&json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "computer_act",
                    "arguments": { "steps": [{ "verb": "scroll", "direction": "down" }] }
                }
            }))
            .await
            .unwrap();
        assert_eq!(refused["result"]["isError"], true);
        assert!(result_text(&refused).contains("user took control"));
        assert!(!held.driver_started());

        // Even when Bot holds control, a step that names a driver verb the
        // typed planner does not know is refused before any spawn.
        clear_takeover_flag(&home, HOLDER_BOT).expect("clear");
        let mut handler =
            ComputerProxyHandler::new(id, None).with_takeover_flag_source(home.clone(), HOLDER_BOT);
        let bad = handler
            .handle(&json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "computer_act",
                    "arguments": { "steps": [{ "tool": "run_script", "args": {} }] }
                }
            }))
            .await
            .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        assert!(
            result_text(&bad).contains("unknown_verb"),
            "{}",
            result_text(&bad)
        );
        assert!(!handler.driver_started());

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn activity_stamp_roundtrip_and_bot_mismatch() {
        let home = holder_temp_home("activity");
        write_activity_stamp_at(&home, HOLDER_BOT, 1_700_000_000_123, Some(42), Some(9900))
            .expect("write stamp");
        let stamp = read_activity_stamp(&home, HOLDER_BOT).expect("read stamp");
        assert_eq!(
            stamp,
            ProxyActivityStamp {
                unix_ms: 1_700_000_000_123,
                pid: Some(42),
                window_id: Some(9900),
            }
        );

        assert_eq!(read_activity_stamp(&home, "other_bot"), None);
        assert_eq!(read_activity_stamp(&home, "../escape"), None);

        write_activity_stamp_at(&home, HOLDER_BOT, 1_700_000_000_456, Some(0), Some(0))
            .expect("zero target");
        let zeroed = read_activity_stamp(&home, HOLDER_BOT).expect("read zeroed");
        assert_eq!(zeroed.pid, None);
        assert_eq!(zeroed.window_id, None);

        clear_activity_stamp(&home, HOLDER_BOT);
        assert_eq!(read_activity_stamp(&home, HOLDER_BOT), None);

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn caption_stamp_format_streaming_and_finish() {
        let home = holder_temp_home("caption");
        let bot = "bot_captionstamp01";

        // Streaming caption (multi-line kept verbatim after the meta lines).
        write_caption_stamp_at(
            &home,
            bot,
            1_700_000_000_900,
            "Opening the app\nthen clicking Save",
        )
        .expect("write caption stamp");
        let content =
            std::fs::read_to_string(caption_stamp_path(&home, bot)).expect("caption stamp exists");
        let mut lines = content.lines();
        assert_eq!(lines.next(), Some("1700000000900"));
        assert_eq!(lines.next(), Some("1"));
        assert_eq!(lines.next(), Some("Opening the app"));
        assert_eq!(lines.next(), Some("then clicking Save"));
        assert_eq!(lines.next(), None);

        // Empty caption = finish: `streaming=0`, no text lines, still
        // overwrites the previous stamp atomically.
        write_caption_stamp_at(&home, bot, 1_700_000_001_000, "").expect("write finish stamp");
        let content =
            std::fs::read_to_string(caption_stamp_path(&home, bot)).expect("finish stamp exists");
        let mut lines = content.lines();
        assert_eq!(lines.next(), Some("1700000001000"));
        assert_eq!(lines.next(), Some("0"));
        assert_eq!(lines.next(), None);

        // The invoker writes through the handler-known home/bot pair.
        let mut transport = ProxyTransport {
            driver_config: None,
            driver: None,
            next_id: 1,
            holder_home: Some(home.clone()),
            holder_bot_id: Some(bot.to_string()),
            last_target: None,
        };
        let invoker = ProxyDriverInvoker {
            server_id: "computer-captionstamp",
            transport: &mut transport,
        };
        invoker.note_caption("via invoker");
        let content =
            std::fs::read_to_string(caption_stamp_path(&home, bot)).expect("invoker stamp exists");
        let mut lines = content.lines();
        assert!(lines.next().is_some_and(|s| s.parse::<u64>().is_ok()));
        assert_eq!(lines.next(), Some("1"));
        assert_eq!(lines.next(), Some("via invoker"));

        // An unsafe bot segment is refused like every other stamp write.
        assert!(write_caption_stamp_at(&home, "../escape", 1, "x").is_err());

        let _ = std::fs::remove_dir_all(&home);
    }
}
