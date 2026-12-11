use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use kumo_proto::McpServerConfig;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;
use tracing::debug;

use super::*;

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

        let mut child = cmd.spawn().map_err(|err| McpError::SpawnFailed {
            server_id: config.id.clone(),
            reason: err.to_string(),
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
}
