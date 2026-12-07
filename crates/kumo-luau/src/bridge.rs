//! Async host bridge trait connecting sandboxed Luau plugins to `kumo-core`.

use std::collections::HashMap;

use async_trait::async_trait;
use kumo_proto::api::MemoryItemDto;
use kumo_proto::approval::ApprovalDecision;
use kumo_proto::ui::UiPanel;
use serde::{Deserialize, Serialize};

use crate::Result;

/// Outbound HTTP request constructed by a Luau plugin via `kumo.http.request`.
///
/// May contain `{{secret:name}}` placeholders in `url`, `headers`, or `body`;
/// the host bridge resolves permitted templates at the network boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LuauHttpRequest {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    pub body: Option<String>,
    pub timeout_ms: Option<u64>,
}

/// HTTP response returned to a Luau plugin from `LuauHostBridge::http_request`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LuauHttpResponse {
    pub status: u16,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    pub body: String,
}

/// Long-term memory creation payload emitted by `kumo.memory.add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LuauMemoryInput {
    pub bot_id: Option<String>,
    pub scope: Option<String>,
    pub kind: String,
    pub content: String,
    pub source_session_id: Option<String>,
}

/// Inbound channel message emitted by a channel plugin via `kumo.channel.emit_message`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LuauChannelMessage {
    pub channel: String,
    pub external_user_id: String,
    pub external_chat_id: Option<String>,
    pub session_id: Option<String>,
    pub bot_id: Option<String>,
    pub content: String,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

/// Host capability bridge implemented by `kumo-core` (`PluginManager`) and mock test harnesses.
///
/// Every method is scoped by `plugin_id`; manifest permission checks are enforced
/// in `kumo-luau` prior to calling the bridge and should be defense-in-depth verified by the host.
#[async_trait]
pub trait LuauHostBridge: Send + Sync {
    async fn kv_get(&self, plugin_id: &str, key: &str) -> Result<Option<serde_json::Value>>;

    async fn kv_set(&self, plugin_id: &str, key: &str, value: serde_json::Value) -> Result<()>;

    async fn kv_delete(&self, plugin_id: &str, key: &str) -> Result<bool>;

    async fn memory_search(
        &self,
        plugin_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemoryItemDto>>;

    async fn memory_add(&self, plugin_id: &str, item: LuauMemoryInput) -> Result<MemoryItemDto>;

    async fn http_request(
        &self,
        plugin_id: &str,
        req: LuauHttpRequest,
    ) -> Result<LuauHttpResponse>;

    async fn emit_channel_message(
        &self,
        plugin_id: &str,
        msg: LuauChannelMessage,
    ) -> Result<()>;

    async fn submit_approval(
        &self,
        plugin_id: &str,
        approval_id: &str,
        decision: ApprovalDecision,
        decided_by: Option<String>,
        reason: Option<String>,
    ) -> Result<()>;

    async fn register_ui_panel(&self, plugin_id: &str, panel: UiPanel) -> Result<()>;

    async fn log(&self, plugin_id: &str, level: &str, message: &str) -> Result<()>;
}

/// Minimal no-op [`LuauHostBridge`] useful for dry-run validation and isolated tests.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopHostBridge;

#[async_trait]
impl LuauHostBridge for NoopHostBridge {
    async fn kv_get(&self, _plugin_id: &str, _key: &str) -> Result<Option<serde_json::Value>> {
        Ok(None)
    }

    async fn kv_set(&self, _plugin_id: &str, _key: &str, _value: serde_json::Value) -> Result<()> {
        Ok(())
    }

    async fn kv_delete(&self, _plugin_id: &str, _key: &str) -> Result<bool> {
        Ok(false)
    }

    async fn memory_search(
        &self,
        _plugin_id: &str,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<MemoryItemDto>> {
        Ok(Vec::new())
    }

    async fn memory_add(&self, _plugin_id: &str, item: LuauMemoryInput) -> Result<MemoryItemDto> {
        Ok(MemoryItemDto {
            id: "noop".to_string(),
            bot_id: item.bot_id.unwrap_or_else(|| "default".to_string()),
            scope: item.scope.unwrap_or_else(|| "plugin".to_string()),
            kind: item.kind,
            content: item.content,
            source_session_id: item.source_session_id,
            created_at: "1970-01-01T00:00:00Z".to_string(),
            updated_at: "1970-01-01T00:00:00Z".to_string(),
        })
    }

    async fn http_request(
        &self,
        _plugin_id: &str,
        _req: LuauHttpRequest,
    ) -> Result<LuauHttpResponse> {
        Ok(LuauHttpResponse {
            status: 200,
            headers: HashMap::new(),
            body: String::new(),
        })
    }

    async fn emit_channel_message(
        &self,
        _plugin_id: &str,
        _msg: LuauChannelMessage,
    ) -> Result<()> {
        Ok(())
    }

    async fn submit_approval(
        &self,
        _plugin_id: &str,
        _approval_id: &str,
        _decision: ApprovalDecision,
        _decided_by: Option<String>,
        _reason: Option<String>,
    ) -> Result<()> {
        Ok(())
    }

    async fn register_ui_panel(&self, _plugin_id: &str, _panel: UiPanel) -> Result<()> {
        Ok(())
    }

    async fn log(&self, _plugin_id: &str, _level: &str, _message: &str) -> Result<()> {
        Ok(())
    }
}
