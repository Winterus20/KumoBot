use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use copilot_sdk::handler::{PermissionHandler, PermissionResult};
use copilot_sdk::types::{PermissionRequestData, PermissionRequestKind, RequestId, SessionId};
use kumo_proto::{ApprovalKind, ApprovalStatus};
use tokio::sync::{mpsc, Notify};

use kumo_security::ApprovalGate;

use crate::ExternalAgentEvent;

use super::COPILOT_APPROVAL_TIMEOUT;

/// Bridges Copilot SDK tool/shell/write permission requests into KumoBot's `ApprovalGate`.
pub struct KumoCopilotPermissionHandler {
    pub approval_gate: ApprovalGate,
    pub bot_id: String,
    pub timeout: Duration,
    pub event_tx: Option<mpsc::Sender<ExternalAgentEvent>>,
    pub cancel_notify: Arc<Notify>,
}

/// Maps Copilot PermissionRequestKind to KumoBot ApprovalKind.
pub fn map_copilot_permission_kind(kind: Option<&PermissionRequestKind>) -> ApprovalKind {
    match kind {
        Some(PermissionRequestKind::Shell) => ApprovalKind::ShellExec,
        Some(PermissionRequestKind::Write) => ApprovalKind::FsWrite,
        _ => ApprovalKind::Custom,
    }
}

/// Summarizes a Copilot `PermissionRequestData` for display in KumoBot's Approval Center.
pub fn summarize_copilot_permission(data: &PermissionRequestData) -> String {
    let kind_label = match data.kind {
        Some(PermissionRequestKind::Shell) => "shell",
        Some(PermissionRequestKind::Write) => "write",
        Some(PermissionRequestKind::Read) => "read",
        Some(PermissionRequestKind::Url) => "url",
        Some(PermissionRequestKind::Mcp) => "mcp",
        Some(PermissionRequestKind::CustomTool) => "custom_tool",
        Some(PermissionRequestKind::Memory) => "memory",
        Some(PermissionRequestKind::Hook) => "hook",
        Some(PermissionRequestKind::ExtensionLaunch) => "extension_launch",
        _ => "action",
    };

    let inner = data.extra.get("permissionRequest").unwrap_or(&data.extra);

    let detail = inner
        .get("fullCommandText")
        .or_else(|| inner.get("command"))
        .or_else(|| inner.get("fileName"))
        .or_else(|| inner.get("path"))
        .or_else(|| inner.get("url"))
        .or_else(|| inner.get("toolName"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match detail {
        Some(d) => format!("Copilot {kind_label}: {d}"),
        None => format!("Copilot {kind_label} permission request"),
    }
}

#[async_trait]
impl PermissionHandler for KumoCopilotPermissionHandler {
    async fn handle(
        &self,
        _session_id: SessionId,
        _request_id: RequestId,
        data: PermissionRequestData,
    ) -> PermissionResult {
        let approval_kind = map_copilot_permission_kind(data.kind.as_ref());
        let summary = summarize_copilot_permission(&data);
        let payload = serde_json::Value::from(&data);

        if let Some(tx) = &self.event_tx {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalNeeded {
                    summary: summary.clone(),
                    payload: payload.clone(),
                })
                .await;
        }

        let timeout = if self.timeout.is_zero() {
            COPILOT_APPROVAL_TIMEOUT
        } else {
            self.timeout
        };

        let status = self
            .approval_gate
            .request_and_wait(
                Some(self.bot_id.clone()),
                approval_kind,
                summary,
                payload,
                timeout,
                Some(&self.cancel_notify),
            )
            .await
            .unwrap_or(ApprovalStatus::Denied);

        if status == ApprovalStatus::Approved {
            PermissionResult::approve_once()
        } else {
            PermissionResult::reject(Some(
                "Denied or expired in KumoBot Approval Center".to_string(),
            ))
        }
    }
}
