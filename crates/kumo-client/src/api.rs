//! HTTP client mirroring apps/kumo-ui/src/lib/api.ts method by method.
//!
//! Timeout table (api.ts birebir): default 10 s; health 15 s; events 30 s;
//! provider models/test 25 s; provider login 120 s; provider install 180 s
//! (the daemon bounds an install at 150 s, so the client waits longer).
//! Bodies and paths mirror the web client, including empty-object POST
//! bodies for cancel/clear/plugin reload/approve.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use kumo_proto::{
    AcpPreset, ApprovalRequest, ArchivedBotSummary, AttachmentDto, BotProfile, ClearChatResponse,
    CreateBotRequest, DecideApprovalRequest, DecideApprovalResponse, DeleteArchivedResponse,
    DeleteBotRequest, DeleteBotResponse, EventEnvelope,
    HealthResponse, McpServerSummary, MemoryItemDto, MessageDto, PluginSummary,
    ProviderCatalogEntry, ProviderInstallAction, ProviderInstallRequest, ProviderInstallResponse,
    ProviderKind, ProviderLoginRequest, ProviderLoginResponse, ProviderModelInfo,
    ProviderTestRequest, ProviderTestResponse, SendMessageRequest, SendMessageResponse,
    SetVaultKeyRequest, TelemetrySummary, UiActionRequest, UiActionResponse, UiPanel,
    UpdateBotRequest, UpdateMemoryPinRequest, VaultKeyEntry,
};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::config::{encode_path_segment, normalize_base_url, resolve_base_url};
use crate::error::{extract_error_message, ApiError, ClientError};

/// Default per-request timeout (api.ts `request` default).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// `GET /api/health` timeout.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(15);
/// `GET /api/events` (polling fallback) timeout.
pub const EVENTS_TIMEOUT: Duration = Duration::from_secs(30);
/// `GET /api/providers/models` timeout.
pub const PROVIDER_MODELS_TIMEOUT: Duration = Duration::from_secs(25);
/// `POST /api/providers/test` timeout.
pub const PROVIDER_TEST_TIMEOUT: Duration = Duration::from_secs(25);
/// `POST /api/providers/login` timeout.
pub const PROVIDER_LOGIN_TIMEOUT: Duration = Duration::from_secs(120);
/// `POST /api/providers/install` timeout (daemon bounds installs at 150 s).
pub const PROVIDER_INSTALL_TIMEOUT: Duration = Duration::from_secs(180);

/// Response of `POST /api/bots/{id}/cancel` (api.ts `CancelBotResponse`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CancelBotResponse {
    #[serde(default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub cancelled: Option<bool>,
}

/// Options for `list_messages` (api.ts `listMessages` opts).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListMessagesOptions {
    pub limit: Option<u32>,
    pub before: Option<String>,
}

/// Query parameters for `list_provider_models` (api.ts `listProviderModels`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderModelsQuery {
    pub provider: ProviderKind,
    pub acp_preset: Option<AcpPreset>,
    pub base_url: Option<String>,
    pub bot_id: Option<String>,
    pub model: Option<String>,
}

impl ProviderModelsQuery {
    pub fn new(provider: ProviderKind) -> Self {
        Self {
            provider,
            acp_preset: None,
            base_url: None,
            bot_id: None,
            model: None,
        }
    }
}

/// Percent-encodes a file name for the `x-upload-filename` header (the
/// header value must stay ASCII; UTF-8 bytes outside the unreserved set
/// become `%XX`).
fn percent_encode_filename(filename: &str) -> String {
    let mut out = String::with_capacity(filename.len());
    for byte in filename.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn enum_wire<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn build_query(params: &[(String, String)]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let mut query = String::from("?");
    for (index, (key, value)) in params.iter().enumerate() {
        if index > 0 {
            query.push('&');
        }
        query.push_str(&encode_path_segment(key));
        query.push('=');
        query.push_str(&encode_path_segment(value));
    }
    query
}

fn trimmed_non_empty(value: &Option<String>) -> Option<String> {
    value
        .as_ref()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Typed HTTP client for the kumod `/api` surface.
/// Cheap to share across UI tasks (reqwest client and base URL lock are
/// shared, matching api.ts `setBaseUrl` mutation).
#[derive(Clone)]
pub struct KumoApiClient {
    http: reqwest::Client,
    // Arc so the derived Clone shares one lock, keeping setBaseUrl
    // mutations visible to every cloned handle (api.ts mutation parity).
    base_url: Arc<RwLock<String>>,
}

impl std::fmt::Debug for KumoApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KumoApiClient")
            .field("base_url", &self.base_url())
            .finish_non_exhaustive()
    }
}

impl KumoApiClient {
    /// Creates a client for `base_url` (normalized; empty resolves to the
    /// local daemon default, see [`crate::config::resolve_base_url`]).
    pub fn new(base_url: impl AsRef<str>) -> Self {
        Self::with_http_client(base_url, reqwest::Client::new())
    }

    /// Creates a client with a caller-provided reqwest client (custom TLS,
    /// proxies, test transports).
    pub fn with_http_client(base_url: impl AsRef<str>, http: reqwest::Client) -> Self {
        Self {
            http,
            base_url: Arc::new(RwLock::new(resolve_base_url(base_url.as_ref()))),
        }
    }

    /// Replaces the base URL (api.ts `setBaseUrl`), normalized and resolved.
    pub fn set_base_url(&self, base_url: impl AsRef<str>) {
        let resolved = resolve_base_url(base_url.as_ref());
        if let Ok(mut guard) = self.base_url.write() {
            *guard = resolved;
        }
    }

    /// The resolved base URL this client talks to.
    pub fn base_url(&self) -> String {
        self.base_url
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_else(|_| resolve_base_url(""))
    }

    fn build_url(&self, path: &str) -> String {
        let clean = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        format!("{}{clean}", normalize_base_url(&self.base_url()))
    }

    async fn send_raw(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Duration,
    ) -> Result<(u16, String), ClientError> {
        let mut builder = self.http.request(method, self.build_url(path)).timeout(timeout);
        if let Some(body) = body {
            builder = builder.json(body);
        }
        #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(&format!("WSDBG2 send start {}", path)));
        let response = builder.send().await?;
        #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(&format!("WSDBG2 send headers {}", response.status())));
        let status = response.status();
        let status_text = status.canonical_reason().unwrap_or_default().to_string();
        #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 body start"));
        let text = response.text().await?;
        #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(&format!("WSDBG2 body done len={}", text.len())));
        if !status.is_success() {
            return Err(ClientError::Http(ApiError::new(
                status.as_u16(),
                extract_error_message(status.as_u16(), &status_text, &text),
                text,
            )));
        }
        Ok((status.as_u16(), text))
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Duration,
    ) -> Result<T, ClientError> {
        let (status, text) = self.send_raw(method, path, body, timeout).await?;
        if text.is_empty() {
            // api.ts returns undefined for an empty 2xx body; typed callers
            // only hit this on void endpoints (routed via request_unit).
            return serde_json::from_str::<T>("null").map_err(|source| ClientError::Decode {
                status,
                body_text: text.clone(),
                source,
            });
        }
        #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 decode start"));
        serde_json::from_str(&text).map_err(|source| ClientError::Decode {
            status,
            body_text: text,
            source,
        })
    }

    async fn request_unit(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Duration,
    ) -> Result<(), ClientError> {
        // Body discarded like the web client's Promise<void> methods.
        let _ = self.send_raw(method, path, body, timeout).await?;
        Ok(())
    }

    fn bot_path(bot_id: &str, suffix: &str) -> String {
        format!("/api/bots/{}{suffix}", encode_path_segment(bot_id))
    }

    pub async fn get_health(&self) -> Result<HealthResponse, ClientError> {
        self.request(Method::GET, "/api/health", None, HEALTH_TIMEOUT)
            .await
    }

    pub async fn list_bots(&self) -> Result<Vec<BotProfile>, ClientError> {
        self.request(Method::GET, "/api/bots", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn create_bot(
        &self,
        payload: &CreateBotRequest,
    ) -> Result<BotProfile, ClientError> {
        let body = json_body(payload)?;
        self.request(Method::POST, "/api/bots", Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn update_bot(
        &self,
        bot_id: &str,
        payload: &UpdateBotRequest,
    ) -> Result<BotProfile, ClientError> {
        let body = json_body(payload)?;
        let path = Self::bot_path(bot_id, "");
        self.request(Method::PATCH, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn delete_bot(
        &self,
        bot_id: &str,
        req: &DeleteBotRequest,
    ) -> Result<DeleteBotResponse, ClientError> {
        let body = json_body(req)?;
        let path = Self::bot_path(bot_id, "/delete");
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn list_archived_bots(&self) -> Result<Vec<ArchivedBotSummary>, ClientError> {
        self.request(Method::GET, "/api/bots/archived", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn delete_archived_bot(
        &self,
        bot_id: &str,
    ) -> Result<DeleteBotResponse, ClientError> {
        let path = format!(
            "/api/bots/archived/{}",
            encode_path_segment(bot_id)
        );
        self.request(Method::DELETE, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn list_messages(
        &self,
        bot_id: &str,
        opts: &ListMessagesOptions,
    ) -> Result<Vec<MessageDto>, ClientError> {
        let mut params: Vec<(String, String)> = Vec::new();
        if let Some(limit) = opts.limit {
            params.push(("limit".to_string(), limit.to_string()));
        }
        if let Some(before) = opts.before.as_ref().filter(|v| !v.is_empty()) {
            params.push(("before".to_string(), before.clone()));
        }
        let path = format!("{}{}", Self::bot_path(bot_id, "/messages"), build_query(&params));
        self.request(Method::GET, &path, None, DEFAULT_TIMEOUT).await
    }

    pub async fn send_message(
        &self,
        bot_id: &str,
        payload: &SendMessageRequest,
    ) -> Result<SendMessageResponse, ClientError> {
        let body = json_body(payload)?;
        let path = Self::bot_path(bot_id, "/messages");
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    /// Uploads one file's bytes to `POST /api/uploads`; the daemon streams
    /// them to disk and returns the unbound attachment, whose id a later
    /// `send_message` binds to the user message. No timeout: the file may
    /// be arbitrarily large (local daemon, streamed end to end).
    pub async fn upload_file(
        &self,
        filename: &str,
        content_type: Option<&str>,
        bytes: Vec<u8>,
    ) -> Result<AttachmentDto, ClientError> {
        let builder = self
            .http
            .request(Method::POST, self.build_url("/api/uploads"))
            .timeout(Duration::from_secs(24 * 60 * 60))
            .header("x-upload-filename", percent_encode_filename(filename))
            .header(
                "content-type",
                content_type.unwrap_or("application/octet-stream"),
            )
            .body(bytes);
        let response = builder.send().await?;
        let status = response.status();
        let status_text = status.canonical_reason().unwrap_or_default().to_string();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(ClientError::Http(ApiError::new(
                status.as_u16(),
                extract_error_message(status.as_u16(), &status_text, &text),
                text,
            )));
        }
        serde_json::from_str(&text).map_err(|source| ClientError::Decode {
            status: status.as_u16(),
            body_text: text,
            source,
        })
    }

    pub async fn cancel_bot(&self, bot_id: &str) -> Result<CancelBotResponse, ClientError> {
        let path = Self::bot_path(bot_id, "/cancel");
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn clear_bot_chat(
        &self,
        bot_id: &str,
    ) -> Result<ClearChatResponse, ClientError> {
        let path = Self::bot_path(bot_id, "/clear");
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn delete_archived_messages(
        &self,
        bot_id: &str,
    ) -> Result<DeleteArchivedResponse, ClientError> {
        let path = Self::bot_path(bot_id, "/archived-messages");
        self.request(Method::DELETE, &path, None, DEFAULT_TIMEOUT).await
    }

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

    pub async fn list_plugins(&self) -> Result<Vec<PluginSummary>, ClientError> {
        self.request(Method::GET, "/api/plugins", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn reload_plugin(
        &self,
        plugin_id: &str,
    ) -> Result<PluginSummary, ClientError> {
        let path = format!("/api/plugins/{}/reload", encode_path_segment(plugin_id));
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn approve_plugin(
        &self,
        plugin_id: &str,
    ) -> Result<PluginSummary, ClientError> {
        let path = format!("/api/plugins/{}/approve", encode_path_segment(plugin_id));
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn list_ui_panels(&self) -> Result<Vec<UiPanel>, ClientError> {
        self.request(Method::GET, "/api/ui/panels", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn dispatch_ui_action(
        &self,
        panel_id: &str,
        payload: &UiActionRequest,
    ) -> Result<UiActionResponse, ClientError> {
        let body = json_body(payload)?;
        let path = format!(
            "/api/ui/panels/{}/action",
            encode_path_segment(panel_id)
        );
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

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

    pub async fn list_providers(&self) -> Result<Vec<ProviderCatalogEntry>, ClientError> {
        self.request(Method::GET, "/api/providers", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn provider_login(
        &self,
        payload: &ProviderLoginRequest,
    ) -> Result<ProviderLoginResponse, ClientError> {
        let body = json_body(payload)?;
        self.request(
            Method::POST,
            "/api/providers/login",
            Some(&body),
            PROVIDER_LOGIN_TIMEOUT,
        )
        .await
    }

    pub async fn install_provider(
        &self,
        rail_id: &str,
        action: ProviderInstallAction,
    ) -> Result<ProviderInstallResponse, ClientError> {
        let payload = ProviderInstallRequest {
            rail_id: rail_id.to_string(),
            action,
        };
        let body = json_body(&payload)?;
        self.request(
            Method::POST,
            "/api/providers/install",
            Some(&body),
            PROVIDER_INSTALL_TIMEOUT,
        )
        .await
    }

    pub async fn list_provider_models(
        &self,
        query: &ProviderModelsQuery,
    ) -> Result<Vec<ProviderModelInfo>, ClientError> {
        let mut params: Vec<(String, String)> =
            vec![("provider".to_string(), enum_wire(&query.provider))];
        if let Some(preset) = &query.acp_preset {
            params.push(("acp_preset".to_string(), enum_wire(preset)));
        }
        if let Some(base_url) = trimmed_non_empty(&query.base_url) {
            params.push(("base_url".to_string(), base_url));
        }
        if let Some(bot_id) = trimmed_non_empty(&query.bot_id) {
            params.push(("bot_id".to_string(), bot_id));
        }
        if let Some(model) = trimmed_non_empty(&query.model) {
            params.push(("model".to_string(), model));
        }
        let path = format!("/api/providers/models{}", build_query(&params));
        self.request(Method::GET, &path, None, PROVIDER_MODELS_TIMEOUT)
            .await
    }

    pub async fn test_provider(
        &self,
        payload: &ProviderTestRequest,
    ) -> Result<ProviderTestResponse, ClientError> {
        let body = json_body(payload)?;
        self.request(
            Method::POST,
            "/api/providers/test",
            Some(&body),
            PROVIDER_TEST_TIMEOUT,
        )
        .await
    }
}

fn json_body<T: Serialize>(payload: &T) -> Result<serde_json::Value, ClientError> {
    serde_json::to_value(payload).map_err(|source| ClientError::Decode {
        status: 0,
        body_text: String::new(),
        source,
    })
}

fn empty_object() -> serde_json::Value {
    serde_json::json!({})
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serves exactly one canned HTTP response and captures the raw request.
    async fn serve_once(
        status_line: &str,
        body: &str,
    ) -> (String, Arc<Mutex<String>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let captured = Arc::new(Mutex::new(String::new()));
        let captured_writer = Arc::clone(&captured);
        let status_line = status_line.to_string();
        let body = body.to_string();
        let handle = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let request = read_http_request(&mut stream).await;
                if let Ok(mut slot) = captured_writer.lock() {
                    *slot = request;
                }
                let response = format!(
                    "HTTP/1.1 {status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        (format!("http://127.0.0.1:{port}"), captured, handle)
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(header_end) = text.find("\r\n\r\n") {
                        let headers = &text[..header_end];
                        let content_length = headers
                            .lines()
                            .find_map(|line| {
                                let lower = line.to_ascii_lowercase();
                                lower
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if text.len() >= header_end + 4 + content_length {
                            break;
                        }
                    }
                }
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    }

    fn request_line(captured: &Arc<Mutex<String>>) -> String {
        captured
            .lock()
            .unwrap()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn timeout_table_matches_api_ts() {
        assert_eq!(DEFAULT_TIMEOUT, Duration::from_secs(10));
        assert_eq!(HEALTH_TIMEOUT, Duration::from_secs(15));
        assert_eq!(EVENTS_TIMEOUT, Duration::from_secs(30));
        assert_eq!(PROVIDER_MODELS_TIMEOUT, Duration::from_secs(25));
        assert_eq!(PROVIDER_TEST_TIMEOUT, Duration::from_secs(25));
        assert_eq!(PROVIDER_LOGIN_TIMEOUT, Duration::from_secs(120));
        assert_eq!(PROVIDER_INSTALL_TIMEOUT, Duration::from_secs(180));
    }

    #[tokio::test]
    async fn mock_server_list_bots_parses_array() {
        let body = r#"[{"id":"b1","name":"Kumo","role":"primary","provider":"anthropic","model":"m","base_url":null,"provider_config":null,"system_prompt":"s","is_primary":true,"enabled_plugins":[],"max_delegation_depth":3,"appearance":{},"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}]"#;
        let (base, captured, handle) = serve_once("200 OK", body).await;
        let client = KumoApiClient::new(&base);
        let bots = client.list_bots().await.unwrap();
        handle.await.unwrap();
        assert_eq!(request_line(&captured), "GET /api/bots HTTP/1.1");
        assert_eq!(bots.len(), 1);
        assert_eq!(bots[0].id, "b1");
    }

    #[tokio::test]
    async fn mock_server_error_body_maps_to_api_error() {
        let body = r#"{"error":"bot 'nope' not found"}"#;
        let (base, _captured, handle) =
            serve_once("404 Not Found", body).await;
        let client = KumoApiClient::new(&base);
        let err = client.list_memories("nope").await.unwrap_err();
        handle.await.unwrap();
        match err {
            ClientError::Http(api_err) => {
                assert_eq!(api_err.status, 404);
                // TS falls back Parsed.error ?? Parsed.message ?? text.
                assert_eq!(api_err.message, "bot 'nope' not found");
                assert_eq!(api_err.body_text, body);
            }
            other => panic!("expected Http error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn mock_server_plain_text_error_kept_verbatim() {
        let (base, _captured, handle) = serve_once("500 Internal Server Error", "boom").await;
        let client = KumoApiClient::new(&base);
        let err = client.get_health().await.unwrap_err();
        handle.await.unwrap();
        match err {
            ClientError::Http(api_err) => {
                assert_eq!(api_err.status, 500);
                assert_eq!(api_err.message, "boom");
            }
            other => panic!("expected Http error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn mock_server_send_message_encodes_bot_id_in_path() {
        let body = r#"{"bot_id":"bot 1/x","user_message_id":"u1","turn_id":"t1","accepted":true}"#;
        let (base, captured, handle) = serve_once("200 OK", body).await;
        let client = KumoApiClient::new(&base);
        let ack = client
            .send_message("bot 1/x", &SendMessageRequest { content: "hi".to_string(), attachment_ids: Vec::new() })
            .await
            .unwrap();
        handle.await.unwrap();
        assert!(ack.accepted);
        assert_eq!(
            request_line(&captured),
            "POST /api/bots/bot%201%2Fx/messages HTTP/1.1"
        );
    }

    #[tokio::test]
    async fn mock_server_provider_models_query_encoding() {
        let (base, captured, handle) = serve_once("200 OK", "[]").await;
        let client = KumoApiClient::new(&base);
        let query = ProviderModelsQuery {
            provider: ProviderKind::Anthropic,
            acp_preset: None,
            base_url: Some(" https://gw.example/v1 ".to_string()),
            bot_id: Some("  ".to_string()),
            model: None,
        };
        let models = client.list_provider_models(&query).await.unwrap();
        handle.await.unwrap();
        assert!(models.is_empty());
        let line = request_line(&captured);
        assert!(line.contains("/api/providers/models?provider=anthropic"), "{line}");
        // base_url is trimmed (api.ts) then percent-encoded.
        assert!(line.contains("base_url=https%3A%2F%2Fgw.example%2Fv1"), "{line}");
        assert!(!line.contains("bot_id="), "{line}");
    }

    #[tokio::test]
    async fn mock_server_delete_vault_key_is_unit_with_delete_method() {
        let (base, captured, handle) = serve_once("200 OK", "{}").await;
        let client = KumoApiClient::new(&base);
        client.delete_vault_key("my/key").await.unwrap();
        handle.await.unwrap();
        assert_eq!(
            request_line(&captured),
            "DELETE /api/vault/keys/my%2Fkey HTTP/1.1"
        );
    }

    #[tokio::test]
    async fn mock_server_undecodable_success_body_is_decode_error() {
        let (base, _captured, handle) = serve_once("200 OK", "not-json").await;
        let client = KumoApiClient::new(&base);
        let err = client.list_bots().await.unwrap_err();
        handle.await.unwrap();
        match err {
            ClientError::Decode { status, body_text, .. } => {
                assert_eq!(status, 200);
                assert_eq!(body_text, "not-json");
            }
            other => panic!("expected Decode error, got {other:?}"),
        }
    }
}
