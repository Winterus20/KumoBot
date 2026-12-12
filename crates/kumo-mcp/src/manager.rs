use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use kumo_proto::{
    ComputerConfig, ComputerMode, McpServerConfig, McpServerStatus, McpServerSummary, McpToolInfo,
};
use serde_json::Value;
use tokio::sync::RwLock;
use tracing::{info, warn};

use kumo_provider::{ChatToolDef, ExternalToolProvider};

use super::client::McpClient;
use super::{McpError, McpResult};

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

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
}

impl ManagedServer {
    fn summary(&self) -> McpServerSummary {
        McpServerSummary {
            id: self.config.id.clone(),
            name: self.config.name.clone(),
            status: self.status,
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
        }
    }
}

/// Manages external stdio MCP servers with OS process isolation, RAII cleanup, and crash isolation.
#[derive(Clone)]
pub struct McpManager {
    inner: Arc<RwLock<McpRegistry>>,
    request_timeout: Duration,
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
        }
    }

    /// Register or update an MCP server configuration and connect if `enabled == true`.
    ///
    /// Connection or handshake failures never crash the caller: the server is recorded with
    /// `McpServerStatus::Error` and its `error_message` populated.
    pub async fn add_or_update_server(&self, config: McpServerConfig) -> McpServerSummary {
        let server_id = config.id.clone();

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

        match McpClient::connect(&config, self.request_timeout).await {
            Ok(client) => match client.list_tools().await {
                Ok(tools) => {
                    info!(
                        server_id = %server_id,
                        tool_count = tools.len(),
                        "connected MCP stdio server"
                    );
                    let mut reg = self.inner.write().await;
                    if let Some(entry) = reg.servers.get_mut(&server_id) {
                        entry.status = McpServerStatus::Connected;
                        entry.scope = Some(McpServerScope::new(client));
                        entry.tools = tools;
                        entry.error_message = None;
                    }
                    reg.rebuild_tool_index();
                    reg.servers
                        .get(&server_id)
                        .map(ManagedServer::summary)
                        .expect("server exists")
                }
                Err(err) => {
                    client.kill_sync();
                    warn!(server_id = %server_id, error = %err, "MCP tools/list failed");
                    self.mark_server_error(&server_id, err.to_string()).await
                }
            },
            Err(err) => {
                warn!(server_id = %server_id, error = %err, "MCP server connect failed");
                self.mark_server_error(&server_id, err.to_string()).await
            }
        }
    }

    async fn mark_server_error(&self, server_id: &str, message: String) -> McpServerSummary {
        let mut reg = self.inner.write().await;
        if let Some(entry) = reg.servers.get_mut(server_id) {
            entry.status = McpServerStatus::Error;
            entry.scope = None;
            entry.tools.clear();
            entry.error_message = Some(message);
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
            if server.status == McpServerStatus::Connected {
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

    /// Return the enabled configurations a bot may receive under its
    /// computer config, sorted by id. This is the per-bot view of
    /// [`Self::enabled_configs`] and the single authority for the
    /// mode + allowlist decision: ACP passthrough goes through here so
    /// a bot only receives MCP servers while its computer surface is on
    /// (`Browser`, `Computer`, or `Vm`) and its server **id** (never its
    /// display name) appears in `computer.mcp_servers`. `Off` yields no
    /// servers regardless of the allowlist. The match on
    /// [`ComputerMode`] is exhaustive on purpose (no wildcard), so a
    /// future mode variant fails compilation here and forces an explicit
    /// decision instead of silently inheriting a surface. Unknown ids
    /// in the allowlist are ignored, and an empty allowlist yields no
    /// servers (opt-in per bot).
    pub async fn enabled_configs_for_bot(
        &self,
        computer: &ComputerConfig,
    ) -> Vec<McpServerConfig> {
        match computer.mode {
            ComputerMode::Browser | ComputerMode::Computer | ComputerMode::Vm => {}
            ComputerMode::Off => return Vec::new(),
        }
        if computer.mcp_servers.is_empty() {
            return Vec::new();
        }
        let allowed: HashSet<&str> =
            computer.mcp_servers.iter().map(String::as_str).collect();
        self.enabled_configs()
            .await
            .into_iter()
            .filter(|config| allowed.contains(config.id.as_str()))
            .collect()
    }

    /// Return all connected MCP tools formatted as provider `ChatToolDef` schemas.
    pub async fn list_tool_defs(&self) -> Vec<ChatToolDef> {
        let reg = self.inner.read().await;
        let mut defs = Vec::new();
        for (server_id, server) in &reg.servers {
            if server.status != McpServerStatus::Connected {
                continue;
            }
            for tool in &server.tools {
                let fqn = format_mcp_tool_name(server_id, &tool.name);
                let description = match &tool.description {
                    Some(desc) if !desc.trim().is_empty() => {
                        format!("[MCP:{server_id}] {desc}")
                    }
                    _ => format!("[MCP:{server_id}] {}", tool.name),
                };
                defs.push(ChatToolDef {
                    name: fqn,
                    description,
                    input_schema: tool.input_schema.clone(),
                });
            }
        }
        defs.sort_by(|a, b| a.name.cmp(&b.name));
        defs
    }

    /// Invoke an MCP tool by its exposed namespaced name (`mcp__<server_id>__<tool_name>`).
    ///
    /// If the target server crashes or exits during invocation, it is marked `Error` and its
    /// scope is dropped without disturbing `kumod`, other bots, or other MCP servers.
    pub async fn call_tool(&self, tool_fqn: &str, args: Value) -> McpResult<String> {
        let (server_id, raw_name, client) = {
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

            let client = server
                .scope
                .as_ref()
                .map(|s| s.client().clone())
                .ok_or_else(|| McpError::ServerUnavailable {
                    server_id: server_id.clone(),
                    status: server.status,
                })?;

            (server_id, raw_name, client)
        };

        match client.call_tool(&raw_name, args).await {
            Ok(output) => {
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

    /// Gracefully shut down all running MCP child processes.
    pub async fn shutdown_all(&self) {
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
            }
            reg.rebuild_tool_index();
            out
        };

        for scope in scopes {
            scope.client().shutdown().await;
        }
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
}

/// Format an OpenAI/Anthropic-compatible tool identifier (`^[a-zA-Z0-9_-]+$`).
pub fn format_mcp_tool_name(server_id: &str, tool_name: &str) -> String {
    let sanitize = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    format!("mcp__{}__{}", sanitize(server_id), sanitize(tool_name))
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

    fn computer(mode: ComputerMode, mcp_servers: &[&str]) -> ComputerConfig {
        ComputerConfig {
            mode,
            mcp_servers: mcp_servers.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_returns_only_allowed_enabled_servers() {
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;
        manager.add_or_update_server(config("beta", true)).await;
        manager.add_or_update_server(config("gamma", false)).await;

        let configs = manager
            .enabled_configs_for_bot(&computer(
                ComputerMode::Browser,
                &["beta", "gamma", "unknown"],
            ))
            .await;
        let ids: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["beta"]);
        assert!(configs.iter().all(|c| c.enabled));

        assert!(manager
            .enabled_configs_for_bot(&computer(ComputerMode::Browser, &[]))
            .await
            .is_empty());
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_off_mode_returns_empty_even_with_allowlist_match() {
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;

        let configs = manager
            .enabled_configs_for_bot(&computer(ComputerMode::Off, &["alpha"]))
            .await;
        assert!(configs.is_empty());
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_positive_modes_return_the_same_allowed_set() {
        // Browser/Computer/Vm are the positive surface modes: all three
        // must expose the allowlisted ids, so a future variant cannot
        // silently inherit one of these arms.
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;
        manager.add_or_update_server(config("beta", true)).await;

        for mode in [
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ] {
            let configs = manager
                .enabled_configs_for_bot(&computer(mode, &["beta"]))
                .await;
            let ids: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids, vec!["beta"], "mode {mode:?}");
        }
    }

    #[tokio::test]
    async fn enabled_configs_for_bot_matches_ids_not_display_names() {
        // `config("alpha", ..)` has name "name-alpha": the allowlist names
        // server ids, so a display name must never select a server.
        let manager = McpManager::new();
        manager.add_or_update_server(config("alpha", true)).await;

        let configs = manager
            .enabled_configs_for_bot(&computer(ComputerMode::Browser, &["name-alpha"]))
            .await;
        assert!(configs.is_empty());
    }
}

