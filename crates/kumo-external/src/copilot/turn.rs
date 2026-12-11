use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use copilot_sdk::types::{CreateSessionOptions, MessageOptions, SystemMessageConfig};
use copilot_sdk::Client;
use kumo_proto::BotProfile;
use tokio::sync::{mpsc, Notify};
use tracing::{debug, warn};

use crate::{ExternalAgentEvent, ExternalError, ExternalResult, OutputStream};

use super::manager::{
    is_model_unavailable, requested_model, ActiveCopilotGuard, CopilotSdkManager,
};
use super::permission::KumoCopilotPermissionHandler;
use super::usage::{parse_copilot_assistant_usage, session_usage_metrics};
use super::COPILOT_APPROVAL_TIMEOUT;
use super::COPILOT_TURN_TIMEOUT;

impl CopilotSdkManager {
    pub async fn run_turn(
        &self,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let client = self.ensure_client().await?;
        let requested_model = requested_model(bot);
        // Shared across attempts: a retry is only safe while the first attempt has
        // not pushed anything to the caller yet, otherwise output would duplicate.
        let produced = Arc::new(AtomicBool::new(false));

        let first = self
            .run_sdk_turn(
                &client,
                bot,
                kumo_bot_id,
                prompt,
                working_dir,
                tx.clone(),
                requested_model.clone(),
                Arc::clone(&produced),
            )
            .await;

        match first {
            Err(err)
                if requested_model.is_some()
                    && !produced.load(Ordering::SeqCst)
                    && is_model_unavailable(&err) =>
            {
                warn!(
                    model = %requested_model.as_deref().unwrap_or_default(),
                    error = %err,
                    "Copilot runtime rejected the configured model; retrying on the runtime default"
                );
                self.run_sdk_turn(
                    &client,
                    bot,
                    kumo_bot_id,
                    prompt,
                    working_dir,
                    tx,
                    None,
                    produced,
                )
                .await
            }
            other => other,
        }
    }
    #[allow(clippy::too_many_arguments)]
    async fn run_sdk_turn(
        &self,
        client: &Arc<Client>,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        tx: mpsc::Sender<ExternalAgentEvent>,
        model: Option<String>,
        produced: Arc<AtomicBool>,
    ) -> ExternalResult<()> {
        let cancel_notify = Arc::new(Notify::new());

        let perm_handler = Arc::new(KumoCopilotPermissionHandler {
            approval_gate: self.approval_gate.clone(),
            bot_id: bot.id.clone(),
            timeout: COPILOT_APPROVAL_TIMEOUT,
            event_tx: Some(tx.clone()),
            cancel_notify: Arc::clone(&cancel_notify),
        });

        let mut cfg = CreateSessionOptions::default()
            .with_permissions(|group| group.with_on_request(perm_handler));
        cfg.events.streaming = Some(true);

        let model_trimmed = model.as_deref().map(str::trim).unwrap_or("");
        if !model_trimmed.is_empty() {
            cfg = cfg.with_model(model_trimmed.to_string());
        }

        if !bot.system_prompt.trim().is_empty() {
            cfg = cfg.with_system_message(
                SystemMessageConfig::new()
                    .with_mode("append")
                    .with_content(bot.system_prompt.clone()),
            );
        }

        if let Some(dir) = working_dir {
            cfg = cfg.with_working_directory(dir.to_path_buf());
        }

        if let Some(effort) = bot
            .provider_config
            .as_ref()
            .and_then(|c| c.acp_effort.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        {
            let effort_str = effort.to_string();
            cfg = cfg.with_inference(move |inf| inf.with_reasoning_effort(effort_str));
        }

        let session = Arc::new(client.create_session(cfg).await.map_err(|e| {
            ExternalError::ProcessFailed {
                code: None,
                message: format!("Copilot create_session failed: {e}"),
            }
        })?);

        if let Ok(mut guard) = self.active_turns.lock() {
            guard.insert(
                kumo_bot_id.to_string(),
                (Arc::clone(&session), Arc::clone(&cancel_notify)),
            );
        }
        let _active_guard = ActiveCopilotGuard {
            bot_id: kumo_bot_id.to_string(),
            active_turns: Arc::clone(&self.active_turns),
        };

        let emitted_delta = Arc::new(AtomicBool::new(false));
        let emitted_delta_task = Arc::clone(&emitted_delta);
        let produced_task = Arc::clone(&produced);
        let mut events = session.subscribe();
        let ev_tx = tx.clone();
        let forward_task = tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                match event.event_type.as_str() {
                    "assistant.message_delta" => {
                        if let Some(delta) = event.data.get("deltaContent").and_then(|v| v.as_str())
                        {
                            if !delta.is_empty() {
                                emitted_delta_task.store(true, Ordering::SeqCst);
                                produced_task.store(true, Ordering::SeqCst);
                                if ev_tx
                                    .send(ExternalAgentEvent::OutputChunk {
                                        stream: OutputStream::Stdout,
                                        text: delta.to_string(),
                                    })
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        }
                    }
                    "assistant.reasoning_delta" => {
                        if let Some(delta) = event.data.get("deltaContent").and_then(|v| v.as_str())
                        {
                            let s = delta.trim();
                            if !s.is_empty() {
                                produced_task.store(true, Ordering::SeqCst);
                                let _ = ev_tx
                                    .send(ExternalAgentEvent::ToolActivity {
                                        name: "thought".to_string(),
                                        summary: s.chars().take(200).collect(),
                                    })
                                    .await;
                            }
                        }
                    }
                    "tool.execution_start" => {
                        let name = event
                            .data
                            .get("toolName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        produced_task.store(true, Ordering::SeqCst);
                        let _ = ev_tx
                            .send(ExternalAgentEvent::ToolActivity {
                                name: name.clone(),
                                summary: format!("Running {name}"),
                            })
                            .await;
                    }
                    "tool.execution_complete" => {
                        let name = event
                            .data
                            .get("toolName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        let ok = event
                            .data
                            .get("success")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true);
                        let _ = ev_tx
                            .send(ExternalAgentEvent::ToolActivity {
                                name: name.clone(),
                                summary: if ok {
                                    format!("Completed {name}")
                                } else {
                                    format!("Failed {name}")
                                },
                            })
                            .await;
                    }
                    "session.error" => {
                        let msg = event
                            .data
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Copilot session error")
                            .to_string();
                        // Not an output mark: `Failed` only carries an error, and the same
                        // failure also surfaces from `send_and_wait`, so a retry stays safe.
                        let _ = ev_tx.send(ExternalAgentEvent::Failed { error: msg }).await;
                    }
                    "assistant.message" => {
                        // The runtime attributes each response to the concrete model
                        // it routed to, which is the only way to see through `auto`.
                        if let Some(model) = event.data.get("model").and_then(|v| v.as_str()) {
                            if !model.is_empty() {
                                let _ = ev_tx
                                    .send(ExternalAgentEvent::ModelResolved {
                                        model: model.to_string(),
                                    })
                                    .await;
                            }
                        }
                    }
                    "assistant.usage" => {
                        // Per-call token counts plus a subscription quota snapshot. These
                        // are the runtime's own numbers: we forward them untouched and never
                        // price them ourselves, because Copilot bills in requests/credits.
                        if let Some(report) = parse_copilot_assistant_usage(&event.data) {
                            let _ = ev_tx
                                .send(ExternalAgentEvent::Usage {
                                    normalized: Some(report.normalized),
                                    used_context: report.used_context,
                                    context_size: report.context_size,
                                    cost: None,
                                    currency: None,
                                    remaining_pct: report.remaining_pct,
                                    reset_at: report.reset_at,
                                    unlimited: report.unlimited,
                                    source: "copilot".to_string(),
                                })
                                .await;
                        }
                    }
                    _ => {}
                }
            }
        });

        let send_res = session
            .send_and_wait(MessageOptions::new(prompt).with_wait_timeout(COPILOT_TURN_TIMEOUT))
            .await;

        // Best-effort session credit tally while the session is still active
        // (before disconnect and before the active-session guard is dropped).
        // The Usage variant has no used/size/raw_json fields, so the credit
        // amount rides the existing cost plus currency channel (currency
        // credits, the same non-USD channel ACP uses); the raw metrics
        // payload stays inside the helper result. Failures are logged inside
        // the helper and never fail the turn.
        if let Some((credits, _raw_json)) = session_usage_metrics(&session).await {
            debug!(credits, "Copilot session usage metrics");
            let _ = tx
                .send(ExternalAgentEvent::Usage {
                    normalized: None,
                    used_context: None,
                    context_size: None,
                    cost: Some(credits as f64),
                    currency: Some("credits".to_string()),
                    remaining_pct: None,
                    reset_at: None,
                    unlimited: None,
                    source: "copilot".to_string(),
                })
                .await;
        }

        // Give the subscriber a brief beat to drain trailing deltas before aborting.
        tokio::time::sleep(Duration::from_millis(50)).await;
        forward_task.abort();
        if let Err(err) = session.disconnect().await {
            debug!(error = %err, "Copilot session disconnect warning");
        }

        match send_res {
            Ok(Some(final_ev)) => {
                if !emitted_delta.load(Ordering::SeqCst) {
                    if let Some(content) = final_ev.data.get("content").and_then(|v| v.as_str()) {
                        if !content.is_empty() {
                            produced.store(true, Ordering::SeqCst);
                            let _ = tx
                                .send(ExternalAgentEvent::OutputChunk {
                                    stream: OutputStream::Stdout,
                                    text: content.to_string(),
                                })
                                .await;
                        }
                    }
                }
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(err) => Err(ExternalError::ProcessFailed {
                code: None,
                message: format!("Copilot turn failed: {err}"),
            }),
        }
    }

    pub fn cancel_turn(&self, bot_id: &str) -> bool {
        let entry = self
            .active_turns
            .lock()
            .ok()
            .and_then(|g| g.get(bot_id).cloned());
        if let Some((session, cancel_notify)) = entry {
            cancel_notify.notify_waiters();
            tokio::spawn(async move {
                if let Err(err) = session.abort().await {
                    warn!(error = %err, "Copilot session.abort failed");
                }
            });
            true
        } else {
            false
        }
    }
}
