use anyhow::{Context, Result, bail};
use kumo_proto::{
    AcpPreset, ApprovalRequest, BotProfile, CreateBotRequest, CreateSessionRequest,
    DecideApprovalRequest, DecideApprovalResponse, EventEnvelope, HealthResponse, McpServerSummary,
    MessageDto, PluginLogEntry, PluginSummary, ProviderCatalogEntry, ProviderKind,
    ProviderModelInfo, ProviderTestRequest, ProviderTestResponse, SendMessageRequest,
    SendMessageResponse, SessionSummary, SetVaultKeyRequest, TelemetrySummary, VaultKeyEntry,
};
use reqwest::Client;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CancelSessionResponse {
    pub session_id: String,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DeleteVaultKeyResponse {
    pub key_name: String,
    pub deleted: bool,
}

#[derive(Debug, Clone)]
pub struct KumoHttpClient {
    base_url: String,
    http: Client,
}

impl KumoHttpClient {
    pub fn new(base_url: &str) -> Result<Self> {
        let normalized = normalize_base_url(base_url);
        let http = Client::builder()
            .build()
            .context("failed to build HTTP client")?;
        Ok(Self {
            base_url: normalized,
            http,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{}", self.base_url, path)
        } else {
            format!("{}/{}", self.base_url, path)
        }
    }

    async fn parse_response<T: DeserializeOwned>(&self, resp: reqwest::Response) -> Result<T> {
        let status = resp.status();
        let text = resp.text().await.context("failed to read response body")?;
        if !status.is_success() {
            if let Ok(err_json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(msg) = err_json.get("error").and_then(|v| v.as_str()) {
                    bail!("HTTP {}: {}", status.as_u16(), msg);
                }
            }
            bail!("HTTP {}: {}", status.as_u16(), text);
        }
        serde_json::from_str(&text)
            .with_context(|| format!("failed to decode JSON response: {text}"))
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let resp = self
            .http
            .get(self.url(path))
            .send()
            .await
            .with_context(|| format!("GET {} failed", self.url(path)))?;
        self.parse_response(resp).await
    }

    async fn post_json<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let resp = self
            .http
            .post(self.url(path))
            .json(body)
            .send()
            .await
            .with_context(|| format!("POST {} failed", self.url(path)))?;
        self.parse_response(resp).await
    }

    async fn delete_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let resp = self
            .http
            .delete(self.url(path))
            .send()
            .await
            .with_context(|| format!("DELETE {} failed", self.url(path)))?;
        self.parse_response(resp).await
    }

    pub async fn health(&self) -> Result<HealthResponse> {
        self.get_json("/api/health").await
    }

    pub async fn telemetry(&self) -> Result<TelemetrySummary> {
        self.get_json("/api/telemetry").await
    }

    pub async fn list_bots(&self) -> Result<Vec<BotProfile>> {
        self.get_json("/api/bots").await
    }

    pub async fn create_bot(&self, req: &CreateBotRequest) -> Result<BotProfile> {
        self.post_json("/api/bots", req).await
    }

    pub async fn set_primary_bot(&self, bot_id: &str) -> Result<BotProfile> {
        self.post_json(&format!("/api/bots/{bot_id}/primary"), &serde_json::json!({}))
            .await
    }

    pub async fn list_sessions(&self) -> Result<Vec<SessionSummary>> {
        self.get_json("/api/sessions").await
    }

    pub async fn create_session(&self, req: &CreateSessionRequest) -> Result<SessionSummary> {
        self.post_json("/api/sessions", req).await
    }

    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<MessageDto>> {
        self.get_json(&format!("/api/sessions/{session_id}/messages"))
            .await
    }

    pub async fn send_message(
        &self,
        session_id: &str,
        req: &SendMessageRequest,
    ) -> Result<SendMessageResponse> {
        self.post_json(&format!("/api/sessions/{session_id}/messages"), req)
            .await
    }

    pub async fn cancel_session(&self, session_id: &str) -> Result<CancelSessionResponse> {
        self.post_json(
            &format!("/api/sessions/{session_id}/cancel"),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn list_events(&self, since: i64) -> Result<Vec<EventEnvelope>> {
        self.get_json(&format!("/api/events?since={since}")).await
    }

    pub async fn list_approvals(&self, status: Option<&str>) -> Result<Vec<ApprovalRequest>> {
        match status {
            Some(s) => self.get_json(&format!("/api/approvals?status={s}")).await,
            None => self.get_json("/api/approvals").await,
        }
    }

    pub async fn decide_approval(
        &self,
        approval_id: &str,
        req: &DecideApprovalRequest,
    ) -> Result<DecideApprovalResponse> {
        self.post_json(&format!("/api/approvals/{approval_id}/decide"), req)
            .await
    }

    pub async fn list_plugins(&self) -> Result<Vec<PluginSummary>> {
        self.get_json("/api/plugins").await
    }

    pub async fn reload_plugin(&self, plugin_id: &str) -> Result<PluginSummary> {
        self.post_json(
            &format!("/api/plugins/{plugin_id}/reload"),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn approve_plugin(&self, plugin_id: &str) -> Result<PluginSummary> {
        self.post_json(
            &format!("/api/plugins/{plugin_id}/approve"),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn list_plugin_logs(&self, plugin_id: Option<&str>) -> Result<Vec<PluginLogEntry>> {
        match plugin_id {
            Some(id) => self.get_json(&format!("/api/plugins/logs?plugin_id={id}")).await,
            None => self.get_json("/api/plugins/logs").await,
        }
    }

    pub async fn list_vault_keys(&self) -> Result<Vec<VaultKeyEntry>> {
        self.get_json("/api/vault/keys").await
    }

    pub async fn set_vault_key(&self, req: &SetVaultKeyRequest) -> Result<VaultKeyEntry> {
        self.post_json("/api/vault/keys", req).await
    }

    pub async fn delete_vault_key(&self, key_name: &str) -> Result<DeleteVaultKeyResponse> {
        self.delete_json(&format!("/api/vault/keys/{key_name}")).await
    }

    pub async fn list_mcp_servers(&self) -> Result<Vec<McpServerSummary>> {
        self.get_json("/api/mcp/servers").await
    }

    pub async fn list_providers(&self) -> Result<Vec<ProviderCatalogEntry>> {
        self.get_json("/api/providers").await
    }

    pub async fn list_provider_models(
        &self,
        provider: ProviderKind,
        acp_preset: Option<AcpPreset>,
        base_url: Option<&str>,
    ) -> Result<Vec<ProviderModelInfo>> {
        let mut qs = vec![format!(
            "provider={}",
            serde_json::to_value(provider)?
                .as_str()
                .unwrap_or("open_ai_compat")
        )];
        if let Some(p) = acp_preset {
            if let Some(s) = serde_json::to_value(p)?.as_str() {
                qs.push(format!("acp_preset={s}"));
            }
        }
        if let Some(url) = base_url.filter(|u| !u.trim().is_empty()) {
            qs.push(format!("base_url={url}"));
        }
        self.get_json(&format!("/api/providers/models?{}", qs.join("&")))
            .await
    }

    pub async fn test_provider(&self, req: &ProviderTestRequest) -> Result<ProviderTestResponse> {
        self.post_json("/api/providers/test", req).await
    }
}

pub fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        "http://127.0.0.1:8787".to_string()
    } else {
        trimmed.to_string()
    }
}
