use kumo_luau::LuauError;
use kumo_proto::HookPoint;
use kumo_security::SecurityError;
use kumo_store::StoreError;
use thiserror::Error;

/// Errors returned by the hook pipeline and Luau plugin manager.
#[derive(Debug, Error)]
pub enum HookError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("security error: {0}")]
    Security(#[from] SecurityError),
    #[error("luau runtime error: {0}")]
    Luau(#[from] LuauError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("plugin '{0}' not found")]
    PluginNotFound(String),
    #[error("plugin '{0}' has no registered tool '{1}'")]
    ToolNotFound(String, String),
    #[error("ui panel '{0}' not found")]
    PanelNotFound(String),
    #[error("override conflict on hook '{hook_point:?}': '{existing_plugin}' already overrides it; rejected '{new_plugin}'")]
    OverrideConflict {
        hook_point: HookPoint,
        existing_plugin: String,
        new_plugin: String,
    },
    #[error("plugin '{0}' is pending permission approval (approval_id={1})")]
    PendingApproval(String, String),
    #[error("hook pipeline handler failed: {0}")]
    HandlerFailed(String),
}

pub type HookResult<T> = Result<T, HookError>;
