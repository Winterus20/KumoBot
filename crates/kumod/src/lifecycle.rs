use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result};
use kumo_luau::LuauChannelMessage;
use kumo_proto::CreateSessionRequest;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant as TokioInstant;
use tracing::{info, warn};

use kumo_agent::AgentLoop;
use kumo_store::QuotaObservation;
use kumo_server::{serve_with_shutdown, AppState};

use crate::bootstrap::bootstrap_state;
use crate::options::DaemonOptions;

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
    quota_ticker: Option<JoinHandle<()>>,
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
        if let Some(handle) = self.quota_ticker.take() {
            handle.abort();
        }
        self.state.mcp_manager.shutdown_all().await;
        self.state.external_agents.shutdown().await;
        Ok(())
    }
}

/// Prunes background-job rows and terminal journal steps older than the retention window.
pub(crate) async fn prune_history_retention(agent_loop: &AgentLoop) {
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
    let quota_ticker = spawn_quota_ticker(state.clone());

    Ok(RunningDaemon {
        state,
        addr,
        shutdown_tx: Some(shutdown_tx),
        server_task: Some(server_task),
        channel_task: Some(channel_task),
        quota_ticker: Some(quota_ticker),
        shutdown_grace: Duration::from_secs(opts.shutdown_grace_secs),
    })
}

/// Periodically probes every rail quota and persists the windows, so the
/// telemetry dashboard stays fresh between turns and refresh clicks.
/// Runs every 5 minutes; the first (immediate) interval tick is skipped so
/// boot never probes before the server is listening. Best-effort like every
/// probe: failures are logged and the loop continues.
fn spawn_quota_ticker(state: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        interval.tick().await;
        loop {
            interval.tick().await;
            let Some(prober) = state.quota_prober.as_ref() else {
                continue;
            };
            for result in prober.refresh_all().await {
                if let Err(err) = state
                    .db
                    .record_quota_observation(QuotaObservation {
                        session_id: String::new(),
                        provider: result.rail_id.clone(),
                        source: "probe".to_string(),
                        window_label: result.window_label.clone(),
                        wallet_usd: result.wallet_usd,
                        remaining_percentage: result.remaining_pct,
                        used: result.used,
                        size: result.size,
                        reset_at: result.reset_at.clone(),
                        is_unlimited: result.unlimited,
                        raw_json: result.raw_json.clone(),
                        observed_at: String::new(),
                    })
                    .await
                {
                    warn!(
                        rail = %result.rail_id,
                        window = %result.window_label,
                        error = %err,
                        "quota ticker: failed to record probed observation"
                    );
                }
            }
        }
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
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    use kumo_provider::{MockProvider, MockTurn, ProviderStreamChunk};
    use kumo_proto::{BotProfile, BotRole, CreateBotRequest, ProviderKind};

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

    async fn ensure_primary_bot(daemon: &RunningDaemon) -> BotProfile {
        if let Some(primary) = daemon.state.bot_manager.get_primary_bot().await.unwrap() {
            return primary;
        }
        daemon
            .state
            .bot_manager
            .create_bot(CreateBotRequest {
                name: "Kumo Prime".to_string(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::OpenAiCompat,
                model: "test-v1".to_string(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are Kumo Prime, the primary assistant.".to_string(),
                is_primary: Some(true),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap()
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

        let primary = ensure_primary_bot(&daemon).await;
        daemon.state.agent_loop.register_provider(
            &primary.id,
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
