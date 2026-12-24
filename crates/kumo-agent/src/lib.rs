//! Thin agent state-machine loop, streaming, cancellation, loop breaker, and tool dispatch.

mod background;
mod browser_elements;
mod checkpoint;
pub mod computer_gate;
mod computer_status;
mod control;
mod delegation;
mod external_turn;
mod fast_intent;
mod mcp_surface;
mod policy;
mod qa_role;
mod reroute;
mod streaming;
mod support;
#[cfg(test)]
mod tests;
mod tool_exec;
mod tools;
mod turn_entry;
mod turn_loop;
mod untrusted;
pub mod usage_meter;
mod verify;

pub use checkpoint::{RewindOutcome, RewindPreview};
pub use computer_gate::{ComputerControlPort, ComputerSessionLifecycle};
pub use tools::{
    builtin_tool_defs, resolve_workspace_path, validate_tool_args, validate_tool_args_for,
};

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use kumo_proto::{BotProfile, EventEnvelope};
use thiserror::Error;
use tokio::sync::{broadcast, Notify};

use kumo_bots::{BotError, BotManager};
use kumo_external::ExternalAgentManager;
use kumo_hooks::{HookError, PluginManager};
use kumo_memory::{MemoryEngine, MemoryError};
use kumo_provider::{ExternalToolProvider, ModelProvider, ProviderError};
use kumo_security::{ApprovalGate, SecurityError, Vault};
use kumo_store::{Db, StoreError};

use self::usage_meter::UsageMeterConfig;

// Names the in-crate tests reach through `super::*` (their `use super::*;` glob
// sees this module's namespace); kept out of the non-test build.
#[cfg(test)]
use kumo_proto::{ApprovalKind, ApprovalStatus, BotRole, EventKind, MessageRole, ProviderKind};
#[cfg(test)]
use kumo_provider::{
    ChatMessage, ChatToolDef, ProviderRequest, ProviderStreamChunk, ToolChoice,
    DEFAULT_ANTHROPIC_BASE_URL,
};
#[cfg(test)]
use kumo_store::NewMessage;
#[cfg(test)]
use reroute::{parse_rail_target, rail_target_for_bot};
#[cfg(test)]
use support::turn_usage_json;
#[cfg(test)]
#[cfg(test)]
use tokio::sync::mpsc;
#[cfg(test)]
use usage_meter::{MeterSource, TurnUsage};
#[cfg(test)]
use uuid::Uuid;

/// Runtime configuration for [`AgentLoop`].
#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub max_iterations: usize,
    pub max_identical_tool_calls: usize,
    /// Consecutive failing tool results that close a turn as a loop (`None`
    /// falls back to `KUMO_MAX_NON_PROGRESS_FAILURES`, then 3).
    ///
    /// Separate from `max_identical_tool_calls`: that one counts identical
    /// *requests*, this one counts failing *outcomes*, which is the signal a
    /// model produces when it keeps retrying one broken action with drifting
    /// arguments. Clamped into `[2, max_iterations]` at the loop.
    pub max_non_progress_failures: Option<usize>,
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
    /// Deterministic instant commands (`fast_intent`): an exact user utterance
    /// ("scroll down 2", "again") runs one closed tool call without a model
    /// round-trip. On by default; off means the turn loop never parses the
    /// text at all, so behaviour is exactly as it was before the layer existed.
    pub fast_intent: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_iterations: 25,
            max_identical_tool_calls: 3,
            max_non_progress_failures: None,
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
            fast_intent: true,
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
    #[error("bot '{0}' has a running turn; stop it before rewinding")]
    TurnActive(String),
    #[error("bot_delegate cannot target the calling bot '{0}'")]
    DelegationToSelf(String),
    #[error("response truncated by the provider (stop_reason={stop_reason})")]
    Truncated { stop_reason: String },
    #[error("turn exceeded its wall-clock budget: {0}")]
    TurnTimeout(String),
}

pub type AgentResult<T> = Result<T, AgentError>;

/// Callback invoked after an instant command executes on an external-provider bot,
/// receiving `(bot_id, formatted_system_update)`.
pub type InstantActionHook = Arc<dyn Fn(&str, String) + Send + Sync>;

#[derive(Clone, Default)]
pub(crate) struct CancelToken {
    pub(crate) flag: Arc<AtomicBool>,
    pub(crate) notify: Arc<Notify>,
}

impl CancelToken {
    pub(crate) fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub(crate) async fn cancelled(&self) {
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
pub(crate) struct TurnContext {
    pub(crate) bot_id: String,
    pub(crate) bot: BotProfile,
    pub(crate) turn_id: String,
    pub(crate) delegation_depth: u32,
    pub(crate) cancel: CancelToken,
    /// Successful `switch_model` calls this turn (limit 2). Shared across
    /// clones of this context so every tool call in the turn sees one count.
    pub(crate) route_switches: Arc<Mutex<u32>>,
}

/// Why a tool batch stopped before every call produced a real result.
#[derive(Clone)]
pub(crate) enum InterruptCause {
    Cancelled,
    Fatal(String),
}

pub(crate) struct ActiveTurnGuard {
    pub(crate) bot_id: String,
    pub(crate) turn_id: String,
    pub(crate) active_cancels: Arc<Mutex<HashMap<String, (String, CancelToken)>>>,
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

pub(crate) struct AgentLoopInner {
    pub(crate) db: Db,
    pub(crate) vault: Vault,
    pub(crate) approval_gate: ApprovalGate,
    pub(crate) plugin_manager: PluginManager,
    pub(crate) memory: MemoryEngine,
    pub(crate) bot_manager: BotManager,
    pub(crate) event_tx: broadcast::Sender<EventEnvelope>,
    pub(crate) workspace_root: PathBuf,
    pub(crate) config: AgentConfig,
    /// Root directory for per-turn checkpoint snapshots. `None` until the host
    /// wires one (unit tests), in which case snapshots are recorded as skipped.
    pub(crate) checkpoint_root: RwLock<Option<PathBuf>>,
    /// Serializes lazy snapshot capture so two mutating tool calls of one turn
    /// never race on the same snapshot directory.
    pub(crate) checkpoint_snapshot_lock: tokio::sync::Mutex<()>,
    pub(crate) external_tools: RwLock<Option<Arc<dyn ExternalToolProvider>>>,
    /// Shared computer-control lock (§4.2): `None` in builds that never
    /// wired one — computer-surface calls then fail closed (§7) while
    /// the tools stay advertised.
    pub(crate) computer_control: RwLock<Option<Arc<dyn ComputerControlPort>>>,
    pub(crate) computer_lifecycle: RwLock<Option<Arc<dyn ComputerSessionLifecycle>>>,
    pub(crate) six_clocks: RwLock<Option<Arc<kumo_computer::clocks::SixClocksSink>>>,
    pub(crate) on_instant_action: RwLock<Option<InstantActionHook>>,
    pub(crate) external_agents: RwLock<Option<ExternalAgentManager>>,
    pub(crate) custom_providers: RwLock<HashMap<String, Arc<dyn ModelProvider>>>,
    pub(crate) system_updates: Mutex<HashMap<String, VecDeque<String>>>,
    /// Per-bot model-route overrides written by `switch_model` (and by
    /// the host exhaustion reroute in `prepare_turn`). Each entry is the
    /// mutated profile with provider/model/base_url replaced plus the
    /// pre-switch provenance snapshot staleness is judged against; the
    /// system prompt prefix is never touched, exactly like
    /// `system_updates`.
    pub(crate) bot_routes: Mutex<HashMap<String, control::BotRoute>>,
    pub(crate) active_cancels: Arc<Mutex<HashMap<String, (String, CancelToken)>>>,
    pub(crate) active_external_turns: Arc<Mutex<HashMap<String, usize>>>,
    pub(crate) bot_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// What `again` repeats: the last scroll this bot ran, per bot id, in
    /// memory only (never persisted, never a process-wide static). Holds a
    /// direction and a count — no target — and ages out after a short TTL.
    pub(crate) fast_slot: fast_intent::FastSlot,
}

/// Core agent state-machine turn loop.
#[derive(Clone)]
pub struct AgentLoop {
    pub(crate) inner: Arc<AgentLoopInner>,
}
