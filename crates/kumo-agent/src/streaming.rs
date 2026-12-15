//! Provider streaming with retry, and building/persisting complete tool-result
//! sets for interrupted batches.

use super::support::estimate_tokens;
use super::{AgentError, AgentLoop, AgentResult, InterruptCause, TurnContext};
use kumo_proto::{EventKind, MessageRole, ToolCallDto};
use kumo_provider::{
    ModelProvider, ProviderError, ProviderRequest, ProviderStreamChunk, StreamAccumulator,
};
use kumo_store::NewMessage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

impl AgentLoop {
    /// Builds a complete tool-result set, filling a stub for every call that never ran.
    ///
    /// The store rejects a partial set, so an interrupted batch must still produce one row
    /// per declared `tool_call_id`; otherwise the assistant message would be structurally
    /// invalid on the next request.
    pub(crate) fn complete_tool_results(
        &self,
        ctx: &TurnContext,
        tool_calls: &[ToolCallDto],
        mut results: Vec<NewMessage>,
        interrupted: Option<&InterruptCause>,
    ) -> Vec<NewMessage> {
        let reason = match interrupted {
            None => return results,
            Some(InterruptCause::Cancelled) => {
                "interrupted: turn cancelled before this tool ran".to_string()
            }
            Some(InterruptCause::Fatal(err)) => format!("error: {err}"),
        };

        for tc in tool_calls.iter().skip(results.len()) {
            results.push(NewMessage {
                id: None,
                bot_id: ctx.bot_id.clone(),
                role: MessageRole::Tool,
                content_text: reason.clone(),
                tool_calls: Vec::new(),
                tool_call_id: Some(tc.id.clone()),
                token_count: estimate_tokens(&reason),
                raw_artifact_path: None,
            });
        }
        results
    }

    /// Persists an assistant turn whose tools were deliberately not executed (loop breaker).
    pub(crate) async fn persist_interrupted_tool_turn(
        &self,
        ctx: &TurnContext,
        assistant: NewMessage,
        tool_calls: &[ToolCallDto],
        results: Vec<NewMessage>,
        reason: &str,
    ) {
        let interrupted = InterruptCause::Fatal(reason.to_string());
        let results = self.complete_tool_results(ctx, tool_calls, results, Some(&interrupted));
        if let Err(err) = self
            .inner
            .db
            .append_assistant_tool_turn(assistant, results)
            .await
        {
            tracing::error!(
                bot_id = %ctx.bot_id,
                turn_id = %ctx.turn_id,
                error = %err,
                "failed to persist interrupted tool turn"
            );
        }
    }

    /// Streams one completion, retrying transient provider failures.
    ///
    /// A stream that has already forwarded text to the client cannot be retried: the
    /// duplicate would appear twice in the transcript. Only a failure before the first
    /// visible delta is retryable, which is also the case that matters most — a 429 on
    /// the initial request.
    ///
    /// `any_tool_executed` closes the other door: once this turn has actually run a
    /// tool, a retried request could make the model re-emit (or the driver re-run)
    /// work whose side effects are already in the world. The loop sets the flag
    /// immediately before the first execution and never clears it within the turn,
    /// so a retry is only ever spent on a turn that has not acted yet.
    pub(crate) async fn stream_with_retry(
        &self,
        ctx: &TurnContext,
        provider: &Arc<dyn ModelProvider>,
        req: &ProviderRequest,
        any_tool_executed: &AtomicBool,
    ) -> AgentResult<StreamAccumulator> {
        let max_attempts = self.inner.config.max_provider_retries.max(1);
        let mut attempt = 0u32;

        loop {
            attempt += 1;
            if ctx.cancel.is_cancelled() {
                return Err(self.cancelled(ctx).await);
            }

            let (chunk_tx, mut chunk_rx) = mpsc::channel::<ProviderStreamChunk>(64);
            let req_for_task = req.clone();
            let provider_clone = Arc::clone(provider);
            let stream_task =
                tokio::spawn(
                    async move { provider_clone.stream_chat(req_for_task, chunk_tx).await },
                );

            let mut acc = StreamAccumulator::default();
            let mut emitted_visible = false;
            loop {
                tokio::select! {
                    _ = ctx.cancel.cancelled() => {
                        stream_task.abort();
                        return Err(self.cancelled(ctx).await);
                    }
                    maybe_chunk = chunk_rx.recv() => {
                        match maybe_chunk {
                            Some(chunk) => {
                                if let ProviderStreamChunk::TextDelta { ref text } = chunk {
                                    emitted_visible = true;
                                    self.emit_ephemeral_event(
                                        Some(ctx.bot_id.clone()),
                                        EventKind::TextDelta {
                                            turn_id: ctx.turn_id.clone(),
                                            delta: text.clone(),
                                        },
                                    );
                                }
                                acc.push(chunk);
                            }
                            None => break,
                        }
                    }
                }
            }

            let failure = match stream_task.await {
                Ok(Ok(())) => None,
                Ok(Err(err)) => Some(err),
                Err(join_err) => {
                    if join_err.is_cancelled() {
                        return Err(self.cancelled(ctx).await);
                    }
                    Some(ProviderError::MockError(join_err.to_string()))
                }
            };

            let Some(err) = failure else {
                return Ok(acc);
            };

            let class = err.class();
            let executed = any_tool_executed.load(Ordering::SeqCst);
            let retryable = class.is_retryable() && !emitted_visible && !executed;
            if !retryable && class.is_retryable() && executed {
                // Honest, one line: this is the reason a 429 mid-turn is
                // surfaced instead of retried.
                tracing::warn!(
                    bot_id = %ctx.bot_id,
                    turn_id = %ctx.turn_id,
                    error = %err,
                    "not retrying a transient failure after a tool executed this turn"
                );
            }
            if !retryable || attempt >= max_attempts {
                if retryable {
                    tracing::warn!(
                        bot_id = %ctx.bot_id,
                        turn_id = %ctx.turn_id,
                        attempt,
                        error = %err,
                        "provider retries exhausted"
                    );
                }
                return Err(AgentError::Provider(err));
            }

            // `Retry-After` wins over local backoff when the provider supplied one.
            let delay = err.retry_after().unwrap_or_else(|| {
                let base = self.inner.config.retry_base_delay;
                let factor = 1u32 << (attempt - 1).min(5);
                base.saturating_mul(factor)
            });
            tracing::warn!(
                bot_id = %ctx.bot_id,
                turn_id = %ctx.turn_id,
                attempt,
                max_attempts,
                delay_ms = delay.as_millis() as u64,
                class = ?class,
                error = %err,
                "retrying provider request after transient failure"
            );

            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    return Err(self.cancelled(ctx).await);
                }
                _ = tokio::time::sleep(delay) => {}
            }
        }
    }
}
