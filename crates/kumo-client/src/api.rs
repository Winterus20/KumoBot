//! HTTP client mirroring apps/kumo-ui/src/lib/api.ts method by method.
//!
//! Timeout table (api.ts birebir): default 10 s; health 15 s; events 30 s;
//! provider models/test 25 s; provider login 120 s; provider install 180 s
//! (the daemon bounds an install at 150 s, so the client waits longer).
//! Bodies and paths mirror the web client, including empty-object POST
//! bodies for cancel/clear/plugin reload/approve.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use kumo_proto::{AcpPreset, HealthResponse, ProviderKind};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::config::{encode_path_segment, normalize_base_url, resolve_base_url};
use crate::error::{extract_error_message, ApiError, ClientError};

mod admin;
mod bots;
mod computer;
mod memory_events;
mod plugins;
mod policies;
mod providers;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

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

pub use computer::{
    ComputerAuditEntry, ComputerFrameBytes, FrameHeaders, FrameQuery, FrameQueryTarget,
    OverlayDecisionRequest, OverlayDecisionResponse, OverlayNarration, OverlayPendingApproval,
    OverlayStateResponse, COMPUTER_FRAME_TIMEOUT, COMPUTER_START_TIMEOUT, FRAME_TIMEOUT,
    START_TIMEOUT,
};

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
        let mut builder = self
            .http
            .request(method, self.build_url(path))
            .timeout(timeout);
        if let Some(body) = body {
            builder = builder.json(body);
        }
        #[cfg(target_arch = "wasm32")]
        web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(&format!(
            "WSDBG2 send start {}",
            path
        )));
        let response = builder.send().await?;
        #[cfg(target_arch = "wasm32")]
        web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(&format!(
            "WSDBG2 send headers {}",
            response.status()
        )));
        let status = response.status();
        let status_text = status.canonical_reason().unwrap_or_default().to_string();
        #[cfg(target_arch = "wasm32")]
        web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 body start"));
        let text = response.text().await?;
        #[cfg(target_arch = "wasm32")]
        web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(&format!(
            "WSDBG2 body done len={}",
            text.len()
        )));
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
        #[cfg(target_arch = "wasm32")]
        web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 decode start"));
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

    /// The daemon's newest persisted event id, read from the additive
    /// `event_head` field of `/api/health`. `None` when the daemon does not
    /// report it (an older daemon) — callers must then skip cursor repair
    /// instead of inventing a head. A stored resume cursor above this value
    /// names events that never existed (the store was replaced or restored
    /// and ids restarted low): trusting it silences every persisted frame,
    /// which is exactly the "answer arrived but the turn never ends" bug.
    pub async fn event_head(&self) -> Result<Option<i64>, ClientError> {
        // HealthResponse is a frozen proto DTO without the field, so the
        // probe decodes only what it needs and tolerates older daemons.
        #[derive(serde::Deserialize)]
        struct EventHeadProbe {
            #[serde(default)]
            event_head: Option<i64>,
        }
        let probe: EventHeadProbe = self
            .request(Method::GET, "/api/health", None, HEALTH_TIMEOUT)
            .await?;
        Ok(probe.event_head)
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
