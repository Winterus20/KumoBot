use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use kumo_proto::ProviderModelInfo;
use serde_json::{json, Value};
use tracing::{debug, warn};

use crate::{ExternalError, ExternalResult};

use super::command::normalize_absolute_cwd;
use super::models::extract_models_from_session_new;
use super::transport::{
    AcpClient, ACP_HANDSHAKE_TIMEOUT, ACP_PROMPT_TIMEOUT, ACP_PROTOCOL_VERSION,
};

/// Session metadata returned by ACP `session/new`.
#[derive(Debug, Clone, Default)]
pub struct AcpSessionInfo {
    pub session_id: String,
    pub models: Vec<ProviderModelInfo>,
    pub model_config_id: Option<String>,
    pub effort_config_id: Option<String>,
}

impl AcpClient {
    pub async fn initialize(&self) -> ExternalResult<Value> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": ACP_PROTOCOL_VERSION,
                "clientCapabilities": {},
                "clientInfo": {
                    "name": "KumoBot",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            }),
            ACP_HANDSHAKE_TIMEOUT,
        )
        .await
    }

    pub async fn session_new(&self, cwd: &Path) -> ExternalResult<AcpSessionInfo> {
        let abs_cwd = normalize_absolute_cwd(cwd);
        let cwd_str = abs_cwd.to_string_lossy().to_string();
        let res = self
            .request(
                "session/new",
                json!({
                    "cwd": cwd_str,
                    "mcpServers": []
                }),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await?;

        let session_id = res
            .get("sessionId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if session_id.is_empty() {
            return Err(ExternalError::ProcessFailed {
                code: None,
                message: "ACP session/new response missing sessionId".to_string(),
            });
        }

        let (models, model_config_id, effort_config_id) = extract_models_from_session_new(&res);
        Ok(AcpSessionInfo {
            session_id,
            models,
            model_config_id,
            effort_config_id,
        })
    }

    pub async fn set_config_option(
        &self,
        session_id: &str,
        config_id: &str,
        value: &str,
    ) -> ExternalResult<Value> {
        self.request(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": config_id,
                "value": value,
            }),
            ACP_HANDSHAKE_TIMEOUT,
        )
        .await
    }

    pub async fn configure_session(
        &self,
        info: &AcpSessionInfo,
        model: &str,
        effort: Option<&str>,
    ) -> Vec<String> {
        let mut warnings: Vec<String> = Vec::new();
        let model_trimmed = model.trim();
        if !model_trimmed.is_empty()
            && !model_trimmed.eq_ignore_ascii_case("auto")
            && !model_trimmed.eq_ignore_ascii_case("default")
        {
            let cfg_id = info.model_config_id.as_deref().unwrap_or("model");
            let set_cfg = self
                .set_config_option(&info.session_id, cfg_id, model_trimmed)
                .await;
            if let Err(err) = set_cfg {
                debug!(
                    acp = %self.inner.label,
                    error = %err,
                    "session/set_config_option failed; falling back to session/set_model"
                );
                if let Err(fallback_err) = self
                    .request(
                        "session/set_model",
                        json!({
                            "sessionId": info.session_id,
                            "modelId": model_trimmed,
                        }),
                        ACP_HANDSHAKE_TIMEOUT,
                    )
                    .await
                {
                    warn!(
                        acp = %self.inner.label,
                        model = %model_trimmed,
                        error = %fallback_err,
                        "ACP agent ignored model selection; continuing with session default"
                    );
                    warnings.push(format!(
                        "Model '{model_trimmed}' seçimi ACP ajanı tarafından yok sayıldı; oturum varsayılanı kullanıldı."
                    ));
                }
            }
        }

        if let Some(eff) = effort.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(cfg_id) = info.effort_config_id.as_deref() {
                if let Err(err) = self.set_config_option(&info.session_id, cfg_id, eff).await {
                    warn!(
                        acp = %self.inner.label,
                        effort = %eff,
                        error = %err,
                        "ACP agent ignored effort setting"
                    );
                    warnings.push(format!(
                        "Effort '{eff}' ayarı ACP ajanı tarafından yok sayıldı."
                    ));
                }
            }
        }
        warnings
    }

    pub async fn prompt(&self, session_id: &str, prompt_text: &str) -> ExternalResult<Value> {
        self.request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": prompt_text }]
            }),
            ACP_PROMPT_TIMEOUT,
        )
        .await
    }

    pub async fn cancel(&self, session_id: &str) {
        self.inner.cancel_notify.notify_waiters();
        let _ = self
            .notify("session/cancel", json!({ "sessionId": session_id }))
            .await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        self.terminate().await;
    }

    pub async fn terminate(&self) {
        self.inner.alive.store(false, Ordering::SeqCst);
        self.inner.cancel_notify.notify_waiters();
        let child_opt = self.inner.child.lock().ok().and_then(|mut g| g.take());
        if let Some(mut child) = child_opt {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        }
    }
}
