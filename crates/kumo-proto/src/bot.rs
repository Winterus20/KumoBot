use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Role of a bot in the multi-bot roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BotRole {
    Primary,
    Worker,
}

/// Supported stateless LLM provider adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderKind {
    OpenAiCompat,
    Anthropic,
    Mock,
}

/// Persisted bot profile configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BotProfile {
    pub id: String,
    pub name: String,
    pub role: BotRole,
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: Option<String>,
    pub system_prompt: String,
    pub is_primary: bool,
    pub enabled_plugins: Vec<String>,
    pub max_delegation_depth: u32,
    pub created_at: String,
    pub updated_at: String,
}

/// Payload for creating a new bot profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CreateBotRequest {
    pub name: String,
    pub role: Option<BotRole>,
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: Option<String>,
    pub system_prompt: String,
    pub is_primary: Option<bool>,
    pub enabled_plugins: Option<Vec<String>>,
    pub max_delegation_depth: Option<u32>,
}

/// Payload for partially updating an existing bot profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UpdateBotRequest {
    pub name: Option<String>,
    pub role: Option<BotRole>,
    pub provider: Option<ProviderKind>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub system_prompt: Option<String>,
    pub is_primary: Option<bool>,
    pub enabled_plugins: Option<Vec<String>>,
    pub max_delegation_depth: Option<u32>,
}
