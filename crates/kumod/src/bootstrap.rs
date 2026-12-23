use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use kumo_luau::LuauChannelMessage;
use kumo_proto::{ComputerMode, EventEnvelope};
use tokio::sync::{broadcast, mpsc};
use tracing::{info, warn};

use kumo_agent::AgentLoop;
use kumo_bots::BotManager;
use kumo_external::ExternalAgentManager;
use kumo_hooks::PluginManager;
use kumo_mcp::McpManager;
use kumo_memory::{MemoryConfig, MemoryEngine};
use kumo_security::{ApprovalGate, Vault};
use kumo_server::AppState;
use kumo_store::Db;

use crate::lifecycle::prune_history_retention;
use crate::options::DaemonOptions;

/// `QuotaRefresher` backed by the daemon-owned `ExternalAgentManager`:
/// each refresh runs the same best-effort out-of-band probes the agent loop
/// uses at turn end. The manager is cloned into each call so the boxed
/// future owns its handle and the borrowed `&self` ends at the call.
#[derive(Clone)]
struct ManagerQuotaRefresher {
    manager: ExternalAgentManager,
}

impl kumo_server::QuotaRefresher for ManagerQuotaRefresher {
    fn refresh_rail(
        &self,
        rail_id: &str,
    ) -> Pin<Box<dyn Future<Output = Vec<kumo_external::QuotaProbeResult>> + Send + '_>> {
        let manager = self.manager.clone();
        let rail_id = rail_id.to_string();
        Box::pin(async move { manager.probe_rail_quota(&rail_id).await })
    }

    fn refresh_all(
        &self,
    ) -> Pin<Box<dyn Future<Output = Vec<kumo_external::QuotaProbeResult>> + Send + '_>> {
        let manager = self.manager.clone();
        Box::pin(async move { manager.probe_all_rails().await })
    }
}

/// Bridges `kumo_agent::ComputerSessionLifecycle` to `kumo_server`'s
/// per-bot computer session manager so turns auto-activate warm sessions
/// and stand them down on turn end.
struct ServerComputerLifecycle {
    state: AppState,
}

impl kumo_agent::ComputerSessionLifecycle for ServerComputerLifecycle {
    fn activate_computer_session<'a>(
        &'a self,
        bot_id: &'a str,
        mode: ComputerMode,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            if let Err(err) =
                kumo_server::activate_computer_session_for_bot(&self.state, bot_id, mode).await
            {
                warn!(bot_id = %bot_id, error = %err, "auto-start computer session failed");
                return Err(err);
            }
            // The decision layer is per bot and default-off: resolve the live
            // row's own config here, at the point a computer turn starts, so
            // enabling it takes effect on the next turn. A bot whose config is
            // unusable keeps the network-free heuristic (see
            // `computer_decider::backend_for`).
            crate::computer_decider::install_for_bot(
                &self.state.agent_loop,
                &self.state.db,
                &self.state.vault,
                bot_id,
            )
            .await;
            Ok(())
        })
    }

    fn finish_computer_turn<'a>(
        &'a self,
        bot_id: &'a str,
        mode: ComputerMode,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            kumo_server::finish_computer_turn(&self.state, bot_id, mode).await;
        })
    }
}
/// Loopback API base (`http://host:port`) handed to the spawned
/// computer-overlay process. An unspecified bind host (`0.0.0.0` /
/// `::`) normalizes to `127.0.0.1` — the overlay runs on this machine
/// even when the daemon binds every interface — and a bare IPv6
/// literal gets brackets so the authority parses.
fn overlay_api_base(opts: &DaemonOptions) -> String {
    let host = match opts.host.as_str() {
        "0.0.0.0" | "::" | "[::]" => "127.0.0.1".to_string(),
        host => host.to_string(),
    };
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host
    };
    format!("http://{host}:{}", opts.port)
}

/// Owns the daemon's ComputerEngine IPC server task, shutdown channel, and
/// on-disk nonce file so [`crate::lifecycle::RunningDaemon::shutdown`] can stop
/// the server cleanly and remove the nonce file instead of leaking them.
pub(crate) struct IpcServerHandle {
    shutdown_tx: Option<tokio::sync::watch::Sender<bool>>,
    task: Option<tokio::task::JoinHandle<()>>,
    nonce_file: std::path::PathBuf,
}

impl IpcServerHandle {
    pub(crate) async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(mut task) = self.task.take() {
            tokio::select! {
                res = &mut task => {
                    if let Err(err) = res {
                        warn!(error = %err, "computer-engine IPC server task join error");
                    }
                }
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {
                    warn!("shutdown: aborting computer-engine IPC server task after 2s");
                    task.abort();
                }
            }
        }
        Self::remove_nonce_file(&self.nonce_file);
    }

    fn remove_nonce_file(path: &std::path::Path) {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => warn!(
                path = %path.display(),
                error = %err,
                "failed to remove computer-engine IPC nonce file"
            ),
        }
    }
}

impl Drop for IpcServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
            if let Some(task) = self.task.take() {
                task.abort();
            }
            Self::remove_nonce_file(&self.nonce_file);
        }
    }
}

/// Initialize SQLite, Vault, ApprovalGate, PluginManager, MemoryEngine, BotManager, McpManager,
/// and AgentLoop without binding a TCP listener yet.
pub async fn bootstrap_state(
    opts: &DaemonOptions,
) -> Result<(AppState, mpsc::Receiver<LuauChannelMessage>)> {
    let (state, channel_rx, _) = bootstrap_inner(opts, false).await?;
    Ok((state, channel_rx))
}

/// Initialize daemon state plus the ComputerEngine IPC server handle owned by
/// [`crate::lifecycle::RunningDaemon`].
pub(crate) async fn bootstrap_daemon_state(
    opts: &DaemonOptions,
) -> Result<(
    AppState,
    mpsc::Receiver<LuauChannelMessage>,
    Option<IpcServerHandle>,
)> {
    bootstrap_inner(opts, true).await
}

async fn bootstrap_inner(
    opts: &DaemonOptions,
    start_ipc: bool,
) -> Result<(
    AppState,
    mpsc::Receiver<LuauChannelMessage>,
    Option<IpcServerHandle>,
)> {
    std::fs::create_dir_all(&opts.data_dir)
        .with_context(|| format!("failed to create data dir {}", opts.data_dir.display()))?;

    let db_path = opts.data_dir.join("kumo.db");
    let db = Db::open(&db_path)
        .with_context(|| format!("failed to open SQLite database {}", db_path.display()))?;

    // A turn in flight when the previous process died can never resume — its state lived in
    // memory. Close those rows now so health stops reporting phantom turns and a stale
    // `running` row never masquerades as live work.
    match db.reconcile_interrupted_turns().await {
        Ok(0) => {}
        Ok(closed) => info!(closed, "closed turns interrupted by the previous shutdown"),
        Err(err) => warn!(error = %err, "failed to reconcile interrupted turns"),
    }

    let vault_path = opts.data_dir.join("vault.json");
    let vault = Vault::open(&vault_path, opts.master_key.as_deref())
        .with_context(|| format!("failed to open Vault {}", vault_path.display()))?;

    let (event_tx, _) = broadcast::channel::<EventEnvelope>(512);
    let approval_gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
    let plugin_manager = PluginManager::new(
        &opts.plugins_dir,
        db.clone(),
        vault.clone(),
        approval_gate.clone(),
        event_tx.clone(),
    );

    let (channel_tx, channel_rx) = mpsc::channel::<LuauChannelMessage>(64);
    plugin_manager.set_channel_sender(channel_tx);

    let memory = MemoryEngine::new(
        db.clone(),
        plugin_manager.clone(),
        event_tx.clone(),
        MemoryConfig::default(),
    )
    // Tool-output offloads are written under `artifacts/tool_output`; without an explicit
    // root they would land in whatever directory the daemon happened to be started from.
    .with_workspace_root(&opts.workspace_dir);

    let bot_manager = BotManager::new(db.clone(), event_tx.clone());
    let _primary_bot = bot_manager
        .ensure_default_primary()
        .await
        .context("failed to bootstrap default Primary Bot")?;

    // Synthesize a persisted BotRosterUpdated snapshot at startup, before the
    // TCP listener is bound (see lifecycle::start_daemon). Roster events are
    // otherwise emitted only on mutation, and ensure_default_primary emits
    // nothing when a correct Primary already exists -- so a client that
    // connects late with its cursor ahead of the last mutation would replay
    // nothing and keep showing a stale/empty roster. Emitting even on an
    // empty database is deliberate: an empty roster is a definitive "no
    // bots" answer for the client, distinct from "roster not loaded yet".
    bot_manager.emit_current_roster().await;

    let mcp_manager = McpManager::new();
    let external_agents = ExternalAgentManager::new(
        vault.clone(),
        approval_gate.clone(),
        &opts.workspace_dir,
        db.clone(),
    )
    // Roots isolated ACP profiles at <data_dir>/profiles/<bot>/<preset>/.
    .with_data_dir(opts.data_dir.clone())
    .with_mcp_manager(Arc::new(mcp_manager.clone()));

    let agent_config = opts.agent_config();
    info!(
        max_iterations = agent_config.max_iterations,
        max_identical_tool_calls = agent_config.max_identical_tool_calls,
        approval_wait_timeout_secs = agent_config.approval_wait_timeout.as_secs(),
        max_tokens = ?agent_config.max_tokens,
        turn_wall_clock_secs = agent_config
            .max_turn_wall_clock
            .map(|d| d.as_secs())
            .unwrap_or(0),
        tool_timeout_secs = agent_config.tool_timeout.as_secs(),
        "agent loop configuration"
    );

    let agent_loop = AgentLoop::new(
        db.clone(),
        vault.clone(),
        approval_gate.clone(),
        plugin_manager.clone(),
        memory.clone(),
        bot_manager.clone(),
        event_tx.clone(),
        &opts.workspace_dir,
        agent_config,
    );
    agent_loop.set_external_tools(Arc::new(mcp_manager.clone()));
    agent_loop.set_external_agents(external_agents.clone());

    // Reconcile background jobs left behind by a previous process: report the ones that
    // finished while we were down and mark the ones that vanished, so a stale `running`
    // row never masquerades as live work.
    match agent_loop.reconcile_background_jobs().await {
        Ok((0, 0)) => {}
        Ok((finished, lost)) => info!(
            finished,
            lost, "reconciled background jobs from the previous run"
        ),
        Err(err) => warn!(error = %err, "failed to reconcile background jobs"),
    }

    prune_history_retention(&agent_loop).await;

    match plugin_manager
        .load_all_from_dir(opts.auto_approve_builtin_plugins)
        .await
    {
        Ok(loaded) => {
            info!(
                count = loaded.len(),
                plugins_dir = %opts.plugins_dir.display(),
                "loaded Luau plugins at startup"
            );
        }
        Err(err) => {
            warn!(
                error = %err,
                plugins_dir = %opts.plugins_dir.display(),
                "plugin directory scan failed; continuing without plugins"
            );
        }
    }

    let mut server_limits = opts.server_limits();
    server_limits.allowed_origins = opts.allowed_origins();

    // Computer control: ONE lock instance shared by the server state, the
    // session manager, and the agent gate's adapter (contract §4.2 — two
    // instances would make park/epoch meaningless).
    let computer_control = Arc::new(kumo_security::ComputerControl::new());
    let computer_sessions =
        kumo_server::ComputerSessionManager::new(Some(computer_control.clone()));
    let shared_computer_control = Arc::new(kumo_agent::computer_gate::SharedComputerControl::new(
        computer_control.clone(),
    ));
    computer_sessions.set_shared_control(Arc::clone(&shared_computer_control));
    // The overlay child process polls/posts over HTTP, so the manager
    // needs the daemon's loopback base at session-start spawn time.
    // Built from the bind host/port opts (the listener binds these
    // same values in `start_daemon`); unspecified binds normalize to
    // loopback because the overlay always runs on this machine.
    computer_sessions.set_overlay_api_base(overlay_api_base(opts));
    let clocks_sink = Arc::new(kumo_computer::clocks::SixClocksSink::new(
        opts.data_dir.join("computer").join("clocks"),
    ));
    agent_loop.set_computer_control(shared_computer_control);
    agent_loop.set_six_clocks(Arc::clone(&clocks_sink));
    // Decision-layer default (Computer Engine v2): the daemon starts with the
    // network-free heuristic. Only a bot whose own `computer.decision` config
    // is usable and whose Vault key exists swaps in the Decisions API backend,
    // resolved when that bot's computer turn starts
    // (`ServerComputerLifecycle::activate_computer_session`). This is the
    // default-off rule in code: no usable config, no decision-model call.
    agent_loop.set_decider(Some(Arc::new(kumo_computer::decider::LocalHeuristic)));
    {
        let external_for_instant = external_agents.clone();
        agent_loop.set_on_instant_action(Arc::new(move |bot_id, xml| {
            external_for_instant.note_instant_action(bot_id, xml);
        }));
    }
    {
        let cc_for_mcp = Arc::clone(&computer_control);
        mcp_manager.set_computer_holder_guard(Arc::new(move |bot_id, tool_name| {
            if cc_for_mcp.holder(bot_id) != kumo_proto::ComputerControlHolder::Bot {
                Some(format!(
                    "tool '{tool_name}' was not executed: user took control of this computer (takeover)"
                ))
            } else {
                None
            }
        }));
        let sessions_for_mcp = Arc::new(computer_sessions.clone());
        mcp_manager.set_computer_caption_sink(Arc::new(move |bot_id, caption| {
            sessions_for_mcp.note_caption(bot_id, caption);
        }));
    }

    let state = AppState {
        db,
        vault: vault.clone(),
        approval_gate,
        plugin_manager,
        memory,
        bot_manager,
        agent_loop,
        mcp_manager,
        quota_prober: Some(Arc::new(ManagerQuotaRefresher {
            manager: external_agents.clone(),
        })),
        external_agents,
        provider_login: kumo_provider::ProviderLoginManager::new(vault),
        provider_install: kumo_provider::ProviderInstallManager::new(),
        event_tx,
        started_at: Instant::now(),
        server_limits,
        computer_control: Some(computer_control),
        computer_sessions,
        clocks_sink: Arc::clone(&clocks_sink),
    };
    state
        .agent_loop
        .set_computer_lifecycle(Arc::new(ServerComputerLifecycle {
            state: state.clone(),
        }));

    // Start the unified Named-Pipe / UDS ComputerEngine IPC server and publish
    // its endpoint + nonce file to `kumo-mcp::proxy` (never via env vars).
    let mut ipc_handle = None;
    if start_ipc {
        let nonce = kumo_computer::ipc::generate_nonce();
        let nonce_file = kumo_computer::ipc::nonce_file_path(&opts.data_dir);
        let pipe_name = kumo_computer::ipc::pipe_name_for_pid(std::process::id());
        match kumo_computer::ipc::write_nonce_file(&nonce_file, &nonce) {
            Ok(()) => {
                let handler = Arc::new(kumo_server::DaemonComputerEngineHandler::new(
                    state.db.clone(),
                    state.mcp_manager.clone(),
                    state.approval_gate.clone(),
                    state.computer_sessions.clone(),
                    state.computer_control.clone(),
                    Arc::clone(&clocks_sink),
                    state.event_tx.clone(),
                ));
                let (ipc_shutdown_tx, ipc_shutdown_rx) = tokio::sync::watch::channel(false);
                match kumo_computer::ipc::spawn_ipc_server(
                    pipe_name.clone(),
                    nonce,
                    handler,
                    ipc_shutdown_rx,
                ) {
                    Ok(task) => {
                        kumo_mcp::proxy::publish_daemon_ipc_target(
                            pipe_name.clone(),
                            nonce_file.clone(),
                        );
                        ipc_handle = Some(IpcServerHandle {
                            shutdown_tx: Some(ipc_shutdown_tx),
                            task: Some(task),
                            nonce_file,
                        });
                        info!(pipe = %pipe_name, "started computer-engine IPC server");
                    }
                    Err(err) => {
                        IpcServerHandle::remove_nonce_file(&nonce_file);
                        warn!(
                            pipe = %pipe_name,
                            error = %err,
                            "failed to bind computer-engine IPC server"
                        );
                    }
                }
            }
            Err(err) => {
                warn!(
                    path = %nonce_file.display(),
                    error = %err,
                    "failed to write computer-engine IPC nonce file"
                );
            }
        }
    }

    let swept = kumo_server::cleanup_unbound_uploads(&state).await;
    if swept > 0 {
        tracing::info!(count = swept, "swept unbound uploads at startup");
    }

    // Restart reconciliation: the MCP manager is process-local, so after a
    // restart every per-bot browser clone is unregistered while the persisted
    // allowlist still names it — the bot would keep a stale entry and start
    // with zero browser tools. Register them again in the background: the
    // listener must not wait on a roster of 30 s handshakes, and any failure
    // inside the sweep is a WARN that can never take the daemon down (the
    // returned state is already complete and independent of this task).
    // Computer boot sweep (contract §1.6): resets in-memory sessions to
    // Off and warns about orphan daemons. It starts/stops no process while
    // the O-6 gate is closed, so it is safe to run in the background too.
    let computer_sweep_state = state.clone();
    tokio::spawn(async move {
        let report = kumo_server::sweep_computer_sessions(computer_sweep_state).await;
        if report.sessions_reset > 0 || report.orphans_warned > 0 {
            info!(
                sessions_reset = report.sessions_reset,
                orphans_warned = report.orphans_warned,
                orphan_stop_attempted = report.orphan_stop_attempted,
                "computer session boot sweep finished"
            );
        }
    });

    let sweep_state = state.clone();
    tokio::spawn(async move {
        let report = kumo_server::sweep_browser_clones(sweep_state).await;
        if report.targeted > 0 {
            info!(
                targeted = report.targeted,
                ensured = report.ensured,
                failed = report.failed,
                skipped_no_home = report.skipped_no_home,
                skipped_missing_cli = report.skipped_missing_cli,
                "browser clone restart sweep finished"
            );
        }
    });

    // Computer clone restart sweep (the browser sweep's twin): the MCP
    // registry is process-local, so after a restart a `Computer`/`Vm`
    // bot's persisted allowlist named a clone that no longer existed and
    // the bot reported `driver=ready` with zero computer tools.
    // Registering every Computer/Vm clone again in the background
    // restores the tools without starting a session (no silent
    // auto-start); failures are per-bot WARNs inside the sweep and can
    // never take the daemon down.
    let computer_clone_sweep_state = state.clone();
    tokio::spawn(async move {
        let report = kumo_server::sweep_computer_clones(computer_clone_sweep_state).await;
        if report.targeted > 0 {
            info!(
                targeted = report.targeted,
                ensured = report.ensured,
                failed = report.failed,
                "computer clone restart sweep finished"
            );
        }
    });

    Ok((state, channel_rx, ipc_handle))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::lifecycle::start_daemon;

    fn temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "kumod_test_{label}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    #[tokio::test]
    async fn daemon_bootstraps_without_creating_a_bot_and_shuts_down_cleanly() {
        let root = temp_root("bootstrap");
        let data_dir = root.join("data");
        let plugins_dir = root.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();

        let daemon = start_daemon(DaemonOptions {
            host: "127.0.0.1".to_string(),
            port: 0,
            data_dir: data_dir.clone(),
            plugins_dir,
            workspace_dir: root.clone(),
            auto_approve_builtin_plugins: true,
            master_key: Some("kumod-test-master-key".to_string()),
            ..DaemonOptions::default()
        })
        .await
        .expect("start_daemon on ephemeral port");

        // `ensure_default_primary` no longer auto-creates a bot on an empty
        // database, so a fresh bootstrap starts with no bots.
        let bots = daemon.state.bot_manager.list_bots().await.unwrap();
        assert!(
            bots.is_empty(),
            "fresh bootstrap must not auto-create a bot"
        );
        assert_ne!(daemon.addr.port(), 0);

        let nonce_file = kumo_computer::ipc::nonce_file_path(&data_dir);
        assert!(
            nonce_file.exists(),
            "IPC nonce file should exist while daemon is running"
        );

        daemon.shutdown().await.expect("graceful shutdown");
        assert!(
            !nonce_file.exists(),
            "IPC nonce file must be removed on daemon shutdown"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn overlay_api_base_normalizes_unspecified_binds_to_loopback() {
        let base = |host: &str, port: u16| {
            overlay_api_base(&DaemonOptions {
                host: host.to_string(),
                port,
                ..DaemonOptions::default()
            })
        };
        assert_eq!(base("127.0.0.1", 8787), "http://127.0.0.1:8787");
        assert_eq!(base("0.0.0.0", 8787), "http://127.0.0.1:8787");
        assert_eq!(base("::", 8787), "http://127.0.0.1:8787");
        assert_eq!(base("::1", 8787), "http://[::1]:8787");
        assert_eq!(base("[::1]", 8787), "http://[::1]:8787");
        assert_eq!(base("localhost", 9000), "http://localhost:9000");
    }
}
