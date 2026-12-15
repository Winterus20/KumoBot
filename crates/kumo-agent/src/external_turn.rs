//! External-agent (ACP/Copilot) turns and their terminal persistence.

use super::decision_drive::{decision_goal, DriveStep, MAX_DECISION_STEPS_PER_TURN};
use super::reroute::rail_target_for_bot;
use super::support::{estimate_tokens, turn_usage_json};
use super::turn_loop::turn_completed_usage;
use super::usage_meter::{MeterSource, TurnUsage};
use super::{AgentError, AgentLoop, AgentResult, TurnContext};
use chrono::Utc;
use kumo_external::ExternalAgentEvent;
use kumo_proto::{
    is_model_surface_tool_allowed, BotProfile, ComputerMode, EventKind, HookDecision, HookPoint,
    MessageRole, ProviderKind, ToolCallDto,
};
use kumo_provider::ProviderError;
use kumo_store::{NewMessage, QuotaObservation, QuotaView, UsageRecord};
use serde_json::json;
use tokio::sync::mpsc;

impl AgentLoop {
    pub(crate) async fn execute_external_turn(
        &self,
        mut ctx: TurnContext,
        initial_user_text: &str,
    ) -> AgentResult<String> {
        if ctx.cancel.is_cancelled() {
            return self.handle_cancellation(&ctx).await;
        }

        // Decision-layer drive for external runtimes (ACP / Copilot SDK /
        // Codex AppServer): the external agent owns its own loop, so the only
        // place a routine step can be taken is before it starts. The persisted
        // tool results then ride the conversation history the runtime replays
        // below, which is what keeps the agent's own turn from repeating them.
        if let Some(goal) = decision_goal(initial_user_text) {
            // The drive is built once: an absent arm must cost no driver call,
            // and a present one must not pay for a second Vault read.
            let drive = self.decision_drive(&ctx.bot);
            if drive.is_some() {
                self.ensure_computer_bootstrapped(&ctx.bot_id, &mut ctx.bot)
                    .await;
                if let Some(drive) = drive {
                    let mut taken = 0u32;
                    while taken < MAX_DECISION_STEPS_PER_TURN && !ctx.cancel.is_cancelled() {
                        match self.decision_step(&ctx, &drive, &goal).await? {
                            DriveStep::Acted { .. } => {
                                taken = taken.saturating_add(1);
                            }
                            DriveStep::Idle(_) => break,
                        }
                    }
                }
            }
        }

        let mgr = self
            .inner
            .external_agents
            .read()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| {
                AgentError::Provider(ProviderError::External(
                    "ExternalAgentManager is not configured".to_string(),
                ))
            })?;

        // Include concise prior conversation history (excluding the just-persisted tail user msg)
        // so fresh ACP/SDK sessions maintain multi-turn context.
        let active_msgs = self
            .inner
            .db
            .list_active_messages(&ctx.bot_id)
            .await
            .unwrap_or_default();
        let effective_prompt = if active_msgs.len() > 1 {
            let prior = &active_msgs[..active_msgs.len() - 1];
            let start = prior.len().saturating_sub(8);
            let mut lines = vec!["[Conversation History]".to_string()];
            for m in &prior[start..] {
                let role = match m.role {
                    MessageRole::User => "User",
                    MessageRole::Assistant => "Assistant",
                    MessageRole::System => "System",
                    MessageRole::Tool => "Tool",
                };
                let snippet: String = m.content_text.chars().take(600).collect();
                let snippet = format!(
                    "{snippet}{}",
                    kumo_memory::attachment_manifest(&m.attachments)
                );
                if !snippet.trim().is_empty() {
                    lines.push(format!("{role}: {snippet}"));
                }
            }
            lines.push(String::new());
            lines.push(format!("[Current Request]\n{initial_user_text}"));
            lines.join("\n")
        } else {
            initial_user_text.to_string()
        };

        // The current request's own uploads ride at its tail (the native path
        // gets the same manifest from `build_context`; external prompts are
        // built from raw rows here, so append it explicitly).
        let effective_prompt = {
            let manifest = active_msgs
                .iter()
                .rev()
                .find(|m| m.role == MessageRole::User)
                .map(|m| kumo_memory::attachment_manifest(&m.attachments))
                .unwrap_or_default();
            format!("{effective_prompt}{manifest}")
        };

        // External runtimes never call `MemoryEngine::build_context`, so the only place
        // queued `<system-update>` blocks can reach them is the prompt itself. Drain and
        // append at the tail, exactly like the native path does with message tails (the
        // previous turn's usage meter is what the agent sees here, so it stays one turn
        // behind and never accumulates).
        // The computer block is refreshed from the turn-start profile snapshot
        // before draining, so it rides the same tail (ahead of the usage
        // meter); `Off` queues nothing and the prompt stays unchanged.
        self.ensure_computer_bootstrapped(&ctx.bot_id, &mut ctx.bot)
            .await;
        self.push_computer_status_for(&ctx.bot_id, &ctx.bot);
        let queued_updates = self.drain_system_updates(&ctx.bot_id);
        let effective_prompt = if queued_updates.is_empty() {
            effective_prompt
        } else {
            format!("{effective_prompt}\n\n{}", queued_updates.join("\n"))
        };

        struct ExternalTurnGuard {
            bot_id: String,
            active: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, usize>>>,
        }
        impl Drop for ExternalTurnGuard {
            fn drop(&mut self) {
                if let Ok(mut guard) = self.active.lock() {
                    if let Some(count) = guard.get_mut(&self.bot_id) {
                        if *count <= 1 {
                            guard.remove(&self.bot_id);
                        } else {
                            *count -= 1;
                        }
                    }
                }
            }
        }
        if let Ok(mut guard) = self.inner.active_external_turns.lock() {
            *guard.entry(ctx.bot_id.clone()).or_insert(0) += 1;
        }
        let _external_turn_guard = ExternalTurnGuard {
            bot_id: ctx.bot_id.clone(),
            active: std::sync::Arc::clone(&self.inner.active_external_turns),
        };

        let (ext_tx, mut ext_rx) = mpsc::channel::<ExternalAgentEvent>(64);
        let bot_clone = ctx.bot.clone();
        let sid_clone = ctx.bot_id.clone();
        let mgr_for_task = mgr.clone();
        let prompt_for_task = effective_prompt.clone();
        let mut ext_task = tokio::spawn(async move {
            mgr_for_task
                .run_bot_turn(&bot_clone, &sid_clone, &prompt_for_task, ext_tx)
                .await
        });

        let mut assistant_text = String::new();
        let mut last_error: Option<String> = None;
        let mut resolved_model: Option<String> = None;
        let mut tool_seq: usize = 0;
        let mut thought_buf = String::new();
        // Usage the external runtime reported about itself. Subscription runtimes own
        // their billing, so nothing here is ever priced by us.
        let mut turn_usage = TurnUsage::default();
        let mut quota: Option<QuotaView> = None;
        let mut quota_source: Option<String> = None;
        // Extra quota windows from the end-of-turn rail probe and from a
        // Copilot session-credits report; merged into the meter at the end.
        let mut quota_views: Vec<QuotaView> = Vec::new();
        let mut session_credits_used: Option<u64> = None;
        let mut used_context: Option<u64> = None;
        let mut context_size: Option<u64> = None;
        let mut received_usage = false;
        // ToolActivity summaries are truncated at parse time; plan/compaction
        // summaries are built in the event loop below, so apply the same
        // 240-char bound locally before emitting them.
        let truncate_preview = |s: &str| -> String {
            if s.chars().count() <= 240 {
                s.to_string()
            } else {
                let head: String = s.chars().take(240).collect();
                format!("{head}...")
            }
        };

        loop {
            tokio::select! {
                biased;
                _ = ctx.cancel.cancelled() => {
                    mgr.cancel_turn(&ctx.bot_id);
                    if ctx.bot.provider == ProviderKind::CodexAppServer {
                        // BLOCKER-2: give the interrupt a chance to land
                        // (turn/completed interrupted) before aborting.
                        // If it does not, the abort drops the run_turn
                        // future, whose TurnCleanup guard still removes
                        // the active record and terminates the whole
                        // process tree instead of orphaning them.
                        let grace = tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            &mut ext_task,
                        )
                        .await;
                        if grace.is_err() {
                            ext_task.abort();
                            let _ = ext_task.await;
                        }
                    } else {
                        ext_task.abort();
                    }
                    return self.handle_cancellation(&ctx).await;
                }
                maybe_ev = ext_rx.recv() => {
                    match maybe_ev {
                        Some(ExternalAgentEvent::OutputChunk { stream, text }) => {
                            if matches!(stream, kumo_external::OutputStream::Stderr) {
                                // Child/tool stderr is diagnostic output,
                                // never assistant text (MAJOR-7 defence
                                // in depth): keep it out of the persisted
                                // transcript.
                                tracing::debug!(
                                    bot_id = %ctx.bot_id,
                                    %text,
                                    "external stderr chunk kept out of transcript"
                                );
                            } else if !text.is_empty() {
                                self.flush_thought(&ctx, &mut thought_buf, &mut tool_seq).await;
                                assistant_text.push_str(&text);
                                self.emit_ephemeral_event(
                                    Some(ctx.bot_id.clone()),
                                    EventKind::TextDelta {
                                        turn_id: ctx.turn_id.clone(),
                                        delta: text,
                                    },
                                );
                            }
                        }
                        Some(ExternalAgentEvent::ToolActivity { name, summary }) => {
                            if name == "thought" {
                                // Reasoning fragments accumulate silently; the
                                // coalesced pair is flushed when real output or
                                // a real tool call follows (or at turn end).
                                if !thought_buf.is_empty()
                                    && !thought_buf.ends_with(char::is_whitespace)
                                    && !summary.starts_with(char::is_whitespace)
                                {
                                    thought_buf.push(' ');
                                }
                                thought_buf.push_str(&summary);
                            } else {
                                self.flush_thought(&ctx, &mut thought_buf, &mut tool_seq).await;
                                tool_seq += 1;
                                let call_id = format!("ext_tool_{tool_seq}");
                                self.emit_persisted_event(
                                    Some(&ctx.bot_id),
                                    &EventKind::ToolCallStart {
                                        turn_id: ctx.turn_id.clone(),
                                        tool_call: ToolCallDto {
                                            id: call_id.clone(),
                                            name: name.clone(),
                                            arguments: serde_json::json!({ "summary": summary.clone() }),
                                        },
                                    },
                                )
                                .await;
                                self.emit_persisted_event(
                                    Some(&ctx.bot_id),
                                    &EventKind::ToolCallResult {
                                        turn_id: ctx.turn_id.clone(),
                                        tool_call_id: call_id,
                                        tool_name: name.clone(),
                                        output_preview: summary.clone(),
                                        is_error: false,
                                    },
                                )
                                .await;
                                if is_computer_tool_activity(&ctx.bot, &name, &summary) {
                                    if let Some(control) = self.computer_control() {
                                        control.note_driver_ok(&ctx.bot_id);
                                    }
                                    if let Err(err) = self
                                        .notify_computer_activity(&ctx.bot_id, ctx.bot.computer.mode)
                                        .await
                                    {
                                        tracing::warn!(
                                            bot_id = %ctx.bot_id,
                                            error = %err,
                                            "auto-start computer session failed on external activity"
                                        );
                                    }
                                }
                            }
                        }
                        Some(ExternalAgentEvent::ModelResolved { model }) => {
                            resolved_model = Some(model);
                        }
                        Some(ExternalAgentEvent::Usage {
                            normalized,
                            used_context: ctx_used,
                            context_size: ctx_size,
                            cost,
                            currency,
                            remaining_pct,
                            reset_at,
                            unlimited,
                            source,
                        }) => {
                            // Any self-reported cost carries its own currency (ACP may
                            // use `credits`), so it is never rendered as dollars. Only the
                            // token buckets and the quota axis feed the meter.
                            // Copilot reports its session tally as cost in
                            // `credits`; that is a session_credits window, not
                            // dollars. Other currencies (incl. USD) stay ignored.
                            if currency.as_deref() == Some("credits") {
                                if let Some(amount) = cost.filter(|c| *c >= 0.0) {
                                    session_credits_used = Some(amount as u64);
                                }
                            }
                            if let Some(n) = normalized {
                                turn_usage.normalized.accumulate(&n);
                                // Codex output-only usage events (no input
                                // side at all) are meter telemetry, not a
                                // completed call (MINOR-3).
                                let input_side_empty = n.uncached_input == 0
                                    && n.cache_read == 0
                                    && n.cache_write == 0;
                                if !(source == "codex_appserver"
                                    && input_side_empty
                                    && n.output > 0)
                                {
                                    turn_usage.calls = turn_usage.calls.saturating_add(1);
                                }
                                received_usage = true;
                            }
                            if ctx_used.is_some() {
                                used_context = ctx_used;
                                turn_usage.used_context = ctx_used;
                                received_usage = true;
                            }
                            if ctx_size.is_some() {
                                context_size = ctx_size;
                                turn_usage.context_size = ctx_size;
                            }
                            if remaining_pct.is_some() || reset_at.is_some() || unlimited.is_some() {
                                let previous = quota.take().unwrap_or_default();
                                quota = Some(QuotaView {
                                    remaining_pct: remaining_pct.or(previous.remaining_pct),
                                    used: previous.used,
                                    size: previous.size,
                                    reset_at: reset_at.or(previous.reset_at),
                                    unlimited: unlimited.unwrap_or(previous.unlimited),
                                    provider: if previous.provider.trim().is_empty() {
                                        format!("{:?}", ctx.bot.provider)
                                    } else {
                                        previous.provider.clone()
                                    },
                                    window_label: previous.window_label.clone(),
                                    wallet_usd: previous.wallet_usd,
                                });
                                quota_source = Some(source);
                            }
                        }
                        Some(ExternalAgentEvent::Failed { error }) => {
                            last_error = Some(error);
                        }
                        Some(ExternalAgentEvent::Warning { message }) => {
                            tracing::warn!(
                                bot_id = %ctx.bot_id,
                                %message,
                                "external agent warning"
                            );
                            self.push_system_update(
                                &ctx.bot_id,
                                format!("<system-update>Harici ajan uyarısı: {message}</system-update>"),
                            );
                        }
                        Some(ExternalAgentEvent::ModelFallback { requested, effective }) => {
                            // The requested model does not exist for this provider
                            // and the turn continued on the fallback selection
                            // instead of dying. Both surfaces are existing ones:
                            // the tail `<system-update>` (what the model reads
                            // next turn) and the agent-activity channel (what the
                            // user sees, exactly like plan/compaction).
                            let notice = format!(
                                "model '{requested}' bu sağlayıcıda yok; '{effective}' ile devam edildi"
                            );
                            tracing::warn!(
                                bot_id = %ctx.bot_id,
                                model = %requested,
                                fallback = %effective,
                                "external model fallback"
                            );
                            self.push_system_update(
                                &ctx.bot_id,
                                format!("<system-update>{notice}</system-update>"),
                            );
                            self.flush_thought(&ctx, &mut thought_buf, &mut tool_seq).await;
                            tool_seq += 1;
                            let call_id = format!("ext_tool_{tool_seq}");
                            self.emit_persisted_event(
                                Some(&ctx.bot_id),
                                &EventKind::ToolCallStart {
                                    turn_id: ctx.turn_id.clone(),
                                    tool_call: ToolCallDto {
                                        id: call_id.clone(),
                                        name: "model_fallback".to_string(),
                                        arguments: serde_json::json!({ "summary": notice.clone() }),
                                    },
                                },
                            )
                            .await;
                            self.emit_persisted_event(
                                Some(&ctx.bot_id),
                                &EventKind::ToolCallResult {
                                    turn_id: ctx.turn_id.clone(),
                                    tool_call_id: call_id,
                                    tool_name: "model_fallback".to_string(),
                                    output_preview: notice,
                                    is_error: false,
                                },
                            )
                            .await;
                        }
                        // Plan/Compaction surface through the tool-activity channel:
                        // they describe agent work in progress, like a tool call,
                        // and must not pollute the assistant transcript.
                        // Notice/Retry use the warning system-update channel below:
                        // transient user-facing signals the next turn should know,
                        // exactly like Warning events.
                        Some(ExternalAgentEvent::Plan { entries }) => {
                            self.flush_thought(&ctx, &mut thought_buf, &mut tool_seq).await;
                            let summary = if entries.is_empty() {
                                "plan cleared".to_string()
                            } else {
                                let joined = entries
                                    .iter()
                                    .map(|entry| {
                                        let priority = entry
                                            .priority
                                            .as_deref()
                                            .map(|p| format!(" ({p})"))
                                            .unwrap_or_default();
                                        format!("[{}] {}{}", entry.status, entry.content, priority)
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                truncate_preview(&joined)
                            };
                            tool_seq += 1;
                            let call_id = format!("ext_tool_{tool_seq}");
                            self.emit_persisted_event(
                                Some(&ctx.bot_id),
                                &EventKind::ToolCallStart {
                                    turn_id: ctx.turn_id.clone(),
                                    tool_call: ToolCallDto {
                                        id: call_id.clone(),
                                        name: "plan".to_string(),
                                        arguments: serde_json::json!({ "summary": summary.clone() }),
                                    },
                                },
                            )
                            .await;
                            self.emit_persisted_event(
                                Some(&ctx.bot_id),
                                &EventKind::ToolCallResult {
                                    turn_id: ctx.turn_id.clone(),
                                    tool_call_id: call_id,
                                    tool_name: "plan".to_string(),
                                    output_preview: summary,
                                    is_error: false,
                                },
                            )
                            .await;
                        }
                        Some(ExternalAgentEvent::Compaction { summary }) => {
                            self.flush_thought(&ctx, &mut thought_buf, &mut tool_seq).await;
                            let summary = truncate_preview(
                                summary.as_deref().unwrap_or("compaction in progress"),
                            );
                            tool_seq += 1;
                            let call_id = format!("ext_tool_{tool_seq}");
                            self.emit_persisted_event(
                                Some(&ctx.bot_id),
                                &EventKind::ToolCallStart {
                                    turn_id: ctx.turn_id.clone(),
                                    tool_call: ToolCallDto {
                                        id: call_id.clone(),
                                        name: "compaction".to_string(),
                                        arguments: serde_json::json!({ "summary": summary.clone() }),
                                    },
                                },
                            )
                            .await;
                            self.emit_persisted_event(
                                Some(&ctx.bot_id),
                                &EventKind::ToolCallResult {
                                    turn_id: ctx.turn_id.clone(),
                                    tool_call_id: call_id,
                                    tool_name: "compaction".to_string(),
                                    output_preview: summary,
                                    is_error: false,
                                },
                            )
                            .await;
                        }
                        Some(ExternalAgentEvent::Notice { message }) => {
                            tracing::warn!(
                                bot_id = %ctx.bot_id,
                                %message,
                                "external agent notice"
                            );
                            self.push_system_update(
                                &ctx.bot_id,
                                format!("<system-update>Harici ajan bildirimi: {message}</system-update>"),
                            );
                        }
                        Some(ExternalAgentEvent::Retry { message }) => {
                            tracing::warn!(
                                bot_id = %ctx.bot_id,
                                %message,
                                "external agent retry"
                            );
                            self.push_system_update(
                                &ctx.bot_id,
                                format!("<system-update>Harici ajan uyarısı: {message}</system-update>"),
                            );
                        }
                        // Session-state mirrors below have no transcript/UI surface
                        // yet; log at debug level instead of dropping silently.
                        Some(ExternalAgentEvent::AvailableCommands { commands }) => {
                            tracing::debug!(
                                bot_id = %ctx.bot_id,
                                count = commands.len(),
                                "external available_commands_update ignored"
                            );
                        }
                        Some(ExternalAgentEvent::ModeChanged { mode_id }) => {
                            tracing::debug!(
                                bot_id = %ctx.bot_id,
                                %mode_id,
                                "external current_mode_update ignored"
                            );
                        }
                        Some(ExternalAgentEvent::ConfigChanged { config_id, value }) => {
                            tracing::debug!(
                                bot_id = %ctx.bot_id,
                                %config_id,
                                %value,
                                "external config_option_update ignored"
                            );
                        }
                        Some(ExternalAgentEvent::SessionInfo { title }) => {
                            tracing::debug!(
                                bot_id = %ctx.bot_id,
                                title = ?title,
                                "external session_info_update ignored"
                            );
                        }
                        Some(ExternalAgentEvent::UserMessage { text }) => {
                            // Replayed user chunks arrive during session/load; they
                            // are history, not live turn input, and must never render.
                            tracing::debug!(
                                bot_id = %ctx.bot_id,
                                len = text.len(),
                                "external user_message_chunk ignored"
                            );
                        }
                        Some(ExternalAgentEvent::Started { .. })
                        | Some(ExternalAgentEvent::Completed { .. }) => {}
                        Some(ExternalAgentEvent::ApprovalNeeded { summary, .. }) => {
                            tracing::debug!(
                                bot_id = %ctx.bot_id,
                                %summary,
                                "external agent approval requested"
                            );
                        }
                        Some(ExternalAgentEvent::ApprovalDeclined { summary, reason }) => {
                            tracing::warn!(
                                bot_id = %ctx.bot_id,
                                %summary,
                                reason = ?reason,
                                "external approval request declined"
                            );
                            let detail = match reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                                Some(r) => format!("{summary} ({r})"),
                                None => summary,
                            };
                            self.push_system_update(
                                &ctx.bot_id,
                                format!("<system-update>Harici ajan onay istegi reddedildi: {detail}</system-update>"),
                            );
                        }
                        None => break,
                    }
                }
            }
        }

        if ctx.cancel.is_cancelled() {
            return self.handle_cancellation(&ctx).await;
        }

        self.flush_thought(&ctx, &mut thought_buf, &mut tool_seq)
            .await;

        match ext_task.await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                return Err(AgentError::Provider(ProviderError::External(
                    err.to_string(),
                )));
            }
            Err(join_err) => {
                if join_err.is_cancelled() {
                    return self.handle_cancellation(&ctx).await;
                }
                return Err(AgentError::Provider(ProviderError::External(
                    join_err.to_string(),
                )));
            }
        }

        // An externally-reported failure with no text is an error, and so
        // is a turn that completed silently: no chunks, no tool activity,
        // no error. Persisting an empty assistant message there would
        // read as a successful blank answer (a hung prompt whose channel
        // closes without a response ends exactly this way). Tool-only
        // turns (tool_seq > 0) stay legitimate and are not touched.
        if let Some(msg) =
            empty_external_turn_error(assistant_text.is_empty(), tool_seq, last_error.as_deref())
        {
            return Err(AgentError::Provider(ProviderError::External(msg)));
        }

        // The Copilot runtime exposes a subscription quota snapshot over an
        // experimental RPC; a native ACP agent has none. A probe failure is logged
        // inside the adapter and simply yields no observation - it never fails a turn.
        // The RPC snapshot is preferred over the per-event one because it also carries
        // used/size, which the event payload does not surface here.
        if self.inner.config.probe_subscription_quota
            && ctx.bot.provider == ProviderKind::CopilotSdk
        {
            if let Some(view) = mgr.copilot().quota_snapshot().await {
                quota = Some(match quota.take() {
                    Some(prev) => QuotaView {
                        remaining_pct: view.remaining_pct.or(prev.remaining_pct),
                        used: view.used.or(prev.used),
                        size: view.size.or(prev.size),
                        reset_at: view.reset_at.or(prev.reset_at),
                        unlimited: view.unlimited || prev.unlimited,
                        provider: if view.provider.trim().is_empty() {
                            prev.provider.clone()
                        } else {
                            view.provider.clone()
                        },
                        window_label: if view.window_label.trim().is_empty() {
                            prev.window_label.clone()
                        } else {
                            view.window_label.clone()
                        },
                        wallet_usd: view.wallet_usd.or(prev.wallet_usd),
                    },
                    None => view,
                });
                quota_source = Some("copilot".to_string());
            }
        }
        // End-of-turn rail probe: record every quota window the bot's rail
        // reports out-of-band (TokenHarbor plan/free/wallet, OpenCode Go
        // 5h/weekly/monthly, Antigravity groups, Copilot credits) so the
        // store and the meter see all windows, not only the Copilot snapshot
        // above. Best-effort: the probe itself never errors, and a failed
        // store write is logged by the caller path below via `let _` there;
        // here failures are traced and never fail the turn.
        if self.inner.config.probe_subscription_quota {
            if let Some(rail_id) = rail_target_for_bot(&ctx.bot).map(|t| t.rail_id) {
                for result in mgr.probe_rail_quota(rail_id).await {
                    if let Err(err) = self
                        .inner
                        .db
                        .record_quota_observation(QuotaObservation {
                            bot_id: ctx.bot_id.clone(),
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
                        tracing::warn!(rail = %result.rail_id, window = %result.window_label, error = %err, "failed to record probed quota observation");
                    }
                    quota_views.push(QuotaView {
                        remaining_pct: result.remaining_pct,
                        used: result.used,
                        size: result.size,
                        reset_at: result.reset_at,
                        unlimited: result.unlimited,
                        provider: result.rail_id,
                        window_label: result.window_label,
                        wallet_usd: result.wallet_usd,
                    });
                }
            }
        }

        // Copilot session credits (currency == "credits" on a Usage event):
        // one session_credits observation with the tallied amount as `used`;
        // remaining/size stay unknown rather than being fabricated.
        if let Some(used) = session_credits_used {
            let provider = rail_target_for_bot(&ctx.bot)
                .map(|t| t.rail_id.to_string())
                .unwrap_or_else(|| format!("{:?}", ctx.bot.provider));
            let _ = self
                .inner
                .db
                .record_quota_observation(QuotaObservation {
                    bot_id: ctx.bot_id.clone(),
                    provider: provider.clone(),
                    source: quota_source
                        .clone()
                        .unwrap_or_else(|| "agent_reported".to_string()),
                    window_label: "session_credits".to_string(),
                    wallet_usd: None,
                    remaining_percentage: None,
                    used: Some(used),
                    size: None,
                    reset_at: None,
                    is_unlimited: false,
                    raw_json: json!({ "session_credits_used": used }).to_string(),
                    observed_at: Utc::now().to_rfc3339(),
                })
                .await;
            quota_views.push(QuotaView {
                remaining_pct: None,
                used: Some(used),
                size: None,
                reset_at: None,
                unlimited: false,
                provider,
                window_label: "session_credits".to_string(),
                wallet_usd: None,
            });
        }
        if quota.as_ref().is_some_and(|q| {
            q.remaining_pct.is_some() || q.used.is_some() || q.size.is_some() || q.unlimited
        }) {
            let view = quota.clone().unwrap_or_default();
            let _ = self
                .inner
                .db
                .record_quota_observation(QuotaObservation {
                    bot_id: ctx.bot_id.clone(),
                    // Rail id, not the shared Debug kind name, so quota
                    // reads (`provider_keys_for_rail`) match this row;
                    // Debug fallback only for rail-less (Custom) bots.
                    provider: rail_target_for_bot(&ctx.bot)
                        .map(|t| t.rail_id.to_string())
                        .unwrap_or_else(|| format!("{:?}", ctx.bot.provider)),
                    source: quota_source
                        .clone()
                        .unwrap_or_else(|| "agent_reported".to_string()),
                    window_label: view.window_label.clone(),
                    wallet_usd: view.wallet_usd,
                    remaining_percentage: view.remaining_pct,
                    used: view.used,
                    size: view.size,
                    reset_at: view.reset_at.clone(),
                    is_unlimited: view.unlimited,
                    raw_json: json!({
                        "used_context": used_context,
                        "context_size": context_size,
                    })
                    .to_string(),
                    observed_at: Utc::now().to_rfc3339(),
                })
                .await;
        }

        turn_usage.est_cost_usd = None;
        turn_usage.source = MeterSource::AgentReported;
        if received_usage {
            // One row per external turn, even when the runtime reported only context fill
            // (ACP), so `calls=` still counts the model call that actually happened.
            let _ = self
                .inner
                .db
                .record_usage(UsageRecord {
                    bot_id: Some(ctx.bot_id.clone()),
                    provider: format!("{:?}", ctx.bot.provider),
                    model: ctx.bot.model.clone(),
                    prompt_tokens: turn_usage.normalized.uncached_input,
                    completion_tokens: turn_usage.normalized.output,
                    cached_tokens: turn_usage.normalized.cache_read,
                    cache_creation_tokens: turn_usage.normalized.cache_write,
                    // A subscription runtime bills in requests/credits, never USD, so the
                    // dollar column is explicitly unknown rather than zero.
                    estimated_cost_usd: 0.0,
                    cost_known: false,
                    usage_estimated: false,
                    meter_source: MeterSource::AgentReported.as_str().to_string(),
                })
                .await;
        }

        if received_usage || quota.is_some() || !quota_views.is_empty() {
            // Probed windows describe the same entitlement as the merged
            // single-window view; prefer the probed set (plus any
            // session_credits tally) so the meter does not print one
            // entitlement twice under two labels.
            let mut meter_quotas = quota_views.clone();
            let has_probe_window = quota_views
                .iter()
                .any(|v| v.window_label != "session_credits");
            if !has_probe_window {
                if let Some(primary) = &quota {
                    meter_quotas.push(primary.clone());
                }
            }
            self.push_usage_meter(&ctx.bot_id, &turn_usage, &meter_quotas)
                .await;
            return self
                .finish_external_turn(ctx, assistant_text, resolved_model, turn_usage)
                .await;
        }

        // Nothing was reported: record a local estimate so the counter never stalls, and
        // tell the model nothing about spend rather than showing a fabricated number.
        let estimated_input = estimate_tokens(&effective_prompt) as u64;
        let estimated_output = estimate_tokens(&assistant_text) as u64;
        turn_usage
            .normalized
            .accumulate(&kumo_provider::NormalizedUsage {
                uncached_input: estimated_input,
                cache_read: 0,
                cache_write: 0,
                output: estimated_output,
            });
        turn_usage.estimated = true;
        turn_usage.calls = 1;
        let _ = self
            .inner
            .db
            .record_usage(UsageRecord {
                bot_id: Some(ctx.bot_id.clone()),
                provider: format!("{:?}", ctx.bot.provider),
                model: ctx.bot.model.clone(),
                prompt_tokens: estimated_input,
                completion_tokens: estimated_output,
                cached_tokens: 0,
                // An unreported turn gives no evidence of a cache write, so it records a
                // known zero rather than inventing one.
                cache_creation_tokens: 0,
                estimated_cost_usd: 0.0,
                cost_known: false,
                usage_estimated: true,
                meter_source: MeterSource::AgentReported.as_str().to_string(),
            })
            .await;
        self.finish_external_turn(ctx, assistant_text, resolved_model, turn_usage)
            .await
    }

    /// Persists the assistant message, fires hooks, compacts, and emits the turn result.
    async fn finish_external_turn(
        &self,
        ctx: TurnContext,
        assistant_text: String,
        resolved_model: Option<String>,
        turn_usage: TurnUsage,
    ) -> AgentResult<String> {
        let assistant_msg = self
            .inner
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: ctx.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: assistant_text.clone(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: estimate_tokens(&assistant_text),
                raw_artifact_path: None,
            })
            .await?;

        let quota = self
            .inner
            .db
            .latest_quota_observation(&ctx.bot_id)
            .await
            .ok()
            .flatten()
            .map(|obs| QuotaView::from(&obs));
        let usage_json = turn_usage_json(&turn_usage);

        let turn_end_payload = serde_json::json!({
            "bot_id": ctx.bot_id,
            "bot_id": ctx.bot.id,
            "turn_id": ctx.turn_id,
            "response_text": assistant_text,
            "assistant_message": assistant_msg,
            "usage": usage_json,
            "quota": quota.as_ref().map(|q| json!({
                "remaining_percentage": q.remaining_pct,
                "used": q.used,
                "size": q.size,
                "reset_at": q.reset_at,
                "is_unlimited": q.unlimited,
            })),
        });
        let _ = self
            .inner
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnTurnEnd, turn_end_payload, |_p| async {
                Ok(HookDecision::Continue)
            })
            .await;

        let _ = self.inner.memory.maybe_compact(&ctx.bot_id).await;

        if let Some(resolved) = resolved_model {
            let requested = ctx.bot.model.clone();
            // Only worth reporting when the selection was opaque or overridden;
            // a pinned model that resolved to itself tells the user nothing.
            if requested.eq_ignore_ascii_case("auto")
                || requested.eq_ignore_ascii_case("default")
                || requested.trim().is_empty()
                || !requested.eq_ignore_ascii_case(&resolved)
            {
                self.emit_persisted_event(
                    Some(&ctx.bot_id),
                    &EventKind::TurnModelResolved {
                        turn_id: ctx.turn_id.clone(),
                        requested_model: requested,
                        resolved_model: resolved,
                    },
                )
                .await;
            }
        }

        // Token buckets ride along when the runtime reported them (or the
        // local-estimate fallback above produced them, flagged `estimated`);
        // a context-fill/quota-only turn reports `None` instead of a fake zero.
        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::TurnCompleted {
                turn_id: ctx.turn_id.clone(),
                message: assistant_msg,
                usage: turn_completed_usage(&turn_usage),
            },
        )
        .await;

        Ok(assistant_text)
    }
}

/// Decide whether a finished external turn must surface as an error
/// instead of a silent empty completion. `tool_activity` counts tool,
/// plan, compaction and thought flushes for the turn: a tool-only turn
/// with no assistant text is legitimate and passes.
fn empty_external_turn_error(
    text_empty: bool,
    tool_activity: usize,
    last_error: Option<&str>,
) -> Option<String> {
    if !text_empty || tool_activity > 0 {
        return None;
    }
    Some(last_error.map(str::to_string).unwrap_or_else(|| {
        "external agent finished the turn without producing any output".to_string()
    }))
}

fn contains_computer_server_prefix(haystack: &str) -> bool {
    let lower = haystack.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(idx) = rest.find("computer-") {
        let after = &rest[idx + "computer-".len()..];
        if after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            return true;
        }
        rest = &rest[idx + "computer-".len()..];
    }
    false
}

/// Identifies whether an external `ToolActivity` event came from a computer-driver tool.
pub(crate) fn is_computer_tool_activity(bot: &BotProfile, name: &str, summary: &str) -> bool {
    if !matches!(bot.computer.mode, ComputerMode::Computer | ComputerMode::Vm) {
        return false;
    }
    if contains_computer_server_prefix(name) || contains_computer_server_prefix(summary) {
        return true;
    }
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("thought") {
        return false;
    }
    let stripped = if let Some(rest) = trimmed.strip_prefix("mcp__") {
        rest.split_once("__").map(|(_, t)| t).unwrap_or(rest)
    } else if let Some((_, tail)) = trimmed.rsplit_once('/') {
        tail
    } else if let Some((_, tail)) = trimmed.rsplit_once(':') {
        tail
    } else {
        trimmed
    };
    is_model_surface_tool_allowed("computer-00000000", stripped.trim())
}

#[cfg(test)]
mod tests {
    use super::{empty_external_turn_error, is_computer_tool_activity};
    use kumo_proto::{BotAppearance, BotProfile, BotRole, ComputerConfig, ProviderKind};

    fn computer_bot(mode: kumo_proto::ComputerMode) -> BotProfile {
        BotProfile {
            id: "bot-1".to_string(),
            name: "Alpha".to_string(),
            role: BotRole::Primary,
            provider: ProviderKind::CodexAppServer,
            model: "auto".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: true,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            appearance: BotAppearance::default(),
            computer: ComputerConfig {
                mode,
                ..Default::default()
            },
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn computer_tool_activity_classifier_matches_driver_tools_only() {
        let off = computer_bot(kumo_proto::ComputerMode::Off);
        assert!(!is_computer_tool_activity(&off, "click", "click"));

        let browser = computer_bot(kumo_proto::ComputerMode::Browser);
        assert!(!is_computer_tool_activity(&browser, "click", "click"));

        let comp = computer_bot(kumo_proto::ComputerMode::Computer);
        assert!(is_computer_tool_activity(&comp, "click", "click"));
        assert!(is_computer_tool_activity(
            &comp,
            "get_window_state",
            "reading"
        ));
        assert!(is_computer_tool_activity(&comp, "batch_actions", "steps"));
        assert!(is_computer_tool_activity(
            &comp,
            "computer-aabb1122/scroll",
            "computer-aabb1122/scroll completed"
        ));
        assert!(is_computer_tool_activity(
            &comp,
            "mcp__computer-aabb1122__click",
            ""
        ));

        assert!(!is_computer_tool_activity(&comp, "thought", "click"));
        assert!(!is_computer_tool_activity(&comp, "command", "Running ls"));
        assert!(!is_computer_tool_activity(&comp, "fileChange", "1 file"));
        assert!(!is_computer_tool_activity(&comp, "webSearch", "query"));
        assert!(!is_computer_tool_activity(&comp, "bash", "echo hi"));
    }

    #[test]
    fn silent_empty_turn_is_an_error_not_a_blank_completion() {
        let err = empty_external_turn_error(true, 0, None).expect("silent empty turn must error");
        assert!(err.contains("without producing"), "{err}");
    }

    #[test]
    fn reported_failure_and_legit_shapes_keep_their_outcome() {
        // Runner-reported failure, still empty: that message wins.
        assert_eq!(
            empty_external_turn_error(true, 0, Some("ACP 'session/prompt' timed out after 600s")),
            Some("ACP 'session/prompt' timed out after 600s".to_string())
        );
        // Tool-only turn (tools ran, no final text): legitimate.
        assert_eq!(empty_external_turn_error(true, 2, None), None);
        // A thought flush counts as activity too.
        assert_eq!(empty_external_turn_error(true, 1, None), None);
        // Any assistant text: partial output stands even with a late error.
        assert_eq!(
            empty_external_turn_error(false, 0, Some("late error")),
            None
        );
    }
}
