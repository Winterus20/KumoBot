use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use kumo_luau::LuauChannelMessage;
use kumo_proto::{CreateSessionRequest, EventEnvelope};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::{info, warn};

use kumo_core::agent::{AgentConfig, AgentLoop};
use kumo_core::bots::BotManager;
use kumo_core::external::ExternalAgentManager;
use kumo_core::hooks::PluginManager;
use kumo_core::mcp::McpManager;
use kumo_core::memory::{MemoryConfig, MemoryEngine};
use kumo_core::provider::MockProvider;
use kumo_core::security::{ApprovalGate, Vault};
use kumo_core::server::{AppState, serve_with_shutdown};
use kumo_core::store::Db;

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
        }
    }
}

/// Handle to a running `kumod` HTTP/WebSocket server and background channel consumer.
pub struct RunningDaemon {
    pub state: AppState,
    pub addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    server_task: Option<JoinHandle<std::io::Result<()>>>,
    channel_task: Option<JoinHandle<()>>,
}

impl RunningDaemon {
    pub async fn shutdown(mut self) -> Result<()> {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.server_task.take() {
            match handle.await {
                Ok(res) => res.context("HTTP server exited with error")?,
                Err(err) => warn!(error = %err, "HTTP server task join error"),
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
    );

    let bot_manager = BotManager::new(db.clone(), event_tx.clone());
    let _primary_bot = bot_manager
        .ensure_default_primary()
        .await
        .context("failed to bootstrap default Primary Bot")?;

    let mcp_manager = McpManager::new();
    let external_agents = ExternalAgentManager::new(
        vault.clone(),
        approval_gate.clone(),
        &opts.workspace_dir,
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
        AgentConfig::default(),
    );
    agent_loop.set_external_tools(Arc::new(mcp_manager.clone()));
    agent_loop.set_external_agents(external_agents.clone());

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

    let state = AppState {
        db,
        vault,
        approval_gate,
        plugin_manager,
        memory,
        bot_manager,
        agent_loop,
        mcp_manager,
        external_agents,
        event_tx,
        started_at: Instant::now(),
        ui_dist_dir,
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

    use super::*;

    #[tokio::test]
    async fn daemon_bootstraps_primary_bot_and_shuts_down_cleanly() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kumod_test_{}_{}", std::process::id(), nanos));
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
}
