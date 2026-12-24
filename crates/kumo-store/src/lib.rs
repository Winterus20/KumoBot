//! SQLite persistence, migrations, FTS5, and event cursor log.

mod approvals;
mod bots;
mod checkpoints;
mod computer_audit;
mod events;
mod external_sessions;
mod journal;
mod kv;
mod memories;
mod messages;
mod replay_cache;
mod schema;
mod shell_jobs;
mod tool_policies;
mod ui_prefs;
mod usage;

#[cfg(test)]
mod tests;

pub use approvals::{ApprovalPolicyRow, ApprovalTransition};
pub use bots::BotCompactionState;
pub use checkpoints::{CheckpointRecord, NewCheckpoint, RewindMessagesResult};
pub use computer_audit::{ComputerActionAudit, ComputerAuditGateKind, NewComputerActionAudit};
pub use external_sessions::ExternalSessionRecord;
pub use journal::JournalEntry;
pub use memories::NewMemory;
pub use messages::{NewAttachment, NewMessage};
pub use replay_cache::{NewReplayEntry, ReplayEntry};
pub use rusqlite;
pub use shell_jobs::{ShellJobRecord, ShellJobStatus};
pub use tool_policies::ToolPolicy;
pub use usage::{rail_id_for_provider, QuotaObservation, QuotaView, UsageRecord, UsageTotals};

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::Serialize;
use thiserror::Error;

/// Errors returned by the SQLite persistence layer.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("blocking task join error: {0}")]
    Join(#[from] tokio::task::JoinError),
    #[error("database lock poisoned")]
    LockPoisoned,
    #[error("invalid enum value '{value}' for {kind}")]
    InvalidEnum { kind: &'static str, value: String },
    #[error("entity not found: {0}")]
    NotFound(String),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("cannot delete primary bot '{0}'")]
    CannotDeletePrimary(String),
}

pub type StoreResult<T> = Result<T, StoreError>;

/// Thread-safe, clonable SQLite database handle backed by `tokio::task::spawn_blocking`.
#[derive(Clone, Debug)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    /// Open (or create) a file-backed SQLite database in WAL mode and run migrations.
    pub fn open(path: impl AsRef<Path>) -> StoreResult<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut conn = Connection::open(path)?;
        schema::configure_pragmas(&conn, false)?;
        schema::run_migrations(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Open an isolated in-memory SQLite database and run migrations (primarily for tests).
    pub fn open_in_memory() -> StoreResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        schema::configure_pragmas(&conn, true)?;
        schema::run_migrations(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Run a blocking closure with exclusive access to the SQLite connection on Tokio's blocking pool.
    pub async fn call<F, T>(&self, f: F) -> StoreResult<T>
    where
        F: FnOnce(&mut Connection) -> StoreResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock().map_err(|_| StoreError::LockPoisoned)?;
            f(&mut guard)
        })
        .await?
    }

    /// Run a synchronous closure on the SQLite connection (for non-async contexts or unit setup).
    pub fn with_conn_sync<F, T>(&self, f: F) -> StoreResult<T>
    where
        F: FnOnce(&mut Connection) -> StoreResult<T>,
    {
        let mut guard = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        f(&mut guard)
    }
}

// =============================================================================
// Synchronous SQLite Implementations
// =============================================================================

pub(crate) fn enum_to_str<T: Serialize>(value: &T) -> StoreResult<String> {
    let val = serde_json::to_value(value)?;
    match val {
        serde_json::Value::String(s) => Ok(s),
        other => Ok(other.to_string()),
    }
}
