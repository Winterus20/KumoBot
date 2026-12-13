use serde::Deserialize;

use super::*;
use kumo_proto::{McpServerSummary, SetVaultKeyRequest, TelemetrySummary, VaultKeyEntry};

/// Mirror of the daemon's `DELETE /api/vault/keys/{name}` response
/// (`deleted` is false when no key matched, so callers must not treat
/// a 200 alone as a successful deletion).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DeleteVaultKeyResponse {
    pub key_name: String,
    #[serde(default)]
    pub deleted: bool,
}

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
        self.request(
            Method::POST,
            "/api/vault/keys",
            Some(&body),
            DEFAULT_TIMEOUT,
        )
        .await
    }

    pub async fn delete_vault_key(
        &self,
        key_name: &str,
    ) -> Result<DeleteVaultKeyResponse, ClientError> {
        let path = format!("/api/vault/keys/{}", encode_path_segment(key_name));
        self.request(Method::DELETE, &path, None, DEFAULT_TIMEOUT)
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
        self.request_unit(
            Method::POST,
            "/api/telemetry/refresh",
            None,
            DEFAULT_TIMEOUT,
        )
        .await
    }
}
