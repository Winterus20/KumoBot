use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Category of action gated by the approval system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ApprovalKind {
    ShellExec,
    FsWrite,
    PluginPermission,
    Custom,
}

/// Lifecycle state of an approval request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Denied,
    Expired,
}

/// User decision submitted to resolve a pending approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ApprovalDecision {
    Approve,
    Deny,
}

/// Persisted approval gate item synchronized across all clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApprovalRequest {
    pub id: String,
    pub session_id: Option<String>,
    pub bot_id: Option<String>,
    pub kind: ApprovalKind,
    pub summary: String,
    pub payload: serde_json::Value,
    pub status: ApprovalStatus,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub created_at: String,
}

/// Request payload to approve or deny a pending approval gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DecideApprovalRequest {
    pub decision: ApprovalDecision,
    pub decided_by: String,
    pub reason: Option<String>,
}

/// Idempotent response returned after resolving an approval gate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DecideApprovalResponse {
    pub approval: ApprovalRequest,
    pub idempotent_replay: bool,
}
