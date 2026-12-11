//! Official Rust `copilot-sdk` integration implementing KumoBot external execution,
//! permission bridging into `ApprovalGate`, live model discovery, and auth health checks.

mod manager;
mod models;
mod permission;
mod turn;
mod usage;

#[cfg(test)]
mod tests;

use std::time::Duration;

const COPILOT_TURN_TIMEOUT: Duration = Duration::from_secs(300);
const COPILOT_APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

pub use manager::CopilotSdkManager;
pub(crate) use models::parse_copilot_capi_models;
pub use permission::{
    map_copilot_permission_kind, summarize_copilot_permission, KumoCopilotPermissionHandler,
};
pub use usage::{
    parse_copilot_assistant_usage, parse_copilot_quota_snapshots, parse_copilot_session_metrics,
    CopilotUsageReport,
};
