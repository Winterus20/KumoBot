use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use kumo_proto::{McpServerConfig, McpToolInfo};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use super::{McpError, McpResult};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

type PendingMap = Arc<StdMutex<HashMap<u64, oneshot::Sender<McpResult<Value>>>>>;

/// Output returned by an MCP `tools/call` invocation.
#[derive(Debug, Clone)]
pub struct McpCallOutput {
    pub text: String,
    pub is_error: bool,
}

struct McpClientInner {
    server_id: String,
    stdin: Mutex<ChildStdin>,
    child: StdMutex<Option<Child>>,
    pending: PendingMap,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    reader_task: StdMutex<Option<JoinHandle<()>>>,
    stderr_task: StdMutex<Option<JoinHandle<()>>>,
}

impl Drop for McpClientInner {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.reader_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.stderr_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.start_kill();
            }
        }
        fail_all_pending(
            &self.pending,
            &self.server_id,
            "MCP client dropped before response arrived",
        );
    }
}

/// Standard MCP stdio JSON-RPC 2.0 client managing a single isolated OS child process.
#[derive(Clone)]
pub struct McpClient {
    inner: Arc<McpClientInner>,
    request_timeout: Duration,
}

impl std::fmt::Debug for McpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpClient")
            .field("server_id", &self.inner.server_id)
            .field("alive", &self.is_alive())
            .finish()
    }
}

impl McpClient {
    /// Spawn the configured MCP server subprocess and complete the MCP handshake.
    pub async fn connect(config: &McpServerConfig, request_timeout: Duration) -> McpResult<Self> {
        if config.command.trim().is_empty() {
            return Err(McpError::InvalidConfig(format!(
                "MCP server '{}' has an empty command",
                config.id
            )));
        }

        let mut cmd = Command::new(&config.command);
        cmd.args(&config.args)
            .envs(&config.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|err| {
            McpError::SpawnFailed {
                server_id: config.id.clone(),
                reason: err.to_string(),
            }
        })?;

        let stdin = child.stdin.take().ok_or_else(|| McpError::SpawnFailed {
            server_id: config.id.clone(),
            reason: "failed to capture child stdin".into(),
        })?;
        let stdout = child.stdout.take().ok_or_else(|| McpError::SpawnFailed {
            server_id: config.id.clone(),
            reason: "failed to capture child stdout".into(),
        })?;
        let stderr = child.stderr.take();

        let pending: PendingMap = Arc::new(StdMutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));

        let reader_pending = Arc::clone(&pending);
        let reader_alive = Arc::clone(&alive);
        let reader_server_id = config.id.clone();
        let reader_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let msg: Value = match serde_json::from_str(trimmed) {
                            Ok(v) => v,
                            Err(err) => {
                                debug!(
                                    server_id = %reader_server_id,
                                    error = %err,
                                    "ignoring non-JSON stdout line from MCP server"
                                );
                                continue;
                            }
                        };

                        // Only match JSON-RPC 2.0 responses (with numeric id and without method).
                        if let Some(id) = msg.get("id").and_then(|v| v.as_u64()) {
                            if msg.get("method").is_some() {
                                // Server-initiated request; ignore cleanly.
                                continue;
                            }
                            let tx = reader_pending
                                .lock()
                                .ok()
                                .and_then(|mut map| map.remove(&id));
                            if let Some(tx) = tx {
                                if let Some(err_obj) = msg.get("error") {
                                    let code = err_obj
                                        .get("code")
                                        .and_then(|c| c.as_i64())
                                        .unwrap_or(-32603);
                                    let message = err_obj
                                        .get("message")
                                        .and_then(|m| m.as_str())
                                        .unwrap_or("unknown JSON-RPC error")
                                        .to_string();
                                    let _ = tx.send(Err(McpError::JsonRpc { code, message }));
                                } else {
                                    let result = msg.get("result").cloned().unwrap_or(Value::Null);
                                    let _ = tx.send(Ok(result));
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        reader_alive.store(false, Ordering::SeqCst);
                        fail_all_pending(
                            &reader_pending,
                            &reader_server_id,
                            "MCP server closed stdout unexpectedly",
                        );
                        break;
                    }
                    Err(err) => {
                        reader_alive.store(false, Ordering::SeqCst);
                        fail_all_pending(
                            &reader_pending,
                            &reader_server_id,
                            &format!("stdout read failure: {err}"),
                        );
                        break;
                    }
                }
            }
        });

        let stderr_server_id = config.id.clone();
        let stderr_task = stderr.map(|err_stream| {
            tokio::spawn(async move {
                let mut lines = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        debug!(server_id = %stderr_server_id, stderr = %trimmed, "MCP server stderr");
                    }
                }
            })
        });

        let client = Self {
            inner: Arc::new(McpClientInner {
                server_id: config.id.clone(),
                stdin: Mutex::new(stdin),
                child: StdMutex::new(Some(child)),
                pending,
                next_id: AtomicU64::new(1),
                alive,
                reader_task: StdMutex::new(Some(reader_task)),
                stderr_task: StdMutex::new(stderr_task),
            }),
            request_timeout,
        };

        // Perform mandatory MCP initialize -> notifications/initialized handshake.
        if let Err(err) = client.initialize().await {
            client.kill_sync();
            return Err(err);
        }

        Ok(client)
    }

    pub fn server_id(&self) -> &str {
        &self.inner.server_id
    }

    pub fn is_alive(&self) -> bool {
        if !self.inner.alive.load(Ordering::SeqCst) {
            return false;
        }
        if let Ok(mut guard) = self.inner.child.lock() {
            if let Some(child) = guard.as_mut() {
                if let Ok(Some(_)) = child.try_wait() {
                    self.inner.alive.store(false, Ordering::SeqCst);
                    return false;
                }
            } else {
                return false;
            }
        }
        true
    }

    /// Synchronously initiate child termination (safe to call from `Drop`).
    pub fn kill_sync(&self) {
        self.inner.alive.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.inner.reader_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.inner.stderr_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.inner.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.start_kill();
            }
        }
        fail_all_pending(
            &self.inner.pending,
            &self.inner.server_id,
            "MCP server terminated",
        );
    }

    /// Gracefully shutdown and reap the child process.
    pub async fn shutdown(&self) {
        self.inner.alive.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.inner.reader_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.inner.stderr_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        let child_opt = self
            .inner
            .child
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(mut child) = child_opt {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        fail_all_pending(
            &self.inner.pending,
            &self.inner.server_id,
            "MCP server shutdown",
        );
    }

    async fn initialize(&self) -> McpResult<()> {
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

fn fail_all_pending(
    pending: &PendingMap,
    server_id: &str,
    reason: &str,
) {
    if let Ok(mut map) = pending.lock() {
        for (_id, tx) in map.drain() {
            let _ = tx.send(Err(McpError::ProcessExited {
                server_id: server_id.to_string(),
                reason: reason.to_string(),
            }));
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
