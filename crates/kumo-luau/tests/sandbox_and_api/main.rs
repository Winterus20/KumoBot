use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use kumo_luau::{
    parse_manifest, LuauChannelMessage, LuauHostBridge, LuauHttpRequest, LuauHttpResponse,
    LuauMemoryInput,
};
use kumo_proto::api::MemoryItemDto;
use kumo_proto::approval::ApprovalDecision;
use kumo_proto::plugin::PluginManifest;
use kumo_proto::ui::UiPanel;

mod api;
mod manifest;
mod sandbox;


struct RecordedApproval {
    approval_id: String,
    decision: ApprovalDecision,
}

#[derive(Default)]
struct MockBridgeState {
    kv: HashMap<(String, String), serde_json::Value>,
    memories: Vec<MemoryItemDto>,
    http_calls: Vec<(String, LuauHttpRequest)>,
    http_delay: Option<Duration>,
    channel_messages: Vec<(String, LuauChannelMessage)>,
    approvals: Vec<RecordedApproval>,
    registered_panels: Vec<(String, UiPanel)>,
    logs: Vec<(String, String, String)>,
}

#[derive(Clone, Default)]
struct MockHostBridge {
    state: Arc<Mutex<MockBridgeState>>,
}

impl MockHostBridge {
    fn new() -> Self {
        Self::default()
    }

    fn with_http_delay(delay: Duration) -> Self {
        let bridge = Self::new();
        bridge.state.lock().unwrap().http_delay = Some(delay);
        bridge
    }
}

#[async_trait]
impl LuauHostBridge for MockHostBridge {
    async fn kv_get(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> kumo_luau::Result<Option<serde_json::Value>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .kv
            .get(&(plugin_id.to_string(), key.to_string()))
            .cloned())
    }

    async fn kv_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: serde_json::Value,
    ) -> kumo_luau::Result<()> {
        let mut state = self.state.lock().unwrap();
        state
            .kv
            .insert((plugin_id.to_string(), key.to_string()), value);
        Ok(())
    }

    async fn kv_delete(&self, plugin_id: &str, key: &str) -> kumo_luau::Result<bool> {
        let mut state = self.state.lock().unwrap();
        Ok(state
            .kv
            .remove(&(plugin_id.to_string(), key.to_string()))
            .is_some())
    }

    async fn memory_search(
        &self,
        _plugin_id: &str,
        query: &str,
        limit: usize,
    ) -> kumo_luau::Result<Vec<MemoryItemDto>> {
        let state = self.state.lock().unwrap();
        let q = query.to_ascii_lowercase();
        Ok(state
            .memories
            .iter()
            .filter(|m| m.content.to_ascii_lowercase().contains(&q))
            .take(limit)
            .cloned()
            .collect())
    }

    async fn memory_add(
        &self,
        plugin_id: &str,
        item: LuauMemoryInput,
    ) -> kumo_luau::Result<MemoryItemDto> {
        let mut state = self.state.lock().unwrap();
        let dto = MemoryItemDto {
            id: format!("mem_{}", state.memories.len() + 1),
            bot_id: item.bot_id.unwrap_or_else(|| "bot_primary".to_string()),
            scope: item.scope.unwrap_or_else(|| format!("plugin:{plugin_id}")),
            kind: item.kind,
            content: item.content,
            pinned: false,
            created_at: "2026-12-07T00:00:00Z".to_string(),
            updated_at: "2026-12-07T00:00:00Z".to_string(),
        };
        state.memories.push(dto.clone());
        Ok(dto)
    }

    async fn http_request(
        &self,
        plugin_id: &str,
        req: LuauHttpRequest,
    ) -> kumo_luau::Result<LuauHttpResponse> {
        let delay = {
            let mut state = self.state.lock().unwrap();
            state.http_calls.push((plugin_id.to_string(), req.clone()));
            state.http_delay
        };
        if let Some(d) = delay {
            tokio::time::sleep(d).await;
        }
        Ok(LuauHttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: serde_json::json!({ "ok": true, "url": req.url }).to_string(),
        })
    }

    async fn emit_channel_message(
        &self,
        plugin_id: &str,
        msg: LuauChannelMessage,
    ) -> kumo_luau::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.channel_messages.push((plugin_id.to_string(), msg));
        Ok(())
    }

    async fn submit_approval(
        &self,
        _plugin_id: &str,
        approval_id: &str,
        decision: ApprovalDecision,
        _decided_by: Option<String>,
        _reason: Option<String>,
    ) -> kumo_luau::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.approvals.push(RecordedApproval {
            approval_id: approval_id.to_string(),
            decision,
        });
        Ok(())
    }

    async fn register_ui_panel(&self, plugin_id: &str, panel: UiPanel) -> kumo_luau::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.registered_panels.push((plugin_id.to_string(), panel));
        Ok(())
    }

    async fn log(&self, plugin_id: &str, level: &str, message: &str) -> kumo_luau::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.logs.push((
            plugin_id.to_string(),
            level.to_string(),
            message.to_string(),
        ));
        Ok(())
    }
}

fn manifest_with_permissions(toml_body: &str) -> PluginManifest {
    parse_manifest(toml_body).expect("manifest should parse")
}
