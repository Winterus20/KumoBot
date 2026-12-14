use anyhow::Result;
use kumo_proto::{ApprovalDecision, DecideApprovalRequest};

use crate::client::KumoHttpClient;
use crate::ApprovalsCmd;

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
        ApprovalsCmd::Approve {
            id,
            by,
            reason,
            always,
        } => {
            // Durability is requested by the dedicated `--always` flag. The
            // free-text `--reason` is audit text only and never authorizes a
            // grant. `policy_recorded` reports whether the server actually
            // wrote the policy: an always request on an external-agent,
            // plugin, custom or computer action stands as allow-once.
            let resp = client
                .decide_approval(
                    &id,
                    &DecideApprovalRequest {
                        decision: ApprovalDecision::Approve,
                        decided_by: by,
                        reason,
                        always,
                    },
                )
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else if always {
                println!(
                    "{} -> {:?} (idempotent_replay={}, policy_recorded={})",
                    resp.approval.id,
                    resp.approval.status,
                    resp.idempotent_replay,
                    resp.policy_recorded
                );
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
                        always: false,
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
