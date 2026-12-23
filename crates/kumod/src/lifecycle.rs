use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use kumo_agent::AgentLoop;
use kumo_server::{serve_with_shutdown, AppState};

use crate::bootstrap::{bootstrap_daemon_state, IpcServerHandle};
use crate::options::DaemonOptions;

mod background;
mod drain;
#[cfg(test)]
mod tests;

use background::{spawn_channel_consumer, spawn_quota_ticker, spawn_retention_sweeper};
use drain::drain_active_turns;

/// Handle to a running `kumod` HTTP/WebSocket server and background channel consumer.
pub struct RunningDaemon {
    pub state: AppState,
    pub addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    server_task: Option<JoinHandle<std::io::Result<()>>>,
    channel_task: Option<JoinHandle<()>>,
    quota_ticker: Option<JoinHandle<()>>,
    retention_shutdown_tx: Option<tokio::sync::watch::Sender<bool>>,
    retention_sweeper: Option<JoinHandle<()>>,
    ipc_server: Option<IpcServerHandle>,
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
            || self.state.agent_loop.active_turn_count(),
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
        if let Some(handle) = self.quota_ticker.take() {
            handle.abort();
        }
        if let Some(tx) = self.retention_shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(mut handle) = self.retention_sweeper.take() {
            tokio::select! {
                _ = &mut handle => {}
                _ = tokio::time::sleep(Duration::from_secs(2)) => {
                    warn!("shutdown: aborting retention sweeper task after 2s");
                    handle.abort();
                }
            }
        }
        self.state.mcp_manager.shutdown_all().await;
        self.state.external_agents.shutdown().await;
        if let Some(ipc) = self.ipc_server.take() {
            ipc.shutdown().await;
        }
        Ok(())
    }
}

/// Prunes background-job rows and terminal journal steps older than the retention window.
pub(crate) async fn prune_history_retention(agent_loop: &AgentLoop) {
    // Retain a bounded history. Both tables are append-only by design, so without a sweep
    // a daemon that runs for months accumulates rows nobody will ever read. Terminal jobs
    // and finished turns older than the retention window go; running work never does.
    const RETENTION_DAYS: i64 = 7;
    match agent_loop
        .prune_history(Duration::from_secs(RETENTION_DAYS as u64 * 24 * 3600))
        .await
    {
        Ok((0, 0)) => {}
        Ok((jobs, steps)) => info!(
            jobs,
            steps, "pruned old background job rows and journal steps"
        ),
        Err(err) => warn!(error = %err, "failed to prune history"),
    }
}

/// Start `kumod` on `{host}:{port}` and return a [`RunningDaemon`] handle.
pub async fn start_daemon(opts: DaemonOptions) -> Result<RunningDaemon> {
    let (state, channel_rx, ipc_server) = bootstrap_daemon_state(&opts).await?;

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
    let quota_ticker = spawn_quota_ticker(state.clone());
    let (retention_shutdown_tx, retention_shutdown_rx) = tokio::sync::watch::channel(false);
    let retention_sweeper = spawn_retention_sweeper(state.clone(), retention_shutdown_rx);

    Ok(RunningDaemon {
        state,
        addr,
        shutdown_tx: Some(shutdown_tx),
        server_task: Some(server_task),
        channel_task: Some(channel_task),
        quota_ticker: Some(quota_ticker),
        retention_shutdown_tx: Some(retention_shutdown_tx),
        retention_sweeper: Some(retention_sweeper),
        ipc_server,
        shutdown_grace: Duration::from_secs(opts.shutdown_grace_secs),
    })
}
