//! Official 'codex app-server' stdio runner (ADR 0006 exception to the
//! MCP/ACP-only gate in decision 0002): spawn the user's own Codex binary
//! with '--listen stdio://', drive one thread/turn over NDJSON JSON-RPC,
//! and translate notifications into ExternalAgentEvent. One child process
//! per turn (no cross-turn process/thread reuse in this first version).
//!
//! ADR 0006 conditions honoured here: the user runs 'codex login'
//! themselves; KumoBot never reads ~/.codex/auth.json, never copies a
//! token, never writes a credential to the Vault (see client.rs).

mod client;
mod events;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use kumo_proto::{BotProfile, ProviderModelInfo, ProviderTestResponse};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tracing::warn;

use crate::{ExternalAgentEvent, ExternalError, ExternalResult};
use client::{codex_binary, CodexAppServerClient, CodexClientHandle, CODEX_TURN_TIMEOUT};
use events::{
    completed_agent_text, delta_text, map_notification, parse_codex_models, parse_next_cursor,
};

/// The bot model string the runtime must be asked for, or None for the
/// runtime default (auto/default are runtime-managed, not model ids).
/// Mirrors the Copilot manager helper.
fn requested_model(bot: &BotProfile) -> Option<String> {
    let model = bot.model.trim();
    if model.is_empty()
        || model.eq_ignore_ascii_case("auto")
        || model.eq_ignore_ascii_case("default")
    {
        None
    } else {
        Some(model.to_string())
    }
}

fn requested_effort(bot: &BotProfile) -> Option<String> {
    bot.provider_config
        .as_ref()
        .and_then(|c| c.acp_effort.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        .map(str::to_string)
}

fn process_failed(message: String) -> ExternalError {
    ExternalError::ProcessFailed {
        code: None,
        message,
    }
}

fn turn_deadline_error() -> ExternalError {
    process_failed(format!(
        "codex turn timed out after {}s",
        CODEX_TURN_TIMEOUT.as_secs()
    ))
}

/// Send one event to the consumer, bounded by the turn deadline
/// (MAJOR-2/MAJOR-4): a stalled consumer can no longer park the loop
/// past the deadline. A closed channel is a hard error, not a silent
/// drop. Returns the deadline error on timeout.
async fn send_event_before_deadline(
    tx: &mpsc::Sender<ExternalAgentEvent>,
    event: ExternalAgentEvent,
    deadline: Instant,
) -> ExternalResult<()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(turn_deadline_error());
    }
    match tokio::time::timeout(remaining, tx.send(event)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) => Err(process_failed(
            "codex turn event channel closed".to_string(),
        )),
        Err(_) => Err(turn_deadline_error()),
    }
}

/// Write one wire value to the child stdin, bounded by the same
/// deadline (MAJOR-2): a wedged pipe turns into a fail-fast error
/// instead of an unbounded hang.
async fn send_value_before_deadline(
    handle: &CodexClientHandle,
    value: &Value,
    deadline: Instant,
) -> ExternalResult<()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(turn_deadline_error());
    }
    match tokio::time::timeout(remaining, handle.send_value(value)).await {
        Ok(result) => result,
        Err(_) => Err(turn_deadline_error()),
    }
}

#[derive(Clone)]
struct ActiveCodexTurn {
    handle: CodexClientHandle,
    thread_id: String,
    turn_id: String,
    client: Arc<CodexAppServerClient>,
}

/// How long a successful model/list result stays cached (MINOR-1).
const MODEL_CACHE_TTL: Duration = Duration::from_secs(60);
/// Hard cap on model/list pages followed per call (MINOR-1).
const MODEL_LIST_MAX_PAGES: usize = 10;
/// Grace after a terminal (!willRetry) error for turn/completed to
/// arrive before the turn is failed locally (MINOR-5).
const TERMINAL_ERROR_GRACE: Duration = Duration::from_secs(10);

/// RAII cleanup for one in-flight turn (BLOCKER-2). Dropping the
/// run_turn future (task abort on cancel, panic) must not skip the
/// active-record removal or the child termination: Drop removes this
/// turn's own active entry (conditioned on its thread id, MAJOR-3) and
/// spawns the bounded, tree-killing terminate. Without a runtime it
/// falls back to a best-effort synchronous kill of the direct child.
/// Normal paths disarm the guard and do their own awaited cleanup.
struct TurnCleanup {
    manager: CodexAppServerManager,
    bot_id: String,
    thread_id: String,
    client: Option<Arc<CodexAppServerClient>>,
}

impl TurnCleanup {
    fn new(
        manager: CodexAppServerManager,
        bot_id: &str,
        client: Arc<CodexAppServerClient>,
    ) -> Self {
        Self {
            manager,
            bot_id: bot_id.to_string(),
            thread_id: String::new(),
            client: Some(client),
        }
    }

    fn set_thread_id(&mut self, thread_id: String) {
        self.thread_id = thread_id;
    }

    /// The awaiting path owns cleanup from here on; Drop stays inert.
    fn disarm(&mut self) {
        self.client = None;
    }
}

impl Drop for TurnCleanup {
    fn drop(&mut self) {
        let Some(client) = self.client.take() else {
            return;
        };
        if !self.thread_id.is_empty() {
            self.manager.remove_active_if(&self.bot_id, &self.thread_id);
        }
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    client.terminate().await;
                });
            }
            Err(_) => client.kill_child_sync(),
        }
    }
}

/// Cached model list with the instant it was fetched.
type ModelCache = Arc<StdMutex<Option<(Instant, Vec<ProviderModelInfo>)>>>;

/// Drives 'codex app-server' child processes, one per turn.
#[derive(Clone)]
pub struct CodexAppServerManager {
    active: Arc<StdMutex<HashMap<String, ActiveCodexTurn>>>,
    model_cache: ModelCache,
}

impl std::fmt::Debug for CodexAppServerManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodexAppServerManager")
            .finish_non_exhaustive()
    }
}

impl Default for CodexAppServerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl CodexAppServerManager {
    pub fn new() -> Self {
        Self {
            active: Arc::new(StdMutex::new(HashMap::new())),
            model_cache: Arc::new(StdMutex::new(None)),
        }
    }

    fn register_active(&self, bot_id: &str, turn: ActiveCodexTurn) {
        if let Ok(mut guard) = self.active.lock() {
            guard.insert(bot_id.to_string(), turn);
        }
    }

    /// Remove the bot's active record only when it still belongs to
    /// this turn (MAJOR-3): a finishing turn must never delete a newer
    /// turn's cancel record for the same bot.
    fn remove_active_if(&self, bot_id: &str, thread_id: &str) {
        if let Ok(mut guard) = self.active.lock() {
            let is_mine = guard
                .get(bot_id)
                .map(|t| t.thread_id.as_str() == thread_id)
                .unwrap_or(false);
            if is_mine {
                guard.remove(bot_id);
            }
        }
    }

    /// Fill in the turn id of an already-registered record (MAJOR-1:
    /// the record exists from thread/start on, before turn/start).
    fn set_turn_id(&self, bot_id: &str, thread_id: &str, turn_id: String) {
        if let Ok(mut guard) = self.active.lock() {
            if let Some(entry) = guard.get_mut(bot_id) {
                if entry.thread_id == thread_id {
                    entry.turn_id = turn_id;
                }
            }
        }
    }

    /// Cancel the bot's in-flight turn via turn/interrupt. Returns false
    /// when no codex turn is active for the bot.
    pub fn cancel_turn(&self, kumo_bot_id: &str) -> bool {
        let entry = self
            .active
            .lock()
            .ok()
            .and_then(|g| g.get(kumo_bot_id).cloned());
        let Some(turn) = entry else {
            return false;
        };
        tokio::spawn(async move {
            let params = json!({
                "threadId": turn.thread_id,
                "turnId": turn.turn_id,
            });
            if let Err(err) = turn
                .handle
                .request_fire_and_forget("turn/interrupt", params)
                .await
            {
                warn!(error = %err, "codex turn/interrupt failed");
            }
        });
        true
    }

    /// Spawn a fresh client and run the initialize handshake. The
    /// client is Arc-shared so the turn cleanup guard (BLOCKER-2) and
    /// the active record can both reach terminate() after an abort.
    async fn fresh_client(cwd: Option<&Path>) -> ExternalResult<Arc<CodexAppServerClient>> {
        let binary = codex_binary()?;
        let client = CodexAppServerClient::spawn(&binary, cwd).await?;
        if let Err(err) = client.initialize().await {
            client.terminate().await;
            return Err(err);
        }
        Ok(Arc::new(client))
    }

    pub async fn run_turn(
        &self,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        // A missing working directory is a hard setup error, never a
        // silent fall-back to the daemon cwd (MINOR-9): the child
        // process cwd and the thread cwd must stay the same directory.
        if let Some(dir) = working_dir {
            if !dir.is_dir() {
                return Err(process_failed(format!(
                    "codex working directory does not exist: {}",
                    dir.display()
                )));
            }
        }
        let client = Self::fresh_client(working_dir).await?;
        // Armed from the first moment the child exists: even an abort
        // during initialize/thread-start (before any active record)
        // still terminates the process tree on drop (BLOCKER-2).
        let mut cleanup = TurnCleanup::new(self.clone(), kumo_bot_id, Arc::clone(&client));
        let model = requested_model(bot);
        let effort = requested_effort(bot);

        // thread/start. Verified fields: model, cwd, approvalPolicy,
        // sandbox. approvalPolicy 'never' keeps the turn unattended for
        // this first version (no host approval round-trip yet);
        // sandbox 'workspace-write' is the documented example value.
        // The user's acp_sandbox setting is honoured here too (MINOR-6):
        // explicitly off maps to 'danger-full-access' (verified SandboxMode
        // kebab-case enum in openai/codex shared.rs); default stays
        // 'workspace-write', mirroring the enabled-sandbox ACP preset value.
        // NOTE (panel-semantics mismatch, flagged 2026-12-12): this mapping
        // treats None (unset) and Some(true) alike as sandbox ON — only an
        // explicit Some(false) disables it. The provider panel presents
        // acp_sandbox with the opposite default reading, so an untouched
        // toggle looks like "sandbox off" while Codex actually runs
        // sandboxed. The UI lane owns fixing the panel default/semantics;
        // this backend mapping is intentionally UNCHANGED here so existing
        // bots keep their current sandbox mode.
        let sandbox = match bot.provider_config.as_ref().and_then(|c| c.acp_sandbox) {
            Some(false) => "danger-full-access",
            _ => "workspace-write",
        };
        let mut thread_params = json!({
            "approvalPolicy": "never",
            "sandbox": sandbox,
        });
        if let Some(dir) = working_dir {
            thread_params["cwd"] = json!(dir.to_string_lossy());
        }
        if let Some(m) = &model {
            thread_params["model"] = json!(m);
        }
        let thread_result = match client.request("thread/start", thread_params).await {
            Ok(r) => r,
            Err(err) => {
                cleanup.disarm();
                client.terminate().await;
                return Err(err);
            }
        };
        let thread_id = thread_result
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let Some(thread_id) = thread_id else {
            cleanup.disarm();
            client.terminate().await;
            return Err(process_failed(
                "codex thread/start response missing thread.id".to_string(),
            ));
        };
        cleanup.set_thread_id(thread_id.clone());
        // Register immediately (MAJOR-1): from here on cancel_turn can
        // reach this turn, and the guard removes exactly this record.
        // turn_id is filled in once turn/start answers.
        self.register_active(
            kumo_bot_id,
            ActiveCodexTurn {
                handle: client.handle(),
                thread_id: thread_id.clone(),
                turn_id: String::new(),
                client: Arc::clone(&client),
            },
        );

        let Some(mut events_rx) = client.take_events().await else {
            cleanup.disarm();
            self.remove_active_if(kumo_bot_id, &thread_id);
            client.terminate().await;
            return Err(process_failed(
                "codex app-server event stream unavailable".to_string(),
            ));
        };

        // Same prompt shaping as the ACP path: system instructions lead,
        // the user request follows; no system-prompt cache writes.
        let effective_prompt = if bot.system_prompt.trim().is_empty() {
            prompt.to_string()
        } else {
            format!(
                "[System Instructions]\n{}\n\n[User Request]\n{}",
                bot.system_prompt.trim(),
                prompt
            )
        };

        // turn/start. Verified fields: threadId, input [{type,text}],
        // cwd, model, effort (see official turn/start example).
        let mut turn_params = json!({
            "threadId": thread_id,
            "input": [{ "type": "text", "text": effective_prompt }],
        });
        if let Some(dir) = working_dir {
            turn_params["cwd"] = json!(dir.to_string_lossy());
        }
        if let Some(m) = &model {
            turn_params["model"] = json!(m);
        }
        if let Some(e) = &effort {
            turn_params["effort"] = json!(e);
        }
        let turn_result = match client.request("turn/start", turn_params).await {
            Ok(r) => r,
            Err(err) => {
                cleanup.disarm();
                self.remove_active_if(kumo_bot_id, &thread_id);
                client.terminate().await;
                return Err(err);
            }
        };
        // A missing/empty turn id makes turn/interrupt undeliverable;
        // fail the turn now (same missing-id behaviour as thread/start)
        // instead of registering an uncancellable record (MAJOR-1).
        let turn_id = turn_result
            .pointer("/turn/id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let Some(turn_id) = turn_id else {
            cleanup.disarm();
            self.remove_active_if(kumo_bot_id, &thread_id);
            client.terminate().await;
            return Err(process_failed(
                "codex turn/start response missing turn.id".to_string(),
            ));
        };
        self.set_turn_id(kumo_bot_id, &thread_id, turn_id.clone());

        let outcome = self
            .consume_turn_events(&client, &mut events_rx, &thread_id, &turn_id, &tx)
            .await;
        cleanup.disarm();
        self.remove_active_if(kumo_bot_id, &thread_id);
        client.terminate().await;
        outcome
    }

    async fn consume_turn_events(
        &self,
        client: &CodexAppServerClient,
        events_rx: &mut mpsc::UnboundedReceiver<Value>,
        thread_id: &str,
        turn_id: &str,
        tx: &mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let mut emitted_agent_delta = false;
        let deadline = Instant::now() + CODEX_TURN_TIMEOUT;
        // A terminal (!willRetry) error notification normally ends with
        // turn/completed right behind it; if that never comes, fail the
        // turn after a short grace instead of idling to the deadline
        // (MINOR-5). Stored as (message, grace-until).
        let mut terminal_error: Option<(String, Instant)> = None;
        loop {
            if let Some((message, until)) = &terminal_error {
                if Instant::now() >= *until {
                    return Err(process_failed(message.clone()));
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(turn_deadline_error());
            }
            let wait = match &terminal_error {
                Some((_, until)) => remaining.min(until.saturating_duration_since(Instant::now())),
                None => remaining,
            };
            let message = match tokio::time::timeout(wait, events_rx.recv()).await {
                Ok(Some(m)) => m,
                Ok(None) => {
                    return Err(process_failed(
                        "codex app-server event stream closed before turn/completed".to_string(),
                    ));
                }
                Err(_) => match &terminal_error {
                    Some((message, _)) => return Err(process_failed(message.clone())),
                    None => return Err(turn_deadline_error()),
                },
            };
            let method = message
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let params = message.get("params").cloned().unwrap_or(Value::Null);

            // Server-initiated request (method + id): approvals and
            // friends. Answer inline so the turn never stalls on us.
            if message.get("id").is_some() && !method.is_empty() {
                // Fail-fast (MAJOR-2): a failed answer write ends the
                // turn with an error instead of leaving the server
                // waiting on an approval that will never arrive.
                self.answer_server_request(&client.handle(), &message, tx, deadline)
                    .await?;
                continue;
            }

            if method == "turn/completed" {
                // Guard against notifications for another thread/turn
                // when the ids are present (single-turn process, so a
                // mismatch can only be a stray subscription echo).
                let other_thread = params
                    .get("threadId")
                    .and_then(Value::as_str)
                    .map(|t| t != thread_id)
                    .unwrap_or(false);
                let other_turn = params
                    .pointer("/turn/id")
                    .and_then(Value::as_str)
                    .map(|t| !turn_id.is_empty() && t != turn_id)
                    .unwrap_or(false);
                if other_thread || other_turn {
                    continue;
                }
                if !emitted_agent_delta {
                    if let Some(text) = completed_agent_text(&params) {
                        send_event_before_deadline(
                            tx,
                            ExternalAgentEvent::OutputChunk {
                                stream: crate::OutputStream::Stdout,
                                text,
                            },
                            deadline,
                        )
                        .await?;
                    }
                }
                let status = params
                    .pointer("/turn/status")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                return match status.as_str() {
                    "completed" => Ok(()),
                    "interrupted" => Err(ExternalError::Cancelled(format!(
                        "codex turn {turn_id} interrupted"
                    ))),
                    "failed" => Err(process_failed(
                        params
                            .pointer("/turn/error/message")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| "codex turn failed".to_string()),
                    )),
                    other => Err(process_failed(format!(
                        "codex turn ended with unexpected status '{other}'"
                    ))),
                };
            }

            if method == "item/agentMessage/delta" && delta_text(&params).is_some() {
                emitted_agent_delta = true;
            }
            for event in map_notification(&method, &params) {
                if let ExternalAgentEvent::Failed { error } = &event {
                    if terminal_error.is_none() {
                        terminal_error =
                            Some((error.clone(), Instant::now() + TERMINAL_ERROR_GRACE));
                    }
                }
                send_event_before_deadline(tx, event, deadline).await?;
            }
        }
    }

    /// Answer a server-initiated request. Approval requests are surfaced
    /// as ApprovalNeeded and declined for now (thread/start runs with
    /// approvalPolicy 'never', so these should not normally arrive).
    /// Approval answers use { result: { decision: "decline" } } (verified
    /// CommandExecutionRequestApprovalResponse schema). All other server
    /// requests get a JSON-RPC method-not-found error.
    async fn answer_server_request(
        &self,
        handle: &CodexClientHandle,
        message: &Value,
        tx: &mpsc::Sender<ExternalAgentEvent>,
        deadline: Instant,
    ) -> ExternalResult<()> {
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        if method.ends_with("requestApproval") {
            let summary = params
                .get("reason")
                .and_then(Value::as_str)
                .or_else(|| params.get("command").and_then(Value::as_str))
                .unwrap_or(method)
                .to_string();
            // Surface first, then decline (fail-closed). Both writes are
            // deadline-bounded and their failures fail the turn instead
            // of being swallowed (MAJOR-2): a dropped event send means
            // the consumer is gone; a failed decline write means the
            // server would wait forever for an approval answer.
            let summary_for_decline = summary.clone();
            send_event_before_deadline(
                tx,
                ExternalAgentEvent::ApprovalNeeded {
                    summary,
                    payload: params,
                },
                deadline,
            )
            .await?;
            send_event_before_deadline(
                tx,
                ExternalAgentEvent::ApprovalDeclined {
                    summary: summary_for_decline,
                    reason: Some("codex approvalPolicy=never".to_string()),
                },
                deadline,
            )
            .await?;
            send_value_before_deadline(
                handle,
                &json!({ "id": id, "result": { "decision": "decline" } }),
                deadline,
            )
            .await
        } else {
            send_value_before_deadline(
                handle,
                &json!({
                    "id": id,
                    "error": {
                        "code": -32601,
                        "message": format!("unsupported server request: {method}"),
                    },
                }),
                deadline,
            )
            .await
        }
    }

    /// Live model catalogue via model/list on a short-lived client,
    /// cached briefly (MINOR-1) so catalogue churn cannot spawn a
    /// process per call; a failed refresh drops the stale entry.
    /// Pagination follows nextCursor via ModelListParams.cursor (verified);
    /// a failed follow-up page degrades to the pages
    /// already collected instead of failing the whole call.
    pub async fn list_models(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        if let Ok(guard) = self.model_cache.lock() {
            if let Some((at, models)) = &*guard {
                if at.elapsed() < MODEL_CACHE_TTL {
                    return Ok(models.clone());
                }
            }
        }
        let outcome = self.list_models_fresh().await;
        match &outcome {
            Ok(models) => {
                if let Ok(mut guard) = self.model_cache.lock() {
                    *guard = Some((Instant::now(), models.clone()));
                }
            }
            Err(_) => {
                if let Ok(mut guard) = self.model_cache.lock() {
                    *guard = None;
                }
            }
        }
        outcome
    }

    async fn list_models_fresh(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        let client = Self::fresh_client(None).await?;
        let mut models: Vec<ProviderModelInfo> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut cursor: Option<String> = None;
        let mut page = 0usize;
        let outcome = loop {
            let mut params = json!({ "limit": 100, "includeHidden": false });
            if let Some(c) = &cursor {
                params["cursor"] = json!(c);
            }
            match client.request("model/list", params).await {
                Ok(result) => {
                    for model in parse_codex_models(&result) {
                        if seen.insert(model.id.clone()) {
                            models.push(model);
                        }
                    }
                    let next = parse_next_cursor(&result);
                    page += 1;
                    match next {
                        Some(ref n)
                            if page < MODEL_LIST_MAX_PAGES
                                && cursor.as_deref() != Some(n.as_str()) =>
                        {
                            cursor = Some(n.clone());
                        }
                        _ => break Ok(models),
                    }
                }
                Err(err) => {
                    if models.is_empty() {
                        break Err(err);
                    }
                    warn!("codex model/list pagination stopped early; returning collected models");
                    break Ok(models);
                }
            }
        };
        client.terminate().await;
        outcome
    }

    /// Terminate every in-flight codex child and clear the active map
    /// (daemon shutdown; BLOCKER-2). Turns still in their pre-register
    /// window are covered by their TurnCleanup guards when their tasks
    /// are dropped during shutdown. NOTE: manager.rs shutdown() does
    /// not call this yet (out of this change's scope).
    pub async fn shutdown(&self) {
        let clients: Vec<Arc<CodexAppServerClient>> = {
            let mut guard = match self.active.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            guard.drain().map(|(_, turn)| turn.client).collect()
        };
        for client in clients {
            client.terminate().await;
        }
    }

    pub async fn test_connection(&self) -> ProviderTestResponse {
        let started = Instant::now();
        match self.list_models().await {
            Ok(models) => ProviderTestResponse {
                ok: true,
                latency_ms: started.elapsed().as_millis() as u64,
                models_count: Some(models.len() as u32),
                detail: Some(format!(
                    "Connected to codex app-server ({} models)",
                    models.len()
                )),
                error: None,
            },
            Err(err) => ProviderTestResponse {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                models_count: None,
                detail: None,
                error: Some(err.to_string()),
            },
        }
    }
}
