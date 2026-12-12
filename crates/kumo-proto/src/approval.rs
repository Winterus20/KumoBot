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
    ComputerAction,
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
    /// Free-text note for the audit trail. Informational only: this string
    /// never authorizes a durable grant, no matter what it contains. Always
    /// requests are carried by the `always` field alone.
    pub reason: Option<String>,
    /// Explicit "allow always" request: the only wire signal that may create
    /// a durable tool policy. Defaults to `false` (approve once) so older
    /// clients keep their one-time semantics.
    #[serde(default)]
    pub always: bool,
}

/// Idempotent response returned after resolving an approval gate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DecideApprovalResponse {
    pub approval: ApprovalRequest,
    pub idempotent_replay: bool,
    /// True only when *this* call actually transitioned the request to
    /// `Approved` while carrying `always: true` **and** the server recorded
    /// the durable tool policy. An always request whose policy cannot be
    /// written comes back `false`: the approval stands as allow-once.
    /// Replays always report `false`, which is what stops "approve once, then
    /// re-decide always" from creating a durable grant.
    #[serde(default)]
    pub always: bool,
    /// True only when this decision actually wrote a durable tool policy.
    /// Always decisions on actions outside the durable-grant path (external
    /// agents, plugin permissions, computer actions, missing bot) report
    /// `false` and must be shown as allow-once, never as a standing rule.
    #[serde(default)]
    pub policy_recorded: bool,
}

/// One durable tool permission as listed in Settings > İzinler.
///
/// `scope` is the stored grant tier (`"always"` or the legacy
/// `"session"` value); `pattern` is the approved matcher, or `None`
/// when the grant covers every candidate for that tool. Only bot-scoped
/// rows are listed: a global (`bot_id IS NULL`) grant is not this bot's
/// to revoke.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolPolicyDto {
    pub tool: String,
    pub pattern: Option<String>,
    pub scope: String,
    pub created_at: String,
}

/// Body of `DELETE /api/bots/{id}/tool-policies`: the exact
/// `(tool, pattern)` grant to revoke. `pattern: None` addresses a
/// NULL-pattern grant; an empty string does not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeleteToolPolicyRequest {
    pub tool: String,
    pub pattern: Option<String>,
}

/// Honest outcome of a revoke: `removed` is the number of rows deleted
/// (0 when the grant was already gone, so the client never claims a
/// silent success).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeleteToolPolicyResponse {
    pub removed: usize,
}
