use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Daemon health check response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub uptime_secs: u64,
    pub active_bots: u32,
    pub active_plugins: u32,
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

/// A file uploaded through the composer and bound to a user message.
///
/// The file itself lives on disk under the workspace
/// (`artifacts/uploads/<id>/<filename>`); `rel_path` is that workspace-
/// relative location, which is also what the agent is told to read with
/// `fs_read` or shell tools. An attachment stays unbound (`bot_id` and
/// `message_id` are `None`) between upload and the send that references it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AttachmentDto {
    pub id: String,
    pub bot_id: Option<String>,
    pub message_id: Option<String>,
    pub filename: String,
    pub rel_path: String,
    pub content_type: Option<String>,
    pub size_bytes: u64,
    pub created_at: String,
}

/// Persisted message record exposed over HTTP/WS APIs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MessageDto {
    pub id: String,
    pub bot_id: String,
    pub role: MessageRole,
    pub content_text: String,
    pub tool_calls: Vec<ToolCallDto>,
    pub tool_call_id: Option<String>,
    pub token_count: u32,
    pub is_pruned: bool,
    pub raw_artifact_path: Option<String>,
    #[serde(default)]
    pub attachments: Vec<AttachmentDto>,
    pub created_at: String,
}

/// Request payload to post a user message to a bot's chat (the bot id rides in the path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendMessageRequest {
    pub content: String,
    /// Upload ids returned by `POST /api/uploads`, bound to the persisted
    /// user message when the turn starts. Empty for text-only sends.
    #[serde(default)]
    pub attachment_ids: Vec<String>,
}

/// Acknowledgement returned when a turn is accepted by the agent loop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendMessageResponse {
    pub bot_id: String,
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
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub pinned: bool,
}

/// Request payload to pin or unpin a long-term memory entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UpdateMemoryPinRequest {
    pub pinned: bool,
}

/// Outcome of clearing a bot's chat: its active messages were archived,
/// durable facts were flushed to long-term memory first, and the bot's
/// compaction state was reset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClearChatResponse {
    pub bot_id: String,
    pub archived_messages: u32,
    pub flushed_memories: u32,
}

/// A persisted model reference: catalog entry id plus model id within it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelRef {
    pub entry_id: String,
    pub model_id: String,
}

/// UI-only model picker preferences persisted by the daemon
/// (`GET|PUT /api/ui/model-prefs`), shared across UI surfaces instead of
/// living in one client's local storage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UiModelPrefs {
    /// Visible model ids per catalog entry id.
    #[serde(default)]
    pub visible: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub pinned: Vec<ModelRef>,
    #[serde(default)]
    pub recents: Vec<ModelRef>,
    /// Chosen reasoning effort per model id.
    #[serde(default)]
    pub efforts: BTreeMap<String, String>,
    /// User-added model ids per catalog entry id.
    #[serde(default)]
    pub custom: BTreeMap<String, Vec<String>>,
}

/// Outcome of permanently deleting a bot's archived messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeleteArchivedResponse {
    pub deleted: u32,
}

/// Scope of a rewind to a user message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum RewindMode {
    /// Truncate the conversation only; workspace files stay untouched.
    Conversation,
    /// Truncate the conversation and restore workspace files and long-term memories.
    Everything,
}

/// Request payload to rewind a bot's chat to a user message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RewindRequest {
    pub mode: RewindMode,
}

/// Outcome of rewinding a bot's chat to a user message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RewindResponse {
    pub bot_id: String,
    pub message_id: String,
    pub mode: RewindMode,
    pub prompt: String,
    pub removed_messages: u32,
    pub restored_files: u32,
    pub deleted_files: u32,
    pub workspace_restored: bool,
    #[serde(default)]
    pub warning: Option<String>,
}

/// Dry-run summary of what a rewind to a user message would remove or restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RewindPreviewResponse {
    pub removed_messages: u32,
    /// Workspace files that would be written back from the snapshot (modified or created since).
    pub restored_files: Vec<String>,
    /// Workspace files that would be deleted (created after the snapshot).
    pub deleted_files: Vec<String>,
    pub workspace_restored: bool,
    #[serde(default)]
    pub warning: Option<String>,
}
