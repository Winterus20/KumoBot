use chrono::Utc;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest,
    DecideApprovalResponse, EventEnvelope, EventKind,
};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::store::Db;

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
        session_id: Option<String>,
        bot_id: Option<String>,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
    ) -> SecurityResult<ApprovalRequest> {
        let approval = ApprovalRequest {
            id: format!("apr_{}", Uuid::new_v4().simple()),
            session_id: session_id.clone(),
            bot_id,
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
                session_id.as_deref(),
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
                    approval.session_id.as_deref(),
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
}
