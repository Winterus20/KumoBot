use anyhow::Result;
use kumo_proto::{ApprovalDecision, DecideApprovalRequest};

use crate::ApprovalsCmd;
use crate::client::KumoHttpClient;

pub(crate) async fn handle_approvals(
    client: &KumoHttpClient,
    as_json: bool,
    action: ApprovalsCmd,
) -> Result<()> {
    match action {
        ApprovalsCmd::List { status } => {
            let items = client.list_approvals(status.as_deref()).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&items)?);
                return Ok(());
            }
            if items.is_empty() {
                println!("No approvals found.");
                return Ok(());
            }
            for item in items {
                println!(
                    "{} | {:?} | {:?} | {}",
                    item.id, item.status, item.kind, item.summary
                );
            }
        }
        ApprovalsCmd::Approve { id, by, reason } => {
            let resp = client
                .decide_approval(
                    &id,
                    &DecideApprovalRequest {
                        decision: ApprovalDecision::Approve,
                        decided_by: by,
                        reason,
                    },
                )
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else {
                println!(
                    "{} -> {:?} (idempotent_replay={})",
                    resp.approval.id, resp.approval.status, resp.idempotent_replay
                );
            }
        }
        ApprovalsCmd::Deny { id, by, reason } => {
            let resp = client
                .decide_approval(
                    &id,
                    &DecideApprovalRequest {
                        decision: ApprovalDecision::Deny,
                        decided_by: by,
                        reason,
                    },
                )
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else {
                println!(
                    "{} -> {:?} (idempotent_replay={})",
                    resp.approval.id, resp.approval.status, resp.idempotent_replay
                );
            }
        }
    }
    Ok(())
}
