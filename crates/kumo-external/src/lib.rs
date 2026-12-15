//! `ExternalAgentRunner` trait boundary, shared ACP stdio JSON-RPC engine,
//! and official Rust `copilot-sdk` runner.

pub mod acp;
pub(crate) mod audit;
pub mod codex_appserver;
pub mod copilot;
pub mod manager;
pub(crate) mod mcp_scope;
pub mod quota_probe;
pub(crate) mod relay;

pub use acp::{
    build_acp_command, probe_acp_models, probe_acp_models_with_efforts, AcpClient,
    AcpPermissionContext, AcpSessionInfo,
};
pub use codex_appserver::CodexAppServerManager;
pub use copilot::{
    map_copilot_permission_kind, summarize_copilot_permission, CopilotSdkManager,
    KumoCopilotPermissionHandler,
};
pub use manager::ExternalAgentManager;
pub use quota_probe::{probe_antigravity, probe_opencode_go, probe_tokenharbor, QuotaProbeResult};

use std::collections::BTreeMap;
use std::path::PathBuf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::mpsc;

use kumo_provider::NormalizedUsage;

/// Errors emitted by external ACP/CLI agent adapters.
#[derive(Debug, Error)]
pub enum ExternalError {
    #[error("external runner '{0}' is not implemented in v0.1")]
    NotImplemented(String),
    #[error("external task '{0}' was cancelled")]
    Cancelled(String),
    #[error("external process failed (exit={code:?}): {message}")]
    ProcessFailed { code: Option<i32>, message: String },
    /// The ACP agent refused the explicitly requested model on both selection
    /// paths (`session/set_config_option`, then `session/set_model`).
    ///
    /// Fatal by default: a turn must never continue on the session-default
    /// model the user did not ask for. The manager's ACP arm recognises this
    /// variant and retries exactly once on `auto` (see
    /// `ExternalAgentManager::run_acp_prompt_with_model_fallback`), which is
    /// why the refusal is typed instead of string-matched.
    #[error(
        "ACP agent rejected model '{model}' ({detail}); refusing to continue on the session default model"
    )]
    ModelRejected { model: String, detail: String },
    #[error("event stream closed")]
    ChannelClosed,
}

pub type ExternalResult<T> = Result<T, ExternalError>;

/// Output stream origin for external CLI/ACP output chunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

/// Static configuration for an external ACP or CLI agent runner (e.g. Claude Code, Codex CLI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalAgentConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub working_dir: Option<PathBuf>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub timeout_secs: Option<u64>,
}

/// Capabilities advertised by an `ExternalAgentRunner` implementation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalAgentCapabilities {
    pub supports_streaming: bool,
    pub supports_cancel: bool,
    pub supports_mcp_passthrough: bool,
}

/// Task execution request dispatched from KumoBot to an external runner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalTaskRequest {
    pub task_id: String,
    pub bot_id: String,
    pub prompt: String,
    pub working_dir: Option<PathBuf>,
    #[serde(default)]
    pub context_files: Vec<PathBuf>,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

/// One step of an agent execution plan (ACP `PlanEntry`).
///
/// `status` (`pending`/`in_progress`/`completed`) and `priority`
/// (`high`/`medium`/`low`) stay open strings so unknown future values
/// from newer agents survive the round trip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub content: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
}

/// One slash command advertised by the agent (ACP `AvailableCommand`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailableCommand {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// Streaming lifecycle events emitted by an `ExternalAgentRunner`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExternalAgentEvent {
    Started {
        task_id: String,
    },
    OutputChunk {
        stream: OutputStream,
        text: String,
    },
    ToolActivity {
        name: String,
        summary: String,
    },
    /// Non-fatal runtime warning (e.g. the requested model/effort was
    /// ignored by the agent); surfaced via the next turn's system updates.
    Warning {
        message: String,
    },
    /// The requested model did not exist for this provider and the turn
    /// continued on the fallback model instead of dying.
    ///
    /// Distinct from [`ExternalAgentEvent::Warning`]: this carries the
    /// selection pair the agent refused and accepted, so the agent layer can
    /// surface one precise user-visible line rather than a free-text warning.
    ModelFallback {
        requested: String,
        effective: String,
    },
    /// The provider reported which model actually produced the response.
    ///
    /// Only external runtimes can surface this: they resolve `auto` at turn time
    /// and disclose the result, which a pinned model id never needs.
    ModelResolved {
        model: String,
    },
    /// Token/context/quota usage reported by the external runtime itself.
    ///
    /// External agents own their billing: an ACP session update reports context fill and
    /// optionally a cost in its own currency, while the Copilot SDK reports per-call
    /// token counts plus a subscription quota snapshot. Nothing here is priced by us, and
    /// a non-USD cost must never be rendered as dollars.
    Usage {
        /// Provider-reported token buckets, normalized by the adapter that parsed them.
        normalized: Option<NormalizedUsage>,
        /// Context-window tokens in use, when the runtime reports an ACP `used` value.
        used_context: Option<u64>,
        /// Context-window capacity, when the runtime reports an ACP `size` value.
        context_size: Option<u64>,
        /// Self-reported cost; only meaningful together with `currency`.
        cost: Option<f64>,
        /// ISO 4217 code (or `credits`) for `cost`.
        currency: Option<String>,
        /// Subscription quota remaining, 0-100.
        remaining_pct: Option<f64>,
        /// Quota reset timestamp as reported by the runtime.
        reset_at: Option<String>,
        /// Whether the entitlement is unlimited (quota percentage is then meaningless).
        unlimited: Option<bool>,
        /// Reporting adapter: `acp` or `copilot`.
        source: String,
    },
    /// Agent execution plan snapshot. Each update replaces the previous
    /// checklist wholesale; an empty `entries` list clears it (`plan_removed`).
    Plan {
        entries: Vec<PlanEntry>,
    },
    /// Context compaction report. `summary` is the retained user-displayable
    /// summary when the agent provided one; `None` marks a bare lifecycle
    /// ping (started / no summary available).
    Compaction {
        summary: Option<String>,
    },
    /// Live user-facing notice that is not part of session history (ACP `notice`).
    Notice {
        message: String,
    },
    /// Slash commands currently available in the session.
    AvailableCommands {
        commands: Vec<AvailableCommand>,
    },
    /// Session mode changed (ACP `current_mode_update`).
    ModeChanged {
        mode_id: String,
    },
    /// One session configuration option's current value
    /// (ACP `config_option_update` carries the complete option list;
    /// the parser emits one event per option).
    ConfigChanged {
        config_id: String,
        value: String,
    },
    /// Session metadata changed; only the title is surfaced.
    /// `title: None` means the title was explicitly cleared.
    SessionInfo {
        title: Option<String>,
    },
    /// Streamed user message chunk. Mostly replayed history during
    /// `session/load`; consumers must not render it as live output.
    UserMessage {
        text: String,
    },
    /// Provider retry scheduled (OpenCode `_meta["opencode/retry"]`).
    Retry {
        message: String,
    },
    ApprovalNeeded {
        summary: String,
        payload: serde_json::Value,
    },
    ApprovalDeclined {
        summary: String,
        reason: Option<String>,
    },
    Completed {
        summary: String,
        exit_code: i32,
    },
    Failed {
        error: String,
    },
}

/// Trait boundary for v0.2 ACP/CLI external sub-agent process adapters.
#[async_trait]
pub trait ExternalAgentRunner: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> ExternalAgentCapabilities;
    async fn run_task(
        &self,
        req: ExternalTaskRequest,
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()>;
    async fn cancel_task(&self, task_id: &str) -> ExternalResult<()>;
}

/// Placeholder v0.1 runner returning `ExternalError::NotImplemented` until v0.2 ACP adapters are wired.
#[derive(Debug, Clone)]
pub struct StubExternalRunner {
    config: ExternalAgentConfig,
}

impl StubExternalRunner {
    pub fn new(config: ExternalAgentConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &ExternalAgentConfig {
        &self.config
    }
}

#[async_trait]
impl ExternalAgentRunner for StubExternalRunner {
    fn id(&self) -> &str {
        &self.config.id
    }

    fn capabilities(&self) -> ExternalAgentCapabilities {
        ExternalAgentCapabilities::default()
    }

    async fn run_task(
        &self,
        _req: ExternalTaskRequest,
        _tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        Err(ExternalError::NotImplemented(self.config.id.clone()))
    }

    async fn cancel_task(&self, _task_id: &str) -> ExternalResult<()> {
        Err(ExternalError::NotImplemented(self.config.id.clone()))
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    /// Serializes the tests that install a thread-local tracing subscriber
    /// against every test that runs the permission bridges.
    ///
    /// A capture test pins a durable audit line through
    /// `tracing::subscriber::set_default`; `tracing` rebuilds its
    /// per-callsite interest cache on every subscriber install/drop, and a
    /// rebuild that overlaps another thread's dispatch can settle a callsite
    /// as "never" for the whole process. The capture then silently misses
    /// its line even though the bridge emitted it — observed as an empty
    /// capture once the parallel suite grew enough concurrent bridge tests
    /// (the line was there in a module-only or serial run).
    ///
    /// Both sides hold this guard, so install and dispatch never overlap and
    /// the assertion is decided by the code under test, not by a race.
    /// An async-aware (`tokio`) mutex is used on purpose: the bridge tests
    /// hold the guard across their own awaits, which a `std` guard must not.
    pub(crate) async fn tracing_lock() -> tokio::sync::MutexGuard<'static, ()> {
        static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        LOCK.lock().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn stub_external_runner_is_object_safe_and_returns_not_implemented() {
        let cfg = ExternalAgentConfig {
            id: "acp-claude".into(),
            name: "Claude Code ACP".into(),
            command: "claude".into(),
            args: vec!["--acp".into()],
            working_dir: None,
            env: BTreeMap::new(),
            timeout_secs: Some(300),
        };
        let runner: Arc<dyn ExternalAgentRunner> = Arc::new(StubExternalRunner::new(cfg));
        assert_eq!(runner.id(), "acp-claude");
        assert!(!runner.capabilities().supports_streaming);

        let (tx, _rx) = mpsc::channel(4);
        let req = ExternalTaskRequest {
            task_id: "task_1".into(),
            bot_id: "sess_1".into(),
            prompt: "Inspect repo".into(),
            working_dir: None,
            context_files: vec![],
            metadata: serde_json::json!({}),
        };

        let err = runner.run_task(req, tx).await.unwrap_err();
        assert!(matches!(err, ExternalError::NotImplemented(id) if id == "acp-claude"));
    }

    #[test]
    fn new_acp_events_serialize_with_snake_case_tags() {
        let cases: Vec<(ExternalAgentEvent, &str)> = vec![
            (
                ExternalAgentEvent::Plan {
                    entries: vec![PlanEntry {
                        content: "step 1".into(),
                        status: "pending".into(),
                        priority: Some("high".into()),
                    }],
                },
                "plan",
            ),
            (
                ExternalAgentEvent::Compaction { summary: None },
                "compaction",
            ),
            (
                ExternalAgentEvent::Notice {
                    message: "MCP unavailable".into(),
                },
                "notice",
            ),
            (
                ExternalAgentEvent::AvailableCommands {
                    commands: vec![AvailableCommand {
                        name: "compact".into(),
                        description: "Compact the session".into(),
                    }],
                },
                "available_commands",
            ),
            (
                ExternalAgentEvent::ModeChanged {
                    mode_id: "code".into(),
                },
                "mode_changed",
            ),
            (
                ExternalAgentEvent::ConfigChanged {
                    config_id: "mode".into(),
                    value: "code".into(),
                },
                "config_changed",
            ),
            (
                ExternalAgentEvent::SessionInfo { title: None },
                "session_info",
            ),
            (
                ExternalAgentEvent::UserMessage {
                    text: "hello".into(),
                },
                "user_message",
            ),
            (
                ExternalAgentEvent::ModelFallback {
                    requested: "gemini-4-hydrogen".into(),
                    effective: "auto".into(),
                },
                "model_fallback",
            ),
            (
                ExternalAgentEvent::Retry {
                    message: "rate limited".into(),
                },
                "retry",
            ),
        ];
        for (ev, tag) in cases {
            let json = serde_json::to_string(&ev).unwrap();
            assert!(json.contains(&format!("\"type\":\"{tag}\"")), "{json}");
            let decoded: ExternalAgentEvent = serde_json::from_str(&json).unwrap();
            assert_eq!(ev, decoded);
        }
    }

    #[test]
    fn external_event_serializes_cleanly() {
        let ev = ExternalAgentEvent::ToolActivity {
            name: "shell_exec".into(),
            summary: "cargo test".into(),
        };
        let json = serde_json::to_string(&ev).unwrap();
        let decoded: ExternalAgentEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(ev, decoded);
    }
}
