// Idle lifecycle for per-bot MCP clones (`browser-*` / `computer-*`):
// evict the child process after an idle timeout, keep the registry record
// and tools, and wake the same server on the first real tool call.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use kumo_proto::{McpServerConfig, McpServerStatus};

use super::{is_computer_surface_server, McpManager, McpServerScope};
use crate::{McpError, McpResult};

/// Default idle timeout before a clone is evicted (15 minutes).
pub(super) const DEFAULT_CLONE_IDLE_TIMEOUT: Duration = Duration::from_secs(900);
const CLONE_IDLE_TIMEOUT_ENV: &str = "KUMO_MCP_CLONE_IDLE_SECS";

/// Resolve the idle timeout: explicit setter override, then the
/// `KUMO_MCP_CLONE_IDLE_SECS` env override, then the 900s default.
/// A resolved `0` disables eviction entirely.
fn resolve_clone_idle_timeout(override_timeout: Option<Duration>) -> Duration {
    if let Some(timeout) = override_timeout {
        return timeout;
    }
    std::env::var(CLONE_IDLE_TIMEOUT_ENV)
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_CLONE_IDLE_TIMEOUT)
}

/// Reaper period: a quarter of the timeout, clamped so short test timeouts
/// still sweep promptly and long ones do not wake constantly.
fn clone_idle_tick(timeout: Duration) -> Duration {
    (timeout / 4)
        .max(Duration::from_millis(50))
        .min(Duration::from_secs(30))
}

/// Only enabled per-bot clones are ever evicted or woken; general-purpose
/// user servers keep their process for the manager's whole lifetime.
pub(super) fn clone_is_evictable(server_id: &str, config: &McpServerConfig) -> bool {
    config.enabled && is_computer_surface_server(server_id)
}

/// RAII in-flight marker for one dispatched call on an evictable clone:
/// while any guard lives, eviction must leave that clone's process alone.
pub(super) struct CloneInFlightGuard {
    counters: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, usize>>>,
    server_id: String,
}

impl Drop for CloneInFlightGuard {
    fn drop(&mut self) {
        let mut counters = self
            .counters
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = counters.get_mut(&self.server_id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counters.remove(&self.server_id);
            }
        }
    }
}

impl McpManager {
    /// Override the clone idle timeout (0 disables eviction). Intended for
    /// bootstrap wiring and tests; otherwise the env var / default applies.
    pub fn set_clone_idle_timeout(&self, timeout: Duration) {
        if let Ok(mut slot) = self.clone_idle_timeout_override.write() {
            *slot = Some(timeout);
        }
        // Raising the timeout from disabled must not leave eviction
        // without its reaper until the next registration.
        if !timeout.is_zero() {
            self.ensure_clone_idle_reaper_started();
        }
    }

    fn clone_idle_timeout(&self) -> Duration {
        let override_timeout = match self.clone_idle_timeout_override.read() {
            Ok(slot) => *slot,
            Err(poisoned) => *poisoned.into_inner(),
        };
        resolve_clone_idle_timeout(override_timeout)
    }

    /// One spawn lock per server id, created lazily: wake, registration of
    /// an evictable clone, and eviction all serialize on it so a clone can
    /// never be spawned twice in parallel.
    pub(super) fn spawn_lock_for(
        &self,
        server_id: &str,
    ) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .clone_spawn_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::sync::Arc::clone(
            locks
                .entry(server_id.to_string())
                .or_insert_with(|| std::sync::Arc::new(tokio::sync::Mutex::new(()))),
        )
    }

    /// Drop the spawn-lock entry for a removed server so the map stays
    /// bounded; holders of the old lock arc keep working, and a later
    /// wake re-checks the (now missing) record under lock.
    pub(super) fn forget_clone_spawn_lock(&self, server_id: &str) {
        if let Ok(mut locks) = self.clone_spawn_locks.lock() {
            locks.remove(server_id);
        }
    }

    /// Mark one call to an evictable clone as in flight; the returned
    /// guard decrements the counter on every exit path.
    pub(super) fn begin_clone_call(&self, server_id: &str) -> CloneInFlightGuard {
        let mut counters = self
            .clone_in_flight_counters
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *counters.entry(server_id.to_string()).or_insert(0) += 1;
        CloneInFlightGuard {
            counters: std::sync::Arc::clone(&self.clone_in_flight_counters),
            server_id: server_id.to_string(),
        }
    }

    fn clone_in_flight_count(&self, server_id: &str) -> usize {
        self.clone_in_flight_counters
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(server_id)
            .copied()
            .unwrap_or(0)
    }

    /// Start the reaper once, on the first successful evictable
    /// registration, unless eviction is disabled or the manager was
    /// already shut down. The task holds only weak references, so a
    /// dropped manager lets it exit instead of leaking registry+tasks.
    pub(super) fn ensure_clone_idle_reaper_started(&self) {
        if self.clone_idle_closed.load(Ordering::SeqCst) {
            return;
        }
        if self.clone_idle_timeout().is_zero() {
            return;
        }
        let mut slot = self
            .clone_idle_reaper
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_some() || self.clone_idle_closed.load(Ordering::SeqCst) {
            return;
        }
        let request_timeout = self.request_timeout;
        let weak_inner = std::sync::Arc::downgrade(&self.inner);
        let weak_middleware = std::sync::Arc::downgrade(&self.computer_middleware);
        let weak_holder_guard = std::sync::Arc::downgrade(&self.computer_holder_guard);
        let weak_caption_sink = std::sync::Arc::downgrade(&self.computer_caption_sink);
        let weak_flight = std::sync::Arc::downgrade(&self.computer_flight);
        let weak_timeout_override = std::sync::Arc::downgrade(&self.clone_idle_timeout_override);
        let weak_spawn_locks = std::sync::Arc::downgrade(&self.clone_spawn_locks);
        let weak_reaper = std::sync::Arc::downgrade(&self.clone_idle_reaper);
        let weak_in_flight = std::sync::Arc::downgrade(&self.clone_in_flight_counters);
        let weak_closed = std::sync::Arc::downgrade(&self.clone_idle_closed);
        let upgrade_manager = move || -> Option<McpManager> {
            Some(McpManager {
                inner: weak_inner.upgrade()?,
                request_timeout,
                computer_middleware: weak_middleware.upgrade()?,
                computer_holder_guard: weak_holder_guard.upgrade()?,
                computer_caption_sink: weak_caption_sink.upgrade()?,
                computer_flight: weak_flight.upgrade()?,
                clone_idle_timeout_override: weak_timeout_override.upgrade()?,
                clone_spawn_locks: weak_spawn_locks.upgrade()?,
                clone_idle_reaper: weak_reaper.upgrade()?,
                clone_in_flight_counters: weak_in_flight.upgrade()?,
                clone_idle_closed: weak_closed.upgrade()?,
            })
        };
        let handle = tokio::spawn(async move {
            loop {
                let tick = {
                    let Some(manager) = upgrade_manager() else {
                        break;
                    };
                    if manager.clone_idle_closed.load(Ordering::SeqCst) {
                        break;
                    }
                    let timeout = manager.clone_idle_timeout();
                    if timeout.is_zero() {
                        Duration::from_secs(1)
                    } else {
                        clone_idle_tick(timeout)
                    }
                };
                tokio::time::sleep(tick).await;
                let Some(manager) = upgrade_manager() else {
                    break;
                };
                if manager.clone_idle_closed.load(Ordering::SeqCst) {
                    break;
                }
                manager.evict_idle_clones().await;
            }
        });
        *slot = Some(handle);
    }

    pub(super) fn stop_clone_idle_reaper(&self) {
        // Close the gate first so a racing ensure cannot revive the task.
        self.clone_idle_closed.store(true, Ordering::SeqCst);
        let handle = self
            .clone_idle_reaper
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(handle) = handle {
            handle.abort();
        }
    }

    /// Refresh the activity stamp after a successful real tool call.
    /// Callers invoke this only for evictable clones (in-flight tracked);
    /// the prefix check keeps general servers off the write lock anyway.
    pub(super) async fn stamp_server_used(&self, server_id: &str) {
        if !is_computer_surface_server(server_id) {
            return;
        }
        let mut reg = self.inner.write().await;
        if let Some(entry) = reg.servers.get_mut(server_id) {
            entry.last_used_at = Some(Instant::now());
        }
    }

    /// Wake entry point for the model call path: look the tool up first,
    /// run the surface gate before spending a spawn, then wake if dormant.
    pub(super) async fn wake_if_dormant_for_tool(&self, tool_fqn: &str) -> McpResult<()> {
        let (server_id, raw_name) = {
            let reg = self.inner.read().await;
            let Some((server_id, raw_name)) = reg.tool_index.get(tool_fqn).cloned() else {
                // Unknown tool: let the normal resolver produce the error.
                return Ok(());
            };
            let dormant = reg
                .servers
                .get(&server_id)
                .map(|server| server.dormant)
                .unwrap_or(false);
            if !dormant {
                return Ok(());
            }
            (server_id, raw_name)
        };
        Self::computer_surface_gate(&server_id, &raw_name, tool_fqn)?;
        self.wake_server(&server_id).await
    }

    /// Respawn a dormant clone from its stored config. Unlike
    /// `add_or_update_server` this preserves tools if respawn fails and
    /// never touches computer middleware state.
    async fn wake_server(&self, server_id: &str) -> McpResult<()> {
        let lock = self.spawn_lock_for(server_id);
        let _guard = lock.lock().await;

        // Re-check under the spawn lock: a concurrent wake or registration
        // may already have brought this server back.
        let config = {
            let reg = self.inner.read().await;
            let Some(server) = reg.servers.get(server_id) else {
                return Err(McpError::ServerNotFound(server_id.to_string()));
            };
            if !server.dormant {
                return Ok(());
            }
            if !clone_is_evictable(server_id, &server.config) {
                return Err(McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: McpServerStatus::Disconnected,
                });
            }
            server.config.clone()
        };

        // A failed wake leaves the record dormant (and unmarked) so the
        // next real call simply retries.
        let (client, tools) =
            self.connect_and_list(&config, self.connect_timeout_for(server_id))
                .await?;
        let tool_count = tools.len();
        let mut client = Some(client);

        // Generation guard: if the record was re-registered while the
        // connect ran, this client belongs to a stale config — drop it
        // instead of overwriting the newer registration.
        enum WakeInstall {
            Installed,
            Missing,
            Stale(McpServerStatus),
            Closed,
        }
        let install = {
            let mut reg = self.inner.write().await;
            let mut install = WakeInstall::Missing;
            if let Some(entry) = reg.servers.get_mut(server_id) {
                // A wake finishing after `shutdown_all` must not leave a
                // live scope on a closed manager (no reaper will run).
                if self.clone_idle_closed.load(Ordering::SeqCst) {
                    install = WakeInstall::Closed;
                } else if entry.config != config {
                    install = WakeInstall::Stale(entry.status);
                } else {
                    let fresh = client.take().expect("client not yet installed");
                    entry.status = McpServerStatus::Connected;
                    entry.scope = Some(McpServerScope::new(fresh));
                    entry.tools = tools;
                    entry.error_message = None;
                    entry.dormant = false;
                    entry.last_used_at = Some(Instant::now());
                    install = WakeInstall::Installed;
                }
            }
            if matches!(install, WakeInstall::Installed) {
                reg.rebuild_tool_index();
            }
            install
        };

        match install {
            WakeInstall::Installed => {
                tracing::info!(
                    server_id = %server_id,
                    tool_count = tool_count,
                    "woke dormant MCP clone"
                );
                self.ensure_clone_idle_reaper_started();
                Ok(())
            }
            WakeInstall::Missing => {
                if let Some(client) = client.take() {
                    client.kill_sync();
                }
                Err(McpError::ServerNotFound(server_id.to_string()))
            }
            WakeInstall::Stale(status) => {
                if let Some(client) = client.take() {
                    client.kill_sync();
                }
                Err(McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status,
                })
            }
            WakeInstall::Closed => {
                if let Some(client) = client.take() {
                    client.kill_sync();
                }
                Err(McpError::ServerUnavailable {
                    server_id: server_id.to_string(),
                    status: McpServerStatus::Disconnected,
                })
            }
        }
    }

    /// Evict every evictable clone whose idle timeout expired. The record,
    /// config, tools and middleware survive; only the process dies.
    /// Returns how many clones were evicted.
    pub(super) async fn evict_idle_clones(&self) -> usize {
        let timeout = self.clone_idle_timeout();
        if timeout.is_zero() {
            return 0;
        }
        let now = Instant::now();
        let candidates: Vec<String> = {
            let reg = self.inner.read().await;
            reg.servers
                .iter()
                .filter_map(|(server_id, server)| {
                    if server.dormant
                        || server.scope.is_none()
                        || server.status != McpServerStatus::Connected
                        || !clone_is_evictable(server_id, &server.config)
                        || self.clone_in_flight_count(server_id) > 0
                    {
                        return None;
                    }
                    let last_used_at = server.last_used_at?;
                    (now.duration_since(last_used_at) >= timeout).then(|| server_id.clone())
                })
                .collect()
        };

        let mut evicted = 0;
        for server_id in candidates {
            let lock = self.spawn_lock_for(&server_id);
            // Hold the spawn lock through the graceful shutdown so a wake
            // can only respawn once the old process is fully gone.
            let _guard = lock.lock().await;
            // Re-check under the spawn lock: activity may have landed, a
            // call may have gone in flight, or a wake/registration may
            // have replaced the scope since candidacy was collected.
            let scope = {
                let mut reg = self.inner.write().await;
                let mut taken = None;
                if let Some(server) = reg.servers.get_mut(&server_id) {
                    let expired = server
                        .last_used_at
                        .map(|last| Instant::now().duration_since(last) >= timeout)
                        .unwrap_or(false);
                    if !server.dormant
                        && server.scope.is_some()
                        && server.status == McpServerStatus::Connected
                        && clone_is_evictable(&server_id, &server.config)
                        && self.clone_in_flight_count(&server_id) == 0
                        && expired
                    {
                        server.dormant = true;
                        taken = server.scope.take();
                    }
                }
                taken
            };
            if let Some(scope) = scope {
                tracing::info!(
                    server_id = %server_id,
                    timeout_secs = timeout.as_secs(),
                    "evicted idle MCP clone"
                );
                scope.client().shutdown().await;
                evicted += 1;
            }
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use kumo_proto::{McpServerConfig, McpServerStatus};

    use crate::computer_registration::{capture_frame, FrameOutcome, FrameTarget};
    use crate::{McpClient, McpError, McpManager};

    // Local copy of the manager test mock pattern (deliberately not shared).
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
      { name: "click", description: "ok", inputSchema: { type: "object", properties: {} } },
    ] });
  } else if (msg.method === "tools/call") {
    const name = msg.params && msg.params.name;
    if (name === "echo") {
      reply(msg.id, {
        content: [
          { type: "text", text: "echo:text-only" },
          { type: "image", mimeType: "image/png", data: "QUJD" },
        ],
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

    fn node_mock(id: &str) -> McpServerConfig {
        node_mock_with(id, IMAGE_MOCK_JS)
    }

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

    async fn scope_client(manager: &McpManager, server_id: &str) -> Option<McpClient> {
        let reg = manager.inner.read().await;
        reg.servers
            .get(server_id)
            .and_then(|server| server.scope.as_ref().map(|scope| scope.client().clone()))
    }

    async fn wait_until_dormant(manager: &McpManager, server_id: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            manager.evict_idle_clones().await;
            let dormant = {
                let reg = manager.inner.read().await;
                reg.servers
                    .get(server_id)
                    .map(|server| server.dormant && server.scope.is_none())
                    .unwrap_or(false)
            };
            if dormant {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{server_id} must go dormant before the deadline"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    // The dormant flag is set before graceful shutdown completes, so
    // process death itself must be polled, never asserted in one step.
    async fn wait_until_dead(client: &McpClient) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while client.is_alive() {
            assert!(
                Instant::now() < deadline,
                "evicted client must die before the deadline"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn wait_until_in_flight(manager: &McpManager, server_id: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while manager.clone_in_flight_count(server_id) == 0 {
            assert!(
                Instant::now() < deadline,
                "{server_id} call must go in flight before the deadline"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn is_dormant(manager: &McpManager, server_id: &str) -> bool {
        let reg = manager.inner.read().await;
        reg.servers
            .get(server_id)
            .map(|server| server.dormant)
            .unwrap_or(false)
    }

    fn temp_spawn_log(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "kumo-mcp-idle-spawn-{tag}-{}-{nanos}.log",
            std::process::id()
        ))
    }

    #[tokio::test]
    async fn evict_then_wake_on_call() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock("browser-idle01"))
            .await;
        let old_client = scope_client(&manager, "browser-idle01")
            .await
            .expect("scope client after registration");
        assert!(old_client.is_alive());

        let first = manager
            .call_tool("mcp__browser-idle01__echo", serde_json::json!({}))
            .await
            .expect("echo before eviction succeeds");
        assert!(first.contains("echo:text-only"), "{first}");

        wait_until_dormant(&manager, "browser-idle01").await;
        wait_until_dead(&old_client).await;

        let summary = manager
            .get_server("browser-idle01")
            .await
            .expect("dormant record survives");
        assert_eq!(summary.status, McpServerStatus::Disconnected);
        assert!(!summary.tools.is_empty(), "tools survive eviction");
        assert_eq!(summary.error_message, None);
        let defs = manager.list_tool_defs().await;
        assert!(
            defs.iter().any(|def| def.name == "mcp__browser-idle01__echo"),
            "dormant tools stay advertised"
        );

        let second = manager
            .call_tool("mcp__browser-idle01__echo", serde_json::json!({}))
            .await
            .expect("first call after eviction wakes the clone");
        assert_eq!(second, first);
        wait_until_dead(&old_client).await;
        let new_client = scope_client(&manager, "browser-idle01")
            .await
            .expect("scope client after wake");
        assert!(new_client.is_alive());
        assert_eq!(
            manager
                .get_server("browser-idle01")
                .await
                .expect("record after wake")
                .status,
            McpServerStatus::Connected
        );
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn dormant_not_woken_by_frame() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock("computer-idle01"))
            .await;
        // A model-path call that needs no driver verb: `computer_say` is the
        // semantic narration tool, so this is still a real model call for the
        // idle lifecycle (a driver verb is withheld from the model surface).
        let said = manager
            .call_tool(
                "mcp__computer-idle01__computer_say",
                serde_json::json!({ "text": "ısınıyorum" }),
            )
            .await
            .expect("model call before eviction succeeds");
        assert!(said.contains("ısınıyorum"), "{said}");
        let old_client = scope_client(&manager, "computer-idle01")
            .await
            .expect("scope client before eviction");

        wait_until_dormant(&manager, "computer-idle01").await;
        wait_until_dead(&old_client).await;
        let last_used_before = {
            let reg = manager.inner.read().await;
            reg.servers
                .get("computer-idle01")
                .and_then(|server| server.last_used_at)
                .expect("dormant record keeps its activity stamp")
        };

        let err = manager
            .call_computer_frame_raw("computer-idle01", "click", serde_json::json!({}))
            .await
            .expect_err("dormant frame capture must not wake the clone");
        assert!(
            matches!(
                err,
                McpError::ServerUnavailable {
                    status: McpServerStatus::Disconnected,
                    ..
                }
            ),
            "frame path reports the dormant clone as disconnected: {err}"
        );

        let reg = manager.inner.read().await;
        let server = reg
            .servers
            .get("computer-idle01")
            .expect("dormant record survives the frame call");
        assert!(server.dormant, "frame call leaves the clone dormant");
        assert!(server.scope.is_none(), "frame call spawns nothing");
        assert_eq!(
            server.last_used_at,
            Some(last_used_before),
            "frame call must not stamp activity"
        );
        drop(reg);

        let summary = manager
            .get_server("computer-idle01")
            .await
            .expect("record after frame call");
        assert_eq!(summary.status, McpServerStatus::Disconnected);
        assert_eq!(summary.error_message, None, "frame call must not isolate");
        assert!(!summary.tools.is_empty());

        // A real call still wakes it: the frame refusal poisoned nothing.
        let said = manager
            .call_tool(
                "mcp__computer-idle01__computer_say",
                serde_json::json!({ "text": "yeniden ısındım" }),
            )
            .await
            .expect("real call wakes the clone after a frame refusal");
        assert!(said.contains("yeniden ısındım"), "{said}");
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn generic_server_never_evicted() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(150));
        manager.add_or_update_server(node_mock("alpha")).await;
        let text = manager
            .call_tool("mcp__alpha__echo", serde_json::json!({}))
            .await
            .expect("generic echo succeeds");
        assert!(text.contains("echo:text-only"), "{text}");

        // Well past the idle timeout, with repeated sweeps.
        for _ in 0..8 {
            assert_eq!(manager.evict_idle_clones().await, 0);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        assert_eq!(
            manager
                .get_server("alpha")
                .await
                .expect("generic record")
                .status,
            McpServerStatus::Connected
        );
        let client = scope_client(&manager, "alpha")
            .await
            .expect("generic scope survives");
        assert!(client.is_alive());
        let text = manager
            .call_tool("mcp__alpha__echo", serde_json::json!({}))
            .await
            .expect("generic server still answers");
        assert!(text.contains("echo:text-only"), "{text}");
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn zero_timeout_disables() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::ZERO);
        manager
            .add_or_update_server(node_mock("browser-zero01"))
            .await;
        let text = manager
            .call_tool("mcp__browser-zero01__echo", serde_json::json!({}))
            .await
            .expect("echo succeeds");
        assert!(text.contains("echo:text-only"), "{text}");

        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(manager.evict_idle_clones().await, 0);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(manager.evict_idle_clones().await, 0);

        assert_eq!(
            manager
                .get_server("browser-zero01")
                .await
                .expect("record with eviction disabled")
                .status,
            McpServerStatus::Connected
        );
        let client = scope_client(&manager, "browser-zero01")
            .await
            .expect("scope survives with eviction disabled");
        assert!(client.is_alive());
        manager.shutdown_all().await;
    }

    const SPAWN_COUNT_REST_JS: &str = r#"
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
      serverInfo: { name: "spawn-mock", version: "0.1.0" } });
  } else if (msg.method === "tools/list") {
    reply(msg.id, { tools: [
      { name: "echo", description: "echo", inputSchema: { type: "object", properties: {} } },
    ] });
  } else if (msg.method === "tools/call") {
    reply(msg.id, { content: [{ type: "text", text: "echo:ok" }], isError: false });
  }
});
"#;

    fn spawn_counting_mock_script(path: &std::path::Path) -> String {
        let path_js = format!("{:?}", path.to_string_lossy().replace('\\', "/"));
        let mut script = format!(
            "const fs = require(\"fs\");\nfs.appendFileSync({path_js}, \"spawn\\n\");\n"
        );
        script.push_str(SPAWN_COUNT_REST_JS);
        script
    }

    fn count_spawns(path: &std::path::Path) -> usize {
        std::fs::read_to_string(path)
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }

    #[tokio::test]
    async fn concurrent_wake_single_spawn() {
        let spawn_log = temp_spawn_log("conc");
        let _ = std::fs::remove_file(&spawn_log);

        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock_with(
                "browser-conc01",
                &spawn_counting_mock_script(&spawn_log),
            ))
            .await;
        let text = manager
            .call_tool("mcp__browser-conc01__echo", serde_json::json!({}))
            .await
            .expect("initial echo succeeds");
        assert_eq!(text, "echo:ok");
        assert_eq!(count_spawns(&spawn_log), 1, "registration spawns once");
        let old_client = scope_client(&manager, "browser-conc01")
            .await
            .expect("scope client before eviction");

        wait_until_dormant(&manager, "browser-conc01").await;
        wait_until_dead(&old_client).await;

        let peer = manager.clone();
        let (first, second) = tokio::join!(
            manager.call_tool("mcp__browser-conc01__echo", serde_json::json!({})),
            peer.call_tool("mcp__browser-conc01__echo", serde_json::json!({})),
        );
        let first = first.expect("first concurrent wake call succeeds");
        let second = second.expect("second concurrent wake call succeeds");
        assert_eq!(first, "echo:ok");
        assert_eq!(second, "echo:ok");
        assert_eq!(
            count_spawns(&spawn_log),
            2,
            "two concurrent wakes must spawn exactly one new process"
        );

        let client = scope_client(&manager, "browser-conc01")
            .await
            .expect("scope client after concurrent wake");
        assert!(client.is_alive());
        manager.shutdown_all().await;
        let _ = std::fs::remove_file(&spawn_log);
    }

    #[tokio::test]
    async fn activity_refresh_prevents_eviction() {
        let spawn_log = temp_spawn_log("act");
        let _ = std::fs::remove_file(&spawn_log);
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(500));
        manager
            .add_or_update_server(node_mock_with(
                "browser-act01",
                &spawn_counting_mock_script(&spawn_log),
            ))
            .await;
        let first_client = scope_client(&manager, "browser-act01")
            .await
            .expect("scope client after registration");
        assert!(first_client.is_alive());
        assert!(
            !is_dormant(&manager, "browser-act01").await,
            "test must start from the awake state"
        );
        assert_eq!(count_spawns(&spawn_log), 1);

        // Calls land well inside the 500ms window for ~800ms total, far
        // past one full timeout: each call must restart the idle clock.
        // Identity is pinned every round (same single process, never
        // dormant) so a background evict+transparent wake cannot pass.
        for _ in 0..8 {
            let text = manager
                .call_tool("mcp__browser-act01__echo", serde_json::json!({}))
                .await
                .expect("refreshing echo succeeds");
            assert_eq!(text, "echo:ok");
            assert_eq!(manager.evict_idle_clones().await, 0);
            assert!(
                !is_dormant(&manager, "browser-act01").await,
                "refreshing calls must keep the clone awake"
            );
            assert!(first_client.is_alive(), "the same process must survive");
            assert_eq!(
                count_spawns(&spawn_log),
                1,
                "no respawn may happen while calls keep refreshing"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        assert_eq!(
            manager
                .get_server("browser-act01")
                .await
                .expect("refreshed record")
                .status,
            McpServerStatus::Connected
        );
        let client = scope_client(&manager, "browser-act01")
            .await
            .expect("refreshed scope survives");
        assert!(client.is_alive());
        assert_eq!(count_spawns(&spawn_log), 1);
        manager.shutdown_all().await;
        let _ = std::fs::remove_file(&spawn_log);
    }

    const SLOW_MOCK_JS: &str = r#"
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
      serverInfo: { name: "slow-mock", version: "0.1.0" } });
  } else if (msg.method === "tools/list") {
    reply(msg.id, { tools: [
      { name: "slow_echo", description: "slow", inputSchema: { type: "object", properties: {} } },
    ] });
  } else if (msg.method === "tools/call") {
    setTimeout(() => {
      reply(msg.id, { content: [{ type: "text", text: "slow:ok" }], isError: false });
    }, 1500);
  }
});
"#;

    #[tokio::test]
    async fn slow_call_in_flight_blocks_eviction() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock_with("browser-slow01", SLOW_MOCK_JS))
            .await;
        let client = scope_client(&manager, "browser-slow01")
            .await
            .expect("scope client after registration");

        let peer = manager.clone();
        let handle = tokio::spawn(async move {
            peer.call_tool("mcp__browser-slow01__slow_echo", serde_json::json!({}))
                .await
        });
        wait_until_in_flight(&manager, "browser-slow01").await;

        // The idle timeout expires long before this call returns; every
        // sweep must leave the busy process untouched.
        for _ in 0..5 {
            assert_eq!(manager.clone_in_flight_count("browser-slow01"), 1);
            assert_eq!(manager.evict_idle_clones().await, 0);
            assert!(client.is_alive(), "in-flight process must survive sweeps");
            assert!(
                scope_client(&manager, "browser-slow01").await.is_some(),
                "scope must stay installed while a call is in flight"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let text = handle
            .await
            .expect("slow call task joins")
            .expect("slow call succeeds despite sweeps");
        assert_eq!(text, "slow:ok");
        assert_eq!(manager.clone_in_flight_count("browser-slow01"), 0);
        assert!(client.is_alive());
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn reaper_task_exits_after_manager_drop_without_shutdown() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock("browser-reaper01"))
            .await;
        let reaper_slot = Arc::clone(&manager.clone_idle_reaper);
        let weak_inner = std::sync::Arc::downgrade(&manager.inner);
        {
            let slot = reaper_slot.lock().expect("reaper slot lock");
            let handle = (*slot).as_ref().expect("reaper task started");
            assert!(!handle.is_finished(), "reaper runs while manager lives");
        }

        drop(manager);

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let finished = {
                let slot = reaper_slot.lock().expect("reaper slot lock");
                (*slot)
                    .as_ref()
                    .map(|handle| handle.is_finished())
                    .unwrap_or(false)
            };
            if finished && weak_inner.upgrade().is_none() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "reaper task must exit once the last manager clone drops"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // The closed gate: shutdown_all must stop later ensure attempts
        // from reviving the reaper on the same manager.
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock("browser-reaper02"))
            .await;
        manager.shutdown_all().await;
        manager.ensure_clone_idle_reaper_started();
        let slot = manager
            .clone_idle_reaper
            .lock()
            .expect("reaper slot lock");
        assert!(slot.is_none(), "closed manager must not restart the reaper");
    }

    #[tokio::test]
    async fn dormant_frame_capture_reports_failed_without_isolating() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock("computer-frame01"))
            .await;
        let said = manager
            .call_tool(
                "mcp__computer-frame01__computer_say",
                serde_json::json!({ "text": "frame testi" }),
            )
            .await
            .expect("model call before eviction succeeds");
        assert!(said.contains("frame testi"), "{said}");
        let old_client = scope_client(&manager, "computer-frame01")
            .await
            .expect("scope client before eviction");

        wait_until_dormant(&manager, "computer-frame01").await;
        wait_until_dead(&old_client).await;

        let outcome = capture_frame(
            &manager,
            "frame01",
            FrameTarget::Desktop { max_dim: 480 },
            1,
        )
        .await;
        match outcome {
            FrameOutcome::Failed { reason } => {
                assert!(
                    reason.contains("unavailable"),
                    "capture layer reports the dormant clone as failed: {reason}"
                );
            }
            other => panic!("dormant capture must fail honestly, got {other:?}"),
        }

        assert!(
            is_dormant(&manager, "computer-frame01").await,
            "capture must not wake or isolate the dormant record"
        );
        assert!(scope_client(&manager, "computer-frame01").await.is_none());
        let summary = manager
            .get_server("computer-frame01")
            .await
            .expect("record after capture");
        assert_eq!(summary.status, McpServerStatus::Disconnected);
        assert_eq!(summary.error_message, None, "capture must not isolate");
        assert!(!summary.tools.is_empty(), "tools survive the capture refusal");
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn wake_failure_keeps_dormant_and_retry_succeeds() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock("browser-wakefail"))
            .await;
        let old_client = scope_client(&manager, "browser-wakefail")
            .await
            .expect("scope client before eviction");
        wait_until_dormant(&manager, "browser-wakefail").await;
        wait_until_dead(&old_client).await;

        // Break the stored config in place: no public path stores a broken
        // config on a dormant record (registration would mark Error).
        {
            let mut reg = manager.inner.write().await;
            let entry = reg
                .servers
                .get_mut("browser-wakefail")
                .expect("dormant record");
            entry.config.command = "kumo-mcp-test-no-such-binary-xyz".into();
            entry.config.args.clear();
        }

        let err = manager
            .call_tool("mcp__browser-wakefail__echo", serde_json::json!({}))
            .await
            .expect_err("wake against a broken binary must fail");
        assert!(
            matches!(err, McpError::SpawnFailed { .. }),
            "broken binary fails at spawn: {err}"
        );
        assert!(
            is_dormant(&manager, "browser-wakefail").await,
            "failed wake leaves the record dormant for the next call"
        );
        assert!(scope_client(&manager, "browser-wakefail").await.is_none());
        let summary = manager
            .get_server("browser-wakefail")
            .await
            .expect("record after failed wake");
        assert_eq!(summary.status, McpServerStatus::Disconnected);
        assert_eq!(summary.error_message, None, "failed wake must not isolate");
        assert!(!summary.tools.is_empty());

        let fixed = manager
            .add_or_update_server(node_mock("browser-wakefail"))
            .await;
        assert_eq!(fixed.status, McpServerStatus::Connected);
        let text = manager
            .call_tool("mcp__browser-wakefail__echo", serde_json::json!({}))
            .await
            .expect("call succeeds after the config fix");
        assert!(text.contains("echo:text-only"), "{text}");
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn slow_frame_in_flight_blocks_eviction() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock_with("computer-slowframe", SLOW_MOCK_JS))
            .await;
        let client = scope_client(&manager, "computer-slowframe")
            .await
            .expect("scope client after registration");

        let peer = manager.clone();
        let handle = tokio::spawn(async move {
            peer.call_computer_frame_raw(
                "computer-slowframe",
                "click",
                serde_json::json!({}),
            )
            .await
        });
        wait_until_in_flight(&manager, "computer-slowframe").await;

        for _ in 0..5 {
            assert_eq!(manager.clone_in_flight_count("computer-slowframe"), 1);
            assert_eq!(manager.evict_idle_clones().await, 0);
            assert!(client.is_alive(), "in-flight frame process must survive");
            assert!(
                scope_client(&manager, "computer-slowframe").await.is_some(),
                "scope must stay installed while a frame is in flight"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let output = handle
            .await
            .expect("frame call task joins")
            .expect("frame call succeeds despite sweeps");
        assert!(output.text.contains("slow:ok"), "{}", output.text);
        assert_eq!(manager.clone_in_flight_count("computer-slowframe"), 0);
        assert!(client.is_alive());
        manager.shutdown_all().await;
    }

    #[tokio::test]
    async fn add_after_shutdown_leaves_no_live_scope() {
        let manager = McpManager::with_timeout(Duration::from_secs(5));
        manager.set_clone_idle_timeout(Duration::from_millis(200));
        manager
            .add_or_update_server(node_mock("browser-closed01"))
            .await;
        assert!(
            scope_client(&manager, "browser-closed01").await.is_some(),
            "registration installs a live scope before shutdown"
        );

        manager.shutdown_all().await;
        assert!(scope_client(&manager, "browser-closed01").await.is_none());

        let summary = manager
            .add_or_update_server(node_mock("browser-closed01"))
            .await;
        assert!(
            scope_client(&manager, "browser-closed01").await.is_none(),
            "a closed manager must not gain a live clone scope"
        );
        assert_eq!(
            summary.status,
            McpServerStatus::Starting,
            "late registration stays dry instead of installing"
        );
        assert!(summary.tools.is_empty());
        let reg = manager.inner.read().await;
        let entry = reg
            .servers
            .get("browser-closed01")
            .expect("record after late registration");
        assert!(entry.scope.is_none(), "no live scope may be left behind");
        assert!(!entry.dormant);
    }
}
