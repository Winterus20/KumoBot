use super::*;
use kumo_proto::{DeleteToolPolicyRequest, DeleteToolPolicyResponse, ToolPolicyDto};

impl KumoApiClient {
    /// `GET /api/bots/{id}/tool-policies` (Settings > İzinler list).
    pub async fn list_tool_policies(
        &self,
        bot_id: &str,
    ) -> Result<Vec<ToolPolicyDto>, ClientError> {
        let path = Self::bot_path(bot_id, "/tool-policies");
        self.request(Method::GET, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    /// `DELETE /api/bots/{id}/tool-policies`: revokes one `(tool, pattern)`
    /// grant. The response's `removed` count keeps a "already gone" answer
    /// distinguishable from a real revoke.
    pub async fn delete_tool_policy(
        &self,
        bot_id: &str,
        payload: &DeleteToolPolicyRequest,
    ) -> Result<DeleteToolPolicyResponse, ClientError> {
        let path = Self::bot_path(bot_id, "/tool-policies");
        let body = json_body(payload)?;
        self.request(Method::DELETE, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }
}
