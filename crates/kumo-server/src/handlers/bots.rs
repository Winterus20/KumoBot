use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use kumo_mcp::browser_registration::{
    browser_mcp_cli_path, browser_profile_dir, browser_server_id, clone_config_for_bot,
    ensure_browser_clone, BrowserCloneOutcome,
};
use kumo_proto::{
    ArchivedBotSummary, BotDeleteMode, BotProfile, ClearChatResponse, ComputerMode,
    CreateBotRequest, DeleteArchivedResponse, DeleteBotRequest, DeleteBotResponse, McpServerStatus,
    MemoryItemDto, UpdateBotRequest, UpdateMemoryPinRequest,
};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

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
    Ok((StatusCode::CREATED, Json(bot)))
}

pub async fn update_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotRequest>,
) -> Result<Json<BotProfile>, ApiError> {
    let updated = state
        .bot_manager
        .update_bot(&id, req)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("bot '{id}' not found")))?;
    spawn_browser_clone_ensure(&state, &updated);
    Ok(Json(updated))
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

/// Registers the per-bot Playwright MCP clone and puts its id on
/// `bot.computer.mcp_servers`, for any bot whose computer mode is on —
/// `Browser`, `Computer`, and `Vm` alike, because all three modes drive the
/// same browser surface (browser is the first access layer of computer use,
/// and `kumo-agent`'s surface gate keys off the `browser-` prefix, not the
/// mode variant).
///
/// Idempotent and safe on every create/update plus once at daemon start (see
/// [`sweep_browser_clones`]): a live `Connected` clone is never touched, a
/// tracked-but-dead clone (`Error` / `Disconnected`, e.g. the node process
/// died with the previous daemon) is re-registered, and a missing clone is
/// registered fresh.
///
/// Per-bot serialization closes the get-before-add TOCTOU window in
/// `ensure_browser_clone`: concurrent updates for one bot cannot spawn two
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

    let outcome = ensure_browser_clone(&state.mcp_manager, bot_id, home).await;
    let server_id = match outcome {
        BrowserCloneOutcome::Registered { server_id } => server_id,
        BrowserCloneOutcome::AlreadyRegistered { server_id } => {
            // `ensure_browser_clone` trusts any tracked id, including one whose
            // process is gone. Revive that case explicitly so a dead clone
            // never leaves the bot with a stale allowlist and zero tools.
            let status = state
                .mcp_manager
                .get_server(&server_id)
                .await
                .map(|s| s.status);
            if clone_needs_revival(status) {
                revive_browser_clone(state, bot_id, home, &server_id).await;
            }
            server_id
        }
        // Missing CLI and directory failures are already WARNed in kumo-mcp;
        // the bot stays valid without a clone and without an allowlist entry.
        BrowserCloneOutcome::MissingCli { .. } | BrowserCloneOutcome::DirError { .. } => {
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

/// Re-registers a dead clone with the live clone template.
///
/// Keeps the same id (the allowlist entry is unchanged), drops the old scope
/// (if any) and respawns the node process; a failed revival is a WARN and
/// leaves the bot unchanged for the next ensure pass to retry.
async fn revive_browser_clone(state: &AppState, bot_id: &str, home: &FsPath, server_id: &str) {
    // The CLI was already verified by `ensure_browser_clone`, so re-adding
    // the enabled template is safe; a failed handshake is reported below.
    let config = clone_config_for_bot(bot_id, home, &browser_mcp_cli_path(home), true);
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
}

/// Per-bot lock map for [`ensure_browser_clone_for_bot`].
///
/// One `Mutex` per bot id; the outer lock only guards the map lookup. Entries
/// are never pruned: they are as bounded as the bot table itself.
static BOT_CLONE_LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();

fn clone_lock_for(bot_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    let locks = BOT_CLONE_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = locks
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .entry(bot_id.to_string())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

/// The daemon data home (`--data-dir`), read from SQLite's own view of its
/// main database file: the home is the directory that holds `kumo.db`, so no
/// path is guessed here. An in-memory database (tests) has no file and thus
/// no home; callers then skip filesystem-backed registration instead of
/// inventing a fallback directory.
async fn resolve_data_home(state: &AppState) -> Option<PathBuf> {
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
    /// The Playwright MCP CLI is absent; every target was skipped and counted
    /// here.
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

    if !browser_mcp_cli_path(&home).is_file() {
        warn!(
            cli_path = %browser_mcp_cli_path(&home).display(),
            targeted = report.targeted,
            "browser clone startup sweep skipped: Playwright MCP cli.js is missing"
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
    let paths = state
        .db
        .list_attachments_for_bot(&id)
        .await?
        .iter()
        .map(|a| a.rel_path.clone())
        .collect::<Vec<_>>();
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

    if !remove_profile {
        return;
    }

    // In-memory databases (tests) have no home, and then there is no profile
    // directory to remove; the clone process was still stopped above.
    let Some(home) = resolve_data_home(state).await else {
        return;
    };
    remove_bot_computer_dir(&bot_computer_dir(&home, bot_id), bot_id).await;
}

/// `<home>/computer/<bot_id>`, the parent of the profile/output dirs that
/// `kumo-mcp` helpers return. kumo-mcp exposes no helper for the parent yet
/// (candidate for one); deriving it from the profile path keeps the layout in
/// one place.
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
        BROWSER_MCP_CLI_ENV,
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

        // These tests own the CLI path: a developer's real
        // `KUMO_BROWSER_MCP_CLI` override must not spawn a real Playwright
        // server behind the fake pinned path used here.
        std::env::remove_var(BROWSER_MCP_CLI_ENV);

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
            Json(create_request("Off Bot", None)),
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
            Json(create_request("Switch Bot", None)),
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
            assert_eq!(
                stored.computer.mcp_servers,
                vec![server_id.clone()],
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
            .create_bot(create_request("Sweep Off", None))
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
}
