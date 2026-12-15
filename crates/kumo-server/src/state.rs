use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::EventEnvelope;
use tokio::sync::broadcast;

use kumo_agent::AgentLoop;
use kumo_bots::BotManager;
use kumo_computer::clocks::SixClocksSink;
use kumo_external::ExternalAgentManager;
use kumo_hooks::PluginManager;
use kumo_mcp::McpManager;
use kumo_memory::MemoryEngine;
use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
use kumo_security::{ApprovalGate, ComputerControl, Vault};
use kumo_store::Db;

use crate::computer::ComputerSessionManager;

/// Hard cap on any request body accepted by the API (1 MiB).
///
/// The daemon can `shell_exec` and write files, so a single unreasonably large
/// `POST` must not be able to pin memory before authorization even runs.
pub const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;

/// Transport-level resource limits for the HTTP server.
#[derive(Debug, Clone)]
pub struct ServerLimits {
    /// Max concurrent in-flight `/api` requests. `0` means unlimited.
    ///
    /// WebSocket connections do not consume a permit, so open UIs can never
    /// starve the request path.
    pub concurrency_limit: usize,
    /// Upper bound for a single `/api` request once it holds a permit.
    ///
    /// `/ws` is outside this deadline (see `build_router`).
    /// Waiting for a permit is bounded by the same value, so a saturated server
    /// rejects a request with 503 instead of queueing it forever.
    pub request_timeout: Duration,
    /// Extra origins allowed by CORS on top of the built-in loopback/Tauri set.
    pub allowed_origins: Vec<String>,
}

impl Default for ServerLimits {
    fn default() -> Self {
        Self {
            concurrency_limit: 64,
            // Comfortably above the provider HTTP timeouts (120 s), so a slow
            // upstream never looks like a dead daemon.
            request_timeout: Duration::from_secs(180),
            allowed_origins: Vec::new(),
        }
    }
}

/// Out-of-band quota prober injected by kumod (wraps
/// ExternalAgentManager::probe_rail_quota / probe_all_rails).
///
/// The server owns no probe logic of its own: POST /api/telemetry/refresh
/// asks this trait for fresh windows and persists them as quota
/// observations. None in AppState means refresh is a no-op that still
/// returns current telemetry. Boxed futures keep the trait dyn-compatible
/// without a helper crate.
pub trait QuotaRefresher: Send + Sync {
    fn refresh_rail(
        &self,
        rail_id: &str,
    ) -> Pin<Box<dyn Future<Output = Vec<kumo_external::QuotaProbeResult>> + Send + '_>>;
    fn refresh_all(
        &self,
    ) -> Pin<Box<dyn Future<Output = Vec<kumo_external::QuotaProbeResult>> + Send + '_>>;
}
/// Shared runtime state injected into all Axum HTTP and WebSocket handlers.
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub vault: Vault,
    pub approval_gate: ApprovalGate,
    pub plugin_manager: PluginManager,
    pub memory: MemoryEngine,
    pub bot_manager: BotManager,
    pub agent_loop: AgentLoop,
    pub mcp_manager: McpManager,
    pub external_agents: ExternalAgentManager,
    /// Quota prober for POST /api/telemetry/refresh; None in tests and
    /// any embedding that does not wire probes (refresh then just re-reads).
    pub quota_prober: Option<Arc<dyn QuotaRefresher>>,
    pub provider_login: ProviderLoginManager,
    /// Background CLI install jobs polled via
    /// `POST /api/providers/install/status`.
    pub provider_install: ProviderInstallManager,
    pub event_tx: broadcast::Sender<EventEnvelope>,
    pub started_at: Instant,
    pub server_limits: ServerLimits,
    /// Shared computer control lock (park/epoch/observation ledger).
    /// `Some` in production (kumod injects the single instance);
    /// `None` means computer control is not wired and every
    /// computer-surface call fails closed (contract §4.2).
    pub computer_control: Option<Arc<ComputerControl>>,
    /// Per-bot computer session records (daemon/clone lifecycle, frame
    /// cache, takeover application).
    pub computer_sessions: ComputerSessionManager,
    /// Shared six-clocks telemetry sink (`<data_dir>/computer/clocks`).
    pub clocks_sink: Arc<SixClocksSink>,
}
