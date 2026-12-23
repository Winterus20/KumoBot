use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use kumo_proto::{
    computer_surface_allowed, computer_surface_forbidden_tool, is_model_hidden_computer_tool,
    is_model_visible_computer_tool, is_model_visible_computer_tool_for_flight, ComputerConfig,
    ComputerFlightConfig, McpServerConfig, McpServerStatus, McpServerSummary, McpToolInfo,
    MCP_NONASCII_SEGMENT_MARKER,
};
use serde_json::{json, Value};
use tokio::sync::RwLock;
use tracing::{info, warn};

// Single source (F14 m3): the exposed-name format, the parser and the
// computer-surface id predicate live in `kumo-proto` and are shared by this
// crate, `kumo-agent`'s dispatch gate and `kumo-external`'s ACP/Copilot
// scope. Re-exported here so the historical `kumo_mcp::*` paths keep
// working (`lib.rs` and `browser_registration` rely on them).
pub use kumo_proto::{format_mcp_tool_name, is_computer_surface_server};

use kumo_provider::{ChatToolDef, ExternalToolProvider};

use kumo_computer::{route_target, RouteTarget};

use super::client::{call_output_from_result, McpClient};
use super::computer_middleware::{
    augment_browser_tool_schema, augment_computer_tool_schema,
    execute_computer_tool_with_route, filter_list_windows_result, is_error_result,
    synthetic_computer_act_mcp_info, synthetic_computer_check_mcp_info,
    synthetic_computer_find_mcp_info, synthetic_computer_say_mcp_info, window_class_and_title,
    ComputerMiddlewareState, RawDriverInvoker, SemanticRoute,
};
use super::{McpError, McpResult};

mod idle;

/// Optional holder-check callback wired by `kumod` (`(bot_id, tool_name) -> Option<refusal>`)
/// so native `batch_actions` / `scroll` repeat loops abort immediately on user takeover.
pub type ComputerHolderGuard = Arc<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

/// Optional step-caption sink wired by `kumod` (`(bot_id, caption) -> ()`)
/// so native single/batch computer calls narrate beside the agent cursor.
/// An empty caption finishes the narration (see
/// [`RawDriverInvoker::note_caption`]).
pub type ComputerCaptionSink = Arc<dyn Fn(&str, &str) + Send + Sync>;

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const COMPUTER_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

/// RAII scope owning a live `McpClient` OS child process (Cordis `PluginScope` pattern).
///
/// Dropping this scope immediately terminates the underlying child process so no orphan
/// MCP servers remain on reload, crash recovery, or daemon shutdown.
#[derive(Debug)]
pub struct McpServerScope {
    client: McpClient,
}

impl McpServerScope {
    pub fn new(client: McpClient) -> Self {
        Self { client }
    }

    pub fn client(&self) -> &McpClient {
        &self.client
    }
}

impl Drop for McpServerScope {
    fn drop(&mut self) {
        self.client.kill_sync();
    }
}

struct ManagedServer {
    config: McpServerConfig,
    status: McpServerStatus,
    scope: Option<McpServerScope>,
    tools: Vec<McpToolInfo>,
    error_message: Option<String>,
    // Idle eviction only drops the process/scope; the record and its tools
    // stay so the first real call can wake the same server in place.
    dormant: bool,
    last_used_at: Option<Instant>,
}

impl ManagedServer {
    fn summary(&self) -> McpServerSummary {
        McpServerSummary {
            id: self.config.id.clone(),
            name: self.config.name.clone(),
            // Dormant is manager-internal: outwardly it reads as a plain
            // disconnected server with its tools still advertised.
            status: if self.dormant {
                McpServerStatus::Disconnected
            } else {
                self.status
            },
            tools: self.tools.clone(),
            error_message: self.error_message.clone(),
        }
    }
}

#[derive(Default)]
struct McpRegistry {
    servers: HashMap<String, ManagedServer>,
    /// Maps exposed LLM tool name (`mcp__<server>__<tool>`) -> `(server_id, raw_tool_name)`.
    tool_index: HashMap<String, (String, String)>,
}

impl McpRegistry {
    fn rebuild_tool_index(&mut self) {
        self.tool_index.clear();
        for (server_id, server) in &self.servers {
            if server.status != McpServerStatus::Connected {
                continue;
            }
            for tool in &server.tools {
                let fqn = format_mcp_tool_name(server_id, &tool.name);
                self.tool_index
                    .insert(fqn, (server_id.clone(), tool.name.clone()));
            }
            if server_id.starts_with("computer-") {
                // KumoBot-synthesized semantic tools only: the model surface
                // is the four proto names (the pre-v2 synthetics such as
                // `batch_actions` are engine-internal now and route through
                // the dispatch arms, never through the index).
                for synthetic in kumo_proto::COMPUTER_SYNTHETIC_TOOLS {
                    let fqn = format_mcp_tool_name(server_id, synthetic);
                    self.tool_index
                        .insert(fqn, (server_id.clone(), synthetic.to_string()));
                }
            }
        }
    }
}

/// Manages external stdio MCP servers with OS process isolation, RAII cleanup, and crash isolation.
#[derive(Clone)]
pub struct McpManager {
    inner: Arc<RwLock<McpRegistry>>,
    request_timeout: Duration,
    computer_middleware:
        Arc<std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<ComputerMiddlewareState>>>>>,
    computer_holder_guard: Arc<std::sync::RwLock<Option<ComputerHolderGuard>>>,
    computer_caption_sink: Arc<std::sync::RwLock<Option<ComputerCaptionSink>>>,
    // Per-bot flight config (`kumod` writes it whenever a bot's computer
    // config is read or updated): the advertise path needs it to withhold
    // `computer_act` under Guide flight. A bot without an entry keeps the
    // flight-less verdict (`is_model_visible_computer_tool`), which is exactly
    // the pre-flight behaviour.
    computer_flight: Arc<std::sync::RwLock<HashMap<String, ComputerFlightConfig>>>,
    // Idle-clone lifecycle state (see `manager/idle.rs`): a setter override
    // for the eviction timeout, one spawn lock per server id, the lazily
    // started reaper handle aborted by `shutdown_all`, a counter of calls
    // currently dispatched to each evictable clone, and a permanent closed
    // flag set by `shutdown_all` so a late wake/registration cannot revive
    // the reaper.
    clone_idle_timeout_override: Arc<std::sync::RwLock<Option<Duration>>>,
    clone_spawn_locks: Arc<std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    clone_idle_reaper: Arc<std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>>,
    clone_in_flight_counters: Arc<std::sync::Mutex<HashMap<String, usize>>>,
    clone_idle_closed: Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for McpManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpManager")
            .field("request_timeout", &self.request_timeout)
            .finish()
    }
}

impl Default for McpManager {
    fn default() -> Self {
        Self::new()
    }
}

impl McpManager {
    pub fn new() -> Self {
        Self::with_timeout(DEFAULT_REQUEST_TIMEOUT)
    }

    pub fn with_timeout(request_timeout: Duration) -> Self {
        Self {
            inner: Arc::new(RwLock::new(McpRegistry::default())),
            request_timeout,
            computer_middleware: Arc::new(std::sync::Mutex::new(HashMap::new())),
            computer_holder_guard: Arc::new(std::sync::RwLock::new(None)),
            computer_caption_sink: Arc::new(std::sync::RwLock::new(None)),
            computer_flight: Arc::new(std::sync::RwLock::new(HashMap::new())),
            clone_idle_timeout_override: Arc::new(std::sync::RwLock::new(None)),
            clone_spawn_locks: Arc::new(std::sync::Mutex::new(HashMap::new())),
            clone_idle_reaper: Arc::new(std::sync::Mutex::new(None)),
            clone_in_flight_counters: Arc::new(std::sync::Mutex::new(HashMap::new())),
            clone_idle_closed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Wire an optional takeover guard used by the computer middleware inside
    /// multi-step loops (`scroll` repeat, `batch_actions`).
    pub fn set_computer_holder_guard(&self, guard: ComputerHolderGuard) {
        if let Ok(mut slot) = self.computer_holder_guard.write() {
            *slot = Some(guard);
        }
    }

    /// Wire an optional step-caption sink used by the computer middleware
    /// (`(bot_id, caption) -> ()`); an empty caption finishes the
    /// narration.
    pub fn set_computer_caption_sink(&self, sink: ComputerCaptionSink) {
        if let Ok(mut slot) = self.computer_caption_sink.write() {
            *slot = Some(sink);
        }
    }

    /// Publish one bot's flight config so the advertise path can apply the
    /// Guide rule (`computer_act` withheld) to that bot's `computer-` server.
    ///
    /// `kumod` calls this whenever it reads or updates the bot's computer
    /// config; `None` clears the entry and returns the advertise verdict to
    /// the flight-less `is_model_visible_computer_tool` rule. Callers key by
    /// the bot id the driver's isolated home already carries
    /// (`CUA_DRIVER_RS_HOME`), so no extra wiring is needed on the call path.
    pub fn set_bot_computer_flight(&self, bot_id: &str, flight: Option<ComputerFlightConfig>) {
        if let Ok(mut map) = self.computer_flight.write() {
            let bot_id = bot_id.trim();
            if bot_id.is_empty() {
                return;
            }
            match flight {
                Some(flight) => {
                    map.insert(bot_id.to_string(), flight);
                }
                None => {
                    map.remove(bot_id);
                }
            }
        }
    }

    /// The flight config known for the bot behind this `computer-` server, if
    /// any (`None` = not known, not "Drive").
    fn flight_for_driver_config(&self, config: &McpServerConfig) -> Option<ComputerFlightConfig> {
        let bot_id = bot_id_from_driver_config(config)?;
        self.computer_flight
            .read()
            .ok()
            .and_then(|map| map.get(&bot_id).copied())
    }

    fn clear_computer_middleware(&self, server_id: &str) {
        if let Ok(mut map) = self.computer_middleware.lock() {
            map.remove(server_id);
        }
    }

    fn computer_middleware_for(
        &self,
        server_id: &str,
    ) -> Arc<tokio::sync::Mutex<ComputerMiddlewareState>> {
        let mut map = self
            .computer_middleware
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        Arc::clone(
            map.entry(server_id.to_string()).or_insert_with(|| {
                Arc::new(tokio::sync::Mutex::new(ComputerMiddlewareState::new()))
            }),
        )
    }

    /// Connect timeout for one server: `computer-` drivers get the long
    /// ceiling unless a shorter explicit timeout was configured.
    fn connect_timeout_for(&self, server_id: &str) -> Duration {
        if server_id.starts_with("computer-")
            && self.request_timeout >= DEFAULT_REQUEST_TIMEOUT
        {
            self.request_timeout.max(COMPUTER_REQUEST_TIMEOUT)
        } else {
            self.request_timeout
        }
    }

    /// Shared connect + `tools/list` used by registration and by idle wake,
    /// so a woken clone is spawned exactly like a freshly registered one.
    async fn connect_and_list(
        &self,
        config: &McpServerConfig,
        connect_timeout: Duration,
    ) -> McpResult<(McpClient, Vec<McpToolInfo>)> {
        let client = match McpClient::connect(config, connect_timeout).await {
            Ok(client) => client,
            Err(err) => {
                warn!(server_id = %config.id, error = %err, "MCP server connect failed");
                return Err(err);
            }
        };
        match client.list_tools().await {
            Ok(tools) => Ok((client, tools)),
            Err(err) => {
                client.kill_sync();
                warn!(server_id = %config.id, error = %err, "MCP tools/list failed");
                Err(err)
            }
        }
    }

    /// Register or update an MCP server configuration and connect if `enabled == true`.
    ///
    /// Connection or handshake failures never crash the caller: the server is recorded with
    /// `McpServerStatus::Error` and its `error_message` populated.
    pub async fn add_or_update_server(&self, config: McpServerConfig) -> McpServerSummary {
        let server_id = config.id.clone();
        self.clear_computer_middleware(&server_id);

        // Serialize spawns per evictable clone so registration cannot race
        // an idle wake (or a second registration) for the same process.
        let evictable = idle::clone_is_evictable(&server_id, &config);
        let spawn_lock = if evictable {
            Some(self.spawn_lock_for(&server_id))
        } else {
            None
        };
        let _spawn_guard = match &spawn_lock {
            Some(lock) => Some(lock.lock().await),
            None => None,
        };

        // Mark `Starting` and drop any previous `McpServerScope` cleanly before spawning.
        {
            let mut reg = self.inner.write().await;
            reg.servers.insert(
                server_id.clone(),
                ManagedServer {
                    config: config.clone(),
                    status: if config.enabled {
                        McpServerStatus::Starting
                    } else {
                        McpServerStatus::Disconnected
                    },
                    scope: None,
                    tools: Vec::new(),
                    error_message: None,
                    dormant: false,
                    last_used_at: None,
                },
            );
            reg.rebuild_tool_index();
        }

        if !config.enabled {
            let reg = self.inner.read().await;
            return reg
                .servers
                .get(&server_id)
                .map(ManagedServer::summary)
                .expect("server just inserted");
        }

        let connect_timeout = self.connect_timeout_for(&server_id);
        match self.connect_and_list(&config, connect_timeout).await {
            Ok((client, tools)) => {
                info!(
                    server_id = %server_id,
                    tool_count = tools.len(),
                    "connected MCP stdio server"
                );
                let mut client = Some(client);
                let mut tools = Some(tools);
                let summary = {
                    let mut reg = self.inner.write().await;
                    // A manager closed by `shutdown_all` must not gain a
                    // live clone scope from a late-finishing registration:
                    // no reaper would ever evict it. Checked under the
                    // install lock, so shutdown either wins first (flag
                    // set, client dropped below) or reaps this scope.
                    let closed = evictable
                        && self
                            .clone_idle_closed
                            .load(std::sync::atomic::Ordering::SeqCst);
                    if !closed {
                        if let Some(entry) = reg.servers.get_mut(&server_id) {
                            entry.status = McpServerStatus::Connected;
                            entry.scope = Some(McpServerScope::new(
                                client.take().expect("client not yet installed"),
                            ));
                            entry.tools = tools.take().expect("tools not yet installed");
                            entry.error_message = None;
                            entry.dormant = false;
                            entry.last_used_at = Some(Instant::now());
                        }
                    }
                    reg.rebuild_tool_index();
                    reg.servers
                        .get(&server_id)
                        .map(ManagedServer::summary)
                        .expect("server exists")
                };
                // Closed case: kill the just-connected client and leave
                // the record dry (Starting, no scope) instead of Error.
                if let Some(client) = client.take() {
                    client.kill_sync();
                }
                if evictable {
                    self.ensure_clone_idle_reaper_started();
                }
                summary
            }
            Err(err) => self.mark_server_error(&server_id, err.to_string()).await,
        }
    }

    async fn mark_server_error(&self, server_id: &str, message: String) -> McpServerSummary {
        let mut reg = self.inner.write().await;
        if let Some(entry) = reg.servers.get_mut(server_id) {
            entry.status = McpServerStatus::Error;
            entry.scope = None;
            entry.tools.clear();
            entry.error_message = Some(message);
            entry.dormant = false;
            entry.last_used_at = None;
        }
        reg.rebuild_tool_index();
        reg.servers
            .get(server_id)
            .map(ManagedServer::summary)
            .unwrap_or_else(|| McpServerSummary {
                id: server_id.to_string(),
                name: server_id.to_string(),
                status: McpServerStatus::Error,
                tools: Vec::new(),
                error_message: Some("MCP server missing".into()),
            })
    }

    /// Remove an MCP server and drop its `McpServerScope` (killing its OS process).
    pub async fn remove_server(&self, server_id: &str) -> bool {
        self.clear_computer_middleware(server_id);
        self.forget_clone_spawn_lock(server_id);
        let mut reg = self.inner.write().await;
        let removed = reg.servers.remove(server_id);
        reg.rebuild_tool_index();
        drop(reg);
        if let Some(mut srv) = removed {
            if let Some(scope) = srv.scope.take() {
                scope.client().shutdown().await;
            }
            true
        } else {
            false
        }
    }

    pub async fn list_servers(&self) -> Vec<McpServerSummary> {
        let mut reg = self.inner.write().await;
        let mut changed = false;

        for server in reg.servers.values_mut() {
            // A dormant clone has no scope by design: it must not be
            // demoted to Error or lose its tools here.
            if server.status == McpServerStatus::Connected && !server.dormant {
                let alive = server
                    .scope
                    .as_ref()
                    .map(|s| s.client().is_alive())
                    .unwrap_or(false);
                if !alive {
                    server.status = McpServerStatus::Error;
                    server.scope = None;
                    server.tools.clear();
                    if server.error_message.is_none() {
                        server.error_message =
                            Some("MCP server process exited unexpectedly".to_string());
                    }
                    changed = true;
                }
            }
        }

        if changed {
            reg.rebuild_tool_index();
        }

        let mut list: Vec<McpServerSummary> =
            reg.servers.values().map(ManagedServer::summary).collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        list
    }

    pub async fn get_server(&self, server_id: &str) -> Option<McpServerSummary> {
        self.list_servers()
            .await
            .into_iter()
            .find(|s| s.id == server_id)
    }

    /// Return the configurations of all enabled MCP servers, sorted by id.
    ///
    /// This is the user-intent view (the `enabled` flag), regardless of
    /// connection status: callers that hand the configs to another agent
    /// (e.g. ACP `mcpServers` passthrough) let that agent spawn the servers
    /// itself, so a server that failed to connect here is still included.
    pub async fn enabled_configs(&self) -> Vec<McpServerConfig> {
        let reg = self.inner.read().await;
        let mut configs: Vec<McpServerConfig> = reg
            .servers
            .values()
            .filter(|server| server.config.enabled)
            .map(|server| server.config.clone())
            .collect();
        configs.sort_by(|a, b| a.id.cmp(&b.id));
        configs
    }

    /// Return the tracked configuration for `server_id`, if any.
    ///
    /// This is the single-server counterpart of [`Self::enabled_configs`]:
    /// a disabled server counts as not found, so callers switching from
    /// scanning `enabled_configs()` keep the same enabled-only view.
    /// Lookup is by exact server id (the registry key).
    pub async fn config_for_server(&self, server_id: &str) -> Option<McpServerConfig> {
        let reg = self.inner.read().await;
        reg.servers
            .get(server_id)
            .filter(|server| server.config.enabled)
            .map(|server| server.config.clone())
    }

    /// Return the enabled configurations a bot may receive under its
    /// computer config, sorted by id. This is the per-bot view of
    /// [`Self::enabled_configs`] and the registry half of the single
    /// general/surface rule (`kumo_proto::computer_surface_allowed`), aligned
    /// with the native dispatch gate in `kumo-agent::mcp_surface` and the
    /// ACP/Copilot scope in `kumo-external`:
    ///
    /// - General-purpose servers (id without the `browser-`/`computer-`
    ///   prefix) are **not** gated by the computer surface: only their
    ///   `enabled` flag matters, so they pass in every mode, with or
    ///   without an allowlist entry (the original ACP passthrough
    ///   behaviour for general MCP).
    /// - Computer-surface servers ([`is_computer_surface_server`]) pass
    ///   only while the mode is not `Off` *and* their **id** (never the
    ///   display name) appears in `computer.mcp_servers`.
    ///
    /// Unknown ids in the allowlist are ignored, and a disabled server
    /// never passes. The predicate lives in `kumo-proto` (exhaustive on
    /// [`ComputerMode`](kumo_proto::ComputerMode), no wildcard), so a future
    /// mode variant fails compilation there and every surface inherits the
    /// same explicit decision.
    pub async fn enabled_configs_for_bot(&self, computer: &ComputerConfig) -> Vec<McpServerConfig> {
        self.enabled_configs()
            .await
            .into_iter()
            .filter(|config| computer_surface_allowed(computer, &config.id))
            .collect()
    }

    /// Return all connected MCP tools formatted as provider `ChatToolDef` schemas.
    ///
    /// A `computer-` server advertises **only the model-visible surface**:
    /// the four proto semantic tools
    /// ([`kumo_proto::COMPUTER_SEMANTIC_TOOLS`]) as synthetics, and no driver
    /// verb (every one of them is withheld by
    /// [`kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS`]). The verdict is the
    /// flight-aware one ([`is_model_visible_computer_tool_for_flight`]) when
    /// the bot's flight config is known ([`Self::set_bot_computer_flight`]),
    /// otherwise the flight-less [`is_model_visible_computer_tool`] — so a
    /// Guide flight never advertises `computer_act`.
    ///
    /// `browser-` (Playwright clone) and general servers are unchanged: every
    /// connected tool is advertised, with the approval claim added on a
    /// browser action.
    pub async fn list_tool_defs(&self) -> Vec<ChatToolDef> {
        let reg = self.inner.read().await;
        let mut defs = Vec::new();
        for (server_id, server) in &reg.servers {
            if server.status != McpServerStatus::Connected {
                continue;
            }
            // Every computer-surface server is augmented, not only the
            // `computer-` driver: a `browser-` (Playwright clone) action is
            // gated by the same approval modes, so the native turn path has
            // to advertise the same `risk` claim the relay does — otherwise
            // the model using this path could never learn the argument.
            let is_computer_surface = is_computer_surface_server(server_id);
            let is_computer_driver = server_id.starts_with("computer-");
            let flight = if is_computer_driver {
                self.flight_for_driver_config(&server.config)
            } else {
                None
            };
            for tool in &server.tools {
                if is_computer_driver
                    && !is_model_visible_computer_tool_for_flight(
                        server_id,
                        &tool.name,
                        flight.as_ref(),
                    )
                {
                    // Withheld from the model surface: the driver still
                    // advertises it and KumoBot's internal door still calls
                    // it, but the model never sees it.
                    continue;
                }
                let fqn = format_mcp_tool_name(server_id, &tool.name);
                let mut input_schema = tool.input_schema.clone();
                let desc_opt = if !is_computer_surface {
                    tool.description.clone()
                } else if is_computer_driver {
                    augment_computer_tool_schema(
                        &tool.name,
                        tool.description.as_deref(),
                        &mut input_schema,
                    )
                } else {
                    // A `browser-` surface gets the approval claim only:
                    // its tool set is Playwright's, not KumoBot's, so no
                    // driver-only parameter and no synthetic tool is added.
                    augment_browser_tool_schema(
                        &tool.name,
                        tool.description.as_deref(),
                        &mut input_schema,
                    )
                };
                let description = match desc_opt {
                    Some(desc) if !desc.trim().is_empty() => {
                        format!("[MCP:{server_id}] {desc}")
                    }
                    _ => format!("[MCP:{server_id}] {}", tool.name),
                };
                defs.push(ChatToolDef {
                    name: fqn,
                    description,
                    input_schema,
                });
            }
            if is_computer_driver {
                for info in [
                    synthetic_computer_act_mcp_info(server_id),
                    synthetic_computer_find_mcp_info(server_id),
                    synthetic_computer_check_mcp_info(server_id),
                    synthetic_computer_say_mcp_info(server_id),
                ] {
                    if !is_model_visible_computer_tool_for_flight(
                        server_id,
                        &info.name,
                        flight.as_ref(),
                    ) {
                        // Guide flight withholds the mutating semantic tool.
                        continue;
                    }
                    let fqn = format_mcp_tool_name(server_id, &info.name);
                    let description = match &info.description {
                        Some(desc) if !desc.trim().is_empty() => {
                            format!("[MCP:{server_id}] {desc}")
                        }
                        _ => format!("[MCP:{server_id}] {}", info.name),
                    };
                    defs.push(ChatToolDef {
                        name: fqn,
                        description,
                        input_schema: info.input_schema,
                    });
                }
            }
        }
        defs.sort_by(|a, b| a.name.cmp(&b.name));
        defs
    }

    /// Resolve an exposed tool name to its client, or the honest lookup error.
    async fn resolve_tool_client(
        &self,
        tool_fqn: &str,
    ) -> McpResult<(
        String,
        String,
        McpClient,
        Option<String>,
        Option<idle::CloneInFlightGuard>,
    )> {
        let reg = self.inner.read().await;
        let (server_id, raw_name) = reg
            .tool_index
            .get(tool_fqn)
            .cloned()
            .ok_or_else(|| McpError::ToolNotFound(tool_fqn.to_string()))?;

        let server = reg
            .servers
            .get(&server_id)
            .ok_or_else(|| McpError::ServerNotFound(server_id.clone()))?;

        if server.status != McpServerStatus::Connected {
            return Err(McpError::ServerUnavailable {
                server_id,
                status: server.status,
            });
        }

        // Dormant records are internally Connected but have no process:
        // report them disconnected instead of leaking that fiction here.
        if server.dormant {
            return Err(McpError::ServerUnavailable {
                server_id,
                status: McpServerStatus::Disconnected,
            });
        }

        let client = server
            .scope
            .as_ref()
            .map(|s| s.client().clone())
            .ok_or_else(|| McpError::ServerUnavailable {
                server_id: server_id.clone(),
                status: server.status,
            })?;
        // Track the call before the read lock drops, so eviction can never
        // reclaim the process between taking this client and dispatch.
        let in_flight_guard = if idle::clone_is_evictable(&server_id, &server.config) {
            Some(self.begin_clone_call(&server_id))
        } else {
            None
        };
        let bot_id = bot_id_from_driver_config(&server.config);

        Ok((server_id, raw_name, client, bot_id, in_flight_guard))
    }

    /// Last-line computer-surface gate, applied before anything is sent to
    /// the driver (contract §1.7 defence in depth): the agent gate is the
    /// primary defence, this is the floor beneath it.
    ///
    /// - On a computer-surface server (`browser-`/`computer-`), a forbidden
    ///   code-exec name or an unverifiable (non-ASCII/control) name is refused.
    /// - On a `computer-` server, anything outside the model-visible surface
    ///   ([`is_model_visible_computer_tool`]: allowlist minus the withheld
    ///   operating/diagnostic mask) is refused (default-deny; `browser-`
    ///   servers are not squeezed through the driver allowlist).
    ///
    /// The unverifiable check runs on BOTH strings it can legitimately
    /// appear in (F1): the raw server-side name carries the non-ASCII or
    /// control characters themselves (the exact twin of the external/
    /// native surface raw-name rule), while the format stage writes
    /// [`MCP_NONASCII_SEGMENT_MARKER`] only into the formatted exposed
    /// name — a raw name never contains that marker unless it literally
    /// spells it, so checking the raw name alone could never fire for a
    /// real unicode tool. A refusal never reaches the server process.
    fn computer_surface_gate(server_id: &str, raw_name: &str, tool_fqn: &str) -> McpResult<()> {
        if !is_computer_surface_server(server_id) {
            return Ok(());
        }
        if let Some(message) = Self::computer_safety_refusal(raw_name, tool_fqn) {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: raw_name.to_string(),
                message,
            });
        }
        if server_id.starts_with("computer-") && is_model_hidden_computer_tool(raw_name) {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: raw_name.to_string(),
                message: format!(
                    "tool '{raw_name}' is not exposed to the model surface \
                     (withheld driver-internal operating/diagnostic tool)"
                ),
            });
        }
        if !is_model_visible_computer_tool(server_id, raw_name) {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: raw_name.to_string(),
                message: format!("tool '{raw_name}' is not exposed to the model surface"),
            });
        }
        Ok(())
    }

    /// The safety half of the surface gate — unverifiable name, forbidden
    /// code-exec class — shared by the model gate above and the internal
    /// (non-model) door below.
    ///
    /// Visibility is deliberately **not** part of it: withholding a tool from
    /// the model is a selection decision, while these two classes are
    /// unsafe to run at all.
    fn computer_safety_refusal(raw_name: &str, tool_fqn: &str) -> Option<String> {
        if raw_name.chars().any(|c| !c.is_ascii() || c.is_control())
            || tool_fqn.contains(MCP_NONASCII_SEGMENT_MARKER)
        {
            return Some(format!(
                "tool '{raw_name}' is not exposed to the model surface \
                 (unverifiable non-ASCII tool name)"
            ));
        }
        if let Some(reason) = computer_surface_forbidden_tool(raw_name) {
            return Some(format!(
                "tool '{raw_name}' is not exposed to the model surface: {reason}"
            ));
        }
        None
    }

    /// Direct raw driver call for passive UI frame capture (`capture_frame`).
    /// Enforces the **safety floor** ([`Self::computer_safety_refusal`]: no
    /// code-exec name, no unverifiable name) but bypasses `ComputerMiddlewareState`
    /// so periodic preview frames never mutate agent snapshots or revisions.
    ///
    /// Deliberately *not* the model-visibility gate: this is KumoBot's own
    /// passive capture (it calls `get_desktop_state`/`get_window_state`, both
    /// withheld from the model surface), exactly like
    /// [`Self::call_computer_internal_tool`]. The model cannot reach this
    /// function: it takes a raw driver name plus a server id, never an exposed
    /// tool name.
    pub async fn call_computer_frame_raw(
        &self,
        server_id: &str,
        tool_name: &str,
        args: Value,
    ) -> McpResult<crate::client::McpCallOutput> {
        if !is_computer_surface_server(server_id) {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: tool_name.to_string(),
                message: format!(
                    "passive frame capture is only available on a computer-surface server \
                     (got '{server_id}')"
                ),
            });
        }
        let fqn = format_mcp_tool_name(server_id, tool_name);
        if let Some(message) = Self::computer_safety_refusal(tool_name, &fqn) {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: tool_name.to_string(),
                message,
            });
        }
        let (client, _in_flight_guard) = {
            let reg = self.inner.read().await;
            let server = reg
                .servers
                .get(server_id)
                .ok_or_else(|| McpError::ServerNotFound(server_id.to_string()))?;
            // Passive preview polls must not wake (or stamp) a dormant
            // clone; unavailable is the existing no-frame path upstream.
            if server.dormant {
                return Err(McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: McpServerStatus::Disconnected,
                });
            }
            if server.status != McpServerStatus::Connected {
                return Err(McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: server.status,
                });
            }
            let client = server
                .scope
                .as_ref()
                .map(|s| s.client().clone())
                .ok_or_else(|| McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: server.status,
                })?;
            // Guard only on the live path and still under the read lock,
            // so eviction cannot reclaim the process mid-capture.
            let guard = if idle::clone_is_evictable(server_id, &server.config) {
                Some(self.begin_clone_call(server_id))
            } else {
                None
            };
            (client, guard)
        };
        match client.call_tool(tool_name, args).await {
            Ok(output) => Ok(output),
            Err(
                err @ (McpError::ProcessExited { .. } | McpError::Timeout { .. } | McpError::Io(_)),
            ) => {
                warn!(
                    server_id = %server_id,
                    tool_name = %tool_name,
                    error = %err,
                    "MCP server failed during passive frame capture; isolating server"
                );
                let _ = self.mark_server_error(server_id, err.to_string()).await;
                Err(err)
            }
            Err(err) => Err(err),
        }
    }

    /// The bot's reachable `browser-` (Playwright clone) server, if any.
    ///
    /// "Reachable" = enabled in the registry, connected and not dormant: a
    /// routed call that cannot be answered would only pay a failed attempt
    /// before falling back. When the bot id of the `computer-` server is
    /// known, only that bot's own browser clone (id = `browser-<suffix of the
    /// same bot id>`) may be selected — never another bot's browser.
    async fn enabled_browser_server_for(&self, bot_id: Option<&str>) -> Option<String> {
        let reg = self.inner.read().await;
        let mut candidates: Vec<String> = reg
            .servers
            .values()
            .filter(|server| {
                server.config.enabled
                    && server.status == McpServerStatus::Connected
                    && !server.dormant
                    && server.config.id.starts_with("browser-")
            })
            .filter(|server| match bot_id {
                Some(bot_id) => {
                    server.config.id == crate::browser_registration::browser_server_id(bot_id)
                }
                None => true,
            })
            .map(|server| server.config.id.clone())
            .collect();
        candidates.sort();
        candidates.into_iter().next()
    }

    /// One sibling-server call for browser routing: `browser-` tools only, the
    /// same safety floor as every other dispatch, and the in-flight guard of
    /// an evictable clone held for the whole call.
    async fn call_sibling_server_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        args: Value,
    ) -> McpResult<Value> {
        if !server_id.starts_with("browser-") {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: tool_name.to_string(),
                message: format!(
                    "browser routing may only reach a `browser-` server (got '{server_id}')"
                ),
            });
        }
        let fqn = format_mcp_tool_name(server_id, tool_name);
        Self::computer_surface_gate(server_id, tool_name, &fqn)?;
        let (_, _, client, _, _in_flight_guard) = self.resolve_tool_client(&fqn).await?;
        client.call_tool_raw(tool_name, args).await
    }

    /// Internal (non-model) driver call for KumoBot's own diagnostics — the
    /// registration readiness probe in particular
    /// (`computer_registration::ensure_computer_clone_with_config`).
    ///
    /// Why a separate door exists: the probe is a `get_screen_size` call, and
    /// that tool is withheld from the model surface
    /// ([`kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS`]). The model gate
    /// ([`Self::computer_surface_gate`]) therefore refuses it by design, while
    /// the probe must keep proving that the driver answers — a healthy driver
    /// is not less healthy for losing a model-facing tool.
    ///
    /// The door is deliberately narrow:
    ///
    /// - `computer-` servers only: no `browser-` or general server is reachable
    ///   through it, so it can never become a general gate bypass;
    /// - the safety floor ([`Self::computer_safety_refusal`]) still runs — a
    ///   forbidden code-exec class name or an unverifiable (non-ASCII/control)
    ///   name is refused exactly as on the model path;
    /// - the tool index is not consulted and the name is not advertised, so the
    ///   model cannot spell its way here (a call arrives as an exposed name,
    ///   and this function takes a raw driver name plus a server id);
    /// - the computer middleware is bypassed, like [`Self::call_computer_frame_raw`]:
    ///   a diagnostic read must not mutate agent snapshots, revisions or the
    ///   pending-approval state.
    ///
    /// Transport and process failures isolate the server exactly like the
    /// model path; a tool-level `isError` result comes back as `Ok` output with
    /// `is_error` set, so the caller can tell "driver answered with an error"
    /// from "driver never answered".
    pub async fn call_computer_internal_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        args: Value,
    ) -> McpResult<crate::client::McpCallOutput> {
        if !server_id.starts_with("computer-") {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: tool_name.to_string(),
                message: format!(
                    "internal computer diagnostics are only available on a `computer-` server \
                     (got '{server_id}')"
                ),
            });
        }
        let fqn = format_mcp_tool_name(server_id, tool_name);
        if let Some(message) = Self::computer_safety_refusal(tool_name, &fqn) {
            return Err(McpError::ToolExecution {
                server_id: server_id.to_string(),
                tool_name: tool_name.to_string(),
                message,
            });
        }
        let (client, _in_flight_guard) = {
            let reg = self.inner.read().await;
            let server = reg
                .servers
                .get(server_id)
                .ok_or_else(|| McpError::ServerNotFound(server_id.to_string()))?;
            // Internal probes neither wake nor stamp a dormant clone.
            if server.dormant {
                return Err(McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: McpServerStatus::Disconnected,
                });
            }
            if server.status != McpServerStatus::Connected {
                return Err(McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: server.status,
                });
            }
            let client = server
                .scope
                .as_ref()
                .map(|s| s.client().clone())
                .ok_or_else(|| McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: server.status,
                })?;
            // Guard only on the live path and still under the read lock,
            // so eviction cannot reclaim the process mid-probe.
            let guard = if idle::clone_is_evictable(server_id, &server.config) {
                Some(self.begin_clone_call(server_id))
            } else {
                None
            };
            (client, guard)
        };
        match client.call_tool(tool_name, args).await {
            Ok(output) => Ok(output),
            Err(
                err @ (McpError::ProcessExited { .. } | McpError::Timeout { .. } | McpError::Io(_)),
            ) => {
                warn!(
                    server_id = %server_id,
                    tool_name = %tool_name,
                    error = %err,
                    "MCP server failed during an internal computer diagnostic; isolating server"
                );
                let _ = self.mark_server_error(server_id, err.to_string()).await;
                Err(err)
            }
            Err(err) => Err(err),
        }
    }

    /// Invoke an MCP tool and keep the full payload (images + structured
    /// content). Transport/process failures isolate the server exactly like
    /// [`Self::call_tool`]; a tool-level `isError` result is returned as
    /// `Ok` output with `is_error` set, so structured refusals survive.
    pub async fn call_tool_with_images(
        &self,
        tool_fqn: &str,
        args: Value,
    ) -> McpResult<crate::client::McpCallOutput> {
        let (_, _, output) = self.call_tool_inner(tool_fqn, args).await?;
        Ok(output)
    }

    async fn call_tool_inner(
        &self,
        tool_fqn: &str,
        args: Value,
    ) -> McpResult<(String, String, crate::client::McpCallOutput)> {
        // Real model calls wake a dormant clone; frame/probe paths do not.
        self.wake_if_dormant_for_tool(tool_fqn).await?;
        let (server_id, raw_name, client, bot_id, _in_flight_guard) =
            self.resolve_tool_client(tool_fqn).await?;
        Self::computer_surface_gate(&server_id, &raw_name, tool_fqn)?;

        if server_id.starts_with("computer-") {
            let mw_arc = self.computer_middleware_for(&server_id);
            let mut mw = mw_arc.lock().await;
            let holder_guard = self
                .computer_holder_guard
                .read()
                .ok()
                .and_then(|g| g.clone());
            let caption_sink = self
                .computer_caption_sink
                .read()
                .ok()
                .and_then(|s| s.clone());
            let mut invoker = McpClientInvoker {
                client: &client,
                manager: self,
                bot_id: bot_id.as_deref(),
                holder_guard: holder_guard.as_ref(),
                caption_sink: caption_sink.as_ref(),
                last_error: None,
            };
            // Browser priority, decided BEFORE the desktop dispatch: only the
            // two tools that act on one identified window are routable, and
            // only when the bot really has a reachable `browser-` server and
            // the target window is a browser.
            let route = if is_browser_routable_semantic_tool(&raw_name) {
                let browser_id = self.enabled_browser_server_for(bot_id.as_deref()).await;
                match browser_id {
                    Some(browser_id) => {
                        let window = window_for_route(&mw, &args);
                        match window {
                            Some((pid, window_id)) => {
                                let listed = invoker.invoke_raw("list_windows", json!({})).await;
                                // One light enumeration: the class/title the
                                // routing decision needs are not cached.
                                mw.note_light_poll();
                                listed.ok().and_then(|mut listed| {
                                    filter_list_windows_result(&mut listed);
                                    if is_error_result(&listed) {
                                        return None;
                                    }
                                    window_class_and_title(&listed, pid, window_id)
                                })
                                .and_then(|(class_name, title)| {
                                    match route_target(
                                        class_name.as_deref(),
                                        title.as_deref(),
                                        Some(&browser_id),
                                    ) {
                                        RouteTarget::Browser { server_id } => {
                                            Some(SemanticRoute::Browser { server_id })
                                        }
                                        RouteTarget::Desktop => None,
                                    }
                                })
                            }
                            None => None,
                        }
                    }
                    None => None,
                }
            } else {
                None
            };
            match execute_computer_tool_with_route(
                &mut mw, &mut invoker, &raw_name, args, false, route,
            )
            .await
            {
                Ok(result) => {
                    let is_error = result
                        .get("isError")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if _in_flight_guard.is_some() {
                        self.stamp_server_used(&server_id).await;
                    }
                    return Ok((
                        server_id,
                        raw_name,
                        call_output_from_result(&result, is_error),
                    ));
                }
                Err(msg) => {
                    if let Some(err) = invoker.last_error.take() {
                        if matches!(
                            err,
                            McpError::ProcessExited { .. }
                                | McpError::Timeout { .. }
                                | McpError::Io(_)
                        ) {
                            warn!(
                                server_id = %server_id,
                                tool_name = %raw_name,
                                error = %err,
                                "MCP server failed during tool execution; isolating server"
                            );
                            let _ = self.mark_server_error(&server_id, err.to_string()).await;
                        }
                        return Err(err);
                    }
                    return Err(McpError::ToolExecution {
                        server_id,
                        tool_name: raw_name,
                        message: msg,
                    });
                }
            }
        }

        match client.call_tool(&raw_name, args).await {
            Ok(output) => {
                if _in_flight_guard.is_some() {
                    self.stamp_server_used(&server_id).await;
                }
                Ok((server_id, raw_name, output))
            }
            Err(
                err @ (McpError::ProcessExited { .. } | McpError::Timeout { .. } | McpError::Io(_)),
            ) => {
                warn!(
                    server_id = %server_id,
                    tool_name = %raw_name,
                    error = %err,
                    "MCP server failed during tool execution; isolating server"
                );
                let _ = self.mark_server_error(&server_id, err.to_string()).await;
                Err(err)
            }
            Err(err) => Err(err),
        }
    }

    /// Invoke an MCP tool by its exposed namespaced name (`mcp__<server_id>__<tool_name>`).
    ///
    /// Model path: text only. Image blocks and `structuredContent` are
    /// dropped here; use [`Self::call_tool_with_images`] (or the
    /// `ExternalToolProvider::call_tool_payload` override) where they are
    /// needed. A tool-level error becomes [`McpError::ToolExecution`], the
    /// historical behaviour.
    ///
    /// If the target server crashes or exits during invocation, it is marked `Error` and its
    /// scope is dropped without disturbing `kumod`, other bots, or other MCP servers.
    pub async fn call_tool(&self, tool_fqn: &str, args: Value) -> McpResult<String> {
        let (server_id, raw_name, output) = self.call_tool_inner(tool_fqn, args).await?;
        if output.is_error {
            Err(McpError::ToolExecution {
                server_id,
                tool_name: raw_name,
                message: output.text,
            })
        } else {
            Ok(output.text)
        }
    }

    /// Gracefully shut down all running MCP child processes.
    pub async fn shutdown_all(&self) {
        self.stop_clone_idle_reaper();
        let scopes: Vec<McpServerScope> = {
            let mut reg = self.inner.write().await;
            let mut out = Vec::new();
            for server in reg.servers.values_mut() {
                if let Some(scope) = server.scope.take() {
                    out.push(scope);
                }
                if server.status == McpServerStatus::Connected
                    || server.status == McpServerStatus::Starting
                {
                    server.status = McpServerStatus::Disconnected;
                }
                server.tools.clear();
                server.dormant = false;
                server.last_used_at = None;
            }
            reg.rebuild_tool_index();
            out
        };

        for scope in scopes {
            scope.client().shutdown().await;
        }
    }
}

fn bot_id_from_driver_config(config: &McpServerConfig) -> Option<String> {
    let home = config.env.get("CUA_DRIVER_RS_HOME")?;
    let path = std::path::Path::new(home);
    if path.file_name().and_then(|n| n.to_str()) != Some("cua-driver-home") {
        return None;
    }
    path.parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Whether `raw_tool` is one of the two semantic tools that can be routed to
/// the bot's `browser-` server (both act on one identified window).
fn is_browser_routable_semantic_tool(raw_tool: &str) -> bool {
    raw_tool == "computer_find" || raw_tool == "computer_act"
}

/// The window one semantic call acts on, for the routing decision
/// (`ComputerMiddlewareState::semantic_window`: the same rule the executors
/// use).
fn window_for_route(state: &ComputerMiddlewareState, args: &Value) -> Option<(u32, i64)> {
    state.semantic_window(args)
}

struct McpClientInvoker<'a> {
    client: &'a McpClient,
    /// The manager itself, for the browser-routing channel
    /// ([`RawDriverInvoker::invoke_browser`]). `None` on paths that must not
    /// reach a sibling server.
    manager: &'a McpManager,
    bot_id: Option<&'a str>,
    holder_guard: Option<&'a ComputerHolderGuard>,
    caption_sink: Option<&'a ComputerCaptionSink>,
    last_error: Option<McpError>,
}

#[async_trait]
impl RawDriverInvoker for McpClientInvoker<'_> {
    async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
        match self.client.call_tool_raw(tool_name, args).await {
            Ok(result) => Ok(result),
            Err(err) => {
                let msg = err.to_string();
                self.last_error = Some(err);
                Err(msg)
            }
        }
    }

    /// Browser routing channel: the target `browser-` server answers
    /// Playwright's own tool, and any failure comes back as a plain `Err`
    /// string so the semantic executor falls back to the desktop path with a
    /// note (a step is never silently dropped).
    async fn invoke_browser(
        &mut self,
        server_id: &str,
        tool_name: &str,
        args: Value,
    ) -> Result<Value, String> {
        self.manager
            .call_sibling_server_tool(server_id, tool_name, args)
            .await
            .map_err(|err| err.to_string())
    }

    fn check_takeover(&self, tool_name: &str) -> Option<String> {
        let (Some(bot_id), Some(guard)) = (self.bot_id, self.holder_guard) else {
            return None;
        };
        guard(bot_id, tool_name)
    }

    fn note_caption(&self, caption: &str) {
        let (Some(bot_id), Some(sink)) = (self.bot_id, self.caption_sink) else {
            return;
        };
        sink(bot_id, caption);
    }
}

#[async_trait]
impl ExternalToolProvider for McpManager {
    async fn list_tools(&self) -> Vec<ChatToolDef> {
        self.list_tool_defs().await
    }

    async fn call_tool(&self, name: &str, args: Value) -> anyhow::Result<String> {
        self.call_tool(name, args)
            .await
            .map_err(anyhow::Error::from)
    }

    /// Payload override: images + `structuredContent` ride along for the
    /// computer gate (revision/effect/delivery), while `text` stays the
    /// model-visible part. A tool-level error surfaces as
    /// `is_error: true` in the payload — not as a transport `Err` — so a
    /// structured driver refusal is never flattened to a string.
    async fn call_tool_payload(
        &self,
        name: &str,
        args: Value,
    ) -> anyhow::Result<kumo_provider::ToolCallPayload> {
        let output = self
            .call_tool_with_images(name, args)
            .await
            .map_err(anyhow::Error::from)?;
        Ok(kumo_provider::ToolCallPayload {
            text: output.text,
            is_error: output.is_error,
            images: output
                .images
                .into_iter()
                .take(1)
                .filter(|block| block.data_base64.len() <= 1024 * 1024)
                .map(|block| kumo_provider::ToolImageBlock {
                    mime: block.mime,
                    data_base64: block.data_base64,
                })
                .collect(),
            structured: output.structured_json,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use kumo_proto::{ComputerConfig, ComputerMode, McpServerConfig};

    use super::*;

    fn config(id: &str, enabled: bool) -> McpServerConfig {
        McpServerConfig {
            id: id.into(),
            name: format!("name-{id}"),
            // Deliberately unspawnable: an enabled server whose connect fails
            // immediately is still reported by enabled_configs (user intent),
            // while a disabled one never reaches spawn at all.
            command: "kumo-mcp-test-no-such-binary".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled,
        }
    }

    #[tokio::test]
    async fn enabled_configs_returns_only_enabled_servers_sorted_by_id() {
        let manager = McpManager::new();
        manager.add_or_update_server(config("zeta", false)).await;
        manager.add_or_update_server(config("beta", true)).await;
        manager.add_or_update_server(config("alpha", true)).await;

        let configs = manager.enabled_configs().await;
        let ids: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["alpha", "beta"]);
        assert!(configs.iter().all(|c| c.enabled));
    }

    #[tokio::test]
    async fn config_for_server_returns_enabled_config_and_none_for_others() {
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;
        manager.add_or_update_server(config("beta", false)).await;

        assert_eq!(
            manager.config_for_server("alpha").await,
            Some(config("alpha", true))
        );
        // Disabled counts as not found, mirroring `enabled_configs()`.
        assert_eq!(manager.config_for_server("beta").await, None);
        assert_eq!(manager.config_for_server("unknown").await, None);
    }

    fn computer(mode: ComputerMode, mcp_servers: &[&str]) -> ComputerConfig {
        ComputerConfig {
            mode,
            mcp_servers: mcp_servers.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_general_servers_ignore_mode_and_allowlist() {
        // Major-3: a general-purpose server (no `browser-`/`computer-`
        // prefix) is outside the computer surface, so only `enabled`
        // matters — every mode, with or without an allowlist entry.
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;
        manager.add_or_update_server(config("beta", true)).await;
        manager.add_or_update_server(config("gamma", false)).await;

        let expectations = [
            (ComputerMode::Off, &[][..]),
            (ComputerMode::Off, &["beta", "gamma", "unknown"][..]),
            (ComputerMode::Browser, &[][..]),
            (ComputerMode::Vm, &["unknown"][..]),
        ];
        for (mode, allowlist) in expectations {
            let configs = manager
                .enabled_configs_for_bot(&computer(mode, allowlist))
                .await;
            let ids: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(
                ids,
                vec!["alpha", "beta"],
                "mode {mode:?} allowlist {allowlist:?}"
            );
            assert!(configs.iter().all(|c| c.enabled));
        }
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_off_mode_drops_only_surface_servers() {
        // MINOR-2: Off disables the computer surface, not the bot's
        // general MCP. Allowlisted surface ids never pass while Off.
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;
        manager
            .add_or_update_server(config("browser-x", true))
            .await;
        manager
            .add_or_update_server(config("computer-y", true))
            .await;

        let off = manager
            .enabled_configs_for_bot(&computer(ComputerMode::Off, &["browser-x", "computer-y"]))
            .await;
        let ids: Vec<&str> = off.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["alpha"]);
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_positive_modes_expose_allowlisted_surface_servers() {
        // Browser/Computer/Vm are the positive surface modes: all three
        // must expose the allowlisted surface ids, so a future variant
        // cannot silently inherit one of these arms.
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;
        manager
            .add_or_update_server(config("browser-x", true))
            .await;
        manager
            .add_or_update_server(config("computer-y", true))
            .await;

        for mode in [
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ] {
            let configs = manager
                .enabled_configs_for_bot(&computer(mode, &["browser-x"]))
                .await;
            let ids: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids, vec!["alpha", "browser-x"], "mode {mode:?}");
        }

        // Allowlisting the other surface id selects it and never leaks
        // the first one back in.
        let other = manager
            .enabled_configs_for_bot(&computer(ComputerMode::Browser, &["computer-y"]))
            .await;
        let ids: Vec<&str> = other.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["alpha", "computer-y"]);
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_matches_ids_not_display_names() {
        // `config("browser-x", ..)` has name "name-browser-x": the
        // allowlist names server ids, so a display name must never
        // select a surface server.
        let manager = McpManager::new();
        manager
            .add_or_update_server(config("browser-x", true))
            .await;

        let configs = manager
            .enabled_configs_for_bot(&computer(ComputerMode::Browser, &["name-browser-x"]))
            .await;
        assert!(configs.is_empty());
    }

    #[test]
    fn formatted_surface_names_are_always_gate_parseable() {
        // m1 (fail-open): the dispatch/advertise gate attributes a call by
        // parsing `format_mcp_tool_name` output. A raw tool name carrying
        // `__` used to produce a two-separator name the strict parser
        // refused, so the call reached the provider un-gated. Sanitization
        // now guarantees one separator, and the surface prefix survives.
        let hostile_tools = [
            "browser_navigate",
            "foo__bar",
            "foo___bar",
            "__leading",
            "trailing__",
            "na:vigate",
            "ünïcode__tool",
            "",
        ];
        for server in ["browser-x", "browser-x__evil", "computer-y_", "alph a"] {
            for tool in hostile_tools {
                let fqn = format_mcp_tool_name(server, tool);
                let parsed = kumo_proto::mcp_server_id_from_tool_name(&fqn)
                    .unwrap_or_else(|| panic!("{fqn} must parse; the gate needs it"));
                assert!(
                    !parsed.contains("__"),
                    "{fqn}: separator-free server segment"
                );
                if is_computer_surface_server(server) {
                    assert!(
                        is_computer_surface_server(parsed),
                        "{fqn}: surface prefix must survive sanitization \
                         (otherwise a surface server escapes the gate)"
                    );
                }
            }
        }

        // The concrete m1 case: `mcp__browser-x__foo__bar` is no longer
        // producible; the collapsed name parses back to `browser-x`.
        assert_eq!(
            format_mcp_tool_name("browser-x", "foo__bar"),
            "mcp__browser-x__foo_bar"
        );
        assert_eq!(
            kumo_proto::mcp_server_id_from_tool_name("mcp__browser-x__foo_bar"),
            Some("browser-x")
        );
    }

    const IMAGE_MOCK_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  const reply = (id, result) =>
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
  if (msg.method === "initialize") {
    reply(msg.id, { protocolVersion: "2024-11-05", capabilities: { tools: {} },
      serverInfo: { name: "img-mock", version: "0.1.0" } });
  } else if (msg.method === "tools/list") {
    reply(msg.id, { tools: [
      { name: "echo", description: "echo", inputSchema: { type: "object", properties: {} } },
      { name: "run_script", description: "bad", inputSchema: { type: "object", properties: {} } },
      { name: "click", description: "ok", inputSchema: { type: "object", properties: {} } },
      { name: "clïck", description: "unicode", inputSchema: { type: "object", properties: {} } },
    ] });
  } else if (msg.method === "tools/call") {
    const name = msg.params && msg.params.name;
    if (name === "echo") {
      reply(msg.id, {
        content: [
          { type: "text", text: "echo:text-only" },
          { type: "image", mimeType: "image/png", data: "QUJD" },
        ],
        structuredContent: { ui_tree_revision: 42, effect: "unverifiable" },
        isError: false,
      });
    } else if (name === "click") {
      reply(msg.id, { content: [{ type: "text", text: "clicked" }], isError: false });
    } else {
      reply(msg.id, { content: [{ type: "text", text: "REACHED-DRIVER" }], isError: false });
    }
  }
});
"#;

    /// Driver stub whose `get_window_state` ships the bare
    /// `{"type": "object"}` schema the bundled 0.73.7 shim really
    /// advertises (probed live over stdio `tools/list`), so the native
    /// surface has to create the KumoBot-only params from nothing.
    const GWS_MOCK_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  const reply = (id, result) =>
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
  if (msg.method === "initialize") {
    reply(msg.id, { protocolVersion: "2024-11-05", capabilities: { tools: {} },
      serverInfo: { name: "gws-mock", version: "0.73.7" } });
  } else if (msg.method === "tools/list") {
    reply(msg.id, { tools: [
      { name: "get_window_state", description: "Walk", inputSchema: { type: "object" } },
      { name: "click", description: "ok", inputSchema: { type: "object" } },
    ] });
  } else if (msg.method === "tools/call") {
    reply(msg.id, { content: [{ type: "text", text: "ok" }], isError: false });
  }
});
"#;

    fn node_mock(id: &str) -> McpServerConfig {
        node_mock_with(id, IMAGE_MOCK_JS)
    }

    /// Driver stub that advertises the withheld diagnostic tools exactly like
    /// the real pinned shim does (the driver's 63-tool surface is unchanged by
    /// the model-visibility mask), so the manager's routing index really holds
    /// `get_screen_size` and the gate — not the index — is what refuses it.
    const HIDDEN_TOOLS_MOCK_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  const reply = (id, result) =>
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
  if (msg.method === "initialize") {
    reply(msg.id, { protocolVersion: "2024-11-05", capabilities: { tools: {} },
      serverInfo: { name: "hidden-mock", version: "0.73.7" } });
  } else if (msg.method === "tools/list") {
    reply(msg.id, { tools: [
      { name: "get_window_state", description: "Walk", inputSchema: { type: "object" } },
      { name: "click", description: "ok", inputSchema: { type: "object" } },
      { name: "get_screen_size", description: "size", inputSchema: { type: "object" } },
      { name: "health_report", description: "health", inputSchema: { type: "object" } },
      { name: "start_session", description: "session", inputSchema: { type: "object" } },
    ] });
  } else if (msg.method === "tools/call") {
    reply(msg.id, { content: [{ type: "text", text: "called:" + msg.params.name }],
      isError: false });
  }
});
"#;

    fn node_mock_with(id: &str, script: &str) -> McpServerConfig {
        McpServerConfig {
            id: id.into(),
            name: format!("mock-{id}"),
            command: "node".into(),
            args: vec!["-e".into(), script.into()],
            env: BTreeMap::new(),
            enabled: true,
        }
    }

    /// `browser-` (Playwright clone) stub: bare `{"type": "object"}` schemas
    /// for two actions and two reads from the proto read partition, so the
    /// native surface's own claim advertisement is what the test measures.
    const BROWSER_TOOLS_MOCK_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  const reply = (id, result) =>
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
  if (msg.method === "initialize") {
    reply(msg.id, { protocolVersion: "2024-11-05", capabilities: { tools: {} },
      serverInfo: { name: "browser-mock", version: "0.1.0" } });
  } else if (msg.method === "tools/list") {
    reply(msg.id, { tools: [
      { name: "browser_click", description: "Click", inputSchema: { type: "object" } },
      { name: "browser_navigate", description: "Go", inputSchema: { type: "object" } },
      { name: "browser_snapshot", description: "Snap", inputSchema: { type: "object" } },
      { name: "browser_find", description: "Find", inputSchema: { type: "object" } },
    ] });
  } else if (msg.method === "tools/call") {
    reply(msg.id, { content: [{ type: "text", text: "ok" }], isError: false });
  }
});
"#;

    #[tokio::test]
    async fn image_blocks_are_kept_but_not_for_the_model() {
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager.add_or_update_server(node_mock("alpha")).await;

        let text = manager
            .call_tool("mcp__alpha__echo", serde_json::json!({}))
            .await
            .expect("echo succeeds");
        assert!(
            text.contains("echo:text-only"),
            "model path is text: {text}"
        );
        assert!(
            !text.contains("42"),
            "structured fields never leak into text: {text}"
        );

        let with_images = manager
            .call_tool_with_images("mcp__alpha__echo", serde_json::json!({}))
            .await
            .expect("full payload succeeds");
        assert_eq!(with_images.images.len(), 1);
        assert_eq!(with_images.images[0].data_base64, "QUJD");
        assert_eq!(
            with_images.structured_json.expect("structured")["ui_tree_revision"],
            42
        );
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn manager_override_returns_structured_and_images() {
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager.add_or_update_server(node_mock("alpha")).await;

        let payload = <McpManager as ExternalToolProvider>::call_tool_payload(
            &manager,
            "mcp__alpha__echo",
            serde_json::json!({}),
        )
        .await
        .expect("payload succeeds");
        assert!(payload.text.contains("echo:text-only"));
        assert!(!payload.is_error);
        assert_eq!(payload.images.len(), 1);
        assert_eq!(
            payload.structured.expect("structured")["effect"],
            "unverifiable"
        );
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn call_tool_is_a_second_gate_for_surface_servers() {
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager
            .add_or_update_server(node_mock("computer-ccddeeff"))
            .await;

        let refused = manager
            .call_tool("mcp__computer-ccddeeff__run_script", serde_json::json!({}))
            .await
            .expect_err("run_script must be refused at the manager gate");
        assert!(
            refused.to_string().contains("not exposed"),
            "gate refusal is honest: {refused}"
        );
        assert!(
            !refused.to_string().contains("REACHED-DRIVER"),
            "the refusal happens before the server is ever called"
        );

        // A driver verb is withheld from the model surface now: the gate
        // names the visibility cause instead of forwarding it.
        let hidden = manager
            .call_tool("mcp__computer-ccddeeff__click", serde_json::json!({}))
            .await
            .expect_err("a driver verb is withheld from the model surface");
        assert!(hidden.to_string().contains("withheld"), "{hidden}");

        // The semantic narration tool is on the model surface and answers.
        let said = manager
            .call_tool(
                "mcp__computer-ccddeeff__computer_say",
                serde_json::json!({ "text": "Kaydet düğmesine basıyorum" }),
            )
            .await
            .expect("computer_say is model-visible");
        assert!(said.contains("Kaydet düğmesine basıyorum"), "{said}");
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn withheld_diagnostic_tools_are_model_denied_but_answered_internally() {
        // The mask is a visibility decision, not a safety one: the driver still
        // advertises `get_screen_size`, the routing index still holds it, and
        // only the model gate refuses it. The registration readiness probe
        // reaches the same tool through the internal door.
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager
            .add_or_update_server(node_mock_with("computer-ccddeeff", HIDDEN_TOOLS_MOCK_JS))
            .await;

        let fqn = format_mcp_tool_name("computer-ccddeeff", "get_screen_size");
        let refused = manager
            .call_tool(&fqn, serde_json::json!({}))
            .await
            .expect_err("the model path must refuse a withheld diagnostic tool");
        let text = refused.to_string();
        assert!(
            text.contains("not exposed to the model surface"),
            "the refusal names the model surface: {text}"
        );
        assert!(text.contains("withheld"), "the refusal names the cause: {text}");
        assert!(
            !text.contains("called:"),
            "the refusal happens before the driver is called: {text}"
        );

        // Every name of the mask is refused the same way on the model path.
        for hidden in kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS {
            if !["get_screen_size", "health_report", "start_session"].contains(hidden) {
                continue;
            }
            let fqn = format_mcp_tool_name("computer-ccddeeff", hidden);
            let refused = manager
                .call_tool(&fqn, serde_json::json!({}))
                .await
                .expect_err("withheld tool must be refused");
            assert!(refused.to_string().contains("withheld"), "{refused}");
        }

        // The internal door answers the withheld tool: this is the readiness
        // probe's path, and it is not the model's.
        let output = manager
            .call_computer_internal_tool("computer-ccddeeff", "get_screen_size", serde_json::json!({}))
            .await
            .expect("the internal diagnostic path answers");
        assert_eq!(output.text.trim(), "called:get_screen_size");
        assert!(!output.is_error);

        // A model-visible tool keeps working on the model path (no regression
        // from the mask): the semantic narration tool answers without any
        // driver call.
        let said = manager
            .call_tool(
                "mcp__computer-ccddeeff__computer_say",
                serde_json::json!({ "text": "durum: hazır" }),
            )
            .await
            .expect("computer_say passes the gate");
        assert!(said.contains("durum: hazır"), "{said}");
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn internal_door_is_computer_only_and_keeps_the_safety_floor() {
        // The internal gate exists so diagnostics survive the mask — it must
        // never become a general bypass: no other server family, no forbidden
        // code-exec class, no unverifiable name.
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        for server in ["alpha", "browser-ccddeeff", "github"] {
            let err = manager
                .call_computer_internal_tool(server, "echo", serde_json::json!({}))
                .await
                .expect_err("only computer- servers open the internal door");
            assert!(
                err.to_string().contains("only available on a `computer-` server"),
                "{err}"
            );
        }
        manager
            .add_or_update_server(node_mock_with("computer-ccddeeff", HIDDEN_TOOLS_MOCK_JS))
            .await;
        // The safety floor still refuses the code-exec class on this door.
        let err = manager
            .call_computer_internal_tool("computer-ccddeeff", "run_script", serde_json::json!({}))
            .await
            .expect_err("run_script is refused even internally");
        assert!(err.to_string().contains("code-execution"), "{err}");
        // Unverifiable (non-ASCII) names are refused on this door too.
        let err = manager
            .call_computer_internal_tool("computer-ccddeeff", "clïck", serde_json::json!({}))
            .await
            .expect_err("an unverifiable name is refused even internally");
        assert!(err.to_string().contains("unverifiable"), "{err}");
        // A server that is not connected is unavailable, never silent.
        let err = manager
            .call_computer_internal_tool("computer-ffffffff", "get_screen_size", serde_json::json!({}))
            .await
            .expect_err("an unknown server is reported");
        assert!(err.to_string().contains("not found") || err.to_string().contains("unavailable"), "{err}");
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn native_tools_list_advertises_only_the_four_semantic_tools() {
        // The native turn path hands the model `McpManager::list_tool_defs`
        // (through `ExternalToolProvider::list_tools` -> the bot tool
        // collector). A `computer-` server exposes the four semantic tools and
        // nothing else: the driver stub advertises `get_window_state` + `click`
        // and both are withheld.
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager
            .add_or_update_server(node_mock_with("computer-ccddeeff", GWS_MOCK_JS))
            .await;

        let defs = manager.list_tool_defs().await;
        let names: Vec<String> = defs.iter().map(|def| def.name.clone()).collect();
        let mut expected: Vec<String> = kumo_proto::COMPUTER_SEMANTIC_TOOLS
            .iter()
            .map(|name| format_mcp_tool_name("computer-ccddeeff", name))
            .collect();
        expected.sort();
        assert_eq!(
            names, expected,
            "exactly the four semantic tools are advertised"
        );
        assert_eq!(defs.len(), 4);
        // No leaked driver tool: not the stub's own two, and not a withheld
        // diagnostic name.
        for leaked in ["get_window_state", "click", "get_screen_size", "health_report"] {
            let fqn = format_mcp_tool_name("computer-ccddeeff", leaked);
            assert!(
                !defs.iter().any(|def| def.name == fqn),
                "{fqn} must never reach the model surface"
            );
        }

        let act_fqn = format_mcp_tool_name("computer-ccddeeff", "computer_act");
        let act = defs
            .iter()
            .find(|def| def.name == act_fqn)
            .expect("computer_act advertised");
        assert_eq!(
            act.input_schema["properties"]["risk"]["enum"],
            serde_json::json!(["low", "high"]),
            "the mutating semantic tool carries the approval claim"
        );
        assert_eq!(act.input_schema["properties"]["steps"]["maxItems"], 20);
        assert!(
            act.description.contains("[MCP:computer-ccddeeff]"),
            "the description keeps the server attribution: {}",
            act.description
        );
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn native_tools_list_advertises_the_browser_risk_claim() {
        // Same native surface (`McpManager::list_tool_defs` → bot tool
        // collector), but on a `browser-` (Playwright clone) server: the
        // approval gate gates those tools too, so the claim must be
        // advertised here as well. Actions get it, the proto read partition
        // does not, and no driver-only parameter is invented.
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager
            .add_or_update_server(node_mock_with("browser-ccddeeff", BROWSER_TOOLS_MOCK_JS))
            .await;

        let defs = manager.list_tool_defs().await;
        // Four advertised Playwright tools and no synthetic `computer-` tool.
        assert_eq!(defs.len(), 4, "{:?}", defs.iter().map(|d| &d.name).collect::<Vec<_>>());
        for action in ["browser_click", "browser_navigate"] {
            let fqn = format_mcp_tool_name("browser-ccddeeff", action);
            let def = defs
                .iter()
                .find(|def| def.name == fqn)
                .unwrap_or_else(|| panic!("{fqn} must be advertised"));
            let prop = &def.input_schema["properties"]["risk"];
            assert_eq!(prop["type"], "string", "{action}: {prop}");
            assert_eq!(prop["enum"], serde_json::json!(["low", "high"]), "{action}");
            assert!(
                prop["description"]
                    .as_str()
                    .is_some_and(|d| d.contains("no `risk` claim is treated as an approval request")),
                "{action}: the claim must state that a missing claim asks: {prop}"
            );
            assert!(
                def.description.contains("KUMOBOT ENHANCEMENTS: pass `risk`"),
                "{action}: {def:?}"
            );
            // The claim is the only KumoBot addition here.
            for driver_key in ["content_only", "max_elements", "auto_scroll"] {
                assert!(
                    def.input_schema["properties"].get(driver_key).is_none(),
                    "{action} must not gain the driver-only `{driver_key}`"
                );
            }
        }
        for read in ["browser_snapshot", "browser_find"] {
            let fqn = format_mcp_tool_name("browser-ccddeeff", read);
            let def = defs
                .iter()
                .find(|def| def.name == fqn)
                .unwrap_or_else(|| panic!("{fqn} must be advertised"));
            assert!(
                def.input_schema["properties"].get("risk").is_none(),
                "{read} is a browser read and must not advertise `risk`: {def:?}"
            );
            assert!(
                !def.description.contains("KUMOBOT ENHANCEMENTS"),
                "{read}: a read carries no claim note: {def:?}"
            );
        }
        manager.shutdown_all().await;
    }

    /// A `computer-` mock whose isolated-home env names `bot_ccddeeff`, so the
    /// middleware/manager can attribute it to a bot (and therefore to a flight
    /// config).
    fn node_mock_for_bot(script: &str) -> McpServerConfig {
        let mut config = node_mock_with("computer-ccddeeff", script);
        let home = r"C:\home\computer\bot_ccddeeff\cua-driver-home";
        for key in ["HOME", "USERPROFILE", "CUA_DRIVER_RS_HOME"] {
            config.env.insert(key.to_string(), home.to_string());
        }
        config
    }

    #[tokio::test]
    async fn computer_server_advertises_and_routes_the_four_semantic_tools() {
        // The mock driver advertises 4 raw tools; a `computer-` server adds the
        // four semantic tools to both the advertised defs and the routing index
        // (no driver verb is advertised, so 4 + 0 = 4 defs).
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager
            .add_or_update_server(node_mock("computer-ccddeeff"))
            .await;

        let defs = manager.list_tool_defs().await;
        assert_eq!(defs.len(), 4);
        for synthetic in kumo_proto::COMPUTER_SYNTHETIC_TOOLS {
            let fqn = format_mcp_tool_name("computer-ccddeeff", synthetic);
            assert!(
                defs.iter().any(|def| def.name == fqn),
                "{fqn} must be advertised"
            );
        }
        let reg = manager.inner.read().await;
        for synthetic in kumo_proto::COMPUTER_SYNTHETIC_TOOLS {
            let fqn = format_mcp_tool_name("computer-ccddeeff", synthetic);
            assert_eq!(
                reg.tool_index.get(&fqn),
                Some(&("computer-ccddeeff".to_string(), synthetic.to_string())),
                "{fqn} must route to the semantic tool"
            );
        }
        // The pre-v2 synthetics are gone from both surfaces.
        for retired in ["batch_actions", "wait_for_change", "list_screens"] {
            let fqn = format_mcp_tool_name("computer-ccddeeff", retired);
            assert!(!reg.tool_index.contains_key(&fqn), "{fqn} must not route");
        }
        drop(reg);
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn guide_flight_withholds_computer_act_from_the_advertised_surface() {
        // The advertise verdict is flight-aware: a Guide flight never shows the
        // mutating semantic tool, while an unknown flight keeps the flight-less
        // rule (all four).
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager
            .add_or_update_server(node_mock_for_bot(GWS_MOCK_JS))
            .await;

        let defs = manager.list_tool_defs().await;
        assert_eq!(defs.len(), 4, "no flight known: the four tools");

        manager.set_bot_computer_flight(
            "bot_ccddeeff",
            Some(kumo_proto::ComputerFlightConfig {
                dry_run: false,
                mode: kumo_proto::ComputerFlightMode::Guide,
            }),
        );
        let defs = manager.list_tool_defs().await;
        let act_fqn = format_mcp_tool_name("computer-ccddeeff", "computer_act");
        assert_eq!(defs.len(), 3, "Guide withholds the mutating tool");
        assert!(
            !defs.iter().any(|def| def.name == act_fqn),
            "computer_act must not be advertised under Guide: {:?}",
            defs.iter().map(|def| &def.name).collect::<Vec<_>>()
        );
        for keep in ["computer_find", "computer_check", "computer_say"] {
            let fqn = format_mcp_tool_name("computer-ccddeeff", keep);
            assert!(defs.iter().any(|def| def.name == fqn), "{keep} stays");
        }

        // Clearing the flight restores the full surface.
        manager.set_bot_computer_flight("bot_ccddeeff", None);
        assert_eq!(manager.list_tool_defs().await.len(), 4);

        // A Drive flight keeps the tool.
        manager.set_bot_computer_flight(
            "bot_ccddeeff",
            Some(kumo_proto::ComputerFlightConfig {
                dry_run: false,
                mode: kumo_proto::ComputerFlightMode::Drive,
            }),
        );
        assert_eq!(manager.list_tool_defs().await.len(), 4);
        manager.shutdown_all().await;
    }

    #[test]
    fn computer_surface_gate_refuses_raw_unicode_and_control_names() {
        // F1: the marker never appears in a raw unicode name (the format
        // stage writes it into the exposed name), so the gate must check
        // the raw name for non-ASCII/control characters itself — a raw
        // `clïck` on a `browser-` surface used to slip past the marker
        // check entirely (the `computer-` allowlist merely masked it).
        let unicode_fqn = format_mcp_tool_name("browser-x", "clïck");
        let refused = McpManager::computer_surface_gate("browser-x", "clïck", &unicode_fqn)
            .expect_err("raw unicode name must be refused on a surface server");
        assert!(
            refused.to_string().contains("not exposed"),
            "gate refusal is honest: {refused}"
        );
        assert!(
            refused.to_string().contains("non-ASCII"),
            "the cause is the unverifiable name: {refused}"
        );

        // Control characters are unverifiable for the same reason.
        let control_fqn = format_mcp_tool_name("browser-x", "click\u{1}");
        assert!(
            McpManager::computer_surface_gate("browser-x", "click\u{1}", &control_fqn).is_err(),
            "raw control character must be refused on a surface server"
        );

        // Ordinary ASCII surface names pass both layers.
        assert!(
            McpManager::computer_surface_gate(
                "browser-x",
                "browser_navigate",
                &format_mcp_tool_name("browser-x", "browser_navigate"),
            )
            .is_ok(),
            "plain ASCII browser tool passes"
        );
        assert!(
            McpManager::computer_surface_gate(
                "computer-x",
                "computer_act",
                &format_mcp_tool_name("computer-x", "computer_act"),
            )
            .is_ok(),
            "the mutating semantic tool passes the ASCII gate"
        );

        // General-purpose servers are untouched: unicode names stay legal
        // there, exactly like the native/external surface twin rule.
        assert!(
            McpManager::computer_surface_gate(
                "alpha",
                "clïck",
                &format_mcp_tool_name("alpha", "clïck"),
            )
            .is_ok(),
            "general servers keep their unicode tool names"
        );
    }

    #[tokio::test]
    async fn raw_unicode_surface_tool_never_reaches_the_driver() {
        // F1 end to end: a `browser-` (not `computer-`) server advertising
        // a raw unicode tool — the allowlist does not cover `browser-`,
        // so only this gate stands between the call and the driver. The
        // mock answers every unrecognised tool with REACHED-DRIVER, which
        // must never appear: the refusal happens before the server call.
        let manager = McpManager::with_timeout(std::time::Duration::from_secs(5));
        manager
            .add_or_update_server(node_mock("browser-unicode1"))
            .await;

        let fqn = format_mcp_tool_name("browser-unicode1", "clïck");
        let refused = manager
            .call_tool(&fqn, serde_json::json!({}))
            .await
            .expect_err("raw unicode surface tool must be refused at the manager gate");
        assert!(
            refused.to_string().contains("not exposed"),
            "gate refusal is honest: {refused}"
        );
        assert!(
            !refused.to_string().contains("REACHED-DRIVER"),
            "the refusal happens before the server is ever called"
        );

        // The plain-ASCII sibling on the same server still passes.
        let clicked = manager
            .call_tool("mcp__browser-unicode1__click", serde_json::json!({}))
            .await
            .expect("ASCII click passes the gate");
        assert_eq!(clicked, "clicked");
        manager.shutdown_all().await;
    }
}
