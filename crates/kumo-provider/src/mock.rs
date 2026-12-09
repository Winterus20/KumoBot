use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use kumo_proto::ProviderKind;
use tokio::sync::mpsc;

use super::types::{
    ModelProvider, ProviderError, ProviderRequest, ProviderResult, ProviderStreamChunk,
    ProviderUsage,
};

/// A deterministic scripted response turn for `MockProvider`.
#[derive(Debug, Clone)]
pub struct MockTurn {
    pub chunks: Vec<ProviderStreamChunk>,
    pub error: Option<String>,
}

impl MockTurn {
    pub fn text(text: impl Into<String>) -> Self {
        let s = text.into();
        let len = s.chars().count().max(1) as u64;
        Self {
            chunks: vec![
                ProviderStreamChunk::TextDelta { text: s },
                ProviderStreamChunk::Usage(ProviderUsage {
                    prompt_tokens: 10,
                    completion_tokens: len,
                    cached_tokens: 0,
                    cache_creation_tokens: 0,
                }),
                ProviderStreamChunk::Done {
                    stop_reason: Some("end_turn".to_string()),
                },
            ],
            error: None,
        }
    }

    pub fn text_deltas<I, S>(deltas: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut chunks: Vec<ProviderStreamChunk> = deltas
            .into_iter()
            .map(|d| ProviderStreamChunk::TextDelta { text: d.into() })
            .collect();
        chunks.push(ProviderStreamChunk::Usage(ProviderUsage {
            prompt_tokens: 12,
            completion_tokens: chunks.len() as u64,
            cached_tokens: 4,
            cache_creation_tokens: 0,
        }));
        chunks.push(ProviderStreamChunk::Done {
            stop_reason: Some("end_turn".to_string()),
        });
        Self {
            chunks,
            error: None,
        }
    }

    pub fn tool_call(
        call_id: impl Into<String>,
        tool_name: impl Into<String>,
        arguments: serde_json::Value,
    ) -> Self {
        Self {
            chunks: vec![
                ProviderStreamChunk::ToolCallDelta {
                    index: 0,
                    id: Some(call_id.into()),
                    name: Some(tool_name.into()),
                    arguments_delta: arguments.to_string(),
                },
                ProviderStreamChunk::Usage(ProviderUsage {
                    prompt_tokens: 20,
                    completion_tokens: 15,
                    cached_tokens: 8,
                    cache_creation_tokens: 0,
                }),
                ProviderStreamChunk::Done {
                    stop_reason: Some("tool_use".to_string()),
                },
            ],
            error: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            chunks: Vec::new(),
            error: Some(message.into()),
        }
    }
}

/// Deterministic mock provider recording all incoming requests for unit & E2E tests.
#[derive(Clone, Debug)]
pub struct MockProvider {
    name: String,
    turns: Arc<Mutex<VecDeque<MockTurn>>>,
    recorded: Arc<Mutex<Vec<ProviderRequest>>>,
}

impl Default for MockProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl MockProvider {
    pub fn new() -> Self {
        Self {
            name: "mock".to_string(),
            turns: Arc::new(Mutex::new(VecDeque::new())),
            recorded: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn from_turns(turns: impl IntoIterator<Item = MockTurn>) -> Self {
        Self {
            name: "mock".to_string(),
            turns: Arc::new(Mutex::new(turns.into_iter().collect())),
            recorded: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn push_turn(&self, turn: MockTurn) {
        if let Ok(mut guard) = self.turns.lock() {
            guard.push_back(turn);
        }
    }

    pub fn recorded_requests(&self) -> Vec<ProviderRequest> {
        self.recorded
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn clear_recorded(&self) {
        if let Ok(mut guard) = self.recorded.lock() {
            guard.clear();
        }
    }
}

#[async_trait]
impl ModelProvider for MockProvider {
    fn kind(&self) -> ProviderKind {
        // test double; kind nominaldir
        ProviderKind::OpenAiCompat
    }

    fn name(&self) -> &str {
        &self.name
    }

    async fn stream_chat(
        &self,
        req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> ProviderResult<()> {
        let last_user_text = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == kumo_proto::MessageRole::User)
            .map(|m| m.content.clone())
            .unwrap_or_default();

        if let Ok(mut rec) = self.recorded.lock() {
            rec.push(req);
        }

        let scripted = self
            .turns
            .lock()
            .ok()
            .and_then(|mut q| q.pop_front());

        let turn = scripted.unwrap_or_else(|| {
            MockTurn::text(format!("[mock] {last_user_text}"))
        });

        if let Some(err) = turn.error {
            return Err(ProviderError::MockError(err));
        }

        for chunk in turn.chunks {
            if tx.send(chunk).await.is_err() {
                return Err(ProviderError::ChannelClosed);
            }
        }
        Ok(())
    }
}
