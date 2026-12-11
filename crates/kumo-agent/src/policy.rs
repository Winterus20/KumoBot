//! Durable tool-approval policy (`allow always`), approval gating, and the
//! approval-status mapping.

use kumo_proto::{ApprovalKind, ApprovalStatus, EventKind};
use tokio::sync::broadcast;
use super::{AgentError, AgentLoop, AgentResult, TurnContext};

impl AgentLoop {
    /// Records a durable "allow always" policy so the same action stops prompting.
    pub async fn set_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
        scope: &str,
        pattern: Option<&str>,
    ) -> AgentResult<()> {
        self.inner
            .db
            .upsert_tool_policy(bot_id, tool_name, scope, pattern)
            .await?;
        Ok(())
    }

    /// True when a stored policy already permits this action, so no prompt is needed.
    async fn tool_policy_allows(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        args: &serde_json::Value,
    ) -> bool {
        let policy = match self
            .inner
            .db
            .find_tool_policy(Some(&ctx.bot.id), tool_name)
            .await
        {
            Ok(Some(p)) => p,
            _ => return false,
        };

        // A policy may pin an argument prefix (e.g. an approved command family); when it
        // does, the candidate must still match or the user gets prompted.
        match policy.pattern.as_deref() {
            None => true,
            Some(needle) => {
                let candidate = args
                    .get("command")
                    .or_else(|| args.get("path"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                candidate.starts_with(needle)
            }
        }
    }

    /// Wraps an approval-gated tool: reuses a stored policy, otherwise prompts.
    pub(crate) async fn require_tool_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        if self.tool_policy_allows(ctx, tool_name, &args).await {
            return Ok(Ok(()));
        }
        self.await_tool_approval(ctx, kind, summary, args).await
    }

    async fn await_tool_approval(
        &self,
        ctx: &TurnContext,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        // Subscribe BEFORE requesting approval so no resolution broadcast can be missed.
        let mut rx = self.inner.event_tx.subscribe();
        let apr = self
            .inner
            .approval_gate
            .request_approval(Some(ctx.bot.id.clone()), kind, summary, payload)
            .await?;

        // Check immediately in case an external handler resolved synchronously.
        if let Some(existing) = self.inner.approval_gate.get(&apr.id).await? {
            if existing.status != ApprovalStatus::Pending {
                return Ok(map_approval_status(existing.status, &apr.id));
            }
        }

        let deadline = tokio::time::sleep(self.inner.config.approval_wait_timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "cancelled").await;
                    return Err(AgentError::Cancelled(ctx.turn_id.clone()));
                }
                _ = &mut deadline => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "timeout").await;
                    return Ok(Err(format!("pending_approval:{} (timed out waiting for decision)", apr.id)));
                }
                recv_res = rx.recv() => {
                    match recv_res {
                        Ok(env) => {
                            if let EventKind::ApprovalResolved { approval } = env.kind {
                                if approval.id == apr.id {
                                    return Ok(map_approval_status(approval.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            if let Some(latest) = self.inner.approval_gate.get(&apr.id).await? {
                                if latest.status != ApprovalStatus::Pending {
                                    return Ok(map_approval_status(latest.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            return Ok(Err(format!("pending_approval:{} (event channel closed)", apr.id)));
                        }
                    }
                }
            }
        }
    }
}

fn map_approval_status(status: ApprovalStatus, approval_id: &str) -> Result<(), String> {
    match status {
        ApprovalStatus::Approved => Ok(()),
        ApprovalStatus::Denied => Err(format!("Action denied by user (approval_id={approval_id})")),
        ApprovalStatus::Expired => Err(format!("Approval expired (approval_id={approval_id})")),
        ApprovalStatus::Pending => Err(format!("pending_approval:{approval_id}")),
    }
}
