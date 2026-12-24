use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use kumo_mcp::browser_registration::{
    browser_profile_dir, browser_server_id, clone_config_for, ensure_browser_clone_for,
    ensure_dirs_for_profile, playwright_mcp_missing_reason, resolve_browser_channel,
    resolve_browser_profile, resolve_playwright_mcp, BrowserCloneOutcome, PlaywrightMcpLookup,
};
use kumo_proto::{
    ArchivedBotSummary, BotDeleteMode, BotProfile, BrowserProfileKind, ClearChatResponse,
    ComputerMode, CreateBotRequest, DeleteArchivedResponse, DeleteBotRequest, DeleteBotResponse,
    McpServerStatus, MemoryItemDto, UpdateBotRequest, UpdateMemoryPinRequest,
};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::messages::remove_attachment_files;
use super::ApiError;
use crate::AppState;

#[derive(Debug, Serialize, Deserialize)]
pub struct CancelBotResponse {
    pub bot_id: String,
    pub cancelled: bool,
}

pub async fn list_bots(State(state): State<AppState>) -> Result<Json<Vec<BotProfile>>, ApiError> {
    Ok(Json(state.bot_manager.list_bots().await?))
}

pub async fn create_bot(
    State(state): State<AppState>,
    Json(req): Json<CreateBotRequest>,
) -> Result<(StatusCode, Json<BotProfile>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("bot name cannot be empty"));
    }
    let bot = state.bot_manager.create_bot(req).await?;
    // Registration spawns a node/Chrome child and can wait up to the MCP
    // manager's handshake timeout (30 s); the HTTP response must not block on
    // it. The allowlist write happens inside the same background pass.
    spawn_browser_clone_ensure(&state, &bot);
    // Computer warm-up (the PATCH twin in `update_bot`): a new bot —
    // in practice every new bot now, since the default mode is `Computer`
    // — gets its direct-shim registration + allowlist entry from a
    // background pass. `Vm` stays fail-closed until a real VM supervisor
    // is provisioned. Idempotent and cheap; the response never blocks
    // on the handshake, and a failure is only a WARN inside the pass.
    if matches!(bot.computer.mode, ComputerMode::Computer) {
        spawn_computer_clone_ensure(&state, &bot.id);
    }
    Ok((StatusCode::CREATED, Json(bot)))
}

pub async fn update_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotRequest>,
) -> Result<Json<BotProfile>, ApiError> {
    // AUDIT-SEC #3 (lost-update race): a clone ensure (browser or
    // computer) holds the per-bot clone lock across its whole
    // read → register → allowlist-write sequence, but this handler used
    // to write unconditionally outside that lock. Scenario: the ensure
    // reads mode `Computer` under the lock, the user PATCHes `Off`, then
    // the ensure allowlists from its stale snapshot — resurrecting
    // `Computer` + the shim entry and silently undoing the Off decision.
    // A PATCH that carries a `computer` block therefore takes the SAME
    // per-bot lock (`clone_lock_for`, the ensure lock domain) for the
    // whole handler: re-read, update and teardown serialize against any
    // in-flight ensure, which then re-reads the settled mode (an `Off`
    // re-read fails the ensure's allowlist write closed and removes its
    // just-registered clone). The lock was chosen over a CAS on the
    // ensure write because a compare-and-swap needs a store-level
    // conditional-update API that does not exist (and the ensure's
    // re-read-then-write window would remain open in the handler
    // anyway); the lock reuses the one serialization domain every
    // ensure already takes, with no proto/store change. Deadlock-free:
    // nothing under this guard re-takes the clone lock — the ensures
    // call `bot_manager.update_bot` directly, teardown's `stop` never
    // takes it, and the warm-ups below are plain `tokio::spawn`s whose
    // passes contend for the lock only after this handler returned.
    // PATCHes without a `computer` block keep the lock-free fast path.
    let _computer_guard = if req.computer.is_some() {
        Some(clone_lock_for(&id).lock_owned().await)
    } else {
        None
    };
    // The mode before this update decides whether the teardown below is a
    // switch *away* from Computer/Vm (an unrelated settings save on an
    // already-Off/Browser bot must not cancel a running turn). Read
    // under the guard above so it cannot be a stale pre-ensure snapshot.
    let previous_mode = state
        .bot_manager
        .get_bot(&id)
        .await
        .ok()
        .flatten()
        .map(|bot| bot.computer.mode);
    let updated = state
        .bot_manager
        .update_bot(&id, req)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("bot '{id}' not found")))?;
    if matches!(
        updated.computer.mode,
        ComputerMode::Off | ComputerMode::Browser
    ) {
        // Cancel the active turn first: a mode-off/Browser switch tears
        // the computer session down synchronously below, and a turn left
        // running against it would keep driving a surface that no longer
        // exists.
        if mode_switch_cancels_turn(previous_mode, updated.computer.mode) {
            state.agent_loop.cancel_turn(&updated.id);
        }
        // Hard teardown (contract §1.6): switching the mode off — or into
        // `Browser`, where the computer driver surface does not exist
        // (`start` 409s there) — stops any live computer session
        // synchronously, shim + daemon down. Without the `Browser` arm a
        // session started in `Computer` mode would keep living (and keep
        // being frameable) after the user left computer mode behind.
        // The `computer-<8>` allowlist entry deliberately stays (the mode
        // gate refuses calls while off/browser), so a later `start` in
        // `Computer`/`Vm` needs no rewrite.
        crate::computer::session::teardown_computer_session(
            &state,
            &updated.id,
            updated.computer.mode,
        )
        .await;
    }
    if !matches!(updated.computer.mode, ComputerMode::Off) {
        // `Browser` still drives the browser surface, so its clone ensure
        // runs as before — after the computer teardown above.
        spawn_browser_clone_ensure(&state, &updated);
    }
    if matches!(updated.computer.mode, ComputerMode::Computer) {
        // Mode-switch warm-up: a bot switched into Computer (e.g. one
        // created before computer mode existed) gets its direct-shim
        // registration + allowlist entry from this background pass, so
        // the computer tools exist before any explicit `start`. `Vm`
        // stays fail-closed until a real VM supervisor exists; `Off` /
        // `Browser` keep the teardown above and spawn nothing here. Boot
        // never does this (no silent auto-start); the request never
        // blocks on the handshake.
        spawn_computer_clone_ensure(&state, &updated.id);
    }
    Ok(Json(updated))
}

/// Whether a PATCH that lands on `Off`/`Browser` must cancel the active
/// turn before the computer teardown: only a switch *away* from
/// `Computer`/`Vm` (or an unknown previous mode, where the update still
/// succeeded) — a settings save that merely re-sends the current
/// `Off`/`Browser` mode leaves a running turn alone.
fn mode_switch_cancels_turn(previous: Option<ComputerMode>, updated: ComputerMode) -> bool {
    matches!(updated, ComputerMode::Off | ComputerMode::Browser)
        && match previous {
            Some(previous) => matches!(previous, ComputerMode::Computer | ComputerMode::Vm),
            None => true,
        }
}

/// Runs the browser-clone ensure pass off the request path.
///
/// `Off` skips the pass: the clone and its allowlist entry deliberately stay
/// put while computer use is off, so there is nothing to reconcile. Any
/// failure is a WARN inside the pass, never a failed create/update request.
fn spawn_browser_clone_ensure(state: &AppState, bot: &BotProfile) {
    if matches!(bot.computer.mode, ComputerMode::Off) {
        return;
    }
    let state = state.clone();
    let bot_id = bot.id.clone();
    tokio::spawn(async move {
        // A clone problem leaves the bot without browser tools but keeps the
        // profile usable for a later retry; it must never fail the request.
        let _ = ensure_browser_clone_for_bot(&state, &bot_id).await;
    });
}

/// How long a failed computer-clone warm-up suppresses repeat spawns
/// for the same bot: a missing/broken driver would otherwise turn every
/// PATCH (or create) into a fresh handshake attempt plus a WARN.
const COMPUTER_ENSURE_FAILURE_THROTTLE: Duration = Duration::from_secs(60);

/// Per-bot time of the last *failed* computer-clone ensure (see
/// [`COMPUTER_ENSURE_FAILURE_THROTTLE`]). Cleared on success and pruned on
/// bot teardown (`forget_computer_ensure_failure`).
static COMPUTER_ENSURE_LAST_FAILURE: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

fn computer_ensure_failures() -> &'static Mutex<HashMap<String, Instant>> {
    COMPUTER_ENSURE_LAST_FAILURE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn forget_computer_ensure_failure(bot_id: &str) {
    let Some(failures) = COMPUTER_ENSURE_LAST_FAILURE.get() else {
        return;
    };
    let mut guard = failures
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.remove(bot_id);
}

fn computer_ensure_recently_failed(
    failures: &HashMap<String, Instant>,
    bot_id: &str,
    now: Instant,
) -> bool {
    failures.get(bot_id).is_some_and(|failed_at| {
        now.saturating_duration_since(*failed_at) < COMPUTER_ENSURE_FAILURE_THROTTLE
    })
}

fn record_computer_ensure_failure(
    failures: &mut HashMap<String, Instant>,
    bot_id: &str,
    now: Instant,
) {
    failures.insert(bot_id.to_string(), now);
}

/// Runs the computer-clone lazy ensure off the request path (the
/// [`spawn_browser_clone_ensure`] twin): registration spawns the
/// direct-shim child and waits on its readiness probe, so the PATCH
/// response must not block on it. Any failure is a WARN inside the pass —
/// the bot keeps its persisted mode and usable profile, and a later
/// `start` (or turn bootstrap) retries the same idempotent ensure;
/// never a failed update request.
///
/// A failure is remembered per bot: repeat warm-ups within
/// [`COMPUTER_ENSURE_FAILURE_THROTTLE`] of the same failure do not spawn
/// again (and do not WARN again); a success clears the record.
fn spawn_computer_clone_ensure(state: &AppState, bot_id: &str) {
    {
        let failures = computer_ensure_failures();
        let guard = failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if computer_ensure_recently_failed(&guard, bot_id, Instant::now()) {
            debug!(
                bot_id = %bot_id,
                "computer clone ensure skipped: a recent warm-up already failed for this bot"
            );
            return;
        }
    }
    let state = state.clone();
    let bot_id = bot_id.to_string();
    tokio::spawn(async move {
        match crate::computer::session::ensure_computer_registered(&state, &bot_id).await {
            Ok(_) => {
                let failures = computer_ensure_failures();
                let mut guard = failures
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.remove(&bot_id);
            }
            Err(err) => {
                let failures = computer_ensure_failures();
                let mut guard = failures
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                record_computer_ensure_failure(&mut guard, &bot_id, Instant::now());
                drop(guard);
                warn!(
                    bot_id = %bot_id,
                    error = %err,
                    "computer clone ensure after mode switch failed; computer tools stay \
                     unavailable until a later start/bootstrap retries"
                );
            }
        }
    });
}

/// Registers the per-bot Playwright MCP clone and puts its id on
/// `bot.computer.mcp_servers`, for any bot whose computer mode is on —
/// `Browser`, `Computer`, and `Vm` alike, because all three modes drive the
/// same browser surface (browser is the first access layer of computer use,
/// and `kumo-agent`'s surface gate keys off the `browser-` prefix, not the
/// mode variant).
///
/// Idempotent and safe on every create/update plus once at daemon start (see
/// [`sweep_browser_clones`]): a live `Connected` clone whose
/// `--user-data-dir` still matches the bot's current profile kind is never
/// touched, a tracked clone whose profile kind changed (in either
/// direction) is replaced even while `Connected`, a tracked-but-dead clone
/// (`Error` / `Disconnected`, e.g. the node process died with the previous
/// daemon) is re-registered, and a missing clone is registered fresh.
///
/// Per-bot serialization closes the get-before-add TOCTOU window in
/// `ensure_browser_clone_for`: concurrent updates for one bot cannot spawn two
/// clones, while unrelated bots stay fully parallel. The profile is re-read
/// under the lock so the allowlist write builds on the latest persisted config
/// instead of overwriting a concurrent sibling change.
///
/// Returns the updated profile on success; `None` means no clone is
/// registered or allowlisted (missing CLI, directory failure, or a
/// persistence failure — each already WARNed).
async fn ensure_browser_clone_for_bot(state: &AppState, bot_id: &str) -> Option<BotProfile> {
    let Some(home) = resolve_data_home(state).await else {
        warn!(
            bot_id = %bot_id,
            "daemon data home is unknown (in-memory database); browser clone not registered"
        );
        return None;
    };
    ensure_browser_clone_at(state, bot_id, &home).await
}

/// Shared ensure body: takes an already resolved data home so the restart
/// sweep resolves it once for the whole roster instead of once per bot.
/// Callers must hold nothing that could re-enter this pass for the same bot.
async fn ensure_browser_clone_at(
    state: &AppState,
    bot_id: &str,
    home: &FsPath,
) -> Option<BotProfile> {
    let lock = clone_lock_for(bot_id);
    let _guard = lock.lock_owned().await;

    let bot = match state.bot_manager.get_bot(bot_id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => {
            warn!(bot_id = %bot_id, "bot vanished before the browser clone was ensured");
            return None;
        }
        Err(err) => {
            warn!(
                bot_id = %bot_id,
                error = %err,
                "failed to read bot for browser clone ensure"
            );
            return None;
        }
    };

    if matches!(bot.computer.mode, ComputerMode::Off) {
        return Some(bot);
    }

    let outcome = ensure_browser_clone_for(
        &state.mcp_manager,
        bot_id,
        home,
        bot.computer.browser_profile,
    )
    .await;
    let server_id = match outcome {
        BrowserCloneOutcome::Registered { server_id } => server_id,
        BrowserCloneOutcome::AlreadyRegistered { server_id } => {
            // `ensure_browser_clone_for` trusts any tracked id, including one
            // whose process is gone or whose template still drives the
            // previous profile kind. Revive a dead clone explicitly so it
            // never leaves the bot with a stale allowlist and zero tools,
            // and replace a clone whose `--user-data-dir` no longer matches
            // the bot's current profile — Isolated -> Real must not keep
            // driving the per-bot dir, and Real -> Isolated must never keep
            // driving the user's real dir — even while it is `Connected`.
            let status = state
                .mcp_manager
                .get_server(&server_id)
                .await
                .map(|s| s.status);
            let dead = clone_needs_revival(status);
            let mismatch = tracked_clone_profile_mismatch(
                state,
                bot_id,
                home,
                &server_id,
                bot.computer.browser_profile,
            )
            .await;
            if dead || mismatch {
                if mismatch {
                    // Replace outright: stop the old-profile process first,
                    // then register the new template under the same id.
                    state.mcp_manager.remove_server(&server_id).await;
                }
                if !revive_browser_clone(
                    state,
                    bot_id,
                    home,
                    &server_id,
                    bot.computer.browser_profile,
                )
                .await
                {
                    // Revival refused before any (re)registration: do not
                    // add this id to the allowlist. Tracking state after a
                    // refusal depends on the path (see `revive_browser_clone`):
                    // a dead-only refusal leaves the old dead config tracked,
                    // a mismatch refusal already removed the old config.
                    return None;
                }
            }
            server_id
        }
        // Fail-closed: for a `Real` bot the reason names the missing/locked
        // profile, and this pass registers and allowlists nothing — never a
        // silent isolated substitute. A clone tracked by an earlier pass is
        // left tracked (and any existing allowlist entry stays) until a
        // later pass can resolve again. Exactly one WARN names the reason:
        // the kumo-mcp ensure already emitted it for every `MissingCli`
        // cause (profile, entry point, channel), so the handler deliberately
        // does not repeat it here.
        BrowserCloneOutcome::MissingCli { .. } => {
            return None;
        }
        BrowserCloneOutcome::DirError { .. } => {
            return None;
        }
    };

    if bot.computer.mcp_servers.iter().any(|id| id == &server_id) {
        return Some(bot);
    }

    let mut computer = bot.computer.clone();
    computer.mcp_servers.push(server_id.clone());
    match state
        .bot_manager
        .update_bot(
            bot_id,
            UpdateBotRequest {
                computer: Some(computer),
                ..Default::default()
            },
        )
        .await
    {
        Ok(Some(updated)) => Some(updated),
        Ok(None) => {
            warn!(bot_id = %bot_id, "bot vanished before the browser clone was allowlisted");
            None
        }
        Err(err) => {
            warn!(
                bot_id = %bot_id,
                error = %err,
                "failed to allowlist the browser clone; clone stays registered but unused"
            );
            None
        }
    }
}

/// Whether a tracked clone must be re-registered instead of trusted.
///
/// `Connected` and `Starting` are live work and are never disturbed; `Error`
/// and `Disconnected` mean the process is gone (crash, failed handshake, or a
/// daemon shutdown that cleared scopes). `None` never reaches this decision on
/// a tracked path, and is treated as alive so an id is never dropped silently.
fn clone_needs_revival(status: Option<McpServerStatus>) -> bool {
    matches!(
        status,
        Some(McpServerStatus::Error | McpServerStatus::Disconnected)
    )
}

/// The `--user-data-dir=<dir>` value in a tracked clone config's args.
fn registered_user_data_dir(args: &[String]) -> Option<&str> {
    args.iter()
        .find_map(|arg| arg.strip_prefix("--user-data-dir="))
}

/// Whether a tracked clone's `--user-data-dir` differs from `expected`.
///
/// A missing argument (dead/hand-written config) never matches.
fn clone_profile_mismatch(registered: Option<&str>, expected: &FsPath) -> bool {
    let expected = expected.display().to_string();
    registered != Some(expected.as_str())
}

/// Compares the tracked clone's `--user-data-dir` with the directory the
/// bot's current profile kind resolves to today.
///
/// An unresolvable expected profile (missing/locked `Real`) counts as a
/// mismatch: it cannot be what the tracked clone drives, and the revival
/// that follows fails closed with its own WARN. No WARN is emitted here.
async fn tracked_clone_profile_mismatch(
    state: &AppState,
    bot_id: &str,
    home: &FsPath,
    server_id: &str,
    profile_kind: BrowserProfileKind,
) -> bool {
    let expected = match resolve_browser_profile(home, bot_id, profile_kind) {
        Ok(plan) => plan.dir().to_path_buf(),
        Err(_) => return true,
    };
    let registered = state
        .mcp_manager
        .config_for_server(server_id)
        .await
        .and_then(|config| registered_user_data_dir(&config.args).map(str::to_owned));
    clone_profile_mismatch(registered.as_deref(), &expected)
}

/// Re-registers a dead or profile-mismatched clone with the live template.
///
/// Keeps the same id (the allowlist entry is unchanged), drops the old scope
/// (if any) and respawns the node process. Returns `true` iff a new config
/// is now tracked in the manager — the handshake outcome does not change
/// that verdict (same rule as fresh registration: an `Error` summary still
/// leaves an enabled, allowlistable config tracked, WARNed once). Returns
/// `false` when a resolution or directory gate refuses before any
/// (re)registration: the caller must not add the id to the allowlist then.
///
/// Tracking state after a `false` return honest to the paths: on the
/// dead-only path the old dead config stays tracked, untouched, for the
/// next ensure pass to retry; on the profile-mismatch path the caller has
/// already removed the old config, so nothing stays tracked.
///
/// The profile kind is carried through: a `Real` bot is revived against the
/// user's own Chrome dir and fails closed (no registration, no silent
/// isolated fallback) when that dir is missing or locked, exactly like the
/// ensure pass that reached this revive.
async fn revive_browser_clone(
    state: &AppState,
    bot_id: &str,
    home: &FsPath,
    server_id: &str,
    profile_kind: BrowserProfileKind,
) -> bool {
    let profile = match resolve_browser_profile(home, bot_id, profile_kind) {
        Ok(profile) => profile,
        Err(err) => {
            warn!(
                bot_id = %bot_id,
                server_id = %server_id,
                profile_kind = ?profile_kind,
                reason = %err.reason(),
                "browser clone revival refused; browser tools stay unavailable until the profile is usable"
            );
            return false;
        }
    };
    let playwright = match resolve_playwright_mcp(home) {
        PlaywrightMcpLookup::Found(playwright) => playwright,
        PlaywrightMcpLookup::Missing { checked } => {
            warn!(
                bot_id = %bot_id,
                server_id = %server_id,
                reason = %playwright_mcp_missing_reason(&checked),
                "browser clone revival refused; browser tools stay unavailable"
            );
            return false;
        }
    };
    let channel = match resolve_browser_channel() {
        Ok(channel) => channel,
        Err(err) => {
            warn!(
                bot_id = %bot_id,
                server_id = %server_id,
                reason = %err.reason(),
                "browser clone revival refused; browser tools stay unavailable"
            );
            return false;
        }
    };
    // Same directory rule (and `Real`-profile WARN) as registration, via the
    // shared helper: the isolated profile dir is ours to create; a real
    // profile already exists, so only its output dir is new.
    if let Err((path, err)) = ensure_dirs_for_profile(home, bot_id, &profile) {
        warn!(
            bot_id = %bot_id,
            server_id = %server_id,
            path = %path.display(),
            error = %err,
            "browser clone revival refused: failed to create browser profile/output dirs"
        );
        return false;
    }
    let config = clone_config_for(bot_id, home, &playwright, &profile, channel, true);
    let summary = state.mcp_manager.add_or_update_server(config).await;
    if summary.status == McpServerStatus::Error {
        warn!(
            bot_id = %bot_id,
            server_id = %server_id,
            error = ?summary.error_message,
            "browser clone re-registration failed; browser tools stay unavailable until the next retry"
        );
    } else {
        info!(
            bot_id = %bot_id,
            server_id = %server_id,
            status = ?summary.status,
            "revived dead browser clone"
        );
    }
    // The new config is tracked either way (see doc comment): an `Error`
    // handshake keeps the enabled config, exactly like fresh registration.
    true
}

/// Per-bot lock map for [`ensure_browser_clone_for_bot`].
///
/// One `Mutex` per bot id; the outer lock only guards the map lookup.
/// Entries are pruned by [`forget_clone_lock`] during bot teardown
/// (archive/delete — see `teardown_browser_clone`); an entry for a live
/// bot is as bounded as the bot table itself.
static BOT_CLONE_LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();

pub(crate) fn clone_lock_for(bot_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    let locks = BOT_CLONE_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = locks
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .entry(bot_id.to_string())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

/// Drops `bot_id`'s entry from [`BOT_CLONE_LOCKS`] (AUDIT-LIFE lock
/// pruning). Callers must not hold the per-bot guard any more — the
/// prune runs at the very end of `teardown_browser_clone`, after the
/// guard drops. Any `Arc` a queued ensure already cloned stays valid
/// and usable; it is simply no longer reachable from the map, so the
/// next `clone_lock_for` for a restored id creates a fresh lock.
fn forget_clone_lock(bot_id: &str) {
    let Some(locks) = BOT_CLONE_LOCKS.get() else {
        return;
    };
    let mut guard = locks
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.remove(bot_id);
}

/// The daemon data home (`--data-dir`), read from SQLite's own view of its
/// main database file: the home is the directory that holds `kumo.db`, so no
/// path is guessed here. An in-memory database (tests) has no file and thus
/// no home; callers then skip filesystem-backed registration instead of
/// inventing a fallback directory.
pub(crate) async fn resolve_data_home(state: &AppState) -> Option<PathBuf> {
    let db_file = state
        .db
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
    let parent = FsPath::new(&db_file).parent()?;
    std::path::absolute(parent).ok()
}

/// Result of the daemon-start browser clone sweep, logged by `kumod` and
/// asserted by tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserCloneSweep {
    /// Bots whose computer mode is not `Off` (the sweep targets).
    pub targeted: usize,
    /// Targets whose clone is registered and allowlisted after the pass.
    pub ensured: usize,
    /// Targets whose clone could not be ensured (each already WARNed).
    pub failed: usize,
    /// The data home was unknown, so no clone could be checked.
    pub skipped_no_home: bool,
    /// The Playwright MCP entry point is missing — the CLI itself or the
    /// `node` runtime it needs to run (`cli.js` is only usable with `node`
    /// on `PATH`); every target was skipped and counted here.
    pub skipped_missing_cli: usize,
}

/// Registers every bot's browser clone once at daemon start.
///
/// The MCP registry is process-local: after a `kumod` restart the manager is
/// empty while the persisted allowlist still names the clone on every
/// computer-enabled bot. Without this pass the bot starts with a stale
/// allowlist, no registered clone, and zero browser tools — and nothing says
/// so. The sweep is sequential on purpose (no stampede of node/Chrome
/// processes at boot) and runs off the request path (see bootstrap), so a
/// restart never waits for it.
///
/// A missing CLI skips the whole roster with one WARN instead of one WARN per
/// bot; every other failure is contained per bot.
pub async fn sweep_browser_clones(state: AppState) -> BrowserCloneSweep {
    let mut report = BrowserCloneSweep::default();

    let bots = match state.bot_manager.list_bots().await {
        Ok(bots) => bots,
        Err(err) => {
            warn!(error = %err, "browser clone startup sweep skipped: failed to read bots");
            return report;
        }
    };

    let targets = browser_clone_targets(&bots);
    report.targeted = targets.len();
    if targets.is_empty() {
        return report;
    }

    let Some(home) = resolve_data_home(&state).await else {
        warn!(
            targeted = report.targeted,
            "browser clone startup sweep skipped: daemon data home is unknown"
        );
        report.skipped_no_home = true;
        return report;
    };

    // Profile kinds are resolved per bot inside the ensure pass (each bot is
    // re-read under its lock and its `browser_profile` passed on), so this
    // precheck stays profile-independent: a missing Playwright MCP entry
    // point (or the `node` runtime it needs) could not register any clone,
    // `Real` or `Isolated` alike — every target lands in
    // `skipped_missing_cli`.
    if let PlaywrightMcpLookup::Missing { checked } = resolve_playwright_mcp(&home) {
        warn!(
            reason = %playwright_mcp_missing_reason(&checked),
            targeted = report.targeted,
            "browser clone startup sweep skipped: Playwright MCP is missing"
        );
        report.skipped_missing_cli = report.targeted;
        return report;
    }

    for bot in targets {
        if ensure_browser_clone_at(&state, &bot.id, &home)
            .await
            .is_some()
        {
            report.ensured += 1;
        } else {
            report.failed += 1;
        }
    }

    report
}

/// Bots the restart sweep must ensure: every mode that drives the browser
/// surface (`Browser`, `Computer`, `Vm`). `Off` keeps its clone and allowlist
/// entry untouched by design, so it is never a target.
fn browser_clone_targets(bots: &[BotProfile]) -> Vec<&BotProfile> {
    bots.iter()
        .filter(|bot| !matches!(bot.computer.mode, ComputerMode::Off))
        .collect()
}

/// Result of the daemon-start computer clone sweep, logged by `kumod`
/// and asserted by tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputerCloneSweep {
    /// Bots in `Computer`/`Vm` mode (the sweep targets).
    pub targeted: usize,
    /// Targets whose computer clone is registered and allowlisted.
    pub ensured: usize,
    /// Targets whose clone could not be ensured (each already WARNed).
    pub failed: usize,
}

/// Registers every `Computer`/`Vm` bot's direct-shim clone once at
/// daemon start (the [`sweep_browser_clones`] twin).
///
/// The MCP registry is process-local: after a restart the manager holds
/// no computer clone while the persisted allowlist may still name one
/// (`computer-<8>`), so the bot reports its driver as ready yet has zero
/// computer tools. Re-registering here restores the tool surface without
/// starting a session — `ensure_computer_registered` registers and
/// allowlists only, it never claims/commits one, so no silent
/// auto-start happens. Sequential on purpose (no boot stampede) and run
/// off the request path (see bootstrap); each failure is a single WARN
/// and never fails the sweep or the daemon.
pub async fn sweep_computer_clones(state: AppState) -> ComputerCloneSweep {
    let mut report = ComputerCloneSweep::default();

    let bots = match state.bot_manager.list_bots().await {
        Ok(bots) => bots,
        Err(err) => {
            warn!(error = %err, "computer clone startup sweep skipped: failed to read bots");
            return report;
        }
    };

    let targets = computer_clone_targets(&bots);
    report.targeted = targets.len();

    for bot in targets {
        match crate::computer::session::ensure_computer_registered(&state, &bot.id).await {
            Ok(_) => report.ensured += 1,
            Err(err) => {
                report.failed += 1;
                warn!(
                    bot_id = %bot.id,
                    error = %err,
                    "computer clone startup sweep failed for this bot; computer tools \
                     stay unavailable until a later start/bootstrap retries"
                );
            }
        }
    }

    report
}

/// Bots the computer restart sweep must ensure: `Computer` only. `Vm`
/// stays fail-closed until a VM supervisor exists, and `Off`/`Browser`
/// never drive the direct-shim surface, so none of them are targets.
fn computer_clone_targets(bots: &[BotProfile]) -> Vec<&BotProfile> {
    bots.iter()
        .filter(|bot| matches!(bot.computer.mode, ComputerMode::Computer))
        .collect()
}

pub async fn set_primary_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BotProfile>, ApiError> {
    let updated = state.bot_manager.set_primary(&id).await?;
    Ok(Json(updated))
}

/// Deletes a bot: archive soft-deletes it and archives its messages,
/// complete permanently removes bot, messages, and memories. The
/// primary bot is refused with 409.
pub async fn delete_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DeleteBotRequest>,
) -> Result<Json<DeleteBotResponse>, ApiError> {
    // Cancel any active turn first: nothing may keep writing (or driving
    // the bot's clone) while the bot, its messages and its files go away.
    state.agent_loop.cancel_turn(&id);
    // Complete mode removes the files too; archive keeps them with the bot.
    let paths = if req.mode == BotDeleteMode::Complete {
        state
            .db
            .list_attachments_for_bot(&id)
            .await?
            .iter()
            .map(|a| a.rel_path.clone())
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    // Permanent deletes drop the bot row (cascading checkpoint rows), so the
    // turn snapshot directories must be purged first while their rows exist.
    if req.mode == BotDeleteMode::Complete {
        let _ = state.agent_loop.purge_checkpoints_for_bot(&id).await?;
    }
    let resp = state.bot_manager.delete_bot(&id, req.mode).await?;
    remove_attachment_files(&state, &paths).await;
    // Archive stops the clone process but keeps `computer/<bot_id>` on disk;
    // a complete delete removes the profile (and its cookies) with the bot.
    teardown_browser_clone(&state, &id, matches!(req.mode, BotDeleteMode::Complete)).await;
    Ok(Json(resp))
}

/// Lists soft-deleted (archived) bots with archived-message counts.
pub async fn list_archived_bots(
    State(state): State<AppState>,
) -> Result<Json<Vec<ArchivedBotSummary>>, ApiError> {
    Ok(Json(state.bot_manager.list_archived_bots().await?))
}

/// Permanently deletes an archived bot (complete mode).
pub async fn delete_archived_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteBotResponse>, ApiError> {
    // Same cancel-first rule as `delete_bot` (an archived bot should have
    // no live turn, but the permanent delete must not race one).
    state.agent_loop.cancel_turn(&id);
    let paths = state
        .db
        .list_attachments_for_bot(&id)
        .await?
        .iter()
        .map(|a| a.rel_path.clone())
        .collect::<Vec<_>>();
    // Permanent delete: remove checkpoint rows and snapshot dirs before the
    // bot row cascades away.
    let _ = state.agent_loop.purge_checkpoints_for_bot(&id).await?;
    let resp = state.bot_manager.delete_archived_bot(&id).await?;
    remove_attachment_files(&state, &paths).await;
    // A permanent delete from the archive must also remove the profile the
    // archive pass deliberately kept.
    teardown_browser_clone(&state, &id, true).await;
    Ok(Json(resp))
}

/// Stops the bot's browser clone process and, for permanent deletes, removes
/// its `<home>/computer/<bot_id>` directory (profile + output, including the
/// cookies stored in the profile).
///
/// Archive passes `remove_profile = false`: the node process is stopped so no
/// orphan keeps the deleted bot's browser alive, while the profile stays on
/// disk so the same signed-in browser is reused if the bot is restored.
async fn teardown_browser_clone(state: &AppState, bot_id: &str, remove_profile: bool) {
    // Computer session first (contract §1.6): archive/delete stops the
    // computer daemon + shim too, and the session record is forgotten so
    // no per-bot state outlives the bot. The `computer/<bot_id>` directory
    // (incl. `cua-driver-home`) follows the same archive/delete rule as
    // the browser profile below.
    crate::computer::session::teardown_computer_session(state, bot_id, ComputerMode::Off).await;
    state.computer_sessions.forget(bot_id);

    // Serialize with the ensure pass: an in-flight ensure for this bot must
    // not re-register a clone after the teardown removed it, and a queued
    // ensure re-reads the bot under the lock (gone -> exits) so a deleted bot
    // can never spawn a browser after its delete response.
    let lock = clone_lock_for(bot_id);
    let _guard = lock.lock_owned().await;

    let server_id = browser_server_id(bot_id);
    if state.mcp_manager.remove_server(&server_id).await {
        info!(
            bot_id = %bot_id,
            server_id = %server_id,
            remove_profile,
            "stopped browser clone for deleted bot"
        );
    }

    if remove_profile {
        // In-memory databases (tests) have no home, and then there is no
        // profile directory to remove; the clone process was still
        // stopped above.
        if let Some(home) = resolve_data_home(state).await {
            remove_bot_computer_dir(&bot_computer_dir(&home, bot_id), bot_id).await;
        }
    }
    drop(_guard);

    // AUDIT-LIFE (lock pruning): the bot is gone (archived or permanently
    // deleted), so its per-bot clone-lock entry must not outlive it in
    // `BOT_CLONE_LOCKS` forever. Pruned only here, after the guard is
    // released and all teardown work is done: a queued ensure still
    // holding the old `Arc` re-reads the bot under that lock and exits
    // (deleted), and any later ensure for a restored id simply creates
    // a fresh lock via `clone_lock_for`. The agent-side `bot_locks`
    // counterpart lives in `kumo-agent` (outside this file's ownership)
    // and is intentionally not pruned from here.
    forget_clone_lock(bot_id);
    forget_computer_ensure_failure(bot_id);
}

/// `<home>/computer/<bot_id>`, the parent of the profile/output dirs that
/// `kumo-mcp` helpers return. kumo-mcp exposes no helper for the parent yet
/// (candidate for one); deriving it from the profile path keeps the layout in
/// one place. This is deliberately the only tree a complete delete removes:
/// a `Real` profile lives in the user's own Chrome dir, outside `<home>`,
/// and is never resolved (let alone deleted) here.
fn bot_computer_dir(home: &FsPath, bot_id: &str) -> PathBuf {
    browser_profile_dir(home, bot_id)
        .parent()
        .map(FsPath::to_path_buf)
        .unwrap_or_else(|| home.join("computer").join(bot_id))
}

/// Removes the bot's computer dir with a short retry budget: a node/Chrome
/// process that was just killed can hold Windows file handles for a moment.
/// A failure leaves files on disk but never fails the delete response.
async fn remove_bot_computer_dir(path: &FsPath, bot_id: &str) {
    const ATTEMPTS: usize = 4;
    const BACKOFF: Duration = Duration::from_millis(250);

    for attempt in 1..=ATTEMPTS {
        match tokio::fs::remove_dir_all(path).await {
            Ok(()) => {
                info!(bot_id = %bot_id, path = %path.display(), "removed browser profile dir");
                return;
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(err) if attempt == ATTEMPTS => {
                warn!(
                    bot_id = %bot_id,
                    path = %path.display(),
                    error = %err,
                    "failed to remove browser profile dir; files left on disk"
                );
                return;
            }
            Err(_) => tokio::time::sleep(BACKOFF * attempt as u32).await,
        }
    }
}

/// Clears a bot's chat: durable facts are flushed to memory first, then the active
/// messages are archived (kept in the vault) and the bot compaction state is reset.
/// The bot's persistent ACP external session is invalidated too, so the next
/// external turn starts a brand-new agent session instead of resuming the old one.
pub async fn clear_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ClearChatResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    if state.agent_loop.is_turn_active(&id) {
        return Err(ApiError::conflict(
            "cannot clear a bot chat while a turn is running",
        ));
    }
    let flushed_memories = state.agent_loop.flush_bot_facts(&id).await?;
    let archived_messages = state.db.archive_bot_messages(&id).await?;
    state.db.update_bot_compaction(&id, None, None).await?;
    state.agent_loop.invalidate_external_session(&id).await?;
    let _ = state.agent_loop.purge_checkpoints_for_bot(&id).await?;
    Ok(Json(ClearChatResponse {
        bot_id: id,
        archived_messages,
        flushed_memories,
    }))
}

pub async fn list_bot_memories(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<MemoryItemDto>>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    Ok(Json(state.db.list_memories(&id, None, 100).await?))
}

pub async fn delete_archived_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteArchivedResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let paths = state
        .db
        .list_attachments_for_archived_messages(&id)
        .await?
        .iter()
        .map(|a| a.rel_path.clone())
        .collect::<Vec<_>>();
    let deleted = state.db.delete_archived_messages(&id).await?;
    remove_attachment_files(&state, &paths).await;
    Ok(Json(DeleteArchivedResponse { deleted }))
}

pub async fn update_memory_pin(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateMemoryPinRequest>,
) -> Result<Json<MemoryItemDto>, ApiError> {
    let updated = state
        .db
        .set_memory_pinned(&id, req.pinned)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("memory '{id}' not found")))?;
    Ok(Json(updated))
}

pub async fn cancel_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CancelBotResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let cancelled = state.agent_loop.cancel_turn(&id);
    Ok(Json(CancelBotResponse {
        bot_id: id,
        cancelled,
    }))
}

#[cfg(test)]
mod browser_registration_tests {
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    use axum::extract::State;
    use kumo_agent::{AgentConfig, AgentLoop};
    use kumo_bots::BotManager;
    use kumo_external::ExternalAgentManager;
    use kumo_hooks::PluginManager;
    use kumo_mcp::browser_registration::{
        browser_output_dir, browser_profile_dir, browser_server_id, pinned_browser_cli_path,
        BROWSER_MCP_CLI_ENV, CHROME_USER_DATA_DIR_ENV, LEGACY_BROWSER_MCP_ENV,
    };
    use kumo_mcp::computer_registration::{
        computer_server_id, pinned_driver_path, COMPUTER_DRIVER_BIN_ENV,
    };
    use kumo_mcp::McpManager;
    use kumo_memory::{MemoryConfig, MemoryEngine};
    use kumo_proto::{BotRole, ComputerConfig, EventEnvelope, McpServerConfig, ProviderKind};
    use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
    use kumo_security::{ApprovalGate, Vault};
    use kumo_store::Db;
    use tokio::sync::broadcast;
    use uuid::Uuid;

    use super::*;
    use crate::ServerLimits;

    struct Harness {
        state: AppState,
        root: PathBuf,
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// File-backed database on purpose: the handler derives the data home
    /// from the live `kumo.db` file, so the harness must mirror a real daemon
    /// rather than an in-memory test database.
    async fn harness() -> Harness {
        let root =
            std::env::temp_dir().join(format!("kumo_bots_browser_{}", Uuid::new_v4().simple()));
        let plugins_dir = root.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();

        // These tests own the CLI path: a developer's real override must
        // not spawn a real Playwright server behind the fake pinned path
        // used here. Both variable names are cleared — the current
        // `KUMO_PLAYWRIGHT_MCP` (via the `BROWSER_MCP_CLI_ENV` alias) and
        // the deprecated `KUMO_BROWSER_MCP_CLI` (`LEGACY_BROWSER_MCP_ENV`),
        // which the resolver still honours when the new name is unset.
        std::env::remove_var(BROWSER_MCP_CLI_ENV);
        std::env::remove_var(LEGACY_BROWSER_MCP_ENV);

        let db = Db::open(root.join("kumo.db")).unwrap();
        let vault = Vault::open(root.join("vault.json"), Some("test-master-key")).unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
        let approval_gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let plugin_manager = PluginManager::new(
            &plugins_dir,
            db.clone(),
            vault.clone(),
            approval_gate.clone(),
            event_tx.clone(),
        );
        let memory = MemoryEngine::new(
            db.clone(),
            plugin_manager.clone(),
            event_tx.clone(),
            MemoryConfig::default(),
        );
        let bot_manager = BotManager::new(db.clone(), event_tx.clone());
        let mcp_manager = McpManager::new();
        let external_agents =
            ExternalAgentManager::new(vault.clone(), approval_gate.clone(), &root, db.clone());
        let agent_loop = AgentLoop::new(
            db.clone(),
            vault.clone(),
            approval_gate.clone(),
            plugin_manager.clone(),
            memory.clone(),
            bot_manager.clone(),
            event_tx.clone(),
            &root,
            AgentConfig::default(),
        );

        let state = AppState {
            db,
            vault: vault.clone(),
            approval_gate,
            plugin_manager,
            memory,
            bot_manager,
            agent_loop,
            mcp_manager,
            external_agents,
            quota_prober: None,
            provider_login: ProviderLoginManager::new(vault),
            provider_install: ProviderInstallManager::new(),
            event_tx,
            started_at: Instant::now(),
            server_limits: ServerLimits::default(),
            computer_control: None,
            computer_sessions: crate::computer::ComputerSessionManager::new(None),
            clocks_sink: Arc::new(kumo_computer::clocks::SixClocksSink::new(
                root.join("clocks"),
            )),
        };
        Harness { state, root }
    }

    fn write_fake_cli(root: &FsPath) {
        let cli = pinned_browser_cli_path(root);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(cli, "// fake playwright mcp cli\n").unwrap();
    }

    fn create_request(name: &str, computer: Option<ComputerConfig>) -> CreateBotRequest {
        CreateBotRequest {
            name: name.into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-v1".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "test bot".into(),
            is_primary: Some(false),
            enabled_plugins: Some(Vec::new()),
            max_delegation_depth: Some(2),
            appearance: None,
            computer,
        }
    }

    fn computer_config(mode: ComputerMode) -> ComputerConfig {
        ComputerConfig {
            mode,
            ..Default::default()
        }
    }

    fn computer_config_with_profile(
        mode: ComputerMode,
        browser_profile: BrowserProfileKind,
    ) -> ComputerConfig {
        ComputerConfig {
            mode,
            browser_profile,
            ..Default::default()
        }
    }

    /// Serializes the `Real`-profile tests: they point
    /// `KUMO_CHROME_USER_DATA_DIR` at simulated dirs and the variable is
    /// process-wide. `Isolated` tests are unaffected (the resolver ignores
    /// the variable for isolated profiles), so only these tests take the lock.
    fn real_profile_env_lock() -> &'static tokio::sync::Mutex<()> {
        static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
    }

    /// RAII guard for `KUMO_CHROME_USER_DATA_DIR`: captures the prior value
    /// before setting, and restores it (or removes the variable) on drop —
    /// including on panic/unwind, so a failed assert in a `Real` test can
    /// never leak the simulated dir into parallel tests process-wide.
    ///
    /// Usage: take [`real_profile_env_lock`] first, then
    /// `ChromeUserDataDirGuard::set_to(&dir)`; the guard stays alive until
    /// the end of the test, after every assertion that must observe the
    /// variable still set.
    struct ChromeUserDataDirGuard {
        prior: Option<std::ffi::OsString>,
    }

    impl ChromeUserDataDirGuard {
        fn set_to(dir: &FsPath) -> Self {
            let prior = std::env::var_os(CHROME_USER_DATA_DIR_ENV);
            std::env::set_var(CHROME_USER_DATA_DIR_ENV, dir);
            Self { prior }
        }
    }

    impl Drop for ChromeUserDataDirGuard {
        fn drop(&mut self) {
            match &self.prior {
                Some(value) => std::env::set_var(CHROME_USER_DATA_DIR_ENV, value),
                None => std::env::remove_var(CHROME_USER_DATA_DIR_ENV),
            }
        }
    }

    /// Minimal MCP-speaking fake CLI: answers `initialize` and `tools/list`
    /// so a registration reaches `Connected` — needed to prove a profile
    /// switch replaces a *live* clone, not only a dead one.
    const LIVE_FAKE_CLI_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  if (msg.method === "initialize") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0", id: msg.id,
      result: {
        protocolVersion: "2024-11-05",
        capabilities: { tools: {} },
        serverInfo: { name: "fake-playwright", version: "0" }
      }
    }) + "\n");
  } else if (msg.method === "tools/list") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0", id: msg.id,
      result: { tools: [{
        name: "browser_navigate",
        description: "fake navigate",
        inputSchema: { type: "object" }
      }] }
    }) + "\n");
  }
});
"#;

    fn write_live_fake_cli(root: &FsPath) {
        let cli = pinned_browser_cli_path(root);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(cli, LIVE_FAKE_CLI_JS).unwrap();
    }

    fn config_user_data_dir(config: &McpServerConfig) -> Option<String> {
        registered_user_data_dir(&config.args).map(str::to_owned)
    }

    async fn clone_config(state: &AppState, bot_id: &str) -> McpServerConfig {
        let server_id = browser_server_id(bot_id);
        state
            .mcp_manager
            .enabled_configs()
            .await
            .into_iter()
            .find(|config| config.id == server_id)
            .expect("the clone stays tracked")
    }

    fn profile_with_mode(id: &str, mode: ComputerMode) -> BotProfile {
        BotProfile {
            id: id.into(),
            name: id.into(),
            role: BotRole::Worker,
            provider: ProviderKind::OpenAiCompat,
            model: "test-v1".into(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: false,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 2,
            appearance: Default::default(),
            computer: computer_config(mode),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    /// The handler path registers in a background task, so allowlist writes
    /// are eventually consistent; poll the persisted profile with a hard
    /// deadline instead of assuming the response already carried the clone id.
    async fn wait_for_clone_allowlist(state: &AppState, bot_id: &str) -> BotProfile {
        let server_id = browser_server_id(bot_id);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(bot) = state.bot_manager.get_bot(bot_id).await.unwrap() {
                if bot.computer.mcp_servers.iter().any(|id| id == &server_id) {
                    return bot;
                }
            }
            assert!(
                Instant::now() < deadline,
                "browser clone for {bot_id} was never allowlisted"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test]
    async fn create_in_browser_mode_registers_clone_dirs_and_allowlist() {
        let h = harness().await;
        write_fake_cli(&h.root);

        let (status, Json(bot)) = create_bot(
            State(h.state.clone()),
            Json(create_request(
                "Browser Bot",
                Some(computer_config(ComputerMode::Browser)),
            )),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(bot.computer.mode, ComputerMode::Browser);
        // The response returns before the MCP handshake; the clone and its
        // allowlist entry land in the background pass that follows.
        let server_id = browser_server_id(&bot.id);
        let stored = wait_for_clone_allowlist(&h.state, &bot.id).await;
        assert_eq!(stored.computer.mcp_servers, vec![server_id.clone()]);
        assert!(browser_profile_dir(&h.root, &bot.id).is_dir());
        assert!(browser_output_dir(&h.root, &bot.id).is_dir());
        assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());
    }

    #[tokio::test]
    async fn create_with_default_off_mode_registers_nothing() {
        let h = harness().await;
        write_fake_cli(&h.root);

        let (status, Json(bot)) = create_bot(
            State(h.state.clone()),
            Json(create_request(
                "Off Bot",
                Some(computer_config(ComputerMode::Off)),
            )),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(bot.computer.mode, ComputerMode::Off);
        assert!(bot.computer.mcp_servers.is_empty());
        assert!(h.state.mcp_manager.list_servers().await.is_empty());
    }

    #[tokio::test]
    async fn create_with_missing_cli_still_succeeds_and_keeps_the_allowlist() {
        let h = harness().await; // deliberately no cli.js on disk

        let mut computer = computer_config(ComputerMode::Browser);
        computer.mcp_servers = vec!["manual-browser".to_string()];
        let (status, Json(bot)) = create_bot(
            State(h.state.clone()),
            Json(create_request("No Cli Bot", Some(computer))),
        )
        .await
        .unwrap();

        // The bot create must never fail because the MCP package is absent.
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(bot.computer.mcp_servers, vec!["manual-browser".to_string()]);
        // Give the background pass time to finish; it must stay a no-op and
        // leave the user's manual allowlist entry untouched.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let server_id = browser_server_id(&bot.id);
        assert!(h.state.mcp_manager.get_server(&server_id).await.is_none());
        assert!(!browser_profile_dir(&h.root, &bot.id).exists());
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert_eq!(
            stored.computer.mcp_servers,
            vec!["manual-browser".to_string()]
        );
    }

    #[tokio::test]
    async fn update_into_browser_mode_registers_and_off_keeps_the_clone() {
        let h = harness().await;
        write_fake_cli(&h.root);

        let (_, Json(created)) = create_bot(
            State(h.state.clone()),
            Json(create_request(
                "Switch Bot",
                Some(computer_config(ComputerMode::Off)),
            )),
        )
        .await
        .unwrap();
        assert_eq!(created.computer.mode, ComputerMode::Off);

        let Json(browser_bot) = update_bot(
            State(h.state.clone()),
            Path(created.id.clone()),
            Json(UpdateBotRequest {
                computer: Some(computer_config(ComputerMode::Browser)),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(browser_bot.computer.mode, ComputerMode::Browser);
        let server_id = browser_server_id(&created.id);
        let stored = wait_for_clone_allowlist(&h.state, &created.id).await;
        assert_eq!(stored.computer.mcp_servers, vec![server_id.clone()]);
        assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());

        // Back to Off: the handler must not tear the clone down nor drop its
        // allowlist entry. A mode switch is a full-config update, so the
        // request carries the rendered config (allowlist included) and only
        // the mode changes.
        let mut off_computer = stored.computer.clone();
        off_computer.mode = ComputerMode::Off;
        let Json(off_bot) = update_bot(
            State(h.state.clone()),
            Path(created.id.clone()),
            Json(UpdateBotRequest {
                computer: Some(off_computer),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(off_bot.computer.mode, ComputerMode::Off);
        assert_eq!(off_bot.computer.mcp_servers, vec![server_id.clone()]);
        assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());
        assert!(browser_profile_dir(&h.root, &created.id).is_dir());
    }

    #[tokio::test]
    async fn computer_and_vm_modes_share_the_browser_clone() {
        for mode in [ComputerMode::Computer, ComputerMode::Vm] {
            let h = harness().await;
            write_fake_cli(&h.root);

            let (_, Json(bot)) = create_bot(
                State(h.state.clone()),
                Json(create_request("Surface Bot", Some(computer_config(mode)))),
            )
            .await
            .unwrap();

            let server_id = browser_server_id(&bot.id);
            let stored = wait_for_clone_allowlist(&h.state, &bot.id).await;
            // Not an exact-vec assert: a `create_bot` in Computer/Vm mode
            // now also spawns the computer-clone ensure, which may add
            // its own id to the same allowlist on machines that have a
            // driver installed.
            assert_eq!(
                stored
                    .computer
                    .mcp_servers
                    .iter()
                    .filter(|id| *id == &server_id)
                    .count(),
                1,
                "mode {mode:?} must register the same browser surface"
            );
            assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());
        }
    }

    #[tokio::test]
    async fn repeated_updates_keep_one_clone_and_one_allowlist_entry() {
        let h = harness().await;
        write_fake_cli(&h.root);

        let (_, Json(bot)) = create_bot(
            State(h.state.clone()),
            Json(create_request(
                "Idempotent Bot",
                Some(computer_config(ComputerMode::Browser)),
            )),
        )
        .await
        .unwrap();
        let server_id = browser_server_id(&bot.id);
        wait_for_clone_allowlist(&h.state, &bot.id).await;

        // An unrelated update re-runs the ensure pass once; it must neither
        // duplicate the allowlist entry nor create a second clone id. (The
        // fake CLI never completes a handshake, so the pass may legitimately
        // re-register the same dead id with the same template.)
        let Json(renamed) = update_bot(
            State(h.state.clone()),
            Path(bot.id.clone()),
            Json(UpdateBotRequest {
                name: Some("Renamed Bot".to_string()),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(renamed.name, "Renamed Bot");
        let stored = wait_for_clone_allowlist(&h.state, &bot.id).await;
        assert_eq!(stored.computer.mcp_servers, vec![server_id.clone()]);
        assert_eq!(
            h.state.mcp_manager.list_servers().await.len(),
            1,
            "one bot owns exactly one clone"
        );
    }

    #[test]
    fn only_error_or_disconnected_clones_are_revived() {
        assert!(!clone_needs_revival(None));
        assert!(
            !clone_needs_revival(Some(McpServerStatus::Connected)),
            "a live headed browser is never disturbed"
        );
        assert!(
            !clone_needs_revival(Some(McpServerStatus::Starting)),
            "an in-flight spawn is not a dead clone"
        );
        assert!(clone_needs_revival(Some(McpServerStatus::Error)));
        assert!(clone_needs_revival(Some(McpServerStatus::Disconnected)));
    }

    #[tokio::test]
    async fn ensure_revives_a_dead_clone_with_the_live_template() {
        let h = harness().await;
        write_fake_cli(&h.root);

        // Persist the bot through the manager: the handler's background pass
        // would race with the dead-clone setup this test is measuring.
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Revive Bot",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();

        // Simulate a clone left dead by a crashed process: the id is tracked
        // but its command cannot spawn at all.
        let server_id = browser_server_id(&bot.id);
        let dead = McpServerConfig {
            id: server_id.clone(),
            name: "dead clone".into(),
            command: "kumo-mcp-test-no-such-binary".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: true,
        };
        let summary = h.state.mcp_manager.add_or_update_server(dead).await;
        assert_eq!(summary.status, McpServerStatus::Error);

        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("a dead clone is revived and allowlisted");
        assert_eq!(ensured.computer.mcp_servers, vec![server_id.clone()]);

        // Revival re-registers the live clone template (`node <cli.js> ...`),
        // replacing the dead command; the fake CLI handshake itself still
        // fails, which must not undo the re-registration.
        let config = h
            .state
            .mcp_manager
            .enabled_configs()
            .await
            .into_iter()
            .find(|config| config.id == server_id)
            .expect("the clone stays tracked");
        assert_eq!(config.command, "node");
        assert_eq!(config.args.len(), 5, "the live clone template is back");
    }

    #[test]
    fn sweep_targets_skip_off_and_keep_all_positive_modes() {
        let bots = vec![
            profile_with_mode("bot_off", ComputerMode::Off),
            profile_with_mode("bot_browser", ComputerMode::Browser),
            profile_with_mode("bot_computer", ComputerMode::Computer),
            profile_with_mode("bot_vm", ComputerMode::Vm),
        ];
        let ids: Vec<&str> = browser_clone_targets(&bots)
            .iter()
            .map(|bot| bot.id.as_str())
            .collect();
        assert_eq!(ids, vec!["bot_browser", "bot_computer", "bot_vm"]);
    }

    #[tokio::test]
    async fn startup_sweep_ensures_computer_bots_and_leaves_off_alone() {
        let h = harness().await;
        write_fake_cli(&h.root);

        // Create through the manager so no handler background pass pre-empts
        // the sweep this test is measuring.
        let browser_bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Sweep Browser",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();
        let vm_bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Sweep Vm",
                Some(computer_config(ComputerMode::Vm)),
            ))
            .await
            .unwrap();
        let off_bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Sweep Off",
                Some(computer_config(ComputerMode::Off)),
            ))
            .await
            .unwrap();

        let report = sweep_browser_clones(h.state.clone()).await;

        assert_eq!(report.targeted, 2);
        assert_eq!(report.ensured, 2);
        assert_eq!(report.failed, 0);
        assert!(!report.skipped_no_home);
        assert_eq!(report.skipped_missing_cli, 0);

        for bot in [&browser_bot, &vm_bot] {
            let server_id = browser_server_id(&bot.id);
            let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
            assert_eq!(
                stored.computer.mcp_servers,
                vec![server_id.clone()],
                "sweep must allowlist {}",
                bot.id
            );
            assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());
        }

        let stored_off = h
            .state
            .bot_manager
            .get_bot(&off_bot.id)
            .await
            .unwrap()
            .unwrap();
        assert!(stored_off.computer.mcp_servers.is_empty());
        assert!(h
            .state
            .mcp_manager
            .get_server(&browser_server_id(&off_bot.id))
            .await
            .is_none());
    }

    #[tokio::test]
    async fn startup_sweep_skips_every_bot_when_the_cli_is_missing() {
        let h = harness().await; // no cli.js on disk
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "No Cli Sweep",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();

        let report = sweep_browser_clones(h.state.clone()).await;

        assert_eq!(report.targeted, 1);
        assert_eq!(report.ensured, 0);
        assert_eq!(report.failed, 0);
        assert_eq!(report.skipped_missing_cli, 1);
        assert!(h.state.mcp_manager.list_servers().await.is_empty());
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert!(
            stored.computer.mcp_servers.is_empty(),
            "no phantom allowlist entry without a registered clone"
        );
    }

    #[tokio::test]
    async fn complete_delete_removes_the_clone_and_the_profile_dir() {
        let h = harness().await;
        write_fake_cli(&h.root);
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Delete Complete",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();
        // Register the clone through the ensure pass, not a handler task.
        ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("clone registered");
        let server_id = browser_server_id(&bot.id);
        assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());
        assert!(browser_profile_dir(&h.root, &bot.id).is_dir());

        let Json(resp) = delete_bot(
            State(h.state.clone()),
            Path(bot.id.clone()),
            Json(DeleteBotRequest {
                mode: BotDeleteMode::Complete,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.mode, BotDeleteMode::Complete);

        assert!(
            h.state.mcp_manager.get_server(&server_id).await.is_none(),
            "complete delete stops and untracks the clone"
        );
        assert!(
            !bot_computer_dir(&h.root, &bot.id).exists(),
            "computer/<bot_id> goes with the bot"
        );
        assert!(!browser_profile_dir(&h.root, &bot.id).exists());
        assert!(h
            .state
            .bot_manager
            .get_bot(&bot.id)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn archive_stops_the_clone_but_keeps_the_profile_for_a_restore() {
        let h = harness().await;
        write_fake_cli(&h.root);
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Archive Bot",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();
        ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("clone registered");
        let server_id = browser_server_id(&bot.id);
        assert!(browser_profile_dir(&h.root, &bot.id).is_dir());

        let Json(resp) = delete_bot(
            State(h.state.clone()),
            Path(bot.id.clone()),
            Json(DeleteBotRequest {
                mode: BotDeleteMode::Archive,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.mode, BotDeleteMode::Archive);
        assert!(
            h.state.mcp_manager.get_server(&server_id).await.is_none(),
            "archive stops the clone process"
        );
        assert!(
            browser_profile_dir(&h.root, &bot.id).is_dir(),
            "archive keeps the signed-in profile on disk"
        );
        assert!(h
            .state
            .bot_manager
            .get_bot(&bot.id)
            .await
            .unwrap()
            .is_none());
        assert!(h
            .state
            .bot_manager
            .list_archived_bots()
            .await
            .unwrap()
            .iter()
            .any(|archived| archived.id == bot.id));

        // A permanent delete from the archive removes the kept profile.
        let Json(resp) = delete_archived_bot(State(h.state.clone()), Path(bot.id.clone()))
            .await
            .unwrap();
        assert_eq!(resp.mode, BotDeleteMode::Complete);
        assert!(!bot_computer_dir(&h.root, &bot.id).exists());
        assert!(!browser_profile_dir(&h.root, &bot.id).exists());
    }

    #[tokio::test]
    async fn real_profile_live_dir_registers_clone_on_the_real_path() {
        let _lock_guard = real_profile_env_lock().lock().await;
        let h = harness().await;
        write_fake_cli(&h.root);
        let real_dir = h.root.join("simulated-chrome-user-data");
        std::fs::create_dir_all(&real_dir).unwrap();
        let _chrome_env = ChromeUserDataDirGuard::set_to(&real_dir);

        // Through the handler: the background ensure pass must wire the
        // bot's `Real` profile kind into the registration.
        let (_, Json(bot)) = create_bot(
            State(h.state.clone()),
            Json(create_request(
                "Real Profile Bot",
                Some(computer_config_with_profile(
                    ComputerMode::Browser,
                    BrowserProfileKind::Real,
                )),
            )),
        )
        .await
        .unwrap();
        let stored = wait_for_clone_allowlist(&h.state, &bot.id).await;
        let config = clone_config(&h.state, &bot.id).await;
        // `_chrome_env` restores the variable on drop, at the end of this
        // test — after every assertion below.

        let server_id = browser_server_id(&bot.id);
        assert_eq!(stored.computer.mcp_servers, vec![server_id]);
        assert!(
            config
                .args
                .iter()
                .any(|arg| arg == &format!("--user-data-dir={}", real_dir.display())),
            "a Real clone must drive the user's dir, args: {:?}",
            config.args
        );
        assert!(
            !browser_profile_dir(&h.root, &bot.id).exists(),
            "no isolated profile dir for a Real bot"
        );
        assert!(browser_output_dir(&h.root, &bot.id).is_dir());
    }

    #[tokio::test]
    async fn real_profile_missing_fails_closed_without_a_clone() {
        let _lock_guard = real_profile_env_lock().lock().await;
        let h = harness().await;
        write_fake_cli(&h.root);
        let missing_dir = h.root.join("no-chrome-here");
        let _chrome_env = ChromeUserDataDirGuard::set_to(&missing_dir);

        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Real Missing Bot",
                Some(computer_config_with_profile(
                    ComputerMode::Browser,
                    BrowserProfileKind::Real,
                )),
            ))
            .await
            .unwrap();

        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id).await;
        // The honest one-line reason behind the refusal (the handler WARNs it).
        let outcome = ensure_browser_clone_for(
            &h.state.mcp_manager,
            &bot.id,
            &h.root,
            BrowserProfileKind::Real,
        )
        .await;
        // `_chrome_env` restores the variable on drop, at the end of this
        // test — after every assertion below.

        assert!(
            ensured.is_none(),
            "a missing real profile must not ensure a clone"
        );
        let BrowserCloneOutcome::MissingCli { reason } = &outcome else {
            panic!("a missing real profile must fail closed, got {outcome:?}");
        };
        assert!(reason.contains("not found"), "{reason}");
        assert!(outcome.server_id().is_none(), "no id may be allowlisted");
        let server_id = browser_server_id(&bot.id);
        assert!(
            h.state.mcp_manager.get_server(&server_id).await.is_none(),
            "fail-closed: nothing registered"
        );
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert!(
            stored.computer.mcp_servers.is_empty(),
            "fail-closed: no allowlist entry without a clone"
        );
        assert!(
            !browser_profile_dir(&h.root, &bot.id).exists(),
            "never degrade to an isolated dir"
        );
        assert!(
            !missing_dir.exists(),
            "the daemon must not create the user's profile dir"
        );
    }

    #[tokio::test]
    async fn isolated_profile_keeps_the_per_bot_user_data_dir() {
        let h = harness().await;
        write_fake_cli(&h.root);
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Isolated Bot",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();
        assert_eq!(bot.computer.browser_profile, BrowserProfileKind::Isolated);

        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("isolated clone registered");
        let server_id = browser_server_id(&bot.id);
        assert_eq!(ensured.computer.mcp_servers, vec![server_id]);

        let config = clone_config(&h.state, &bot.id).await;
        assert_eq!(config.command, "node");
        assert_eq!(
            config.args.len(),
            5,
            "the isolated template is unchanged: {:?}",
            config.args
        );
        assert!(config.args.iter().any(|arg| arg == "--browser=chrome"));
        assert!(config.args.iter().any(|arg| arg
            == &format!(
                "--user-data-dir={}",
                browser_profile_dir(&h.root, &bot.id).display()
            )));
        assert!(browser_profile_dir(&h.root, &bot.id).is_dir());
    }

    #[tokio::test]
    async fn revive_carries_the_real_profile_kind() {
        let _lock_guard = real_profile_env_lock().lock().await;
        let h = harness().await;
        write_fake_cli(&h.root);
        let real_dir = h.root.join("simulated-chrome-user-data");
        std::fs::create_dir_all(&real_dir).unwrap();
        let _chrome_env = ChromeUserDataDirGuard::set_to(&real_dir);

        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Real Revive Bot",
                Some(computer_config_with_profile(
                    ComputerMode::Browser,
                    BrowserProfileKind::Real,
                )),
            ))
            .await
            .unwrap();
        let server_id = browser_server_id(&bot.id);
        // A clone left dead by a crashed process (same setup as the isolated
        // revive test), but this bot's profile kind is `Real`.
        let dead = McpServerConfig {
            id: server_id.clone(),
            name: "dead clone".into(),
            command: "kumo-mcp-test-no-such-binary".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: true,
        };
        let summary = h.state.mcp_manager.add_or_update_server(dead).await;
        assert_eq!(summary.status, McpServerStatus::Error);

        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("dead real clone revived");
        let config = clone_config(&h.state, &bot.id).await;
        // `_chrome_env` restores the variable on drop, at the end of this
        // test — after every assertion below.

        assert_eq!(ensured.computer.mcp_servers, vec![server_id.clone()]);
        assert_eq!(config.command, "node");
        assert!(
            config
                .args
                .iter()
                .any(|arg| arg == &format!("--user-data-dir={}", real_dir.display())),
            "revival must keep the real dir, args: {:?}",
            config.args
        );
        assert!(
            !browser_profile_dir(&h.root, &bot.id).exists(),
            "revival must not fall back to an isolated dir"
        );
    }

    #[tokio::test]
    async fn complete_delete_of_a_real_bot_never_touches_the_users_chrome_dir() {
        let _lock_guard = real_profile_env_lock().lock().await;
        let h = harness().await;
        write_fake_cli(&h.root);
        let real_dir = h.root.join("simulated-chrome-user-data");
        std::fs::create_dir_all(&real_dir).unwrap();
        let sentinel = real_dir.join("Local State");
        std::fs::write(&sentinel, "user-profile-marker").unwrap();
        // The env stays set through the delete and its assertions below
        // (the guard only restores it on drop at the end of this test), so
        // a delete path that resolved and removed the env-provided dir
        // would actually destroy the sentinel this test guards.
        let _chrome_env = ChromeUserDataDirGuard::set_to(&real_dir);

        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Real Delete Bot",
                Some(computer_config_with_profile(
                    ComputerMode::Browser,
                    BrowserProfileKind::Real,
                )),
            ))
            .await
            .unwrap();
        ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("real clone registered");
        // NOTE: no env removal here — `_chrome_env` is still set for the
        // delete below, by design (see guard comment above).
        let server_id = browser_server_id(&bot.id);
        assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());
        assert!(
            browser_output_dir(&h.root, &bot.id).is_dir(),
            "the per-bot output dir lives under <home>/computer/<bot_id>"
        );

        let Json(resp) = delete_bot(
            State(h.state.clone()),
            Path(bot.id.clone()),
            Json(DeleteBotRequest {
                mode: BotDeleteMode::Complete,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.mode, BotDeleteMode::Complete);

        assert!(h.state.mcp_manager.get_server(&server_id).await.is_none());
        assert!(
            !bot_computer_dir(&h.root, &bot.id).exists(),
            "only <home>/computer/<bot_id> is removed"
        );
        assert!(
            real_dir.is_dir(),
            "the user's Chrome dir survives a complete delete"
        );
        assert_eq!(
            std::fs::read_to_string(&sentinel).unwrap(),
            "user-profile-marker",
            "the user's profile files are untouched"
        );
    }

    #[test]
    fn clone_profile_mismatch_detects_both_directions_and_a_missing_arg() {
        let isolated = FsPath::new("home")
            .join("computer")
            .join("bot_x")
            .join("browser-profile");
        let real = FsPath::new("home").join("chrome-user-data");
        let isolated_str = isolated.display().to_string();
        let real_str = real.display().to_string();

        assert_eq!(
            registered_user_data_dir(&[
                "cli.js".to_string(),
                format!("--user-data-dir={isolated_str}"),
            ]),
            Some(isolated_str.as_str())
        );
        assert!(!clone_profile_mismatch(Some(&isolated_str), &isolated));
        assert!(
            clone_profile_mismatch(Some(&real_str), &isolated),
            "Real -> Isolated switch must be detected"
        );
        assert!(
            clone_profile_mismatch(Some(&isolated_str), &real),
            "Isolated -> Real switch must be detected"
        );
        assert!(
            clone_profile_mismatch(None, &isolated),
            "a tracked config without the arg never matches"
        );
    }

    #[tokio::test]
    async fn profile_switch_isolated_to_real_reregisters_a_live_clone_on_the_real_dir() {
        let _lock_guard = real_profile_env_lock().lock().await;
        let h = harness().await;
        write_live_fake_cli(&h.root);
        let real_dir = h.root.join("simulated-chrome-user-data");
        std::fs::create_dir_all(&real_dir).unwrap();
        let _chrome_env = ChromeUserDataDirGuard::set_to(&real_dir);

        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Switch To Real Bot",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();
        let server_id = browser_server_id(&bot.id);
        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("isolated clone registered");
        assert_eq!(ensured.computer.mcp_servers, vec![server_id.clone()]);
        let summary = h
            .state
            .mcp_manager
            .get_server(&server_id)
            .await
            .expect("clone tracked");
        assert_eq!(
            summary.status,
            McpServerStatus::Connected,
            "the live-clone fake handshake must connect: {:?}",
            summary.error_message
        );
        let config = clone_config(&h.state, &bot.id).await;
        assert_eq!(
            config_user_data_dir(&config).as_deref(),
            Some(
                browser_profile_dir(&h.root, &bot.id)
                    .display()
                    .to_string()
                    .as_str()
            )
        );

        // Switch the persisted profile kind, as a UI update would (the
        // rendered config carries the existing allowlist entry).
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        let mut computer = stored.computer.clone();
        computer.browser_profile = BrowserProfileKind::Real;
        h.state
            .bot_manager
            .update_bot(
                &bot.id,
                UpdateBotRequest {
                    computer: Some(computer),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .expect("bot updated");

        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("switched clone re-registered");
        assert_eq!(ensured.computer.mcp_servers, vec![server_id.clone()]);
        let config = clone_config(&h.state, &bot.id).await;
        assert_eq!(
            config_user_data_dir(&config).as_deref(),
            Some(real_dir.display().to_string().as_str()),
            "the live clone must be replaced onto the real dir, args: {:?}",
            config.args
        );
        assert_eq!(
            h.state.mcp_manager.list_servers().await.len(),
            1,
            "replacement keeps exactly one tracked clone"
        );
        let summary = h
            .state
            .mcp_manager
            .get_server(&server_id)
            .await
            .expect("clone stays tracked");
        assert_eq!(summary.status, McpServerStatus::Connected);

        h.state.mcp_manager.remove_server(&server_id).await;
    }

    #[tokio::test]
    async fn profile_switch_real_to_isolated_reregisters_a_live_clone_on_the_isolated_dir() {
        let _lock_guard = real_profile_env_lock().lock().await;
        let h = harness().await;
        write_live_fake_cli(&h.root);
        let real_dir = h.root.join("simulated-chrome-user-data");
        std::fs::create_dir_all(&real_dir).unwrap();
        let _chrome_env = ChromeUserDataDirGuard::set_to(&real_dir);

        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Switch To Isolated Bot",
                Some(computer_config_with_profile(
                    ComputerMode::Browser,
                    BrowserProfileKind::Real,
                )),
            ))
            .await
            .unwrap();
        let server_id = browser_server_id(&bot.id);
        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("real clone registered");
        assert_eq!(ensured.computer.mcp_servers, vec![server_id.clone()]);
        let summary = h
            .state
            .mcp_manager
            .get_server(&server_id)
            .await
            .expect("clone tracked");
        assert_eq!(
            summary.status,
            McpServerStatus::Connected,
            "the live-clone fake handshake must connect: {:?}",
            summary.error_message
        );
        let config = clone_config(&h.state, &bot.id).await;
        assert_eq!(
            config_user_data_dir(&config).as_deref(),
            Some(real_dir.display().to_string().as_str())
        );

        // Switch back to the isolated profile (allowlist carried along).
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        let mut computer = stored.computer.clone();
        computer.browser_profile = BrowserProfileKind::Isolated;
        h.state
            .bot_manager
            .update_bot(
                &bot.id,
                UpdateBotRequest {
                    computer: Some(computer),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .expect("bot updated");

        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id)
            .await
            .expect("switched clone re-registered");
        assert_eq!(ensured.computer.mcp_servers, vec![server_id.clone()]);
        let config = clone_config(&h.state, &bot.id).await;
        assert_eq!(
            config_user_data_dir(&config).as_deref(),
            Some(
                browser_profile_dir(&h.root, &bot.id)
                    .display()
                    .to_string()
                    .as_str()
            ),
            "the live clone must be replaced onto the isolated dir, args: {:?}",
            config.args
        );
        assert!(browser_profile_dir(&h.root, &bot.id).is_dir());
        assert_eq!(
            h.state.mcp_manager.list_servers().await.len(),
            1,
            "replacement keeps exactly one tracked clone"
        );
        let summary = h
            .state
            .mcp_manager
            .get_server(&server_id)
            .await
            .expect("clone stays tracked");
        assert_eq!(summary.status, McpServerStatus::Connected);

        h.state.mcp_manager.remove_server(&server_id).await;
    }

    #[tokio::test]
    async fn revive_with_a_missing_real_profile_is_refused_and_never_allowlisted() {
        let _lock_guard = real_profile_env_lock().lock().await;
        let h = harness().await;
        write_fake_cli(&h.root);
        let missing_dir = h.root.join("no-chrome-here");
        let _chrome_env = ChromeUserDataDirGuard::set_to(&missing_dir);

        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Real Revive Refused Bot",
                Some(computer_config_with_profile(
                    ComputerMode::Browser,
                    BrowserProfileKind::Real,
                )),
            ))
            .await
            .unwrap();
        let server_id = browser_server_id(&bot.id);
        // A dead clone left tracked by a crashed process, never allowlisted.
        let dead = McpServerConfig {
            id: server_id.clone(),
            name: "dead clone".into(),
            command: "kumo-mcp-test-no-such-binary".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: true,
        };
        let summary = h.state.mcp_manager.add_or_update_server(dead).await;
        assert_eq!(summary.status, McpServerStatus::Error);

        // Direct revive against the missing real dir: refused (`false`).
        let revived = revive_browser_clone(
            &h.state,
            &bot.id,
            &h.root,
            &server_id,
            BrowserProfileKind::Real,
        )
        .await;
        assert!(!revived, "a missing real profile must refuse revival");

        // The ensure pass likewise stops at the profile-resolution gate
        // (`MissingCli` in `ensure_browser_clone_for`, which resolves the
        // profile before checking for a tracked clone), so it never
        // reaches the revive path here; it ensures nothing and adds no
        // allowlist entry either.
        let ensured = ensure_browser_clone_for_bot(&h.state, &bot.id).await;
        assert!(ensured.is_none(), "refused revival must not ensure");
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert!(
            stored.computer.mcp_servers.is_empty(),
            "no allowlist entry without a successful (re)registration"
        );
        // The early refusals wrote nothing, so the old dead config is
        // still the tracked one.
        let config = clone_config(&h.state, &bot.id).await;
        assert_eq!(config.command, "kumo-mcp-test-no-such-binary");
        assert!(
            !browser_profile_dir(&h.root, &bot.id).exists(),
            "never degrade to an isolated dir"
        );
    }

    // ---------------------------------------------------------------------------
    // Computer clone lazy-ensure (FIX-REG): PATCH warm-up + shared core
    // ---------------------------------------------------------------------------

    /// Minimal std-only fake `cua-driver`: `--version` prints the pinned
    /// version; anything else speaks just enough MCP stdio (initialize /
    /// tools/list with the core surface + `get_screen_size` / tools/call)
    /// for a real registration + readiness probe to succeed end-to-end.
    const FAKE_CUA_DRIVER_RS: &str = r##"
use std::io::{BufRead, Write};
fn extract_id(line: &str) -> Option<i64> {
    let idx = line.find("\"id\"")?;
    let rest = &line[idx + 4..];
    let colon = rest.find(':')?;
    let digits: String = rest[colon + 1..]
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("cua-driver 0.73.7");
        return;
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Some(id) = extract_id(&line) else { continue };
        let response = if line.contains("initialize") {
            format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"protocolVersion":"2024-11-05","capabilities":{{}},"serverInfo":{{"name":"fake-cua","version":"0.73.7"}}}}}}"#)
        } else if line.contains("tools/list") {
            let tools = ["get_window_state", "get_desktop_state", "list_windows", "click", "type_text", "get_screen_size"]
                .iter()
                .map(|t| format!(r#"{{"name":"{t}","description":"fake","inputSchema":{{"type":"object"}}}}"#))
                .collect::<Vec<_>>()
                .join(",");
            format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"tools":[{tools}]}}}}"#)
        } else if line.contains("tools/call") {
            format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"content":[{{"type":"text","text":"1920x1080"}}],"isError":false}}}}"#)
        } else {
            continue;
        };
        writeln!(stdout, "{response}").ok();
        stdout.flush().ok();
    }
}
"##;

    /// Compile the fake driver into `home`'s pinned path (the resolver's
    /// second candidate), so no developer-machine install can leak in.
    fn write_fake_cua_driver(home: &FsPath) -> PathBuf {
        let exe = pinned_driver_path(home);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        let src = home.join("fake-cua-driver.rs");
        std::fs::write(&src, FAKE_CUA_DRIVER_RS).unwrap();
        let output = std::process::Command::new("rustc")
            .arg(&src)
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("rustc must be runnable to build the fake cua-driver");
        assert!(
            output.status.success(),
            "fake cua-driver compile failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        exe
    }

    /// RAII guard for `KUMO_COMPUTER_DRIVER_BIN` (same pattern as the
    /// `DriverBinGuard` in `server::tests`): points the resolver at the
    /// fake driver for this test and restores the prior value on drop.
    /// Held only around the ensure/start actions under test.
    struct ComputerDriverBinGuard {
        prior: Option<std::ffi::OsString>,
    }

    impl ComputerDriverBinGuard {
        fn set_to(path: &FsPath) -> Self {
            let prior = std::env::var_os(COMPUTER_DRIVER_BIN_ENV);
            std::env::set_var(COMPUTER_DRIVER_BIN_ENV, path.as_os_str());
            Self { prior }
        }
    }

    impl Drop for ComputerDriverBinGuard {
        fn drop(&mut self) {
            match &self.prior {
                Some(value) => std::env::set_var(COMPUTER_DRIVER_BIN_ENV, value),
                None => std::env::remove_var(COMPUTER_DRIVER_BIN_ENV),
            }
        }
    }

    /// Polls the persisted profile until the PATCH warm-up's background
    /// ensure has allowlisted the computer clone (eventually consistent,
    /// like the browser wait above).
    async fn wait_for_computer_allowlist(state: &AppState, bot_id: &str) -> BotProfile {
        let server_id = computer_server_id(bot_id);
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(bot) = state.bot_manager.get_bot(bot_id).await.unwrap() {
                if bot.computer.mcp_servers.iter().any(|id| id == &server_id) {
                    return bot;
                }
            }
            assert!(
                Instant::now() < deadline,
                "computer clone for {bot_id} was never registered+allowlisted by the PATCH warm-up"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test]
    async fn update_into_computer_mode_registers_the_clone_in_background() {
        let h = harness().await;
        let exe = write_fake_cua_driver(&h.root);

        // Created Off (no handler spawns), then switched to Computer via
        // the PATCH handler: the warm-up spawn must register + allowlist
        // the computer clone without blocking the response.
        let (_, Json(created)) = create_bot(
            State(h.state.clone()),
            Json(create_request(
                "Warm Bot",
                Some(computer_config(ComputerMode::Off)),
            )),
        )
        .await
        .unwrap();
        assert_eq!(created.computer.mode, ComputerMode::Off);

        let _driver_env = ComputerDriverBinGuard::set_to(&exe);
        let Json(computer_bot) = update_bot(
            State(h.state.clone()),
            Path(created.id.clone()),
            Json(UpdateBotRequest {
                computer: Some(computer_config(ComputerMode::Computer)),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(computer_bot.computer.mode, ComputerMode::Computer);

        let server_id = computer_server_id(&created.id);
        let stored = wait_for_computer_allowlist(&h.state, &created.id).await;
        assert_eq!(stored.computer.mcp_servers, vec![server_id.clone()]);
        let summary = h
            .state
            .mcp_manager
            .get_server(&server_id)
            .await
            .expect("computer clone registered by the PATCH warm-up");
        assert_eq!(summary.status, McpServerStatus::Connected);

        // Second ensure: the healthy clone comes back AlreadyRegistered
        // under the hood — same id, no respawn, allowlist stays single.
        let again = crate::computer::session::ensure_computer_registered(&h.state, &created.id)
            .await
            .expect("second ensure is idempotent");
        assert_eq!(again, server_id);
        h.state.mcp_manager.remove_server(&server_id).await;
        let stored = h
            .state
            .bot_manager
            .get_bot(&created.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            stored
                .computer
                .mcp_servers
                .iter()
                .filter(|id| *id == &server_id)
                .count(),
            1,
            "exactly one computer allowlist entry after two ensures"
        );
    }

    #[tokio::test]
    async fn start_registers_once_and_repeated_start_and_ensure_stay_idempotent() {
        let h = harness().await;
        let exe = write_fake_cua_driver(&h.root);
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Start Twice Bot",
                Some(computer_config(ComputerMode::Computer)),
            ))
            .await
            .unwrap();
        let server_id = computer_server_id(&bot.id);

        let _driver_env = ComputerDriverBinGuard::set_to(&exe);
        let deps = crate::computer::session::SessionDeps {
            db: &h.state.db,
            event_tx: &h.state.event_tx,
            mcp: &h.state.mcp_manager,
            bot_manager: &h.state.bot_manager,
            agent: &h.state.agent_loop,
        };
        let first = h
            .state
            .computer_sessions
            .start(&deps, &bot.id, ComputerMode::Computer, Some(&h.root))
            .await
            .expect("first start registers the clone");
        assert_eq!(first.state, kumo_proto::ComputerSessionState::Ready);
        assert_eq!(first.server_id, server_id);

        // Idempotent fast path: a live Ready session is returned
        // untouched — no respawn, no second allowlist write.
        let second = h
            .state
            .computer_sessions
            .start(&deps, &bot.id, ComputerMode::Computer, Some(&h.root))
            .await
            .expect("second start is idempotent");
        assert_eq!(second.state, kumo_proto::ComputerSessionState::Ready);
        assert_eq!(second.server_id, server_id);

        // The shared ensure core, re-run directly, is likewise a no-op
        // for the allowlist (AlreadyRegistered at the mcp layer).
        let again = crate::computer::session::ensure_computer_registered(&h.state, &bot.id)
            .await
            .expect("ensure after start is idempotent");
        assert_eq!(again, server_id);

        h.state.mcp_manager.remove_server(&server_id).await;
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert_eq!(
            stored.computer.mcp_servers,
            vec![server_id],
            "exactly one allowlist entry across start + start + ensure"
        );
    }

    // ---------------------------------------------------------------------------
    // LIFE-FIX-B: boot computer sweep, create ensure, mode-off cancel,
    // warm-up failure throttle
    // ---------------------------------------------------------------------------

    #[test]
    fn computer_sweep_targets_only_computer_and_skips_vm() {
        let bots = vec![
            profile_with_mode("bot_off", ComputerMode::Off),
            profile_with_mode("bot_browser", ComputerMode::Browser),
            profile_with_mode("bot_computer", ComputerMode::Computer),
            profile_with_mode("bot_vm", ComputerMode::Vm),
        ];
        let ids: Vec<&str> = computer_clone_targets(&bots)
            .iter()
            .map(|bot| bot.id.as_str())
            .collect();
        assert_eq!(ids, vec!["bot_computer"]);
    }

    #[test]
    fn mode_switch_cancels_turn_only_when_leaving_computer_or_vm() {
        use ComputerMode::{Browser, Computer, Off, Vm};
        // Switching away from the direct-shim surface cancels the turn
        // before the teardown.
        assert!(mode_switch_cancels_turn(Some(Computer), Off));
        assert!(mode_switch_cancels_turn(Some(Computer), Browser));
        assert!(mode_switch_cancels_turn(Some(Vm), Off));
        assert!(mode_switch_cancels_turn(Some(Vm), Browser));
        // Re-sending the current Off/Browser mode (a settings save) does
        // not cancel a running turn.
        assert!(!mode_switch_cancels_turn(Some(Off), Off));
        assert!(!mode_switch_cancels_turn(Some(Browser), Off));
        assert!(!mode_switch_cancels_turn(Some(Browser), Browser));
        // Staying on Computer/Vm never reaches the teardown branch.
        assert!(!mode_switch_cancels_turn(Some(Off), Computer));
        assert!(!mode_switch_cancels_turn(Some(Computer), Computer));
        assert!(!mode_switch_cancels_turn(Some(Computer), Vm));
        // Unknown previous mode: the teardown still runs, so cancel.
        assert!(mode_switch_cancels_turn(None, Off));
        assert!(mode_switch_cancels_turn(None, Browser));
    }

    #[test]
    fn computer_ensure_failure_throttle_suppresses_repeats_for_sixty_seconds() {
        let mut failures: HashMap<String, Instant> = HashMap::new();
        let t0 = Instant::now();
        assert!(!computer_ensure_recently_failed(&failures, "bot_x", t0));

        record_computer_ensure_failure(&mut failures, "bot_x", t0);

        assert!(
            computer_ensure_recently_failed(&failures, "bot_x", t0 + Duration::from_secs(59)),
            "the same failure inside 60 s must not spawn again"
        );
        assert!(
            !computer_ensure_recently_failed(
                &failures,
                "bot_x",
                t0 + COMPUTER_ENSURE_FAILURE_THROTTLE
            ),
            "the throttle lifts exactly at the window edge"
        );
        assert!(
            !computer_ensure_recently_failed(&failures, "bot_other", t0),
            "throttling is per bot"
        );
        assert_eq!(COMPUTER_ENSURE_FAILURE_THROTTLE, Duration::from_secs(60));
    }

    #[tokio::test]
    async fn create_in_computer_mode_spawns_the_computer_ensure() {
        let h = harness().await;
        let exe = write_fake_cua_driver(&h.root);

        // Through the handler: `create_bot` must spawn the computer
        // warm-up alongside the browser one, so a new Computer bot has
        // its clone registered + allowlisted without waiting for a
        // PATCH or an explicit `start`.
        let _driver_env = ComputerDriverBinGuard::set_to(&exe);
        let (status, Json(bot)) = create_bot(
            State(h.state.clone()),
            Json(create_request(
                "Fresh Computer Bot",
                Some(computer_config(ComputerMode::Computer)),
            )),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(bot.computer.mode, ComputerMode::Computer);
        let server_id = computer_server_id(&bot.id);
        let stored = wait_for_computer_allowlist(&h.state, &bot.id).await;
        assert_eq!(stored.computer.mcp_servers, vec![server_id.clone()]);
        let summary = h
            .state
            .mcp_manager
            .get_server(&server_id)
            .await
            .expect("computer clone registered by the create warm-up");
        assert_eq!(summary.status, McpServerStatus::Connected);
        h.state.mcp_manager.remove_server(&server_id).await;
    }

    #[tokio::test]
    async fn startup_computer_sweep_registers_computer_and_skips_vm_off_and_browser() {
        let h = harness().await;
        let exe = write_fake_cua_driver(&h.root);

        let computer_bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Boot Computer",
                Some(computer_config(ComputerMode::Computer)),
            ))
            .await
            .unwrap();
        let vm_bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Boot Vm",
                Some(computer_config(ComputerMode::Vm)),
            ))
            .await
            .unwrap();
        let browser_bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Boot Browser",
                Some(computer_config(ComputerMode::Browser)),
            ))
            .await
            .unwrap();
        let off_bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Boot Off",
                Some(computer_config(ComputerMode::Off)),
            ))
            .await
            .unwrap();

        let _driver_env = ComputerDriverBinGuard::set_to(&exe);
        let report = sweep_computer_clones(h.state.clone()).await;

        assert_eq!(report.targeted, 1);
        assert_eq!(report.ensured, 1);
        assert_eq!(report.failed, 0);

        {
            let server_id = computer_server_id(&computer_bot.id);
            let stored = h
                .state
                .bot_manager
                .get_bot(&computer_bot.id)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                stored.computer.mcp_servers,
                vec![server_id.clone()],
                "boot sweep must allowlist the computer clone for {}",
                computer_bot.id
            );
            assert!(h.state.mcp_manager.get_server(&server_id).await.is_some());
            // Registration only: no session was claimed or started.
            assert!(!h.state.agent_loop.is_turn_active(&computer_bot.id));
            h.state.mcp_manager.remove_server(&server_id).await;
        }

        for bot in [&vm_bot, &browser_bot, &off_bot] {
            let server_id = computer_server_id(&bot.id);
            let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
            assert!(
                !stored.computer.mcp_servers.contains(&server_id),
                "boot sweep must skip {} ({:?})",
                bot.id,
                bot.computer.mode
            );
            assert!(h.state.mcp_manager.get_server(&server_id).await.is_none());
        }
    }

    #[tokio::test]
    async fn startup_computer_sweep_counts_a_missing_driver_as_failed() {
        let h = harness().await;
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "No Driver Bot",
                Some(computer_config(ComputerMode::Computer)),
            ))
            .await
            .unwrap();

        // Env override pointing at nothing: unavailable, no fallback.
        let _driver_env = ComputerDriverBinGuard::set_to(&h.root.join("no-such-driver"));
        let report = sweep_computer_clones(h.state.clone()).await;

        assert_eq!(report.targeted, 1);
        assert_eq!(report.ensured, 0);
        assert_eq!(report.failed, 1);
        let server_id = computer_server_id(&bot.id);
        assert!(h.state.mcp_manager.get_server(&server_id).await.is_none());
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert!(
            stored.computer.mcp_servers.is_empty(),
            "no allowlist entry without a registered clone"
        );
    }

    // ---------------------------------------------------------------------------
    // SEC-LIFE: PATCH/ensure lock race, warm-only shim teardown, lock prune
    // ---------------------------------------------------------------------------

    #[tokio::test]
    async fn patch_off_waits_for_the_clone_lock_and_ensure_then_writes_nothing() {
        // AUDIT-SEC #3 lost-update scenario, serialized by the shared
        // per-bot clone lock: while an ensure-side holder owns the
        // lock, a PATCH to `Off` must not land (its write would be
        // overwritten by the ensure's stale snapshot). After the lock
        // frees, the PATCH settles `Off`, and a subsequent ensure must
        // fail closed — no allowlist entry, no resurrected `Computer`
        // mode, and no registered shim left behind.
        let h = harness().await;
        let exe = write_fake_cua_driver(&h.root);
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Patch Race Bot",
                Some(computer_config(ComputerMode::Computer)),
            ))
            .await
            .unwrap();

        let _driver_env = ComputerDriverBinGuard::set_to(&exe);
        let lock = clone_lock_for(&bot.id);
        let guard = lock.lock_owned().await;

        let patch_state = h.state.clone();
        let patch_id = bot.id.clone();
        let patch = tokio::spawn(async move {
            update_bot(
                State(patch_state),
                Path(patch_id),
                Json(UpdateBotRequest {
                    computer: Some(computer_config(ComputerMode::Off)),
                    ..Default::default()
                }),
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert_eq!(
            stored.computer.mode,
            ComputerMode::Computer,
            "PATCH under a held clone lock must not have landed yet"
        );

        drop(guard);
        let Json(updated) = patch
            .await
            .expect("PATCH task panicked")
            .expect("PATCH must succeed");
        assert_eq!(updated.computer.mode, ComputerMode::Off);

        let server_id = computer_server_id(&bot.id);
        let ensure = crate::computer::session::ensure_computer_registered(&h.state, &bot.id).await;
        assert!(
            ensure.is_err(),
            "ensure against an Off bot must fail closed at the allowlist write"
        );
        let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
        assert_eq!(
            stored.computer.mode,
            ComputerMode::Off,
            "the ensure must not resurrect the Off decision it raced"
        );
        assert!(
            !stored.computer.mcp_servers.contains(&server_id),
            "no allowlist entry is written once the mode is Off"
        );
        assert!(
            h.state.mcp_manager.get_server(&server_id).await.is_none(),
            "the ensure's just-registered clone is removed again"
        );
    }

    #[tokio::test]
    async fn mode_off_teardown_removes_a_warm_only_shim() {
        // AUDIT-LIFE #6: a warm ensure registers the shim in the MCP
        // manager; if the session record mirroring it is lost
        // (`clone_active` false again), mode-off must still stop the
        // shim. `forget` reproduces exactly that record-less state.
        let h = harness().await;
        let exe = write_fake_cua_driver(&h.root);
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Warm Only Bot",
                Some(computer_config(ComputerMode::Computer)),
            ))
            .await
            .unwrap();

        let _driver_env = ComputerDriverBinGuard::set_to(&exe);
        let server_id = crate::computer::session::ensure_computer_registered(&h.state, &bot.id)
            .await
            .expect("warm ensure registers the clone");
        assert!(
            h.state.mcp_manager.get_server(&server_id).await.is_some(),
            "precondition: the warm shim is registered"
        );
        h.state.computer_sessions.forget(&bot.id);
        assert!(
            h.state.mcp_manager.get_server(&server_id).await.is_some(),
            "precondition: forgetting the record leaves the shim registered"
        );

        let Json(updated) = update_bot(
            State(h.state.clone()),
            Path(bot.id.clone()),
            Json(UpdateBotRequest {
                computer: Some(computer_config(ComputerMode::Off)),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        assert_eq!(updated.computer.mode, ComputerMode::Off);
        assert!(
            h.state.mcp_manager.get_server(&server_id).await.is_none(),
            "mode-off teardown must remove the warm-only shim registration"
        );
    }

    #[test]
    fn forget_clone_lock_prunes_the_map_entry() {
        // AUDIT-LIFE (lock pruning): teardown drops the bot's entry;
        // the next `clone_lock_for` for a restored id creates a fresh
        // lock object instead of resurrecting the pruned one.
        let bot_id = format!("bot_prune_{}", Uuid::new_v4().simple());
        let first = clone_lock_for(&bot_id);
        {
            let locks = BOT_CLONE_LOCKS.get().expect("lock map initialized");
            let guard = locks.lock().unwrap_or_else(|p| p.into_inner());
            assert!(guard.contains_key(&bot_id), "precondition: entry exists");
        }
        forget_clone_lock(&bot_id);
        {
            let locks = BOT_CLONE_LOCKS.get().expect("lock map initialized");
            let guard = locks.lock().unwrap_or_else(|p| p.into_inner());
            assert!(
                !guard.contains_key(&bot_id),
                "entry pruned by forget_clone_lock"
            );
        }
        let second = clone_lock_for(&bot_id);
        assert!(
            !Arc::ptr_eq(&first, &second),
            "a pruned lock is recreated fresh on demand"
        );
    }

    #[tokio::test]
    async fn delete_bot_prunes_computer_ensure_failure_entry() {
        let h = harness().await;
        let bot = h
            .state
            .bot_manager
            .create_bot(create_request(
                "Failure Prune",
                Some(computer_config(ComputerMode::Computer)),
            ))
            .await
            .unwrap();
        {
            let failures = computer_ensure_failures();
            let mut guard = failures.lock().unwrap_or_else(|p| p.into_inner());
            record_computer_ensure_failure(&mut guard, &bot.id, Instant::now());
            assert!(guard.contains_key(&bot.id), "precondition: failure recorded");
        }

        let Json(resp) = delete_bot(
            State(h.state.clone()),
            Path(bot.id.clone()),
            Json(DeleteBotRequest {
                mode: BotDeleteMode::Complete,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.mode, BotDeleteMode::Complete);

        let failures = computer_ensure_failures();
        let guard = failures.lock().unwrap_or_else(|p| p.into_inner());
        assert!(
            !guard.contains_key(&bot.id),
            "delete_bot must prune COMPUTER_ENSURE_LAST_FAILURE entry"
        );
    }
}
