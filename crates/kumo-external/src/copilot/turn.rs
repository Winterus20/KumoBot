use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use serde_json::Value;

use copilot_sdk::types::{
    CreateSessionOptions, McpServerConfig as CopilotMcpServerConfig, McpStdioServerConfig,
    MessageOptions, SystemMessageConfig,
};
use copilot_sdk::{Client, IndexMap};
use kumo_proto::{BotProfile, ComputerConfig, McpServerConfig, McpServerSummary};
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

/// How long the event forwarder may take to drain the retained broadcast
/// events after the session is disconnected (see `run_sdk_turn`). The
/// drain only replays already-buffered events, so this is a bound against
/// a stalled downstream channel, not part of the normal path.
const FORWARD_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

/// A `session.warning` payload reduced to the fields we surface. The
/// runtime sends `warningType` plus a human-readable `message`; a
/// `policy_blocked` warning means the prompt was refused (for example by
/// a `userPromptSubmitted` hook) and no model turn ran at all, which the
/// SDK's `send_and_wait` reports as an idle completion with no assistant
/// message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CopilotSessionWarning {
    pub(super) warning_type: String,
    pub(super) message: String,
}

pub(super) fn parse_session_warning(data: &Value) -> Option<CopilotSessionWarning> {
    let warning_type = data
        .get("warningType")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let message = data
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if warning_type.is_empty() && message.is_empty() {
        return None;
    }
    Some(CopilotSessionWarning {
        warning_type: warning_type.to_string(),
        message: if message.is_empty() {
            "Copilot session warning".to_string()
        } else {
            message.to_string()
        },
    })
}

pub(super) fn is_policy_blocked_warning(warning: &CopilotSessionWarning) -> bool {
    warning.warning_type.eq_ignore_ascii_case("policy_blocked")
}

pub(super) fn session_warning_text(warning: &CopilotSessionWarning) -> String {
    if warning.warning_type.is_empty() {
        warning.message.clone()
    } else {
        format!(
            "Copilot session warning [{}]: {}",
            warning.warning_type, warning.message
        )
    }
}

/// Decides whether a completed `send_and_wait` counts as a successful
/// turn. A turn that reached the caller with no text is an empty
/// completion and must fail loudly instead of being recorded as a
/// success; a `policy_blocked` warning fails the turn outright because
/// the prompt never ran. Other warnings have already been forwarded as
/// `Warning` events, so they only shape the empty-turn error message.
pub(super) fn completion_error(
    has_text: bool,
    warning: Option<&CopilotSessionWarning>,
    empty_detail: &str,
) -> Option<String> {
    if let Some(warning) = warning {
        if is_policy_blocked_warning(warning) {
            return Some(format!(
                "Copilot turn was blocked by policy: {}",
                warning.message
            ));
        }
        if !has_text {
            return Some(format!(
                "Copilot turn completed with no response ({empty_detail}); {}",
                session_warning_text(warning)
            ));
        }
        return None;
    }
    if has_text {
        None
    } else {
        Some(format!(
            "Copilot turn completed with no response: {empty_detail}"
        ))
    }
}

/// The part of the final assistant content that was not already streamed
/// as deltas. `None` means the final content does not extend what was
/// streamed (for example a delta was skipped after a subscription lag),
/// so resending it would duplicate text the caller already has.
pub(super) fn unsent_final_suffix<'a>(final_content: &'a str, streamed: &str) -> Option<&'a str> {
    final_content.strip_prefix(streamed)
}

/// The Copilot session MCP servers a bot's computer config may receive:
/// the shared scope rule
/// (`crate::mcp_scope::scope_mcp_configs_for_external`, Major-3 + B1)
/// — enabled general-purpose servers in every mode, plus enabled
/// `browser-`/`computer-` surface servers only while `mode` is not Off,
/// their id is named in `computer.mcp_servers`, and their tools are actually
/// observable — converted to the SDK's stdio shape.
///
/// The tool-level rule (B1) is part of the same call: a server that
/// advertises a code-executing tool is dropped, and a computer-surface server
/// whose `tools/list` Kumo could not observe is dropped as well (fail-closed
/// — the SDK spawns the server itself, so nothing of Kumo's would ever refuse
/// the tool). `discovered` is the MCP manager's `list_servers()` view;
/// general-purpose servers keep the previous not-yet-discovered behaviour.
///
/// The `computer-` driver rides the relay: the manager pre-rewrites its
/// candidate config to the `kumod computer-proxy` shape before this call,
/// and the relay-free scope keeps that shape (verified, unrewritten) —
/// the proxy filters the driver's `tools/list` and re-gates calls, so the
/// forbidden-tool drop does not apply to it. A *direct* driver config
/// reaching this function without the proxy shape is dropped.
///
/// Keying (F19): the SDK consumes `Map<String, McpServerConfig>` and its
/// stdio config carries no display-name field, so the map key is the only
/// identity the runtime sees. The key is therefore always the server
/// **id** — never the display name, which two distinct servers may share
/// and which previously made one of them silently overwrite the other.
/// Candidates with a blank id or a blank command cannot be launched and
/// are dropped (a blank id is not addressable either).
///
/// A repeated id cannot become two entries: the **first** occurrence wins
/// (production candidates arrive id-sorted, see `mcp_scope`), later
/// duplicates are ignored with a `WARN` instead of overwriting the entry.
///
/// The runtime's own ambient (user/workspace) MCP discovery is untouched:
/// this only governs the Kumo-configured servers handed to the session.
pub(super) fn scoped_copilot_mcp_servers(
    computer: &ComputerConfig,
    candidates: &[McpServerConfig],
    discovered: &[McpServerSummary],
) -> IndexMap<String, CopilotMcpServerConfig> {
    let scoped =
        crate::mcp_scope::scope_mcp_configs_with_forbidden_tools(computer, candidates, discovered);
    let mut servers = IndexMap::new();
    for config in scoped {
        let key = config.id.trim();
        if key.is_empty() || config.command.trim().is_empty() {
            continue;
        }
        if servers.contains_key(key) {
            warn!(
                server_id = key,
                "Duplicate Copilot MCP server id; keeping the first configuration and ignoring the later one"
            );
            continue;
        }
        let key = key.to_string();
        servers.insert(
            key,
            CopilotMcpServerConfig::Stdio(McpStdioServerConfig {
                command: config.command,
                args: config.args,
                env: config.env.into_iter().collect(),
                ..Default::default()
            }),
        );
    }
    servers
}

impl CopilotSdkManager {
    pub async fn run_turn(
        &self,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        // Fail-closed default: no Kumo-configured MCP servers are handed
        // to the session. Callers that hold the daemon's MCP configs use
        // `run_turn_with_mcp_configs`, where per-bot scoping applies.
        self.run_turn_inner(bot, kumo_bot_id, prompt, working_dir, IndexMap::new(), tx)
            .await
    }

    /// Like `run_turn`, but the session also receives the Kumo MCP servers
    /// this bot's computer config allows (see `scoped_copilot_mcp_servers`):
    /// enabled general-purpose servers in every mode, plus only the enabled
    /// `browser-`/`computer-` surface servers named in
    /// `computer.mcp_servers` while the mode is on and whose tools the
    /// manager could actually observe. `mcp_candidates` is the daemon's
    /// configured server set and `mcp_discovered` its `list_servers()` view;
    /// enabled/mode/allowlist/tool filtering happens here, so the full set
    /// may be passed.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_turn_with_mcp_configs(
        &self,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        mcp_candidates: &[McpServerConfig],
        mcp_discovered: &[McpServerSummary],
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let mcp_servers = scoped_copilot_mcp_servers(&bot.computer, mcp_candidates, mcp_discovered);
        self.run_turn_inner(bot, kumo_bot_id, prompt, working_dir, mcp_servers, tx)
            .await
    }

    async fn run_turn_inner(
        &self,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        mcp_servers: IndexMap<String, CopilotMcpServerConfig>,
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let client = self.ensure_client().await?;
        let requested_model = requested_model(bot);
        // Shared across attempts: a retry is only safe while the first attempt has
        // not pushed anything to the caller yet, otherwise output would duplicate.
        let produced = Arc::new(AtomicBool::new(false));

        // KumoBot-tools-first priority rides the user prompt tail (never the
        // appended system message) so both Copilot entry points share the
        // ACP path's single text source; idempotent against a prompt the
        // caller already prioritised.
        let prompt_owned = crate::manager::with_kumo_tool_priority(prompt);
        let prompt = prompt_owned.as_str();

        let first = self
            .run_sdk_turn(
                &client,
                bot,
                kumo_bot_id,
                prompt,
                working_dir,
                tx.clone(),
                requested_model.clone(),
                &mcp_servers,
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
                    &mcp_servers,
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
        mcp_servers: &IndexMap<String, CopilotMcpServerConfig>,
        produced: Arc<AtomicBool>,
    ) -> ExternalResult<()> {
        let cancel_notify = Arc::new(Notify::new());

        let perm_handler = Arc::new(KumoCopilotPermissionHandler {
            approval_gate: self.approval_gate.clone(),
            bot_id: bot.id.clone(),
            permission_level: bot.computer.permission_level,
            flight: bot.computer.flight,
            db: self.db.clone(),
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

        // Only explicitly scoped Kumo MCP servers (see
        // `scoped_copilot_mcp_servers`) are handed to the session; an
        // empty set leaves the SDK field unset, so no Kumo-configured
        // server reaches this bot's session.
        if !mcp_servers.is_empty() {
            let servers = mcp_servers.clone();
            cfg = cfg.with_mcp(|mcp| mcp.with_servers(servers));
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
        // Delta text actually handed to the caller, in order. The final
        // fallback compares against this so a trailing delta lost to a
        // forwarder abort is resent exactly once (see the drain below).
        let streamed_text = Arc::new(StdMutex::new(String::new()));
        let streamed_text_task = Arc::clone(&streamed_text);
        // Latest `session.warning` (a `policy_blocked` one wins): the
        // forwarder surfaces it immediately, and the completion check
        // after `send_and_wait` puts it into the turn error.
        let session_warning = Arc::new(StdMutex::new(None::<CopilotSessionWarning>));
        let session_warning_task = Arc::clone(&session_warning);
        let mut events = session.subscribe();
        let ev_tx = tx.clone();
        let forward_task = tokio::spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(event) => event,
                    Err(err)
                        if matches!(
                            err.kind(),
                            copilot_sdk::subscription::RecvErrorKind::Lagged(_)
                        ) =>
                    {
                        // The subscription lagged and skipped events;
                        // keep forwarding from the next available one
                        // instead of silently ending the stream here.
                        warn!(error = %err, "Copilot session event subscription lagged; some events may have been skipped");
                        continue;
                    }
                    // Closed: the producer is gone and every retained
                    // event has been drained.
                    Err(_) => break,
                };
                match event.event_type.as_str() {
                    "assistant.message_delta" => {
                        if let Some(delta) = event.data.get("deltaContent").and_then(|v| v.as_str())
                        {
                            if !delta.is_empty() {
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
                                // Record the delta only after it was
                                // handed over, so the buffer always
                                // reflects what the caller received.
                                emitted_delta_task.store(true, Ordering::SeqCst);
                                if let Ok(mut buffered) = streamed_text_task.lock() {
                                    buffered.push_str(delta);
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
                    "session.warning" => {
                        match parse_session_warning(&event.data) {
                            Some(warning) => {
                                let blocked = is_policy_blocked_warning(&warning);
                                {
                                    let mut slot = session_warning_task
                                        .lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                                    if slot.is_none() || blocked {
                                        *slot = Some(warning.clone());
                                    }
                                }
                                let text = session_warning_text(&warning);
                                warn!(
                                    warning_type = %warning.warning_type,
                                    message = %warning.message,
                                    "Copilot session warning"
                                );
                                // A policy-blocked prompt ran no model
                                // turn, so it surfaces as a failure; any
                                // other warning is non-fatal context. Like
                                // `session.error` above, neither marks the
                                // turn as produced: a model-availability
                                // retry stays safe.
                                if blocked {
                                    let _ = ev_tx
                                        .send(ExternalAgentEvent::Failed { error: text })
                                        .await;
                                } else {
                                    let _ = ev_tx
                                        .send(ExternalAgentEvent::Warning { message: text })
                                        .await;
                                }
                            }
                            None => {
                                debug!(
                                    event_type = %event.event_type,
                                    "Copilot session.warning without a readable warning type or message; ignoring"
                                );
                            }
                        }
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
                    other => {
                        debug!(event_type = %other, "ignoring unhandled Copilot session event");
                    }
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

        // Disconnect before stopping the forwarder: stopping the SDK
        // event loop drops the broadcast producer, so the subscription
        // first drains every retained event and only then reports
        // Closed. Awaiting the forwarder (bounded) therefore keeps the
        // trailing deltas that a fixed sleep followed by abort dropped.
        if let Err(err) = session.disconnect().await {
            debug!(error = %err, "Copilot session disconnect warning");
        }
        let abort_handle = forward_task.abort_handle();
        match tokio::time::timeout(FORWARD_DRAIN_TIMEOUT, forward_task).await {
            Ok(Ok(())) => {}
            Ok(Err(join_err)) => {
                warn!(error = %join_err, "Copilot session event forwarder ended with an error");
            }
            Err(_) => {
                warn!("Copilot session event forwarder did not drain in time; aborting it");
                abort_handle.abort();
            }
        }

        match send_res {
            Ok(Some(final_ev)) => {
                let final_content = final_ev.data.get("content").and_then(|v| v.as_str());
                if let Some(content) = final_content {
                    let streamed = streamed_text
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .clone();
                    match unsent_final_suffix(content, &streamed) {
                        Some(suffix) if !suffix.is_empty() => {
                            if tx
                                .send(ExternalAgentEvent::OutputChunk {
                                    stream: OutputStream::Stdout,
                                    text: suffix.to_string(),
                                })
                                .await
                                .is_ok()
                            {
                                produced.store(true, Ordering::SeqCst);
                                emitted_delta.store(true, Ordering::SeqCst);
                            }
                        }
                        Some(_) => {}
                        None => {
                            debug!("Copilot final assistant content does not extend the streamed deltas; not resending it");
                        }
                    }
                }
                // An empty final message is not a successful turn: the
                // caller still received nothing, so fail through the
                // normal turn-error path instead of returning Ok.
                let has_text = emitted_delta.load(Ordering::SeqCst)
                    || final_content.map(|c| !c.trim().is_empty()).unwrap_or(false);
                let warning = session_warning
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone();
                match completion_error(
                    has_text,
                    warning.as_ref(),
                    "the assistant message was empty",
                ) {
                    Some(message) => Err(ExternalError::ProcessFailed {
                        code: None,
                        message,
                    }),
                    None => Ok(()),
                }
            }
            Ok(None) => {
                // Idle with no assistant message: an empty completion
                // (for example a policy-blocked prompt). If deltas were
                // already streamed the caller got its answer; otherwise
                // this must fail instead of masquerading as success.
                let warning = session_warning
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone();
                match completion_error(
                    emitted_delta.load(Ordering::SeqCst),
                    warning.as_ref(),
                    "the session went idle with no assistant message",
                ) {
                    Some(message) => Err(ExternalError::ProcessFailed {
                        code: None,
                        message,
                    }),
                    None => Ok(()),
                }
            }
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
