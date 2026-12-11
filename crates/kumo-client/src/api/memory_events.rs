use super::*;
use kumo_proto::{
    ApprovalRequest, DecideApprovalRequest, DecideApprovalResponse, EventEnvelope, MemoryItemDto,
    UpdateMemoryPinRequest,
};

impl KumoApiClient {
    pub async fn list_memories(
        &self,
        bot_id: &str,
    ) -> Result<Vec<MemoryItemDto>, ClientError> {
        let path = Self::bot_path(bot_id, "/memories");
        self.request(Method::GET, &path, None, DEFAULT_TIMEOUT).await
    }

    pub async fn set_memory_pinned(
        &self,
        memory_id: &str,
        pinned: bool,
    ) -> Result<MemoryItemDto, ClientError> {
        let body = json_body(&UpdateMemoryPinRequest { pinned })?;
        let path = format!("/api/memories/{}", encode_path_segment(memory_id));
        self.request(Method::PATCH, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    /// Polling fallback for the live stream: events after `since`
    /// (api.ts `listEvents`, 30 s timeout).
    pub async fn list_events(&self, since: i64) -> Result<Vec<EventEnvelope>, ClientError> {
        let path = format!("/api/events?since={}", encode_path_segment(&since.to_string()));
        self.request(Method::GET, &path, None, EVENTS_TIMEOUT).await
    }

    pub async fn list_approvals(&self) -> Result<Vec<ApprovalRequest>, ClientError> {
        self.request(Method::GET, "/api/approvals", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn decide_approval(
        &self,
        approval_id: &str,
        payload: &DecideApprovalRequest,
    ) -> Result<DecideApprovalResponse, ClientError> {
        let body = json_body(payload)?;
        let path = format!(
            "/api/approvals/{}/decide",
            encode_path_segment(approval_id)
        );
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }
}
