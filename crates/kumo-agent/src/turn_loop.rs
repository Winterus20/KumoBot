//! The native-API turn loop: orchestration, cancellation handling, and
//! thought flushing.

use super::control::apply_route_overlay;
use super::support::{estimate_tokens, journal_step_index, tool_batch_signature, turn_usage_json};
use super::usage_meter::{MeterSource, TurnUsage};
use super::{AgentError, AgentLoop, AgentResult, InterruptCause, TurnContext};
use kumo_proto::{EventKind, HookDecision, HookPoint, MessageRole, ToolCallDto, TurnUsageDto};
use kumo_provider::{
    estimate_cost, is_external_provider, resolve_context_window, ChatMessage, ProviderRequest,
    ToolChoice,
};
use kumo_store::{NewMessage, QuotaView, UsageRecord};
use serde_json::json;

/// Wire form of a turn's accumulated usage for `TurnCompleted`.
///
/// Returns `None` when the turn produced no token buckets at all (an external
/// runtime that reported only context fill or quota): publishing an all-zero
/// DTO would read as a measured zero, which the usage meter explicitly avoids.
/// Otherwise the buckets mirror the recorded usage row, cache axes included
/// as reported zeros, and `estimated` carries the local-estimate flag.
pub(crate) fn turn_completed_usage(turn: &TurnUsage) -> Option<TurnUsageDto> {
    if turn.normalized.is_empty() && !turn.estimated {
        return None;
    }
    Some(TurnUsageDto {
        uncached_input: turn.normalized.uncached_input,
        cache_read: Some(turn.normalized.cache_read),
        cache_write: Some(turn.normalized.cache_write),
        output: turn.normalized.output,
        estimated: turn.estimated,
    })
}

impl AgentLoop {
    pub(crate) async fn execute_turn_loop(
        &self,
        ctx: TurnContext,
        initial_user_text: &str,
    ) -> AgentResult<String> {
        // A turn is only ever observed at a step boundary. Recording the open turn before
        // the first model call is what makes a crash recoverable: on restart the daemon can
        // tell "this turn had started" from "this turn never happened".
        let journal_enabled = self
            .inner
            .db
            .begin_turn(&ctx.turn_id, &ctx.bot_id)
            .await
            .is_ok();

        let result = self
            .execute_turn_loop_inner(ctx.clone(), initial_user_text)
            .await;

        if journal_enabled {
            let (status, reason) = match &result {
                Ok(_) => ("completed", None),
                Err(AgentError::Cancelled(_)) => ("cancelled", Some("cancelled")),
                Err(AgentError::LoopBroken(msg)) => ("failed", Some(msg.as_str())),
                Err(AgentError::Truncated { stop_reason }) => {
                    ("failed", Some(stop_reason.as_str()))
                }
                Err(AgentError::TurnTimeout(_)) => ("failed", Some("turn_timeout")),
                Err(AgentError::BotBusy { .. }) => ("failed", Some("bot_busy")),
                Err(AgentError::DelegationToSelf(_)) => ("failed", Some("delegation_to_self")),
                Err(_) => ("failed", Some("error")),
            };
            let _ = self
                .inner
                .db
                .finish_turn(&ctx.turn_id, status, reason)
                .await;
        }

        result
    }

    async fn execute_turn_loop_inner(
        &self,
        mut ctx: TurnContext,
        initial_user_text: &str,
    ) -> AgentResult<String> {
        if is_external_provider(ctx.bot.provider) {
            return self.execute_external_turn(ctx, initial_user_text).await;
        }

        let mut prev_call_signature: Option<String> = None;
        let mut consecutive_identical: usize = 0;
        let max_iterations = self.inner.config.max_iterations.max(1);
        // Optional turn-level deadline. Off by default: a legitimate turn may run a long
        // build, and killing it for elapsed time punishes work that is progressing. Each
        // individual call still has its own limit, chosen by the model where it matters.
        let deadline = self
            .inner
            .config
            .max_turn_wall_clock
            .map(|budget| (tokio::time::Instant::now() + budget, budget));
        // Cumulative usage for this user turn; the meter's `turn:` line reports it across
        // every model call the turn makes, so a long tool loop sees live spend grow.
        let mut turn_usage = TurnUsage::default();
        let mut turn_cost_usd: Option<f64> = None;
        let mut turn_has_unpriced_call = false;
        // Set once any iteration of this turn issues a tool call; the
        // empty-completion guard below distinguishes a silent empty answer
        // from a legitimate tool-only turn.
        let mut turn_had_tool_call = false;

        // Report this bot's background jobs once, at the top of the turn. Doing it per
        // iteration would repeat the same line every step and waste context.
        for update in self.background_job_updates(&ctx.bot_id).await {
            self.push_system_update(&ctx.bot_id, update);
        }

        for iteration in 0..max_iterations {
            // The final iteration must produce an answer, not another tool call: forbidding
            // tools is what turns a hard failure into a usable wrap-up.
            let closing_turn = iteration + 1 == max_iterations;
            if ctx.cancel.is_cancelled() {
                return self.handle_cancellation(&ctx).await;
            }
            if let Some((deadline, budget)) = deadline {
                if tokio::time::Instant::now() >= deadline {
                    let err_msg = format!(
                        "turn exceeded its wall-clock budget ({}s) after {iteration} iteration(s)",
                        budget.as_secs()
                    );
                    self.emit_persisted_event(
                        Some(&ctx.bot_id),
                        &EventKind::TurnError {
                            turn_id: ctx.turn_id.clone(),
                            error: err_msg.clone(),
                        },
                    )
                    .await;
                    return Err(AgentError::TurnTimeout(err_msg));
                }
            }

            // A stored bot route (`switch_model` earlier in this turn, or
            // the host reroute) takes effect at this iteration boundary: the
            // provider, model and tool set below re-resolve from the new bot.
            // Only routing fields overlay the turn's bot snapshot
            // (`apply_route_overlay`): the system prompt prefix is never
            // touched (prompt cache) and neither is `computer`, which stays
            // the turn-start DB snapshot the first call already saw (F4).
            if let Some(route) = self.bot_route(&ctx.bot_id) {
                if route.id == ctx.bot.id {
                    apply_route_overlay(&mut ctx.bot, &route);
                }
            }
            if is_external_provider(ctx.bot.provider) {
                // The route switched to an external rail mid-turn. The native
                // ModelProvider path cannot run it, so finish the turn on the
                // external runtime (which replays recent history into its
                // prompt) instead of failing provider resolution next step.
                return self.execute_external_turn(ctx, initial_user_text).await;
            }
            // Queue the computer-status block before the drain so the cold first
            // call already carries it. This is the single push site: the block is
            // refreshed here each iteration with replace semantics (at most one
            // queued copy), and nothing re-pushes after the drain.
            self.push_computer_status_for(&ctx.bot_id, &ctx.bot);
            let queued_updates = self.drain_system_updates(&ctx.bot_id);
            // Budget against the model's real window so a small-context model compacts
            // sooner instead of failing the request with a provider 400.
            let context_window = resolve_context_window(&ctx.bot.model, None);
            let built = self
                .inner
                .memory
                .build_context_with_window(
                    &ctx.bot_id,
                    initial_user_text,
                    &queued_updates,
                    context_window,
                )
                .await?;

            let tools = self.collect_tools_for_bot(&ctx.bot).await;
            let provider = self.resolve_provider(&ctx.bot)?;

            // Fallback prompt size, used only when the provider reports no usage at all.
            let estimated_prompt_tokens = estimate_tokens(&ctx.bot.system_prompt) as u64
                + built
                    .messages
                    .iter()
                    .map(|m| estimate_tokens(&m.content) as u64)
                    .sum::<u64>();

            let mut req = ProviderRequest {
                model: ctx.bot.model.clone(),
                // Fixed system prompt prefix: NEVER mutated with dynamic memory/plugins/roster!
                system_prompt: ctx.bot.system_prompt.clone(),
                messages: built.messages,
                tools,
                max_tokens: self.inner.config.max_tokens,
                temperature: self.inner.config.temperature,
                enable_prompt_cache: self.inner.config.enable_prompt_cache,
                tool_choice: if closing_turn {
                    Some(ToolChoice::None)
                } else {
                    None
                },
                reasoning_effort: ctx
                    .bot
                    .provider_config
                    .as_ref()
                    .and_then(|c| c.acp_effort.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            };

            // on_before_model hook
            let before_payload = serde_json::json!({
                "bot_id": ctx.bot_id,
                "bot_id": ctx.bot.id,
                "turn_id": ctx.turn_id,
                "model": req.model,
                "messages": req.messages,
            });
            // Recorded so a resumed turn can tell which requests were already paid for.
            let _ = self
                .inner
                .db
                .journal_step(
                    &ctx.turn_id,
                    &ctx.bot_id,
                    journal_step_index(iteration, 0),
                    "model_request",
                    &serde_json::json!({
                        "model": req.model,
                        "message_count": req.messages.len(),
                        "tool_count": req.tools.len(),
                        "tool_choice": format!("{:?}", req.tool_choice),
                    }),
                )
                .await;
            match self
                .inner
                .plugin_manager
                .invoke_hook_pipeline(HookPoint::OnBeforeModel, before_payload, |_p| async {
                    Ok(HookDecision::Continue)
                })
                .await?
            {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => {
                    self.emit_persisted_event(
                        Some(&ctx.bot_id),
                        &EventKind::TurnError {
                            turn_id: ctx.turn_id.clone(),
                            error: format!("Blocked by on_before_model: {reason}"),
                        },
                    )
                    .await;
                    return Err(AgentError::BlockedByHook {
                        hook: "on_before_model".into(),
                        reason,
                    });
                }
                HookDecision::Modify { payload } => {
                    if let Some(msgs_val) = payload.get("messages") {
                        if let Ok(msgs) =
                            serde_json::from_value::<Vec<ChatMessage>>(msgs_val.clone())
                        {
                            req.messages = msgs;
                        }
                    }
                }
            }

            // Stream completion from ModelProvider with instant cancellation support.
            let mut acc = self.stream_with_retry(&ctx, &provider, &req).await?;

            let usage = acc.usage.clone();
            let mut assistant_text = std::mem::take(&mut acc.text);
            let stop_reason = acc.stop_reason.clone();
            let mut tool_calls = acc.into_tool_calls();

            let _ = self
                .inner
                .db
                .journal_step(
                    &ctx.turn_id,
                    &ctx.bot_id,
                    journal_step_index(iteration, 1),
                    "model_response",
                    &serde_json::json!({
                        "text_chars": assistant_text.chars().count(),
                        "tool_calls": tool_calls.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
                        "stop_reason": stop_reason,
                        "prompt_tokens": usage.prompt_tokens,
                        "completion_tokens": usage.completion_tokens,
                        "cached_tokens": usage.cached_tokens,
                    }),
                )
                .await;

            // `stop_reason` is the loop's continuation condition, not decoration: a
            // truncated completion must never be persisted as a finished answer.
            let truncated = stop_reason.as_deref().is_some_and(|r| {
                matches!(
                    r,
                    "length" | "max_tokens" | "max_output_tokens" | "content_filter"
                )
            });
            if truncated && tool_calls.is_empty() {
                self.emit_persisted_event(
                    Some(&ctx.bot_id),
                    &EventKind::TurnError {
                        turn_id: ctx.turn_id.clone(),
                        error: format!(
                            "response truncated (stop_reason={}); raise max_tokens or shorten the request",
                            stop_reason.as_deref().unwrap_or("unknown")
                        ),
                    },
                )
                .await;
                return Err(AgentError::Truncated {
                    stop_reason: stop_reason.unwrap_or_else(|| "unknown".to_string()),
                });
            }
            if truncated {
                // A tool call cut off mid-arguments is unusable; report it instead of
                // executing a partially parsed call.
                self.emit_persisted_event(
                    Some(&ctx.bot_id),
                    &EventKind::TurnError {
                        turn_id: ctx.turn_id.clone(),
                        error: format!(
                            "tool call truncated (stop_reason={})",
                            stop_reason.as_deref().unwrap_or("unknown")
                        ),
                    },
                )
                .await;
                return Err(AgentError::Truncated {
                    stop_reason: stop_reason.unwrap_or_else(|| "unknown".to_string()),
                });
            }

            // on_after_model hook
            let after_payload = serde_json::json!({
                "bot_id": ctx.bot_id,
                "bot_id": ctx.bot.id,
                "turn_id": ctx.turn_id,
                "text": assistant_text,
                "tool_calls": tool_calls,
            });
            match self
                .inner
                .plugin_manager
                .invoke_hook_pipeline(HookPoint::OnAfterModel, after_payload, |_p| async {
                    Ok(HookDecision::Continue)
                })
                .await?
            {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => {
                    self.emit_persisted_event(
                        Some(&ctx.bot_id),
                        &EventKind::TurnError {
                            turn_id: ctx.turn_id.clone(),
                            error: format!("Blocked by on_after_model: {reason}"),
                        },
                    )
                    .await;
                    return Err(AgentError::BlockedByHook {
                        hook: "on_after_model".into(),
                        reason,
                    });
                }
                HookDecision::Modify { payload } => {
                    if let Some(t) = payload.get("text").and_then(|v| v.as_str()) {
                        assistant_text = t.to_string();
                    }
                    if let Some(tcs) = payload.get("tool_calls") {
                        if let Ok(parsed) = serde_json::from_value::<Vec<ToolCallDto>>(tcs.clone())
                        {
                            tool_calls = parsed;
                        }
                    }
                }
            }

            if !tool_calls.is_empty() {
                turn_had_tool_call = true;
            }

            // ---- usage accounting + advisory meter -------------------------------
            // Normalize the provider's own convention (Anthropic excludes cache from
            // `input_tokens`, OpenAI includes it) once, then price only verified models.
            let provider_reported_usage = usage.prompt_tokens > 0
                || usage.completion_tokens > 0
                || usage.cached_tokens > 0
                || usage.cache_creation_tokens > 0;

            let (record_usage, estimated) = if provider_reported_usage {
                (usage.clone(), false)
            } else {
                // A provider that reports nothing must not silence the counter: derive a
                // conservative local estimate from the prompt we sent and text we got back.
                (
                    kumo_provider::ProviderUsage {
                        prompt_tokens: estimated_prompt_tokens,
                        completion_tokens: estimate_tokens(&assistant_text) as u64,
                        cached_tokens: 0,
                        cache_creation_tokens: 0,
                    },
                    true,
                )
            };

            let accounting = provider.usage_accounting();
            let (normalized, cost) =
                estimate_cost(ctx.bot.provider, accounting, &ctx.bot.model, &record_usage);
            let source = if cost.is_some() {
                MeterSource::ApiPriced
            } else {
                MeterSource::Unpriced
            };

            let _ = self
                .inner
                .db
                .record_usage(UsageRecord {
                    bot_id: Some(ctx.bot_id.clone()),
                    provider: format!("{:?}", ctx.bot.provider),
                    model: ctx.bot.model.clone(),
                    prompt_tokens: normalized.uncached_input,
                    completion_tokens: normalized.output,
                    cached_tokens: normalized.cache_read,
                    cache_creation_tokens: normalized.cache_write,
                    // A locally derived row still gets a dollar figure (the tokens are
                    // plausible), but `cost_known = false` keeps it out of any total
                    // presented as verified and the meter tags it `(~est)`.
                    estimated_cost_usd: cost.unwrap_or(0.0),
                    cost_known: cost.is_some() && !estimated,
                    usage_estimated: estimated,
                    meter_source: source.as_str().to_string(),
                })
                .await;

            turn_usage.calls = turn_usage.calls.saturating_add(1);
            turn_usage.normalized.accumulate(&normalized);
            if estimated {
                turn_usage.estimated = true;
            }
            // One unpriced model call makes the whole turn's dollar figure unknown: a
            // partial sum would read as the full cost, which is exactly the lie the
            // `est_cost=unknown` rule exists to prevent.
            turn_cost_usd = match (turn_cost_usd, cost) {
                (Some(acc), Some(c)) => Some(acc + c),
                (None, Some(c)) if !turn_has_unpriced_call => Some(c),
                _ => None,
            };
            if cost.is_none() {
                turn_has_unpriced_call = true;
            }
            turn_usage.est_cost_usd = turn_cost_usd;
            turn_usage.source = if turn_has_unpriced_call {
                MeterSource::Unpriced
            } else {
                MeterSource::ApiPriced
            };

            let quota_views = self.latest_quota_views_for_bot(&ctx.bot).await;
            self.push_usage_meter(&ctx.bot_id, &turn_usage, &quota_views)
                .await;

            let assistant_new = NewMessage {
                id: None,
                bot_id: ctx.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: assistant_text.clone(),
                tool_calls: tool_calls.clone(),
                tool_call_id: None,
                token_count: (usage.completion_tokens as u32).max(estimate_tokens(&assistant_text)),
                raw_artifact_path: None,
            };

            if tool_calls.is_empty() {
                // An empty completion with no tool calls anywhere in the turn is a
                // provider failure, not an answer: persisting it would record a
                // silent success (an empty assistant bubble) for a turn that
                // produced nothing. Tool-only turns stay legitimate — their tool
                // results are already persisted, only the final text is empty.
                if assistant_text.trim().is_empty() && !turn_had_tool_call {
                    let err_msg = "provider returned an empty completion: no text and no tool calls this turn".to_string();
                    self.emit_persisted_event(
                        Some(&ctx.bot_id),
                        &EventKind::TurnError {
                            turn_id: ctx.turn_id.clone(),
                            error: err_msg.clone(),
                        },
                    )
                    .await;
                    return Err(AgentError::LoopBroken(err_msg));
                }
                let assistant_msg = self.inner.db.append_message(assistant_new).await?;
                let quota = self
                    .inner
                    .db
                    .latest_quota_observation(&ctx.bot_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|obs| QuotaView::from(&obs));
                let turn_end_payload = serde_json::json!({
                    "bot_id": ctx.bot_id,
                    "bot_id": ctx.bot.id,
                    "turn_id": ctx.turn_id,
                    "response_text": assistant_text,
                    "assistant_message": assistant_msg,
                    "usage": turn_usage_json(&turn_usage),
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

                self.emit_persisted_event(
                    Some(&ctx.bot_id),
                    &EventKind::TurnCompleted {
                        turn_id: ctx.turn_id.clone(),
                        message: assistant_msg,
                        usage: turn_completed_usage(&turn_usage),
                    },
                )
                .await;

                return Ok(assistant_text);
            }

            // A closing turn forbids tools. If the provider ignored that, the tool calls
            // must not run — record them as refused and answer with whatever text exists.
            if closing_turn {
                self.persist_interrupted_tool_turn(
                    &ctx,
                    assistant_new,
                    &tool_calls,
                    vec![],
                    "tool calls refused on the closing turn",
                )
                .await;
                let followup = self
                    .inner
                    .db
                    .append_message(NewMessage {
                        id: None,
                        bot_id: ctx.bot_id.clone(),
                        role: MessageRole::Assistant,
                        content_text: if assistant_text.trim().is_empty() {
                            "I reached the step limit for this turn before finishing. Tell me how to continue and I will pick it up from here.".to_string()
                        } else {
                            assistant_text.clone()
                        },
                        tool_calls: Vec::new(),
                        tool_call_id: None,
                        token_count: estimate_tokens(&assistant_text),
                        raw_artifact_path: None,
                    })
                    .await?;
                self.emit_persisted_event(
                    Some(&ctx.bot_id),
                    &EventKind::TurnCompleted {
                        turn_id: ctx.turn_id.clone(),
                        message: followup,
                        usage: turn_completed_usage(&turn_usage),
                    },
                )
                .await;
                return Ok(assistant_text);
            }

            // Infinite-loop breaker: detect consecutive identical tool-call batches.
            let sig = tool_batch_signature(&tool_calls);
            if prev_call_signature.as_deref() == Some(sig.as_str()) {
                consecutive_identical += 1;
            } else {
                prev_call_signature = Some(sig);
                consecutive_identical = 1;
            }

            if consecutive_identical >= self.inner.config.max_identical_tool_calls {
                let err_msg = format!(
                    "infinite-loop breaker tripped after {consecutive_identical} identical tool calls"
                );
                self.persist_interrupted_tool_turn(
                    &ctx,
                    assistant_new,
                    &tool_calls,
                    vec![],
                    "loop_breaker",
                )
                .await;
                self.emit_persisted_event(
                    Some(&ctx.bot_id),
                    &EventKind::TurnError {
                        turn_id: ctx.turn_id.clone(),
                        error: err_msg.clone(),
                    },
                )
                .await;
                return Err(AgentError::LoopBroken(err_msg));
            }

            // Execute each tool call sequentially in this turn step.
            let mut tool_results: Vec<NewMessage> = Vec::with_capacity(tool_calls.len());
            let mut interrupted: Option<InterruptCause> = None;
            for tc in &tool_calls {
                if ctx.cancel.is_cancelled() {
                    interrupted = Some(InterruptCause::Cancelled);
                    break;
                }

                self.emit_persisted_event(
                    Some(&ctx.bot_id),
                    &EventKind::ToolCallStart {
                        turn_id: ctx.turn_id.clone(),
                        tool_call: tc.clone(),
                    },
                )
                .await;

                match self.execute_single_tool(&ctx, tc).await {
                    Ok((output, is_error)) => {
                        tool_results.push(NewMessage {
                            id: None,
                            bot_id: ctx.bot_id.clone(),
                            role: MessageRole::Tool,
                            content_text: output.clone(),
                            tool_calls: Vec::new(),
                            tool_call_id: Some(tc.id.clone()),
                            token_count: estimate_tokens(&output),
                            raw_artifact_path: None,
                        });

                        let preview: String = output.chars().take(280).collect();
                        self.emit_persisted_event(
                            Some(&ctx.bot_id),
                            &EventKind::ToolCallResult {
                                turn_id: ctx.turn_id.clone(),
                                tool_call_id: tc.id.clone(),
                                tool_name: tc.name.clone(),
                                output_preview: preview,
                                is_error,
                            },
                        )
                        .await;
                    }
                    Err(err) => {
                        // A fatal tool error still has to leave a structurally valid history.
                        interrupted = Some(match err {
                            AgentError::Cancelled(_) => InterruptCause::Cancelled,
                            other => InterruptCause::Fatal(other.to_string()),
                        });
                        break;
                    }
                }
            }

            // One transaction: the assistant turn and every tool result (real or stub).
            // Any early exit above this point that skipped the write would leave an
            // assistant `tool_calls` row with no matching results, which strict providers
            // reject on the next request.
            let (assistant_msg, _) = self
                .inner
                .db
                .append_assistant_tool_turn(
                    assistant_new,
                    self.complete_tool_results(
                        &ctx,
                        &tool_calls,
                        tool_results,
                        interrupted.as_ref(),
                    ),
                )
                .await?;

            let _ = self
                .inner
                .memory
                .prune_oversized_tool_outputs(&ctx.bot_id)
                .await;

            match interrupted {
                Some(InterruptCause::Cancelled) => {
                    return self.handle_cancellation(&ctx).await;
                }
                Some(InterruptCause::Fatal(err)) => {
                    // The loop owns the emit for `LoopBroken` (see
                    // `turn_error_already_emitted`); returning it bare here left
                    // `start_turn` assuming an event that was never sent.
                    self.emit_persisted_event(
                        Some(&ctx.bot_id),
                        &EventKind::TurnError {
                            turn_id: ctx.turn_id.clone(),
                            error: err.clone(),
                        },
                    )
                    .await;
                    return Err(AgentError::LoopBroken(err));
                }
                None => {}
            }

            let _ = assistant_msg;
        }

        let err_msg = format!(
            "maximum turn iterations ({}) exceeded",
            self.inner.config.max_iterations
        );
        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::TurnError {
                turn_id: ctx.turn_id,
                error: err_msg.clone(),
            },
        )
        .await;
        Err(AgentError::LoopBroken(err_msg))
    }

    /// Terminal errors the turn loop has already reported before returning:
    /// `TurnCancelled` for `Cancelled`, a persisted `TurnError` for the rest.
    ///
    /// This is the loop's side of the emit-ownership contract with
    /// `start_turn`: the loop emits for these variants on every return path
    /// (including the blocking `run_turn` path, which has no other emitter),
    /// so `start_turn` must not emit a second time. Errors the loop merely
    /// propagates with `?` (provider/store/memory/hook infrastructure) are
    /// not classified here — `start_turn` remains their only emitter.
    pub(crate) fn turn_error_already_emitted(err: &AgentError) -> bool {
        matches!(
            err,
            AgentError::Cancelled(_)
                | AgentError::LoopBroken(_)
                | AgentError::Truncated { .. }
                | AgentError::TurnTimeout(_)
                | AgentError::BlockedByHook { .. }
        )
    }

    /// Emits `TurnCancelled` and returns the error, usable from any return type.
    pub(crate) async fn cancelled(&self, ctx: &TurnContext) -> AgentError {
        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::TurnCancelled {
                turn_id: ctx.turn_id.clone(),
                reason: Some("cancelled".to_string()),
            },
        )
        .await;
        AgentError::Cancelled(ctx.turn_id.clone())
    }

    pub(crate) async fn handle_cancellation(&self, ctx: &TurnContext) -> AgentResult<String> {
        Err(self.cancelled(ctx).await)
    }

    /// Emits one coalesced "thought" tool pair for everything buffered since
    /// the last flush. External runtimes stream reasoning word-by-word;
    /// forwarding each fragment as its own tool call flooded the timeline
    /// (and the persisted event log) with one-word rows.
    pub(crate) async fn flush_thought(
        &self,
        ctx: &TurnContext,
        buf: &mut String,
        tool_seq: &mut usize,
    ) {
        if buf.trim().is_empty() {
            buf.clear();
            return;
        }
        *tool_seq += 1;
        let call_id = format!("ext_tool_{tool_seq}");
        let summary: String = buf.chars().take(2000).collect();
        buf.clear();
        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::ToolCallStart {
                turn_id: ctx.turn_id.clone(),
                tool_call: ToolCallDto {
                    id: call_id.clone(),
                    name: "thought".to_string(),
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
                tool_name: "thought".to_string(),
                output_preview: summary,
                is_error: false,
            },
        )
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_provider::NormalizedUsage;

    fn reported_turn() -> TurnUsage {
        TurnUsage {
            normalized: NormalizedUsage {
                uncached_input: 1200,
                cache_read: 8000,
                cache_write: 200,
                output: 340,
            },
            estimated: false,
            calls: 2,
            source: MeterSource::ApiPriced,
            ..Default::default()
        }
    }

    #[test]
    fn reported_buckets_map_to_some_dto() {
        let dto = turn_completed_usage(&reported_turn()).expect("reported buckets");
        assert_eq!(dto.uncached_input, 1200);
        assert_eq!(dto.cache_read, Some(8000));
        assert_eq!(dto.cache_write, Some(200));
        assert_eq!(dto.output, 340);
        assert!(!dto.estimated);
    }

    #[test]
    fn context_only_turn_maps_to_none_not_a_fake_zero() {
        // ACP context-fill shape: used/size reported, no token buckets.
        let turn = TurnUsage {
            used_context: Some(4210),
            context_size: Some(200_000),
            source: MeterSource::AgentReported,
            ..Default::default()
        };
        assert_eq!(turn_completed_usage(&turn), None);
    }

    #[test]
    fn estimated_fallback_maps_to_some_flagged_dto() {
        let turn = TurnUsage {
            normalized: NormalizedUsage {
                uncached_input: 900,
                cache_read: 0,
                cache_write: 0,
                output: 25,
            },
            estimated: true,
            calls: 1,
            source: MeterSource::Unpriced,
            ..Default::default()
        };
        let dto = turn_completed_usage(&turn).expect("estimated buckets");
        assert!(dto.estimated);
        assert_eq!(dto.cache_read, Some(0));
    }

    #[test]
    fn turn_completed_event_carries_usage_and_tolerates_older_payloads() {
        let message = kumo_proto::MessageDto {
            id: "m1".into(),
            bot_id: "bot_1".into(),
            role: MessageRole::Assistant,
            content_text: "done".into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            token_count: 1,
            is_pruned: false,
            raw_artifact_path: None,
            attachments: Vec::new(),
            created_at: String::new(),
        };
        let kind = EventKind::TurnCompleted {
            turn_id: "t1".into(),
            message,
            usage: turn_completed_usage(&reported_turn()),
        };
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(
            value["data"]["usage"]["uncached_input"],
            serde_json::json!(1200)
        );
        assert_eq!(
            value["data"]["usage"]["cache_read"],
            serde_json::json!(8000)
        );
        assert_eq!(value["data"]["usage"]["output"], serde_json::json!(340));

        let decoded: EventKind = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(decoded, kind);

        // Payloads written before the field existed still read, as `None`.
        let mut legacy = value;
        legacy["data"]
            .as_object_mut()
            .expect("data object")
            .remove("usage");
        let decoded: EventKind = serde_json::from_value(legacy).unwrap();
        match decoded {
            EventKind::TurnCompleted { usage, .. } => assert_eq!(usage, None),
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
