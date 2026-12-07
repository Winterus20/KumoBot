use std::collections::BTreeMap;

use async_trait::async_trait;
use kumo_proto::{MessageRole, ProviderKind, ToolCallDto};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::mpsc;

/// Errors returned by stateless `ModelProvider` adapters.
#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("http transport error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("provider api returned status {status}: {message}")]
    ApiStatus { status: u16, message: String },
    #[error("sse parse error: {0}")]
    SseParse(String),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("stream receiver dropped")]
    ChannelClosed,
    #[error("mock provider script error: {0}")]
    MockError(String),
    #[error("external agent error: {0}")]
    External(String),
}

pub type ProviderResult<T> = Result<T, ProviderError>;

/// Message item passed into `ModelProvider::stream_chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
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
            tool_calls: Vec::new(),
            tool_call_id: None,
            cache_control: false,
        }
    }

    pub fn assistant(content: impl Into<String>, tool_calls: Vec<ToolCallDto>) -> Self {
        Self {
            role: MessageRole::Assistant,
            content: content.into(),
            tool_calls,
            tool_call_id: None,
            cache_control: false,
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            cache_control: false,
        }
    }

    pub fn system_update(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: content.into(),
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
                if u.prompt_tokens > 0 {
                    self.usage.prompt_tokens = u.prompt_tokens;
                }
                if u.completion_tokens > 0 {
                    self.usage.completion_tokens = u.completion_tokens;
                }
                if u.cached_tokens > 0 {
                    self.usage.cached_tokens = u.cached_tokens;
                }
                if u.cache_creation_tokens > 0 {
                    self.usage.cache_creation_tokens = u.cache_creation_tokens;
                }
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
                    serde_json::from_str(&b.arguments_raw).unwrap_or_else(|_| {
                        serde_json::Value::String(b.arguments_raw.clone())
                    })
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
    async fn stream_chat(
        &self,
        req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> ProviderResult<()>;
}
