use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::hooks::HookPoint;

/// Access level for plugin-scoped key-value storage (`kumo.kv`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum KvPermission {
    #[default]
    None,
    Read,
    ReadWrite,
}

/// Access level for long-term memory (`kumo.memory`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MemoryPermission {
    #[default]
    None,
    Read,
    ReadWrite,
}

/// Declared capability permissions in a plugin's `kumo.toml` manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct PluginPermissions {
    pub hooks: Vec<HookPoint>,
    pub override_hooks: Vec<HookPoint>,
    pub kv: KvPermission,
    pub memory: MemoryPermission,
    pub http_domains: Vec<String>,
    pub secrets: Vec<String>,
    pub ui: bool,
}

/// Sandbox resource limits enforced on a Luau plugin VM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct PluginLimits {
    pub memory_mb: u32,
    pub cpu_ms_per_call: u64,
}

impl Default for PluginLimits {
    fn default() -> Self {
        Self {
            memory_mb: 16,
            cpu_ms_per_call: 500,
        }
    }
}

/// `[plugin]` header section of `kumo.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PluginMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    pub entry: String,
    pub description: Option<String>,
}

/// Full parsed `kumo.toml` plugin manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PluginManifest {
    pub plugin: PluginMetadata,
    #[serde(default)]
    pub limits: PluginLimits,
    #[serde(default)]
    pub permissions: PluginPermissions,
}

/// Runtime lifecycle state of a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PluginStatus {
    Active,
    PendingApproval,
    Disabled,
    Error,
}

/// Runtime summary of a loaded or discovered plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PluginSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub status: PluginStatus,
    pub permissions: PluginPermissions,
    pub limits: PluginLimits,
    pub registered_tools: Vec<String>,
    pub registered_panels: Vec<String>,
    pub error_message: Option<String>,
    pub loaded_at: Option<String>,
}

/// Structured log line emitted by a plugin via `kumo.log.*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PluginLogEntry {
    pub plugin_id: String,
    pub level: String,
    pub message: String,
    pub created_at: String,
}
