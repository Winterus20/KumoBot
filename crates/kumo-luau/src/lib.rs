//! Sandboxed `mlua` (Luau) runtime, `kumo.toml` manifest parser/validator,
//! `LuauHostBridge` trait, and `kumo.*` Host API for KumoBot.

pub mod bridge;
pub mod host_api;
pub mod manifest;
pub mod runtime;

pub use bridge::{
    LuauChannelMessage, LuauHostBridge, LuauHttpRequest, LuauHttpResponse, LuauMemoryInput,
    NoopHostBridge,
};
pub use manifest::{
    hook_point_name, load_manifest_from_file, parse_hook_point, parse_manifest, validate_http_url,
    validate_manifest,
};
pub use runtime::{PluginActorHandle, RegisteredHook, RegisteredPanel, RegisteredTool};

/// Crate-wide error type for `kumo-luau`.
#[derive(Debug, thiserror::Error)]
pub enum LuauError {
    #[error("failed to parse kumo.toml manifest: {0}")]
    ManifestParse(#[from] toml::de::Error),

    #[error("invalid kumo.toml manifest: {0}")]
    ManifestValidation(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("invalid http url: {0}")]
    InvalidUrl(String),

    #[error("domain '{host}' is not in http_domains allowlist for plugin '{plugin_id}'")]
    DomainNotAllowed { plugin_id: String, host: String },

    #[error("tool '{0}' is not registered")]
    ToolNotFound(String),

    #[error("ui panel '{0}' is not registered")]
    PanelNotFound(String),

    #[error("plugin '{plugin_id}' exceeded CPU limit ({cpu_ms}ms)")]
    CpuLimitExceeded { plugin_id: String, cpu_ms: u64 },

    #[error("luau runtime error: {0}")]
    Lua(#[from] mlua::Error),

    #[error("plugin actor has shut down")]
    ActorClosed,

    #[error("host bridge error: {0}")]
    Bridge(String),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

/// Convenience result alias for `kumo-luau`.
pub type Result<T> = std::result::Result<T, LuauError>;
