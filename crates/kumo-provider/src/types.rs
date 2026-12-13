mod error;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub(crate) use error::{
    classify_vendor_error, classify_vendor_error_fields, is_context_overflow, parse_retry_after,
    parse_retry_after_value, truncate_err,
};
pub use error::{ProviderError, ProviderErrorClass, ProviderResult};

use std::collections::BTreeMap;

use async_trait::async_trait;
use kumo_proto::{MessageRole, ProviderKind, ToolCallDto};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

/// Message item passed into `ModelProvider::stream_chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
    /// Ephemeral image blocks attached to a tool result for the current
    /// turn only (Faz D §4.2): never persisted to the store, so a later
    /// turn rebuilds the message text-only. Empty on every stored
    /// message; at most one block arrives from the computer gate.
    #[serde(default)]
    pub images: Vec<ToolImageBlock>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallDto>,
    pub tool_call_id: Option<String>,
    /// Optional explicit prompt-cache breakpoint hint.
    #[serde(default)]
    pub cache_control: bool,
}

impl ChatMessage {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: content.into(),
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            cache_control: false,
        }
    }

    pub fn assistant(content: impl Into<String>, tool_calls: Vec<ToolCallDto>) -> Self {
        Self {
            role: MessageRole::Assistant,
            content: content.into(),
            images: Vec::new(),
            tool_calls,
            tool_call_id: None,
            cache_control: false,
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Tool,
            content: content.into(),
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            cache_control: false,
        }
    }

    /// Tool result carrying ephemeral image blocks (Faz D §4.2): the
    /// blocks ride this request only and are never written to the store.
    pub fn tool_result_with_images(
        tool_call_id: impl Into<String>,
        content: impl Into<String>,
        images: Vec<ToolImageBlock>,
    ) -> Self {
        Self {
            role: MessageRole::Tool,
            content: content.into(),
            images,
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            cache_control: false,
        }
    }

    pub fn system_update(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: content.into(),
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            cache_control: false,
        }
    }
}

/// Tool schema sent to an LLM provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

/// Token telemetry reported by a provider for a completion turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    pub cache_creation_tokens: u64,
}

/// Tool selection strategy sent to an LLM provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    Auto,
    None,
    Required,
    Tool { name: String },
}

/// Stateless completion request passed to `ModelProvider::stream_chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderRequest {
    pub model: String,
    /// Fixed system prompt prefix (kept static for prompt cache hits).
    pub system_prompt: String,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub tools: Vec<ChatToolDef>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    #[serde(default = "default_true")]
    pub enable_prompt_cache: bool,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    /// Constrain tool use for this turn; `None` leaves the provider default.
    #[serde(default)]
    pub tool_choice: Option<ToolChoice>,
}

fn default_true() -> bool {
    true
}

impl Default for ProviderRequest {
    fn default() -> Self {
        Self {
            model: String::new(),
            system_prompt: String::new(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_tokens: None,
            temperature: None,
            enable_prompt_cache: true,
            reasoning_effort: None,
            tool_choice: None,
        }
    }
}

/// Normalized streaming event emitted by any `ModelProvider`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ProviderStreamChunk {
    TextDelta {
        text: String,
    },
    ToolCallDelta {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments_delta: String,
    },
    Usage(ProviderUsage),
    Done {
        stop_reason: Option<String>,
    },
}

/// Helper to assemble `ProviderStreamChunk` items into a complete assistant response.
#[derive(Debug, Default)]
pub struct StreamAccumulator {
    pub text: String,
    tool_builders: BTreeMap<usize, ToolCallBuilder>,
    pub usage: ProviderUsage,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Default)]
struct ToolCallBuilder {
    id: String,
    name: String,
    arguments_raw: String,
}

impl StreamAccumulator {
    pub fn push(&mut self, chunk: ProviderStreamChunk) {
        match chunk {
            ProviderStreamChunk::TextDelta { text } => {
                self.text.push_str(&text);
            }
            ProviderStreamChunk::ToolCallDelta {
                index,
                id,
                name,
                arguments_delta,
            } => {
                let entry = self.tool_builders.entry(index).or_default();
                if let Some(id) = id {
                    if !id.is_empty() {
                        entry.id = id;
                    }
                }
                if let Some(name) = name {
                    if !name.is_empty() {
                        entry.name.push_str(&name);
                    }
                }
                if !arguments_delta.is_empty() {
                    entry.arguments_raw.push_str(&arguments_delta);
                }
            }
            ProviderStreamChunk::Usage(u) => {
                // Each `Usage` chunk is a complete snapshot of the provider's accounting
                // for the turn so far (adapters accumulate partial updates internally).
                // Last-wins, so an explicit final `0` can correct an earlier estimate.
                self.usage = u;
            }
            ProviderStreamChunk::Done { stop_reason } => {
                if stop_reason.is_some() {
                    self.stop_reason = stop_reason;
                }
            }
        }
    }

    pub fn into_tool_calls(self) -> Vec<ToolCallDto> {
        self.tool_builders
            .into_iter()
            .map(|(idx, b)| {
                let id = if b.id.is_empty() {
                    format!("call_{idx}")
                } else {
                    b.id
                };
                let arguments = if b.arguments_raw.trim().is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_str(&b.arguments_raw)
                        .unwrap_or_else(|_| serde_json::Value::String(b.arguments_raw.clone()))
                };
                ToolCallDto {
                    id,
                    name: b.name,
                    arguments,
                }
            })
            .collect()
    }
}

/// Stateless async interface implemented by OpenAI-compat, Anthropic, and Mock providers.
#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    fn name(&self) -> &str;

    /// How this provider's wire protocol counts `prompt_tokens` relative to prompt cache.
    ///
    /// Defaults to the OpenAI-compatible convention (`prompt_tokens` includes cache reads);
    /// [`AnthropicProvider`](crate::AnthropicProvider) overrides it because the
    /// Messages API reports `input_tokens` with cache excluded.
    fn usage_accounting(&self) -> super::pricing::UsageAccounting {
        super::pricing::UsageAccounting::InclusiveCached
    }

    async fn stream_chat(
        &self,
        req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> ProviderResult<()>;
}

/// One image block carried by a tool result (MCP `image` content).
///
/// Since Faz D the computer gate may forward one block to the model as
/// an ephemeral `ChatMessage.images` entry (never persisted); every
/// other path stays text-only. At most one block, at most 1 MiB of
/// base64 — enforced by the producing side (`kumo-mcp`) and re-checked
/// by the gate before forwarding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolImageBlock {
    pub mime: String,
    pub data_base64: String,
}

/// Full payload of an external tool call: text plus the machine-readable
/// parts the plain [`ExternalToolProvider::call_tool`] string cannot carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallPayload {
    pub text: String,
    pub is_error: bool,
    /// At most one block, at most 1 MiB of base64 (empty on the text path).
    #[serde(default)]
    pub images: Vec<ToolImageBlock>,
    /// The call's `structuredContent`, when the server sent one. This is
    /// the source for driver revision/effect/delivery fields — never parse
    /// them out of `text`.
    #[serde(default)]
    pub structured: Option<serde_json::Value>,
}

/// Model-visible outcome of one tool call inside the agent loop:
/// text plus the ephemeral image blocks the gate admitted for this
/// turn (Faz D §4.1/§4.2). `images` is empty on every text-only path;
/// the turn loop keeps the blocks in a side table and never persists
/// them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallOutcome {
    pub text: String,
    pub is_error: bool,
    #[serde(default)]
    pub images: Vec<ToolImageBlock>,
}

impl ToolCallOutcome {
    /// Text-only outcome (refusals, builtins, ordinary tools).
    pub fn plain(text: impl Into<String>, is_error: bool) -> Self {
        Self {
            text: text.into(),
            is_error,
            images: Vec::new(),
        }
    }
}

/// Pluggable external tool provider (implemented by `mcp::McpManager` without circular imports).
#[async_trait]
pub trait ExternalToolProvider: Send + Sync {
    async fn list_tools(&self) -> Vec<ChatToolDef>;
    async fn call_tool(&self, name: &str, args: serde_json::Value) -> anyhow::Result<String>;

    /// Payload-returning call. The default wraps [`Self::call_tool`] into a
    /// text-only payload, so existing implementations compile unchanged;
    /// providers that can carry images/structured content (the MCP manager)
    /// override it.
    async fn call_tool_payload(
        &self,
        name: &str,
        args: serde_json::Value,
    ) -> anyhow::Result<ToolCallPayload> {
        let text = self.call_tool(name, args).await?;
        Ok(ToolCallPayload {
            text,
            is_error: false,
            images: Vec::new(),
            structured: None,
        })
    }
}

#[cfg(test)]
mod payload_tests {
    use super::*;

    struct TextOnly;

    #[async_trait]
    impl ExternalToolProvider for TextOnly {
        async fn list_tools(&self) -> Vec<ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(&self, name: &str, _args: serde_json::Value) -> anyhow::Result<String> {
            Ok(format!("ran {name}"))
        }
    }

    #[tokio::test]
    async fn payload_method_defaults_to_call_tool() {
        let payload = TextOnly
            .call_tool_payload("echo", serde_json::json!({}))
            .await
            .expect("default payload wraps call_tool");
        assert_eq!(payload.text, "ran echo");
        assert!(!payload.is_error);
        assert!(payload.images.is_empty());
        assert_eq!(payload.structured, None);
    }

    #[test]
    fn outcome_plain_carries_no_images() {
        let outcome = ToolCallOutcome::plain("done", false);
        assert_eq!(outcome.text, "done");
        assert!(!outcome.is_error);
        assert!(outcome.images.is_empty());
    }

    #[test]
    fn legacy_chat_message_without_images_field_reads_as_text_only() {
        // Messages serialized before the ephemeral-images field existed
        // (hook payloads, stored JSON) must keep decoding: images
        // defaults to empty and the text path is untouched.
        let mut value = serde_json::to_value(ChatMessage::user("hi")).unwrap();
        value
            .as_object_mut()
            .expect("message object")
            .remove("images");
        let decoded: ChatMessage = serde_json::from_value(value).unwrap();
        assert_eq!(decoded.content, "hi");
        assert!(decoded.images.is_empty());
    }
}
