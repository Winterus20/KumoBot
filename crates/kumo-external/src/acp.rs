//! Shared ACP (Agent Client Protocol) stdio JSON-RPC 2.0 client & runner.
//!
//! Supports `opencode acp`, `agy acp` (Antigravity), and custom ACP servers over
//! newline-delimited UTF-8 JSON-RPC 2.0 on `stdin`/`stdout`.

mod command;
mod models;
mod permission;
mod reverse;
mod session;
mod transport;
mod updates;

#[cfg(test)]
mod tests;

pub use command::{build_acp_command, spawn_acp_child};
pub(crate) use command::{build_os_command, normalize_absolute_cwd};
pub use models::{probe_acp_model_efforts, probe_acp_models};
pub use permission::AcpPermissionContext;
pub use session::{AcpModeInfo, AcpSessionInfo, InitializeInfo, PromptOutcome, SessionNewParams};
pub use transport::AcpClient;
