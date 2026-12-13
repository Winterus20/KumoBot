//! Standard MCP stdio JSON-RPC 2.0 client and isolated process manager.

pub mod browser_registration;
mod client;
pub mod computer_middleware;
pub mod computer_registration;
mod manager;
pub mod proxy;

pub use client::{McpCallOutput, McpClient};
pub use manager::{format_mcp_tool_name, is_computer_surface_server, McpManager, McpServerScope};

use kumo_proto::McpServerStatus;
use thiserror::Error;

/// Errors returned by the MCP stdio JSON-RPC 2.0 client and manager.
#[derive(Debug, Error)]
pub enum McpError {
    #[error("invalid MCP server configuration: {0}")]
    InvalidConfig(String),
    #[error("failed to spawn MCP server '{server_id}': {reason}")]
    SpawnFailed { server_id: String, reason: String },
    #[error("MCP server '{server_id}' exited or disconnected: {reason}")]
    ProcessExited { server_id: String, reason: String },
    #[error("MCP request '{method}' to server '{server_id}' timed out after {timeout_ms}ms")]
    Timeout {
        server_id: String,
        method: String,
        timeout_ms: u64,
    },
    #[error("MCP JSON-RPC error ({code}): {message}")]
    JsonRpc { code: i64, message: String },
    #[error("MCP protocol error: {0}")]
    Protocol(String),
    #[error("MCP server '{0}' not found")]
    ServerNotFound(String),
    #[error("MCP server '{server_id}' is unavailable (status: {status:?})")]
    ServerUnavailable {
        server_id: String,
        status: McpServerStatus,
    },
    #[error("MCP tool '{0}' not found")]
    ToolNotFound(String),
    #[error("MCP tool '{tool_name}' on server '{server_id}' failed: {message}")]
    ToolExecution {
        server_id: String,
        tool_name: String,
        message: String,
    },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type McpResult<T> = Result<T, McpError>;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use kumo_proto::{McpServerConfig, McpServerStatus};
    use serde_json::json;

    use super::*;

    const MOCK_MCP_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  if (msg.method === "initialize") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        protocolVersion: "2024-11-05",
        capabilities: { tools: {} },
        serverInfo: { name: "mock-mcp", version: "0.1.0" }
      }
    }) + "\n");
  } else if (msg.method === "notifications/initialized") {
    // Notification: no response
  } else if (msg.method === "tools/list") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        tools: [
          {
            name: "echo",
            description: "Echo input text",
            inputSchema: {
              type: "object",
              properties: { text: { type: "string" } },
              required: ["text"]
            }
          },
          {
            name: "crash_now",
            description: "Intentionally crash the MCP child process",
            inputSchema: { type: "object", properties: {} }
          }
        ]
      }
    }) + "\n");
  } else if (msg.method === "tools/call") {
    const name = msg.params && msg.params.name;
    const args = (msg.params && msg.params.arguments) || {};
    if (name === "crash_now") {
      process.exit(1);
    }
    if (name === "echo") {
      process.stdout.write(JSON.stringify({
        jsonrpc: "2.0",
        id: msg.id,
        result: {
          content: [{ type: "text", text: "echo:" + String(args.text || "") }],
          isError: false
        }
      }) + "\n");
    } else {
      process.stdout.write(JSON.stringify({
        jsonrpc: "2.0",
        id: msg.id,
        result: {
          content: [{ type: "text", text: "unknown tool" }],
          isError: true
        }
      }) + "\n");
    }
  }
});
"#;

    fn node_mock_config(id: &str) -> McpServerConfig {
        McpServerConfig {
            id: id.to_string(),
            name: format!("Mock {id}"),
            command: "node".to_string(),
            args: vec!["-e".to_string(), MOCK_MCP_JS.to_string()],
            env: BTreeMap::new(),
            enabled: true,
        }
    }

    #[tokio::test]
    async fn mcp_handshake_tools_list_call_and_crash_isolation() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));

        let srv_a = manager
            .add_or_update_server(node_mock_config("alpha"))
            .await;
        assert_eq!(srv_a.status, McpServerStatus::Connected);
        assert_eq!(srv_a.tools.len(), 2);

        let srv_b = manager.add_or_update_server(node_mock_config("beta")).await;
        assert_eq!(srv_b.status, McpServerStatus::Connected);

        let defs = manager.list_tool_defs().await;
        assert_eq!(defs.len(), 4);

        let echo_out = manager
            .call_tool("mcp__alpha__echo", json!({ "text": "hello-mcp" }))
            .await
            .expect("echo tool succeeds");
        assert_eq!(echo_out, "echo:hello-mcp");

        // Intentionally crash server `alpha` via its `crash_now` tool.
        let crash_err = manager
            .call_tool("mcp__alpha__crash_now", json!({}))
            .await
            .expect_err("crashing server must return structured error");
        assert!(matches!(crash_err, McpError::ProcessExited { .. }));

        // Server `alpha` must be isolated as Error, while `beta` keeps working cleanly.
        let alpha_summary = manager
            .get_server("alpha")
            .await
            .expect("alpha summary still tracked");
        assert_eq!(alpha_summary.status, McpServerStatus::Error);
        assert!(alpha_summary.error_message.is_some());

        let beta_out = manager
            .call_tool("mcp__beta__echo", json!({ "text": "still-alive" }))
            .await
            .expect("healthy sibling server unaffected by alpha crash");
        assert_eq!(beta_out, "echo:still-alive");

        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn mcp_bad_binary_is_isolated_without_crashing_manager() {
        let manager = McpManager::with_timeout(Duration::from_secs(2));
        let bad = McpServerConfig {
            id: "missing".into(),
            name: "Missing Binary".into(),
            command: "nonexistent_kumo_mcp_binary_12345".into(),
            args: vec![],
            env: BTreeMap::new(),
            enabled: true,
        };
        let summary = manager.add_or_update_server(bad).await;
        assert_eq!(summary.status, McpServerStatus::Error);
        assert!(summary.error_message.is_some());
        assert!(manager.list_tool_defs().await.is_empty());
    }

    #[tokio::test]
    async fn mcp_scope_drop_kills_child_process() {
        let client = McpClient::connect(&node_mock_config("scoped"), Duration::from_secs(5))
            .await
            .expect("connect mock server");
        assert!(client.is_alive());
        let scope = McpServerScope::new(client.clone());
        drop(scope);
        // After scope drop, process is killed and marked dead.
        assert!(!client.is_alive());
        let err = client
            .call_tool("echo", json!({ "text": "after-drop" }))
            .await
            .expect_err("calling after scope drop must fail");
        assert!(matches!(err, McpError::ProcessExited { .. }));
    }
}
