use chrono::Utc;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest,
    DecideApprovalResponse, EventEnvelope, EventKind,
};
use tokio::sync::broadcast;
use uuid::Uuid;

use kumo_store::Db;

use super::{SecurityError, SecurityResult};

/// Idempotent SQLite-backed Approval Gate synchronizing decisions across UI, CLI, and plugins.
#[derive(Clone, Debug)]
pub struct ApprovalGate {
    db: Db,
    event_tx: Option<broadcast::Sender<EventEnvelope>>,
}

impl ApprovalGate {
    pub fn new(db: Db) -> Self {
        Self { db, event_tx: None }
    }

    pub fn with_broadcaster(db: Db, event_tx: broadcast::Sender<EventEnvelope>) -> Self {
        Self {
            db,
            event_tx: Some(event_tx),
        }
    }

    /// Create a new `Pending` approval request and emit `EventKind::ApprovalRequested`.
    pub async fn request_approval(
        &self,
        bot_id: Option<String>,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
    ) -> SecurityResult<ApprovalRequest> {
        let approval = ApprovalRequest {
            id: format!("apr_{}", Uuid::new_v4().simple()),
            bot_id: bot_id.clone(),
            kind,
            summary,
            payload,
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: Utc::now().to_rfc3339(),
        };

        self.db.insert_approval(&approval).await?;

        let event = self
            .db
            .append_event(
                bot_id.as_deref(),
                &EventKind::ApprovalRequested {
                    approval: approval.clone(),
                },
            )
            .await?;
        if let Some(tx) = &self.event_tx {
            let _ = tx.send(event);
        }

        Ok(approval)
    }

    /// Atomically transition a `Pending` approval to `Approved` or `Denied`.
    ///
    /// Duplicate calls against an already-decided approval return `idempotent_replay = true`
    /// with the original decision and do NOT emit duplicate `ApprovalResolved` events.
    pub async fn decide(
        &self,
        approval_id: &str,
        req: DecideApprovalRequest,
    ) -> SecurityResult<DecideApprovalResponse> {
        let target_status = match req.decision {
            ApprovalDecision::Approve => ApprovalStatus::Approved,
            ApprovalDecision::Deny => ApprovalStatus::Denied,
        };
        self.transition(approval_id, target_status, &req.decided_by)
            .await
    }

    /// Atomically mark a `Pending` approval as `Expired`.
    pub async fn expire(
        &self,
        approval_id: &str,
        decided_by: &str,
    ) -> SecurityResult<DecideApprovalResponse> {
        self.transition(approval_id, ApprovalStatus::Expired, decided_by)
            .await
    }

    async fn transition(
        &self,
        approval_id: &str,
        target_status: ApprovalStatus,
        decided_by: &str,
    ) -> SecurityResult<DecideApprovalResponse> {
        let now = Utc::now().to_rfc3339();
        let Some((approval, transitioned_now)) = self
            .db
            .transition_approval_atomic(approval_id, target_status, decided_by, &now)
            .await?
        else {
            return Err(SecurityError::ApprovalNotFound(approval_id.to_string()));
        };

        if transitioned_now {
            let event = self
                .db
                .append_event(
                    approval.bot_id.as_deref(),
                    &EventKind::ApprovalResolved {
                        approval: approval.clone(),
                    },
                )
                .await?;
            if let Some(tx) = &self.event_tx {
                let _ = tx.send(event);
            }
        }

        Ok(DecideApprovalResponse {
            approval,
            idempotent_replay: !transitioned_now,
        })
    }

    pub async fn get(&self, approval_id: &str) -> SecurityResult<Option<ApprovalRequest>> {
        Ok(self.db.get_approval(approval_id).await?)
    }

    pub async fn list(
        &self,
        status_filter: Option<ApprovalStatus>,
    ) -> SecurityResult<Vec<ApprovalRequest>> {
        Ok(self.db.list_approvals(status_filter).await?)
    }

    /// True when a durable tool policy already permits this action for the bot,
    /// so no approval prompt is needed.
    ///
    /// Resolution mirrors the store precedence (chat-scoped, then bot-scoped
    /// `always`, then global `always`). A policy without a pattern permits
    /// every candidate; a patterned policy permits only candidates starting
    /// with the stored prefix (the same semantics the native tool gate uses
    /// for command/path arguments). Store errors fail closed (`false`): the
    /// caller falls back to prompting instead of silently allowing.
    pub async fn tool_policy_allows(&self, bot_id: &str, tool_name: &str, pattern: &str) -> bool {
        let policy = match self.db.find_tool_policy(Some(bot_id), tool_name).await {
            Ok(Some(policy)) => policy,
            _ => return false,
        };
        match policy.pattern.as_deref() {
            None => true,
            Some(needle) => !needle.is_empty() && pattern.starts_with(needle),
        }
    }

    /// Records a durable bot-scoped `always` grant for `(tool_name, pattern)`.
    /// Re-granting the same combination refreshes the stored pattern.
    pub async fn record_tool_policy(
        &self,
        bot_id: &str,
        tool_name: &str,
        pattern: &str,
    ) -> SecurityResult<()> {
        self.db
            .upsert_tool_policy(Some(bot_id), tool_name, "always", Some(pattern))
            .await?;
        Ok(())
    }

    /// Create a pending approval request and wait until it is resolved, cancelled, or times out.
    #[allow(clippy::too_many_arguments)]
    pub async fn request_and_wait(
        &self,
        bot_id: Option<String>,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
        timeout: std::time::Duration,
        cancel_notify: Option<&tokio::sync::Notify>,
    ) -> SecurityResult<ApprovalStatus> {
        let mut rx = self.event_tx.as_ref().map(|tx| tx.subscribe());
        let apr = self
            .request_approval(bot_id, kind, summary, payload)
            .await?;

        if let Some(existing) = self.get(&apr.id).await? {
            if existing.status != ApprovalStatus::Pending {
                return Ok(existing.status);
            }
        }

        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);

        loop {
            let cancel_fut = async {
                match cancel_notify {
                    Some(n) => n.notified().await,
                    None => std::future::pending::<()>().await,
                }
            };

            if let Some(ref mut rx_chan) = rx {
                tokio::select! {
                    _ = cancel_fut => {
                        let _ = self.expire(&apr.id, "cancelled").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    _ = &mut deadline => {
                        let _ = self.expire(&apr.id, "timeout").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    recv_res = rx_chan.recv() => {
                        match recv_res {
                            Ok(env) => {
                                if let EventKind::ApprovalResolved { approval } = env.kind {
                                    if approval.id == apr.id {
                                        return Ok(approval.status);
                                    }
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                if let Some(latest) = self.get(&apr.id).await? {
                                    if latest.status != ApprovalStatus::Pending {
                                        return Ok(latest.status);
                                    }
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                return Ok(ApprovalStatus::Expired);
                            }
                        }
                    }
                }
            } else {
                tokio::select! {
                    _ = cancel_fut => {
                        let _ = self.expire(&apr.id, "cancelled").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    _ = &mut deadline => {
                        let _ = self.expire(&apr.id, "timeout").await;
                        return Ok(ApprovalStatus::Expired);
                    }
                    _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                        if let Some(latest) = self.get(&apr.id).await? {
                            if latest.status != ApprovalStatus::Pending {
                                return Ok(latest.status);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tool_policy_record_then_allows_with_prefix_match() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db);

        // No policy recorded yet: never allows.
        assert!(!gate.tool_policy_allows("bot_1", "execute", "Running cargo test").await);

        gate.record_tool_policy("bot_1", "execute", "Running cargo test")
            .await
            .unwrap();

        // Exact title and longer candidates carrying the stored prefix allow.
        assert!(gate.tool_policy_allows("bot_1", "execute", "Running cargo test").await);
        assert!(gate
            .tool_policy_allows("bot_1", "execute", "Running cargo test --release")
            .await);
        // A different command from the same family does not match the prefix.
        assert!(!gate.tool_policy_allows("bot_1", "execute", "Running cargo build").await);
        // Other tools and other bots are not covered by the bot-scoped grant.
        assert!(!gate.tool_policy_allows("bot_1", "edit", "Running cargo test").await);
        assert!(!gate.tool_policy_allows("bot_2", "execute", "Running cargo test").await);
    }

    #[tokio::test]
    async fn tool_policy_without_pattern_allows_any_candidate() {
        let db = Db::open_in_memory().unwrap();
        let gate = ApprovalGate::new(db.clone());

        db.upsert_tool_policy(Some("bot_1"), "read", "always", None)
            .await
            .unwrap();

        assert!(gate.tool_policy_allows("bot_1", "read", "Reading any file").await);
        assert!(!gate.tool_policy_allows("bot_1", "write", "Reading any file").await);
    }
}
