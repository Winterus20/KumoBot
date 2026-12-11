use std::time::Duration;

use kumo_proto::{ApprovalKind, ApprovalStatus};
use serde_json::{json, Value};
use tokio::sync::Notify;

use kumo_security::ApprovalGate;

use crate::ExternalAgentEvent;

use super::transport::ACP_APPROVAL_TIMEOUT;

/// Permission bridge context passed to an ACP session so `session/request_permission`
/// flows cleanly into KumoBot's `ApprovalGate`.
#[derive(Clone)]
pub struct AcpPermissionContext {
    pub approval_gate: ApprovalGate,
    pub bot_id: String,
    pub timeout: Duration,
}

pub(super) async fn handle_permission_request(
    params: Value,
    perm_ctx: Option<AcpPermissionContext>,
    event_tx: Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>>,
    cancel_notify: &Notify,
) -> Value {
    let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
    let title = tool_call
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("External agent tool action")
        .to_string();
    let kind_str = tool_call.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let approval_kind = match kind_str {
        "execute" | "terminal" => ApprovalKind::ShellExec,
        "edit" | "write" | "delete" | "move" => ApprovalKind::FsWrite,
        _ => ApprovalKind::Custom,
    };
    let options = params
        .get("options")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    if let Some(tx) = &event_tx {
        let _ = tx
            .send(ExternalAgentEvent::ApprovalNeeded {
                summary: title.clone(),
                payload: tool_call.clone(),
            })
            .await;
    }

    let Some(ctx) = perm_ctx else {
        return choose_permission_outcome(&options, false);
    };

    let timeout = if ctx.timeout.is_zero() {
        ACP_APPROVAL_TIMEOUT
    } else {
        ctx.timeout
    };

    let status = ctx
        .approval_gate
        .request_and_wait(
            Some(ctx.bot_id),
            approval_kind,
            title,
            params.clone(),
            timeout,
            Some(cancel_notify),
        )
        .await
        .unwrap_or(ApprovalStatus::Denied);

    let approved = status == ApprovalStatus::Approved;
    choose_permission_outcome(&options, approved)
}

fn choose_permission_outcome(options: &[Value], approved: bool) -> Value {
    let pick = |needles: &[&str]| -> Option<String> {
        for needle in needles {
            for opt in options {
                let kind = opt
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if kind.contains(needle) {
                    if let Some(id) = opt.get("optionId").and_then(|v| v.as_str()) {
                        return Some(id.to_string());
                    }
                }
            }
        }
        None
    };

    let chosen = if approved {
        pick(&["allow_once", "allow"]).or_else(|| {
            options
                .first()
                .and_then(|o| o.get("optionId"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
    } else {
        pick(&["reject_once", "reject", "deny"])
    };

    match chosen {
        Some(option_id) => json!({
            "outcome": {
                "outcome": "selected",
                "optionId": option_id,
            }
        }),
        None => json!({
            "outcome": {
                "outcome": "cancelled"
            }
        }),
    }
}
