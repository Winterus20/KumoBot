use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Daemon health check response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub uptime_secs: u64,
    pub active_sessions: u32,
    pub active_plugins: u32,
}

/// Summary metadata for a conversation session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionSummary {
    pub id: String,
    pub bot_id: String,
    pub title: String,
    pub summary_markdown: Option<String>,
    pub compacted_up_to_msg_id: Option<String>,
    pub message_count: u64,
    pub created_at: String,
    pub updated_at: String,
}

/// Request payload to create a new conversation session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CreateSessionRequest {
    pub bot_id: String,
    pub title: Option<String>,
}

/// Role of a persisted chat message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

/// Structured tool invocation attached to an assistant message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolCallDto {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

/// Persisted message record exposed over HTTP/WS APIs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MessageDto {
    pub id: String,
    pub session_id: String,
    pub role: MessageRole,
    pub content_text: String,
    pub tool_calls: Vec<ToolCallDto>,
    pub tool_call_id: Option<String>,
    pub token_count: u32,
    pub is_pruned: bool,
    pub raw_artifact_path: Option<String>,
    pub created_at: String,
}

/// Request payload to post a user message to a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendMessageRequest {
    pub content: String,
    pub bot_id: Option<String>,
}

/// Acknowledgement returned when a turn is accepted by the agent loop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendMessageResponse {
    pub session_id: String,
    pub user_message_id: String,
    pub turn_id: String,
    pub accepted: bool,
}

/// Masked view of a secret stored in the encrypted vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VaultKeyEntry {
    pub key_name: String,
    pub provider_hint: Option<String>,
    pub masked_preview: String,
    pub updated_at: String,
}

/// Request payload to create or update a secret in the vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetVaultKeyRequest {
    pub key_name: String,
    pub secret_value: String,
    pub provider_hint: Option<String>,
}

/// Long-term memory entry surfaced to bots and UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryItemDto {
    pub id: String,
    pub bot_id: String,
    pub scope: String,
    pub kind: String,
    pub content: String,
    pub source_session_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
