use super::*;
use kumo_proto::{McpServerSummary, SetVaultKeyRequest, TelemetrySummary, VaultKeyEntry};

impl KumoApiClient {
    pub async fn list_vault_keys(&self) -> Result<Vec<VaultKeyEntry>, ClientError> {
        self.request(Method::GET, "/api/vault/keys", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn set_vault_key(
        &self,
        payload: &SetVaultKeyRequest,
    ) -> Result<VaultKeyEntry, ClientError> {
        let body = json_body(payload)?;
        self.request(Method::POST, "/api/vault/keys", Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn delete_vault_key(&self, key_name: &str) -> Result<(), ClientError> {
        let path = format!("/api/vault/keys/{}", encode_path_segment(key_name));
        self.request_unit(Method::DELETE, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn list_mcp_servers(&self) -> Result<Vec<McpServerSummary>, ClientError> {
        self.request(Method::GET, "/api/mcp/servers", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn get_telemetry(&self) -> Result<TelemetrySummary, ClientError> {
        self.request(Method::GET, "/api/telemetry", None, DEFAULT_TIMEOUT)
            .await
    }

    /// api.ts `refreshTelemetryUsage`: POST with no body, result discarded.
    /// (The daemon also returns a fresh summary; call `get_telemetry` for it.)
    pub async fn refresh_telemetry_usage(&self) -> Result<(), ClientError> {
        self.request_unit(Method::POST, "/api/telemetry/refresh", None, DEFAULT_TIMEOUT)
            .await
    }
}
