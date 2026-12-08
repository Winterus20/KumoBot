use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use kumo_luau::LuauChannelMessage;
use kumo_proto::{CreateSessionRequest, EventEnvelope};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant as TokioInstant;
use tracing::{info, warn};

use kumo_core::agent::usage_meter::UsageMeterConfig;
use kumo_core::agent::{AgentConfig, AgentLoop};
use kumo_core::bots::BotManager;
use kumo_core::external::ExternalAgentManager;
use kumo_core::hooks::PluginManager;
use kumo_core::mcp::McpManager;
use kumo_core::memory::{MemoryConfig, MemoryEngine};
use kumo_core::provider::MockProvider;
use kumo_core::security::{ApprovalGate, Vault};
use kumo_core::server::{serve_with_shutdown, AppState, ServerLimits};
use kumo_core::store::Db;

/// Default grace period for in-flight turns during a graceful shutdown.
pub const DEFAULT_SHUTDOWN_GRACE_SECS: u64 = 10;

/// Configuration options for starting the `kumod` daemon.
#[derive(Debug, Clone)]
pub struct DaemonOptions {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub ui_dist: Option<PathBuf>,
    pub workspace_dir: PathBuf,
    pub mock_llm: bool,
    pub auto_approve_builtin_plugins: bool,
    pub master_key: Option<String>,
    /// Maximum tool-call iterations the agent loop may take within one turn.
    pub max_iterations: usize,
    /// Trip the infinite-loop breaker after this many identical tool calls in a turn.
    pub max_identical_tool_calls: usize,
    /// How long a turn blocks on the Approval Gate before failing.
    pub approval_timeout_secs: u64,
    /// Per-response completion budget handed to the provider.
    pub max_tokens: u32,
    /// Wall-clock ceiling for one turn, enforced per iteration by `AgentLoop` and surfaced
    /// as `AgentError::TurnTimeout`.
    pub turn_wall_clock_secs: u64,
    /// Maximum concurrent in-flight HTTP requests (`0` disables the limit).
    pub concurrency_limit: usize,
    /// Extra CORS origins allowed on top of loopback and the Tauri shell.
    pub allowed_origins: Vec<String>,
    /// Bounded grace period for in-flight turns during shutdown.
    pub shutdown_grace_secs: u64,
    /// Advisory per-session USD budget printed in the usage meter (never enforced).
    pub usage_budget_usd: Option<f64>,
    /// Advisory per-session token budget printed in the usage meter (never enforced).
    pub usage_budget_tokens: Option<u64>,
    /// Disable the per-turn usage meter entirely.
    pub no_usage_meter: bool,
    /// Skip the experimental Copilot subscription-quota probe.
    pub no_quota_probe: bool,
}

impl Default for DaemonOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8787,
            data_dir: PathBuf::from("./data"),
            plugins_dir: PathBuf::from("./plugins"),
            ui_dist: Some(PathBuf::from("./apps/kumo-ui/dist")),
            workspace_dir: PathBuf::from("."),
            mock_llm: false,
            auto_approve_builtin_plugins: true,
            master_key: None,
            max_iterations: 25,
            max_identical_tool_calls: 3,
            approval_timeout_secs: 300,
            max_tokens: 4096,
            turn_wall_clock_secs: 900,
            concurrency_limit: 64,
            allowed_origins: Vec::new(),
            shutdown_grace_secs: DEFAULT_SHUTDOWN_GRACE_SECS,
            usage_budget_usd: None,
            usage_budget_tokens: None,
            no_usage_meter: false,
            no_quota_probe: false,
        }
    }
}

impl DaemonOptions {
    /// Builds the loop configuration field-by-field.
    ///
    /// `AgentConfig` is owned by the agent-loop work, so this sets only the
    /// fields that are already part of its public contract and falls back to
    /// `AgentConfig::default()` for the rest (e.g. `turn_lock_timeout`).
    fn agent_config(&self) -> AgentConfig {
        AgentConfig {
            max_iterations: self.max_iterations,
            max_identical_tool_calls: self.max_identical_tool_calls,
            approval_wait_timeout: Duration::from_secs(self.approval_timeout_secs),
            enable_prompt_cache: true,
            max_tokens: Some(self.max_tokens),
            temperature: None,
            max_turn_wall_clock: (self.turn_wall_clock_secs > 0)
                .then(|| Duration::from_secs(self.turn_wall_clock_secs)),
            usage_meter: UsageMeterConfig {
                enabled: !self.no_usage_meter,
                session_budget_usd: self.usage_budget_usd,
                session_budget_tokens: self.usage_budget_tokens,
            },
            probe_subscription_quota: !self.no_quota_probe,
            ..AgentConfig::default()
        }
    }

    fn server_limits(&self) -> ServerLimits {
        ServerLimits {
            concurrency_limit: self.concurrency_limit,
            ..ServerLimits::default()
        }
    }

    fn allowed_origins(&self) -> Vec<String> {
        self.allowed_origins
            .iter()
            .flat_map(|o| o.split(','))
            .map(str::trim)
            .filter(|o| !o.is_empty())
            .map(str::to_string)
            .collect()
    }
}

/// Result of the bounded shutdown drain.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DrainOutcome {
    /// `true` when every in-flight turn finished inside the grace period.
    drained: bool,
    /// Turns still running when the grace period elapsed (0 when drained).
    remaining: u32,
    waited: Duration,
}

/// Waits up to `grace` for in-flight turns to finish, logging progress.
///
/// Individual turns cannot be cancelled portably here (`AgentLoop::cancel_session`
/// needs a session id this layer does not track), so the correct scope is a
/// bounded wait: give turns a chance to finish cleanly, log what is left, and
/// never block process exit indefinitely.
async fn drain_active_turns<F>(
    active_turns: F,
    grace: Duration,
    poll_interval: Duration,
) -> DrainOutcome
where
    F: Fn() -> u32,
{
    let started = TokioInstant::now();
    let initial = active_turns();
    if initial == 0 {
        info!("shutdown: no in-flight turns to drain");
        return DrainOutcome {
            drained: true,
            remaining: 0,
            waited: Duration::ZERO,
        };
    }

    info!(
        active_turns = initial,
        grace_secs = grace.as_secs_f64(),
        "shutdown: draining in-flight turns before exit"
    );

    let deadline = started + grace;
    let mut last_reported = initial;
    loop {
        let remaining = active_turns();
        if remaining == 0 {
            let waited = started.elapsed();
            info!(
                waited_ms = waited.as_millis() as u64,
                "shutdown: all in-flight turns finished"
            );
            return DrainOutcome {
                drained: true,
                remaining: 0,
                waited,
            };
        }

        let now = TokioInstant::now();
        if now >= deadline {
            let waited = started.elapsed();
            warn!(
                remaining_turns = remaining,
                waited_ms = waited.as_millis() as u64,
                "shutdown: grace period elapsed with turns still in flight; proceeding \
                 (their journal rows stay 'running' and are reconciled on next boot)"
            );
            return DrainOutcome {
                drained: false,
                remaining,
                waited,
            };
        }

        if remaining != last_reported {
            info!(
                remaining_turns = remaining,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "shutdown: still draining turns"
            );
            last_reported = remaining;
        }

        tokio::time::sleep(poll_interval.min(deadline - now)).await;
    }
}

/// Handle to a running `kumod` HTTP/WebSocket server and background channel consumer.
pub struct RunningDaemon {
    pub state: AppState,
    pub addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    server_task: Option<JoinHandle<std::io::Result<()>>>,
    channel_task: Option<JoinHandle<()>>,
    shutdown_grace: Duration,
}

impl RunningDaemon {
    pub async fn shutdown(mut self) -> Result<()> {
        // 1. Stop accepting new requests; in-flight HTTP requests get axum's
        //    graceful shutdown, which keeps the listener task alive until they finish.
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }

        // 2. Give in-flight turns a bounded chance to finish and persist their
        //    messages/tool rows instead of being dropped with the runtime.
        let outcome = drain_active_turns(
            || self.state.agent_loop.active_session_count(),
            self.shutdown_grace,
            Duration::from_millis(250),
        )
        .await;
        if !outcome.drained {
            warn!(
                remaining_turns = outcome.remaining,
                "shutdown: proceeding with turns still active after grace period"
            );
        }

        // 3. Tear down the server within the same bounded budget: a client holding a
        //    hanging request must not be able to stretch process exit indefinitely.
        //    On timeout the handle is dropped (detaching, not aborting, the task) and
        //    the process exits anyway.
        if let Some(handle) = self.server_task.take() {
            match tokio::time::timeout(self.shutdown_grace, handle).await {
                Ok(Ok(res)) => res.context("HTTP server exited with error")?,
                Ok(Err(err)) => warn!(error = %err, "HTTP server task join error"),
                Err(_) => warn!(
                    grace_secs = self.shutdown_grace.as_secs_f64(),
                    "shutdown: HTTP server still serving in-flight requests after the grace period"
                ),
            }
        }
        if let Some(handle) = self.channel_task.take() {
            handle.abort();
        }
        self.state.mcp_manager.shutdown_all().await;
        self.state.external_agents.shutdown().await;
        Ok(())
    }
}

/// Initialize SQLite, Vault, ApprovalGate, PluginManager, MemoryEngine, BotManager, McpManager,
/// and AgentLoop without binding a TCP listener yet.
pub async fn bootstrap_state(
    opts: &DaemonOptions,
) -> Result<(AppState, mpsc::Receiver<LuauChannelMessage>)> {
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
        Ok(closed) => info!(
            closed,
            "closed turns interrupted by the previous shutdown"
        ),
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

    let mcp_manager = McpManager::new();
    let external_agents =
        ExternalAgentManager::new(vault.clone(), approval_gate.clone(), &opts.workspace_dir);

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

    // Retain a bounded history. Both tables are append-only by design, so without a sweep
    // a daemon that runs for months accumulates rows nobody will ever read. Terminal jobs
    // and finished turns older than the retention window go; running work never does.
    const RETENTION_DAYS: i64 = 7;
    match agent_loop.prune_history(Duration::from_secs(RETENTION_DAYS as u64 * 24 * 3600)).await {
        Ok((0, 0)) => {}
        Ok((jobs, steps)) => info!(
            jobs,
            steps, "pruned old background job rows and journal steps"
        ),
        Err(err) => warn!(error = %err, "failed to prune history"),
    }

    if opts.mock_llm {
        let mock = Arc::new(MockProvider::new());
        agent_loop.register_provider("mock", mock);
        info!("--mock-llm enabled: registered deterministic MockProvider");
    }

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

    let ui_dist_dir = opts.ui_dist.clone().filter(|p| p.is_dir());

    let mut server_limits = opts.server_limits();
    server_limits.allowed_origins = opts.allowed_origins();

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
        provider_login: kumo_core::provider::ProviderLoginManager::new(vault),
        event_tx,
        started_at: Instant::now(),
        ui_dist_dir,
        server_limits,
    };

    Ok((state, channel_rx))
}

/// Start `kumod` on `{host}:{port}` and return a [`RunningDaemon`] handle.
pub async fn start_daemon(opts: DaemonOptions) -> Result<RunningDaemon> {
    let (state, channel_rx) = bootstrap_state(&opts).await?;

    let bind_addr: SocketAddr = format!("{}:{}", opts.host, opts.port)
        .parse()
        .with_context(|| format!("invalid bind address '{}:{}'", opts.host, opts.port))?;
    let listener = TcpListener::bind(bind_addr)
        .await
        .with_context(|| format!("failed to bind {bind_addr}"))?;
    let addr = listener.local_addr()?;

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let server_state = state.clone();
    let server_task = tokio::spawn(async move {
        serve_with_shutdown(listener, server_state, async move {
            let _ = shutdown_rx.await;
        })
        .await
    });

    let channel_task = spawn_channel_consumer(state.clone(), channel_rx);

    Ok(RunningDaemon {
        state,
        addr,
        shutdown_tx: Some(shutdown_tx),
        server_task: Some(server_task),
        channel_task: Some(channel_task),
        shutdown_grace: Duration::from_secs(opts.shutdown_grace_secs),
    })
}

fn spawn_channel_consumer(
    state: AppState,
    mut rx: mpsc::Receiver<LuauChannelMessage>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut channel_sessions: HashMap<String, String> = HashMap::new();
        while let Some(msg) = rx.recv().await {
            if let Err(err) =
                handle_inbound_channel_message(&state, &mut channel_sessions, msg).await
            {
                warn!(error = %err, "failed to route inbound Luau channel message");
            }
        }
    })
}

async fn handle_inbound_channel_message(
    state: &AppState,
    channel_sessions: &mut HashMap<String, String>,
    msg: LuauChannelMessage,
) -> Result<()> {
    let target_bot_id = match msg.bot_id.clone() {
        Some(id) => id,
        None => state
            .bot_manager
            .get_primary_bot()
            .await?
            .map(|b| b.id)
            .context("no primary bot available for channel message")?,
    };

    let session_id = if let Some(explicit) = msg.session_id.clone() {
        explicit
    } else {
        let chat_key = format!(
            "{}:{}",
            msg.channel,
            msg.external_chat_id
                .as_deref()
                .unwrap_or(&msg.external_user_id)
        );
        let session_title = format!("Channel ({chat_key})");
        if let Some(cached_sid) = channel_sessions.get(&chat_key).cloned() {
            if state.db.get_session(&cached_sid).await?.is_some() {
                cached_sid
            } else {
                create_and_bind_channel_session(
                    state,
                    channel_sessions,
                    &target_bot_id,
                    &chat_key,
                    &session_title,
                )
                .await?
            }
        } else if let Some(existing) = state
            .db
            .list_sessions(None)
            .await?
            .into_iter()
            .find(|s| s.title == session_title)
        {
            channel_sessions.insert(chat_key, existing.id.clone());
            existing.id
        } else {
            create_and_bind_channel_session(
                state,
                channel_sessions,
                &target_bot_id,
                &chat_key,
                &session_title,
            )
            .await?
        }
    };

    state
        .agent_loop
        .start_turn(&session_id, &msg.content, Some(target_bot_id))
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(())
}

async fn create_and_bind_channel_session(
    state: &AppState,
    channel_sessions: &mut HashMap<String, String>,
    bot_id: &str,
    chat_key: &str,
    session_title: &str,
) -> Result<String> {
    let sess = state
        .db
        .create_session(CreateSessionRequest {
            bot_id: bot_id.to_string(),
            title: Some(session_title.to_string()),
        })
        .await?;
    channel_sessions.insert(chat_key.to_string(), sess.id.clone());
    Ok(sess.id)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use kumo_core::provider::{MockProvider, MockTurn, ProviderStreamChunk};

    use super::*;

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
    async fn daemon_bootstraps_primary_bot_and_shuts_down_cleanly() {
        let root = temp_root("bootstrap");
        let data_dir = root.join("data");
        let plugins_dir = root.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();

        let daemon = start_daemon(DaemonOptions {
            host: "127.0.0.1".to_string(),
            port: 0,
            data_dir,
            plugins_dir,
            ui_dist: None,
            workspace_dir: root.clone(),
            mock_llm: true,
            auto_approve_builtin_plugins: true,
            master_key: Some("kumod-test-master-key".to_string()),
            ..DaemonOptions::default()
        })
        .await
        .expect("start_daemon on ephemeral port");

        let bots = daemon.state.bot_manager.list_bots().await.unwrap();
        assert_eq!(bots.len(), 1);
        assert!(bots[0].is_primary);
        assert_ne!(daemon.addr.port(), 0);

        daemon.shutdown().await.expect("graceful shutdown");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn agent_config_is_built_from_daemon_options() {
        let opts = DaemonOptions {
            max_iterations: 7,
            max_identical_tool_calls: 2,
            approval_timeout_secs: 45,
            max_tokens: 1234,
            ..DaemonOptions::default()
        };
        let cfg = opts.agent_config();
        assert_eq!(cfg.max_iterations, 7);
        assert_eq!(cfg.max_identical_tool_calls, 2);
        assert_eq!(cfg.approval_wait_timeout, Duration::from_secs(45));
        assert_eq!(cfg.max_tokens, Some(1234));
        assert!(cfg.enable_prompt_cache);
        // Untouched knobs keep the loop's own defaults.
        let default = AgentConfig::default();
        assert_eq!(cfg.temperature, default.temperature);
        assert_eq!(cfg.turn_lock_timeout, default.turn_lock_timeout);
    }

    #[test]
    fn daemon_options_defaults_match_documented_values() {
        let opts = DaemonOptions::default();
        assert_eq!(opts.max_iterations, 25);
        assert_eq!(opts.max_identical_tool_calls, 3);
        assert_eq!(opts.approval_timeout_secs, 300);
        assert_eq!(opts.max_tokens, 4096);
        assert_eq!(opts.turn_wall_clock_secs, 900);
        assert_eq!(opts.concurrency_limit, 64);
        assert!(opts.allowed_origins.is_empty());
        assert_eq!(opts.shutdown_grace_secs, DEFAULT_SHUTDOWN_GRACE_SECS);
    }

    #[test]
    fn allowed_origins_accepts_repeated_and_comma_separated_values() {
        let opts = DaemonOptions {
            allowed_origins: vec![
                "https://a.example".to_string(),
                " https://b.example , https://c.example ".to_string(),
                "  ".to_string(),
            ],
            ..DaemonOptions::default()
        };
        assert_eq!(
            opts.allowed_origins(),
            vec![
                "https://a.example".to_string(),
                "https://b.example".to_string(),
                "https://c.example".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn drain_returns_immediately_when_no_turns_are_active() {
        let outcome =
            drain_active_turns(|| 0, Duration::from_secs(5), Duration::from_millis(20)).await;
        assert!(outcome.drained);
        assert_eq!(outcome.remaining, 0);
        assert!(outcome.waited < Duration::from_millis(100));
    }

    #[tokio::test]
    async fn drain_returns_as_soon_as_turns_finish() {
        let polls = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counter = polls.clone();
        let outcome = drain_active_turns(
            move || {
                // Reports two active turns for the first three polls, then zero.
                if counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 3 {
                    2
                } else {
                    0
                }
            },
            Duration::from_secs(10),
            Duration::from_millis(20),
        )
        .await;
        assert!(outcome.drained, "drain must succeed once turns finish");
        assert_eq!(outcome.remaining, 0);
        assert!(
            outcome.waited < Duration::from_secs(2),
            "drain must not wait for the full grace period: {:?}",
            outcome.waited
        );
    }

    #[tokio::test]
    async fn stub_active_turn_does_not_block_shutdown_past_grace() {
        let grace = Duration::from_millis(300);
        let started = std::time::Instant::now();
        let outcome = drain_active_turns(|| 1, grace, Duration::from_millis(25)).await;
        let elapsed = started.elapsed();

        assert!(!outcome.drained);
        assert_eq!(outcome.remaining, 1);
        assert!(
            elapsed >= grace,
            "drain must actually wait out the grace period, only waited {elapsed:?}"
        );
        assert!(
            elapsed < grace + Duration::from_secs(2),
            "drain must not block past the grace period, waited {elapsed:?}"
        );
    }

    #[tokio::test]
    async fn shutdown_is_bounded_even_with_a_live_turn_blocked_on_approval() {
        let root = temp_root("drain");
        let data_dir = root.join("data");
        let plugins_dir = root.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();

        let daemon = start_daemon(DaemonOptions {
            host: "127.0.0.1".to_string(),
            port: 0,
            data_dir,
            plugins_dir,
            ui_dist: None,
            workspace_dir: root.clone(),
            mock_llm: true,
            auto_approve_builtin_plugins: true,
            master_key: Some("kumod-test-master-key".to_string()),
            // A `shell_exec` tool call parks the turn on the Approval Gate for this long,
            // which is what keeps it "active" while shutdown runs.
            approval_timeout_secs: 60,
            shutdown_grace_secs: 1,
            ..DaemonOptions::default()
        })
        .await
        .expect("start_daemon");

        daemon.state.agent_loop.register_provider(
            "mock",
            Arc::new(MockProvider::from_turns(vec![MockTurn {
                // A `shell_exec` tool call parks the turn on the Approval Gate until the
                // gate times out or is decided, so the turn stays active during shutdown.
                chunks: vec![
                    ProviderStreamChunk::ToolCallDelta {
                        index: 0,
                        id: Some("call_shutdown_drain".to_string()),
                        name: Some("shell_exec".to_string()),
                        arguments_delta: "{\"command\":\"echo should-not-run\"}".to_string(),
                    },
                    ProviderStreamChunk::Done {
                        stop_reason: Some("tool_use".to_string()),
                    },
                ],
                error: None,
            }])),
        );

        let primary = daemon
            .state
            .bot_manager
            .get_primary_bot()
            .await
            .unwrap()
            .unwrap();
        let session = daemon
            .state
            .db
            .create_session(CreateSessionRequest {
                bot_id: primary.id,
                title: Some("Shutdown drain".into()),
            })
            .await
            .unwrap();

        let ack = daemon
            .state
            .agent_loop
            .start_turn(&session.id, "Run the shell tool", None)
            .await
            .expect("turn starts");
        assert!(ack.accepted);

        // The cancel token is registered before the turn task is spawned, so the turn
        // shows up as active immediately.
        let mut active = daemon.state.agent_loop.active_session_count();
        for _ in 0..100 {
            if active > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            active = daemon.state.agent_loop.active_session_count();
        }
        assert!(active > 0, "expected an active turn before shutdown");

        let started = std::time::Instant::now();
        let shutdown = tokio::time::timeout(Duration::from_secs(20), daemon.shutdown())
            .await
            .expect("shutdown must not hang on a blocked turn");
        let elapsed = started.elapsed();
        shutdown.expect("shutdown returns cleanly after the grace period");

        assert!(
            elapsed >= Duration::from_secs(1),
            "shutdown should have waited out the 1s grace period, took {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_secs(10),
            "shutdown must stay bounded, took {elapsed:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
