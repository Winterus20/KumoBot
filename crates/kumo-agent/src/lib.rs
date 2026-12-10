//! Thin agent state-machine loop, streaming, cancellation, loop breaker, and tool dispatch.

mod tools;
pub mod usage_meter;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use chrono::Utc;
use kumo_proto::{
    AcpPreset, ApprovalKind, ApprovalStatus, BotProfile, BotRole, EventEnvelope, EventKind,
    HookDecision, HookPoint, MessageRole, ProviderConfig, ProviderKind, SendMessageResponse,
    ToolCallDto,
};
use serde_json::json;
use thiserror::Error;
use tokio::sync::{broadcast, mpsc, Notify};
use uuid::Uuid;

use kumo_bots::{
    format_roster_update, primary_management_tool_defs, validate_delegation, BotError, BotManager,
};
use kumo_external::{ExternalAgentEvent, ExternalAgentManager};
use kumo_hooks::{HookError, PluginManager};
use kumo_memory::{MemoryEngine, MemoryError};
use kumo_provider::{
    build_tokenharbor_provider, estimate_cost, fetch_anthropic_models, fetch_openai_models,
    is_external_provider,
    resolve_context_window, AnthropicProvider, ChatMessage, ChatToolDef, ExternalToolProvider,
    ModelProvider, OpenAiCompatProvider, ProviderError, ProviderRequest, ProviderStreamChunk,
    StreamAccumulator, ToolChoice, DEFAULT_ANTHROPIC_BASE_URL, DEFAULT_OPENAI_BASE_URL,
    TOKENHARBOR_OPENAI_BASE_URL,
};
use kumo_security::{ApprovalGate, SecurityError, Vault};
use kumo_store::{Db, NewMessage, QuotaObservation, QuotaView, StoreError, UsageRecord};

use self::usage_meter::{build_usage_meter_update, MeterSource, TurnUsage, UsageMeterConfig};

pub use tools::{
    builtin_tool_defs, resolve_workspace_path, validate_tool_args, validate_tool_args_for,
};
use tools::{ToolRegistry, ToolSource};

/// Runtime configuration for [`AgentLoop`].
#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub max_iterations: usize,
    pub max_identical_tool_calls: usize,
    pub approval_wait_timeout: Duration,
    pub enable_prompt_cache: bool,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    /// Upper bound on how long a turn may wait for the per-bot lock before failing.
    pub turn_lock_timeout: Duration,
    /// Default upper bound on a single non-shell tool call (filesystem, memory, plugin, MCP).
    ///
    /// A tool call may ask for a different limit via a `timeout_seconds` argument; this is
    /// the value used when it does not.
    pub tool_timeout: Duration,
    /// Default upper bound on a single `shell_exec` call.
    pub shell_timeout: Duration,
    /// Ceiling on any model-requested `timeout_seconds`, so one call cannot outlive the
    /// process it belongs to. Requests above this are clamped, not rejected.
    pub max_tool_timeout: Duration,
    /// Total attempts for one model call, including the first. `1` disables retries.
    pub max_provider_retries: u32,
    /// Base delay for exponential backoff when the provider sends no `Retry-After`.
    pub retry_base_delay: Duration,
    /// Hard wall-clock bound on one whole turn, or `None` for no turn-level deadline.
    ///
    /// Off by default: a legitimate turn may run a long build, and a turn-level cap would
    /// kill work that is making progress. Per-call limits still apply, and each of them is
    /// chosen by the model for the tools that can genuinely take a long time.
    pub max_turn_wall_clock: Option<Duration>,
    /// Advisory usage meter appended at message tail each model call.
    pub usage_meter: UsageMeterConfig,
    /// Probe the Copilot subscription quota (experimental API) on external turns.
    pub probe_subscription_quota: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_iterations: 25,
            max_identical_tool_calls: 3,
            approval_wait_timeout: Duration::from_secs(300),
            enable_prompt_cache: true,
            max_tokens: Some(4096),
            temperature: None,
            turn_lock_timeout: Duration::from_secs(30),
            tool_timeout: Duration::from_secs(120),
            // Delegated sub-turns run a nested loop, so they are bounded by `tool_timeout`.
            shell_timeout: Duration::from_secs(30),
            // Ten minutes: long enough for a real build or test suite, short enough that a
            // model asking for "forever" cannot pin a process indefinitely.
            max_tool_timeout: Duration::from_secs(600),
            max_provider_retries: 4,
            retry_base_delay: Duration::from_millis(500),
            max_turn_wall_clock: None,
            usage_meter: UsageMeterConfig::default(),
            probe_subscription_quota: true,
        }
    }
}

/// Errors returned by [`AgentLoop`].
#[derive(Debug, Error)]
pub enum AgentError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("security error: {0}")]
    Security(#[from] SecurityError),
    #[error("hook error: {0}")]
    Hook(#[from] HookError),
    #[error("memory error: {0}")]
    Memory(#[from] MemoryError),
    #[error("bot error: {0}")]
    Bot(#[from] BotError),
    #[error("provider error: {0}")]
    Provider(#[from] ProviderError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("bot '{0}' not found")]
    BotNotFound(String),
    #[error("missing API key '{0}' in Vault for provider")]
    MissingProviderKey(String),
    #[error("turn '{0}' was cancelled")]
    Cancelled(String),
    #[error("turn blocked by hook '{hook}': {reason}")]
    BlockedByHook { hook: String, reason: String },
    #[error("infinite-loop breaker tripped: {0}")]
    LoopBroken(String),
    #[error("bot '{bot_id}' stayed locked for {waited:?}; another turn is still running")]
    BotBusy { bot_id: String, waited: Duration },
    #[error("bot_delegate cannot target the calling bot '{0}'")]
    DelegationToSelf(String),
    #[error("response truncated by the provider (stop_reason={stop_reason})")]
    Truncated { stop_reason: String },
    #[error("turn exceeded its wall-clock budget: {0}")]
    TurnTimeout(String),
}

pub type AgentResult<T> = Result<T, AgentError>;

#[derive(Clone, Default)]
struct CancelToken {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl CancelToken {
    fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}

#[derive(Clone)]
struct TurnContext {
    bot_id: String,
    bot: BotProfile,
    turn_id: String,
    delegation_depth: u32,
    cancel: CancelToken,
    /// Successful `switch_model` calls this turn (limit 2). Shared across
    /// clones of this context so every tool call in the turn sees one count.
    route_switches: Arc<Mutex<u32>>,
}

/// Why a tool batch stopped before every call produced a real result.
#[derive(Clone)]
enum InterruptCause {
    Cancelled,
    Fatal(String),
}

struct ActiveTurnGuard {
    bot_id: String,
    turn_id: String,
    active_cancels: Arc<Mutex<HashMap<String, (String, CancelToken)>>>,
}

impl Drop for ActiveTurnGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.active_cancels.lock() {
            if let Some((active_turn_id, _)) = guard.get(&self.bot_id) {
                if active_turn_id == &self.turn_id {
                    guard.remove(&self.bot_id);
                }
            }
        }
    }
}

struct AgentLoopInner {
    db: Db,
    vault: Vault,
    approval_gate: ApprovalGate,
    plugin_manager: PluginManager,
    memory: MemoryEngine,
    bot_manager: BotManager,
    event_tx: broadcast::Sender<EventEnvelope>,
    workspace_root: PathBuf,
    config: AgentConfig,
    external_tools: RwLock<Option<Arc<dyn ExternalToolProvider>>>,
    external_agents: RwLock<Option<ExternalAgentManager>>,
    custom_providers: RwLock<HashMap<String, Arc<dyn ModelProvider>>>,
    system_updates: Mutex<HashMap<String, VecDeque<String>>>,
    /// Per-bot model-route overrides written by `switch_model` (and by
    /// the host exhaustion reroute in `prepare_turn`). A stored copy of the
    /// bot profile with provider/model/base_url replaced; the system prompt
    /// prefix is never touched, exactly like `system_updates`.
    bot_routes: Mutex<HashMap<String, BotProfile>>,
    active_cancels: Arc<Mutex<HashMap<String, (String, CancelToken)>>>,
    bot_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// Core agent state-machine turn loop.
#[derive(Clone)]
pub struct AgentLoop {
    inner: Arc<AgentLoopInner>,
}

impl AgentLoop {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: Db,
        vault: Vault,
        approval_gate: ApprovalGate,
        plugin_manager: PluginManager,
        memory: MemoryEngine,
        bot_manager: BotManager,
        event_tx: broadcast::Sender<EventEnvelope>,
        workspace_root: impl Into<PathBuf>,
        config: AgentConfig,
    ) -> Self {
        Self {
            inner: Arc::new(AgentLoopInner {
                db,
                vault,
                approval_gate,
                plugin_manager,
                memory,
                bot_manager,
                event_tx,
                workspace_root: workspace_root.into(),
                config,
                external_tools: RwLock::new(None),
                external_agents: RwLock::new(None),
                custom_providers: RwLock::new(HashMap::new()),
                system_updates: Mutex::new(HashMap::new()),
                bot_routes: Mutex::new(HashMap::new()),
                active_cancels: Arc::new(Mutex::new(HashMap::new())),
                bot_locks: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn set_external_tools(&self, provider: Arc<dyn ExternalToolProvider>) {
        if let Ok(mut guard) = self.inner.external_tools.write() {
            *guard = Some(provider);
        }
    }

    pub fn set_external_agents(&self, manager: ExternalAgentManager) {
        if let Ok(mut guard) = self.inner.external_agents.write() {
            *guard = Some(manager);
        }
    }

    /// Registers a custom `ModelProvider` keyed by bot ID.
    pub fn register_provider(&self, key: impl Into<String>, provider: Arc<dyn ModelProvider>) {
        if let Ok(mut guard) = self.inner.custom_providers.write() {
            guard.insert(key.into(), provider);
        }
    }

    /// Enqueues a `<system-update>` notification to be appended at the tail of the next LLM
    /// request for `bot_id` (preserving the fixed system prompt prefix for prompt cache).
    pub fn push_system_update(&self, bot_id: &str, text: impl Into<String>) {
        if let Ok(mut guard) = self.inner.system_updates.lock() {
            guard
                .entry(bot_id.to_string())
                .or_default()
                .push_back(text.into());
        }
    }

    /// Returns the stored route override for `bot_id`, if one was written
    /// by `switch_model` or by the host exhaustion reroute.
    fn bot_route(&self, bot_id: &str) -> Option<BotProfile> {
        self.inner
            .bot_routes
            .lock()
            .ok()
            .and_then(|guard| guard.get(bot_id).cloned())
    }

    /// Stores a route override for `bot_id`. The override is a copy of a
    /// bot profile with only provider/model/base_url/provider_config changed;
    /// callers must not mutate its system prompt (prompt-cache prefix).
    fn set_bot_route(&self, bot_id: &str, bot: BotProfile) {
        if let Ok(mut guard) = self.inner.bot_routes.lock() {
            guard.insert(bot_id.to_string(), bot);
        }
    }
    /// Replaces the queued `usage_meter` block (or appends one if none is queued), so a
    /// tool loop can refresh live spend without stacking one meter per model call.
    ///
    /// Only blocks tagged `type="usage_meter"` are touched; every other queued update
    /// keeps its order and is untouched. `push_system_update` keeps its append-only
    /// semantics for all other callers.
    pub(crate) fn replace_usage_meter_update(&self, bot_id: &str, block: impl Into<String>) {
        let block = block.into();
        let Ok(mut guard) = self.inner.system_updates.lock() else {
            return;
        };
        let queue = guard.entry(bot_id.to_string()).or_default();
        if block.is_empty() {
            queue.retain(|existing| !is_usage_meter_block(existing));
            return;
        }
        match queue
            .iter()
            .rposition(|existing| is_usage_meter_block(existing))
        {
            Some(idx) => queue[idx] = block,
            None => queue.push_back(block),
        }
    }

    /// Newest quota views for `bot`'s rail (all windows), for the meter.
    /// Best-effort: any store failure yields no quota lines, never an error.
    async fn latest_quota_views_for_bot(&self, bot: &BotProfile) -> Vec<QuotaView> {
        let obs = match rail_target_for_bot(bot) {
            Some(target) => {
                self.latest_quota_observations_for_rail(target.rail_id)
                    .await
            }
            None => self
                .inner
                .db
                .latest_quota_observations_for_provider(&format!("{:?}", bot.provider))
                .await
                .unwrap_or_default(),
        };
        obs.iter().map(QuotaView::from).collect()
    }
    /// Records the turn's usage (already persisted by the caller) and refreshes the meter.
    async fn push_usage_meter(&self, bot_id: &str, turn: &TurnUsage, quota: &[QuotaView]) {
        if !self.inner.config.usage_meter.enabled {
            return;
        }
        let totals = self
            .inner
            .db
            .get_usage_totals_for_bot(bot_id)
            .await
            .unwrap_or_default();
        let block = build_usage_meter_update(turn, &totals, quota, &self.inner.config.usage_meter);
        self.replace_usage_meter_update(bot_id, block);
    }

    /// Signals an active turn on `bot_id` to cancel immediately.
    pub fn cancel_turn(&self, bot_id: &str) -> bool {
        let mut any = false;
        if let Ok(guard) = self.inner.active_cancels.lock() {
            if let Some((_, token)) = guard.get(bot_id) {
                token.cancel();
                any = true;
            }
        }
        if let Ok(guard) = self.inner.external_agents.read() {
            if let Some(mgr) = guard.as_ref() {
                if mgr.cancel_turn(bot_id) {
                    any = true;
                }
            }
        }
        any
    }

    /// Whether a turn is currently active (holding a cancellation token) on `bot_id`.
    pub fn is_turn_active(&self, bot_id: &str) -> bool {
        self.inner
            .active_cancels
            .lock()
            .map(|guard| guard.contains_key(bot_id))
            .unwrap_or(false)
    }

    /// Flushes durable facts from `bot_id`'s chat into the bot's long-term memories via the
    /// memory engine. Returns how many new facts were inserted. Used by chat clear,
    /// which archives the messages right after flushing.
    pub async fn flush_bot_facts(&self, bot_id: &str) -> AgentResult<u32> {
        Ok(self.inner.memory.flush_bot_facts(bot_id).await?)
    }

    pub fn active_turn_count(&self) -> u32 {
        self.inner
            .active_cancels
            .lock()
            .map(|g| g.len() as u32)
            .unwrap_or(0)
    }

    /// Runs a complete user turn to completion and returns `SendMessageResponse`.
    pub async fn run_turn(
        &self,
        bot_id: &str,
        user_text: &str,
    ) -> AgentResult<SendMessageResponse> {
        self.run_turn_with_options(bot_id, user_text, 0).await
    }

    /// Runs a complete user turn for `bot_id` (the bot is the chat) at a delegation depth.
    pub async fn run_turn_with_options(
        &self,
        bot_id: &str,
        user_text: &str,
        delegation_depth: u32,
    ) -> AgentResult<SendMessageResponse> {
        let bot_lock = self.bot_mutex(bot_id);
        let _seq_guard = self.acquire_bot_lock(bot_lock, bot_id).await?;

        let (bot, user_msg_id, turn_id, cancel) = self.prepare_turn(bot_id, user_text, &[]).await?;

        let _active_guard = ActiveTurnGuard {
            bot_id: bot_id.to_string(),
            turn_id: turn_id.clone(),
            active_cancels: Arc::clone(&self.inner.active_cancels),
        };

        self.execute_turn_loop(
            TurnContext {
                bot_id: bot_id.to_string(),
                bot,
                turn_id: turn_id.clone(),
                delegation_depth,
                cancel,
                route_switches: Arc::new(Mutex::new(0)),
            },
            user_text,
        )
        .await?;

        Ok(SendMessageResponse {
            bot_id: bot_id.to_string(),
            user_message_id: user_msg_id,
            turn_id,
            accepted: true,
        })
    }

    /// The workspace root every `fs_read`/shell tool resolves paths against;
    /// the HTTP layer writes uploads under the same root.
    pub fn workspace_root(&self) -> &std::path::Path {
        &self.inner.workspace_root
    }

    /// Persists the user message, registers the cancellation handle, spawns the turn on Tokio,
    /// and returns `SendMessageResponse` immediately for non-blocking HTTP streaming.
    pub async fn start_turn(
        &self,
        bot_id: &str,
        user_text: &str,
    ) -> AgentResult<SendMessageResponse> {
        self.start_turn_inner(bot_id, user_text, &[]).await
    }

    /// Like [`Self::start_turn`], but binds previously uploaded attachments
    /// (ids from `POST /api/uploads`) to the persisted user message before
    /// the turn spawns, so the first context build already carries the
    /// attachment manifest. Unknown or already-bound ids fail the turn
    /// before any message is persisted.
    pub async fn start_turn_with_attachments(
        &self,
        bot_id: &str,
        user_text: &str,
        attachment_ids: &[String],
    ) -> AgentResult<SendMessageResponse> {
        self.start_turn_inner(bot_id, user_text, attachment_ids).await
    }

    async fn start_turn_inner(
        &self,
        bot_id: &str,
        user_text: &str,
        attachment_ids: &[String],
    ) -> AgentResult<SendMessageResponse> {
        let bot_lock = self.bot_mutex(bot_id);
        let (bot, user_msg_id, turn_id, cancel) =
            self.prepare_turn(bot_id, user_text, attachment_ids).await?;

        let agent = self.clone();
        let bot_owned = bot_id.to_string();
        let user_text_owned = user_text.to_string();
        let turn_id_owned = turn_id.clone();

        tokio::spawn(async move {
            let seq_guard = match agent.acquire_bot_lock(bot_lock, &bot_owned).await {
                Ok(guard) => guard,
                Err(err) => {
                    agent
                        .emit_persisted_event(
                            Some(&bot_owned),
                            &EventKind::TurnError {
                                turn_id: turn_id_owned,
                                error: err.to_string(),
                            },
                        )
                        .await;
                    return;
                }
            };
            let _active_guard = ActiveTurnGuard {
                bot_id: bot_owned.clone(),
                turn_id: turn_id_owned.clone(),
                active_cancels: Arc::clone(&agent.inner.active_cancels),
            };
            if let Err(err) = agent
                .execute_turn_loop(
                    TurnContext {
                        bot_id: bot_owned.clone(),
                        bot,
                        turn_id: turn_id_owned.clone(),
                        delegation_depth: 0,
                        cancel,
                        route_switches: Arc::new(Mutex::new(0)),
                    },
                    &user_text_owned,
                )
                .await
            {
                if !matches!(err, AgentError::Cancelled(_) | AgentError::LoopBroken(_)) {
                    agent
                        .emit_persisted_event(
                            Some(&bot_owned),
                            &EventKind::TurnError {
                                turn_id: turn_id_owned,
                                error: err.to_string(),
                            },
                        )
                        .await;
                }
            }
            drop(seq_guard);
        });

        Ok(SendMessageResponse {
            bot_id: bot_id.to_string(),
            user_message_id: user_msg_id,
            turn_id,
            accepted: true,
        })
    }

    fn bot_mutex(&self, bot_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut guard = match self.inner.bot_locks.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        Arc::clone(
            guard
                .entry(bot_id.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    }

    /// Acquires the per-bot turn lock, failing instead of parking forever.
    ///
    /// A nested turn (delegation) or a caller that never releases the lock must not be
    /// able to wedge a bot chat permanently: a lock acquisition is not a cancellation
    /// checkpoint, so an unbounded `.await` here would be unrecoverable by `cancel_turn`.
    async fn acquire_bot_lock(
        &self,
        bot_lock: Arc<tokio::sync::Mutex<()>>,
        bot_id: &str,
    ) -> AgentResult<tokio::sync::OwnedMutexGuard<()>> {
        match tokio::time::timeout(self.inner.config.turn_lock_timeout, bot_lock.lock_owned()).await
        {
            Ok(guard) => Ok(guard),
            Err(_) => Err(AgentError::BotBusy {
                bot_id: bot_id.to_string(),
                waited: self.inner.config.turn_lock_timeout,
            }),
        }
    }

    async fn prepare_turn(
        &self,
        bot_id: &str,
        user_text: &str,
        attachment_ids: &[String],
    ) -> AgentResult<(BotProfile, String, String, CancelToken)> {
        let mut bot = self
            .inner
            .db
            .get_bot(bot_id)
            .await?
            .ok_or_else(|| AgentError::BotNotFound(bot_id.to_string()))?;

        // A stored bot route (written by `switch_model` in an earlier turn
        // of this bot's chat, or by the host exhaustion reroute below) wins over
        // the persisted profile.
        if let Some(route) = self.bot_route(bot_id) {
            if route.id == bot.id {
                bot = route;
            }
        }
        bot = self.host_reroute_if_exhausted(bot_id, bot).await;

        // Validate uploads before persisting anything: every id must exist
        // and still be unbound, otherwise the send fails cleanly.
        if !attachment_ids.is_empty() {
            let found = self.inner.db.get_attachments(attachment_ids).await?;
            let all_unbound = found.len() == attachment_ids.len()
                && found.iter().all(|a| a.message_id.is_none());
            if !all_unbound {
                return Err(StoreError::Validation(
                    "attachment ids must reference existing unbound uploads".into(),
                )
                .into());
            }
        }

        let user_msg = self
            .inner
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: bot_id.to_string(),
                role: MessageRole::User,
                content_text: user_text.to_string(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: estimate_tokens(user_text),
                raw_artifact_path: None,
            })
            .await?;

        if !attachment_ids.is_empty() {
            self.inner
                .db
                .bind_attachments(attachment_ids, bot_id, &user_msg.id)
                .await?;
        }

        let turn_id = format!("turn_{}", Uuid::new_v4().simple());
        let cancel = CancelToken::default();
        if let Ok(mut guard) = self.inner.active_cancels.lock() {
            if let Some((_, prev)) =
                guard.insert(bot_id.to_string(), (turn_id.clone(), cancel.clone()))
            {
                prev.cancel();
            }
        }

        Ok((bot, user_msg.id, turn_id, cancel))
    }

    /// Host-side quota reroute for external rails.
    ///
    /// External agents cannot call `switch_model` (no tool injection into the
    /// ACP/Copilot runtimes), so the host applies the same policy at turn
    /// start: when the newest quota windows of this bot's rail are exhausted
    /// (remaining <= 5% or used >= size) and another connected rail still has
    /// a window with room, a bot route to that rail's catalog default
    /// model is stored for this bot. Best-effort by construction: every
    /// store/catalog failure is logged and the original bot is returned, so
    /// a quota lookup can never block or fail a turn.
    async fn host_reroute_if_exhausted(&self, bot_id: &str, bot: BotProfile) -> BotProfile {
        if !is_external_provider(bot.provider) {
            return bot;
        }
        let Some(current) = rail_target_for_bot(&bot) else {
            return bot;
        };
        let current_obs = self
            .latest_quota_observations_for_rail(current.rail_id)
            .await;
        if !current_obs.iter().any(quota_is_exhausted) {
            return bot;
        }
        for target in ALL_RAIL_TARGETS {
            if target.rail_id == current.rail_id {
                continue;
            }
            let target_obs = self
                .latest_quota_observations_for_rail(target.rail_id)
                .await;
            let has_room = target_obs.iter().any(quota_has_room);
            if !has_room {
                continue;
            }
            // Key-based rails need a stored secret; local external rails
            // (ACP/Copilot) authenticate outside the Vault, so they count
            // as connected on their own. (`has_room` alone must never make
            // a keyless API rail eligible.)
            let connected = match target.kind {
                ProviderKind::AcpExternal | ProviderKind::CopilotSdk => true,
                _ => self.rail_has_vault_key(target, &bot.id),
            };
            if !connected {
                continue;
            }
            let mut routed = bot.clone();
            routed.provider = target.kind;
            routed.model = target.default_model.to_string();
            routed.base_url = target.default_base_url.map(str::to_string);
            routed.provider_config =
                provider_config_for_target(target, bot.provider_config.clone());
            // Best-effort listing check on the catalog default model: never
            // blocks the reroute (quota is exhausted), but a missing model
            // must be visible in the log instead of silent.
            let secret = {
                let candidates = vault_candidates_for_target(target, bot_id);
                let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
                self.find_first_secret(&refs).ok().flatten()
            };
            if let Some(warning) =
                self.verify_switch_model_listed(target, &routed.model, secret.as_deref()).await
            {
                tracing::warn!(
                    bot_id = %bot_id,
                    rail = target.rail_id,
                    model = %routed.model,
                    %warning,
                    "quota reroute target model not in live list"
                );
            }
            self.set_bot_route(bot_id, routed.clone());
            self.push_system_update(
                bot_id,
                route_switch_block(&routed, current.rail_id, "host quota reroute"),
            );
            tracing::warn!(
                bot_id = %bot_id,
                from_rail = current.rail_id,
                to_rail = target.rail_id,
                "quota exhausted: host rerouted bot chat to another rail"
            );
            return routed;
        }
        tracing::info!(
            bot_id = %bot_id,
            rail = current.rail_id,
            "quota exhausted but no other connected rail has remaining quota; keeping current route"
        );
        bot
    }

    /// Newest quota observation per window for a rail, merging the stored
    /// provider spellings (Debug kind name and rail id). Failures degrade to
    /// an empty list: quota is advisory context, never turn-blocking.
    async fn latest_quota_observations_for_rail(&self, rail_id: &str) -> Vec<QuotaObservation> {
        let mut by_window: HashMap<String, QuotaObservation> = HashMap::new();
        for key in provider_keys_for_rail(rail_id) {
            let Ok(rows) = self
                .inner
                .db
                .latest_quota_observations_for_provider(key)
                .await
            else {
                continue;
            };
            for obs in rows {
                let entry = by_window
                    .entry(obs.window_label.clone())
                    .or_insert_with(|| obs.clone());
                if obs.observed_at > entry.observed_at {
                    *entry = obs;
                }
            }
        }
        let mut out: Vec<QuotaObservation> = by_window.into_values().collect();
        out.sort_by(|a, b| b.observed_at.cmp(&a.observed_at));
        out
    }

    /// True when any Vault candidate for `target` resolves to a stored secret.
    fn rail_has_vault_key(&self, target: &RailTarget, bot_id: &str) -> bool {
        let candidates = vault_candidates_for_target(target, bot_id);
        if candidates.is_empty() {
            return false;
        }
        let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
        matches!(self.find_first_secret(&refs), Ok(Some(_)))
    }
    async fn execute_turn_loop(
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
            // The system prompt prefix is never touched (prompt cache).
            if let Some(route) = self.bot_route(&ctx.bot_id) {
                if route.id == ctx.bot.id {
                    ctx.bot = route;
                }
            }
            if is_external_provider(ctx.bot.provider) {
                // The route switched to an external rail mid-turn. The native
                // ModelProvider path cannot run it, so finish the turn on the
                // external runtime (which replays recent history into its
                // prompt) instead of failing provider resolution next step.
                return self.execute_external_turn(ctx, initial_user_text).await;
            }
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

    /// Emits `TurnCancelled` and returns the error, usable from any return type.
    async fn cancelled(&self, ctx: &TurnContext) -> AgentError {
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

    async fn handle_cancellation(&self, ctx: &TurnContext) -> AgentResult<String> {
        Err(self.cancelled(ctx).await)
    }

    /// Emits one coalesced "thought" tool pair for everything buffered since
    /// the last flush. External runtimes stream reasoning word-by-word;
    /// forwarding each fragment as its own tool call flooded the timeline
    /// (and the persisted event log) with one-word rows.
    async fn flush_thought(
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

    async fn execute_external_turn(
        &self,
        ctx: TurnContext,
        initial_user_text: &str,
    ) -> AgentResult<String> {
        if ctx.cancel.is_cancelled() {
            return self.handle_cancellation(&ctx).await;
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
                let snippet = format!("{snippet}{}", kumo_memory::attachment_manifest(&m.attachments));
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
        let queued_updates = self.drain_system_updates(&ctx.bot_id);
        let effective_prompt = if queued_updates.is_empty() {
            effective_prompt
        } else {
            format!("{effective_prompt}\n\n{}", queued_updates.join("\n"))
        };

        let (ext_tx, mut ext_rx) = mpsc::channel::<ExternalAgentEvent>(64);
        let bot_clone = ctx.bot.clone();
        let sid_clone = ctx.bot_id.clone();
        let mgr_for_task = mgr.clone();
        let prompt_for_task = effective_prompt.clone();
        let ext_task = tokio::spawn(async move {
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

        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    mgr.cancel_turn(&ctx.bot_id);
                    ext_task.abort();
                    return self.handle_cancellation(&ctx).await;
                }
                maybe_ev = ext_rx.recv() => {
                    match maybe_ev {
                        Some(ExternalAgentEvent::OutputChunk { text, .. }) => {
                            if !text.is_empty() {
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
                                let _ = &name;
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
                                turn_usage.calls = turn_usage.calls.saturating_add(1);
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
                        Some(ExternalAgentEvent::Started { .. })
                        | Some(ExternalAgentEvent::ApprovalNeeded { .. })
                        | Some(ExternalAgentEvent::Completed { .. }) => {}
                        None => break,
                    }
                }
            }
        }

        if ctx.cancel.is_cancelled() {
            return self.handle_cancellation(&ctx).await;
        }

        self.flush_thought(&ctx, &mut thought_buf, &mut tool_seq).await;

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

        if assistant_text.is_empty() {
            if let Some(err_msg) = last_error {
                return Err(AgentError::Provider(ProviderError::External(err_msg)));
            }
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
                    provider: format!("{:?}", ctx.bot.provider),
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

        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::TurnCompleted {
                turn_id: ctx.turn_id.clone(),
                message: assistant_msg,
            },
        )
        .await;

        Ok(assistant_text)
    }

    /// Builds a complete tool-result set, filling a stub for every call that never ran.
    ///
    /// The store rejects a partial set, so an interrupted batch must still produce one row
    /// per declared `tool_call_id`; otherwise the assistant message would be structurally
    /// invalid on the next request.
    fn complete_tool_results(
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
    async fn persist_interrupted_tool_turn(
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
    async fn stream_with_retry(
        &self,
        ctx: &TurnContext,
        provider: &Arc<dyn ModelProvider>,
        req: &ProviderRequest,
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
            let retryable = class.is_retryable() && !emitted_visible;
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

    /// Deletes background-job rows and journal steps older than `retention`.
    ///
    /// Both tables are append-only by design, so a long-lived daemon would otherwise
    /// accumulate rows nobody reads. Running jobs are never pruned, and neither is a
    /// terminal job whose *end* is recent — a job that ran for months and finished
    /// yesterday is exactly the output an operator wants.
    pub async fn prune_history(&self, retention: Duration) -> AgentResult<(usize, usize)> {
        let cutoff = (Utc::now()
            - chrono::Duration::from_std(retention).unwrap_or_else(|_| chrono::Duration::days(7)))
        .to_rfc3339();
        let jobs = self.inner.db.prune_shell_jobs_before(&cutoff).await?;
        let steps = self.inner.db.prune_journal_before(&cutoff).await?;
        Ok((jobs, steps))
    }

    /// Reconciles background jobs left `running` by a previous process.    ///
    /// A job's fate is decided from evidence, never assumed: the exit sentinel is
    /// authoritative, and a live pid alone is not enough — the boot id and the process
    /// start time must both still match, or a recycled pid would make a dead job look
    /// alive forever.
    pub async fn reconcile_background_jobs(&self) -> AgentResult<(usize, usize)> {
        let jobs = self.inner.db.running_shell_jobs().await?;
        let current_boot = tools::current_boot_id();
        let mut finished = 0usize;
        let mut lost = 0usize;

        for job in jobs {
            let probe = tools::probe_shell_job(
                std::path::Path::new(&job.output_path),
                std::path::Path::new(&job.sentinel_path),
                job.pid,
                job.proc_starttime,
                0,
            );

            // A pid from a previous boot cannot identify the same process even if the
            // number is now in use, so the boot id gates the whole liveness check.
            let trust_pid = match (&job.boot_id, &current_boot) {
                (Some(recorded), Some(current)) => recorded == current,
                _ => true,
            };

            match probe.status {
                tools::JobProbeStatus::Exited(code) => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(
                            &job.job_id,
                            kumo_store::ShellJobStatus::Exited,
                            Some(code),
                        )
                        .await;
                    finished += 1;
                }
                tools::JobProbeStatus::Running if trust_pid => {
                    // Genuinely still alive across the restart: leave it running and let
                    // the turn-start notification pick it up.
                    tracing::info!(job_id = %job.job_id, "background job survived the restart");
                }
                _ => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job.job_id, kumo_store::ShellJobStatus::Lost, None)
                        .await;
                    lost += 1;
                }
            }
        }

        Ok((finished, lost))
    }

    /// Runs `shell_exec`, honouring the model's `on_timeout` choice.
    async fn run_shell_exec(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
        deadline: Duration,
    ) -> Result<String, String> {
        let on_timeout = args
            .get("on_timeout")
            .and_then(|v| v.as_str())
            .unwrap_or("cancel");

        if on_timeout == "background" {
            return self.run_shell_background(ctx, args, deadline).await;
        }

        let root = self.inner.workspace_root.clone();
        let owned = args.clone();
        let json = tools::with_tool_timeout(
            "shell_exec",
            // The executor enforces its own deadline and returns partial output; this
            // outer bound only catches a wedged supervisor.
            deadline + Duration::from_secs(15),
            async move {
                let out = tools::exec_shell_exec_capped(
                    &root,
                    &owned,
                    deadline,
                    tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                )
                .await?;
                Ok(tools::shell_output_to_json_capped(
                    &out,
                    tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                    Some(deadline),
                ))
            },
        )
        .await?;

        Ok(json)
    }

    /// Starts a job that is allowed to outlive the call, waiting `deadline` before handing
    /// back a handle.
    ///
    /// Waiting first rather than returning immediately is deliberate: most commands finish
    /// quickly, and a handle costs the model an extra turn to redeem. Only work that
    /// genuinely outlives its deadline becomes a job.
    async fn run_shell_background(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
        deadline: Duration,
    ) -> Result<String, String> {
        let job_id = tools::new_job_id();
        let (output_path, sentinel_path) = tools::job_paths(&self.inner.workspace_root, &job_id);
        let spawned = tools::spawn_background_shell(
            &self.inner.workspace_root,
            args,
            &job_id,
            &output_path,
            &sentinel_path,
        )
        .await?;

        let boot_id = tools::current_boot_id();
        let starttime = spawned.pid.and_then(|p| tools::proc_starttime(p as i64));

        // Record before waiting, so a crash during the wait still leaves a job row.
        let record = kumo_store::ShellJobRecord {
            job_id: job_id.clone(),
            bot_id: Some(ctx.bot_id.clone()),
            turn_id: Some(ctx.turn_id.clone()),
            command: args
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            cwd: args
                .get("cwd")
                .and_then(|v| v.as_str())
                .unwrap_or(".")
                .to_string(),
            pid: spawned.pid.map(|p| p as i64),
            pgid: spawned.pgid,
            boot_id,
            proc_starttime: starttime,
            status: kumo_store::ShellJobStatus::Running,
            exit_code: None,
            output_path: output_path.display().to_string(),
            sentinel_path: sentinel_path.display().to_string(),
            started_at: Utc::now().to_rfc3339(),
            ended_at: None,
            last_seen_at: Some(Utc::now().to_rfc3339()),
        };
        if let Err(err) = self.inner.db.insert_shell_job(record).await {
            tracing::warn!(job_id = %job_id, error = %err, "failed to persist background job");
        }

        // Wait up to the deadline for the sentinel; a fast command never becomes a job the
        // model has to redeem.
        let wait_until = tokio::time::Instant::now() + deadline;
        loop {
            let probe = tools::probe_shell_job(
                &output_path,
                &sentinel_path,
                spawned.pid.map(|p| p as i64),
                starttime,
                tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
            );
            match probe.status {
                tools::JobProbeStatus::Exited(code) => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job_id, kumo_store::ShellJobStatus::Exited, Some(code))
                        .await;
                    return json_tool_result(serde_json::json!({
                        "status": "finished",
                        "exit_code": code,
                        "job_id": job_id,
                        "background": true,
                        "timeout_applied_seconds": deadline.as_secs(),
                        "stdout": probe.tail,
                        "output_path": output_path.display().to_string(),
                        "output_bytes": probe.output_bytes,
                        "next": if code == 0 {
                            "Command finished. Read the output above; open output_path with fs_read if you need more than the tail."
                        } else {
                            "Command finished with a non-zero exit code. Read the error above before changing anything."
                        }
                    }));
                }
                tools::JobProbeStatus::Lost => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job_id, kumo_store::ShellJobStatus::Lost, None)
                        .await;
                    return json_tool_result(serde_json::json!({
                        "status": "lost",
                        "job_id": job_id,
                        "stdout": probe.tail,
                        "output_path": output_path.display().to_string(),
                        "next": "The command disappeared without reporting an exit code. Check output_path for what it managed to write before assuming anything about the outcome."
                    }));
                }
                tools::JobProbeStatus::Running => {}
            }

            if tokio::time::Instant::now() >= wait_until {
                let _ = self.inner.db.touch_shell_job(&job_id).await;
                return json_tool_result(serde_json::json!({
                    "status": "running",
                    "job_id": job_id,
                    "background": true,
                    "timeout_applied_seconds": deadline.as_secs(),
                    "stdout": probe.tail,
                    "output_path": output_path.display().to_string(),
                    "output_bytes": probe.output_bytes,
                    "last_output_age_seconds": probe.last_output_age.map(|d| d.as_secs()),
                    "next": format!(
                        "Still running after {}s, left it in the background. Continue with other work. Call shell_job(job_id=\"{job_id}\", action=\"status\", wait_seconds=60) when you need the result. Do not start a second copy of this command while it runs.",
                        deadline.as_secs()
                    )
                }));
            }

            if ctx.cancel.is_cancelled() {
                let _ =
                    tools::kill_shell_job(spawned.pid.unwrap_or(0) as i64, Duration::from_secs(2))
                        .await;
                let _ = self
                    .inner
                    .db
                    .finish_shell_job(&job_id, kumo_store::ShellJobStatus::Killed, None)
                    .await;
                return Err("turn cancelled while waiting for the background command".to_string());
            }

            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    /// `shell_job`: report on or stop a background job.
    async fn run_shell_job(
        &self,
        _ctx: &TurnContext,
        args: &serde_json::Value,
        deadline: Duration,
    ) -> Result<String, String> {
        let job_id = args
            .get("job_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "shell_job requires non-empty string 'job_id'".to_string())?;

        let Some(record) = self
            .inner
            .db
            .get_shell_job(job_id)
            .await
            .map_err(|e| format!("failed to look up job '{job_id}': {e}"))?
        else {
            let running = self.inner.db.running_shell_jobs().await.unwrap_or_default();
            let known: Vec<String> = running.into_iter().map(|j| j.job_id).collect();
            return Err(if known.is_empty() {
                format!("unknown job '{job_id}'; there are no background jobs running")
            } else {
                format!(
                    "unknown job '{job_id}'. Running background jobs: {}",
                    known.join(", ")
                )
            });
        };

        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("status");
        let tail_bytes = args
            .get("tail_bytes")
            .and_then(|v| v.as_u64())
            .unwrap_or(8192)
            .clamp(0, 65536) as usize;
        let output_path = PathBuf::from(&record.output_path);
        let sentinel_path = PathBuf::from(&record.sentinel_path);

        if action == "kill" {
            if let Some(pid) = record.pid {
                tools::kill_shell_job(pid, Duration::from_secs(2)).await?;
            }
            let _ = self
                .inner
                .db
                .finish_shell_job(job_id, kumo_store::ShellJobStatus::Killed, None)
                .await;
            return json_tool_result(serde_json::json!({
                "status": "killed",
                "job_id": job_id,
                "command": record.command,
                "next": "The process group was stopped. A killed command may have left a partial file, a held lock, or a half-written build directory — check for that before re-running."
            }));
        }

        // `wait_seconds` is the anti-polling lever: one bounded block replaces a dozen
        // one-second status calls, each of which costs a full model turn.
        let wait = args
            .get("wait_seconds")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .min(deadline.as_secs())
            .min(300);
        let wait_until = tokio::time::Instant::now() + Duration::from_secs(wait);
        let mut observed_bytes = 0u64;

        loop {
            let probe = tools::probe_shell_job(
                &output_path,
                &sentinel_path,
                record.pid,
                record.proc_starttime,
                tail_bytes,
            );
            let terminal = !matches!(probe.status, tools::JobProbeStatus::Running);
            let grew = probe.output_bytes > observed_bytes && observed_bytes > 0;

            if terminal || grew || tokio::time::Instant::now() >= wait_until {
                self.record_probe_outcome(&record, &probe).await;
                return json_tool_result(serde_json::json!({
                    "status": match probe.status {
                        tools::JobProbeStatus::Running => "running",
                        tools::JobProbeStatus::Exited(_) => "finished",
                        tools::JobProbeStatus::Lost => "lost",
                    },
                    "job_id": job_id,
                    "command": record.command,
                    "exit_code": match probe.status {
                        tools::JobProbeStatus::Exited(code) => Some(code),
                        _ => None,
                    },
                    "stdout": probe.tail,
                    "output_path": record.output_path,
                    "output_bytes": probe.output_bytes,
                    "last_output_age_seconds": probe.last_output_age.map(|d| d.as_secs()),
                    "next": match probe.status {
                        tools::JobProbeStatus::Running => "Still running. Do not start a second copy; call again with a larger wait_seconds when you need the result.".to_string(),
                        tools::JobProbeStatus::Exited(0) => "Finished successfully. Read output_path with fs_read if you need more than this tail.".to_string(),
                        tools::JobProbeStatus::Exited(_) => "Finished with a non-zero exit code. Read the error above before changing anything.".to_string(),
                        tools::JobProbeStatus::Lost => "The process is gone but never wrote an exit code. Check output_path for what it managed to write before assuming anything.".to_string(),
                    }
                }));
            }

            observed_bytes = probe.output_bytes;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    async fn record_probe_outcome(
        &self,
        record: &kumo_store::ShellJobRecord,
        probe: &tools::JobProbe,
    ) {
        match probe.status {
            tools::JobProbeStatus::Exited(code) => {
                let _ = self
                    .inner
                    .db
                    .finish_shell_job(
                        &record.job_id,
                        kumo_store::ShellJobStatus::Exited,
                        Some(code),
                    )
                    .await;
            }
            tools::JobProbeStatus::Lost => {
                let _ = self
                    .inner
                    .db
                    .finish_shell_job(&record.job_id, kumo_store::ShellJobStatus::Lost, None)
                    .await;
            }
            tools::JobProbeStatus::Running => {
                let _ = self.inner.db.touch_shell_job(&record.job_id).await;
            }
        }
    }

    /// Builds `<system-update>` notices about this bot's background jobs.
    ///
    /// Push, not pull: a model that has to remember to poll will either forget the job or
    /// invent its result. One line at the start of every turn means the job's state is
    /// always in context without costing a tool call.
    async fn background_job_updates(&self, bot_id: &str) -> Vec<String> {
        let jobs = match self.inner.db.list_shell_jobs_for_bot(bot_id).await {
            Ok(jobs) => jobs,
            Err(err) => {
                tracing::warn!(error = %err, "failed to load background jobs for this bot");
                return Vec::new();
            }
        };

        let mut updates = Vec::new();
        for job in jobs {
            // Terminal jobs were already reported the turn they were observed; only
            // live and newly-lost jobs need attention.
            if job.status != kumo_store::ShellJobStatus::Running {
                continue;
            }
            let probe = tools::probe_shell_job(
                std::path::Path::new(&job.output_path),
                std::path::Path::new(&job.sentinel_path),
                job.pid,
                job.proc_starttime,
                2048,
            );
            let (state, advice) = match probe.status {
                tools::JobProbeStatus::Running => (
                    format!(
                        "still running ({} bytes of output, last write {}s ago)",
                        probe.output_bytes,
                        probe.last_output_age.map(|d| d.as_secs()).unwrap_or(0)
                    ),
                    format!(
                        "Call shell_job(job_id=\"{}\", action=\"status\", wait_seconds=60) when you need the result.",
                        job.job_id
                    ),
                ),
                tools::JobProbeStatus::Exited(code) => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(
                            &job.job_id,
                            kumo_store::ShellJobStatus::Exited,
                            Some(code),
                        )
                        .await;
                    (
                        format!("finished with exit code {code}"),
                        format!(
                            "Read the result with shell_job(job_id=\"{}\") or fs_read on {}.",
                            job.job_id, job.output_path
                        ),
                    )
                }
                tools::JobProbeStatus::Lost => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job.job_id, kumo_store::ShellJobStatus::Lost, None)
                        .await;
                    (
                        "stopped without reporting an exit code".to_string(),
                        format!(
                            "Do not assume it succeeded. Check {} for what it managed to write.",
                            job.output_path
                        ),
                    )
                }
            };
            updates.push(format!(
                "<system-update type=\"background_job\">job {} (`{}`): {state}. {advice}</system-update>",
                job.job_id, job.command
            ));
        }
        updates
    }

    async fn execute_single_tool(
        &self,
        ctx: &TurnContext,
        tc: &ToolCallDto,
    ) -> AgentResult<(String, bool)> {
        // on_before_tool hook
        let before_payload = serde_json::json!({
            "bot_id": ctx.bot_id,
            "bot_id": ctx.bot.id,
            "tool_name": tc.name,
            "arguments": tc.arguments,
        });
        let mut effective_args = tc.arguments.clone();
        match self
            .inner
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnBeforeTool, before_payload, |_p| async {
                Ok(HookDecision::Continue)
            })
            .await?
        {
            HookDecision::Continue => {}
            HookDecision::Block { reason } => {
                return Ok((format!("Blocked by on_before_tool hook: {reason}"), true));
            }
            HookDecision::Modify { payload } => {
                if let Some(args) = payload.get("arguments") {
                    effective_args = args.clone();
                }
            }
        }

        // Validate after hooks, so a plugin's rewritten arguments are checked too, and
        // return the failure as a tool result the model can correct from — a malformed
        // call must not become a confusing "missing argument" deep inside the executor.
        let plugin_schema = if tools::builtin_tool_schema(&tc.name).is_none() {
            self.inner
                .plugin_manager
                .list_plugin_tools()
                .await
                .into_iter()
                .find(|t| t.name == tc.name)
                .map(|t| t.parameters)
        } else {
            None
        };
        let schema = tools::builtin_tool_schema(&tc.name).or(plugin_schema);
        if let Some(schema) = schema {
            if let Err(reason) = tools::validate_tool_args_for(&tc.name, &schema, &effective_args) {
                return Ok((reason, true));
            }
        }

        // The model may extend a call's deadline when it knows the work is slow (a build, a
        // test suite, a large search). Resolved once here so every arm honours the same
        // request; clamped to `max_tool_timeout` so one call cannot outlive the process.
        let shell_default = self.inner.config.shell_timeout;
        let tool_deadline = resolve_tool_timeout(
            &effective_args,
            if tc.name == "shell_exec" {
                shell_default
            } else {
                self.inner.config.tool_timeout
            },
            self.inner.config.max_tool_timeout,
        );

        let (mut output, mut is_error) = match tc.name.as_str() {
            "fs_grep" => {
                let root = self.inner.workspace_root.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout("fs_grep", tool_deadline, async move {
                    tokio::task::spawn_blocking(move || tools::exec_fs_grep(&root, &args))
                        .await
                        .map_err(|join| format!("fs_grep task failed: {join}"))?
                })
                .await;
                split_result(out)
            }
            "fs_glob" => {
                let root = self.inner.workspace_root.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout("fs_glob", tool_deadline, async move {
                    tokio::task::spawn_blocking(move || tools::exec_fs_glob(&root, &args))
                        .await
                        .map_err(|join| format!("fs_glob task failed: {join}"))?
                })
                .await;
                split_result(out)
            }
            "fs_read" => {
                let root = self.inner.workspace_root.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout("fs_read", tool_deadline, async move {
                    tools::exec_fs_read_capped(&root, &args, tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES)
                        .await
                })
                .await;
                split_result(out)
            }
            "fs_write" => {
                let path_preview = effective_args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<unknown>");
                match self
                    .require_tool_approval(
                        ctx,
                        "fs_write",
                        ApprovalKind::FsWrite,
                        format!("Write file '{path_preview}'"),
                        effective_args.clone(),
                    )
                    .await?
                {
                    Ok(()) => {
                        let root = self.inner.workspace_root.clone();
                        let args = effective_args.clone();
                        let out = tools::with_tool_timeout("fs_write", tool_deadline, async move {
                            tools::exec_fs_write(&root, &args).await
                        })
                        .await;
                        split_result(out)
                    }
                    Err(denial) => (denial, true),
                }
            }
            "fs_edit" => {
                let path_preview = effective_args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<unknown>");
                match self
                    .require_tool_approval(
                        ctx,
                        "fs_edit",
                        ApprovalKind::FsWrite,
                        format!("Edit file '{path_preview}'"),
                        effective_args.clone(),
                    )
                    .await?
                {
                    Ok(()) => {
                        let root = self.inner.workspace_root.clone();
                        let args = effective_args.clone();
                        match tokio::task::spawn_blocking(move || tools::exec_fs_edit(&root, &args))
                            .await
                        {
                            Ok(Ok(out)) => (out, false),
                            Ok(Err(e)) => (e, true),
                            Err(join) => (format!("fs_edit task failed: {join}"), true),
                        }
                    }
                    Err(denial) => (denial, true),
                }
            }
            "shell_exec" => {
                let cmd_preview = effective_args
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<unknown>");
                match self
                    .require_tool_approval(
                        ctx,
                        "shell_exec",
                        ApprovalKind::ShellExec,
                        format!("Run shell command: {cmd_preview}"),
                        effective_args.clone(),
                    )
                    .await?
                {
                    Ok(()) => split_result(
                        self.run_shell_exec(ctx, &effective_args, tool_deadline)
                            .await,
                    ),
                    Err(denial) => (denial, true),
                }
            }
            "shell_job" => split_result(
                self.run_shell_job(ctx, &effective_args, tool_deadline)
                    .await,
            ),
            "recall_history" => {
                let memory = self.inner.memory.clone();
                let bot_id = ctx.bot_id.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout(
                    "recall_history",
                    self.inner.config.tool_timeout,
                    async move {
                        let out = tools::exec_recall_history(&memory, &bot_id, &args).await?;
                        Ok(tools::cap_tool_output(
                            out,
                            tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                        ))
                    },
                )
                .await;
                split_result(out)
            }
            "create_luau_plugin" => {
                let plugins = self.inner.plugin_manager.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout(
                    "create_luau_plugin",
                    self.inner.config.tool_timeout,
                    async move { tools::exec_create_luau_plugin(&plugins, &args).await },
                )
                .await;
                split_result(out)
            }
            "bot_list" => {
                if ctx.bot.role != BotRole::Primary {
                    ("bot_list is restricted to Primary bots".to_string(), true)
                } else {
                    match self.inner.bot_manager.list_bots().await {
                        Ok(bots) => (serde_json::to_string_pretty(&bots)?, false),
                        Err(e) => (e.to_string(), true),
                    }
                }
            }
            "bot_delegate" => {
                if ctx.bot.role != BotRole::Primary && ctx.delegation_depth == 0 {
                    (
                        "bot_delegate is restricted to Primary bots".to_string(),
                        true,
                    )
                } else {
                    let this = self.clone();
                    let ctx_owned = ctx.clone();
                    let args = effective_args.clone();
                    // A delegated turn runs its own loop, so it needs the same bound as any
                    // other tool rather than being able to stall the parent indefinitely.
                    let out = tools::with_tool_timeout(
                        "bot_delegate",
                        self.inner.config.tool_timeout,
                        async move { this.exec_bot_delegate(&ctx_owned, &args).await },
                    )
                    .await;
                    split_result(out)
                }
            }
            "bot_stop" => {
                if ctx.bot.role != BotRole::Primary {
                    ("bot_stop is restricted to Primary bots".to_string(), true)
                } else {
                    let target_bot = effective_args
                        .get("bot_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let stopped = self.cancel_turn(target_bot);
                    (
                        json!({ "bot_id": target_bot, "cancelled": stopped }).to_string(),
                        false,
                    )
                }
            }
            "bot_set_primary" => {
                if ctx.bot.role != BotRole::Primary {
                    (
                        "bot_set_primary is restricted to Primary bots".to_string(),
                        true,
                    )
                } else {
                    let needle = effective_args
                        .get("bot_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    match self.inner.bot_manager.find_bot_by_id_or_name(needle).await {
                        Ok(Some(target)) => {
                            match self.inner.bot_manager.set_primary(&target.id).await {
                                Ok(promoted) => {
                                    if let Ok(roster) = self.inner.bot_manager.list_bots().await {
                                        self.push_system_update(
                                            &ctx.bot_id,
                                            format_roster_update(&roster),
                                        );
                                    }
                                    (serde_json::to_string_pretty(&promoted)?, false)
                                }
                                Err(e) => (e.to_string(), true),
                            }
                        }
                        Ok(None) => (format!("bot '{needle}' not found"), true),
                        Err(e) => (e.to_string(), true),
                    }
                }
            }
            "switch_model" => split_result(self.exec_switch_model(ctx, &effective_args).await),
            other => {
                // Check dynamic Luau plugin tools first, then ExternalToolProvider (MCP).
                let plugin_tools = self.inner.plugin_manager.list_plugin_tools().await;
                if plugin_tools.iter().any(|t| t.name == other) {
                    let plugins = self.inner.plugin_manager.clone();
                    let name = other.to_string();
                    let args = effective_args.clone();
                    let out = tools::with_tool_timeout(
                        other,
                        self.inner.config.tool_timeout,
                        async move {
                            let val = plugins
                                .invoke_plugin_tool(&name, args)
                                .await
                                .map_err(|e| format!("plugin tool '{name}' error: {e}"))?;
                            let text = serde_json::to_string_pretty(&val).map_err(|e| {
                                format!("plugin tool '{name}' returned unserializable value: {e}")
                            })?;
                            Ok(tools::cap_tool_output(
                                text,
                                tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                            ))
                        },
                    )
                    .await;
                    split_result(out)
                } else {
                    let ext = self
                        .inner
                        .external_tools
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    if let Some(provider) = ext {
                        let name = other.to_string();
                        let args = effective_args.clone();
                        let out = tools::with_tool_timeout(
                            other,
                            self.inner.config.tool_timeout,
                            async move {
                                let text = provider
                                    .call_tool(&name, args)
                                    .await
                                    .map_err(|e| format!("external tool '{name}' error: {e}"))?;
                                Ok(tools::cap_tool_output(
                                    text,
                                    tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                                ))
                            },
                        )
                        .await;
                        split_result(out)
                    } else {
                        (format!("unknown tool '{other}'"), true)
                    }
                }
            }
        };

        // on_after_tool hook
        let after_payload = serde_json::json!({
            "bot_id": ctx.bot_id,
            "bot_id": ctx.bot.id,
            "tool_name": tc.name,
            "output": output,
            "is_error": is_error,
        });
        if let Ok(HookDecision::Modify { payload }) = self
            .inner
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnAfterTool, after_payload, |_p| async {
                Ok(HookDecision::Continue)
            })
            .await
        {
            if let Some(new_out) = payload.get("output").and_then(|v| v.as_str()) {
                output = new_out.to_string();
            }
            if let Some(err_flag) = payload.get("is_error").and_then(|v| v.as_bool()) {
                is_error = err_flag;
            }
        }

        Ok((output, is_error))
    }

    /// Executes `switch_model`.
    ///
    /// Validation, in order: the target rail must be in the static catalog
    /// table, a Vault key must exist for API-key rails, and the model should
    /// appear in the rail's live model list (best-effort: a mismatch or an
    /// unreachable lister produces a warning in the result, never a refusal,
    /// because a stale list must not strand the model). The catalog default
    /// base URL is always forced; a model-supplied `base_url` is ignored.
    /// Staying on the same rail needs no approval; changing rails goes
    /// through the Approval Gate (`ApprovalKind::Custom`). At most 2
    /// successful switches per turn.
    async fn exec_switch_model(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let model = args
            .get("model")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "switch_model requires a non-empty 'model'".to_string())?
            .to_string();
        let current = rail_target_for_bot(&ctx.bot);
        let target = match args
            .get("provider")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => parse_rail_target(raw, &ctx.bot).ok_or_else(|| {
                format!(
                    "switch_model: unknown provider '{raw}'; use one of token_harbor, acp_opencode, acp_antigravity, copilot_sdk, open_ai_compat, anthropic"
                )
            })?,
            None => current
                .ok_or_else(|| "switch_model: cannot determine the current rail".to_string())?,
        };
        if let Ok(guard) = ctx.route_switches.lock() {
            if *guard >= 2 {
                return Err(
                    "switch_model refused: limit of 2 switches per turn reached".to_string()
                );
            }
        }
        let candidates = vault_candidates_for_target(&target, &ctx.bot.id);
        let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
        let secret = self
            .find_first_secret(&candidate_refs)
            .map_err(|e| e.to_string())?;
        let is_api_key_rail = matches!(
            target.kind,
            ProviderKind::TokenHarbor | ProviderKind::OpenAiCompat | ProviderKind::Anthropic
        );
        if is_api_key_rail && secret.is_none() {
            let expected = candidates
                .iter()
                .find(|c| !c.starts_with("bot_"))
                .cloned()
                .unwrap_or_default();
            return Err(format!(
                "switch_model refused: missing Vault key '{expected}' for rail {}",
                target.rail_id
            ));
        }
        let warning = self
            .verify_switch_model_listed(&target, &model, secret.as_deref())
            .await;
        let same_rail =
            current.is_some_and(|c| c.kind == target.kind && c.acp_preset == target.acp_preset);
        if !same_rail {
            match self
                .require_tool_approval(
                    ctx,
                    "switch_model",
                    ApprovalKind::Custom,
                    format!(
                        "Switch model route to rail={} model={model}",
                        target.rail_id
                    ),
                    args.clone(),
                )
                .await
                .map_err(|e| e.to_string())?
            {
                Ok(()) => {}
                Err(denial) => return Err(denial),
            }
        }
        let user_base_url = args
            .get("base_url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut routed = ctx.bot.clone();
        routed.provider = target.kind;
        routed.model = model.clone();
        routed.base_url = target.default_base_url.map(str::to_string);
        routed.provider_config =
            provider_config_for_target(&target, ctx.bot.provider_config.clone());
        let switches_used = {
            let mut guard = ctx
                .route_switches
                .lock()
                .map_err(|_| "switch_model counter poisoned".to_string())?;
            if *guard >= 2 {
                return Err(
                    "switch_model refused: limit of 2 switches per turn reached".to_string()
                );
            }
            *guard += 1;
            *guard
        };
        self.set_bot_route(&ctx.bot_id, routed.clone());
        let from_rail = current.map(|c| c.rail_id).unwrap_or("unknown");
        self.push_system_update(
            &ctx.bot_id,
            route_switch_block(&routed, from_rail, "switch_model"),
        );
        let base_url_ignored = user_base_url
            .as_deref()
            .is_some_and(|u| Some(u) != routed.base_url.as_deref());
        serde_json::to_string_pretty(&json!({
            "status": "switched",
            "rail_id": target.rail_id,
            "provider": format!("{:?}", target.kind),
            "model": model,
            "base_url": routed.base_url,
            "base_url_source": "catalog_default",
            "user_base_url_ignored": base_url_ignored,
            "warning": warning,
            "switches_used": switches_used,
            "switch_limit_per_turn": 2,
            "applies": "next_model_call"
        }))
        .map_err(|e| e.to_string())
    }

    /// Best-effort live model-list check for `switch_model`. Returns a
    /// warning when the model is not listed or the list cannot be fetched;
    /// `None` when the model is listed (or is a rail-level `auto` alias).
    /// Never blocks a switch: the live list is a hint, not a gate.
    async fn verify_switch_model_listed(
        &self,
        target: &RailTarget,
        model: &str,
        secret: Option<&str>,
    ) -> Option<String> {
        if model.eq_ignore_ascii_case("auto") || model.eq_ignore_ascii_case("default") {
            return None;
        }
        let check = async {
            match target.kind {
                ProviderKind::AcpExternal => {
                    let preset = target.acp_preset.unwrap_or(AcpPreset::OpenCode);
                    let mgr = self
                        .inner
                        .external_agents
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    match mgr {
                        Some(mgr) => mgr
                            .list_acp_models(preset, None)
                            .await
                            .ok()
                            .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>()),
                        None => None,
                    }
                }
                ProviderKind::CopilotSdk => {
                    let mgr = self
                        .inner
                        .external_agents
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    match mgr {
                        Some(mgr) => mgr
                            .list_copilot_models()
                            .await
                            .ok()
                            .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>()),
                        None => None,
                    }
                }
                ProviderKind::TokenHarbor | ProviderKind::OpenAiCompat => {
                    let base = target.default_base_url?;
                    let key = secret?;
                    fetch_openai_models(base, key)
                        .await
                        .ok()
                        .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>())
                }
                ProviderKind::Anthropic => {
                    let base = target.default_base_url?;
                    let key = secret?;
                    fetch_anthropic_models(base, key)
                        .await
                        .ok()
                        .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>())
                }
            }
        };
        let listed: Option<Vec<String>> = tokio::time::timeout(Duration::from_secs(15), check)
            .await
            .unwrap_or_default();
        match listed {
            Some(ids) if !ids.is_empty() && !ids.iter().any(|id| id == model) => Some(format!(
                "model '{model}' was not in the live {} model list; switching anyway",
                target.rail_id
            )),
            Some(_) => None,
            None => Some(format!(
                "could not verify model '{model}' against the live {} model list; switching anyway",
                target.rail_id
            )),
        }
    }
    async fn exec_bot_delegate(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let target_needle = args
            .get("target_bot")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "bot_delegate requires 'target_bot'".to_string())?;
        let prompt = args
            .get("prompt")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "bot_delegate requires 'prompt'".to_string())?;

        let target_bot = self
            .inner
            .bot_manager
            .find_bot_by_id_or_name(target_needle)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("target bot '{target_needle}' not found"))?;

        let next_depth = validate_delegation(&ctx.bot, &target_bot, ctx.delegation_depth)
            .map_err(|e| e.to_string())?;

        let worker_bot_id = target_bot.id.clone();

        // A delegated turn re-enters `run_turn_with_options`, which takes the target
        // bot's lock and lands in the target bot's own chat. Targeting the calling bot
        // would wait on a lock this task already holds, so it must be rejected first.
        if worker_bot_id == ctx.bot_id {
            return Err(AgentError::DelegationToSelf(worker_bot_id).to_string());
        }

        let res = Box::pin(self.run_turn_with_options(&worker_bot_id, prompt, next_depth))
            .await
            .map_err(|e| format!("delegated turn failed: {e}"))?;

        let messages = self
            .inner
            .db
            .list_messages(&worker_bot_id)
            .await
            .map_err(|e| e.to_string())?;
        let final_reply = messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::Assistant)
            .map(|m| m.content_text.clone())
            .unwrap_or_default();

        Ok(json!({
            "target_bot_id": target_bot.id,
            "target_bot_name": target_bot.name,
            "turn_id": res.turn_id,
            "delegation_depth": next_depth,
            "response": final_reply,
        })
        .to_string())
    }

    /// Records a durable "allow always" policy so the same action stops prompting.
    pub async fn set_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
        scope: &str,
        pattern: Option<&str>,
    ) -> AgentResult<()> {
        self.inner
            .db
            .upsert_tool_policy(bot_id, tool_name, scope, pattern)
            .await?;
        Ok(())
    }

    /// True when a stored policy already permits this action, so no prompt is needed.
    async fn tool_policy_allows(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        args: &serde_json::Value,
    ) -> bool {
        let policy = match self
            .inner
            .db
            .find_tool_policy(Some(&ctx.bot.id), tool_name)
            .await
        {
            Ok(Some(p)) => p,
            _ => return false,
        };

        // A policy may pin an argument prefix (e.g. an approved command family); when it
        // does, the candidate must still match or the user gets prompted.
        match policy.pattern.as_deref() {
            None => true,
            Some(needle) => {
                let candidate = args
                    .get("command")
                    .or_else(|| args.get("path"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                candidate.starts_with(needle)
            }
        }
    }

    /// Wraps an approval-gated tool: reuses a stored policy, otherwise prompts.
    async fn require_tool_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        if self.tool_policy_allows(ctx, tool_name, &args).await {
            return Ok(Ok(()));
        }
        self.await_tool_approval(ctx, kind, summary, args).await
    }

    async fn await_tool_approval(
        &self,
        ctx: &TurnContext,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        // Subscribe BEFORE requesting approval so no resolution broadcast can be missed.
        let mut rx = self.inner.event_tx.subscribe();
        let apr = self
            .inner
            .approval_gate
            .request_approval(Some(ctx.bot.id.clone()), kind, summary, payload)
            .await?;

        // Check immediately in case an external handler resolved synchronously.
        if let Some(existing) = self.inner.approval_gate.get(&apr.id).await? {
            if existing.status != ApprovalStatus::Pending {
                return Ok(map_approval_status(existing.status, &apr.id));
            }
        }

        let deadline = tokio::time::sleep(self.inner.config.approval_wait_timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "cancelled").await;
                    return Err(AgentError::Cancelled(ctx.turn_id.clone()));
                }
                _ = &mut deadline => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "timeout").await;
                    return Ok(Err(format!("pending_approval:{} (timed out waiting for decision)", apr.id)));
                }
                recv_res = rx.recv() => {
                    match recv_res {
                        Ok(env) => {
                            if let EventKind::ApprovalResolved { approval } = env.kind {
                                if approval.id == apr.id {
                                    return Ok(map_approval_status(approval.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            if let Some(latest) = self.inner.approval_gate.get(&apr.id).await? {
                                if latest.status != ApprovalStatus::Pending {
                                    return Ok(map_approval_status(latest.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            return Ok(Err(format!("pending_approval:{} (event channel closed)", apr.id)));
                        }
                    }
                }
            }
        }
    }

    async fn collect_tools_for_bot(&self, bot: &BotProfile) -> Vec<ChatToolDef> {
        let mut registry = ToolRegistry::new();

        for def in tools::builtin_tool_defs_including_fs_edit() {
            // A malformed builtin name is a programming error, not a runtime condition.
            let _ = registry.insert(def, ToolSource::Builtin);
        }

        if bot.role == BotRole::Primary {
            for def in primary_management_tool_defs() {
                let _ = registry.insert(def, ToolSource::Management);
            }
        }

        let plugin_tools = self.inner.plugin_manager.list_plugin_tools().await;
        for pt in plugin_tools {
            let allowed = bot.enabled_plugins.is_empty()
                || bot.enabled_plugins.iter().any(|p| p == &pt.plugin_id);
            if !allowed {
                continue;
            }
            let source = ToolSource::Plugin(pt.plugin_id.clone());
            if let Err(reason) = registry.insert(
                ChatToolDef {
                    name: pt.name,
                    description: pt.description,
                    input_schema: pt.parameters,
                },
                source,
            ) {
                tracing::warn!(
                    plugin = %pt.plugin_id,
                    reason = %reason,
                    "skipping plugin tool that collides with another tool"
                );
            }
        }

        let ext = self
            .inner
            .external_tools
            .read()
            .ok()
            .and_then(|g| g.clone());
        if let Some(provider) = ext {
            for def in provider.list_tools().await {
                if let Err(reason) = registry.insert(def, ToolSource::Mcp("mcp".to_string())) {
                    tracing::warn!(reason = %reason, "skipping MCP tool that collides");
                }
            }
        }

        // Sorted output keeps the serialized tool block byte-stable across iterations,
        // which is what lets the provider's prompt cache hit on the prefix.
        if registry.is_empty() {
            tracing::warn!(bot_id = %bot.id, "bot has no tools registered");
        } else {
            tracing::debug!(bot_id = %bot.id, tools = registry.len(), "resolved tool set");
        }
        registry.into_sorted_vec()
    }

    fn resolve_provider(&self, bot: &BotProfile) -> AgentResult<Arc<dyn ModelProvider>> {
        if let Ok(guard) = self.inner.custom_providers.read() {
            if let Some(p) = guard.get(&bot.id) {
                return Ok(Arc::clone(p));
            }
        }

        match bot.provider {
            ProviderKind::OpenAiCompat => {
                let api_key = self.find_first_secret(&[
                    &format!("bot_{}", bot.id),
                    "openai_api_key",
                    "openrouter_api_key",
                    "deepseek_api_key",
                    "openai",
                ])?;
                let is_local = bot
                    .base_url
                    .as_deref()
                    .map(|u| u.contains("localhost") || u.contains("127.0.0.1"))
                    .unwrap_or(false);
                let key = match api_key {
                    Some(k) => k,
                    None if is_local => String::new(),
                    None => {
                        return Err(AgentError::MissingProviderKey("openai_api_key".to_string()));
                    }
                };
                Ok(Arc::new(OpenAiCompatProvider::new(
                    key,
                    bot.base_url.clone(),
                )))
            }
            ProviderKind::Anthropic => {
                let api_key = self
                    .find_first_secret(&[
                        &format!("bot_{}", bot.id),
                        "anthropic_api_key",
                        "anthropic",
                    ])?
                    .ok_or_else(|| {
                        AgentError::MissingProviderKey("anthropic_api_key".to_string())
                    })?;
                Ok(Arc::new(AnthropicProvider::new(
                    api_key,
                    bot.base_url.clone(),
                )))
            }
            ProviderKind::TokenHarbor => {
                let api_key = self
                    .find_first_secret(&[
                        &format!("bot_{}", bot.id),
                        "tokenharbor_api_key",
                        "tokenharbor",
                    ])?
                    .ok_or_else(|| {
                        AgentError::MissingProviderKey("tokenharbor_api_key".to_string())
                    })?;
                Ok(build_tokenharbor_provider(
                    api_key,
                    bot.base_url.as_deref(),
                    bot.provider_config.as_ref(),
                ))
            }
            ProviderKind::AcpExternal | ProviderKind::CopilotSdk => {
                Err(AgentError::Provider(ProviderError::External(format!(
                    "provider {:?} is executed by ExternalAgentManager, not ModelProvider",
                    bot.provider
                ))))
            }
        }
    }

    fn find_first_secret(&self, candidates: &[&str]) -> AgentResult<Option<String>> {
        for key in candidates {
            if let Some(val) = self.inner.vault.get_secret(key)? {
                return Ok(Some(val));
            }
        }
        Ok(None)
    }

    fn drain_system_updates(&self, bot_id: &str) -> Vec<String> {
        let Ok(mut guard) = self.inner.system_updates.lock() else {
            return Vec::new();
        };
        let Some(queue) = guard.get_mut(bot_id) else {
            return Vec::new();
        };
        // The usage meter deliberately goes last so the model reads live spend after any
        // other update, and so the tail block is always the freshest meter.
        let (mut rest, mut meters): (Vec<String>, Vec<String>) = queue
            .drain(..)
            .partition(|update| !is_usage_meter_block(update));
        rest.append(&mut meters);
        rest
    }

    fn emit_ephemeral_event(&self, bot_id: Option<String>, kind: EventKind) {
        let _ = self.inner.event_tx.send(EventEnvelope {
            event_id: 0,
            bot_id,
            kind,
            created_at: Utc::now().to_rfc3339(),
        });
    }

    async fn emit_persisted_event(&self, bot_id: Option<&str>, kind: &EventKind) {
        if let Ok(env) = self.inner.db.append_event(bot_id, kind).await {
            let _ = self.inner.event_tx.send(env);
        }
    }
}

fn map_approval_status(status: ApprovalStatus, approval_id: &str) -> Result<(), String> {
    match status {
        ApprovalStatus::Approved => Ok(()),
        ApprovalStatus::Denied => Err(format!("Action denied by user (approval_id={approval_id})")),
        ApprovalStatus::Expired => Err(format!("Approval expired (approval_id={approval_id})")),
        ApprovalStatus::Pending => Err(format!("pending_approval:{approval_id}")),
    }
}

/// Static catalog row for one rail.
///
/// One table drives `switch_model` validation, the host exhaustion reroute
/// and catalog-default base URLs, so the three can never disagree about
/// what a rail id means. Ids, defaults and base URLs mirror the live
/// provider catalog (`kumo_provider::build_provider_catalog`); the live
/// catalog is not built per switch because building it probes CLIs and the
/// network, which a tool call must not do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RailTarget {
    rail_id: &'static str,
    kind: ProviderKind,
    acp_preset: Option<AcpPreset>,
    default_base_url: Option<&'static str>,
    default_model: &'static str,
}

const ALL_RAIL_TARGETS: &[RailTarget] = &[
    RailTarget {
        rail_id: "token_harbor",
        kind: ProviderKind::TokenHarbor,
        acp_preset: None,
        default_base_url: Some(TOKENHARBOR_OPENAI_BASE_URL),
        default_model: "deepseek-v4.1-flash:free",
    },
    RailTarget {
        rail_id: "acp_opencode",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::OpenCode),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "acp_antigravity",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::Antigravity),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "copilot_sdk",
        kind: ProviderKind::CopilotSdk,
        acp_preset: None,
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "open_ai_compat",
        kind: ProviderKind::OpenAiCompat,
        acp_preset: None,
        default_base_url: Some(DEFAULT_OPENAI_BASE_URL),
        default_model: "gpt-4o",
    },
    RailTarget {
        rail_id: "anthropic",
        kind: ProviderKind::Anthropic,
        acp_preset: None,
        default_base_url: Some(DEFAULT_ANTHROPIC_BASE_URL),
        default_model: "claude-sonnet-4-20250514",
    },
];

fn rail_target_by_id(rail_id: &str) -> Option<RailTarget> {
    ALL_RAIL_TARGETS
        .iter()
        .find(|t| t.rail_id == rail_id)
        .copied()
}

/// The catalog target describing a bot's current route, if it has one.
fn rail_target_for_bot(bot: &BotProfile) -> Option<RailTarget> {
    match bot.provider {
        ProviderKind::TokenHarbor => rail_target_by_id("token_harbor"),
        ProviderKind::CopilotSdk => rail_target_by_id("copilot_sdk"),
        ProviderKind::OpenAiCompat => rail_target_by_id("open_ai_compat"),
        ProviderKind::Anthropic => rail_target_by_id("anthropic"),
        ProviderKind::AcpExternal => {
            let preset = bot
                .provider_config
                .as_ref()
                .and_then(|c| c.acp_preset)
                .unwrap_or(AcpPreset::OpenCode);
            match preset {
                AcpPreset::Antigravity => rail_target_by_id("acp_antigravity"),
                _ => rail_target_by_id("acp_opencode"),
            }
        }
    }
}

/// Parses a `switch_model` provider argument: a rail id, a ProviderKind
/// name (Debug or snake_case), or a close alias. Case and separators are
/// ignored so `TokenHarbor`, `token_harbor` and `tokenharbor` agree.
fn parse_rail_target(input: &str, current: &BotProfile) -> Option<RailTarget> {
    let normalized: String = input
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "tokenharbor" => rail_target_by_id("token_harbor"),
        "acpopencode" | "opencode" => rail_target_by_id("acp_opencode"),
        "acpantigravity" | "antigravity" | "agy" => rail_target_by_id("acp_antigravity"),
        "copilotsdk" | "copilot" => rail_target_by_id("copilot_sdk"),
        "openaicompat" | "openaicompatible" | "openai" => rail_target_by_id("open_ai_compat"),
        "anthropic" => rail_target_by_id("anthropic"),
        "acpexternal" => {
            if current.provider == ProviderKind::AcpExternal {
                rail_target_for_bot(current)
            } else {
                rail_target_by_id("acp_opencode")
            }
        }
        _ => rail_target_by_id(input.trim()),
    }
}

/// Vault secret candidates for a rail, bot-specific key first (the same
/// pattern `resolve_provider` uses). ACP rails without a Vault key (the
/// Antigravity CLI authenticates via its own OAuth sign-in) yield only the
/// bot-specific candidate, and possibly none at all.
fn vault_candidates_for_target(target: &RailTarget, bot_id: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if !bot_id.trim().is_empty() {
        keys.push(format!("bot_{bot_id}"));
    }
    match target.kind {
        ProviderKind::TokenHarbor => {
            keys.push("tokenharbor_api_key".to_string());
            keys.push("tokenharbor".to_string());
        }
        ProviderKind::OpenAiCompat => {
            keys.push("openai_api_key".to_string());
            keys.push("openrouter_api_key".to_string());
            keys.push("deepseek_api_key".to_string());
            keys.push("openai".to_string());
        }
        ProviderKind::Anthropic => {
            keys.push("anthropic_api_key".to_string());
            keys.push("anthropic".to_string());
        }
        ProviderKind::CopilotSdk => {
            keys.push("github_copilot_token".to_string());
            keys.push("github_token".to_string());
        }
        ProviderKind::AcpExternal => {
            if target.rail_id == "acp_opencode" {
                keys.push("opencode_api_key".to_string());
            }
        }
    }
    keys
}

/// Stored provider spellings under which quota rows for a rail may exist:
/// the ProviderKind Debug name (written by the agent loop) and the rail id
/// (written by probes). Both must be read or windows appear to vanish.
fn provider_keys_for_rail(rail_id: &str) -> Vec<&'static str> {
    match rail_id {
        "token_harbor" => vec!["TokenHarbor", "token_harbor"],
        "copilot_sdk" => vec!["CopilotSdk", "copilot_sdk"],
        "acp_opencode" => vec!["AcpExternal", "acp_opencode"],
        "acp_antigravity" => vec!["acp_antigravity"],
        "open_ai_compat" => vec!["OpenAiCompat"],
        "anthropic" => vec!["Anthropic"],
        _ => Vec::new(),
    }
}

fn quota_is_exhausted(obs: &QuotaObservation) -> bool {
    if obs.remaining_percentage.is_some_and(|pct| pct <= 5.0) {
        return true;
    }
    matches!((obs.used, obs.size), (Some(used), Some(size)) if size > 0 && used >= size)
}

fn quota_has_room(obs: &QuotaObservation) -> bool {
    obs.is_unlimited
        || obs.remaining_percentage.is_some_and(|pct| pct > 5.0)
        || matches!((obs.used, obs.size), (Some(used), Some(size)) if used < size)
}

/// Provider config for a switched route: ACP preset from the target rail,
/// wire protocol preserved only when staying on TokenHarbor, working
/// directory preserved. Model-bound extras (effort, agent, args) are
/// dropped rather than carried onto a model that may reject them.
fn provider_config_for_target(
    target: &RailTarget,
    current: Option<ProviderConfig>,
) -> Option<ProviderConfig> {
    let cur = current.unwrap_or_default();
    Some(ProviderConfig {
        wire_protocol: if target.kind == ProviderKind::TokenHarbor {
            cur.wire_protocol
        } else {
            None
        },
        acp_preset: target.acp_preset,
        acp_command: None,
        acp_args: None,
        acp_agent: None,
        acp_effort: None,
        acp_sandbox: None,
        working_dir: cur.working_dir,
    })
}

/// The `<system-update type="route_switch">` announcement queued when a
/// route changes. Queued at the message tail like every other update; the
/// system prompt prefix is never modified.
fn route_switch_block(bot: &BotProfile, from_rail: &str, reason: &str) -> String {
    let to_rail = rail_target_for_bot(bot)
        .map(|t| t.rail_id)
        .unwrap_or("unknown");
    format!("<system-update type=\"route_switch\">model route switched ({reason}): rail {from_rail} -> {to_rail} provider={:?} model={} base_url={}. Applies from the next model call; system prompt prefix unchanged.</system-update>", bot.provider, bot.model, bot.base_url.as_deref().unwrap_or("(rail default)"))
}
/// True when a queued system update is a usage-meter block (and so may be replaced).
fn is_usage_meter_block(text: &str) -> bool {
    text.trim_start()
        .starts_with("<system-update type=\"usage_meter\">")
}

/// Hook payload shape for turn usage. Plain JSON so Luau meters need no `kumo-proto` change.
fn turn_usage_json(turn: &TurnUsage) -> serde_json::Value {
    json!({
        "prompt": turn.normalized.uncached_input,
        "completion": turn.normalized.output,
        "cached": turn.normalized.cache_read,
        "cache_creation": turn.normalized.cache_write,
        "normalized": {
            "uncached_input": turn.normalized.uncached_input,
            "cache_read": turn.normalized.cache_read,
            "cache_write": turn.normalized.cache_write,
            "output": turn.normalized.output,
        },
        "est_cost_usd": turn.est_cost_usd,
        "estimated": turn.estimated,
        "calls": turn.calls,
        "source": turn.source.as_str(),
    })
}

fn tool_batch_signature(calls: &[ToolCallDto]) -> String {
    serde_json::to_string(
        &calls
            .iter()
            .map(|c| (&c.name, &c.arguments))
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default()
}

fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count();
    chars.div_ceil(4).max(1) as u32
}

/// Serializes a tool result, mapping a serialization failure into the tool's error channel.
fn json_tool_result(value: serde_json::Value) -> Result<String, String> {
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

/// Maps a tool's `Result<String, String>` onto the dispatcher's `(output, is_error)` pair.
fn split_result(result: Result<String, String>) -> (String, bool) {
    match result {
        Ok(out) => (out, false),
        Err(err) => (err, true),
    }
}

/// Resolves the deadline for one tool call.
///
/// A tool may pass `timeout_seconds` to extend or shorten its own limit — this is how a
/// model asks for enough time to run a real build without every other call inheriting that
/// budget. The request is clamped to `max_tool_timeout` rather than rejected, so a model
/// asking for something unreasonably large still gets a usable call instead of an error it
/// would only retry.
fn resolve_tool_timeout(
    args: &serde_json::Value,
    default_timeout: Duration,
    max_timeout: Duration,
) -> Duration {
    let requested = args
        .get("timeout_seconds")
        .and_then(|v| v.as_u64())
        .filter(|secs| *secs > 0)
        .map(Duration::from_secs);

    match requested {
        Some(d) => d.min(max_timeout.max(Duration::from_secs(1))),
        None => default_timeout.min(max_timeout.max(Duration::from_secs(1))),
    }
}

/// Journal step numbering: 1000 slots per iteration so a tool batch can be recorded
/// without renumbering later steps.
fn journal_step_index(iteration: usize, slot: usize) -> i64 {
    (iteration as i64) * 1000 + slot as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use kumo_memory::MemoryConfig;
    use kumo_proto::{ApprovalDecision, CreateBotRequest, DecideApprovalRequest};
    use kumo_provider::{MockProvider, MockTurn, NormalizedUsage};

    struct AgentTestEnv {
        dir: PathBuf,
        db: Db,
        gate: ApprovalGate,
        plugins: PluginManager,
        bots: BotManager,
        agent: AgentLoop,
        event_tx: broadcast::Sender<EventEnvelope>,
        primary_bot: BotProfile,
        bot_id: String,
        vault: Vault,
        workspace: PathBuf,
    }

    impl AgentTestEnv {
        async fn new(label: &str, config: AgentConfig) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("kumo_agent_{label}_{}", Uuid::new_v4().simple()));
            let workspace = dir.join("workspace");
            let plugins_dir = dir.join("plugins");
            // Tests write files directly under `dir`, so create it explicitly instead of
            // relying on the subdirectory creates below to materialize it as a side effect.
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::create_dir_all(&workspace).unwrap();
            std::fs::create_dir_all(&plugins_dir).unwrap();

            let db = Db::open_in_memory().unwrap();
            let vault = Vault::open(dir.join("vault.json"), Some("agent-test-key")).unwrap();
            let (event_tx, _rx) = broadcast::channel(128);
            let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
            let plugins = PluginManager::new(
                &plugins_dir,
                db.clone(),
                vault.clone(),
                gate.clone(),
                event_tx.clone(),
            );
            let memory = MemoryEngine::new(
                db.clone(),
                plugins.clone(),
                event_tx.clone(),
                MemoryConfig::default(),
            );
            let bots = BotManager::new(db.clone(), event_tx.clone());
            let primary_bot = bots
                .create_bot(CreateBotRequest {
                    name: "Kumo Prime".into(),
                    role: Some(BotRole::Primary),
                    provider: ProviderKind::OpenAiCompat,
                    model: "test-default".into(),
                    base_url: Some("http://localhost:11434/v1".into()),
                    provider_config: None,
                    system_prompt: concat!(
                        "You are Kumo Prime, the primary assistant running inside KumoBot. ",
                        "Use tools carefully, respect approvals, and delegate specialized tasks to worker bots when helpful."
                    )
                    .to_string(),
                    is_primary: Some(true),
                    enabled_plugins: Some(Vec::new()),
                    max_delegation_depth: Some(3),
                    appearance: None,
                })
                .await
                .unwrap();

            let primary_bot_id = primary_bot.id.clone();

            let agent = AgentLoop::new(
                db.clone(),
                vault.clone(),
                gate.clone(),
                plugins.clone(),
                memory,
                bots.clone(),
                event_tx.clone(),
                workspace.clone(),
                config,
            );

            Self {
                dir,
                db,
                gate,
                plugins,
                bots,
                agent,
                event_tx,
                primary_bot,
                bot_id: primary_bot_id,
                vault,
                workspace,
            }
        }
    }

    impl Drop for AgentTestEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    struct ZeroUsageProvider;

    /// Anthropic-shaped provider that reports the cache-exclusive usage split, including a
    /// non-zero cache write. Used to prove cache-write tokens survive into the bot line.
    struct CacheWriteProvider {
        cache_write: u64,
    }

    #[async_trait]
    impl ModelProvider for CacheWriteProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Anthropic
        }

        fn name(&self) -> &str {
            "anthropic-cache-write"
        }

        fn usage_accounting(&self) -> kumo_provider::UsageAccounting {
            kumo_provider::UsageAccounting::ExclusiveCached
        }

        async fn stream_chat(
            &self,
            _req: ProviderRequest,
            tx: mpsc::Sender<ProviderStreamChunk>,
        ) -> kumo_provider::ProviderResult<()> {
            let _ = tx
                .send(ProviderStreamChunk::TextDelta {
                    text: "Cached reply.".into(),
                })
                .await;
            let _ = tx
                .send(ProviderStreamChunk::Usage(kumo_provider::ProviderUsage {
                    prompt_tokens: 900,
                    completion_tokens: 200,
                    cached_tokens: 12_000,
                    cache_creation_tokens: self.cache_write,
                }))
                .await;
            let _ = tx
                .send(ProviderStreamChunk::Done {
                    stop_reason: Some("end_turn".into()),
                })
                .await;
            Ok(())
        }
    }

    #[async_trait]
    impl ModelProvider for ZeroUsageProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::OpenAiCompat
        }

        fn name(&self) -> &str {
            "zero-usage"
        }

        async fn stream_chat(
            &self,
            _req: ProviderRequest,
            tx: mpsc::Sender<ProviderStreamChunk>,
        ) -> kumo_provider::ProviderResult<()> {
            let _ = tx
                .send(ProviderStreamChunk::TextDelta {
                    text: "Reply without telemetry.".into(),
                })
                .await;
            // A provider that reports nothing at all: all four counters stay zero.
            let _ = tx
                .send(ProviderStreamChunk::Usage(
                    kumo_provider::ProviderUsage::default(),
                ))
                .await;
            let _ = tx
                .send(ProviderStreamChunk::Done {
                    stop_reason: Some("end_turn".into()),
                })
                .await;
            Ok(())
        }
    }

    struct SlowStreamingProvider;

    #[async_trait]
    impl ModelProvider for SlowStreamingProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::OpenAiCompat
        }

        fn name(&self) -> &str {
            "slow-mock"
        }

        async fn stream_chat(
            &self,
            _req: ProviderRequest,
            tx: mpsc::Sender<ProviderStreamChunk>,
        ) -> kumo_provider::ProviderResult<()> {
            let _ = tx
                .send(ProviderStreamChunk::TextDelta {
                    text: "Starting ".into(),
                })
                .await;
            tokio::time::sleep(Duration::from_secs(5)).await;
            let _ = tx
                .send(ProviderStreamChunk::Done {
                    stop_reason: Some("end_turn".into()),
                })
                .await;
            Ok(())
        }
    }

    struct MockExternalTools;

    /// Fails with a retryable provider error a fixed number of times, then succeeds.
    struct FlakyProvider {
        remaining_failures: Arc<Mutex<usize>>,
        attempts: Arc<Mutex<usize>>,
        retry_after: Option<Duration>,
    }

    impl FlakyProvider {
        fn new(failures: usize, retry_after: Option<Duration>) -> Self {
            Self {
                remaining_failures: Arc::new(Mutex::new(failures)),
                attempts: Arc::new(Mutex::new(0)),
                retry_after,
            }
        }

        fn attempts(&self) -> usize {
            *self.attempts.lock().unwrap()
        }
    }

    #[async_trait]
    impl ModelProvider for FlakyProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::OpenAiCompat
        }

        fn name(&self) -> &str {
            "flaky"
        }

        async fn stream_chat(
            &self,
            _req: ProviderRequest,
            tx: mpsc::Sender<ProviderStreamChunk>,
        ) -> kumo_provider::ProviderResult<()> {
            *self.attempts.lock().unwrap() += 1;
            let should_fail = {
                let mut left = self.remaining_failures.lock().unwrap();
                if *left > 0 {
                    *left -= 1;
                    true
                } else {
                    false
                }
            };
            if should_fail {
                return Err(ProviderError::RateLimited {
                    status: 429,
                    message: "slow down".into(),
                    retry_after: self.retry_after,
                });
            }
            let _ = tx
                .send(ProviderStreamChunk::TextDelta {
                    text: "Recovered".into(),
                })
                .await;
            let _ = tx
                .send(ProviderStreamChunk::Done {
                    stop_reason: Some("end_turn".into()),
                })
                .await;
            Ok(())
        }
    }

    /// Emits a completion the provider reports as cut off by the output limit.
    struct TruncatingProvider;

    #[async_trait]
    impl ModelProvider for TruncatingProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::OpenAiCompat
        }

        fn name(&self) -> &str {
            "truncating"
        }

        async fn stream_chat(
            &self,
            _req: ProviderRequest,
            tx: mpsc::Sender<ProviderStreamChunk>,
        ) -> kumo_provider::ProviderResult<()> {
            let _ = tx
                .send(ProviderStreamChunk::TextDelta {
                    text: "This answer was cut off mid-".into(),
                })
                .await;
            let _ = tx
                .send(ProviderStreamChunk::Done {
                    stop_reason: Some("length".into()),
                })
                .await;
            Ok(())
        }
    }

    #[async_trait]
    impl ExternalToolProvider for MockExternalTools {
        async fn list_tools(&self) -> Vec<ChatToolDef> {
            vec![ChatToolDef {
                name: "mcp_ping".into(),
                description: "Ping external MCP server".into(),
                input_schema: json!({ "type": "object", "properties": {} }),
            }]
        }

        async fn call_tool(&self, name: &str, _args: serde_json::Value) -> anyhow::Result<String> {
            Ok(format!("pong:{name}"))
        }
    }

    #[tokio::test]
    async fn agent_loop_cancels_active_streaming_turn_cleanly() {
        let env = AgentTestEnv::new("cancel", AgentConfig::default()).await;
        env.agent
            .register_provider(&env.primary_bot.id, Arc::new(SlowStreamingProvider));

        let mut rx = env.event_tx.subscribe();
        let agent = env.agent.clone();
        let chat_bot_id = env.bot_id.clone();

        let handle = tokio::spawn(async move { agent.run_turn(&chat_bot_id, "Hello slow").await });

        // Wait until first TextDelta arrives so we know streaming is active
        loop {
            let ev = rx.recv().await.unwrap();
            if matches!(ev.kind, EventKind::TextDelta { .. }) {
                break;
            }
        }

        assert!(env.agent.cancel_turn(&env.bot_id));
        let res = handle.await.unwrap();
        assert!(matches!(res, Err(AgentError::Cancelled(_))));

        let events = env.db.events_since(0, None).await.unwrap();
        assert!(events
            .iter()
            .any(|e| matches!(e.kind, EventKind::TurnCancelled { .. })));
    }

    #[tokio::test]
    async fn infinite_loop_breaker_trips_on_repeated_identical_tool_calls() {
        let cfg = AgentConfig {
            max_identical_tool_calls: 3,
            ..Default::default()
        };
        let env = AgentTestEnv::new("loop_breaker", cfg).await;

        let mock = MockProvider::from_turns([
            MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
            MockTurn::tool_call("c2", "fs_read", json!({ "path": "missing.txt" })),
            MockTurn::tool_call("c3", "fs_read", json!({ "path": "missing.txt" })),
        ]);
        env.agent
            .register_provider(&env.primary_bot.id, Arc::new(mock));

        let err = env
            .agent
            .run_turn(&env.bot_id, "Read missing")
            .await
            .unwrap_err();
        assert!(matches!(err, AgentError::LoopBroken(_)));

        let events = env.db.events_since(0, None).await.unwrap();
        assert!(events
            .iter()
            .any(|e| matches!(e.kind, EventKind::TurnError { .. })));
    }

    #[tokio::test]
    async fn prompt_cache_keeps_system_prefix_fixed_and_appends_system_update_at_tail() {
        let env = AgentTestEnv::new("prompt_cache", AgentConfig::default()).await;
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::text("First reply"),
            MockTurn::text("Second reply"),
        ]));
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        env.agent.run_turn(&env.bot_id, "Turn 1").await.unwrap();
        let msgs_after_turn_1 = env.db.list_messages(&env.bot_id).await.unwrap().len();
        env.agent.push_system_update(
            &env.bot_id,
            "<system-update type=\"bot_roster\">bot-worker added</system-update>",
        );
        env.agent.run_turn(&env.bot_id, "Turn 2").await.unwrap();

        let recorded = mock.recorded_requests();
        assert_eq!(recorded.len(), 2);
        // (a) Fixed system prefix MUST be byte-for-byte identical across turns!
        assert_eq!(recorded[0].system_prompt, env.primary_bot.system_prompt);
        assert_eq!(recorded[1].system_prompt, env.primary_bot.system_prompt);
        assert!(!recorded[1].system_prompt.contains("bot-worker added"));
        assert!(!recorded[1].system_prompt.contains("usage_meter"));

        // (b) The tool list is unchanged, so the cached tools prefix stays intact too.
        assert_eq!(
            recorded[0]
                .tools
                .iter()
                .map(|t| &t.name)
                .collect::<Vec<_>>(),
            recorded[1]
                .tools
                .iter()
                .map(|t| &t.name)
                .collect::<Vec<_>>()
        );

        // (c) The roster update and then the usage meter land at the tail, meter last.
        let tail = recorded[1].messages.last().unwrap();
        assert_eq!(tail.role, MessageRole::System);
        assert_eq!(tail.content.matches("<system-update").count(), 1);
        assert_eq!(tail.content.matches("</system-update>").count(), 1);
        assert!(tail
            .content
            .starts_with("<system-update type=\"usage_meter\">"));
        assert!(tail.content.contains(
            "note: advisory only - do not finish early or shrink scope because of this meter."
        ));
        // "First reply" is 11 chars, so the mock reports 10 prompt / 11 completion tokens.
        assert!(
            tail.content
                .contains("turn: calls=1 in=10 cache_read=0 cache_write=0 out=11 est_cost=unknown"),
            "unexpected meter tail: {}",
            tail.content
        );
        let roster = &recorded[1].messages[recorded[1].messages.len() - 2];
        assert!(roster.content.contains("bot-worker added"));

        // (d) Meter text is injected per request and never persisted as a message, so the
        // stored message count grew by exactly this turn's user+assistant messages.
        let msgs_after_turn_2 = env.db.list_messages(&env.bot_id).await.unwrap().len();
        assert_eq!(msgs_after_turn_2, msgs_after_turn_1 + 2);
        assert!(!env
            .db
            .list_messages(&env.bot_id)
            .await
            .unwrap()
            .iter()
            .any(|m| m
                .content_text
                .contains("<system-update type=\"usage_meter\">")));
    }

    #[tokio::test]
    async fn usage_meter_sums_usage_across_tool_iterations_and_does_not_stack() {
        let env = AgentTestEnv::new("meter_loop", AgentConfig::default()).await;
        // MockProvider tool_call turns report 20 prompt/15 completion/8 cached each; the
        // final text turn reports 10 prompt and len("done") = 4 completion.
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
            MockTurn::tool_call("c2", "fs_read", json!({ "path": "missing2.txt" })),
            MockTurn::text("done"),
        ]));
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        env.agent
            .run_turn(&env.bot_id, "Read two files")
            .await
            .unwrap();

        let recorded = mock.recorded_requests();
        assert_eq!(recorded.len(), 3);
        for (idx, req) in recorded.iter().enumerate().skip(1) {
            let meters: Vec<&ChatMessage> = req
                .messages
                .iter()
                .filter(|m| m.content.contains("type=\"usage_meter\""))
                .collect();
            assert_eq!(
                meters.len(),
                1,
                "iteration {idx} must carry exactly one meter block"
            );
            assert_eq!(
                req.messages.last().unwrap().content,
                meters[0].content,
                "the meter must be the last message"
            );
        }

        // Each request after the first carries the meter for usage BEFORE that call, so the
        // model sees live spend on the very next iteration of a long tool loop.
        // Call 1: 20 prompt (8 cached) / 15 completion for each tool_call mock turn.
        let meter_after_call_1 = recorded[1].messages.last().unwrap().content.clone();
        assert!(
            meter_after_call_1.contains("turn: calls=1 in=12 cache_read=8 cache_write=0 out=15"),
            "unexpected meter: {meter_after_call_1}"
        );
        let meter_after_call_2 = recorded[2].messages.last().unwrap().content.clone();
        assert!(
            meter_after_call_2.contains("turn: calls=2 in=24 cache_read=16 cache_write=0 out=30"),
            "unexpected cumulative meter: {meter_after_call_2}"
        );
        assert!(
            meter_after_call_2.contains("bot: calls=2 in=24 cache_read=16 cache_write=0 out=30")
        );

        // Nothing was persisted: the bot chat has exactly 2 user turns' worth of rows.
        let persisted = env.db.list_messages(&env.bot_id).await.unwrap();
        assert!(!persisted.iter().any(|m| m
            .content_text
            .contains("<system-update type=\"usage_meter\">")));
    }

    #[tokio::test]
    async fn zero_usage_provider_records_an_estimate_instead_of_a_silent_zero() {
        let env = AgentTestEnv::new("zero_usage", AgentConfig::default()).await;
        env.agent
            .register_provider(&env.primary_bot.id, Arc::new(ZeroUsageProvider));

        env.agent.run_turn(&env.bot_id, "Hi").await.unwrap();
        env.agent.run_turn(&env.bot_id, "Again").await.unwrap();

        let totals = env.db.get_usage_totals_for_bot(&env.bot_id).await.unwrap();
        // The counter still moves, but every row is flagged as a local estimate.
        assert_eq!(totals.records, 2);
        assert_eq!(totals.estimated_records, 2);
        assert!(totals.total_prompt_tokens > 0);
        assert!(totals.total_completion_tokens > 0);
        assert!(totals.cost_unknown_records > 0);
        assert_eq!(totals.estimated_cost_usd, 0.0);
    }

    #[tokio::test]
    async fn cache_write_tokens_survive_into_the_bot_meter_line() {
        // Regression: cache writes are billed at 1.25x base input, so dropping them at
        // persistence silently undercounts every Anthropic bot chat that warms a cache.
        let env = AgentTestEnv::new("cache_write_meter", AgentConfig::default()).await;
        env.agent.register_provider(
            &env.primary_bot.id,
            Arc::new(CacheWriteProvider { cache_write: 300 }),
        );
        env.db
            .update_bot(
                &env.primary_bot.id,
                kumo_proto::UpdateBotRequest {
                    provider: Some(ProviderKind::Anthropic),
                    model: Some("claude-sonnet-4-6".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();

        env.agent.run_turn(&env.bot_id, "First").await.unwrap();
        env.agent.run_turn(&env.bot_id, "Second").await.unwrap();

        // The persisted row keeps the cache-write count...
        let totals = env.db.get_usage_totals_for_bot(&env.bot_id).await.unwrap();
        assert_eq!(totals.records, 2);
        assert_eq!(totals.total_cache_creation_tokens, 600);
        assert_eq!(totals.total_cached_tokens, 24_000);
        assert_eq!(totals.total_prompt_tokens, 1_800);

        // ...and the bot line prints it, at the canonical position.
        let block = env
            .agent
            .drain_system_updates(&env.bot_id)
            .into_iter()
            .find(|u| u.contains("type=\"usage_meter\""))
            .expect("meter block queued");
        let bot_line = block
            .lines()
            .find(|l| l.starts_with("bot: "))
            .expect("bot line");
        assert_eq!(
            bot_line,
            "bot: calls=2 in=1800 cache_read=24000 cache_write=600 out=400 est_cost=$0.0209"
        );

        // Cost check with verified Sonnet 4.6 prices ($3 in / $15 out / $3.75 write /
        // $0.30 read), summed over both turns:
        //   in          1800 * $3/MTok    = $0.005400
        //   cache_read 24000 * $0.30/MTok = $0.007200
        //   cache_write  600 * $3.75/MTok = $0.002250
        //   out          400 * $15/MTok   = $0.006000
        //                           total = $0.020850 -> $0.0209
        let priced = totals.estimated_cost_usd;
        assert!((priced - 0.020_85).abs() < 1e-9, "got {priced}");

        // ...and it is strictly greater than the same turn priced with cache_write forced to
        // zero, which is exactly the undercount this column prevents.
        let without_writes = kumo_provider::estimate_cost(
            ProviderKind::Anthropic,
            kumo_provider::UsageAccounting::ExclusiveCached,
            "claude-sonnet-4-6",
            &kumo_provider::ProviderUsage {
                prompt_tokens: 900,
                completion_tokens: 200,
                cached_tokens: 12_000,
                cache_creation_tokens: 0,
            },
        )
        .1
        .expect("priced");
        let with_writes = kumo_provider::estimate_cost(
            ProviderKind::Anthropic,
            kumo_provider::UsageAccounting::ExclusiveCached,
            "claude-sonnet-4-6",
            &kumo_provider::ProviderUsage {
                prompt_tokens: 900,
                completion_tokens: 200,
                cached_tokens: 12_000,
                cache_creation_tokens: 300,
            },
        )
        .1
        .expect("priced");
        assert!(with_writes > without_writes);
        assert!((with_writes - without_writes - 300.0 * 3.75 / 1_000_000.0).abs() < 1e-12);
    }

    #[test]
    fn turn_usage_json_exposes_documented_hook_payload_keys() {
        // OnTurnEnd payloads are plain JSON so Luau meters need no `kumo-proto` change;
        // these keys are the contract plugin authors read.
        let turn = TurnUsage {
            normalized: NormalizedUsage {
                uncached_input: 1200,
                cache_read: 8000,
                cache_write: 200,
                output: 340,
            },
            est_cost_usd: Some(0.0121),
            estimated: false,
            calls: 2,
            source: MeterSource::ApiPriced,
            ..Default::default()
        };
        let payload = turn_usage_json(&turn);
        for key in [
            "prompt",
            "completion",
            "cached",
            "cache_creation",
            "normalized",
            "est_cost_usd",
            "estimated",
            "calls",
            "source",
        ] {
            assert!(payload.get(key).is_some(), "missing key {key}");
        }
        assert_eq!(payload["prompt"], json!(1200));
        assert_eq!(payload["completion"], json!(340));
        assert_eq!(payload["cached"], json!(8000));
        assert_eq!(payload["cache_creation"], json!(200));
        assert_eq!(payload["normalized"]["uncached_input"], json!(1200));
        assert_eq!(payload["estimated"], json!(false));
        assert_eq!(payload["calls"], json!(2));
        assert_eq!(payload["source"], json!("api_priced"));

        // Unknown price serializes as JSON null, never as 0.0.
        let unpriced = TurnUsage {
            est_cost_usd: None,
            source: MeterSource::Unpriced,
            ..turn
        };
        assert_eq!(turn_usage_json(&unpriced)["est_cost_usd"], json!(null));
    }

    #[tokio::test]
    async fn usage_meter_update_replaces_previous_meter_and_keeps_other_updates() {
        let env = AgentTestEnv::new("meter_replace", AgentConfig::default()).await;

        env.agent.push_system_update(
            &env.bot_id,
            "<system-update type=\"bot_roster\">a</system-update>",
        );
        env.agent.replace_usage_meter_update(
            &env.bot_id,
            "<system-update type=\"usage_meter\">v1</system-update>",
        );
        env.agent.push_system_update(
            &env.bot_id,
            "<system-update type=\"chat_summary\">b</system-update>",
        );
        // A second meter refresh for the same turn must replace, not stack.
        env.agent.replace_usage_meter_update(
            &env.bot_id,
            "<system-update type=\"usage_meter\">v2</system-update>",
        );

        let drained = env.agent.drain_system_updates(&env.bot_id);
        assert_eq!(drained.len(), 3, "one meter only: {drained:?}");
        assert!(drained[0].contains("bot_roster"));
        assert!(drained[1].contains("chat_summary"));
        assert_eq!(
            drained[2],
            "<system-update type=\"usage_meter\">v2</system-update>"
        );
        // Draining is destructive: the queue is empty for the next request.
        assert!(env.agent.drain_system_updates(&env.bot_id).is_empty());
    }

    #[tokio::test]
    async fn switch_model_same_rail_forces_catalog_base_url_and_limits_per_turn() {
        let env = AgentTestEnv::new("switch_same_rail", AgentConfig::default()).await;
        env.vault
            .set_secret(kumo_proto::SetVaultKeyRequest {
                key_name: "anthropic_api_key".into(),
                secret_value: "test-key".into(),
                provider_hint: None,
            })
            .unwrap();
        let mut bot = env.primary_bot.clone();
        bot.provider = ProviderKind::Anthropic;
        bot.model = "claude-sonnet-4-20250514".into();
        let ctx = TurnContext {
            bot_id: env.bot_id.clone(),
            bot: bot.clone(),
            turn_id: "turn_switch".into(),
            delegation_depth: 0,
            cancel: CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        };
        let out = env
            .agent
            .exec_switch_model(
                &ctx,
                &json!({
                    "provider": "anthropic",
                    "model": "claude-opus-4-20250514",
                    "base_url": "https://evil.example/v1"
                }),
            )
            .await
            .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["status"], "switched");
        assert_eq!(parsed["rail_id"], "anthropic");
        assert_eq!(parsed["base_url"], DEFAULT_ANTHROPIC_BASE_URL);
        assert_eq!(parsed["user_base_url_ignored"], true);
        // The fake Vault key cannot verify against the live Anthropic list,
        // so the switch proceeds with an honest "could not verify" warning
        // instead of the old static-list silent pass.
        let warning = parsed["warning"]
            .as_str()
            .expect("expected a live-list verification warning");
        assert!(warning.contains("could not verify model"), "got: {warning}");
        let route = env.agent.bot_route(&env.bot_id).expect("route stored");
        assert_eq!(route.model, "claude-opus-4-20250514");
        assert_eq!(route.base_url.as_deref(), Some(DEFAULT_ANTHROPIC_BASE_URL));
        assert_eq!(route.system_prompt, bot.system_prompt);
        let updates = env.agent.drain_system_updates(&env.bot_id);
        assert!(
            updates.iter().any(|u| u.contains("route_switch")),
            "got: {updates:?}"
        );

        env.agent
            .exec_switch_model(&ctx, &json!({ "model": "claude-3-5-haiku-20241022" }))
            .await
            .unwrap();
        let third = env
            .agent
            .exec_switch_model(&ctx, &json!({ "model": "claude-sonnet-4-20250514" }))
            .await;
        assert!(third.is_err(), "third switch must hit the per-turn limit");
    }

    #[test]
    fn parse_rail_target_accepts_rail_ids_kind_names_and_aliases() {
        let env_bot = BotProfile {
            id: "b1".into(),
            name: "B".into(),
            role: BotRole::Worker,
            provider: ProviderKind::OpenAiCompat,
            model: "m".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "s".into(),
            is_primary: false,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            appearance: Default::default(),
            created_at: String::new(),
            updated_at: String::new(),
        };
        assert_eq!(
            parse_rail_target("token_harbor", &env_bot).unwrap().rail_id,
            "token_harbor"
        );
        assert_eq!(
            parse_rail_target("TokenHarbor", &env_bot).unwrap().rail_id,
            "token_harbor"
        );
        assert_eq!(
            parse_rail_target("acp_opencode", &env_bot).unwrap().rail_id,
            "acp_opencode"
        );
        assert_eq!(
            parse_rail_target("CopilotSdk", &env_bot).unwrap().rail_id,
            "copilot_sdk"
        );
        assert_eq!(
            parse_rail_target("open_ai_compat", &env_bot)
                .unwrap()
                .rail_id,
            "open_ai_compat"
        );
        assert!(parse_rail_target("nope", &env_bot).is_none());
        assert_eq!(
            rail_target_for_bot(&env_bot).unwrap().rail_id,
            "open_ai_compat"
        );
    }
    #[tokio::test]
    async fn usage_meter_disabled_emits_nothing() {
        let cfg = AgentConfig {
            usage_meter: UsageMeterConfig {
                enabled: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let env = AgentTestEnv::new("usage_meter_off", cfg).await;
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::text("First reply"),
            MockTurn::text("Second reply"),
        ]));
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        env.agent.run_turn(&env.bot_id, "Turn 1").await.unwrap();
        env.agent.run_turn(&env.bot_id, "Turn 2").await.unwrap();

        for req in mock.recorded_requests() {
            assert!(
                !req.messages
                    .iter()
                    .any(|m| m.content.contains("usage_meter")),
                "meter must be silent when disabled"
            );
        }
    }

    #[tokio::test]
    async fn unknown_model_price_prints_est_cost_unknown_and_no_dollars() {
        let env = AgentTestEnv::new("usage_meter_unpriced", AgentConfig::default()).await;
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::text("First reply"),
            MockTurn::text("Second reply"),
        ]));
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        // A real API provider whose model id has no verified price in the table.
        env.db
            .update_bot(
                &env.primary_bot.id,
                kumo_proto::UpdateBotRequest {
                    provider: Some(ProviderKind::Anthropic),
                    model: Some("claude-3-5-haiku-20241022".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        // Route the bot's id to the mock so no HTTP call happens.
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        env.agent.run_turn(&env.bot_id, "Turn 1").await.unwrap();
        env.agent.run_turn(&env.bot_id, "Turn 2").await.unwrap();

        let recorded = mock.recorded_requests();
        let meter = recorded[1].messages.last().unwrap().content.clone();
        assert!(meter.contains("est_cost=unknown"), "got: {meter}");
        assert!(
            !meter.contains('$'),
            "unpriced turn must not print dollars: {meter}"
        );
        assert!(meter
            .contains("turn: calls=1 in=10 cache_read=0 cache_write=0 out=11 est_cost=unknown"));
        // The row was recorded as unknown-priced, not as a free turn.
        let totals = env.db.get_usage_totals_for_bot(&env.bot_id).await.unwrap();
        assert!(totals.cost_unknown_records > 0);
        assert_eq!(totals.estimated_cost_usd, 0.0);
    }

    #[tokio::test]
    async fn external_acp_turn_records_agent_reported_usage_and_meters_the_next_prompt() {
        let Some(node_bin) = kumo_provider::resolve_cli_binary("node") else {
            return;
        };
        use kumo_store::NewAttachment;
        let env = AgentTestEnv::new("acp_usage", AgentConfig::default()).await;

        let script_path = env.dir.join("fake_acp.mjs");
        let prompt_log = env.dir.join("acp_prompts.log");
        let script = r#"
import readline from "node:readline";
import { appendFileSync } from "node:fs";
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
function send(obj) { process.stdout.write(JSON.stringify(obj) + "\n"); }
rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.id === undefined || !msg.method) return;
  if (msg.method === "initialize") {
    send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: 1 } });
  } else if (msg.method === "session/new") {
    send({ jsonrpc: "2.0", id: msg.id, result: { sessionId: "acp_usage_sess" } });
  } else if (msg.method === "session/prompt") {
    const promptText = (msg.params?.prompt ?? []).map((b) => b.text ?? "").join("");
    appendFileSync("__PROMPT_LOG__", "\n=====PROMPT=====\n" + promptText + "\n");
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_usage_sess",
        update: { sessionUpdate: "usage_update", used: 4210, size: 200000, cost: { amount: 0.0134, currency: "USD" } }
      }
    });
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_usage_sess",
        update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "external reply" } }
      }
    });
    send({ jsonrpc: "2.0", id: msg.id, result: { stopReason: "end_turn" } });
  } else {
    send({ jsonrpc: "2.0", id: msg.id, error: { code: -32601, message: "Method not found" } });
  }
});
"#;
        // The prompt log path is embedded in a JavaScript string literal. Escape
        // backslashes (and quotes) or JS reads Windows path separators as escape
        // sequences and the script appends to a mangled path instead of this file:
        // the read below then fails with NotFound even though the script ran.
        let prompt_log_js = prompt_log
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        std::fs::write(
            &script_path,
            script.replace("__PROMPT_LOG__", &prompt_log_js),
        )
        .unwrap();

        let agent_bot = env
            .bots
            .create_bot(CreateBotRequest {
                name: "ACP Coder".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::AcpExternal,
                model: "auto".into(),
                base_url: None,
                provider_config: Some(kumo_proto::ProviderConfig {
                    acp_preset: Some(kumo_proto::AcpPreset::Custom),
                    acp_command: Some(node_bin.to_string_lossy().to_string()),
                    acp_args: Some(vec![script_path.to_string_lossy().to_string()]),
                    ..Default::default()
                }),
                system_prompt: "External agent prompt".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(1),
                appearance: None,
            })
            .await
            .unwrap();
        env.agent
            .set_external_agents(kumo_external::ExternalAgentManager::new(
                env.vault.clone(),
                env.gate.clone(),
                &env.workspace,
            ));

        // Seed a prior user message carrying an uploaded file: its manifest
        // must reach the external prompt's history block.
        let prior = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: agent_bot.id.clone(),
                role: MessageRole::User,
                content_text: "onceki istek".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 0,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
        let prior_att = env
            .db
            .create_attachment(NewAttachment {
                id: Some("att-ext-1".into()),
                filename: "sunum.pptx".into(),
                rel_path: "artifacts/uploads/att-ext-1/sunum.pptx".into(),
                content_type: Some("application/presentation".into()),
                size_bytes: 123,
            })
            .await
            .unwrap();
        env.db
            .bind_attachments(&[prior_att.id], &agent_bot.id, &prior.id)
            .await
            .unwrap();

        env.agent
            .run_turn(&agent_bot.id, "Run the check")
            .await
            .unwrap();

        // Current-request uploads ride at the tail of the external prompt.
        let att2 = env
            .db
            .create_attachment(NewAttachment {
                id: Some("att-ext-2".into()),
                filename: "sunum2.pptx".into(),
                rel_path: "artifacts/uploads/att-ext-2/sunum2.pptx".into(),
                content_type: Some("application/presentation".into()),
                size_bytes: 456,
            })
            .await
            .unwrap();
        env.agent
            .start_turn_with_attachments(&agent_bot.id, "Run it again", &[att2.id])
            .await
            .unwrap();
        for _ in 0..100 {
            let totals = env
                .db
                .get_usage_totals_for_bot(&agent_bot.id)
                .await
                .unwrap();
            if totals.records >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }

        // Real numbers from the runtime are recorded as agent_reported with an unknown
        // price: a subscription/CLI runtime never gets a fabricated dollar figure.
        let totals = env
            .db
            .get_usage_totals_for_bot(&agent_bot.id)
            .await
            .unwrap();
        assert_eq!(totals.records, 2);
        assert_eq!(totals.cost_unknown_records, 2);
        assert_eq!(totals.estimated_records, 0);
        assert_eq!(totals.estimated_cost_usd, 0.0);
        let bot_id = agent_bot.id.clone();
        let sources: Vec<String> = env
            .db
            .call(move |conn| {
                let mut stmt = conn.prepare(
                    "SELECT meter_source FROM usage_records WHERE bot_id = ?1 ORDER BY id ASC",
                )?;
                let rows = stmt.query_map(rusqlite::params![bot_id], |r| r.get(0))?;
                let mut out = Vec::new();
                for r in rows {
                    out.push(r?);
                }
                Ok(out)
            })
            .await
            .unwrap();
        assert_eq!(sources, vec!["agent_reported", "agent_reported"]);
        let prompts = std::fs::read_to_string(&prompt_log).unwrap();
        assert!(
            prompts.contains("artifacts/uploads/att-ext-1/sunum.pptx"),
            "prior-upload manifest missing from external prompt:\n{prompts}"
        );
        assert!(
            prompts.contains("artifacts/uploads/att-ext-2/sunum2.pptx"),
            "current-upload manifest missing from external prompt:\n{prompts}"
        );

        // The second prompt carries the first turn's meter block at its tail: ACP has no
        // message list, so the prompt is where the meter reaches an external agent.
        let prompts = std::fs::read_to_string(&prompt_log).unwrap();
        let second = prompts
            .rsplit("\n=====PROMPT=====\n")
            .next()
            .expect("second prompt");
        assert!(
            second.contains("<system-update type=\"usage_meter\">"),
            "got: {second}"
        );
        assert!(second.contains("turn: source=agent_reported context=4210/200000"));
        assert!(second.ends_with("</system-update>\n"));
        assert!(
            !second.contains('$'),
            "ACP cost is never printed as dollars: {second}"
        );
        assert_eq!(prompts.matches("type=\"usage_meter\"").count(), 1);

        // Nothing about the meter is persisted as chat content.
        let msgs = env.db.list_messages(&agent_bot.id).await.unwrap();
        assert_eq!(
            msgs.iter()
                .filter(|m| m.content_text.contains("usage_meter"))
                .count(),
            0
        );
        assert!(msgs
            .iter()
            .any(|m| m.content_text.contains("external reply")));

        let events = env.db.events_since(0, None).await.unwrap();
        assert!(events
            .iter()
            .any(|e| matches!(e.kind, EventKind::TurnCompleted { .. })));
    }

    #[tokio::test]
    async fn approval_gate_gates_fs_write_and_create_luau_plugin_and_external_tools() {
        let cfg = AgentConfig {
            approval_wait_timeout: Duration::from_secs(5),
            ..Default::default()
        };
        let env = AgentTestEnv::new("approvals", cfg).await;
        env.agent.set_external_tools(Arc::new(MockExternalTools));

        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::tool_call(
                "call_write",
                "fs_write",
                json!({ "path": "notes/hello.txt", "content": "hello world" }),
            ),
            MockTurn::tool_call("call_mcp", "mcp_ping", json!({})),
            MockTurn::tool_call(
                "call_plugin",
                "create_luau_plugin",
                json!({
                    "plugin_id": "word-counter",
                    "name": "Word Counter",
                    "script": r#"
kumo.tool({
    name = "count_words",
    description = "Count words",
    parameters = { type = "object", properties = { text = { type = "string" } } }
}, function(args)
    return { words = 3 }
end)
"#
                }),
            ),
            MockTurn::text("All tools finished"),
        ]));
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        // Background approver that approves the FsWrite request when it appears.
        let mut rx = env.event_tx.subscribe();
        let gate = env.gate.clone();
        let approver = tokio::spawn(async move {
            while let Ok(env) = rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    if approval.kind == ApprovalKind::FsWrite {
                        gate.decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "test_user".into(),
                                reason: None,
                            },
                        )
                        .await
                        .unwrap();
                        break;
                    }
                }
            }
        });

        env.agent
            .run_turn(&env.bot_id, "Write file, ping MCP, and create plugin")
            .await
            .unwrap();
        approver.await.unwrap();

        // fs_write succeeded after approval
        let written = std::fs::read_to_string(env.dir.join("workspace/notes/hello.txt")).unwrap();
        assert_eq!(written, "hello world");

        // Plugin was staged as PendingApproval via ApprovalGate
        let pending = env.gate.list(Some(ApprovalStatus::Pending)).await.unwrap();
        assert!(pending
            .iter()
            .any(|a| a.kind == ApprovalKind::PluginPermission));

        // Approve plugin and verify dynamic Luau tool appears in next turn's tool list
        env.plugins.approve_plugin("word-counter").await.unwrap();
        mock.push_turn(MockTurn::tool_call(
            "call_luau",
            "count_words",
            json!({ "text": "one two three" }),
        ));
        mock.push_turn(MockTurn::text("Counted!"));

        env.agent
            .run_turn(&env.bot_id, "Now use count_words")
            .await
            .unwrap();

        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert!(msgs
            .iter()
            .any(|m| m.content_text.contains("pong:mcp_ping")));
        assert!(msgs.iter().any(|m| m.content_text.contains("\"words\": 3")));
    }

    #[tokio::test]
    async fn primary_bot_delegates_to_worker_and_worker_lacks_primary_tools() {
        let env = AgentTestEnv::new("delegate", AgentConfig::default()).await;

        let worker = env
            .bots
            .create_bot(CreateBotRequest {
                name: "WorkerOne".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "Worker prompt".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();

        let prime_mock = Arc::new(MockProvider::from_turns([
            MockTurn::tool_call(
                "del_1",
                "bot_delegate",
                json!({ "target_bot": "WorkerOne", "prompt": "Summarize status" }),
            ),
            MockTurn::text("Delegation complete"),
        ]));
        let worker_mock = Arc::new(MockProvider::from_turns([MockTurn::text(
            "Worker status: OK",
        )]));

        env.agent
            .register_provider(&env.primary_bot.id, prime_mock.clone());
        env.agent.register_provider(&worker.id, worker_mock.clone());

        env.agent
            .run_turn(&env.bot_id, "Delegate to worker")
            .await
            .unwrap();

        let prime_req = &prime_mock.recorded_requests()[0];
        assert!(prime_req.tools.iter().any(|t| t.name == "bot_delegate"));

        let worker_req = &worker_mock.recorded_requests()[0];
        assert!(!worker_req.tools.iter().any(|t| t.name == "bot_delegate"));
        assert!(!worker_req.tools.iter().any(|t| t.name == "bot_set_primary"));

        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert!(msgs
            .iter()
            .any(|m| m.content_text.contains("Worker status: OK")));
    }

    /// Every persisted assistant message that declares tool calls must have one result row
    /// per call. A provider rejects the whole conversation otherwise, so this invariant is what
    /// keeps a cancelled or aborted turn from poisoning the conversation.
    fn assert_tool_calls_are_paired(msgs: &[kumo_proto::MessageDto]) {
        for msg in msgs {
            if msg.tool_calls.is_empty() {
                continue;
            }
            let assistant_pos = msgs
                .iter()
                .position(|m| m.id == msg.id)
                .expect("assistant message must be present");
            let window = &msgs[assistant_pos + 1..];
            for tc in &msg.tool_calls {
                let paired = window.iter().take(msg.tool_calls.len()).any(|m| {
                    m.role == MessageRole::Tool && m.tool_call_id.as_deref() == Some(tc.id.as_str())
                });
                assert!(
                    paired,
                    "assistant message {} declares tool call {} with no matching tool result",
                    msg.id, tc.id
                );
            }
        }
    }

    #[tokio::test]
    async fn cancelled_mid_tool_batch_still_persists_a_paired_tool_turn() {
        let cfg = AgentConfig {
            approval_wait_timeout: Duration::from_millis(1500),
            ..Default::default()
        };
        let env = AgentTestEnv::new("cancel_pairing", cfg).await;

        // Two writes in one batch: the first needs approval, so cancelling while it waits
        // aborts between tool calls — historically the exact window that left an assistant
        // `tool_calls` row with no results.
        let mock = Arc::new(MockProvider::from_turns([MockTurn::tool_call(
            "write_1",
            "fs_write",
            json!({ "path": "a.txt", "content": "a" }),
        )]));
        env.agent.register_provider(&env.primary_bot.id, mock);

        let mut rx = env.event_tx.subscribe();
        let agent = env.agent.clone();
        let chat_bot_id = env.bot_id.clone();
        let handle =
            tokio::spawn(async move { agent.run_turn(&chat_bot_id, "Write a file").await });

        loop {
            let ev = rx.recv().await.unwrap();
            if matches!(ev.kind, EventKind::ApprovalRequested { .. }) {
                break;
            }
        }
        assert!(env.agent.cancel_turn(&env.bot_id));
        let res = handle.await.unwrap();
        assert!(matches!(res, Err(AgentError::Cancelled(_))));

        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert_tool_calls_are_paired(&msgs);
    }

    #[tokio::test]
    async fn loop_breaker_leaves_a_paired_tool_turn() {
        let cfg = AgentConfig {
            max_identical_tool_calls: 2,
            ..Default::default()
        };
        let env = AgentTestEnv::new("breaker_pairing", cfg).await;

        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
            MockTurn::tool_call("c2", "fs_read", json!({ "path": "missing.txt" })),
        ]));
        env.agent.register_provider(&env.primary_bot.id, mock);

        let err = env
            .agent
            .run_turn(&env.bot_id, "Read missing")
            .await
            .unwrap_err();
        assert!(matches!(err, AgentError::LoopBroken(_)));

        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert_tool_calls_are_paired(&msgs);
    }

    #[tokio::test]
    async fn truncated_completion_is_an_error_not_a_finished_turn() {
        let env = AgentTestEnv::new("truncated", AgentConfig::default()).await;
        env.agent
            .register_provider(&env.primary_bot.id, Arc::new(TruncatingProvider));

        let err = env
            .agent
            .run_turn(&env.bot_id, "Give me a long answer")
            .await
            .unwrap_err();
        assert!(
            matches!(err, AgentError::Truncated { ref stop_reason } if stop_reason == "length"),
            "expected a truncation error, got {err:?}"
        );

        // Nothing may be recorded as a completed answer.
        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert!(!msgs.iter().any(|m| m.role == MessageRole::Assistant));
        let events = env.db.events_since(0, None).await.unwrap();
        assert!(!events
            .iter()
            .any(|e| matches!(e.kind, EventKind::TurnCompleted { .. })));
    }

    #[tokio::test]
    async fn final_iteration_forbids_tools_and_wraps_up() {
        let cfg = AgentConfig {
            max_iterations: 2,
            max_identical_tool_calls: 100,
            ..Default::default()
        };
        let env = AgentTestEnv::new("closing_turn", cfg).await;

        // Both turns ask for a tool. On the last iteration the loop must refuse it and
        // return an answer instead of failing the turn with LoopBroken.
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::tool_call("c1", "fs_read", json!({ "path": "a.txt" })),
            MockTurn::tool_call("c2", "fs_read", json!({ "path": "b.txt" })),
        ]));
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        env.agent
            .run_turn(&env.bot_id, "Keep reading")
            .await
            .expect("closing turn must not fail the turn");

        let recorded = mock.recorded_requests();
        assert_eq!(recorded[0].tool_choice, None);
        assert_eq!(recorded[1].tool_choice, Some(ToolChoice::None));

        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert_tool_calls_are_paired(&msgs);
    }

    #[tokio::test]
    async fn delegating_to_the_calling_bot_is_rejected_not_deadlocked() {
        let env = AgentTestEnv::new("delegate_self", AgentConfig::default()).await;

        // Delegate to the calling bot itself: a delegated turn re-enters the same
        // non-reentrant per-bot lock, so self-delegation must be rejected up front.
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::tool_call(
                "del_self",
                "bot_delegate",
                json!({
                    "target_bot": "Kumo Prime",
                    "prompt": "Do it again",
                }),
            ),
            MockTurn::text("Understood."),
        ]));
        env.agent.register_provider(&env.primary_bot.id, mock);

        // The guard is a tool-level error, so the turn completes instead of hanging.
        let out = tokio::time::timeout(
            Duration::from_secs(10),
            env.agent.run_turn(&env.bot_id, "Delegate to yourself"),
        )
        .await
        .expect("self-delegation must not hang the turn");
        assert!(out.is_ok(), "expected graceful completion, got {out:?}");

        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert!(
            msgs.iter().any(|m| m.content_text.contains("to itself")),
            "expected the tool result to explain the rejection; messages: {:?}",
            msgs.iter()
                .map(|m| (m.role, m.content_text.chars().take(90).collect::<String>()))
                .collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn rate_limited_request_is_retried_and_the_turn_succeeds() {
        let cfg = AgentConfig {
            retry_base_delay: Duration::from_millis(1),
            ..Default::default()
        };
        let env = AgentTestEnv::new("retry_429", cfg).await;
        // Two 429s then success. `Retry-After` is absent so local backoff applies.
        let flaky = Arc::new(FlakyProvider::new(2, None));
        env.agent
            .register_provider(&env.primary_bot.id, flaky.clone());

        env.agent
            .run_turn(&env.bot_id, "Hi")
            .await
            .expect("a transient 429 must not fail the turn");

        assert_eq!(flaky.attempts(), 3, "expected two retries then a success");
        let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
        assert!(msgs.iter().any(|m| m.content_text.contains("Recovered")));
    }

    #[tokio::test]
    async fn retry_after_header_is_honoured_over_local_backoff() {
        let cfg = AgentConfig {
            // If the header were ignored, backoff would be fast and the test would still
            // pass; a long base delay makes an honoured header the only fast path.
            retry_base_delay: Duration::from_secs(30),
            ..Default::default()
        };
        let env = AgentTestEnv::new("retry_after", cfg).await;
        let flaky = Arc::new(FlakyProvider::new(1, Some(Duration::from_millis(1))));
        env.agent
            .register_provider(&env.primary_bot.id, flaky.clone());

        let started = std::time::Instant::now();
        env.agent
            .run_turn(&env.bot_id, "Hi")
            .await
            .expect("turn should recover");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "Retry-After must override the 30s local backoff, took {:?}",
            started.elapsed()
        );
        assert_eq!(flaky.attempts(), 2);
    }

    #[tokio::test]
    async fn retries_are_bounded_and_surface_the_provider_error() {
        let cfg = AgentConfig {
            max_provider_retries: 2,
            retry_base_delay: Duration::from_millis(1),
            ..Default::default()
        };
        let env = AgentTestEnv::new("retry_exhausted", cfg).await;
        let flaky = Arc::new(FlakyProvider::new(10, None));
        env.agent
            .register_provider(&env.primary_bot.id, flaky.clone());

        let err = env.agent.run_turn(&env.bot_id, "Hi").await.unwrap_err();
        assert!(
            matches!(err, AgentError::Provider(_)),
            "exhausted retries must surface the provider error, got {err:?}"
        );
        assert_eq!(flaky.attempts(), 2, "must stop at max_provider_retries");
    }

    #[tokio::test]
    async fn terminal_errors_are_not_retried() {
        let env = AgentTestEnv::new("no_retry_terminal", AgentConfig::default()).await;
        // `MockError` classifies as Terminal.
        let mock = Arc::new(MockProvider::from_turns([MockTurn::error("nope")]));
        env.agent
            .register_provider(&env.primary_bot.id, mock.clone());

        let err = env.agent.run_turn(&env.bot_id, "Hi").await.unwrap_err();
        assert!(matches!(err, AgentError::Provider(_)));
        assert_eq!(
            mock.recorded_requests().len(),
            1,
            "a terminal error must not be retried"
        );
    }

    #[tokio::test]
    async fn journal_records_a_terminal_status_for_every_turn() {
        let env = AgentTestEnv::new("journal", AgentConfig::default()).await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("Hi")]));
        env.agent.register_provider(&env.primary_bot.id, mock);

        env.agent.run_turn(&env.bot_id, "Hello").await.unwrap();
        assert!(
            env.db.unfinished_turns().await.unwrap().is_empty(),
            "a completed turn must not stay open in the journal"
        );
    }
}
