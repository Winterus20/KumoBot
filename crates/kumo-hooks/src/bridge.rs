use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use kumo_luau::{
    validate_http_url, LuauChannelMessage, LuauError, LuauHostBridge, LuauHttpRequest,
    LuauHttpResponse, LuauMemoryInput, Result as LuauResult,
};
use kumo_proto::{
    ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind, KvPermission, MemoryItemDto,
    MemoryPermission, PluginLogEntry, PluginManifest, UiPanel,
};
use tokio::sync::{broadcast, mpsc};

use kumo_security::{ApprovalGate, Vault};
use kumo_store::{Db, NewMemory};

const MAX_PLUGIN_LOG_ENTRIES: usize = 500;
const DEFAULT_HTTP_TIMEOUT_MS: u64 = 15_000;
const MAX_HTTP_TIMEOUT_MS: u64 = 60_000;

/// Shared runtime state accessed by [`CoreLuauHostBridge`] and [`super::PluginManager`].
pub(crate) struct HostSharedState {
    pub(crate) db: Db,
    pub(crate) vault: Vault,
    pub(crate) approval_gate: ApprovalGate,
    pub(crate) event_tx: broadcast::Sender<EventEnvelope>,
    pub(crate) http_client: reqwest::Client,
    pub(crate) manifests: RwLock<HashMap<String, PluginManifest>>,
    pub(crate) panels: RwLock<HashMap<String, UiPanel>>,
    pub(crate) logs: Mutex<VecDeque<PluginLogEntry>>,
    pub(crate) channel_tx: RwLock<Option<mpsc::Sender<LuauChannelMessage>>>,
}

impl HostSharedState {
    pub(crate) fn new(
        db: Db,
        vault: Vault,
        approval_gate: ApprovalGate,
        event_tx: broadcast::Sender<EventEnvelope>,
    ) -> Self {
        Self {
            db,
            vault,
            approval_gate,
            event_tx,
            http_client: reqwest::Client::new(),
            manifests: RwLock::new(HashMap::new()),
            panels: RwLock::new(HashMap::new()),
            logs: Mutex::new(VecDeque::with_capacity(MAX_PLUGIN_LOG_ENTRIES)),
            channel_tx: RwLock::new(None),
        }
    }

    pub(crate) fn push_log(&self, entry: PluginLogEntry) {
        if let Ok(mut guard) = self.logs.lock() {
            if guard.len() >= MAX_PLUGIN_LOG_ENTRIES {
                guard.pop_front();
            }
            guard.push_back(entry.clone());
        }
        let _ = self.event_tx.send(EventEnvelope {
            event_id: 0,
            bot_id: None,
            kind: EventKind::PluginLog { entry },
            created_at: Utc::now().to_rfc3339(),
        });
    }

    pub(crate) async fn emit_persisted_event(&self, bot_id: Option<&str>, kind: &EventKind) {
        if let Ok(env) = self.db.append_event(bot_id, kind).await {
            let _ = self.event_tx.send(env);
        }
    }
}

/// Host bridge implementation wiring sandboxed `kumo-luau` plugins to `Db`, `Vault`,
/// `reqwest`, `ApprovalGate`, SDUI panel registry, and plugin log ring buffer.
pub struct CoreLuauHostBridge {
    manifest: PluginManifest,
    shared: Weak<HostSharedState>,
}

impl CoreLuauHostBridge {
    pub(crate) fn new(manifest: PluginManifest, shared: Weak<HostSharedState>) -> Self {
        Self { manifest, shared }
    }

    fn upgrade_shared(&self) -> LuauResult<Arc<HostSharedState>> {
        self.shared.upgrade().ok_or(LuauError::ActorClosed)
    }

    async fn resolve_default_bot_id(&self, db: &Db) -> LuauResult<String> {
        if let Some(primary) = db
            .get_primary_bot()
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))?
        {
            return Ok(primary.id);
        }
        let bots = db
            .list_bots()
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))?;
        bots.into_iter()
            .next()
            .map(|b| b.id)
            .ok_or_else(|| LuauError::Bridge("no bot profile exists for memory operation".into()))
    }
}

#[async_trait]
impl LuauHostBridge for CoreLuauHostBridge {
    async fn kv_get(&self, plugin_id: &str, key: &str) -> LuauResult<Option<serde_json::Value>> {
        if self.manifest.permissions.kv == KvPermission::None {
            return Err(LuauError::PermissionDenied(format!(
                "kv read is not permitted for plugin '{plugin_id}'"
            )));
        }
        let shared = self.upgrade_shared()?;
        shared
            .db
            .kv_get(plugin_id, key)
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))
    }

    async fn kv_set(&self, plugin_id: &str, key: &str, value: serde_json::Value) -> LuauResult<()> {
        if self.manifest.permissions.kv != KvPermission::ReadWrite {
            return Err(LuauError::PermissionDenied(format!(
                "kv write is not permitted for plugin '{plugin_id}'"
            )));
        }
        let shared = self.upgrade_shared()?;
        shared
            .db
            .kv_set(plugin_id, key, &value)
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))
    }

    async fn kv_delete(&self, plugin_id: &str, key: &str) -> LuauResult<bool> {
        if self.manifest.permissions.kv != KvPermission::ReadWrite {
            return Err(LuauError::PermissionDenied(format!(
                "kv delete is not permitted for plugin '{plugin_id}'"
            )));
        }
        let shared = self.upgrade_shared()?;
        shared
            .db
            .kv_delete(plugin_id, key)
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))
    }

    async fn memory_search(
        &self,
        plugin_id: &str,
        query: &str,
        limit: usize,
    ) -> LuauResult<Vec<MemoryItemDto>> {
        if self.manifest.permissions.memory == MemoryPermission::None {
            return Err(LuauError::PermissionDenied(format!(
                "memory read is not permitted for plugin '{plugin_id}'"
            )));
        }
        let shared = self.upgrade_shared()?;
        // A missing default bot is an error, not an empty memory: returning
        // silently would let plugins run on a fabricated "no memories".
        let bot_id = self.resolve_default_bot_id(&shared.db).await?;
        shared
            .db
            .search_memories(&bot_id, query, limit)
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))
    }

    async fn memory_add(
        &self,
        plugin_id: &str,
        item: LuauMemoryInput,
    ) -> LuauResult<MemoryItemDto> {
        if self.manifest.permissions.memory != MemoryPermission::ReadWrite {
            return Err(LuauError::PermissionDenied(format!(
                "memory write is not permitted for plugin '{plugin_id}'"
            )));
        }
        let shared = self.upgrade_shared()?;
        let bot_id = match item.bot_id {
            Some(id) if !id.trim().is_empty() => id,
            _ => self.resolve_default_bot_id(&shared.db).await?,
        };
        shared
            .db
            .add_memory(NewMemory {
                id: None,
                bot_id,
                scope: item.scope.unwrap_or_else(|| format!("plugin:{plugin_id}")),
                kind: item.kind,
                content: item.content,
            })
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))
    }

    async fn http_request(
        &self,
        plugin_id: &str,
        req: LuauHttpRequest,
    ) -> LuauResult<LuauHttpResponse> {
        // Defense-in-depth domain allowlist verification before resolving any secrets.
        validate_http_url(&req.url, plugin_id, &self.manifest.permissions.http_domains)?;

        let shared = self.upgrade_shared()?;
        let allowed_secrets = &self.manifest.permissions.secrets;

        let resolved_url = shared
            .vault
            .resolve_template(&req.url, allowed_secrets)
            .map_err(|e| LuauError::PermissionDenied(e.to_string()))?;

        // Re-validate resolved URL in case a secret tried to mutate authority/host.
        validate_http_url(
            &resolved_url,
            plugin_id,
            &self.manifest.permissions.http_domains,
        )?;

        let mut resolved_headers = Vec::with_capacity(req.headers.len());
        for (k, v) in &req.headers {
            let rv = shared
                .vault
                .resolve_template(v, allowed_secrets)
                .map_err(|e| LuauError::PermissionDenied(e.to_string()))?;
            resolved_headers.push((k.clone(), rv));
        }

        let resolved_body = match &req.body {
            Some(body) => Some(
                shared
                    .vault
                    .resolve_template(body, allowed_secrets)
                    .map_err(|e| LuauError::PermissionDenied(e.to_string()))?,
            ),
            None => None,
        };

        let method = reqwest::Method::from_bytes(req.method.as_bytes())
            .map_err(|e| LuauError::InvalidUrl(format!("invalid HTTP method: {e}")))?;

        let timeout_ms = req
            .timeout_ms
            .unwrap_or(DEFAULT_HTTP_TIMEOUT_MS)
            .clamp(100, MAX_HTTP_TIMEOUT_MS);

        let mut builder = shared
            .http_client
            .request(method, &resolved_url)
            .timeout(Duration::from_millis(timeout_ms));

        for (k, v) in resolved_headers {
            builder = builder.header(&k, &v);
        }
        if let Some(body) = resolved_body {
            builder = builder.body(body);
        }

        let resp = builder
            .send()
            .await
            .map_err(|e| LuauError::Bridge(format!("http request failed: {e}")))?;

        let status = resp.status().as_u16();
        let mut headers = HashMap::new();
        for (k, v) in resp.headers() {
            if let Ok(val) = v.to_str() {
                headers.insert(k.as_str().to_string(), val.to_string());
            }
        }
        let body = resp
            .text()
            .await
            .map_err(|e| LuauError::Bridge(format!("http body read failed: {e}")))?;

        Ok(LuauHttpResponse {
            status,
            headers,
            body,
        })
    }

    async fn emit_channel_message(
        &self,
        plugin_id: &str,
        msg: LuauChannelMessage,
    ) -> LuauResult<()> {
        let shared = self.upgrade_shared()?;
        let sender = shared
            .channel_tx
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().cloned());
        if let Some(tx) = sender {
            tx.send(msg)
                .await
                .map_err(|e| LuauError::Bridge(format!("channel receiver closed: {e}")))?;
        } else {
            shared.push_log(PluginLogEntry {
                plugin_id: plugin_id.to_string(),
                level: "info".to_string(),
                message: format!(
                    "channel message received from '{}' (no active channel consumer)",
                    msg.external_user_id
                ),
                created_at: Utc::now().to_rfc3339(),
            });
        }
        Ok(())
    }

    async fn submit_approval(
        &self,
        plugin_id: &str,
        approval_id: &str,
        decision: ApprovalDecision,
        decided_by: Option<String>,
        reason: Option<String>,
    ) -> LuauResult<()> {
        let shared = self.upgrade_shared()?;
        let decided_by = decided_by.unwrap_or_else(|| format!("plugin:{plugin_id}"));
        shared
            .approval_gate
            .decide(
                approval_id,
                DecideApprovalRequest {
                    decision,
                    decided_by,
                    reason,
                    always: false,
                },
            )
            .await
            .map_err(|e| LuauError::Bridge(e.to_string()))?;
        Ok(())
    }

    async fn register_ui_panel(&self, plugin_id: &str, mut panel: UiPanel) -> LuauResult<()> {
        if !self.manifest.permissions.ui {
            return Err(LuauError::PermissionDenied(format!(
                "ui is not permitted for plugin '{plugin_id}'"
            )));
        }
        let shared = self.upgrade_shared()?;
        panel.plugin_id = plugin_id.to_string();
        if let Ok(mut guard) = shared.panels.write() {
            guard.insert(panel.id.clone(), panel);
        }
        Ok(())
    }

    async fn log(&self, plugin_id: &str, level: &str, message: &str) -> LuauResult<()> {
        let shared = self.upgrade_shared()?;
        shared.push_log(PluginLogEntry {
            plugin_id: plugin_id.to_string(),
            level: level.to_string(),
            message: message.to_string(),
            created_at: Utc::now().to_rfc3339(),
        });
        Ok(())
    }
}
