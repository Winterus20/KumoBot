//! The native-API turn loop: orchestration, cancellation handling, and
//! thought flushing.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::control::apply_route_overlay;
use super::fast_intent::FastStep;
use super::support::{estimate_tokens, journal_step_index, tool_batch_signature, turn_usage_json};
use super::usage_meter::{MeterSource, TurnUsage};
use super::{AgentError, AgentLoop, AgentResult, InterruptCause, TurnContext};
use kumo_proto::{
    frame_fingerprint, is_computer_semantic_mutation_tool, mcp_tool_segment_from_tool_name,
    EventKind, HookDecision, HookPoint, MessageRole, ToolCallDto, TurnUsageDto,
};
use kumo_provider::{
    estimate_cost, is_external_provider, resolve_context_window, ChatMessage, ProviderRequest,
    ToolCallOutcome, ToolChoice, ToolImageBlock,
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

/// Per-turn timing accumulators (measurement only; control flow untouched).
///
/// The split answers "where did the turn's wall clock go": `model_ms` is the
/// provider round-trip alone (the request — context build, hooks, journal —
/// is fully assembled before the timer starts), `tool_ms` is every
/// `execute_single_tool` dispatch summed (approval waiting included, since the
/// approval gate lives inside the tool call), and `tool_calls` is how many
/// calls were actually dispatched.
///
/// Division of labour with the bench report: the middleware-side read-cost
/// counters (`full_tree_reads`/`light_polls`) live in `kumo-mcp`, which this
/// crate does not reach, so they are logged there (one line per dispatch, plus
/// the cumulative total) and stay `null` in the bench report rather than being
/// invented here.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TurnTimingTotals {
    pub model_ms: u64,
    pub tool_ms: u64,
    pub tool_calls: u64,
}

/// Emits the per-turn timing line exactly once, on **every** exit path.
///
/// A guard is what makes "once per turn" true without an emit at each
/// `return`: normal completion, hook block, loop breaker, truncation and
/// cancellation all drop it. The identifiers are cloned (two small strings per
/// turn) so the guard never borrows `ctx`, which the loop mutates while it
/// applies a route overlay.
///
/// The numbers are honest as measured: a turn that fails before its first
/// model call reports zeros, and a turn dropped mid-flight reports what it had
/// reached.
pub(crate) struct TurnTimingReporter {
    bot_id: String,
    turn_id: String,
    totals: TurnTimingTotals,
}

impl TurnTimingReporter {
    pub(crate) fn new(bot_id: &str, turn_id: &str) -> Self {
        Self {
            bot_id: bot_id.to_string(),
            turn_id: turn_id.to_string(),
            totals: TurnTimingTotals::default(),
        }
    }

    /// Saturating (never panicking) elapsed accumulation in milliseconds.
    pub(crate) fn add_model_ms(&mut self, ms: u64) {
        self.totals.model_ms = self.totals.model_ms.saturating_add(ms);
    }

    /// One dispatched tool call: one call counted, its elapsed time added.
    pub(crate) fn add_tool_call(&mut self, ms: u64) {
        self.totals.tool_calls = self.totals.tool_calls.saturating_add(1);
        self.totals.tool_ms = self.totals.tool_ms.saturating_add(ms);
    }

    #[cfg(test)]
    pub(crate) fn totals(&self) -> TurnTimingTotals {
        self.totals
    }
}

impl Drop for TurnTimingReporter {
    fn drop(&mut self) {
        tracing::debug!(
            bot_id = %self.bot_id,
            turn_id = %self.turn_id,
            model_ms = self.totals.model_ms,
            tool_ms = self.totals.tool_ms,
            tool_calls = self.totals.tool_calls,
            "turn timing"
        );
    }
}

/// Milliseconds elapsed since `started`, saturating at `u64::MAX`.
pub(crate) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Default number of consecutive failing tool results before the
/// non-progress breaker closes the turn.
pub(crate) const DEFAULT_MAX_NON_PROGRESS_FAILURES: usize = 3;
/// Environment fallback for the non-progress threshold, used only when
/// `AgentConfig::max_non_progress_failures` is unset. Read once per turn; an
/// unparsable value falls back to the default.
pub(crate) const NON_PROGRESS_FAILURES_ENV: &str = "KUMO_MAX_NON_PROGRESS_FAILURES";

/// Clamps the non-progress threshold into the range the loop can actually
/// reach: below 2 a single transient failure would close the turn, and above
/// `max_iterations` the breaker could never trip before the step limit.
pub(crate) fn effective_non_progress_threshold(
    requested: usize,
    max_iterations: usize,
) -> usize {
    requested.clamp(2, max_iterations.max(2))
}

/// The threshold requested by the environment fallback, if any.
pub(crate) fn env_non_progress_threshold() -> Option<usize> {
    std::env::var(NON_PROGRESS_FAILURES_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
}

/// Resolves the effective threshold: `AgentConfig` wins, the environment is
/// only the fallback, and the constant is the last resort. Pure so the
/// precedence is testable without touching process-global state.
pub(crate) fn resolve_non_progress_threshold(
    config_value: Option<usize>,
    env_value: Option<usize>,
    max_iterations: usize,
) -> usize {
    let requested = config_value
        .or(env_value)
        .unwrap_or(DEFAULT_MAX_NON_PROGRESS_FAILURES);
    effective_non_progress_threshold(requested, max_iterations)
}

/// Counts **consecutive failing** tool results across the turn.
///
/// The identical-batch breaker above counts requests; this one counts
/// outcomes, which is the signal a model stuck on one broken action emits:
/// the same edit rejected the same way, the same command exiting non-zero
/// again. Any successful result — a successful edit, a listing that worked —
/// is progress and resets the count, so a retry loop that starts working is
/// never broken; consecutive failures are counted even across different
/// targets, because three dead calls in a row with nothing working is the
/// stuck state, not exploration.
#[derive(Debug, Default)]
pub(crate) struct NonProgressTracker {
    threshold: usize,
    consecutive_failures: usize,
    last_key: Option<String>,
    tripped: Option<(String, usize)>,
}

impl NonProgressTracker {
    pub(crate) fn new(threshold: usize) -> Self {
        Self {
            threshold: threshold.max(2),
            ..Default::default()
        }
    }

    /// Records one executed call's outcome. `is_error` is the tool's own
    /// failure report (`ToolCallOutcome::is_error`), never a protocol-level
    /// interrupt: synthetic stubs for calls that never ran are not progress
    /// signals and must not be recorded here.
    pub(crate) fn record(&mut self, tc: &ToolCallDto, is_error: bool) {
        if !is_error {
            self.consecutive_failures = 0;
            self.last_key = None;
            return;
        }
        let key = failure_key(tc);
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.last_key = Some(key);
        if self.threshold > 0
            && self.consecutive_failures >= self.threshold
            && self.tripped.is_none()
        {
            if let Some(key) = self.last_key.clone() {
                self.tripped = Some((key, self.consecutive_failures));
            }
        }
    }

    /// The trip, once: the last failing target's key and how many consecutive
    /// failures it took.
    pub(crate) fn tripped(&self) -> Option<(&str, usize)> {
        self.tripped
            .as_ref()
            .map(|(key, count)| (key.as_str(), *count))
    }
}

/// Stable identity for a failed tool call: the tool plus the argument that
/// names its target, so "the same edit keeps failing" is distinguishable from
/// "several different edits failed once each".
pub(crate) fn failure_key(tc: &ToolCallDto) -> String {
    const TARGET_ARG_KEYS: &[&str] = &[
        "path", "file", "file_path", "target", "command", "query", "pattern", "job_id", "url",
        "name",
    ];
    for key in TARGET_ARG_KEYS {
        if let Some(value) = tc
            .arguments
            .get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return format!("{} {}={}", tc.name, key, clip_chars(value, 120));
        }
    }
    let raw = serde_json::to_string(&tc.arguments).unwrap_or_default();
    format!("{} args={}", tc.name, clip_chars(&raw, 120))
}

fn clip_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

/// Whether this turn's close left persisted state worth verifying.
///
/// A completed turn claims work; a turn closed by a loop breaker persisted its
/// failing tool results and may have left a half-done edit behind — both are
/// exactly what a verification receipt is for. A cancelled, timed-out or
/// hook-blocked turn claimed nothing, so it is not verified.
pub(crate) fn turn_leaves_verifiable_state(result: &AgentResult<String>) -> bool {
    matches!(result, Ok(_) | Err(AgentError::LoopBroken(_)))
}

/// The persisted tool message for one executed call: text only, by
/// construction (Faz D §4.2). Ephemeral images live solely in the
/// turn-local side table below and never enter `NewMessage`, so the
/// next turn rebuilds the message without pixels.
pub(crate) fn tool_result_message(
    bot_id: &str,
    tc: &ToolCallDto,
    outcome: &ToolCallOutcome,
) -> NewMessage {
    NewMessage {
        id: None,
        bot_id: bot_id.to_string(),
        role: MessageRole::Tool,
        content_text: outcome.text.clone(),
        tool_calls: Vec::new(),
        tool_call_id: Some(tc.id.clone()),
        token_count: estimate_tokens(&outcome.text),
        raw_artifact_path: None,
    }
}

/// Records one ephemeral image in the turn side table, deduped by
/// frame fingerprint (§4.2): the same frame is never sent twice in
/// one turn, even across different tool calls.
fn note_turn_image(
    table: &mut HashMap<String, ToolImageBlock>,
    seen: &mut HashSet<u64>,
    tool_call_id: &str,
    image: ToolImageBlock,
) {
    let mut bytes = image.mime.as_bytes().to_vec();
    bytes.extend_from_slice(image.data_base64.as_bytes());
    if !seen.insert(frame_fingerprint(&bytes)) {
        return;
    }
    table.entry(tool_call_id.to_string()).or_insert(image);
}

/// Attaches the turn's ephemeral images onto the matching tool
/// messages of the next request (§4.2). Messages rebuilt from the
/// store carry no images, so this only ever fills the entries the
/// side table holds for this turn; everything else is untouched.
fn attach_turn_images(messages: &mut [ChatMessage], table: &HashMap<String, ToolImageBlock>) {
    if table.is_empty() {
        return;
    }
    for msg in messages.iter_mut() {
        let Some(id) = msg.tool_call_id.as_deref() else {
            continue;
        };
        if let Some(image) = table.get(id) {
            msg.images = vec![image.clone()];
        }
    }
}

/// Hook-facing view of the request messages (ORTA #2): ephemeral image
/// pixels are stripped before `on_before_model` sees them, so a plugin
/// can never persist the 1 MiB base64 it was never supposed to hold
/// (§4.2 ephemeral). Only metadata crosses: per-image mime + base64
/// length, under `images_metadata` (the `images` key itself is removed).
fn hook_messages_view(messages: &[ChatMessage]) -> Vec<serde_json::Value> {
    messages
        .iter()
        .map(|msg| {
            let mut value = serde_json::to_value(msg).unwrap_or_else(|_| serde_json::json!({}));
            if let Some(object) = value.as_object_mut() {
                object.remove("images");
                if !msg.images.is_empty() {
                    object.insert(
                        "images_metadata".to_string(),
                        serde_json::json!(msg
                            .images
                            .iter()
                            .map(|image| json!({
                                "mime": image.mime,
                                "data_base64_len": image.data_base64.len(),
                            }))
                            .collect::<Vec<_>>()),
                    );
                }
            }
            value
        })
        .collect()
}

/// Restores turn images onto hook-`Modify`d messages that came back
/// without pixels (the hook only ever saw metadata): a plugin editing
/// text must not silently drop the frame, and pixels a plugin put
/// there itself are left alone.
fn restore_hook_images(messages: &mut [ChatMessage], table: &HashMap<String, ToolImageBlock>) {
    if table.is_empty() {
        return;
    }
    for msg in messages.iter_mut() {
        if !msg.images.is_empty() {
            continue;
        }
        let Some(id) = msg.tool_call_id.as_deref() else {
            continue;
        };
        if let Some(image) = table.get(id) {
            msg.images = vec![image.clone()];
        }
    }
}

/// Hard budget for the sequential `step_done` pre-check.
///
/// It runs between a mutating batch and the next planner call, so it is pure
/// added latency when it is slow: 200 ms is the ceiling after which the
/// answer is treated as "not done" and the planner starts. The pre-check and
/// the planner never overlap, so the prompt prefill is charged once.
const STEP_DONE_BUDGET: Duration = Duration::from_millis(200);

/// Character budget for the goal text handed to the pre-check.
///
/// The goal is one datum for a cheap closed-set decision, not a second
/// prompt: a pasted log or a long spec would inflate the request without
/// making the question easier. The cut is plain (no ellipsis marker), and
/// the text itself is never logged — callers may report its length only.
const STEP_DONE_GOAL_CHARS: usize = 400;

/// Character budget for the screen digest the pre-check sees.
const STEP_DONE_SCREEN_CHARS: usize = 1200;

/// The one question the pre-check asks.
const STEP_DONE_INSTRUCTIONS: &str =
    "Has the user's goal been reached? Answer yes only when the screen state below proves \
     it; answer no when anything the goal needs is still missing.";

/// The reading tools a batch may run before its mutations.
///
/// A closed list on purpose: builtin readers plus the computer-surface read
/// verdict. Anything else — an unknown MCP tool, a shell, a plugin, a
/// write — counts as a mutation, so an unknowable call can never jump ahead
/// of a write when the batch order is rearranged.
fn is_read_only_tool(tool_call: &ToolCallDto) -> bool {
    match kumo_proto::mcp_server_id_from_tool_name(&tool_call.name) {
        Some(server) => {
            (server.starts_with("computer-") || server.starts_with("browser-"))
                && super::policy::is_computer_read_tool(server, &tool_call.name)
        }
        None => matches!(
            tool_call.name.as_str(),
            "fs_read" | "fs_glob" | "fs_grep" | "recall_history"
        ),
    }
}

/// Whether this call is the one mutating semantic tool (`computer_act`).
fn is_semantic_mutation(tool_call: &ToolCallDto) -> bool {
    mcp_tool_segment_from_tool_name(&tool_call.name)
        .is_some_and(is_computer_semantic_mutation_tool)
}

/// A text digest of one observation for the `step_done` pre-check: element
/// roles and names only.
///
/// Values never enter it — a field's value can be a secret as easily as a
/// label — and the digest is bounded, so a deep tree cannot turn the cheap
/// question into a second prompt.
fn observation_digest(observation: &super::computer_gate::ObservationRecord) -> String {
    let mut out = String::new();
    if let (Some(pid), Some(window_id)) = (observation.pid, observation.window_id) {
        out.push_str(&format!("window pid={pid} id={window_id}\n"));
    }
    if observation.elements.is_empty() {
        out.push_str("(no elements in the last read)");
    }
    let mut written = out.chars().count();
    for element in &observation.elements {
        if written >= STEP_DONE_SCREEN_CHARS {
            break;
        }
        let name = element.name.as_deref().unwrap_or("");
        let line = format!("- {} {}\n", element.role, name);
        written += line.chars().count();
        out.push_str(&line);
    }
    out.chars().take(STEP_DONE_SCREEN_CHARS).collect()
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

        // Workspace verification receipt: scheduled only for a top-level turn
        // that left persisted state (completed, or closed by a loop breaker),
        // and only when the workspace opted in (`.kumo/verify.txt`). It runs on
        // a spawned task, so the answer the user is waiting for is never held
        // behind a test suite; the receipt is queued at the message tail of the
        // next request (ADR 0004: the system-prompt prefix stays untouched).
        self.schedule_verify_receipt(
            &ctx.bot_id,
            turn_leaves_verifiable_state(&result),
            ctx.delegation_depth,
        );

        result
    }

    async fn execute_turn_loop_inner(
        &self,
        mut ctx: TurnContext,
        initial_user_text: &str,
    ) -> AgentResult<String> {
        if is_external_provider(ctx.bot.provider) {
            return self
                .execute_external_turn(ctx, initial_user_text, false)
                .await;
        }

        // Measurement only (P0-A): every provider round-trip and every tool
        // dispatch is timed, and the totals leave as one machine-readable line
        // when this turn ends. Nothing here reads back into a decision.
        let mut timing = TurnTimingReporter::new(&ctx.bot_id, &ctx.turn_id);

        let mut prev_call_signature: Option<String> = None;
        let mut consecutive_identical: usize = 0;
        let max_iterations = self.inner.config.max_iterations.max(1);
        // Outcome-based breaker (companion to the identical-batch one below):
        // repeated *failing* results mean the model is retrying broken actions,
        // which the request signature cannot see when arguments drift. The
        // threshold comes from `AgentConfig` (env only as fallback) and is
        // clamped against the iteration budget so the two limits never
        // contradict each other.
        let non_progress_threshold = resolve_non_progress_threshold(
            self.inner.config.max_non_progress_failures,
            env_non_progress_threshold(),
            max_iterations,
        );
        let mut non_progress = NonProgressTracker::new(non_progress_threshold);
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
        // Streaming retry lock: set immediately before the first tool execution
        // of this turn and never cleared inside it. A retried request after a
        // tool ran could duplicate side effects that are already in the world.
        let any_tool_executed = Arc::new(AtomicBool::new(false));
        // Faz D §4.2 ephemeral side table: `tool_call_id -> image` for
        // this turn only. Dropped with the turn — never persisted, so
        // a later turn sees the text (and the post-state line) only.
        let mut turn_images: HashMap<String, ToolImageBlock> = HashMap::new();
        let mut seen_frame_fingerprints: HashSet<u64> = HashSet::new();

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
            if iteration == 0 {
                self.ensure_computer_bootstrapped(&ctx.bot_id, &mut ctx.bot)
                    .await;
            }

            // Deterministic instant commands (`AgentConfig::fast_intent`, on by
            // default): runs BEFORE the external-provider split so BOTH Native
            // and ACP/Copilot/Codex bots execute single-intent commands in ~1 ms
            // with 0 LLM calls. Anything not applicable falls through untouched
            // to either `execute_external_turn` or the Native model loop.
            if iteration == 0
                && ctx.delegation_depth == 0
                && !closing_turn
                && self.inner.config.fast_intent
                && !ctx.cancel.is_cancelled()
            {
                let fast_started = Instant::now();
                if let FastStep::Acted { reply, kind, .. } =
                    self.fast_step(&ctx, initial_user_text).await?
                {
                    // The instant command really executed a tool: arm the
                    // streaming retry lock even though this path closes the
                    // turn immediately. `NotApplicable` (the ordinary model
                    // turn) must never arm it, or a 429 on the first planner
                    // call would lose its only retry.
                    any_tool_executed.store(true, Ordering::SeqCst);
                    timing.add_tool_call(elapsed_ms(fast_started));
                    let assistant_msg = self
                        .inner
                        .db
                        .append_message(NewMessage {
                            id: None,
                            bot_id: ctx.bot_id.clone(),
                            role: MessageRole::Assistant,
                            content_text: reply.clone(),
                            tool_calls: Vec::new(),
                            tool_call_id: None,
                            token_count: estimate_tokens(&reply),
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
                    let turn_end_payload = serde_json::json!({
                        "bot_id": ctx.bot_id,
                        "turn_id": ctx.turn_id,
                        "response_text": reply,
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

                    tracing::debug!(
                        bot_id = %ctx.bot_id,
                        turn_id = %ctx.turn_id,
                        kind,
                        "fast intent closed the turn"
                    );
                    return Ok(reply);
                }
            }

            if is_external_provider(ctx.bot.provider) {
                // The route switched to an external rail mid-turn. The native
                // ModelProvider path cannot run it, so finish the turn on the
                // external runtime (which replays recent history into its
                // prompt) instead of failing provider resolution next step.
                return self
                    .execute_external_turn(ctx, initial_user_text, true)
                    .await;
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
            let mut built = self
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

            // Faz D §4.2: iliştirme store'dan kurulan mesajların üstüne,
            // yalnız bu turun yan tablosundaki kareler için yapılır.
            attach_turn_images(&mut built.messages, &turn_images);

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

            // on_before_model hook: metadata-only view — ephemeral
            // image pixels never cross into the plugin layer (§4.2).
            let before_payload = serde_json::json!({
                "bot_id": ctx.bot_id,
                "bot_id": ctx.bot.id,
                "turn_id": ctx.turn_id,
                "model": req.model,
                "messages": hook_messages_view(&req.messages),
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
                        if let Ok(mut msgs) =
                            serde_json::from_value::<Vec<ChatMessage>>(msgs_val.clone())
                        {
                            // The hook saw metadata only; put this
                            // turn's pixels back where it left none.
                            restore_hook_images(&mut msgs, &turn_images);
                            req.messages = msgs;
                        }
                    }
                }
            }

            // Stream completion from ModelProvider with instant cancellation support.
            // The timer wraps the provider round-trip (retries included) and stops
            // before the response is post-processed, so `model_ms` is model time.
            let model_started = Instant::now();
            let streamed = self
                .stream_with_retry(&ctx, &provider, &req, &any_tool_executed)
                .await;
            timing.add_model_ms(elapsed_ms(model_started));
            let mut acc = streamed?;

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
                return self
                    .close_turn_with_text(&ctx, assistant_text, &turn_usage)
                    .await;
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

            // Execute the batch: reads first, then mutations, each call still
            // strictly sequential.
            //
            // This is an ORDER change, not parallelism: one turn's mutable
            // state (events, timing, the non-progress tracker, the image
            // table) is not clone-safe for concurrent dispatch, so no two
            // calls run at the same time and the results are stored back at
            // their declared index. Reads simply go first: a read cannot
            // depend on a write that has not run yet (the model issued the
            // batch without seeing either result), so moving it earlier can
            // only make the batch's observation fresher. Unknown tools count
            // as mutations, so an unknowable call never jumps the queue.
            let mut order: Vec<usize> = (0..tool_calls.len()).collect();
            order.sort_by_key(|&index| u8::from(!is_read_only_tool(&tool_calls[index])));
            let mut slots: Vec<Option<NewMessage>> =
                (0..tool_calls.len()).map(|_| None).collect();
            let mut interrupted: Option<InterruptCause> = None;
            // Set when a mutating semantic call actually ran (not refused):
            // only that arms the `step_done` pre-check below.
            let mut semantic_mutation_executed = false;
            for &index in &order {
                let tc = &tool_calls[index];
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

                // Arm the streaming retry lock immediately before this call
                // executes: from here on a retried provider request could
                // duplicate a side effect that is already in the world.
                any_tool_executed.store(true, Ordering::SeqCst);

                // Timed per dispatch: the approval gate runs inside this call,
                // so approval waiting is included in `tool_ms` (the bench
                // separates it from the approval events' own timestamps).
                let tool_started = Instant::now();
                let tool_outcome = self.execute_single_tool_with_goal(&ctx, tc, None).await;
                timing.add_tool_call(elapsed_ms(tool_started));

                match tool_outcome {
                    Ok(outcome) => {
                        // Faz D §4.2: görsel yalnız yan tabloya girer;
                        // kalıcı mesaj metin özetini taşır.
                        for image in &outcome.images {
                            note_turn_image(
                                &mut turn_images,
                                &mut seen_frame_fingerprints,
                                &tc.id,
                                image.clone(),
                            );
                        }
                        let message = tool_result_message(&ctx.bot_id, tc, &outcome);
                        let output = message.content_text.clone();
                        let is_error = outcome.is_error;
                        // Only real outcomes count: a failure here is the
                        // tool's own report, and a success is progress.
                        non_progress.record(tc, is_error);
                        if !is_error && is_semantic_mutation(tc) {
                            semantic_mutation_executed = true;
                        }
                        slots[index] = Some(message);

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

            // Back into declaration order, with a stub for every call that
            // never produced a real result. The stub text is the one
            // `complete_tool_results` writes, so a reordered batch still
            // yields exactly one row per declared `tool_call_id`.
            let tool_results: Vec<NewMessage> = match &interrupted {
                None => slots.into_iter().flatten().collect(),
                Some(cause) => {
                    let stubs =
                        self.complete_tool_results(&ctx, &tool_calls, Vec::new(), Some(cause));
                    slots
                        .into_iter()
                        .zip(stubs)
                        .map(|(slot, stub)| slot.unwrap_or(stub))
                        .collect()
                }
            };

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

            // Non-progress trip is checked *after* the batch transaction, so
            // every call in it already has a real result: the history stays
            // structurally valid without a synthetic stub, and the model reads
            // its own last error before the turn closes.
            if let Some((key, count)) = non_progress.tripped() {
                let err_msg = format!(
                    "non-progress loop breaker tripped: {count} consecutive failing tool results with no successful result in between (last failure: `{key}`)"
                );
                self.push_system_update(
                    &ctx.bot_id,
                    format!(
                        "<system-update type=\"loop_breaker\">\nturn closed after {count} consecutive failing results with nothing succeeding in between (last failure on `{key}`). Do not repeat that call unchanged: read the last error, change the target or the approach, or ask the user. A new turn starts from the persisted results above.\n</system-update>"
                    ),
                );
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

            // Sequential `step_done` pre-check: after a batch that really
            // executed the mutating semantic tool, and BEFORE the next
            // planner call starts, one cheap predicate asks whether the user's
            // goal has been reached. A confident "yes" closes the turn with a
            // single persisted assistant message (no extra tool rows, no
            // planner call); anything else — no decider, no goal, a timeout,
            // an unavailable backend, a "no" — falls through to the normal
            // loop. The two never run concurrently, so the planner's prefill
            // is never paid twice.
            if semantic_mutation_executed && !closing_turn {
                if let Some(reply) = self
                    .step_done_precheck(&ctx, initial_user_text, &turn_usage)
                    .await?
                {
                    return Ok(reply);
                }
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

    /// One cheap "has the goal been reached?" predicate, asked **after** a
    /// batch that executed the mutating semantic tool and **before** the next
    /// planner call.
    ///
    /// Sequential on purpose: the planner and the pre-check never overlap, so
    /// the prompt prefill is charged once. Three gates decide whether it runs
    /// at all — a wired decider, a known goal (the turn's own request text),
    /// and a live turn. A hard [`STEP_DONE_BUDGET`] bounds the question, and
    /// every other outcome (timeout, unavailable backend, transport failure,
    /// an answer below the backend's own threshold, or a plain "no") returns
    /// `None`, which means "continue the normal loop". The arm can therefore
    /// shorten a turn and never steer one: no plan, no tool call and no
    /// approval decision is ever taken from it.
    ///
    /// On a confident "yes" the turn closes through
    /// [`Self::close_turn_with_text`] — one persisted assistant message, no
    /// extra tool rows — so the history stays structurally valid for the next
    /// request.
    async fn step_done_precheck(
        &self,
        ctx: &TurnContext,
        goal: &str,
        turn_usage: &TurnUsage,
    ) -> AgentResult<Option<String>> {
        let decider = self.decider_for_bot(&ctx.bot_id);
        let goal = goal.trim();
        if goal.is_empty() || ctx.cancel.is_cancelled() {
            return Ok(None);
        }
        let screen = self
            .computer_control()
            .and_then(|control| control.observation(&ctx.bot_id))
            .as_ref()
            .map(observation_digest)
            .unwrap_or_else(|| "(no observation recorded)".to_string());
        let input = format!(
            "goal: {}\ncurrent screen:\n{screen}",
            clip_chars(goal, STEP_DONE_GOAL_CHARS)
        );
        let question = kumo_computer::decider::PredicateQuestion {
            id: "step_done".to_string(),
            instructions: STEP_DONE_INSTRUCTIONS.to_string(),
            input,
        };
        // The confidence gate belongs to the backend (`DeciderBackend::threshold`):
        // an answer below it comes back as `BelowThreshold`, never as `true`.
        // Only a clean `Ok(true)` inside the budget closes the turn.
        let reached =
            match tokio::time::timeout(STEP_DONE_BUDGET, decider.predicate(&question)).await {
                Ok(Ok(true)) => true,
                Ok(Ok(false)) | Ok(Err(_)) | Err(_) => false,
            };
        if !reached {
            return Ok(None);
        }
        tracing::debug!(
            bot_id = %ctx.bot_id,
            turn_id = %ctx.turn_id,
            decider = decider.name(),
            "step_done pre-check closed the turn"
        );
        // The reply names its own evidence — a decider said "yes" from the
        // current screen, not the model — and echoes no screen text.
        let reply = format!(
            "Goal reached: the step_done pre-check answered yes from the current screen \
             (decider: {}). No further action was taken.",
            decider.name()
        );
        Ok(Some(
            self.close_turn_with_text(ctx, reply, turn_usage).await?,
        ))
    }

    /// Closes a turn with one persisted assistant message: store row, quota
    /// snapshot, `on_turn_end` hook and the `TurnCompleted` event, exactly as a
    /// model-authored final answer produces them — minus the model call.
    ///
    /// Shared by the no-tool-call path and the `step_done` pre-check so both
    /// close a turn the same way (one assistant row, no extra tool rows).
    async fn close_turn_with_text(
        &self,
        ctx: &TurnContext,
        text: String,
        turn_usage: &TurnUsage,
    ) -> AgentResult<String> {
        let assistant_msg = self
            .inner
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: ctx.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: text.clone(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: estimate_tokens(&text),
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
        let turn_end_payload = serde_json::json!({
            "bot_id": ctx.bot_id,
            "bot_id": ctx.bot.id,
            "turn_id": ctx.turn_id,
            "response_text": text,
            "assistant_message": assistant_msg,
            "usage": turn_usage_json(turn_usage),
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
                usage: turn_completed_usage(turn_usage),
            },
        )
        .await;

        Ok(text)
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
pub(crate) mod tests {
    use super::*;
    use crate::AgentConfig;
    use kumo_provider::{NormalizedUsage, ToolCallOutcome, ToolImageBlock};
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;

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

    fn frame_image(data_base64: &str) -> ToolImageBlock {
        ToolImageBlock {
            mime: "image/png".into(),
            data_base64: data_base64.into(),
        }
    }

    fn tool_call(id: &str) -> ToolCallDto {
        ToolCallDto {
            id: id.into(),
            name: "mcp__computer-ccddeeff__get_desktop_state".into(),
            arguments: serde_json::json!({}),
        }
    }

    #[test]
    fn multi_part_tool_message_carries_text_and_image() {
        // Faz D §4.2: yan tablodaki görsel, bir sonraki isteğin tool
        // mesajına metinle birlikte (çok parçalı) iliştirilir.
        let mut table = HashMap::new();
        let mut seen = HashSet::new();
        note_turn_image(&mut table, &mut seen, "c1", frame_image("aW1nLWZyYW1l"));
        let mut messages = vec![
            ChatMessage::tool_result("c1", "desktop tree"),
            ChatMessage::tool_result("other", "plain"),
        ];
        attach_turn_images(&mut messages, &table);
        assert_eq!(messages[0].content, "desktop tree");
        assert_eq!(messages[0].images.len(), 1);
        assert_eq!(messages[0].images[0].data_base64, "aW1nLWZyYW1l");
        assert_eq!(messages[0].images[0].mime, "image/png");
        // Eşleşmeyen mesaj metin yolu olarak kalır.
        assert_eq!(messages[1].content, "plain");
        assert!(messages[1].images.is_empty());
    }

    #[test]
    fn text_path_unchanged_when_no_turn_images() {
        // Yan tablo boşken iliştirme hiçbir şeyi değiştirmez (eski
        // metin yolu regresyonsuz).
        let messages = vec![ChatMessage::tool_result("c1", "tree")];
        let mut messages = messages;
        attach_turn_images(&mut messages, &HashMap::new());
        assert_eq!(messages[0].content, "tree");
        assert!(messages[0].images.is_empty());
    }

    #[test]
    fn images_never_persisted_to_store_message() {
        // Faz D §4.2 ephemeral kuralı: kalıcı NewMessage yalnız metni
        // taşır; piksel verisi metne de sızmaz.
        let outcome = ToolCallOutcome {
            text: "clicked\npost-state: unverified (no visible change)".into(),
            is_error: false,
            images: vec![frame_image("U0VDUkVUX0J5VEVT")],
        };
        let message = tool_result_message("bot_1", &tool_call("c1"), &outcome);
        assert_eq!(message.role, MessageRole::Tool);
        assert_eq!(message.tool_call_id.as_deref(), Some("c1"));
        assert_eq!(
            message.content_text,
            "clicked\npost-state: unverified (no visible change)"
        );
        assert!(
            !message.content_text.contains("U0VDUkVUX0J5VEVT"),
            "image bytes must never reach the persisted text"
        );
    }

    #[test]
    fn same_frame_fingerprint_not_sent_twice() {
        // Faz D §4.2 dedupe: aynı kare ikinci kez tabloya girmez;
        // farklı kare girer.
        let mut table = HashMap::new();
        let mut seen = HashSet::new();
        note_turn_image(&mut table, &mut seen, "c1", frame_image("aW1nLWEtYnl0ZXM="));
        note_turn_image(&mut table, &mut seen, "c2", frame_image("aW1nLWEtYnl0ZXM="));
        assert_eq!(table.len(), 1);
        assert!(table.contains_key("c1"));
        note_turn_image(&mut table, &mut seen, "c3", frame_image("aW1nLWItYnl0ZXM="));
        assert_eq!(table.len(), 2);

        let mut messages = vec![
            ChatMessage::tool_result("c2", "same frame again"),
            ChatMessage::tool_result("c3", "new frame"),
        ];
        attach_turn_images(&mut messages, &table);
        assert!(
            messages[0].images.is_empty(),
            "the duplicate frame is not attached again"
        );
        assert_eq!(messages[1].images.len(), 1);
    }

    #[test]
    fn hook_messages_view_strips_pixels_but_keeps_metadata() {
        // ORTA #2: `on_before_model` payload'ı piksel taşımaz; yalnız
        // adet/boyut metadata'sı gider ve asıl mesajlar dokunulmaz.
        let messages = vec![
            ChatMessage::tool_result_with_images(
                "c1",
                "desktop tree",
                vec![frame_image("U0VDUkVUX0J5VEVT")],
            ),
            ChatMessage::tool_result("c2", "plain"),
        ];
        let view = hook_messages_view(&messages);
        let serialized = serde_json::to_string(&view).unwrap();
        assert!(
            !serialized.contains("U0VDUkVUX0J5VEVT"),
            "hook payload must never carry pixels: {serialized}"
        );
        assert!(view[0].get("images").is_none(), "images key stripped");
        assert_eq!(
            view[0]["images_metadata"],
            serde_json::json!([{ "mime": "image/png", "data_base64_len": 16 }])
        );
        assert!(view[1].get("images_metadata").is_none());
        assert_eq!(view[0]["content"], "desktop tree");
        // Asıl istek mesajları pikselini korur (model hâlâ görecek).
        assert_eq!(messages[0].images.len(), 1);
        assert_eq!(messages[0].images[0].data_base64, "U0VDUkVUX0J5VEVT");
    }

    #[test]
    fn hook_modify_round_trip_restores_turn_images() {
        // Plugin metadata-only mesajları aynen geri gönderirse (Modify
        // yankısı) kare düşmesin; plugin'in kendi koyduğu görsel de
        // üzerine yazılmasın.
        let secret = "U0VDUkVUX0J5VEVT";
        let mut table = HashMap::new();
        let mut seen = HashSet::new();
        note_turn_image(&mut table, &mut seen, "c1", frame_image(secret));
        let messages = vec![ChatMessage::tool_result_with_images(
            "c1",
            "desktop tree",
            vec![frame_image(secret)],
        )];
        let mut decoded: Vec<ChatMessage> =
            serde_json::from_value(serde_json::json!(hook_messages_view(&messages))).unwrap();
        assert!(decoded[0].images.is_empty(), "hook view carries no pixels");
        restore_hook_images(&mut decoded, &table);
        assert_eq!(decoded[0].images.len(), 1);
        assert_eq!(decoded[0].images[0].data_base64, secret);

        decoded[0].images = vec![frame_image("cGx1Z2luLWltYWdl")];
        restore_hook_images(&mut decoded, &table);
        assert_eq!(
            decoded[0].images[0].data_base64, "cGx1Z2luLWltYWdl",
            "plugin-supplied images are not overwritten"
        );
    }

    // ---- non-progress loop breaker -------------------------------------

    fn call_on(name: &str, key: &str, value: &str) -> ToolCallDto {
        ToolCallDto {
            id: format!("call_{key}"),
            name: name.to_string(),
            arguments: serde_json::json!({ key: value }),
        }
    }

    #[test]
    fn non_progress_breaker_trips_after_threshold_failures_on_one_target() {
        // Positive: the same failing edit three times closes the turn.
        let mut tracker = NonProgressTracker::new(DEFAULT_MAX_NON_PROGRESS_FAILURES);
        let call = call_on("fs_edit", "path", "src/lib.rs");
        tracker.record(&call, true);
        tracker.record(&call, true);
        assert!(tracker.tripped().is_none(), "two failures are not a loop");
        tracker.record(&call, true);
        let (key, count) = tracker.tripped().expect("third failure trips");
        assert_eq!(count, 3);
        assert!(key.contains("fs_edit"), "key names the tool: {key}");
        assert!(key.contains("src/lib.rs"), "key names the target: {key}");
    }

    #[test]
    fn non_progress_breaker_never_trips_when_a_success_separates_the_failures() {
        // Reverse: any successful result is progress and resets the counter,
        // so fail -> success -> fail -> fail never reaches the threshold even
        // though three failures happened in the turn.
        let mut tracker = NonProgressTracker::new(DEFAULT_MAX_NON_PROGRESS_FAILURES);
        let failing = call_on("fs_edit", "path", "src/main.rs");
        let succeeding = call_on("fs_read", "path", "src/lib.rs");
        tracker.record(&failing, true);
        tracker.record(&failing, true);
        tracker.record(&succeeding, false);
        tracker.record(&failing, true);
        tracker.record(&failing, true);
        assert!(tracker.tripped().is_none(), "a success breaks the run");
    }

    #[test]
    fn non_progress_counts_consecutive_failures_across_different_targets() {
        // Positive: three dead calls in a row with nothing working is the
        // stuck state, even when the model keeps changing the target.
        let mut tracker = NonProgressTracker::new(DEFAULT_MAX_NON_PROGRESS_FAILURES);
        for path in ["a.rs", "b.rs", "c.rs"] {
            tracker.record(&call_on("fs_edit", "path", path), true);
        }
        let (key, count) = tracker.tripped().expect("serial failures trip");
        assert_eq!(count, 3);
        assert!(key.contains("c.rs"), "the last failure is named: {key}");
    }

    #[test]
    fn non_progress_threshold_stays_inside_the_iteration_budget() {
        // A threshold of 1 would close the turn on a single transient failure;
        // one above max_iterations could never be reached before the step limit.
        assert_eq!(effective_non_progress_threshold(0, 25), 2);
        assert_eq!(effective_non_progress_threshold(1, 25), 2);
        assert_eq!(
            effective_non_progress_threshold(DEFAULT_MAX_NON_PROGRESS_FAILURES, 25),
            DEFAULT_MAX_NON_PROGRESS_FAILURES
        );
        assert_eq!(effective_non_progress_threshold(9, 5), 5);
        assert_eq!(effective_non_progress_threshold(3, 1), 2);
    }

    #[test]
    fn non_progress_threshold_prefers_config_over_the_environment() {
        // `AgentConfig::max_non_progress_failures` wins; the env var is only
        // the fallback, and the constant the last resort.
        assert_eq!(resolve_non_progress_threshold(Some(10), Some(3), 25), 10);
        assert_eq!(resolve_non_progress_threshold(Some(3), None, 25), 3);
        assert_eq!(resolve_non_progress_threshold(None, Some(4), 25), 4);
        assert_eq!(
            resolve_non_progress_threshold(None, None, 25),
            DEFAULT_MAX_NON_PROGRESS_FAILURES
        );
        // The iteration budget still caps a config that asks for more steps
        // than the loop can run.
        assert_eq!(resolve_non_progress_threshold(Some(40), None, 25), 25);
    }

    #[test]
    fn loop_breaker_closures_are_verifiable_turns() {
        // A breaker-closed turn persisted its failing results and may have left
        // a half-done edit: it is exactly what a receipt is for. Cancellation
        // and timeouts claimed nothing, so they are not verified.
        assert!(turn_leaves_verifiable_state(&Ok("done".to_string())));
        assert!(turn_leaves_verifiable_state(&Err(AgentError::LoopBroken(
            "non-progress".into()
        ))));
        assert!(!turn_leaves_verifiable_state(&Err(AgentError::Cancelled(
            "turn_1".into()
        ))));
        assert!(!turn_leaves_verifiable_state(&Err(
            AgentError::TurnTimeout("late".into())
        )));
    }

    #[test]
    fn failure_key_prefers_the_named_target_and_falls_back_to_arguments() {
        // A shell call is identified by its command; an MCP call with no
        // known target argument still gets a stable, bounded key.
        let shell = call_on("shell_exec", "command", "cargo test -p kumo-agent");
        assert!(failure_key(&shell).starts_with("shell_exec command="));

        let opaque = ToolCallDto {
            id: "c_opaque".into(),
            name: "mcp__server__tool".into(),
            arguments: serde_json::json!({ "alpha": 1, "beta": "two" }),
        };
        let key = failure_key(&opaque);
        assert!(key.starts_with("mcp__server__tool args="), "got {key}");
        assert!(
            key.chars().count() <= "mcp__server__tool args=".chars().count() + 120,
            "the key stays bounded so it cannot flood the context"
        );

        let long = call_on("fs_edit", "path", &"x".repeat(400));
        assert!(failure_key(&long).chars().count() <= "fs_edit path=".chars().count() + 120);
    }

    #[test]
    fn turn_timing_accumulates_and_saturates() {
        // Measurement must never panic, even on an absurd elapsed value: the
        // saturating adds are what keep a pathological clock from aborting an
        // otherwise healthy turn.
        let mut timing = TurnTimingReporter::new("bot_1", "turn_1");
        timing.add_model_ms(1200);
        timing.add_model_ms(u64::MAX);
        timing.add_tool_call(300);
        timing.add_tool_call(u64::MAX);
        let totals = timing.totals();
        assert_eq!(totals.model_ms, u64::MAX);
        assert_eq!(totals.tool_ms, u64::MAX);
        assert_eq!(totals.tool_calls, 2, "every dispatch is counted");
    }

    // ---- live turns: the breaker and its reset are actually wired ----------

    /// Minimal agent harness for the two turn-level tests below.
    ///
    /// It mirrors the shared test env's construction (in-memory store, temp
    /// workspace, one primary bot) because the turn loop needs a real agent.
    /// `pub(crate)` so the receipt tests in `verify` can drive the same
    /// harness instead of duplicating it.
    pub(crate) struct LoopEnv {
        pub(crate) dir: PathBuf,
        pub(crate) workspace: PathBuf,
        pub(crate) agent: AgentLoop,
        pub(crate) bot_id: String,
    }

    impl Drop for LoopEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl LoopEnv {
        pub(crate) async fn new(label: &str, config: AgentConfig) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "kumo_loop_{label}_{}",
                uuid::Uuid::new_v4().simple()
            ));
            let workspace = dir.join("workspace");
            let plugins_dir = dir.join("plugins");
            std::fs::create_dir_all(&workspace).expect("workspace dir");
            std::fs::create_dir_all(&plugins_dir).expect("plugins dir");

            let db = kumo_store::Db::open_in_memory().expect("in-memory db");
            let vault = kumo_security::Vault::open(dir.join("vault.json"), Some("loop-test-key"))
                .expect("vault");
            let (event_tx, _rx) = tokio::sync::broadcast::channel(128);
            let gate = kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
            let plugins = kumo_hooks::PluginManager::new(
                &plugins_dir,
                db.clone(),
                vault.clone(),
                gate.clone(),
                event_tx.clone(),
            );
            let memory = kumo_memory::MemoryEngine::new(
                db.clone(),
                plugins.clone(),
                event_tx.clone(),
                kumo_memory::MemoryConfig::default(),
            );
            let bots = kumo_bots::BotManager::new(db.clone(), event_tx.clone());
            let bot = bots
                .create_bot(kumo_proto::CreateBotRequest {
                    name: "Loop Probe".into(),
                    role: Some(kumo_proto::BotRole::Primary),
                    provider: kumo_proto::ProviderKind::OpenAiCompat,
                    model: "test-default".into(),
                    base_url: Some("http://localhost:11434/v1".into()),
                    provider_config: None,
                    system_prompt: "You are a loop-probe bot for tests.".to_string(),
                    is_primary: Some(true),
                    enabled_plugins: Some(Vec::new()),
                    max_delegation_depth: Some(3),
                    appearance: None,
                    computer: None,
                })
                .await
                .expect("bot");
            let bot_id = bot.id.clone();
            let agent = AgentLoop::new(
                db,
                vault,
                gate,
                plugins,
                memory,
                bots,
                event_tx,
                workspace.clone(),
                config,
            );
            Self {
                dir,
                workspace,
                agent,
                bot_id,
            }
        }
    }

    #[tokio::test]
    async fn non_progress_breaker_closes_a_real_turn_after_three_failing_calls() {
        use kumo_provider::{MockProvider, MockTurn};
        let env = LoopEnv::new("non_progress", AgentConfig::default()).await;
        let mock = MockProvider::from_turns([
            MockTurn::tool_call("c1", "fs_read", serde_json::json!({ "path": "missing-a.txt" })),
            MockTurn::tool_call("c2", "fs_read", serde_json::json!({ "path": "missing-b.txt" })),
            MockTurn::tool_call("c3", "fs_read", serde_json::json!({ "path": "missing-c.txt" })),
        ]);
        env.agent
            .register_provider(&env.bot_id, std::sync::Arc::new(mock));

        let err = env
            .agent
            .run_turn(&env.bot_id, "read three missing files")
            .await
            .expect_err("three serial failures must close the turn");
        match &err {
            AgentError::LoopBroken(msg) => {
                assert!(msg.contains("non-progress"), "got {msg}");
                assert!(
                    msg.contains("missing-c.txt"),
                    "the last failing target is named: {msg}"
                );
            }
            other => panic!("unexpected error: {other:?}"),
        }

        let queued = env.agent.drain_system_updates(&env.bot_id);
        assert!(
            queued
                .iter()
                .any(|update| update.contains("type=\"loop_breaker\"")),
            "the model must be told why the turn closed: {queued:?}"
        );
    }

    #[tokio::test]
    async fn a_successful_call_keeps_a_real_turn_open_between_failures() {
        use kumo_provider::{MockProvider, MockTurn};
        let env = LoopEnv::new("progress", AgentConfig::default()).await;
        std::fs::write(env.workspace.join("present.txt"), "readable").expect("fixture file");
        let mock = MockProvider::from_turns([
            MockTurn::tool_call("c1", "fs_read", serde_json::json!({ "path": "missing-a.txt" })),
            MockTurn::tool_call("c2", "fs_read", serde_json::json!({ "path": "present.txt" })),
            MockTurn::tool_call("c3", "fs_read", serde_json::json!({ "path": "missing-b.txt" })),
            MockTurn::tool_call("c4", "fs_read", serde_json::json!({ "path": "missing-c.txt" })),
        ]);
        env.agent
            .register_provider(&env.bot_id, std::sync::Arc::new(mock));

        let result = env.agent.run_turn(&env.bot_id, "read, then read again").await;
        assert!(
            result.is_ok(),
            "fail -> success -> fail -> fail is progress, not a loop: {result:?}"
        );
        let queued = env.agent.drain_system_updates(&env.bot_id);
        assert!(
            !queued
                .iter()
                .any(|update| update.contains("type=\"loop_breaker\"")),
            "no loop break may be claimed: {queued:?}"
        );
    }

    /// Answers the semantic batch and the gate's post-read with a plain text
    /// payload: the gate's own classification stays `Unverified`, which is
    /// enough for "the batch really executed".
    struct SemanticTools;

    #[async_trait::async_trait]
    impl kumo_provider::ExternalToolProvider for SemanticTools {
        async fn list_tools(&self) -> Vec<kumo_provider::ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(
            &self,
            _name: &str,
            _arguments: serde_json::Value,
        ) -> anyhow::Result<String> {
            Ok("action executed".to_string())
        }
    }

    /// A decider that always answers "the goal is reached".
    struct AlwaysDone;

    #[async_trait::async_trait]
    impl kumo_computer::decider::DeciderBackend for AlwaysDone {
        fn name(&self) -> &'static str {
            "always_done"
        }

        async fn predicate(
            &self,
            _question: &kumo_computer::decider::PredicateQuestion,
        ) -> Result<bool, kumo_computer::decider::DecisionFailure> {
            Ok(true)
        }

        async fn choose(
            &self,
            _question: &kumo_computer::decider::ChoiceQuestion,
        ) -> Result<String, kumo_computer::decider::DecisionFailure> {
            Err(kumo_computer::decider::DecisionFailure::Unavailable)
        }

        async fn score(
            &self,
            _question: &kumo_computer::decider::ScoreQuestion,
        ) -> Result<f32, kumo_computer::decider::DecisionFailure> {
            Err(kumo_computer::decider::DecisionFailure::Unavailable)
        }
    }

    /// First request: one `computer_act` call. Every later request: a
    /// transient (retryable) 429.
    struct ToolThenRateLimited {
        calls: Arc<std::sync::Mutex<usize>>,
    }

    #[async_trait::async_trait]
    impl kumo_provider::ModelProvider for ToolThenRateLimited {
        fn kind(&self) -> kumo_proto::ProviderKind {
            kumo_proto::ProviderKind::OpenAiCompat
        }

        fn name(&self) -> &str {
            "tool_then_429"
        }

        async fn stream_chat(
            &self,
            _req: kumo_provider::ProviderRequest,
            tx: tokio::sync::mpsc::Sender<kumo_provider::ProviderStreamChunk>,
        ) -> kumo_provider::ProviderResult<()> {
            let attempt = {
                let mut calls = self.calls.lock().unwrap();
                *calls += 1;
                *calls
            };
            if attempt > 1 {
                return Err(kumo_provider::ProviderError::RateLimited {
                    status: 429,
                    message: "slow down".into(),
                    retry_after: None,
                });
            }
            for chunk in kumo_provider::MockTurn::tool_call(
                "c1",
                "mcp__computer-p1__computer_act",
                serde_json::json!({ "steps": [{ "verb": "click", "target": "snap:0" }] }),
            )
            .chunks
            {
                if tx.send(chunk).await.is_err() {
                    return Err(kumo_provider::ProviderError::ChannelClosed);
                }
            }
            Ok(())
        }
    }

    /// A turn context whose bot may drive the computer surface.
    async fn computer_ctx(env: &LoopEnv, turn_id: &str) -> TurnContext {
        let mut bot = env
            .agent
            .inner
            .db
            .get_bot(&env.bot_id)
            .await
            .expect("bot readable")
            .expect("bot exists");
        bot.computer = kumo_proto::ComputerConfig {
            mode: kumo_proto::ComputerMode::Computer,
            permission_level: kumo_proto::ComputerPermissionLevel::Open,
            mcp_servers: vec!["computer-p1".to_string()],
            ..Default::default()
        };
        TurnContext {
            bot_id: env.bot_id.clone(),
            bot,
            turn_id: turn_id.to_string(),
            delegation_depth: 0,
            cancel: crate::CancelToken::default(),
            route_switches: Arc::new(std::sync::Mutex::new(0)),
        }
    }

    /// Wires the semantic surface: an answering provider plus the one shared
    /// computer-control lock the gate consumes.
    fn wire_semantic_surface(agent: &AgentLoop) {
        agent.set_external_tools(Arc::new(SemanticTools));
        agent.set_computer_control(Arc::new(crate::computer_gate::SharedComputerControl::new(
            Arc::new(kumo_security::ComputerControl::new()),
        )));
    }

    #[tokio::test]
    async fn step_done_precheck_closes_the_turn_with_a_confident_decider() {
        // One mutating semantic batch, then a decider that answers "reached":
        // the turn must close with a persisted assistant message and never
        // pay for a second planner call.
        let env = LoopEnv::new("precheck_done", AgentConfig::default()).await;
        wire_semantic_surface(&env.agent);
        env.agent.set_decider(Some(Arc::new(AlwaysDone)));
        let mock = Arc::new(kumo_provider::MockProvider::from_turns([
            kumo_provider::MockTurn::tool_call(
                "c1",
                "mcp__computer-p1__computer_act",
                serde_json::json!({ "steps": [{ "verb": "click", "target": "snap:0" }] }),
            ),
            kumo_provider::MockTurn::text("planner ran"),
        ]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        let ctx = computer_ctx(&env, "turn_precheck").await;
        let reply = env
            .agent
            .execute_turn_loop(ctx, "add 2+2 in the calculator")
            .await
            .expect("the turn must close cleanly");
        assert!(
            reply.contains("step_done") && reply.contains("always_done"),
            "the reply names its own evidence: {reply}"
        );
        assert_eq!(
            mock.recorded_requests().len(),
            1,
            "only the tool-call request was paid for: the planner never ran again"
        );

        let messages = env.agent.inner.db.list_messages(&env.bot_id).await.unwrap();
        let closing = messages
            .iter()
            .filter(|message| {
                message.role == MessageRole::Assistant && message.tool_calls.is_empty()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            closing.len(),
            1,
            "exactly one plain assistant row: the pre-check's closing message"
        );
        assert!(closing[0].content_text.contains("step_done"));
        let tool_declaring = messages
            .iter()
            .filter(|message| {
                message.role == MessageRole::Assistant && !message.tool_calls.is_empty()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            tool_declaring.len(),
            1,
            "only the executed batch's own assistant row declares tool calls"
        );
    }

    #[tokio::test]
    async fn step_done_precheck_falls_through_without_a_decider() {
        // Same turn, no decider wired: the pre-check must not run at all and
        // the planner continues normally (the second scripted turn answers).
        let env = LoopEnv::new("precheck_absent", AgentConfig::default()).await;
        wire_semantic_surface(&env.agent);
        let mock = Arc::new(kumo_provider::MockProvider::from_turns([
            kumo_provider::MockTurn::tool_call(
                "c1",
                "mcp__computer-p1__computer_act",
                serde_json::json!({ "steps": [{ "verb": "click", "target": "snap:0" }] }),
            ),
            kumo_provider::MockTurn::text("planner ran"),
        ]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        let ctx = computer_ctx(&env, "turn_precheck_absent").await;
        let reply = env
            .agent
            .execute_turn_loop(ctx, "add 2+2 in the calculator")
            .await
            .expect("the turn must close cleanly");
        assert_eq!(
            reply, "planner ran",
            "without a decider the ordinary loop answers the turn"
        );
        assert_eq!(
            mock.recorded_requests().len(),
            2,
            "the planner really ran again (one tool call, one answer)"
        );
        let messages = env.agent.inner.db.list_messages(&env.bot_id).await.unwrap();
        assert!(
            messages
                .iter()
                .any(|message| message.role == MessageRole::Tool),
            "the batch's result row is persisted: {messages:?}"
        );
    }

    #[tokio::test]
    async fn a_retryable_failure_after_a_tool_executed_is_not_retried() {
        // The first request runs a tool; the second hits a 429. Retrying that
        // request could duplicate side effects already in the world, so the
        // failure is surfaced instead. (The no-tool case — where the retry is
        // still spent — is pinned by
        // `tests::rate_limited_request_is_retried_and_the_turn_succeeds`.)
        let env = LoopEnv::new("retry_lock", AgentConfig::default()).await;
        wire_semantic_surface(&env.agent);
        let calls = Arc::new(std::sync::Mutex::new(0usize));
        let provider = Arc::new(ToolThenRateLimited {
            calls: calls.clone(),
        });
        env.agent.register_provider(&env.bot_id, provider);

        let ctx = computer_ctx(&env, "turn_retry_lock").await;
        let err = env
            .agent
            .execute_turn_loop(ctx, "open the calculator")
            .await
            .expect_err("the 429 after a tool ran must surface");
        assert!(
            matches!(err, AgentError::Provider(_)),
            "the provider error travels unchanged: {err:?}"
        );
        assert_eq!(
            *calls.lock().unwrap(),
            2,
            "exactly one tool turn and one refused-retry attempt"
        );
    }

    #[tokio::test]
    async fn decider_for_bot_isolates_per_bot_overrides_and_falls_back() {
        let env = LoopEnv::new("decider_per_bot", AgentConfig::default()).await;
        assert_eq!(
            env.agent.decider_for_bot(&env.bot_id).name(),
            "local_heuristic"
        );

        env.agent.set_decider(Some(Arc::new(AlwaysDone)));
        assert_eq!(env.agent.decider_for_bot(&env.bot_id).name(), "always_done");
        assert_eq!(env.agent.decider_for_bot("other_bot").name(), "always_done");

        env.agent.set_decider(None);
        env.agent
            .set_decider_for_bot(&env.bot_id, Some(Arc::new(AlwaysDone)));
        assert_eq!(env.agent.decider_for_bot(&env.bot_id).name(), "always_done");
        assert_eq!(
            env.agent.decider_for_bot("other_bot").name(),
            "local_heuristic"
        );

        env.agent.set_decider_for_bot(&env.bot_id, None);
        assert_eq!(
            env.agent.decider_for_bot(&env.bot_id).name(),
            "local_heuristic"
        );
    }
}
