//! Computer session manager: per-bot session records, the start/stop
//! lifecycle, takeover application, target binding, the boot sweep, and
//! DTO snapshot derivation (contract §1.6/§2/§3/§4).
//!
//! The manager owns no processes directly: direct-shim clone operations
//! go through `driver.rs` (the single C1 boundary), the lock lives in
//! `kumo_security::ComputerControl` (shared with `kumo-agent`), and every
//! transition is published as a persisted `ComputerSessionChanged` event.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kumo_agent::computer_gate::{ComputerAppKind as GateAppKind, ComputerControlPort};
use kumo_agent::AgentLoop;
use kumo_bots::BotManager;
use kumo_mcp::computer_registration::{computer_server_id, sweep_orphan_computer_daemons};
use kumo_mcp::McpManager;
use kumo_proto::{
    bound_computer_targets, ComputerAppKind, ComputerControlHolder, ComputerDriverStatus,
    ComputerDriverUnavailableReason, ComputerMode, ComputerSessionDto, ComputerSessionState,
    ComputerTakeoverAction, ComputerTakeoverResponse, ComputerTargetInfo, EventEnvelope, EventKind,
    McpServerStatus, UpdateBotRequest,
};
use kumo_security::ComputerControl;
use kumo_store::Db;
use tokio::sync::{broadcast, Mutex as TokioMutex};
use tracing::{info, warn};

use crate::computer::driver;
use crate::computer::frames::CachedFrame;
use crate::AppState;

/// How long without a successful driver call before a live session is
/// reported `Disconnected` (contract §5.2: frames/sessions never look live
/// past this age).
pub const COMPUTER_DISCONNECT_AFTER: Duration = Duration::from_secs(10);

/// A concurrent `start` that finds the session `Starting` (or a `stop`
/// still tearing the old clone down, see `SessionInner::stopping`)
/// polls every 25 ms for at most 4_000 rounds — ≈100 s total — and then
/// fails with `start timed out` instead of stealing the claim. Stealing
/// (bumping the generation and registering a second shim) was rejected:
/// both starts would race the same per-bot driver home / MCP server id,
/// and the loser's cleanup (`stop_clone` under that same id) could tear
/// down the winner's shim. Timing out preserves the single-owner
/// invariant; the caller can simply retry, and if the first start later
/// commits, the retry takes the idempotent `Ready` fast path.
pub const START_POLL_INTERVAL: Duration = Duration::from_millis(25);
pub const START_POLL_MAX_POLLS: u32 = 4_000;

/// Dependencies every session operation needs, borrowed from `AppState`.
pub struct SessionDeps<'a> {
    pub db: &'a Db,
    pub event_tx: &'a broadcast::Sender<kumo_proto::EventEnvelope>,
    pub mcp: &'a McpManager,
    pub bot_manager: &'a BotManager,
    pub agent: &'a AgentLoop,
}

/// Why `start` failed; the handler maps it to a 409 with this message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartFailure {
    pub message: String,
}

/// Success arm of [`ComputerSessionManager::ensure_computer_registered`]:
/// the clone is registered (or was already) and allowlisted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerRegistered {
    pub server_id: String,
    pub status: ComputerDriverStatus,
}

/// Failure arm of [`ComputerSessionManager::ensure_computer_registered`]:
/// carries exactly the driver status and client-facing message `start`
/// has always produced from Phase B, so the handler mapping is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerEnsureFailure {
    pub status: ComputerDriverStatus,
    pub message: String,
}

/// Why a target bind failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetBindError {
    /// Session is not started (409).
    NotStarted,
    /// Malformed or unknown target pair (400), message is client-facing.
    Invalid(String),
}

/// Outcome of a manager `stop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopOutcome {
    pub stopped: bool,
    pub session: ComputerSessionDto,
}

/// RFC3339 (UTC, second precision) for a `SystemTime`.
pub fn fmt_rfc3339(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (hh, mm, ss) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

pub fn now_rfc3339() -> String {
    fmt_rfc3339(SystemTime::now())
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Maximum narration tail kept per bot (in chars); the overlay only
/// needs the latest assistant text, never the whole turn.
pub const NARRATION_TAIL_MAX_CHARS: usize = 400;

/// Wire-facing snapshot of one bot's latest narration (assistant text
/// as streamed to chat clients), consumed by the overlay-state
/// endpoint. `turn_id` stays internal to the manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarrationSnapshot {
    pub text: String,
    pub at_unix_ms: i64,
    pub streaming: bool,
}

/// Internal per-bot narration record: the tail, its last-update time,
/// whether the turn is still streaming text, and the owning turn id
/// (a changed turn id on the next delta resets the tail so a new
/// turn's text never mixes with the previous turn's).
#[derive(Debug, Clone, PartialEq, Eq)]
struct NarrationRecord {
    text_tail: String,
    at_unix_ms: i64,
    streaming: bool,
    turn_id: String,
}

fn trim_tail_to_chars(s: &mut String, max_chars: usize) {
    let count = s.chars().count();
    if count <= max_chars {
        return;
    }
    let drop = count - max_chars;
    let byte_idx = s
        .char_indices()
        .nth(drop)
        .map(|(i, _)| i)
        .unwrap_or_else(|| s.len());
    s.drain(..byte_idx);
}

fn instant_to_rfc3339(t: Instant) -> String {
    let now_inst = Instant::now();
    let now_sys = SystemTime::now();
    let sys = if t <= now_inst {
        now_sys
            .checked_sub(now_inst.duration_since(t))
            .unwrap_or(UNIX_EPOCH)
    } else {
        now_sys
            .checked_add(t.duration_since(now_inst))
            .unwrap_or(now_sys)
    };
    fmt_rfc3339(sys)
}

fn age_of(t: Instant, now: Instant) -> Duration {
    if t <= now {
        now.duration_since(t)
    } else {
        Duration::ZERO
    }
}

/// Map the driver's `list_apps` `kind` string to the DTO app kind. Only
/// the driver's own data counts; anything unknown stays `Unknown`.
/// Pure `Disconnected` decision for the GET-time refresh: a `Ready`
/// session with a registered direct clone fires when the MCP shim
/// reports dead (`Error`/`Disconnected` row), or when the last
/// successful driver call is older than [`COMPUTER_DISCONNECT_AFTER`].
/// No liveness stamp means "never proven live" and never fires on age
/// alone — real `start`s stamp liveness on the healthy readiness probe
/// inside registration, so a stamp-less `Ready` session is a fabricated
/// one (tests), not a production state. In direct mode there is no
/// daemon handle to poll: `has_clone` is the registration-presence flag
/// and the MCP row status is the liveness signal. Extracted so the
/// transition is unit-testable without a fake shim process.
pub fn disconnected_should_fire(
    state: ComputerSessionState,
    has_clone: bool,
    mcp_dead: bool,
    last_driver_ok_at: Option<Instant>,
    now: Instant,
) -> bool {
    if state != ComputerSessionState::Ready || !has_clone {
        return false;
    }
    if mcp_dead {
        return true;
    }
    last_driver_ok_at
        .map(|t| age_of(t, now) > COMPUTER_DISCONNECT_AFTER)
        .unwrap_or(false)
}

/// Pure reverse decision for the GET-time refresh (AUDIT-LIFE #2): a
/// `Disconnected` session returns to `Ready` when its clone registration
/// is believed present (`has_clone`), the MCP shim row reports
/// `Connected`, and the last successful driver call is fresh (within
/// [`COMPUTER_DISCONNECT_AFTER`]). This is the warm-ensure heal path: a
/// successful warm registration stamps liveness and re-registers the
/// shim but deliberately never settles a session state
/// (`note_warm_registered` keeps `Disconnected`), so without this
/// reverse transition the card would keep saying "Bağlantı koptu" while
/// the tools already work again. No stamp never fires — liveness is
/// never fabricated. Extracted beside [`disconnected_should_fire`] so
/// the transition is unit-testable without a fake shim process.
pub fn ready_restore_should_fire(
    state: ComputerSessionState,
    has_clone: bool,
    mcp_connected: bool,
    last_driver_ok_at: Option<Instant>,
    now: Instant,
) -> bool {
    if state != ComputerSessionState::Disconnected || !has_clone || !mcp_connected {
        return false;
    }
    last_driver_ok_at
        .map(|t| age_of(t, now) <= COMPUTER_DISCONNECT_AFTER)
        .unwrap_or(false)
}

/// Driver status derived at snapshot time from registration +
/// allowlist evidence (the `resolve_status` pattern without a path
/// probe): a stale stored verdict (`Off`/`NotStarted` from before the
/// clone was warmed) must not keep reporting the driver missing when
/// the shim is in fact registered AND on this bot's allowlist. Both
/// facts are required — either alone proves nothing about this bot.
/// An already-available stored status (or missing evidence) passes
/// through untouched; the stored source/version ride along when the
/// derivation fires.
pub(crate) fn derived_driver_status(
    stored: &ComputerDriverStatus,
    registered: bool,
    allowlisted: bool,
) -> ComputerDriverStatus {
    if stored.available || !registered || !allowlisted {
        return stored.clone();
    }
    ComputerDriverStatus {
        available: true,
        reason: None,
        detail: None,
        ..stored.clone()
    }
}

#[cfg(test)]
pub fn app_kind_from_list_apps(kind: Option<&str>) -> ComputerAppKind {
    match kind {
        Some(k) if k.eq_ignore_ascii_case("uwp") => ComputerAppKind::Uwp,
        Some(k) if k.eq_ignore_ascii_case("desktop") => ComputerAppKind::Desktop,
        _ => ComputerAppKind::Unknown,
    }
}

/// One bot's in-memory session record.
pub(crate) struct SessionInner {
    pub bot_id: String,
    pub server_id: String,
    /// Stored base state. `BotDriving`/`UserDriving`/`BotWaiting` are
    /// derived at DTO time from holder/parked/turn activity, never stored.
    pub state: ComputerSessionState,
    pub state_since: String,
    pub driver: ComputerDriverStatus,
    /// Whether this session's direct MCP clone registration is believed
    /// present. Direct mode has no daemon handle: the shim child is owned
    /// by the `McpManager` scope, so this flag (set at start commit, taken
    /// by a claiming start / owning stop) is the in-memory record that a
    /// registration exists to tear down. Liveness itself is read from the
    /// MCP row status, never from this flag.
    pub clone_active: bool,
    pub target: Option<ComputerTargetInfo>,
    pub targets: Vec<ComputerTargetInfo>,
    pub frame: Option<CachedFrame>,
    /// Frame sequence counter; increments only on an accepted fresh
    /// capture (cache hits never bump it).
    pub seq: u64,
    /// Bumped by `stop` (and mode-off teardown). An in-flight `start`
    /// captures the generation when it claims `Starting`; if the value
    /// moved by commit time, a stop intervened and the start must discard
    /// its clone instead of resurrecting the session.
    pub start_generation: u64,
    /// Set by `stop` while it tears the taken clone down *outside* the
    /// lock (stop-clone / scope drop is a slow await and must not block
    /// GET/takeover/target). A concurrent `start` polls while this is set
    /// instead of claiming the session and registering a second shim into
    /// the middle of the teardown. Cleared by the owning `stop` when it
    /// re-locks to settle the final state.
    pub stopping: bool,
    /// Set by `stand_down_after_turn` when a turn finishes while the user
    /// holds control (`UserDriving`). Cleared (and the session stood down
    /// to `Off`) once the user hands control back with no active turn or
    /// parked calls.
    pub stand_down_on_hand_back: bool,
    /// Whether `emit_session_changed` has already announced `BotDriving`
    /// for the current active session window (avoids repeating SQLite
    /// event writes on consecutive tool calls in one turn).
    pub active_driving_announced: bool,
}

impl SessionInner {
    pub(crate) fn new(bot_id: &str) -> Self {
        Self {
            bot_id: bot_id.to_string(),
            server_id: computer_server_id(bot_id),
            state: ComputerSessionState::Off,
            state_since: now_rfc3339(),
            driver: ComputerDriverStatus {
                reason: Some(ComputerDriverUnavailableReason::NotStarted),
                ..Default::default()
            },
            clone_active: false,
            target: None,
            targets: Vec::new(),
            frame: None,
            seq: 0,
            start_generation: 0,
            stopping: false,
            stand_down_on_hand_back: false,
            active_driving_announced: false,
        }
    }

    fn set_state(&mut self, state: ComputerSessionState) {
        self.state = state;
        self.state_since = now_rfc3339();
    }

    pub(crate) fn is_started(&self) -> bool {
        self.clone_active
            && matches!(
                self.state,
                ComputerSessionState::Starting
                    | ComputerSessionState::Ready
                    | ComputerSessionState::Disconnected
            )
    }

    /// Record a successful warm registration (no explicit `start`):
    /// the driver fields and the registration-presence flag become
    /// truthful, but registration is NOT a session (contract §1.6) —
    /// the state is never settled to `Ready` here. The one exception
    /// retires a stale `NoDriver` verdict to `Off`: an available
    /// driver beside a `NoDriver` state would contradict itself in
    /// the same DTO.
    pub(crate) fn note_warm_registered(&mut self, server_id: String, status: ComputerDriverStatus) {
        self.driver = status;
        self.server_id = server_id;
        self.clone_active = true;
        if self.state == ComputerSessionState::NoDriver {
            self.set_state(ComputerSessionState::Off);
        }
    }

    /// Reverse `Disconnected` transition (AUDIT-LIFE #2): settle back
    /// to `Ready` when [`ready_restore_should_fire`] passes for the
    /// caller-supplied MCP/liveness evidence. Returns whether the state
    /// changed, so the snapshot path can emit the session event.
    /// `note_warm_registered` alone never does this (registration is
    /// not a session, §1.6) — only this GET-time refresh heals a
    /// `Disconnected` record whose warm ensure proved the shim live
    /// again. The frame stays cleared (the disconnect dropped it; a
    /// stale frame must never resurrect with the state).
    fn restore_ready_if_live(
        &mut self,
        mcp_connected: bool,
        last_driver_ok_at: Option<Instant>,
        now: Instant,
    ) -> bool {
        if ready_restore_should_fire(
            self.state,
            self.clone_active,
            mcp_connected,
            last_driver_ok_at,
            now,
        ) {
            self.set_state(ComputerSessionState::Ready);
            true
        } else {
            false
        }
    }

    pub(crate) fn frame_age_ms(&self, now: Instant) -> Option<u64> {
        self.frame
            .as_ref()
            .map(|f| age_of(f.captured_instant, now).as_millis() as u64)
    }

    fn dto_state(
        &self,
        holder: Option<ComputerControlHolder>,
        parked_calls: u32,
        turn_active: bool,
        pending_computer_approval: bool,
    ) -> ComputerSessionState {
        match self.state {
            ComputerSessionState::Starting if holder == Some(ComputerControlHolder::User) => {
                if parked_calls > 0 {
                    ComputerSessionState::BotWaiting
                } else {
                    ComputerSessionState::UserDriving
                }
            }
            ComputerSessionState::Ready
            | ComputerSessionState::BotDriving
            | ComputerSessionState::UserDriving
            | ComputerSessionState::BotWaiting
            | ComputerSessionState::ApprovalPending => {
                if holder == Some(ComputerControlHolder::User) {
                    if parked_calls > 0 {
                        ComputerSessionState::BotWaiting
                    } else {
                        ComputerSessionState::UserDriving
                    }
                } else if pending_computer_approval {
                    ComputerSessionState::ApprovalPending
                } else if turn_active {
                    ComputerSessionState::BotDriving
                } else {
                    ComputerSessionState::Ready
                }
            }
            other => other,
        }
    }

    pub(crate) fn to_dto(
        &self,
        mode: ComputerMode,
        control: Option<&ComputerControl>,
        turn_active: bool,
        now: Instant,
    ) -> ComputerSessionDto {
        self.to_dto_with_approval(mode, control, turn_active, false, now)
    }

    pub(crate) fn to_dto_with_approval(
        &self,
        mode: ComputerMode,
        control: Option<&ComputerControl>,
        turn_active: bool,
        pending_computer_approval: bool,
        now: Instant,
    ) -> ComputerSessionDto {
        // SEC-F4: an unwired control proves no holder — `holder` stays
        // `None` (neutral) instead of falling back to a fabricated
        // `Bot`. The driving-state derivation below keeps the same
        // fail-closed guard: unwired calls fail closed, so a turn flag
        // alone must not claim `BotDriving`; the session reports its
        // base state instead.
        let holder = control.map(|c| c.holder(&self.bot_id));
        let effective_turn_active = turn_active && control.is_some();
        let effective_pending_approval = pending_computer_approval && control.is_some();
        let parked_calls = control.map(|c| c.parked_calls(&self.bot_id)).unwrap_or(0);
        let needs_fresh_read = control
            .map(|c| c.needs_fresh_read(&self.bot_id))
            .unwrap_or(false);
        let holder_since = control
            .and_then(|c| c.holder_since(&self.bot_id))
            .map(instant_to_rfc3339);
        let liveness_age_ms = control
            .and_then(|c| c.last_driver_ok_at(&self.bot_id))
            .map(|t| age_of(t, now).as_millis() as u64);
        let last_action = control.and_then(|c| c.last_action(&self.bot_id));
        // Effective bound target: the agent gate's latest successful read
        // is the source of truth for "which window is being driven". The
        // gate writes only the shared lock's observation slot, so a DTO
        // that ignored it would report `target: None` (and every window
        // frame 204) for the whole agent flow. When the observation names
        // a different window than the stored bind, the observation wins;
        // its kind is `Unknown` here because the observation carries no
        // kind — `sync_target_in` persists the gate-ledger kind into the
        // stored bind on the snapshot/frame paths before this runs.
        let observed = control
            .and_then(|c| c.observation(&self.bot_id))
            .filter(|o| o.pid != 0 && o.window_id != 0)
            .map(|o| ComputerTargetInfo {
                pid: o.pid,
                window_id: o.window_id,
                app_name: None,
                app_kind: ComputerAppKind::Unknown,
                bound_at: now_rfc3339(),
            });
        let target = match (&observed, &self.target) {
            (Some(obs), Some(current))
                if (current.pid, current.window_id) == (obs.pid, obs.window_id) =>
            {
                Some(current.clone())
            }
            (Some(obs), _) => Some(obs.clone()),
            (None, current) => current.clone(),
        };
        let frame = self.frame.as_ref().map(|f| {
            let mut info = f.info.clone();
            info.age_ms = age_of(f.captured_instant, now).as_millis() as u64;
            info
        });
        ComputerSessionDto {
            bot_id: self.bot_id.clone(),
            server_id: self.server_id.clone(),
            state: self.dto_state(
                holder,
                parked_calls,
                effective_turn_active,
                effective_pending_approval,
            ),
            state_since: self.state_since.clone(),
            mode,
            driver: self.driver.clone(),
            target,
            targets: self.targets.clone(),
            holder,
            holder_since,
            parked_calls,
            needs_fresh_read,
            // Frozen-contract fields with no producer in this slice: the
            // agent loop exposes turn activity (a bool), not a paused turn
            // id, and the driver reports no session label. Both stay at
            // their defaults instead of inventing values (see proto docs).
            paused_turn_id: None,
            frame,
            liveness_age_ms,
            last_action,
            session_label: String::new(),
            // D4 stub: no VM producer in this slice; never fabricate one.
            vm: None,
        }
    }
}

/// Per-bot computer session records plus the shared control lock handle.
#[derive(Clone)]
pub struct ComputerSessionManager {
    sessions: Arc<StdMutex<HashMap<String, Arc<TokioMutex<SessionInner>>>>>,
    control: Option<Arc<ComputerControl>>,
    /// Optional agent-side adapter notified of target app-kind binds
    /// (C4's UWP gate reads the kind from there). Wired once at bootstrap
    /// via [`Self::set_shared_control`]; absent in tests/embeddings.
    shared_control: Arc<StdMutex<Option<Arc<kumo_agent::computer_gate::SharedComputerControl>>>>,
    /// Live computer-overlay child processes by bot id (`kumod
    /// computer-overlay`): spawned at real session start, killed by
    /// the single central site in `stop` right after `stop_clone`.
    /// The overlay also self-exits when its poll sees the session go
    /// away, so a missed kill can never leave a permanent orphan.
    overlay_processes: Arc<StdMutex<HashMap<String, std::process::Child>>>,
    /// Loopback API base handed to overlay children (`--api-base`).
    /// Wired once by kumod bootstrap; `None` in tests/embeddings,
    /// where overlay spawn is a no-op (today's behavior).
    overlay_api_base: Arc<StdMutex<Option<String>>>,
    /// Latest narration (streamed assistant text tail) per bot, fed by
    /// the broadcast tap in [`Self::spawn_narration_tap`]. In-memory
    /// only: a daemon restart loses it, and the overlay simply shows
    /// no narration until the next text delta lands.
    narrations: Arc<StdMutex<HashMap<String, NarrationRecord>>>,
    /// One-shot guard so the narration tap task is spawned at most
    /// once per manager instance, however often `build_router` runs.
    narration_tap_started: Arc<AtomicBool>,
}

/// Whether `exe` is the real `kumod` binary (the only process the
/// overlay spawn may re-exec with `computer-overlay` arguments).
/// Prevents spawning a test harness or an embedding binary that
/// happens to host this manager: an unrecognized executable simply
/// gets no overlay, which is exactly today's behavior.
// The overlay is only spawned on Windows, so this guard is unreachable
// (but still unit-tested) elsewhere.
#[cfg_attr(not(windows), allow(dead_code))]
fn overlay_exe_is_kumod(exe: &Path) -> bool {
    exe.file_stem().and_then(|stem| stem.to_str()) == Some("kumod")
}

impl ComputerSessionManager {
    pub fn new(control: Option<Arc<ComputerControl>>) -> Self {
        Self {
            sessions: Arc::new(StdMutex::new(HashMap::new())),
            control,
            shared_control: Arc::new(StdMutex::new(None)),
            overlay_processes: Arc::new(StdMutex::new(HashMap::new())),
            overlay_api_base: Arc::new(StdMutex::new(None)),
            narrations: Arc::new(StdMutex::new(HashMap::new())),
            narration_tap_started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Wire the agent gate's adapter over the SAME lock instance
    /// (contract §4.2 single-instance rule; called once by kumod).
    pub fn set_shared_control(
        &self,
        shared: Arc<kumo_agent::computer_gate::SharedComputerControl>,
    ) {
        let mut guard = self
            .shared_control
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(shared);
    }

    /// Wire the loopback API base handed to overlay children
    /// (`--api-base`). Called once by kumod bootstrap from the daemon
    /// bind opts; absent in tests/embeddings (spawn is then a no-op).
    pub fn set_overlay_api_base(&self, api_base: String) {
        let mut guard = self
            .overlay_api_base
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(api_base);
    }

    /// Spawn the per-bot overlay child (`kumod computer-overlay
    /// --bot-id <id> --api-base <url>`) unless one is already running
    /// for this bot. Best-effort by contract: every failure is a WARN
    /// and the session carries on without an overlay (today's
    /// behavior). Windows-only — the overlay entry point errors on
    /// other platforms, so spawning there would only spin processes.
    fn spawn_overlay(&self, bot_id: &str) {
        #[cfg(not(windows))]
        {
            let _ = bot_id;
        }
        #[cfg(windows)]
        {
            let api_base = {
                let guard = self
                    .overlay_api_base
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.clone()
            };
            let Some(api_base) = api_base else {
                return;
            };
            let exe = match std::env::current_exe() {
                Ok(exe) => exe,
                Err(err) => {
                    warn!(bot_id = %bot_id, error = %err, "could not resolve current exe for computer overlay spawn");
                    return;
                }
            };
            if !overlay_exe_is_kumod(&exe) {
                warn!(
                    bot_id = %bot_id,
                    exe = %exe.display(),
                    "skipping computer overlay spawn: executable is not kumod"
                );
                return;
            }
            // Hold the map lock across check + spawn + insert so two
            // racing starts (explicit start vs auto-activate) cannot
            // both pass the alive-check and double-spawn windows.
            // The spawn itself is a fast fork/exec; no await runs here.
            let mut guard = self
                .overlay_processes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let still_running = match guard.get_mut(bot_id) {
                Some(child) => matches!(child.try_wait(), Ok(None)),
                None => false,
            };
            if still_running {
                return;
            }
            guard.remove(bot_id);
            match std::process::Command::new(&exe)
                .arg("computer-overlay")
                .arg("--bot-id")
                .arg(bot_id)
                .arg("--api-base")
                .arg(&api_base)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .spawn()
            {
                Ok(child) => {
                    let pid = child.id();
                    kumo_mcp::computer_middleware::register_overlay_pid(pid);
                    info!(
                        bot_id = %bot_id,
                        pid,
                        "spawned computer overlay process"
                    );
                    guard.insert(bot_id.to_string(), child);
                }
                Err(err) => {
                    warn!(
                        bot_id = %bot_id,
                        error = %err,
                        "failed to spawn computer overlay; continuing without it"
                    );
                }
            }
        }
    }

    /// Kill (and reap) one bot's overlay child, if any. Called from
    /// the single central site in `stop` right after `stop_clone` —
    /// which every teardown path (explicit stop, mode-off PATCH,
    /// bot delete/archive via `teardown_computer_session`) funnels
    /// through — with the overlay's self-exit poll as the backup for
    /// paths that never reach `stop` (turn stand-down to `Off`,
    /// daemon-side session resets).
    fn kill_overlay(&self, bot_id: &str) {
        let mut child = {
            let mut guard = self
                .overlay_processes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(bot_id)
        };
        if let Some(child) = child.as_mut() {
            let pid = child.id();
            match child.try_wait() {
                Ok(Some(_)) => {}
                _ => {
                    if let Err(err) = child.kill() {
                        warn!(
                            bot_id = %bot_id,
                            error = %err,
                            "failed to kill computer overlay process"
                        );
                    }
                    let _ = child.wait();
                }
            }
            kumo_mcp::computer_middleware::unregister_overlay_pid(pid);
            info!(bot_id = %bot_id, pid, "stopped computer overlay process");
        }
    }

    fn notify_target_kind(&self, bot_id: &str, kind: ComputerAppKind) {
        let shared = {
            let guard = self
                .shared_control
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.clone()
        };
        if let Some(shared) = shared {
            shared.note_target_app_kind(bot_id, kind);
        }
    }

    fn notify_holder_changed(&self, bot_id: &str) {
        let shared = {
            let guard = self
                .shared_control
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.clone()
        };
        if let Some(shared) = shared {
            shared.notify_holder_changed(bot_id);
        }
    }

    /// The bound target's kind as the agent gate currently knows it
    /// (its ledger, fed by `list_apps` via [`Self::note_observation_target`]
    /// or by C4's gate-side callback). `None` when no shared adapter is
    /// wired (tests/embeddings).
    fn shared_target_kind(&self, bot_id: &str) -> Option<ComputerAppKind> {
        let guard = self
            .shared_control
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let shared = guard.as_ref()?;
        Some(match shared.target_app_kind(bot_id) {
            GateAppKind::Desktop => ComputerAppKind::Desktop,
            GateAppKind::Uwp => ComputerAppKind::Uwp,
            GateAppKind::Unknown => ComputerAppKind::Unknown,
        })
    }

    /// Persist the shared lock's latest observation as the bound target.
    /// Caller must hold the session lock. Returns the kind to notify the
    /// gate ledger about when the bind changed or the kind upgraded.
    ///
    /// Kind resolution: the gate ledger is a per-bot *scalar* — it
    /// carries no window identity — so its kind is trusted only for the
    /// window already stored as the target (`same`). For a different
    /// window the ledger is ignored entirely: applying the previous
    /// window's `Desktop` to a new `Uwp` window would fail open.
    /// Within the same window the more restrictive kind wins (`Uwp`
    /// over `Desktop` over `Unknown`, #9); a kindless observation never
    /// downgrades a known kind. With no stored target there is no
    /// same-window bind to trust the scalar against, so the kind stays
    /// `Unknown` until a same-window bind/`list_apps` kind lands.
    pub(crate) fn sync_target_in(&self, inner: &mut SessionInner) -> Option<ComputerAppKind> {
        let observation = self.control_ref()?.observation(&inner.bot_id)?;
        if observation.pid == 0 || observation.window_id == 0 {
            return None;
        }
        let current = inner.target.clone();
        let same = current
            .as_ref()
            .map(|t| (t.pid, t.window_id) == (observation.pid, observation.window_id))
            .unwrap_or(false);
        let kind = if same {
            // Same window only: merge ledger + stored, restrictive wins.
            let stored = current.as_ref().map(|t| t.app_kind).unwrap_or_default();
            let ledger = self.shared_target_kind(&inner.bot_id).unwrap_or_default();
            if stored == ComputerAppKind::Uwp || ledger == ComputerAppKind::Uwp {
                ComputerAppKind::Uwp
            } else if stored == ComputerAppKind::Desktop || ledger == ComputerAppKind::Desktop {
                ComputerAppKind::Desktop
            } else {
                ComputerAppKind::Unknown
            }
        } else {
            // Different (or no) stored window: the scalar ledger kind
            // belongs to some other window — never apply it here.
            ComputerAppKind::Unknown
        };
        let changed = !same
            || current
                .as_ref()
                .map(|t| t.app_kind != kind)
                .unwrap_or(false);
        if !changed {
            return None;
        }
        inner.target = Some(ComputerTargetInfo {
            pid: observation.pid,
            window_id: observation.window_id,
            app_name: if same {
                current.as_ref().and_then(|t| t.app_name.clone())
            } else {
                None
            },
            app_kind: kind,
            bound_at: if same {
                current
                    .as_ref()
                    .map(|t| t.bound_at.clone())
                    .unwrap_or_else(now_rfc3339)
            } else {
                now_rfc3339()
            },
        });
        Some(kind)
    }

    /// Public observation→target sync for the agent gate (C4): after a
    /// successful read lands in the shared lock (`note_observation`),
    /// this binds the reported window as the session target and
    /// notifies the ledger kind back (when the bind changed or the
    /// kind upgraded). Kind resolution follows [`Self::sync_target_in`]:
    /// the gate ledger is a per-bot scalar with no window identity, so
    /// it is applied only in the same window — the reported window is
    /// already the stored target — where it merges restrictively with
    /// the stored kind (a prior `list_apps` bind). For a different (or
    /// no) stored window the ledger is ignored entirely and the kind
    /// stays `Unknown` until a same-window bind/`list_apps` kind lands.
    /// Returns the bound target, if any. Never spawns anything and
    /// never touches the clone registration.
    pub async fn sync_target_from_observation(&self, bot_id: &str) -> Option<ComputerTargetInfo> {
        let arc = self.session_for(bot_id);
        let (notify_kind, target) = {
            let mut inner = arc.lock().await;
            let notify_kind = self.sync_target_in(&mut inner);
            (notify_kind, inner.target.clone())
        };
        if let Some(kind) = notify_kind {
            self.notify_target_kind(bot_id, kind);
        }
        target
    }

    pub fn control(&self) -> Option<Arc<ComputerControl>> {
        self.control.clone()
    }

    pub(crate) fn session_for(&self, bot_id: &str) -> Arc<TokioMutex<SessionInner>> {
        let mut guard = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .entry(bot_id.to_string())
            .or_insert_with(|| Arc::new(TokioMutex::new(SessionInner::new(bot_id))))
            .clone()
    }

    pub fn has_session(&self, bot_id: &str) -> bool {
        let guard = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.contains_key(bot_id)
    }

    /// Forget a bot's session record entirely (bot deleted), including
    /// its `ComputerControl` ledger entry (observation/holder/liveness),
    /// so no per-bot state outlives the bot.
    pub fn forget(&self, bot_id: &str) {
        {
            let mut guard = self
                .sessions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(bot_id);
        }
        {
            let mut guard = self
                .narrations
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(bot_id);
        }
        if let Some(control) = self.control_ref() {
            control.forget(bot_id);
        }
    }

    fn control_ref(&self) -> Option<&ComputerControl> {
        self.control.as_deref()
    }

    /// Note one successful driver call for liveness (also called by the
    /// agent gate after successful reads; see report contract points).
    pub fn note_driver_ok(&self, bot_id: &str) {
        if let Some(control) = self.control_ref() {
            control.note_driver_ok(bot_id);
        }
    }

    /// Record one streamed assistant-text delta for the overlay's
    /// narration line. A delta whose `turn_id` differs from the stored
    /// record resets the tail first (turn start: the previous turn's
    /// text must never mix into the new turn's narration). The tail is
    /// trimmed to the last [`NARRATION_TAIL_MAX_CHARS`] chars and the
    /// record is marked streaming until the turn/tool boundary in
    /// [`Self::finish_narration`].
    pub fn note_narration(&self, bot_id: &str, turn_id: &str, delta: &str) {
        if delta.is_empty() {
            return;
        }
        let mut guard = self
            .narrations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let record = guard
            .entry(bot_id.to_string())
            .or_insert_with(|| NarrationRecord {
                text_tail: String::new(),
                at_unix_ms: 0,
                streaming: false,
                turn_id: String::new(),
            });
        if record.turn_id != turn_id {
            record.text_tail.clear();
            record.turn_id = turn_id.to_string();
        }
        record.text_tail.push_str(delta);
        trim_tail_to_chars(&mut record.text_tail, NARRATION_TAIL_MAX_CHARS);
        record.streaming = true;
        record.at_unix_ms = now_unix_ms();
    }

    /// Mark a bot's narration as no longer streaming (tool-call
    /// boundary or turn end). The tail and its timestamp are kept so
    /// the overlay can still show the last text with
    /// `streaming: false`. No record is created when none exists.
    pub fn finish_narration(&self, bot_id: &str) {
        let mut guard = self
            .narrations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(record) = guard.get_mut(bot_id) {
            record.streaming = false;
        }
    }

    /// Replace whatever narration a bot currently shows with one
    /// batch-step caption (the overlay's step narration for a batch
    /// of computer tool calls). Unlike [`Self::note_narration`] this
    /// REPLACES the tail instead of appending: each caption is a
    /// complete step description, so the previous caption must not
    /// mix into it. The stored `turn_id` is deliberately left
    /// untouched, so the next streamed delta still resets the tail
    /// when its turn changes (see `note_narration`). An empty caption
    /// falls back to [`Self::finish_narration`]: streaming stops and
    /// the last text is kept.
    pub fn note_caption(&self, bot_id: &str, caption: &str) {
        if caption.is_empty() {
            self.finish_narration(bot_id);
            return;
        }
        let mut guard = self
            .narrations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let record = guard
            .entry(bot_id.to_string())
            .or_insert_with(|| NarrationRecord {
                text_tail: String::new(),
                at_unix_ms: 0,
                streaming: false,
                turn_id: String::new(),
            });
        record.text_tail = caption.to_string();
        trim_tail_to_chars(&mut record.text_tail, NARRATION_TAIL_MAX_CHARS);
        record.streaming = true;
        record.at_unix_ms = now_unix_ms();
    }

    /// The bot's latest narration snapshot, if any text was ever
    /// recorded for it.
    pub fn narration_for(&self, bot_id: &str) -> Option<NarrationSnapshot> {
        let guard = self
            .narrations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.get(bot_id).map(|record| NarrationSnapshot {
            text: record.text_tail.clone(),
            at_unix_ms: record.at_unix_ms,
            streaming: record.streaming,
        })
    }

    /// Fold one broadcast event into the narration records. Only
    /// assistant text deltas count as narration (tool-call text never
    /// does); a tool-call start is the in-turn boundary that ends the
    /// current text segment, and turn completed/cancelled/error end
    /// streaming for good. Everything else is ignored.
    pub fn note_event(&self, ev: &EventEnvelope) {
        let Some(bot_id) = ev.bot_id.as_deref() else {
            return;
        };
        match &ev.kind {
            EventKind::TextDelta { turn_id, delta } => {
                self.note_narration(bot_id, turn_id, delta);
            }
            EventKind::ToolCallStart { .. }
            | EventKind::TurnCompleted { .. }
            | EventKind::TurnCancelled { .. }
            | EventKind::TurnError { .. } => {
                self.finish_narration(bot_id);
            }
            _ => {}
        }
    }

    /// Spawn the single server-side broadcast tap that feeds
    /// [`Self::note_event`]: subscribes to the shared event broadcast
    /// (the same `event_tx` the agent loop emits on and WS clients
    /// consume) and folds every event into the narration records, so
    /// narration is tracked whether or not any WS client is connected.
    /// Idempotent per manager instance; a no-op outside a Tokio
    /// runtime (the flag is reset so a later in-runtime call can retry).
    pub fn spawn_narration_tap(&self, event_tx: &broadcast::Sender<EventEnvelope>) {
        if self.narration_tap_started.swap(true, Ordering::SeqCst) {
            return;
        }
        if tokio::runtime::Handle::try_current().is_err() {
            self.narration_tap_started.store(false, Ordering::SeqCst);
            return;
        }
        let mut rx = event_tx.subscribe();
        let manager = self.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => manager.note_event(&ev),
                    // Ephemeral text deltas dropped under lag are lost;
                    // the next delta re-marks streaming and refreshes
                    // the tail, so no recovery path is needed here.
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    /// Bind the window a successful driver read just reported (first
    /// observation wins; later reads re-bind when the window changes).
    /// Also records liveness. Never spawns anything.
    pub async fn note_observation_target(
        &self,
        bot_id: &str,
        pid: u32,
        window_id: i64,
        app_kind: ComputerAppKind,
    ) {
        if pid == 0 || window_id == 0 {
            return;
        }
        let arc = self.session_for(bot_id);
        let mut inner = arc.lock().await;
        let same = inner
            .target
            .as_ref()
            .map(|t| (t.pid, t.window_id) == (pid, window_id))
            .unwrap_or(false);
        // First observation binds; a later read of the same window
        // upgrades the kind toward the more restrictive one (`Uwp`
        // always wins over `Desktop`/`Unknown`, #9 — a `Desktop` record
        // must never mask a later `Uwp` classification of the same
        // window), while `Unknown`/less-restrictive re-reads never
        // downgrade a known kind. A new window re-binds outright.
        let changed = if same {
            let stored = inner
                .target
                .as_ref()
                .map(|t| t.app_kind)
                .unwrap_or_default();
            let upgraded = match (stored, app_kind) {
                (ComputerAppKind::Uwp, _) => None,
                (_, ComputerAppKind::Uwp) => Some(ComputerAppKind::Uwp),
                (ComputerAppKind::Unknown, ComputerAppKind::Desktop) => {
                    Some(ComputerAppKind::Desktop)
                }
                _ => None,
            };
            match upgraded {
                Some(kind) => {
                    if let Some(target) = inner.target.as_mut() {
                        target.app_kind = kind;
                    }
                    true
                }
                None => false,
            }
        } else {
            inner.target = Some(ComputerTargetInfo {
                pid,
                window_id,
                app_name: None,
                app_kind,
                bound_at: now_rfc3339(),
            });
            true
        };
        drop(inner);
        if changed {
            self.notify_target_kind(bot_id, app_kind);
        }
        self.note_driver_ok(bot_id);
    }

    fn apply_external_stamp_target(
        &self,
        bot_id: &str,
        inner: &mut SessionInner,
        stamp: &kumo_mcp::proxy::ProxyActivityStamp,
    ) -> Option<ComputerAppKind> {
        self.note_driver_ok(bot_id);
        let (Some(pid), Some(window_id)) = (stamp.pid, stamp.window_id) else {
            return None;
        };
        let same = inner
            .target
            .as_ref()
            .map(|t| (t.pid, t.window_id) == (pid, window_id))
            .unwrap_or(false);
        if same {
            return None;
        }
        inner.target = Some(ComputerTargetInfo {
            pid,
            window_id,
            app_name: None,
            app_kind: ComputerAppKind::Unknown,
            bound_at: now_rfc3339(),
        });
        Some(ComputerAppKind::Unknown)
    }

    pub(crate) async fn sync_external_activity_for_frame(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
    ) {
        let Some(stamp) = read_fresh_activity_stamp(deps.db, bot_id).await else {
            return;
        };
        let arc = self.session_for(bot_id);
        let notify_kind = {
            let mut inner = arc.lock().await;
            self.apply_external_stamp_target(bot_id, &mut inner, &stamp)
        };
        if let Some(kind) = notify_kind {
            self.notify_target_kind(bot_id, kind);
        }
    }

    async fn sync_external_activity_inner(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        inner: &mut SessionInner,
    ) -> (bool, Option<ComputerAppKind>, bool, bool) {
        let Some(stamp) = read_fresh_activity_stamp(deps.db, bot_id).await else {
            return (false, None, false, false);
        };
        let notify_kind = self.apply_external_stamp_target(bot_id, inner, &stamp);
        let transitioned = if matches!(mode, ComputerMode::Computer)
            && !inner.stopping
            && inner.clone_active
            && inner.driver.available
            && matches!(
                inner.state,
                ComputerSessionState::Off
                    | ComputerSessionState::Stopped
                    | ComputerSessionState::Disconnected
            ) {
            inner.stand_down_on_hand_back = false;
            inner.set_state(ComputerSessionState::Ready);
            true
        } else {
            false
        };
        let should_spawn_overlay = matches!(mode, ComputerMode::Computer)
            && !inner.stopping
            && (transitioned || inner.state == ComputerSessionState::Ready);
        (transitioned, notify_kind, true, should_spawn_overlay)
    }

    /// Sync liveness, target binding, and warm-session activation from the
    /// external relay proxy's `activity.stamp` file.
    #[allow(dead_code)]
    pub(crate) async fn sync_external_activity(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        inner: &mut SessionInner,
    ) -> bool {
        let (transitioned, notify_kind, _, should_spawn_overlay) = self
            .sync_external_activity_inner(deps, bot_id, mode, inner)
            .await;
        if let Some(kind) = notify_kind {
            self.notify_target_kind(bot_id, kind);
        }
        if should_spawn_overlay {
            self.spawn_overlay(bot_id);
        }
        transitioned
    }

    /// Heal `driver`/`clone_active` from live MCP registration + bot allowlist
    /// before deriving state or checking external activity.
    async fn heal_driver_registration_in(
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        inner: &mut SessionInner,
    ) {
        if !matches!(mode, ComputerMode::Computer)
            || (inner.driver.available && inner.clone_active)
            || inner.state == ComputerSessionState::Starting
            || inner.stopping
        {
            return;
        }
        let registered = matches!(
            deps.mcp.get_server(&inner.server_id).await,
            Some(summary)
                if !matches!(
                    summary.status,
                    McpServerStatus::Error | McpServerStatus::Disconnected
                )
        );
        if !registered {
            return;
        }
        let allowlisted = deps
            .bot_manager
            .get_bot(bot_id)
            .await
            .ok()
            .flatten()
            .is_some_and(|bot| {
                bot.computer
                    .mcp_servers
                    .iter()
                    .any(|id| id == &inner.server_id)
            });
        if !allowlisted {
            return;
        }
        let derived = derived_driver_status(&inner.driver, registered, allowlisted);
        if derived.available {
            inner.driver = derived;
            inner.clone_active = true;
            if inner.state == ComputerSessionState::NoDriver {
                inner.set_state(ComputerSessionState::Off);
            }
        }
    }

    /// GET-time snapshot. Applies the server-side `Disconnected`
    /// transition (MCP error status, or last successful driver call older
    /// than [`COMPUTER_DISCONNECT_AFTER`]) and emits the event for it.
    /// There is no background refresh: the stored state is corrected here.
    pub async fn snapshot(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
    ) -> ComputerSessionDto {
        let pending_computer_approval = if self.control.is_some() {
            has_pending_computer_approval(deps.db, bot_id, mode).await
        } else {
            false
        };
        let arc = self.session_for(bot_id);
        let (dto, transitioned, notify_kind, should_spawn_overlay) = {
            let mut inner = arc.lock().await;
            // Bind the agent gate's latest observation before deriving
            // the DTO, so `target`/`app_kind` track the driven window
            // even when no explicit target bind ever happened.
            let obs_notify_kind = self.sync_target_in(&mut inner);
            // Heal driver registration + `clone_active` BEFORE syncing
            // external activity so a warm/booted proxy session activates
            // on the very first snapshot.
            Self::heal_driver_registration_in(deps, bot_id, mode, &mut inner).await;
            let (ext_transitioned, ext_notify_kind, fresh_stamp, should_spawn_overlay) = self
                .sync_external_activity_inner(deps, bot_id, mode, &mut inner)
                .await;
            let notify_kind = ext_notify_kind.or(obs_notify_kind);
            let mut transitioned = self
                .refresh_disconnected_at_with_stamp(deps, &mut inner, Instant::now(), fresh_stamp)
                .await;
            transitioned |= ext_transitioned;
            let turn_active = deps.agent.is_turn_active(bot_id) || fresh_stamp;
            let dto = inner.to_dto_with_approval(
                mode,
                self.control_ref(),
                turn_active,
                pending_computer_approval,
                Instant::now(),
            );
            if dto.state != ComputerSessionState::BotDriving {
                inner.active_driving_announced = false;
            }
            (dto, transitioned, notify_kind, should_spawn_overlay)
        };
        if let Some(kind) = notify_kind {
            self.notify_target_kind(bot_id, kind);
        }
        if should_spawn_overlay {
            self.spawn_overlay(bot_id);
        }
        if transitioned {
            emit_session_changed(deps, &dto).await;
        }
        dto
    }

    #[allow(dead_code)]
    async fn refresh_disconnected(&self, deps: &SessionDeps<'_>, inner: &mut SessionInner) -> bool {
        self.refresh_disconnected_at(deps, inner, Instant::now())
            .await
    }

    async fn refresh_disconnected_at(
        &self,
        deps: &SessionDeps<'_>,
        inner: &mut SessionInner,
        now: Instant,
    ) -> bool {
        self.refresh_disconnected_at_with_stamp(deps, inner, now, false)
            .await
    }

    async fn refresh_disconnected_at_with_stamp(
        &self,
        deps: &SessionDeps<'_>,
        inner: &mut SessionInner,
        now: Instant,
        known_fresh_stamp: bool,
    ) -> bool {
        // AUDIT-LIFE #2 reverse transition: a warm ensure that revived
        // the shim stamps fresh liveness but leaves the state
        // `Disconnected` (registration is not a session) — heal it back
        // to `Ready` here when the clone is `Connected` again and the
        // liveness stamp is fresh, so the card stops reporting a dead
        // connection while the tools work.
        if inner.state == ComputerSessionState::Disconnected {
            let mcp_connected = matches!(
                deps.mcp.get_server(&inner.server_id).await,
                Some(summary) if summary.status == McpServerStatus::Connected
            );
            let last_ok = self
                .control_ref()
                .and_then(|c| c.last_driver_ok_at(&inner.bot_id));
            return inner.restore_ready_if_live(mcp_connected, last_ok, now);
        }
        if inner.state != ComputerSessionState::Ready || !inner.clone_active {
            return false;
        }
        let mcp_dead = match deps.mcp.get_server(&inner.server_id).await {
            Some(summary) => matches!(
                summary.status,
                McpServerStatus::Error | McpServerStatus::Disconnected
            ),
            None => false,
        };
        let user_holds_control = self
            .control_ref()
            .map(|c| c.holder(&inner.bot_id) == ComputerControlHolder::User)
            .unwrap_or(false);
        let turn_active = deps.agent.is_turn_active(&inner.bot_id);
        let parked_calls = self
            .control_ref()
            .map(|c| c.parked_calls(&inner.bot_id))
            .unwrap_or(0);
        let has_fresh_stamp = known_fresh_stamp
            || (!user_holds_control
                && !turn_active
                && parked_calls == 0
                && read_fresh_activity_stamp(deps.db, &inner.bot_id)
                    .await
                    .is_some());
        let last_ok = if user_holds_control || turn_active || parked_calls > 0 || has_fresh_stamp {
            None
        } else {
            self.control_ref()
                .and_then(|c| c.last_driver_ok_at(&inner.bot_id))
        };
        let stale =
            disconnected_should_fire(inner.state, inner.clone_active, mcp_dead, last_ok, now);
        if stale {
            inner.set_state(ComputerSessionState::Disconnected);
            inner.frame = None;
            inner.active_driving_announced = false;
            true
        } else {
            false
        }
    }

    /// Auto-activate a bot's computer session on first computer tool use:
    /// fast-path warms `Off`/`Stopped`/`Disconnected` clones back to
    /// `Ready` with zero shim kill/respawn when the clone is live; falls
    /// back to `start` when cold.
    pub async fn activate_for_bot(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        home: Option<&Path>,
    ) -> Result<ComputerSessionDto, StartFailure> {
        validate_computer_mode(mode)?;
        let arc = self.session_for(bot_id);
        let fast_result = {
            let mut inner = arc.lock().await;
            if !inner.stopping && inner.clone_active && inner.driver.available {
                let mcp_alive = matches!(
                    deps.mcp.get_server(&inner.server_id).await,
                    Some(s)
                        if !matches!(
                            s.status,
                            McpServerStatus::Error | McpServerStatus::Disconnected
                        )
                );
                if mcp_alive {
                    inner.stand_down_on_hand_back = false;
                    self.note_driver_ok(bot_id);
                    let state_changed = inner.state != ComputerSessionState::Ready;
                    if state_changed {
                        inner.set_state(ComputerSessionState::Ready);
                    }
                    let dto = inner.to_dto(
                        mode,
                        self.control_ref(),
                        deps.agent.is_turn_active(bot_id),
                        Instant::now(),
                    );
                    let should_emit = state_changed
                        || (dto.state == ComputerSessionState::BotDriving
                            && !inner.active_driving_announced);
                    if dto.state == ComputerSessionState::BotDriving {
                        inner.active_driving_announced = true;
                    }
                    Some((dto, should_emit))
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some((dto, should_emit)) = fast_result {
            if should_emit {
                emit_session_changed(deps, &dto).await;
            }
            // Real (warm) session start: the overlay panel belongs on
            // screen. Spawn is deduped + best-effort (no-op without a
            // wired api-base / non-kumod exe / non-Windows).
            self.spawn_overlay(bot_id);
            return Ok(dto);
        }
        self.start(deps, bot_id, mode, home).await
    }

    /// Stand down an active computer session when a turn finishes, keeping
    /// the warm clone registered (`clone_active` stays untouched). If the
    /// user currently holds control (`UserDriving`), defers stand-down until
    /// `hand_back` so `Ajana geri ver` and `✕` remain visible.
    pub async fn stand_down_after_turn(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
    ) {
        if let Some(home) = resolve_db_home(deps.db).await {
            kumo_mcp::proxy::clear_activity_stamp(&home, bot_id);
        }
        let turn_active = deps.agent.is_turn_active(bot_id);
        let parked_calls = self
            .control_ref()
            .map(|c| c.parked_calls(bot_id))
            .unwrap_or(0);
        let arc = self.session_for(bot_id);
        let dto = {
            let mut inner = arc.lock().await;
            inner.active_driving_announced = false;
            if !matches!(
                inner.state,
                ComputerSessionState::Ready
                    | ComputerSessionState::Starting
                    | ComputerSessionState::Disconnected
            ) {
                return;
            }
            if self.control_ref().map(|c| c.holder(bot_id)) == Some(ComputerControlHolder::User) {
                inner.stand_down_on_hand_back = true;
                inner.to_dto(mode, self.control_ref(), turn_active, Instant::now())
            } else if turn_active || parked_calls > 0 {
                return;
            } else {
                inner.stand_down_on_hand_back = false;
                inner.frame = None;
                inner.set_state(ComputerSessionState::Off);
                inner.to_dto(mode, self.control_ref(), false, Instant::now())
            }
        };
        emit_session_changed(deps, &dto).await;
    }

    /// `POST .../start` body. Idempotent: a live session is returned
    /// untouched (no respawn, no second allowlist write).
    ///
    /// Lock discipline: the session lock is held only for short state
    /// reads/commits. The long work (old-clone teardown, clone
    /// registration — whose readiness probe runs through the live direct
    /// shim — allowlist DB write) runs unlocked between claiming
    /// `Starting` and committing `Ready`, so GET/stop/takeover/target
    /// stay responsive while a start is in flight. A `stop` during the
    /// unlocked window bumps `start_generation`; the commit then
    /// discards the freshly registered clone instead of resurrecting
    /// a stopped session. A second concurrent `start` that finds
    /// `Starting` waits (polls) and then re-evaluates the settled state.
    /// If a stop intervenes during that wait the outcome is
    /// race-dependent (documented, not hidden): while the session is
    /// still observed as `Starting` under the stop-bumped generation,
    /// the waiter reports cancelled (generation mismatch); but if the
    /// stop has already settled (`Stopped`/`Off`/`NoDriver`, `stopping`
    /// cleared) before the waiter's next poll, the `Starting` branch —
    /// and its generation check — is never reached, so the waiter
    /// re-evaluates the settled state, takes a fresh claim under the
    /// current generation, and proceeds to register. Callers that need a
    /// deterministic verdict after racing a stop should retry `start`
    /// once they observe the settled/cancelled outcome. The wait is
    /// bounded (≈100 s, [`START_POLL_MAX_POLLS`] ×
    /// [`START_POLL_INTERVAL`]); on expiry it fails `start timed out`
    /// rather than stealing the claim — see the constants for why.
    /// (Honest scope, #4: Phase B/C, the generation-discard commit and
    /// this poll timeout are NOT exercised by any unit test — reaching
    /// them needs a fake cua-driver direct-shim fixture, which does not
    /// exist; the tests below pin only the lock-free state derivations.)
    pub async fn start(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        home: Option<&Path>,
    ) -> Result<ComputerSessionDto, StartFailure> {
        // Defensive mode gate (the handler rejects these first with the
        // HTTP wording; the manager stays fail-closed for direct callers).
        validate_computer_mode(mode)?;

        let arc = self.session_for(bot_id);

        // Phase A (short lock): claim `Starting`, or take the idempotent
        // fast path, or wait out a concurrent start.
        let mut waited: u32 = 0;
        let mut wait_generation: Option<u64> = None;
        let (had_clone, generation) = loop {
            let mut inner = arc.lock().await;
            // Direct mode has no daemon liveness poll: a `Ready` session
            // is only already-up while its MCP row is present and not
            // dead (`Error`/`Disconnected` — the same signal the GET-time
            // refresh uses). A missing row is not live either, so a dead
            // or vanished shim falls through to a fresh claim below.
            let already_up = if inner.state == ComputerSessionState::Ready && inner.clone_active {
                matches!(
                    deps.mcp.get_server(&inner.server_id).await,
                    Some(summary)
                        if !matches!(
                            summary.status,
                            McpServerStatus::Error | McpServerStatus::Disconnected
                        )
                )
            } else {
                false
            };
            if already_up {
                let dto = inner.to_dto(
                    mode,
                    self.control_ref(),
                    deps.agent.is_turn_active(bot_id),
                    Instant::now(),
                );
                drop(inner);
                // Idempotent start of an already-live session is still
                // a real start for overlay purposes (it may be the
                // first start since the overlay exited / never ran).
                self.spawn_overlay(bot_id);
                return Ok(dto);
            }
            // A `stop` is tearing the old clone down outside the lock:
            // poll like `Starting` (below) instead of claiming the
            // session mid-teardown and racing its scope drop.
            if inner.stopping {
                if waited >= START_POLL_MAX_POLLS {
                    drop(inner);
                    return Err(StartFailure {
                        message: "start timed out".to_string(),
                    });
                }
                drop(inner);
                waited += 1;
                tokio::time::sleep(START_POLL_INTERVAL).await;
                continue;
            }
            if inner.state == ComputerSessionState::Starting {
                // ≈100 s ceiling (4_000 × 25 ms, see START_POLL_MAX_POLLS):
                // on expiry fail with `start timed out` — never fall
                // through and steal the `Starting` claim with the same
                // generation, which would register a second shim racing
                // the first under the same server id. Generation check
                // below applies only while still observed `Starting`:
                // a stop that already settled exits this branch on the
                // next poll and the waiter re-evaluates the settled
                // state (fresh claim + register) — race-dependent vs. the
                // cancelled outcome here; see the `start` doc.
                if waited >= START_POLL_MAX_POLLS {
                    drop(inner);
                    return Err(StartFailure {
                        message: "start timed out".to_string(),
                    });
                }
                match wait_generation {
                    None => wait_generation = Some(inner.start_generation),
                    Some(g) if g != inner.start_generation => {
                        drop(inner);
                        return Err(StartFailure {
                            message: "start cancelled: session was stopped".to_string(),
                        });
                    }
                    _ => {}
                }
                drop(inner);
                waited += 1;
                tokio::time::sleep(START_POLL_INTERVAL).await;
                continue;
            }
            let had_clone = inner.clone_active;
            inner.clone_active = false;
            inner.set_state(ComputerSessionState::Starting);
            let generation = inner.start_generation;
            break (had_clone, generation);
        };

        // Phase B (no lock): tear down the previous clone (scope drop
        // kills its shim), resolve the driver, register the clone —
        // registration itself probes the live direct shim — allowlist it.
        if had_clone {
            driver::stop_clone(deps.mcp, bot_id).await;
        }

        // Resolve → register → allowlist, via the shared lazy-ensure
        // core (the same code the PATCH warm-up and turn bootstrap
        // call). `Some(generation)` keeps Phase B's in-flight status
        // publish; every failure status/message is the core's, verbatim,
        // so the 409 mapping below is unchanged.
        let registered = match self
            .ensure_computer_registered(deps, bot_id, home, Some(generation))
            .await
        {
            Ok(registered) => registered,
            Err(failure) => {
                return Err(self
                    .fail_start(
                        &arc,
                        deps,
                        mode,
                        generation,
                        failure.status,
                        failure.message,
                    )
                    .await);
            }
        };
        let ComputerRegistered { server_id, status } = registered;

        // Phase C (short lock): commit only if no stop intervened.
        let dto = {
            let mut inner = arc.lock().await;
            if inner.start_generation != generation || inner.state != ComputerSessionState::Starting
            {
                None
            } else {
                inner.driver = status;
                inner.server_id = server_id;
                inner.clone_active = true;
                inner.stand_down_on_hand_back = false;
                inner.set_state(ComputerSessionState::Ready);
                Some(inner.to_dto(
                    mode,
                    self.control_ref(),
                    deps.agent.is_turn_active(bot_id),
                    Instant::now(),
                ))
            }
        };
        let Some(dto) = dto else {
            // Stopped while starting: discard the clone we just brought
            // up (scope drop kills its shim); the stop already published
            // the settled state.
            driver::stop_clone(deps.mcp, bot_id).await;
            return Err(StartFailure {
                message: "start cancelled: session was stopped".to_string(),
            });
        };
        self.note_driver_ok(bot_id);
        emit_session_changed(deps, &dto).await;
        // Phase C committed `Ready` (the cancelled-start arm above
        // returns earlier): this is the real session start, so the
        // overlay panel spawns here. Best-effort — a spawn failure
        // only warns and the session runs overlay-less as before.
        self.spawn_overlay(bot_id);
        Ok(dto)
    }

    /// Lazy-ensure the bot's computer clone registration (resolve →
    /// register → allowlist), idempotent. This is the single Phase B
    /// core shared by `start` (which owns the session claim/commit
    /// around it) and by the warm-up paths that must make the computer
    /// tools exist without a session lifecycle of their own: the
    /// mode-switch PATCH spawn and a future turn bootstrap.
    ///
    /// Semantics, exactly as `start`'s Phase B has always behaved:
    /// - driver resolution is fail-closed (`MissingBinary` /
    ///   unsupported version / no data home → [`ComputerEnsureFailure`]
    ///   with the same status and message `start` maps to its 409);
    /// - registration is the direct-shim audit in `kumo-mcp`
    ///   (`AlreadyRegistered` when a healthy clone is merely
    ///   re-ensured: same id, no respawn);
    /// - the allowlist write is the per-bot-locked, append-once
    ///   `write_computer_allowlist_id` rule, fail-closed outside
    ///   `Computer`/`Vm` modes (the registered clone is removed again
    ///   when the write refuses).
    ///
    /// The whole resolve → register → allowlist sequence runs under the
    /// per-bot clone lock (the browser ensure's lock), so a PATCH
    /// warm-up racing a `start` for the same bot serializes instead of
    /// double-registering one sham id; unrelated bots stay parallel.
    ///
    /// Session-state discipline: this never claims or settles a session.
    /// With `start_generation = Some(gen)` (only `start` passes it) the
    /// resolved driver status is published for GET readers exactly as
    /// Phase B always did (generation-guarded, `Starting` only). Warm
    /// calls (`None`) update the session record's driver fields on
    /// success ([`SessionInner::note_warm_registered`]) — registering
    /// a clone is not starting a session (§1.6: only explicit `start`
    /// commits `Ready`, so the state stays `Off`), but the DTO's
    /// driver must not keep reporting the stale `NotStarted` default
    /// beside a live registration; liveness is likewise stamped after
    /// a successful registration probe, as in `start`.
    pub async fn ensure_computer_registered(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        home: Option<&Path>,
        start_generation: Option<u64>,
    ) -> Result<ComputerRegistered, ComputerEnsureFailure> {
        let lock = crate::handlers::clone_lock_for(bot_id);
        let _guard = lock.lock_owned().await;

        let Some(home) = home else {
            let status = ComputerDriverStatus {
                available: false,
                reason: Some(ComputerDriverUnavailableReason::MissingBinary),
                detail: Some("driver data home is unknown (in-memory database)".to_string()),
                ..Default::default()
            };
            return Err(ComputerEnsureFailure {
                message: format!(
                    "driver unavailable: {}",
                    driver::reason_token(ComputerDriverUnavailableReason::MissingBinary)
                ),
                status,
            });
        };

        let (resolution, mut status) = driver::resolve_status(home);
        if !status.available {
            let reason = status
                .reason
                .unwrap_or(ComputerDriverUnavailableReason::MissingBinary);
            let message =
                unavailable_message(reason, status.version.as_deref(), status.detail.as_deref());
            return Err(ComputerEnsureFailure { status, message });
        }
        if let Some(generation) = start_generation {
            let arc = self.session_for(bot_id);
            Self::publish_start_status(&arc, generation, &status).await;
        }

        let driver_path = resolution.path.clone().unwrap_or_default();

        // Register the direct MCP shim, then allowlist its id
        // (contract §1.2). Direct mode has no separate spawn/probe step:
        // registration spawns the one `mcp --direct` child (owned by the
        // manager scope) and its readiness verdict is the allowed
        // `get_screen_size` call through that live shim — a `NotReady`
        // outcome guarantees the clone was removed again, so there is
        // nothing to tear down on this arm.
        let outcome = driver::ensure_clone(deps.mcp, bot_id, home, &driver_path).await;
        let server_id = match outcome.server_id() {
            Some(server_id) => server_id.to_string(),
            None => {
                let detail = match &outcome {
                    kumo_mcp::computer_registration::ComputerCloneOutcome::NotReady { detail } => {
                        detail.clone()
                    }
                    _ => String::new(),
                };
                status.available = false;
                // Preserve the old standalone-probe verdict split: a
                // driver answering with its incompatibility sentence is
                // `Incompatible`, every other registration failure is a
                // handshake failure (the old clone-failure arm).
                let lowered = detail.to_ascii_lowercase();
                let reason =
                    if lowered.contains("incompatible") || lowered.contains("does not match") {
                        ComputerDriverUnavailableReason::Incompatible
                    } else {
                        ComputerDriverUnavailableReason::HandshakeFailed
                    };
                status.reason = Some(reason);
                status.detail = Some(detail.clone());
                let message = if reason == ComputerDriverUnavailableReason::Incompatible {
                    unavailable_message(reason, status.version.as_deref(), Some(&detail))
                } else {
                    format!(
                        "driver unavailable: {}: {}",
                        driver::reason_token(reason),
                        detail
                    )
                };
                return Err(ComputerEnsureFailure { status, message });
            }
        };
        // Liveness: registration's readiness probe is a successful
        // driver call; stamp it now so the GET-time `Disconnected` age
        // check has a baseline even before the first agent read or
        // frame lands (the `start` commit stamps again, as before).
        self.note_driver_ok(bot_id);

        if let Err(err) = write_computer_allowlist_id_unlocked(deps, bot_id, &server_id).await {
            warn!(bot_id = %bot_id, error = %err, "could not allowlist the computer driver server");
            status.available = false;
            status.reason = Some(ComputerDriverUnavailableReason::HandshakeFailed);
            status.detail = Some(err);
            driver::stop_clone(deps.mcp, bot_id).await;
            return Err(ComputerEnsureFailure {
                status,
                message: "could not allowlist the driver server".to_string(),
            });
        }

        // Warm success: make the session record's driver fields
        // truthful without claiming a session (see the doc above).
        // An in-flight explicit start owns the record in that window,
        // so the warm update yields to `Starting`/`stopping` there.
        if start_generation.is_none() {
            let arc = self.session_for(bot_id);
            let mut inner = arc.lock().await;
            if inner.state != ComputerSessionState::Starting && !inner.stopping {
                inner.note_warm_registered(server_id.clone(), status.clone());
            }
        }

        Ok(ComputerRegistered { server_id, status })
    }

    /// Publish the in-flight start's driver status for GET readers
    /// (short lock; no-op when a stop already settled the session).
    async fn publish_start_status(
        arc: &Arc<TokioMutex<SessionInner>>,
        generation: u64,
        status: &ComputerDriverStatus,
    ) {
        let mut inner = arc.lock().await;
        if inner.start_generation == generation && inner.state == ComputerSessionState::Starting {
            inner.driver = status.clone();
        }
    }

    /// Settle a failed start into `NoDriver` (short lock + emit) unless a
    /// stop already settled the session, in which case the stop's state
    /// wins and only the error travels back. Callers do their own clone
    /// cleanup unlocked before calling this.
    async fn fail_start(
        &self,
        arc: &Arc<TokioMutex<SessionInner>>,
        deps: &SessionDeps<'_>,
        mode: ComputerMode,
        generation: u64,
        status: ComputerDriverStatus,
        message: String,
    ) -> StartFailure {
        let dto = {
            let mut inner = arc.lock().await;
            if inner.start_generation == generation && inner.state == ComputerSessionState::Starting
            {
                inner.driver = status;
                inner.set_state(ComputerSessionState::NoDriver);
                Some(inner.to_dto(mode, self.control_ref(), false, Instant::now()))
            } else {
                None
            }
        };
        if let Some(dto) = dto {
            emit_session_changed(deps, &dto).await;
            StartFailure { message }
        } else {
            StartFailure {
                message: "start cancelled: session was stopped".to_string(),
            }
        }
    }

    /// `POST .../stop` body (and the mode-off teardown with
    /// `for_mode_off = true`, which lands on `Off` instead of `Stopped`).
    /// Idempotent: stopping an already-stopped session reports
    /// `stopped: false`.
    pub async fn stop(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        for_mode_off: bool,
    ) -> StopOutcome {
        let arc = self.session_for(bot_id);
        // Phase 1 (short lock): cancel any in-flight start and take the
        // clone registration out. The slow teardown (stop-clone / scope
        // drop) runs unlocked below (#5) — holding the lock across that
        // await blocked GET/takeover/target for its whole duration.
        // `stopping` marks the unlocked window so `start` polls instead
        // of claiming the session mid-teardown (see `start`).
        let (had_clone, generation, was_active, previous) = {
            let mut inner = arc.lock().await;
            // Cancel any in-flight start: its commit checks this
            // generation and discards its clone instead of resurrecting
            // the session.
            inner.start_generation += 1;
            let generation = inner.start_generation;
            // AUDIT-LIFE #6: a warm-only registration can exist in the
            // MCP manager while this record's `clone_active` is false
            // (the record was forgotten/recreated, or the warm ensure
            // yielded to an in-flight start and never stamped the
            // record). Trusting `clone_active` alone made mode-off
            // PATCHes and bot deletes return without ever stopping
            // that shim — leaking its process and, on complete delete,
            // blocking the profile-dir removal. Registration presence
            // is therefore part of teardown ownership too.
            let shim_registered = deps.mcp.get_server(&inner.server_id).await.is_some();
            let mut was_active = inner.clone_active
                || matches!(
                    inner.state,
                    ComputerSessionState::Starting
                        | ComputerSessionState::Ready
                        | ComputerSessionState::Disconnected
                );
            if shim_registered {
                was_active = true;
            }
            if was_active {
                if let Some(control) = self.control_ref() {
                    control.stop(bot_id);
                }
                self.notify_holder_changed(bot_id);
            }
            let had_clone = inner.clone_active;
            inner.clone_active = false;
            inner.stand_down_on_hand_back = false;
            inner.active_driving_announced = false;
            inner.frame = None;
            let previous = inner.state;
            if had_clone || shim_registered {
                // Teardown owner: state settles in phase 3, after the
                // old shim is actually down.
                inner.stopping = true;
            }
            (
                had_clone || shim_registered,
                generation,
                was_active,
                previous,
            )
        };

        // AUDIT-LIFE #6 (one-line pattern): stop the shim
        // unconditionally and idempotently BEFORE the `had_clone`
        // branch — `stop_clone` on an absent registration is a cheap
        // map-miss, and no teardown path (explicit stop, mode-off
        // PATCH, bot delete via `teardown_computer_session`) may ever
        // again skip it because the session record failed to mirror
        // the registration. When this stop owns the teardown,
        // `stopping` (set above) keeps a concurrent `start` polling
        // instead of re-registering into the middle of the removal.
        driver::stop_clone(deps.mcp, bot_id).await;

        // Computer overlay: the ONE central kill site. Every teardown
        // funnels through this `stop` — explicit POST stop, mode-off /
        // Browser PATCH and bot delete/archive via
        // `teardown_computer_session` (`for_mode_off = true`) — and
        // this point sits before BOTH return paths below (the inline
        // `!had_clone` settle and Phase 3), so no path can skip it.
        // Paths that never reach `stop` (turn stand-down to `Off`,
        // boot sweep) are covered by the overlay's self-exit poll.
        self.kill_overlay(bot_id);

        // SEC-D (V-SECD minor #3): stop returns the holder to `Bot`
        // (`control.stop` in phase 1), so clear the relay takeover flag
        // here — this single site covers both settle paths below (the
        // inline `!had_clone` return and phase 3), including the
        // mode-off/bot-delete teardown, which also lands here. Without
        // it a leftover flag would make the proxy refuse mutations for
        // up to its honoured-age lapse after a restart, even though the
        // server holder is `Bot` again. Best-effort like hand-back: a
        // failed clear only warns, leaving the proxy refusing mutations
        // (the safe direction) until the flag lapses.
        if let Err(err) =
            sync_takeover_flag(deps.db, bot_id, ComputerTakeoverAction::HandBack).await
        {
            warn!(
                bot_id = %bot_id, error = %err,
                "takeover flag clear failed on stop; relay proxy keeps refusing mutations until the flag lapses"
            );
        }
        if let Some(home) = resolve_db_home(deps.db).await {
            kumo_mcp::proxy::clear_activity_stamp(&home, bot_id);
        }

        // No clone to tear down (never started, already stopped, or a
        // concurrent stop is the teardown owner): settle inline under
        // the (re-taken) short lock. A concurrent owner's `stopping`
        // flag is left untouched — it clears it in its own phase 3.
        if !had_clone {
            let mut inner = arc.lock().await;
            inner.frame = None;
            // Generation guard (same pattern as phase 3's
            // `settled_here`): if a new `start` committed `Ready`
            // between the phase-1 bump and this re-lock, its generation
            // has moved on — settle nothing here, or the inline stop
            // would flip the live session to `Stopped` while its shim
            // keeps running (leaked). Only the DTO is returned.
            let settled_here = inner.start_generation == generation;
            if settled_here {
                inner.stand_down_on_hand_back = false;
                // An explicit stop must not erase a `NoDriver` verdict:
                // that state carries the unavailable reason the UI
                // shows, and nothing was running to stop. Only the
                // mode-off teardown lands on `Off`.
                let next = stop_next_state(for_mode_off, inner.state);
                if next != inner.state {
                    inner.set_state(next);
                }
            }
            let transitioned = settled_here && previous != inner.state;
            let dto = inner.to_dto(
                mode,
                self.control_ref(),
                deps.agent.is_turn_active(bot_id),
                Instant::now(),
            );
            drop(inner);
            if settled_here && (was_active || transitioned) {
                emit_session_changed(deps, &dto).await;
            }
            return StopOutcome {
                stopped: was_active,
                session: dto,
            };
        }

        // Phase 2 already ran above (the unconditional pre-branch
        // `stop_clone`): dropping the registration drops its scope,
        // which kills the direct shim.

        // Phase 3 (short lock): clear `stopping` and settle the state,
        // unless a later stop already settled it (generation moved —
        // that stop emitted; never overwrite its verdict with ours).
        let (dto, settled_here) = {
            let mut inner = arc.lock().await;
            inner.stopping = false;
            inner.frame = None;
            let settled_here = inner.start_generation == generation;
            if settled_here {
                inner.stand_down_on_hand_back = false;
                let next = stop_next_state(for_mode_off, previous);
                if next != inner.state {
                    inner.set_state(next);
                }
            }
            let dto = inner.to_dto(
                mode,
                self.control_ref(),
                deps.agent.is_turn_active(bot_id),
                Instant::now(),
            );
            (dto, settled_here)
        };
        if settled_here && (was_active || previous != dto.state) {
            emit_session_changed(deps, &dto).await;
        }
        StopOutcome {
            stopped: was_active,
            session: dto,
        }
    }

    /// `POST .../takeover` body. Fail-closed when no control is wired or
    /// the driver/session is unavailable (409 at the handler).
    pub async fn apply_takeover(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        action: ComputerTakeoverAction,
        request_id: &str,
    ) -> Result<ComputerTakeoverResponse, String> {
        let Some(control) = self.control.clone() else {
            return Err("computer control is not wired in this build".to_string());
        };
        let fresh_stamp = read_fresh_activity_stamp(deps.db, bot_id).await.is_some();
        let turn_active = deps.agent.is_turn_active(bot_id);
        {
            let arc = self.session_for(bot_id);
            let mut inner = arc.lock().await;
            if inner.stopping {
                return Err("session is stopping".to_string());
            }
            if matches!(action, ComputerTakeoverAction::Take)
                && matches!(mode, ComputerMode::Computer)
            {
                Self::heal_driver_registration_in(deps, bot_id, mode, &mut inner).await;
                if (turn_active || fresh_stamp)
                    && matches!(
                        inner.state,
                        ComputerSessionState::Off
                            | ComputerSessionState::Stopped
                            | ComputerSessionState::Disconnected
                            | ComputerSessionState::NoDriver
                    )
                {
                    inner.stand_down_on_hand_back = false;
                    inner.driver.available = true;
                    inner.driver.reason = None;
                    inner.set_state(ComputerSessionState::Ready);
                }
            }
            if inner.state == ComputerSessionState::NoDriver || !inner.driver.available {
                let reason = inner
                    .driver
                    .reason
                    .unwrap_or(ComputerDriverUnavailableReason::NotStarted);
                return Err(format!(
                    "driver unavailable: {}",
                    driver::reason_token(reason)
                ));
            }
            match inner.state {
                ComputerSessionState::Off | ComputerSessionState::Stopped => {
                    return Err("driver unavailable: not_started".to_string());
                }
                ComputerSessionState::Disconnected => {
                    return Err("driver unavailable: disconnected".to_string());
                }
                _ => {}
            }
        }

        // SEC-D write-first gate for `take` (V-SECD major #1): the relay
        // proxy probes the takeover flag file and reads a MISSING flag as
        // `Bot` (see `kumo_mcp::proxy::probe_takeover_holder`), so the
        // flag must land BEFORE the holder flips to `User`. If the write
        // fails (unknown data home, unwritable flag) the takeover is NOT
        // applied: `control.take` is never reached, the holder stays
        // `Bot`, `request_id` is not consumed, and the error surfaces as
        // the handler's 409 — a retry with the same `request_id` can
        // still succeed. This also runs on replay: the holder is already
        // `User`, and rewriting the flag before reporting the
        // replayed/no-op success repairs a transient earlier write
        // failure instead of leaving the proxy fail-open (missing flag
        // reads `Bot`) for the whole takeover.
        if matches!(action, ComputerTakeoverAction::Take) {
            sync_takeover_flag(deps.db, bot_id, action).await?;
        }

        let change = match action {
            ComputerTakeoverAction::Take => control.take(bot_id, request_id),
            ComputerTakeoverAction::HandBack => control.hand_back(bot_id, request_id),
        };
        if change.applied {
            self.notify_holder_changed(bot_id);
            info!(
                bot_id = %bot_id, holder = ?change.holder, request_id = %request_id,
                "computer control changed"
            );
            if matches!(action, ComputerTakeoverAction::HandBack) {
                deps.agent.push_system_update(
                    bot_id,
                    "<system-update type=\"computer\">control returned; re-read state before acting</system-update>",
                );
            }
        }
        // Hand-back flag clearing stays best-effort AFTER the apply
        // (applied and replay alike, so a replay retries a previously
        // failed clear): a failure leaves the flag in place and the proxy
        // keeps refusing mutations — the safe direction — until a retry,
        // a later take → hand-back cycle, or the flag's honoured-age
        // lapse. Take has no post-apply sync: its write already gated
        // the apply above.
        let mut stood_down_to_off = false;
        if matches!(action, ComputerTakeoverAction::HandBack) && (change.applied || change.replayed)
        {
            if let Err(err) = sync_takeover_flag(deps.db, bot_id, action).await {
                warn!(
                    bot_id = %bot_id, error = %err,
                    "takeover flag clear failed after hand-back; relay proxy keeps refusing mutations until a retry clears the flag or it lapses"
                );
            }
            let transitioned = {
                let arc = self.session_for(bot_id);
                let mut inner = arc.lock().await;
                let active_ext = read_fresh_activity_stamp(deps.db, bot_id).await.is_some();
                if inner.stand_down_on_hand_back
                    && !deps.agent.is_turn_active(bot_id)
                    && !active_ext
                    && control.parked_calls(bot_id) == 0
                {
                    let was_not_off = inner.state != ComputerSessionState::Off;
                    inner.stand_down_on_hand_back = false;
                    inner.active_driving_announced = false;
                    inner.frame = None;
                    inner.set_state(ComputerSessionState::Off);
                    was_not_off
                } else {
                    false
                }
            };
            if transitioned {
                stood_down_to_off = true;
                if let Some(home) = resolve_db_home(deps.db).await {
                    kumo_mcp::proxy::clear_activity_stamp(&home, bot_id);
                }
            }
        }
        let dto = self.snapshot(deps, bot_id, mode).await;
        if change.applied || stood_down_to_off {
            emit_session_changed(deps, &dto).await;
        }
        Ok(ComputerTakeoverResponse {
            applied: change.applied,
            replayed: change.replayed,
            session: dto,
        })
    }

    /// `POST .../target` body: bind the chosen window. In the standard
    /// tier `targets` is empty (discovery is the driver's), so any
    /// well-formed pair binds; when candidates exist the pair must be one.
    pub async fn bind_target(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        mode: ComputerMode,
        pid: u32,
        window_id: i64,
    ) -> Result<ComputerSessionDto, TargetBindError> {
        if pid == 0 || window_id == 0 {
            return Err(TargetBindError::Invalid(
                "pid/window_id missing or not in targets".to_string(),
            ));
        }
        let arc = self.session_for(bot_id);
        let (dto, changed, bound_kind) = {
            let mut inner = arc.lock().await;
            if !inner.is_started() {
                return Err(TargetBindError::NotStarted);
            }
            if !inner.targets.is_empty()
                && !inner
                    .targets
                    .iter()
                    .any(|t| t.pid == pid && t.window_id == window_id)
            {
                return Err(TargetBindError::Invalid(
                    "pid/window_id missing or not in targets".to_string(),
                ));
            }
            let same = inner
                .target
                .as_ref()
                .map(|t| t.pid == pid && t.window_id == window_id)
                .unwrap_or(false);
            let mut changed = false;
            let mut bound_kind = ComputerAppKind::Unknown;
            if !same {
                let app_kind = inner
                    .targets
                    .iter()
                    .find(|t| t.pid == pid && t.window_id == window_id)
                    .map(|t| t.app_kind)
                    .unwrap_or(ComputerAppKind::Unknown);
                bound_kind = app_kind;
                inner.target = Some(ComputerTargetInfo {
                    pid,
                    window_id,
                    app_name: None,
                    app_kind,
                    bound_at: now_rfc3339(),
                });
                changed = true;
            } else {
                // Same window: restrictive merge like
                // `note_observation_target` — `targets` kind can only
                // upgrade the stored kind (`Uwp` always wins over
                // `Desktop`/`Unknown`, `Desktop` over `Unknown`); a
                // kindless/less-restrictive candidate never downgrades.
                // An upgrade is a change: `bound_kind` notifies the
                // ledger below, exactly like a fresh bind.
                let stored = inner
                    .target
                    .as_ref()
                    .map(|t| t.app_kind)
                    .unwrap_or_default();
                let incoming = inner
                    .targets
                    .iter()
                    .find(|t| t.pid == pid && t.window_id == window_id)
                    .map(|t| t.app_kind)
                    .unwrap_or_default();
                let upgraded = match (stored, incoming) {
                    (ComputerAppKind::Uwp, _) => None,
                    (_, ComputerAppKind::Uwp) => Some(ComputerAppKind::Uwp),
                    (ComputerAppKind::Unknown, ComputerAppKind::Desktop) => {
                        Some(ComputerAppKind::Desktop)
                    }
                    _ => None,
                };
                if let Some(kind) = upgraded {
                    if let Some(target) = inner.target.as_mut() {
                        target.app_kind = kind;
                    }
                    bound_kind = kind;
                    changed = true;
                }
            }
            let dto = inner.to_dto(
                mode,
                self.control_ref(),
                deps.agent.is_turn_active(bot_id),
                Instant::now(),
            );
            (dto, changed, bound_kind)
        };
        if changed {
            self.notify_target_kind(bot_id, bound_kind);
            emit_session_changed(deps, &dto).await;
        }
        Ok(dto)
    }

    /// Replace the candidate list (bounded to five). Wave 2 standard tier
    /// keeps it empty; the bounded tier (O-8) feeds it from discovery.
    pub async fn set_targets(&self, bot_id: &str, targets: Vec<ComputerTargetInfo>) {
        let arc = self.session_for(bot_id);
        let mut inner = arc.lock().await;
        inner.targets = bound_computer_targets(targets);
    }

    pub(crate) async fn session_ids(&self) -> Vec<String> {
        let guard = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.keys().cloned().collect()
    }
}

/// Settled state after a `stop`: mode-off teardown lands on `Off`; an
/// explicit stop preserves a `NoDriver` verdict (it carries the
/// unavailable reason and nothing was running); everything else lands
/// on `Stopped`.
fn stop_next_state(for_mode_off: bool, previous: ComputerSessionState) -> ComputerSessionState {
    if for_mode_off {
        ComputerSessionState::Off
    } else if previous == ComputerSessionState::NoDriver {
        ComputerSessionState::NoDriver
    } else {
        ComputerSessionState::Stopped
    }
}

fn unavailable_message(
    reason: ComputerDriverUnavailableReason,
    version: Option<&str>,
    detail: Option<&str>,
) -> String {
    match reason {
        ComputerDriverUnavailableReason::Incompatible => {
            let detail = detail.unwrap_or_default().trim();
            if detail.is_empty() {
                "incompatible driver".to_string()
            } else {
                format!("incompatible driver: {detail}")
            }
        }
        ComputerDriverUnavailableReason::UnsupportedVersion => {
            let version = version.unwrap_or_default().trim();
            if version.is_empty() {
                format!("driver unavailable: {}", driver::reason_token(reason))
            } else {
                format!("driver unavailable: unsupported version {version}")
            }
        }
        other => format!("driver unavailable: {}", driver::reason_token(other)),
    }
}

/// Persist `bot_id`'s computer allowlist entry for `server_id`:
/// per-bot lock, re-read, append only when absent (idempotent — an
/// already-listed id writes nothing). Fail-closed unless the mode is
/// `Computer` or `Vm` (#7: `Off` too, not only `Browser`): the computer
/// driver surface exists only in those modes, so a start that reaches
/// this helper in `Off`/`Browser` mode is a bug and must surface as
/// the start's 409, never as a silent success with no allowlist entry.
///
/// Test-only surface: production ensures hold the per-bot clone lock
/// across register → allowlist and call the `_unlocked` body directly;
/// this locking wrapper exists for the handler unit tests that pin the
/// lock + fail-closed semantics in isolation.
#[cfg(test)]
pub async fn write_computer_allowlist_id(
    deps: &SessionDeps<'_>,
    bot_id: &str,
    server_id: &str,
) -> Result<(), String> {
    let lock = crate::handlers::clone_lock_for(bot_id);
    let _guard = lock.lock_owned().await;
    write_computer_allowlist_id_unlocked(deps, bot_id, server_id).await
}

/// `write_computer_allowlist_id` body without the per-bot lock, for
/// callers that already hold [`crate::handlers::clone_lock_for`] across
/// the whole ensure (register → allowlist) so a concurrent ensure for
/// the same bot cannot interleave between the two steps.
async fn write_computer_allowlist_id_unlocked(
    deps: &SessionDeps<'_>,
    bot_id: &str,
    server_id: &str,
) -> Result<(), String> {
    let bot = deps
        .bot_manager
        .get_bot(bot_id)
        .await
        .map_err(|err| format!("could not allowlist the driver server: {err}"))?
        .ok_or_else(|| "could not allowlist the driver server: bot not found".to_string())?;
    if !matches!(bot.computer.mode, ComputerMode::Computer) {
        return Err(if matches!(bot.computer.mode, ComputerMode::Vm) {
            "VM supervisor is not provisioned yet; refusing to drive host desktop".to_string()
        } else {
            format!(
                "could not allowlist the driver server: computer mode is {:?}",
                bot.computer.mode
            )
            .to_ascii_lowercase()
        });
    }
    if bot.computer.mcp_servers.iter().any(|id| id == server_id) {
        return Ok(());
    }
    let mut computer = bot.computer.clone();
    computer.mcp_servers.push(server_id.to_string());
    deps.bot_manager
        .update_bot(
            bot_id,
            UpdateBotRequest {
                computer: Some(computer),
                ..Default::default()
            },
        )
        .await
        .map_err(|err| format!("could not allowlist the driver server: {err}"))?;
    Ok(())
}

/// SEC-D relay holder flag sync: `take` writes, `hand_back`/stop clear
/// the takeover flag the BOOT-RELAY proxy probes before forwarding
/// mutations (`kumo_mcp::proxy`). The flag path is defined once in
/// `kumo-mcp` ([`kumo_mcp::proxy::takeover_flag_path`]); this side only
/// resolves the same daemon data home the handlers derive from SQLite's
/// main database file (`resolve_data_home`'s derivation, repeated off
/// `deps.db` because this layer has no `AppState` handle).
///
/// Honest failure semantics (V-SECD major #1 — the old "missing flag
/// probes `Unknown`, mutations stay fail-closed" claim was wrong: a
/// missing flag probes `Bot`, so a failed take-write used to leave the
/// proxy fail-OPEN while the server holder was already `User`):
/// - `Take`: returns `Err` when the home cannot be resolved or the
///   write fails. `apply_takeover` propagates it BEFORE calling
///   `control.take`, so a failed write means no takeover at all.
/// - `HandBack` (and the stop clear): the caller treats `Err` as
///   best-effort and only warns — a leftover flag keeps the proxy
///   refusing mutations, which is the safe direction.
///
/// Replay/no-op `take` calls re-run this sync (see `apply_takeover`),
/// so a transient failure is retried instead of persisting for the
/// whole takeover; replayed `hand_back` calls re-run the clear.
fn validate_computer_mode(mode: ComputerMode) -> Result<(), StartFailure> {
    match mode {
        ComputerMode::Off => Err(StartFailure {
            message: "computer mode is off".to_string(),
        }),
        ComputerMode::Browser => Err(StartFailure {
            message: "computer mode is browser; the computer driver is not available in this mode"
                .to_string(),
        }),
        ComputerMode::Computer => Ok(()),
        ComputerMode::Vm => Err(StartFailure {
            message: "VM supervisor is not provisioned yet; refusing to drive host desktop"
                .to_string(),
        }),
    }
}

fn activity_stamp_is_fresh(stamp_unix_ms: u64, now_unix_ms: u64) -> bool {
    if stamp_unix_ms <= now_unix_ms {
        now_unix_ms - stamp_unix_ms <= COMPUTER_DISCONNECT_AFTER.as_millis() as u64
    } else {
        // Tolerate minor clock skew (<= 300s) while rejecting bogus far-future timestamps.
        stamp_unix_ms - now_unix_ms <= 300_000
    }
}

async fn resolve_db_home(db: &Db) -> Option<PathBuf> {
    let db_file = db
        .call(|conn| {
            let mut stmt = conn.prepare("PRAGMA database_list")?;
            let mut rows = stmt.query([])?;
            let mut main_file: Option<String> = None;
            while let Some(row) = rows.next()? {
                let name: String = row.get(1)?;
                let file: String = row.get(2)?;
                if name == "main" && !file.is_empty() {
                    main_file = Some(file);
                }
            }
            Ok(main_file)
        })
        .await
        .ok()
        .flatten()?;
    let parent = Path::new(&db_file).parent()?;
    std::path::absolute(parent).ok()
}

async fn has_pending_computer_approval(db: &Db, bot_id: &str, mode: ComputerMode) -> bool {
    if !matches!(mode, ComputerMode::Computer) {
        return false;
    }
    db.list_approvals(Some(kumo_proto::ApprovalStatus::Pending))
        .await
        .ok()
        .is_some_and(|rows| {
            rows.into_iter().any(|a| {
                a.bot_id.as_deref() == Some(bot_id)
                    && a.kind == kumo_proto::ApprovalKind::ComputerAction
            })
        })
}

async fn read_fresh_activity_stamp(
    db: &Db,
    bot_id: &str,
) -> Option<kumo_mcp::proxy::ProxyActivityStamp> {
    let home = resolve_db_home(db).await?;
    let stamp = kumo_mcp::proxy::read_activity_stamp(&home, bot_id)?;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if activity_stamp_is_fresh(stamp.unix_ms, now_ms) {
        Some(stamp)
    } else {
        kumo_mcp::proxy::clear_activity_stamp(&home, bot_id);
        None
    }
}

async fn sync_takeover_flag(
    db: &Db,
    bot_id: &str,
    action: ComputerTakeoverAction,
) -> Result<(), String> {
    let Some(home) = resolve_db_home(db).await else {
        return Err(
            "takeover flag sync unavailable: daemon data home is unknown (in-memory database)"
                .to_string(),
        );
    };
    let result = match action {
        ComputerTakeoverAction::Take => kumo_mcp::proxy::write_takeover_flag(&home, bot_id),
        ComputerTakeoverAction::HandBack => kumo_mcp::proxy::clear_takeover_flag(&home, bot_id),
    };
    result.map_err(|err| format!("takeover flag sync failed: {err}"))
}

/// Persist + broadcast one `ComputerSessionChanged` event (the approval
/// gate's emit pattern: SQLite first, then the broadcast channel).
pub async fn emit_session_changed(deps: &SessionDeps<'_>, dto: &ComputerSessionDto) {
    let kind = kumo_proto::EventKind::ComputerSessionChanged {
        session: Box::new(dto.clone()),
    };
    match deps.db.append_event(Some(&dto.bot_id), &kind).await {
        Ok(envelope) => {
            let _ = deps.event_tx.send(envelope);
        }
        Err(err) => {
            warn!(bot_id = %dto.bot_id, error = %err, "failed to persist computer session event");
        }
    }
}

/// Report of [`sweep_computer_sessions`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputerSweepReport {
    /// In-memory sessions pulled back to `Off` (frames cleared).
    pub sessions_reset: usize,
    /// Orphans reported by the C1 sweep under `<home>/computer/*`.
    /// Direct mode has no daemon process and no pid file, so the C1
    /// sweep is a no-op and this is always 0.
    pub orphans_warned: usize,
    /// Whether the sweep attempted to stop an orphan. Always `false`:
    /// direct mode has no orphan process to stop (the C1 sweep creates,
    /// stops, and removes nothing).
    pub orphan_stop_attempted: bool,
}

/// Boot reconciliation (contract §1.6): reset in-memory sessions to `Off`
/// and clear frame/observation slots. Starts and stops **no** process;
/// the C1 orphan sweep is a no-op in direct mode (always 0).
pub(crate) async fn sweep_sessions(
    manager: &ComputerSessionManager,
    home: Option<&Path>,
) -> ComputerSweepReport {
    let mut report = ComputerSweepReport::default();
    for bot_id in manager.session_ids().await {
        let arc = manager.session_for(&bot_id);
        let mut inner = arc.lock().await;
        if inner.state != ComputerSessionState::Off || inner.frame.is_some() {
            report.sessions_reset += 1;
        }
        inner.frame = None;
        inner.target = None;
        inner.set_state(ComputerSessionState::Off);
        drop(inner);
        if let Some(control) = manager.control_ref() {
            control.stop(&bot_id);
            control.clear_observation(&bot_id);
        }
    }
    if let Some(home) = home {
        // Direct mode: no daemon exists, so the C1 sweep is a deliberate
        // no-op (always 0) and no stop is ever attempted.
        report.orphans_warned = sweep_orphan_computer_daemons(home);
        report.orphan_stop_attempted = false;
    }
    report
}

/// Boot sweep (re-exported from `kumo_server` for `kumod`).
pub async fn sweep_computer_sessions(state: AppState) -> ComputerSweepReport {
    let home = crate::handlers::resolve_data_home(&state).await;
    sweep_sessions(&state.computer_sessions, home.as_deref()).await
}

fn session_deps<'a>(state: &'a AppState) -> SessionDeps<'a> {
    SessionDeps {
        db: &state.db,
        event_tx: &state.event_tx,
        mcp: &state.mcp_manager,
        bot_manager: &state.bot_manager,
        agent: &state.agent_loop,
    }
}

/// State-level lazy ensure: resolve → register → allowlist one bot's
/// computer clone and return its server id (the `teardown_computer_session`
/// counterpart for the mode-switch warm-up and any server-side turn
/// bootstrap). The data home is derived from the live database exactly
/// as `start` derives it; an in-memory database (no home) fails closed
/// with the same `MissingBinary` verdict instead of inventing a path.
///
/// This registers the clone only — it never claims/commits a session, so
/// a bot warmed this way still reports `Off`/`Stopped` until an explicit
/// `start`. Safe to call repeatedly: a healthy clone re-ensures to the
/// same id with no respawn and no duplicate allowlist entry.
pub async fn ensure_computer_registered(state: &AppState, bot_id: &str) -> Result<String, String> {
    let home = crate::handlers::resolve_data_home(state).await;
    let deps = session_deps(state);
    state
        .computer_sessions
        .ensure_computer_registered(&deps, bot_id, home.as_deref(), None)
        .await
        .map(|registered| registered.server_id)
        .map_err(|failure| failure.message)
}

/// Auto-activate a bot's computer session on first computer tool use.
pub async fn activate_computer_session_for_bot(
    state: &AppState,
    bot_id: &str,
    mode: ComputerMode,
) -> Result<ComputerSessionDto, String> {
    let home = crate::handlers::resolve_data_home(state).await;
    let deps = session_deps(state);
    state
        .computer_sessions
        .activate_for_bot(&deps, bot_id, mode, home.as_deref())
        .await
        .map_err(|failure| failure.message)
}

/// Stand down a bot's computer session at the end of a turn (keeping the
/// warm clone registered; defers if the user currently holds control).
pub async fn finish_computer_turn(state: &AppState, bot_id: &str, mode: ComputerMode) {
    let deps = session_deps(state);
    state
        .computer_sessions
        .stand_down_after_turn(&deps, bot_id, mode)
        .await;
}

/// Synchronous computer teardown for the mode-off PATCH path and bot
/// deletion: stops the session (direct shim clone) without touching the
/// allowlist entry.
pub async fn teardown_computer_session(state: &AppState, bot_id: &str, mode: ComputerMode) {
    let deps = session_deps(state);
    state
        .computer_sessions
        .stop(&deps, bot_id, mode, true)
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_formatting_is_calendar_correct() {
        assert_eq!(fmt_rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            fmt_rfc3339(UNIX_EPOCH + Duration::from_secs(1_704_067_200)),
            "2024-01-01T00:00:00Z"
        );
        assert_eq!(
            fmt_rfc3339(UNIX_EPOCH + Duration::from_secs(1_735_689_599)),
            "2024-12-31T23:59:59Z"
        );
    }

    #[test]
    fn target_app_kind_comes_from_list_apps() {
        assert_eq!(app_kind_from_list_apps(Some("uwp")), ComputerAppKind::Uwp);
        assert_eq!(app_kind_from_list_apps(Some("UWP")), ComputerAppKind::Uwp);
        assert_eq!(
            app_kind_from_list_apps(Some("desktop")),
            ComputerAppKind::Desktop
        );
        assert_eq!(
            app_kind_from_list_apps(Some("something-else")),
            ComputerAppKind::Unknown
        );
        assert_eq!(app_kind_from_list_apps(None), ComputerAppKind::Unknown);
    }

    #[test]
    fn dto_has_no_frame_or_liveness_without_evidence() {
        // Scope (honest): this pins only the DTO derivation — with no
        // captured frame and no liveness stamp the DTO invents neither.
        // The GET-time `Disconnected` transition itself is decided by
        // `disconnected_should_fire` and covered by
        // `disconnected_decision_matrix` below (a fake direct-shim
        // process is not available to unit tests, so no HTTP-level
        // transition test is claimed here).
        let mut inner = SessionInner::new("bot_1");
        inner.state = ComputerSessionState::Ready;
        let dto = inner.to_dto(ComputerMode::Computer, None, false, Instant::now());
        assert!(dto.frame.is_none());
        assert!(dto.liveness_age_ms.is_none());
    }

    #[test]
    fn disconnected_decision_matrix() {
        let now = Instant::now();
        let fresh = Some(now);
        let stale = Some(now - COMPUTER_DISCONNECT_AFTER - Duration::from_secs(1));
        let ready = ComputerSessionState::Ready;
        // Healthy: fresh stamp, live shim -> no transition.
        assert!(!disconnected_should_fire(ready, true, false, fresh, now));
        // (b) trigger: stamp older than the disconnect age -> fires. This
        // is the path `start` now feeds by stamping liveness on the
        // healthy registration probe (and the gate re-stamps on every
        // good read).
        assert!(disconnected_should_fire(ready, true, false, stale, now));
        // Exactly at the boundary does not fire (strictly older than).
        assert!(!disconnected_should_fire(
            ready,
            true,
            false,
            Some(now - COMPUTER_DISCONNECT_AFTER),
            now
        ));
        // Dead MCP shim fires regardless of the stamp.
        assert!(disconnected_should_fire(ready, true, true, fresh, now));
        assert!(disconnected_should_fire(ready, true, true, None, now));
        // No stamp alone never fires (never fabricated).
        assert!(!disconnected_should_fire(ready, true, false, None, now));
        // Non-Ready states and clone-less records never fire.
        assert!(!disconnected_should_fire(
            ComputerSessionState::Off,
            true,
            true,
            stale,
            now
        ));
        assert!(!disconnected_should_fire(
            ComputerSessionState::Disconnected,
            true,
            true,
            stale,
            now
        ));
        assert!(!disconnected_should_fire(ready, false, true, stale, now));
    }

    #[test]
    fn disconnected_restores_ready_after_warm_ensure() {
        // AUDIT-LIFE #2: a successful warm ensure stamps liveness and
        // re-registers the shim but (correctly) never settles `Ready`
        // itself; the GET-time reverse transition then heals
        // `Disconnected -> Ready` when the clone is `Connected` and
        // the liveness stamp is fresh.
        let now = Instant::now();
        let fresh = Some(now);
        let stale = Some(now - COMPUTER_DISCONNECT_AFTER - Duration::from_secs(1));
        let available = ComputerDriverStatus {
            available: true,
            ..Default::default()
        };
        let mut inner = SessionInner::new("bot_1");
        inner.state = ComputerSessionState::Disconnected;
        inner.note_warm_registered("computer-bot_1".to_string(), available);
        assert_eq!(
            inner.state,
            ComputerSessionState::Disconnected,
            "warm registration alone never settles a session (§1.6)"
        );
        assert!(inner.clone_active, "warm ensure recorded the registration");

        assert!(inner.restore_ready_if_live(true, fresh, now));
        assert_eq!(inner.state, ComputerSessionState::Ready);

        // Negative matrix on the pure decision.
        let d = ComputerSessionState::Disconnected;
        assert!(
            !ready_restore_should_fire(d, true, false, fresh, now),
            "a dead/absent clone never restores"
        );
        assert!(
            !ready_restore_should_fire(d, true, true, stale, now),
            "stale liveness never restores"
        );
        assert!(
            !ready_restore_should_fire(d, true, true, None, now),
            "no liveness stamp never restores (never fabricated)"
        );
        assert!(
            !ready_restore_should_fire(d, false, true, fresh, now),
            "no clone on record never restores"
        );
        assert!(
            !ready_restore_should_fire(ComputerSessionState::Ready, true, true, fresh, now),
            "only Disconnected restores"
        );
        // Exactly at the boundary restores (the disconnect side needs
        // strictly older than the window).
        assert!(ready_restore_should_fire(
            d,
            true,
            true,
            Some(now - COMPUTER_DISCONNECT_AFTER),
            now
        ));
    }

    #[test]
    fn warm_registration_updates_driver_without_starting_a_session() {
        // P0-2: after a warm ensure the snapshot must report the
        // resolved (available) driver while the session state stays
        // Off — registration is not a session (§1.6), and the stale
        // `NotStarted` default must not survive it.
        let available = ComputerDriverStatus {
            available: true,
            ..Default::default()
        };
        let mut inner = SessionInner::new("bot_1");
        assert_eq!(inner.state, ComputerSessionState::Off);
        assert!(!inner.driver.available, "the stale default starts false");
        inner.note_warm_registered("computer-bot_1".to_string(), available);
        let dto = inner.to_dto(ComputerMode::Computer, None, false, Instant::now());
        assert_eq!(dto.state, ComputerSessionState::Off, "still not a session");
        assert!(dto.driver.available, "the driver field tells the truth");
        assert_eq!(dto.driver.reason, None);
        assert!(inner.clone_active, "the registration is recorded");

        // A stale NoDriver verdict retires to Off (never Ready) when
        // the warm registration proves the driver available.
        let mut inner = SessionInner::new("bot_1");
        inner.state = ComputerSessionState::NoDriver;
        inner.note_warm_registered(
            "computer-bot_1".to_string(),
            ComputerDriverStatus {
                available: true,
                ..Default::default()
            },
        );
        assert_eq!(inner.state, ComputerSessionState::Off);
    }

    #[test]
    fn derived_driver_status_needs_registration_and_allowlist() {
        let stored = ComputerDriverStatus {
            reason: Some(ComputerDriverUnavailableReason::NotStarted),
            ..Default::default()
        };
        let healed = derived_driver_status(&stored, true, true);
        assert!(healed.available);
        assert_eq!(healed.reason, None);
        // Either fact alone proves nothing about this bot.
        assert!(!derived_driver_status(&stored, true, false).available);
        assert!(!derived_driver_status(&stored, false, true).available);
        assert!(!derived_driver_status(&stored, false, false).available);
        // An available stored status passes through untouched.
        let available = ComputerDriverStatus {
            available: true,
            ..Default::default()
        };
        assert!(derived_driver_status(&available, false, false).available);
    }

    #[test]
    fn dto_derives_holder_states() {
        let control = ComputerControl::new();
        let mut inner = SessionInner::new("bot_1");
        inner.state = ComputerSessionState::Ready;

        let ready = inner.to_dto(
            ComputerMode::Computer,
            Some(&control),
            false,
            Instant::now(),
        );
        assert_eq!(ready.state, ComputerSessionState::Ready);

        control.take("bot_1", "r1");
        let user = inner.to_dto(
            ComputerMode::Computer,
            Some(&control),
            false,
            Instant::now(),
        );
        assert_eq!(user.state, ComputerSessionState::UserDriving);
        assert_eq!(user.holder, Some(ComputerControlHolder::User));

        let _guard = control.note_parked("bot_1");
        let waiting = inner.to_dto(
            ComputerMode::Computer,
            Some(&control),
            false,
            Instant::now(),
        );
        assert_eq!(waiting.state, ComputerSessionState::BotWaiting);
        assert_eq!(waiting.parked_calls, 1);
    }

    #[test]
    fn unwired_control_dto_never_claims_bot_driving() {
        // SEC-F4: with no wired control every call fails closed, so
        // the DTO must not claim "bot sürüyor" from a bare turn flag.
        // Neutrality rides on both axes now: the derived state stays
        // at its base (`Ready`, never a driving state) and the holder
        // itself is `None` — no fabricated `Bot`.
        let mut inner = SessionInner::new("bot_1");
        inner.state = ComputerSessionState::Ready;
        let dto = inner.to_dto(ComputerMode::Computer, None, true, Instant::now());
        assert_eq!(dto.state, ComputerSessionState::Ready);
        assert_eq!(dto.holder, None, "unwired control proves no holder");
        assert_eq!(dto.parked_calls, 0);
        assert!(dto.holder_since.is_none());
        assert!(!dto.needs_fresh_read);

        // A stored driving state is likewise not re-derived unwired.
        inner.state = ComputerSessionState::BotDriving;
        let dto = inner.to_dto(ComputerMode::Computer, None, true, Instant::now());
        assert_eq!(dto.state, ComputerSessionState::Ready);
        assert_eq!(dto.holder, None);

        // Some-arm regression guard: wired control + active turn
        // keeps the existing `BotDriving` derivation and holder.
        let control = ComputerControl::new();
        inner.state = ComputerSessionState::Ready;
        let wired = inner.to_dto(ComputerMode::Computer, Some(&control), true, Instant::now());
        assert_eq!(wired.state, ComputerSessionState::BotDriving);
        assert_eq!(wired.holder, Some(ComputerControlHolder::Bot));
    }

    #[tokio::test]
    async fn target_binds_from_first_observation() {
        let manager = ComputerSessionManager::new(Some(Arc::new(ComputerControl::new())));
        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Desktop)
            .await;
        let arc = manager.session_for("bot_1");
        let inner = arc.lock().await;
        let target = inner.target.clone().expect("first observation binds");
        assert_eq!((target.pid, target.window_id), (42, 7));
        assert_eq!(target.app_kind, ComputerAppKind::Desktop);
        // A later read of another window re-binds.
        drop(inner);
        manager
            .note_observation_target("bot_1", 43, 8, ComputerAppKind::Unknown)
            .await;
        let inner = arc.lock().await;
        assert_eq!(inner.target.as_ref().unwrap().window_id, 8);
    }

    #[tokio::test]
    async fn observation_target_kind_upgrades_but_never_downgrades() {
        let manager = ComputerSessionManager::new(Some(Arc::new(ComputerControl::new())));
        // Unknown first, then the `list_apps` kind for the same window.
        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Unknown)
            .await;
        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Desktop)
            .await;
        let arc = manager.session_for("bot_1");
        assert_eq!(
            arc.lock().await.target.as_ref().unwrap().app_kind,
            ComputerAppKind::Desktop,
            "known kind upgrades Unknown for the same window"
        );
        drop(arc.lock().await);
        // A later kindless read of the same window keeps Desktop.
        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Unknown)
            .await;
        assert_eq!(
            manager
                .session_for("bot_1")
                .lock()
                .await
                .target
                .as_ref()
                .unwrap()
                .app_kind,
            ComputerAppKind::Desktop,
            "a kindless re-read never downgrades a known kind"
        );
        drop(manager.session_for("bot_1").lock().await);
        // #9: a `Uwp` classification of the same window always upgrades
        // a recorded `Desktop` (more restrictive kind wins), and a
        // later `Desktop`/kindless re-read never downgrades it back.
        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Uwp)
            .await;
        assert_eq!(
            manager
                .session_for("bot_1")
                .lock()
                .await
                .target
                .as_ref()
                .unwrap()
                .app_kind,
            ComputerAppKind::Uwp,
            "Uwp upgrades a recorded Desktop for the same window"
        );
        drop(manager.session_for("bot_1").lock().await);
        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Desktop)
            .await;
        assert_eq!(
            manager
                .session_for("bot_1")
                .lock()
                .await
                .target
                .as_ref()
                .unwrap()
                .app_kind,
            ComputerAppKind::Uwp,
            "Desktop re-read never downgrades a recorded Uwp"
        );
    }

    #[tokio::test]
    async fn uwp_upgrade_notifies_gate_ledger() {
        // #9 second half: the Uwp upgrade is also reported to the gate
        // ledger (the agent gate blocks UWP mutations from there), and
        // a later less-restrictive re-read leaves the ledger at Uwp.
        let control = Arc::new(ComputerControl::new());
        let manager = ComputerSessionManager::new(Some(control.clone()));
        let shared = Arc::new(kumo_agent::computer_gate::SharedComputerControl::new(
            control,
        ));
        manager.set_shared_control(shared.clone());

        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Desktop)
            .await;
        assert_eq!(shared.target_app_kind("bot_1"), GateAppKind::Desktop);

        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Uwp)
            .await;
        assert_eq!(
            shared.target_app_kind("bot_1"),
            GateAppKind::Uwp,
            "ledger notified of the Uwp upgrade"
        );

        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Desktop)
            .await;
        assert_eq!(
            shared.target_app_kind("bot_1"),
            GateAppKind::Uwp,
            "no downgrade notification for a Desktop re-read"
        );
    }

    #[tokio::test]
    async fn ledger_kind_not_applied_to_a_different_window() {
        // #2: ledger says Desktop (from window 42/7); an observation of
        // window 43/8 must bind Unknown — never inherit the other
        // window's kind (old Desktop -> new UWP would fail open).
        let control = Arc::new(ComputerControl::new());
        let manager = ComputerSessionManager::new(Some(control.clone()));
        let shared = Arc::new(kumo_agent::computer_gate::SharedComputerControl::new(
            control.clone(),
        ));
        manager.set_shared_control(shared.clone());

        manager
            .note_observation_target("bot_1", 42, 7, ComputerAppKind::Desktop)
            .await;
        assert_eq!(shared.target_app_kind("bot_1"), GateAppKind::Desktop);

        control.note_observation("bot_1", kumo_security::Observation::now(43, 8, 5));
        let synced = manager.sync_target_from_observation("bot_1").await.unwrap();
        assert_eq!((synced.pid, synced.window_id), (43, 8));
        assert_eq!(
            synced.app_kind,
            ComputerAppKind::Unknown,
            "ledger kind of a different window must not be applied"
        );
        assert_eq!(
            shared.target_app_kind("bot_1"),
            GateAppKind::Unknown,
            "sync re-notifies the ledger with the new window's kind"
        );
    }

    #[test]
    fn stop_next_state_matrix() {
        // #5 helper (the unlocked teardown itself needs a fake direct
        // shim, which no fixture provides — see start_never_spawns…
        // honesty note below).
        use ComputerSessionState as S;
        assert_eq!(stop_next_state(true, S::Ready), S::Off);
        assert_eq!(stop_next_state(true, S::NoDriver), S::Off);
        assert_eq!(stop_next_state(false, S::NoDriver), S::NoDriver);
        assert_eq!(stop_next_state(false, S::Ready), S::Stopped);
        assert_eq!(stop_next_state(false, S::Off), S::Stopped);
    }

    #[tokio::test]
    async fn lock_observation_binds_target_and_kind_in_dto() {
        // Production agent flow: the gate writes ONLY the shared lock's
        // observation slot (plus its ledger kind from `list_apps`); the
        // session layer must surface both in the DTO. This is the
        // blocker chain (`control.observation -> inner.target -> DTO`)
        // that previously read nowhere, leaving `target` always None.
        let control = Arc::new(ComputerControl::new());
        let manager = ComputerSessionManager::new(Some(control.clone()));
        let shared = Arc::new(kumo_agent::computer_gate::SharedComputerControl::new(
            control.clone(),
        ));
        manager.set_shared_control(shared.clone());
        shared.note_target_app_kind("bot_1", ComputerAppKind::Desktop);

        // Gate-side successful read lands only in the lock.
        control.note_observation("bot_1", kumo_security::Observation::now(42, 7, 3));

        // Before any sync, the DTO already follows the observation
        // (kind Unknown: the observation itself carries none).
        let arc = manager.session_for("bot_1");
        let dto = arc.lock().await.to_dto(
            ComputerMode::Computer,
            Some(&control),
            false,
            Instant::now(),
        );
        let target = dto.target.expect("DTO target follows the observation");
        assert_eq!((target.pid, target.window_id), (42, 7));
        assert_eq!(target.app_kind, ComputerAppKind::Unknown);

        // The sync (snapshot/frame path) binds the observed window. The
        // gate ledger is a window-less scalar (#2), so with no stored
        // target yet its kind is NOT trusted for this first window —
        // the bind lands `Unknown` (never an unverifiable `Desktop`).
        let synced = manager
            .sync_target_from_observation("bot_1")
            .await
            .expect("sync binds the observed window");
        assert_eq!(
            synced.app_kind,
            ComputerAppKind::Unknown,
            "window-less ledger kind is ignored without a same-window bind"
        );
        // Once the window is the stored target, a ledger kind fed by
        // `list_apps` for that same window applies on the next sync.
        shared.note_target_app_kind("bot_1", ComputerAppKind::Desktop);
        let synced = manager
            .sync_target_from_observation("bot_1")
            .await
            .expect("sync re-reads same window");
        assert_eq!(
            synced.app_kind,
            ComputerAppKind::Desktop,
            "kind comes from the gate ledger for the same window"
        );
        let dto = arc.lock().await.to_dto(
            ComputerMode::Computer,
            Some(&control),
            false,
            Instant::now(),
        );
        let target = dto.target.expect("target persisted");
        assert_eq!((target.pid, target.window_id), (42, 7));
        assert_eq!(target.app_kind, ComputerAppKind::Desktop);
        assert_eq!(
            shared.target_app_kind("bot_1"),
            GateAppKind::Desktop,
            "manager notified the gate ledger on bind"
        );

        // A kindless re-read of a new window re-binds without inventing a
        // kind, and sync never spawns or resurrects a clone.
        shared.note_target_app_kind("bot_1", ComputerAppKind::Unknown);
        control.note_observation("bot_1", kumo_security::Observation::now(43, 8, 4));
        let synced = manager.sync_target_from_observation("bot_1").await.unwrap();
        assert_eq!((synced.pid, synced.window_id), (43, 8));
        assert_eq!(synced.app_kind, ComputerAppKind::Unknown);
        assert!(!arc.lock().await.clone_active, "sync never spawns");
    }

    #[tokio::test]
    async fn start_never_spawns_from_an_agent_call() {
        // Observation/liveness notes (the agent-call path) must leave the
        // clone untouched: only POST .../start may register one
        // (contract §1.6).
        // Honest scope (#4): `start` Phase B/C (clone registration +
        // readiness probe, allowlist write), the generation-discard
        // commit in Phase C, the ≈100 s concurrent-start poll timeout
        // and the `stop` unlocked-teardown path are NOT covered by any
        // test here — they need a fake cua-driver direct-shim fixture
        // and none exists; only pure state derivations and this
        // no-spawn invariant are pinned.
        let manager = ComputerSessionManager::new(Some(Arc::new(ComputerControl::new())));
        manager.note_driver_ok("bot_1");
        manager
            .note_observation_target("bot_1", 1, 2, ComputerAppKind::Unknown)
            .await;
        let arc = manager.session_for("bot_1");
        let inner = arc.lock().await;
        assert!(!inner.clone_active, "no clone may appear from a read");
        assert_eq!(inner.state, ComputerSessionState::Off);
    }

    #[tokio::test]
    async fn boot_orphan_sweep_is_noop_in_direct_mode() {
        let root = std::env::temp_dir().join(format!(
            "kumo_computer_sweep_{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let pid_file = root
            .join("computer")
            .join("bot_1")
            .join("cua-driver-home")
            .join("daemon.pid");
        std::fs::create_dir_all(pid_file.parent().unwrap()).unwrap();
        std::fs::write(&pid_file, "12345").unwrap();

        let control = Arc::new(ComputerControl::new());
        let manager = ComputerSessionManager::new(Some(control.clone()));
        // Seed a live-looking session + observation, then sweep.
        control.take("bot_1", "r1");
        control.note_observation("bot_1", kumo_security::Observation::now(1, 2, 3));
        {
            let arc = manager.session_for("bot_1");
            let mut inner = arc.lock().await;
            inner.state = ComputerSessionState::Ready;
        }

        let report = sweep_sessions(&manager, Some(&root)).await;
        // Direct mode: there is no daemon and no pid file is ever read,
        // so even a leftover `daemon.pid` from a serve-mode install is
        // ignored — the C1 sweep is a no-op and always reports 0.
        assert_eq!(report.orphans_warned, 0, "direct-mode sweep is a no-op");
        assert!(
            !report.orphan_stop_attempted,
            "direct-mode sweep never stops anything"
        );
        assert_eq!(report.sessions_reset, 1);
        let arc = manager.session_for("bot_1");
        let inner = arc.lock().await;
        assert_eq!(inner.state, ComputerSessionState::Off);
        assert!(inner.frame.is_none());
        drop(inner);
        assert!(
            control.observation("bot_1").is_none(),
            "observation cleared"
        );
        assert_eq!(
            control.holder("bot_1"),
            ComputerControlHolder::Bot,
            "control.stop returns the holder to the bot"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    // -----------------------------------------------------------------
    // SEC-D write-first takeover flag gate (V-SECD major #1 + minor #3)
    // -----------------------------------------------------------------

    /// Minimal owners behind one [`SessionDeps`] for takeover tests.
    /// Built exactly like the handlers test harness (same constructors);
    /// only the pieces `apply_takeover`/`stop` touch are exercised (the
    /// session record, the shared control, the flag file under the db
    /// home) — no driver shim is ever spawned.
    struct TakeoverDepsFixture {
        db: Db,
        event_tx: broadcast::Sender<kumo_proto::EventEnvelope>,
        mcp: McpManager,
        bot_manager: BotManager,
        agent: AgentLoop,
    }

    impl TakeoverDepsFixture {
        fn new(root: PathBuf, db: Db) -> Self {
            let plugins_dir = root.join("plugins");
            std::fs::create_dir_all(&plugins_dir).expect("plugins dir");
            let vault =
                kumo_security::Vault::open(root.join("vault.json"), Some("test-master-key"))
                    .expect("test vault");
            // No retained receiver: takeover/stop tests never consume
            // events, and the emit paths ignore a failed send.
            let (event_tx, _event_rx) = broadcast::channel::<kumo_proto::EventEnvelope>(128);
            let approval_gate =
                kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
            let plugin_manager = kumo_hooks::PluginManager::new(
                &plugins_dir,
                db.clone(),
                vault.clone(),
                approval_gate.clone(),
                event_tx.clone(),
            );
            let memory = kumo_memory::MemoryEngine::new(
                db.clone(),
                plugin_manager.clone(),
                event_tx.clone(),
                kumo_memory::MemoryConfig::default(),
            );
            let bot_manager = BotManager::new(db.clone(), event_tx.clone());
            let mcp = McpManager::new();
            let agent = AgentLoop::new(
                db.clone(),
                vault.clone(),
                approval_gate.clone(),
                plugin_manager.clone(),
                memory.clone(),
                bot_manager.clone(),
                event_tx.clone(),
                &root,
                kumo_agent::AgentConfig::default(),
            );
            Self {
                db,
                event_tx,
                mcp,
                bot_manager,
                agent,
            }
        }

        fn deps(&self) -> SessionDeps<'_> {
            SessionDeps {
                db: &self.db,
                event_tx: &self.event_tx,
                mcp: &self.mcp,
                bot_manager: &self.bot_manager,
                agent: &self.agent,
            }
        }
    }

    fn takeover_temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kumo_takeover_flag_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("temp root");
        root
    }

    fn takeover_probe(root: &Path, bot_id: &str) -> kumo_mcp::proxy::TakeoverHolderProbe {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        kumo_mcp::proxy::probe_takeover_holder(root, bot_id, now)
    }

    async fn ready_takeover_manager(
        control: Arc<ComputerControl>,
        bot_id: &str,
    ) -> ComputerSessionManager {
        let manager = ComputerSessionManager::new(Some(control));
        let arc = manager.session_for(bot_id);
        let mut inner = arc.lock().await;
        inner.state = ComputerSessionState::Ready;
        inner.driver = ComputerDriverStatus {
            available: true,
            ..Default::default()
        };
        manager
    }

    #[tokio::test]
    async fn take_with_unwritable_flag_is_refused_and_holder_stays_bot() {
        // V-SECD major #1: a failed flag write must refuse the takeover
        // BEFORE the holder flips — the proxy reads a missing flag as
        // `Bot`, so applying first would leave it fail-open. The flag
        // path is blocked with a directory so the write fails
        // deterministically on every platform.
        let bot = "bot_1";
        let root = takeover_temp_root("unwritable");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ready_takeover_manager(control.clone(), bot).await;

        let flag = kumo_mcp::proxy::takeover_flag_path(&root, bot);
        std::fs::create_dir_all(&flag).expect("flag blocker dir");

        let err = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r1",
            )
            .await
            .unwrap_err();
        assert!(err.contains("takeover"), "{err}");
        assert_eq!(
            control.holder(bot),
            ComputerControlHolder::Bot,
            "failed flag write must leave the holder with the bot"
        );

        // The failed attempt must not have consumed `request_id`: once
        // the write can succeed, the same id applies (not a replay).
        std::fs::remove_dir(&flag).expect("remove flag blocker");
        let response = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r1",
            )
            .await
            .expect("retry with the same request_id succeeds");
        assert!(response.applied, "{response:?}");
        assert!(!response.replayed, "{response:?}");
        assert_eq!(control.holder(bot), ComputerControlHolder::User);
        assert_eq!(
            takeover_probe(&root, bot),
            kumo_mcp::proxy::TakeoverHolderProbe::User,
            "the retry wrote the flag the proxy probes"
        );

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn takeover_replay_rewrites_flag_and_stop_clears_it() {
        // Replay retry: a flag lost after the first application is
        // rewritten by the replayed `take` (pre-write runs before the
        // replay verdict), so a transient write failure cannot persist
        // fail-open for the whole takeover. Stop (minor #3) clears the
        // flag because `control.stop` returns the holder to `Bot`.
        let bot = "bot_1";
        let root = takeover_temp_root("replay-stop");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ready_takeover_manager(control.clone(), bot).await;
        let flag = kumo_mcp::proxy::takeover_flag_path(&root, bot);

        let first = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r1",
            )
            .await
            .expect("first take applies");
        assert!(first.applied && !first.replayed, "{first:?}");
        assert_eq!(
            takeover_probe(&root, bot),
            kumo_mcp::proxy::TakeoverHolderProbe::User
        );

        // Flag lost after applying (the transient-failure shape): the
        // replayed take must rewrite it before answering.
        std::fs::remove_file(&flag).expect("remove flag file");
        assert_eq!(
            takeover_probe(&root, bot),
            kumo_mcp::proxy::TakeoverHolderProbe::Bot,
            "missing flag reads Bot — the fail-open shape being repaired"
        );
        let replay = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r1",
            )
            .await
            .expect("replayed take answers");
        assert!(!replay.applied && replay.replayed, "{replay:?}");
        assert_eq!(control.holder(bot), ComputerControlHolder::User);
        assert_eq!(
            takeover_probe(&root, bot),
            kumo_mcp::proxy::TakeoverHolderProbe::User,
            "replay rewrote the missing flag"
        );

        // Hand-back clears (applied); a fresh take re-writes; stop then
        // clears again even though no hand-back ran.
        let back = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::HandBack,
                "r2",
            )
            .await
            .expect("hand-back applies");
        assert!(back.applied && !back.replayed, "{back:?}");
        assert!(!flag.exists(), "hand-back cleared the flag");
        assert_eq!(control.holder(bot), ComputerControlHolder::Bot);

        let again = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r3",
            )
            .await
            .expect("second take applies");
        assert!(again.applied, "{again:?}");
        assert!(flag.exists(), "second take rewrote the flag");

        let outcome = manager
            .stop(&deps, bot, ComputerMode::Computer, false)
            .await;
        assert!(outcome.stopped, "stop reports the live session");
        assert_eq!(control.holder(bot), ComputerControlHolder::Bot);
        assert!(!flag.exists(), "stop cleared the takeover flag");
        assert_eq!(
            takeover_probe(&root, bot),
            kumo_mcp::proxy::TakeoverHolderProbe::Bot
        );

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn stand_down_after_turn_transitions_ready_to_off_keeping_clone_warm() {
        let bot = "bot_1";
        let root = takeover_temp_root("stand-down-ready");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ready_takeover_manager(control.clone(), bot).await;
        {
            let arc = manager.session_for(bot);
            let mut inner = arc.lock().await;
            inner.clone_active = true;
            inner.store_captured_frame(
                kumo_proto::ComputerFrameSource::Window,
                Some((42, 7)),
                vec![1, 2, 3],
                "image/jpeg".to_string(),
                640,
                480,
                99,
                Instant::now(),
            );
        }
        kumo_mcp::proxy::write_activity_stamp(&root, bot, Some(42), Some(7))
            .expect("write activity stamp");

        manager
            .stand_down_after_turn(&deps, bot, ComputerMode::Computer)
            .await;

        let arc = manager.session_for(bot);
        let inner = arc.lock().await;
        assert_eq!(inner.state, ComputerSessionState::Off);
        assert!(inner.clone_active, "warm clone must stay registered");
        assert!(!inner.stand_down_on_hand_back);
        assert!(inner.frame.is_none(), "cached frame cleared on stand-down");
        drop(inner);
        assert!(
            kumo_mcp::proxy::read_activity_stamp(&root, bot).is_none(),
            "stand_down_after_turn clears activity stamp"
        );

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn stand_down_after_turn_preserves_user_driving_until_hand_back() {
        let bot = "bot_1";
        let root = takeover_temp_root("stand-down-user");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ready_takeover_manager(control.clone(), bot).await;
        {
            let arc = manager.session_for(bot);
            let mut inner = arc.lock().await;
            inner.clone_active = true;
        }

        let take = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r1",
            )
            .await
            .expect("take succeeds");
        assert_eq!(take.session.state, ComputerSessionState::UserDriving);

        manager
            .stand_down_after_turn(&deps, bot, ComputerMode::Computer)
            .await;

        {
            let arc = manager.session_for(bot);
            let inner = arc.lock().await;
            assert_eq!(inner.state, ComputerSessionState::Ready);
            assert!(inner.stand_down_on_hand_back);
        }
        let snap = manager.snapshot(&deps, bot, ComputerMode::Computer).await;
        assert_eq!(snap.state, ComputerSessionState::UserDriving);
        assert_eq!(snap.holder, Some(ComputerControlHolder::User));

        let back = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::HandBack,
                "r2",
            )
            .await
            .expect("hand_back succeeds");
        assert!(back.applied);
        assert_eq!(back.session.state, ComputerSessionState::Off);
        assert_eq!(back.session.holder, Some(ComputerControlHolder::Bot));

        let arc = manager.session_for(bot);
        let inner = arc.lock().await;
        assert_eq!(inner.state, ComputerSessionState::Off);
        assert!(inner.clone_active);
        assert!(!inner.stand_down_on_hand_back);
        drop(inner);

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn refresh_disconnected_ignores_liveness_age_while_user_holds_control() {
        let bot = "bot_1";
        let root = takeover_temp_root("refresh-user-liveness");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ready_takeover_manager(control.clone(), bot).await;

        control.note_driver_ok(bot);
        control.take(bot, "r1");
        let later = Instant::now() + COMPUTER_DISCONNECT_AFTER + Duration::from_secs(5);

        let arc = manager.session_for(bot);
        let mut inner = arc.lock().await;
        inner.clone_active = true;

        assert!(
            !manager
                .refresh_disconnected_at(&deps, &mut inner, later)
                .await,
            "stale liveness must not disconnect while user holds control"
        );
        assert_eq!(inner.state, ComputerSessionState::Ready);

        control.hand_back(bot, "r2");
        assert!(
            manager
                .refresh_disconnected_at(&deps, &mut inner, later)
                .await,
            "stale liveness must disconnect once control returns to bot"
        );
        assert_eq!(inner.state, ComputerSessionState::Disconnected);
        drop(inner);

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn note_caption_replaces_tail_and_keeps_turn_id() {
        let manager = ComputerSessionManager::new(None);
        manager.note_narration("bot_1", "turn-1", "Hello ");
        manager.note_narration("bot_1", "turn-1", "world");
        let before = manager.narration_for("bot_1").expect("narration recorded");

        // A caption REPLACES the streamed tail (never appends to it).
        manager.note_caption("bot_1", "Clicking the Save button");
        let snap = manager.narration_for("bot_1").expect("caption recorded");
        assert_eq!(snap.text, "Clicking the Save button");
        assert!(snap.streaming);
        assert!(snap.at_unix_ms >= before.at_unix_ms);

        // The stored turn_id is untouched, so the next delta of the
        // SAME turn appends to the caption tail ...
        manager.note_narration("bot_1", "turn-1", "!");
        assert_eq!(
            manager.narration_for("bot_1").expect("caption kept").text,
            "Clicking the Save button!"
        );
        // ... while a delta of a NEW turn still resets it.
        manager.note_narration("bot_1", "turn-2", "Next turn");
        assert_eq!(
            manager.narration_for("bot_1").expect("new turn").text,
            "Next turn"
        );
    }

    #[test]
    fn note_caption_trims_to_last_400_chars_and_empty_finishes() {
        let manager = ComputerSessionManager::new(None);
        let long = "a".repeat(500) + "tail";
        manager.note_caption("bot_1", &long);
        let snap = manager.narration_for("bot_1").expect("caption recorded");
        assert_eq!(snap.text.chars().count(), NARRATION_TAIL_MAX_CHARS);
        assert!(snap.text.ends_with("tail"));
        assert!(snap.streaming);

        // Empty caption = finish_narration: streaming stops, text kept.
        manager.note_caption("bot_1", "");
        let snap = manager.narration_for("bot_1").expect("tail survives");
        assert_eq!(snap.text.chars().count(), NARRATION_TAIL_MAX_CHARS);
        assert!(!snap.streaming);

        // Empty caption with no record creates nothing (finish_narration
        // never fabricates a record).
        manager.note_caption("bot_2", "");
        assert!(manager.narration_for("bot_2").is_none());
    }

    #[test]
    fn overlay_exe_guard_only_accepts_kumod_binary() {
        // Backslash separators only parse on Windows; on a case-sensitive
        // POSIX path that whole string is one file name.
        #[cfg(windows)]
        assert!(overlay_exe_is_kumod(Path::new(r"C:\opt\kumod\kumod.exe")));
        assert!(overlay_exe_is_kumod(Path::new("kumod")));
        assert!(overlay_exe_is_kumod(Path::new("/usr/local/bin/kumod")));
        // Test harnesses / embeddings must never be re-exec'd with
        // overlay arguments.
        assert!(!overlay_exe_is_kumod(Path::new("e2e_scenarios-abc123")));
        assert!(!overlay_exe_is_kumod(Path::new("kumod-test.exe")));
        assert!(!overlay_exe_is_kumod(Path::new("other.exe")));
    }

    #[test]
    fn overlay_spawn_is_noop_without_api_base_and_kill_is_safe() {
        // No api-base wired (tests/embeddings): spawn must not launch
        // anything, and killing a bot with no overlay is a no-op.
        let manager = ComputerSessionManager::new(None);
        manager.spawn_overlay("bot_1");
        let processes = manager
            .overlay_processes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(
            processes.is_empty(),
            "nothing may spawn without an api-base"
        );
        drop(processes);
        manager.kill_overlay("bot_1");
        manager.kill_overlay("bot_never_seen");
    }

    #[tokio::test]
    async fn refresh_disconnected_ignores_liveness_age_while_external_stamp_or_parked_active() {
        let bot = "bot_1";
        let root = takeover_temp_root("refresh-ext-parked");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ready_takeover_manager(control.clone(), bot).await;

        control.note_driver_ok(bot);
        let later = Instant::now() + COMPUTER_DISCONNECT_AFTER + Duration::from_secs(5);
        let arc = manager.session_for(bot);
        let mut inner = arc.lock().await;
        inner.clone_active = true;

        kumo_mcp::proxy::write_activity_stamp(&root, bot, Some(42), Some(7))
            .expect("write fresh activity stamp");
        assert!(
            !manager
                .refresh_disconnected_at(&deps, &mut inner, later)
                .await,
            "fresh external proxy activity stamp must prevent mid-turn Disconnected"
        );
        assert_eq!(inner.state, ComputerSessionState::Ready);

        kumo_mcp::proxy::clear_activity_stamp(&root, bot);
        let _parked = control.note_parked(bot);
        assert!(
            !manager
                .refresh_disconnected_at(&deps, &mut inner, later)
                .await,
            "parked calls > 0 must prevent Disconnected"
        );
        drop(_parked);
        drop(inner);

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn snapshot_activates_stopped_and_off_sessions_from_fresh_external_stamp() {
        let bot = "bot_1";
        let root = takeover_temp_root("ext-activate-stopped");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ComputerSessionManager::new(Some(control.clone()));
        {
            let arc = manager.session_for(bot);
            let mut inner = arc.lock().await;
            inner.state = ComputerSessionState::Stopped;
            inner.clone_active = true;
            inner.driver = ComputerDriverStatus {
                available: true,
                ..Default::default()
            };
        }
        kumo_mcp::proxy::write_activity_stamp(&root, bot, Some(77), Some(99))
            .expect("write activity stamp");

        let dto = manager.snapshot(&deps, bot, ComputerMode::Computer).await;
        assert_eq!(
            dto.state,
            ComputerSessionState::BotDriving,
            "fresh external proxy stamp reactivates Stopped -> BotDriving"
        );
        assert_eq!(
            dto.target.as_ref().map(|t| (t.pid, t.window_id)),
            Some((77, 99))
        );

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn apply_takeover_rejects_stopping_and_heals_active_off_session() {
        let bot = "bot_1";
        let root = takeover_temp_root("take-stopping-heal");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ComputerSessionManager::new(Some(control.clone()));
        {
            let arc = manager.session_for(bot);
            let mut inner = arc.lock().await;
            inner.stopping = true;
            inner.state = ComputerSessionState::Ready;
            inner.driver.available = true;
        }

        let err = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r-stop",
            )
            .await
            .expect_err("takeover during stop Phase 2 must fail closed");
        assert!(err.contains("stopping"), "{err}");

        {
            let arc = manager.session_for(bot);
            let mut inner = arc.lock().await;
            inner.stopping = false;
            inner.state = ComputerSessionState::Off;
            inner.driver.available = false;
        }
        kumo_mcp::proxy::write_activity_stamp(&root, bot, Some(10), Some(20))
            .expect("write activity stamp");

        let ok = manager
            .apply_takeover(
                &deps,
                bot,
                ComputerMode::Computer,
                ComputerTakeoverAction::Take,
                "r-heal",
            )
            .await
            .expect("active external proxy session heals and applies Take");
        assert!(ok.applied);
        assert_eq!(ok.session.state, ComputerSessionState::UserDriving);
        assert_eq!(ok.session.holder, Some(ComputerControlHolder::User));

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dto_state_handles_user_during_starting_and_approval_pending() {
        let control = ComputerControl::new();
        let mut inner = SessionInner::new("bot_1");
        inner.state = ComputerSessionState::Starting;
        control.take("bot_1", "r1");
        let starting_user = inner.to_dto_with_approval(
            ComputerMode::Computer,
            Some(&control),
            true,
            false,
            Instant::now(),
        );
        assert_eq!(starting_user.state, ComputerSessionState::UserDriving);

        control.hand_back("bot_1", "r2");
        inner.state = ComputerSessionState::Ready;
        let approval_pending = inner.to_dto_with_approval(
            ComputerMode::Computer,
            Some(&control),
            true,
            true,
            Instant::now(),
        );
        assert_eq!(
            approval_pending.state,
            ComputerSessionState::ApprovalPending
        );
    }

    #[tokio::test]
    async fn stand_down_after_turn_clears_disconnected_and_respects_parked_calls() {
        let bot = "bot_1";
        let root = takeover_temp_root("stand-down-disc");
        let db = Db::open(root.join("kumo.db")).expect("file db");
        let fixture = TakeoverDepsFixture::new(root.clone(), db);
        let deps = fixture.deps();
        let control = Arc::new(ComputerControl::new());
        let manager = ready_takeover_manager(control.clone(), bot).await;

        let parked = control.note_parked(bot);
        manager
            .stand_down_after_turn(&deps, bot, ComputerMode::Computer)
            .await;
        assert_eq!(
            manager.session_for(bot).lock().await.state,
            ComputerSessionState::Ready,
            "stand_down_after_turn must not clear Ready while calls are parked"
        );
        drop(parked);

        manager.session_for(bot).lock().await.state = ComputerSessionState::Disconnected;
        manager
            .stand_down_after_turn(&deps, bot, ComputerMode::Computer)
            .await;
        assert_eq!(
            manager.session_for(bot).lock().await.state,
            ComputerSessionState::Off,
            "Disconnected stands down cleanly to Off at turn end"
        );

        drop(manager);
        drop(fixture);
        let _ = std::fs::remove_dir_all(&root);
    }
}
