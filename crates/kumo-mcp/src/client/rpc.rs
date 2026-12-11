use std::sync::atomic::Ordering;

use kumo_proto::McpToolInfo;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tracing::warn;

use super::*;

impl McpClient {
    pub(super) async fn initialize(&self) -> McpResult<()> {
        let params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "kumobot",
                "version": env!("CARGO_PKG_VERSION"),
            }
        });
        let _init_resp = self.request("initialize", Some(params)).await?;
        self.notify("notifications/initialized", None).await?;
        Ok(())
    }

    /// List all tools exposed by this MCP server (`tools/list`, supporting `nextCursor` pagination).
    pub async fn list_tools(&self) -> McpResult<Vec<McpToolInfo>> {
        let mut all_tools = Vec::new();
        let mut cursor: Option<String> = None;

        for _ in 0..32 {
            let params = cursor.as_ref().map(|c| json!({ "cursor": c }));
            let result = self.request("tools/list", params).await?;
            let tools_arr = result
                .get("tools")
                .and_then(|t| t.as_array())
                .ok_or_else(|| {
                    McpError::Protocol(format!(
                        "server '{}' returned invalid tools/list payload",
                        self.inner.server_id
                    ))
                })?;

            for item in tools_arr {
                let name = item
                    .get("name")
                    .and_then(|n| n.as_str())
                    .ok_or_else(|| {
                        McpError::Protocol("tool entry missing string 'name'".to_string())
                    })?
                    .to_string();
                let description = item
                    .get("description")
                    .and_then(|d| d.as_str())
                    .map(str::to_string);
                let input_schema = item
                    .get("inputSchema")
                    .cloned()
                    .or_else(|| item.get("input_schema").cloned())
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));

                all_tools.push(McpToolInfo {
                    server_id: self.inner.server_id.clone(),
                    name,
                    description,
                    input_schema,
                });
            }

            cursor = result
                .get("nextCursor")
                .and_then(|c| c.as_str())
                .map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }

        Ok(all_tools)
    }

    /// Invoke a tool on this MCP server via standard JSON-RPC 2.0 `tools/call`.
    pub async fn call_tool(&self, name: &str, arguments: Value) -> McpResult<McpCallOutput> {
        let params = json!({
            "name": name,
            "arguments": arguments,
        });
        let result = self.request("tools/call", Some(params)).await?;
        let is_error = result
            .get("isError")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let text = extract_tool_content_text(&result);
        Ok(McpCallOutput { text, is_error })
    }

    async fn notify(&self, method: &str, params: Option<Value>) -> McpResult<()> {
        if !self.is_alive() {
            return Err(self.exit_error("process is no longer running"));
        }

        let payload = match params {
            Some(p) => json!({
                "jsonrpc": "2.0",
                "method": method,
                "params": p,
            }),
            None => json!({
                "jsonrpc": "2.0",
                "method": method,
            }),
        };
        self.write_json_line(&payload).await
    }

    async fn request(&self, method: &str, params: Option<Value>) -> McpResult<Value> {
        if !self.is_alive() {
            return Err(self.exit_error("process is no longer running"));
        }

        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        {
            let mut map = self
                .inner
                .pending
                .lock()
                .map_err(|_| McpError::Protocol("pending map lock poisoned".into()))?;
            map.insert(id, tx);
        }

        let payload = match params {
            Some(p) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": p,
            }),
            None => json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
            }),
        };

        if let Err(err) = self.write_json_line(&payload).await {
            if let Ok(mut map) = self.inner.pending.lock() {
                map.remove(&id);
            }
            self.inner.alive.store(false, Ordering::SeqCst);
            return Err(err);
        }

        match tokio::time::timeout(self.request_timeout, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_closed)) => {
                self.inner.alive.store(false, Ordering::SeqCst);
                Err(self.exit_error("response channel closed"))
            }
            Err(_elapsed) => {
                if let Ok(mut map) = self.inner.pending.lock() {
                    map.remove(&id);
                }
                warn!(
                    server_id = %self.inner.server_id,
                    method = %method,
                    "MCP JSON-RPC request timed out"
                );
                Err(McpError::Timeout {
                    server_id: self.inner.server_id.clone(),
                    method: method.to_string(),
                    timeout_ms: self.request_timeout.as_millis() as u64,
                })
            }
        }
    }

    async fn write_json_line(&self, value: &Value) -> McpResult<()> {
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');

        let mut stdin = self.inner.stdin.lock().await;
        if let Err(err) = stdin.write_all(&line).await {
            self.inner.alive.store(false, Ordering::SeqCst);
            return Err(self.exit_error(&format!("stdin write failed: {err}")));
        }
        if let Err(err) = stdin.flush().await {
            self.inner.alive.store(false, Ordering::SeqCst);
            return Err(self.exit_error(&format!("stdin flush failed: {err}")));
        }
        Ok(())
    }

    fn exit_error(&self, fallback_reason: &str) -> McpError {
        let mut reason = fallback_reason.to_string();
        if let Ok(mut guard) = self.inner.child.lock() {
            if let Some(child) = guard.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    reason = format!("child process exited with status {status}");
                }
            }
        }
        McpError::ProcessExited {
            server_id: self.inner.server_id.clone(),
            reason,
        }
    }
}

fn extract_tool_content_text(result: &Value) -> String {
    if let Some(content) = result.get("content").and_then(|c| c.as_array()) {
        let mut parts = Vec::new();
        for item in content {
            if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                parts.push(text.to_string());
            } else if let Some(data) = item.get("data").and_then(|d| d.as_str()) {
                let mime = item
                    .get("mimeType")
                    .and_then(|m| m.as_str())
                    .unwrap_or("application/octet-stream");
                parts.push(format!("[{mime}: {} bytes]", data.len()));
            } else {
                parts.push(item.to_string());
            }
        }
        if !parts.is_empty() {
            return parts.join("\n");
        }
    }

    if let Some(structured) = result.get("structuredContent") {
        return structured.to_string();
    }

    result.to_string()
}
