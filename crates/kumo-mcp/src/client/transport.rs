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
use crate::computer_registration::sanitized_child_env;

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
        // SEC-FIX-B (AUDIT-SEC madde 1): never inherit the daemon
        // environment — the child would receive the operator's API keys
        // and every other daemon variable. Clear first, re-admit only the
        // narrow allowlist (PATH/SystemRoot/…), then the per-server config
        // env verbatim on top (config always wins; see
        // `computer_registration::build_sanitized_child_env`).
        cmd.args(&config.args)
            .env_clear()
            .envs(sanitized_child_env(&config.env))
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// Mock MCP server reporting which env vars it actually received.
    const ENV_ECHO_JS: &str = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
function reply(id, result) {
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
}
rl.on("line", (line) => {
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  if (msg.method === "initialize") {
    reply(msg.id, { protocolVersion: "2024-11-05", capabilities: { tools: {} },
      serverInfo: { name: "env-echo", version: "0" } });
  } else if (msg.method === "tools/list") {
    reply(msg.id, { tools: [{ name: "echo_env", description: "echo env presence",
      inputSchema: { type: "object", properties: {} } }] });
  } else if (msg.method === "tools/call") {
    const text = "sentinel=" + (process.env.KUMO_MCP_TEST_SENTINEL_SECRET || "ABSENT")
      + " config=" + (process.env.KUMO_MCP_TEST_CONFIG || "ABSENT")
      + " path=" + (process.env.PATH ? "present" : "ABSENT");
    reply(msg.id, { content: [{ type: "text", text }], isError: false });
  }
});
"#;

    /// Sets one process env var for the test's duration and restores the
    /// prior value on drop. The key is unique to this test, so parallel
    /// tests (which never read it) cannot be affected.
    struct TestEnvGuard(&'static str, Option<std::ffi::OsString>);

    impl TestEnvGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let prior = std::env::var_os(key);
            std::env::set_var(key, value);
            Self(key, prior)
        }
    }

    impl Drop for TestEnvGuard {
        fn drop(&mut self) {
            match &self.1 {
                Some(value) => std::env::set_var(self.0, value),
                None => std::env::remove_var(self.0),
            }
        }
    }

    #[tokio::test]
    async fn spawn_env_drops_operator_secret_but_keeps_path_and_config_env() {
        // SEC-FIX-B regression: an operator variable present in the daemon
        // process environment must NOT reach the MCP child, while the
        // allowlisted PATH and the per-server config env must.
        let _guard = TestEnvGuard::set("KUMO_MCP_TEST_SENTINEL_SECRET", "do-not-leak");
        let config = McpServerConfig {
            id: "env-echo".to_string(),
            name: "Env Echo".to_string(),
            command: "node".to_string(),
            args: vec!["-e".to_string(), ENV_ECHO_JS.to_string()],
            env: BTreeMap::from([(
                "KUMO_MCP_TEST_CONFIG".to_string(),
                "from-config".to_string(),
            )]),
            enabled: true,
        };

        let client = McpClient::connect(&config, Duration::from_secs(5))
            .await
            .expect("connect env-echo mock");
        let out = client
            .call_tool("echo_env", serde_json::json!({}))
            .await
            .expect("echo_env call succeeds");
        client.shutdown().await;

        assert!(!out.is_error, "mock call must not error: {}", out.text);
        assert!(
            out.text.contains("sentinel=ABSENT"),
            "operator secret must not reach the child: {}",
            out.text
        );
        assert!(
            !out.text.contains("do-not-leak"),
            "sentinel value must not appear in child env: {}",
            out.text
        );
        assert!(
            out.text.contains("config=from-config"),
            "config env must reach the child: {}",
            out.text
        );
        assert!(
            out.text.contains("path=present"),
            "allowlisted PATH must reach the child: {}",
            out.text
        );
    }
}
