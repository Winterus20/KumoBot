use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use kumo_agent::AgentError;
use kumo_bots::BotError;
use kumo_hooks::HookError;
use kumo_security::SecurityError;
use kumo_store::StoreError;

/// Structured HTTP error converted to `{ "error": "..." }` JSON responses.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound(msg) => Self::not_found(msg),
            StoreError::CannotDeletePrimary(id) => {
                Self::conflict(format!("cannot delete primary bot '{id}'"))
            }
            StoreError::InvalidEnum { .. } => Self::bad_request(err.to_string()),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}

impl From<SecurityError> for ApiError {
    fn from(err: SecurityError) -> Self {
        match err {
            SecurityError::ApprovalNotFound(_) => Self::not_found(err.to_string()),
            SecurityError::InvalidKeyName(_)
            | SecurityError::SecretNotAllowed(_)
            | SecurityError::SecretNotFound(_) => Self::bad_request(err.to_string()),
            SecurityError::Store(e) => Self::from(e),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}

impl From<BotError> for ApiError {
    fn from(err: BotError) -> Self {
        match err {
            BotError::NotFound(_) => Self::not_found(err.to_string()),
            BotError::CannotDeletePrimary(_) => Self::conflict(err.to_string()),
            BotError::NotPrimary(_)
            | BotError::SelfDelegation(_)
            | BotError::DelegationDepthExceeded { .. } => Self::bad_request(err.to_string()),
            BotError::Store(e) => Self::from(e),
        }
    }
}

impl From<HookError> for ApiError {
    fn from(err: HookError) -> Self {
        match err {
            HookError::PluginNotFound(_)
            | HookError::ToolNotFound(_, _)
            | HookError::PanelNotFound(_) => Self::not_found(err.to_string()),
            HookError::OverrideConflict { .. } => Self::new(StatusCode::CONFLICT, err.to_string()),
            HookError::PendingApproval(_, _) => Self::new(StatusCode::ACCEPTED, err.to_string()),
            HookError::Luau(_) => Self::bad_request(err.to_string()),
            HookError::Security(e) => Self::from(e),
            HookError::Store(e) => Self::from(e),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}

impl From<AgentError> for ApiError {
    fn from(err: AgentError) -> Self {
        match err {
            AgentError::BotNotFound(_) => Self::not_found(err.to_string()),
            AgentError::MissingProviderKey(_) | AgentError::BlockedByHook { .. } => {
                Self::bad_request(err.to_string())
            }
            AgentError::Store(e) => Self::from(e),
            AgentError::Security(e) => Self::from(e),
            AgentError::Hook(e) => Self::from(e),
            AgentError::Bot(e) => Self::from(e),
            other => Self::new(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
        }
    }
}
