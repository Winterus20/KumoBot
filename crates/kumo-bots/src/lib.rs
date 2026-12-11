//! Multi-bot profiles, Primary Bot orchestration, and `<system-update>` roster notifications.

use kumo_store::StoreError;
use thiserror::Error;

mod delegation;
mod manager;
mod tools;
#[cfg(test)]
mod tests;

pub use delegation::{format_roster_update, validate_delegation};
pub use manager::BotManager;
pub use tools::primary_management_tool_defs;

/// Default maximum delegation chain depth when a bot profile specifies `0` or uses default.
pub const DEFAULT_MAX_DELEGATION_DEPTH: u32 = 3;

/// Errors returned by [`BotManager`] and delegation checks.
#[derive(Debug, Error)]
pub enum BotError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("bot '{0}' not found")]
    NotFound(String),
    #[error("only a Primary bot can initiate root delegation (bot '{0}' is Worker)")]
    NotPrimary(String),
    #[error("cannot delegate task from bot '{0}' to itself")]
    SelfDelegation(String),
    #[error("delegation depth {depth} exceeds max_delegation_depth ({max_depth})")]
    DelegationDepthExceeded { depth: u32, max_depth: u32 },
    #[error("cannot delete primary bot '{0}'")]
    CannotDeletePrimary(String),
}

pub type BotResult<T> = Result<T, BotError>;
