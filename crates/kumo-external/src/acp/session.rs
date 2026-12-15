use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use kumo_proto::ProviderModelInfo;
use serde_json::{json, Map, Value};
use tracing::{debug, warn};

use crate::{ExternalError, ExternalResult};

use super::command::normalize_absolute_cwd;
use super::models::extract_models_from_session_new;
use super::transport::{
    AcpClient, ACP_HANDSHAKE_TIMEOUT, ACP_PROMPT_TIMEOUT, ACP_PROTOCOL_VERSION,
};

/// Parsed initialize response: negotiated version, advertised agent
/// capabilities, session capabilities (load/resume/close gates),
/// authentication methods, and the raw result object.
#[derive(Debug, Clone, Default)]
pub struct InitializeInfo {
    pub protocol_version: u64,
    pub agent_capabilities: Value,
    /// `agentCapabilities.sessionCapabilities` verbatim. A capability is
    /// advertised when its key is present and non-null: the schema's `{}`
    /// means supported, omitted/`null` means unsupported.
    pub session_capabilities: Value,
    pub auth_methods: Vec<Value>,
    pub raw: Value,
}

impl InitializeInfo {
    /// ACP v1 gates `session/load` on the top-level `loadSession` boolean
    /// (`sessionCapabilities` does not carry it yet; the schema notes the
    /// two will be unified in a future version).
    pub fn supports_load_session(&self) -> bool {
        self.agent_capabilities
            .get("loadSession")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// `sessionCapabilities.resume` advertised (present object, not null).
    /// `session/resume` re-attaches a session without replaying history.
    pub fn supports_session_resume(&self) -> bool {
        self.session_capability("resume")
    }

    /// `sessionCapabilities.close` advertised (present object, not null).
    /// Calling `session/close` without it is a protocol violation.
    pub fn supports_session_close(&self) -> bool {
        self.session_capability("close")
    }

    fn session_capability(&self, name: &str) -> bool {
        self.session_capabilities
            .get(name)
            .is_some_and(|value| !value.is_null())
    }
}

/// Operating modes advertised by the agent for one session.
#[derive(Debug, Clone, Default)]
pub struct AcpModeInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

/// Parameters shared by session/new, session/load, session/resume, session/fork.
#[derive(Debug, Clone, Default)]
pub struct SessionNewParams {
    pub cwd: PathBuf,
    pub mcp_servers: Vec<Value>,
    pub additional_directories: Vec<PathBuf>,
}

impl SessionNewParams {
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            mcp_servers: Vec::new(),
            additional_directories: Vec::new(),
        }
    }

    /// Build lifecycle params. additionalDirectories is sent only when
    /// non-empty, per the rule that it must be omitted otherwise.
    fn lifecycle_params(&self, session_id: Option<&str>) -> Value {
        let mut obj = Map::new();
        if let Some(id) = session_id {
            obj.insert("sessionId".to_string(), Value::String(id.to_string()));
        }
        obj.insert(
            "cwd".to_string(),
            Value::String(
                normalize_absolute_cwd(&self.cwd)
                    .to_string_lossy()
                    .to_string(),
            ),
        );
        if !self.additional_directories.is_empty() {
            let dirs: Vec<Value> = self
                .additional_directories
                .iter()
                .map(|d| Value::String(normalize_absolute_cwd(d).to_string_lossy().to_string()))
                .collect();
            obj.insert("additionalDirectories".to_string(), Value::Array(dirs));
        }
        obj.insert("mcpServers".to_string(), json!(self.mcp_servers));
        Value::Object(obj)
    }
}

/// Session metadata returned by session/new and lifecycle peers.
#[derive(Debug, Clone, Default)]
pub struct AcpSessionInfo {
    pub session_id: String,
    pub models: Vec<ProviderModelInfo>,
    pub model_config_id: Option<String>,
    pub effort_config_id: Option<String>,
    pub current_mode_id: Option<String>,
    pub modes: Vec<AcpModeInfo>,
}

/// Outcome of a session/prompt turn.
#[derive(Debug, Clone, Default)]
pub struct PromptOutcome {
    pub stop_reason: Option<String>,
    pub usage: Option<Value>,
}

impl PromptOutcome {
    /// True when the agent finished the turn normally (`end_turn`).
    pub fn is_end_turn(&self) -> bool {
        self.stop_reason.as_deref() == Some("end_turn")
    }

    /// True when the turn ended because it was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.stop_reason.as_deref() == Some("cancelled")
    }
}

pub(super) fn parse_initialize_info(res: Value) -> InitializeInfo {
    let protocol_version = res
        .get("protocolVersion")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let agent_capabilities = res
        .get("agentCapabilities")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let session_capabilities = agent_capabilities
        .get("sessionCapabilities")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let auth_methods = res
        .get("authMethods")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    InitializeInfo {
        protocol_version,
        agent_capabilities,
        session_capabilities,
        auth_methods,
        raw: res,
    }
}

/// Method id of an advertised auth method the client should drive via the
/// `authenticate` request, if any. Terminal-type methods are excluded: they
/// run an interactive login command through the client's terminal capability
/// (`auth.terminal`) and must never be sent to `authenticate`. Methods with
/// no `type` predate the typed variants and are agent-type by default.
pub(super) fn authenticatable_auth_method_id(method: &Value) -> Option<String> {
    let method_type = method.get("type").and_then(|v| v.as_str()).map(str::trim);
    if matches!(method_type, Some(t) if t.eq_ignore_ascii_case("terminal")) {
        return None;
    }
    method
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_mode_item(item: &Value) -> Option<AcpModeInfo> {
    let id = item
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let name = item
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| id.clone());
    let description = item
        .get("description")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(AcpModeInfo {
        id,
        name,
        description,
    })
}

/// Extract (current_mode_id, available_modes). Supports the canonical
/// modes object, a bare modes array, and top-level availableModes.
pub(super) fn extract_modes(res: &Value) -> (Option<String>, Vec<AcpModeInfo>) {
    let mut current_mode_id: Option<String> = res
        .get("currentModeId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut modes: Vec<AcpModeInfo> = Vec::new();
    fn parse_array(arr: &[Value], out: &mut Vec<AcpModeInfo>) {
        for item in arr {
            if let Some(mode) = parse_mode_item(item) {
                out.push(mode);
            }
        }
    }
    if let Some(modes_val) = res.get("modes") {
        if let Some(obj) = modes_val.as_object() {
            if let Some(cur) = obj
                .get("currentModeId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                current_mode_id = Some(cur.to_string());
            }
            if let Some(arr) = obj.get("availableModes").and_then(|v| v.as_array()) {
                parse_array(arr, &mut modes);
            }
        } else if let Some(arr) = modes_val.as_array() {
            parse_array(arr, &mut modes);
        }
    }
    if modes.is_empty() {
        if let Some(arr) = res.get("availableModes").and_then(|v| v.as_array()) {
            parse_array(arr, &mut modes);
        }
    }
    (current_mode_id, modes)
}

pub(super) fn parse_prompt_outcome(res: &Value) -> PromptOutcome {
    let stop_reason = res
        .get("stopReason")
        .or_else(|| res.get("stop_reason"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let usage = res.get("usage").filter(|v| !v.is_null()).cloned();
    PromptOutcome { stop_reason, usage }
}

/// Build AcpSessionInfo from a lifecycle response. fallback_id is used
/// when the response omits sessionId (session/load, session/resume).
pub(super) fn parse_session_info(res: &Value, fallback_id: &str) -> ExternalResult<AcpSessionInfo> {
    let session_id = res
        .get("sessionId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| fallback_id.to_string());
    if session_id.is_empty() {
        return Err(ExternalError::ProcessFailed {
            code: None,
            message: "ACP session response missing sessionId".to_string(),
        });
    }
    let (models, model_config_id, effort_config_id) = extract_models_from_session_new(res);
    let (current_mode_id, modes) = extract_modes(res);
    Ok(AcpSessionInfo {
        session_id,
        models,
        model_config_id,
        effort_config_id,
        current_mode_id,
        modes,
    })
}

fn is_unknown_session_error(err: &ExternalError) -> bool {
    err.to_string().contains("jsonrpc(-32002)")
}

impl AcpClient {
    pub async fn initialize(&self) -> ExternalResult<InitializeInfo> {
        // Capability shapes follow the official initialization schema:
        // elicitation.form, plan, session.compaction, session.notices are {} objects.
        let res = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": ACP_PROTOCOL_VERSION,
                    "clientCapabilities": {
                        "fs": { "readTextFile": true, "writeTextFile": true },
                        "terminal": true,
                        "auth": { "terminal": true },
                        "elicitation": { "form": {} },
                        "plan": {},
                        "session": { "compaction": {}, "notices": {} }
                    },
                    "clientInfo": { "name": "KumoBot", "version": env!("CARGO_PKG_VERSION") }
                }),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await?;
        let info = parse_initialize_info(res);
        // Authenticate before any session/prompt traffic: callers drop the
        // returned InitializeInfo, so the dead `authenticate` seam must be
        // driven from inside this handshake, not by each call site.
        self.authenticate_advertised_methods(&info).await;
        Ok(info)
    }

    pub async fn session_new(&self, params: &SessionNewParams) -> ExternalResult<AcpSessionInfo> {
        let res = self
            .request(
                "session/new",
                params.lifecycle_params(None),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await?;
        let info = parse_session_info(&res, "")?;
        self.set_active_session(Some(info.session_id.clone()));
        Ok(info)
    }

    /// Load an existing session, replaying history via session/update.
    pub async fn session_load(
        &self,
        session_id: &str,
        params: &SessionNewParams,
    ) -> ExternalResult<AcpSessionInfo> {
        let res = self
            .request(
                "session/load",
                params.lifecycle_params(Some(session_id)),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await?;
        let info = parse_session_info(&res, session_id)?;
        self.set_active_session(Some(info.session_id.clone()));
        Ok(info)
    }

    /// Resume an existing session without replaying history.
    pub async fn session_resume(
        &self,
        session_id: &str,
        params: &SessionNewParams,
    ) -> ExternalResult<AcpSessionInfo> {
        let res = self
            .request(
                "session/resume",
                params.lifecycle_params(Some(session_id)),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await?;
        let info = parse_session_info(&res, session_id)?;
        self.set_active_session(Some(info.session_id.clone()));
        Ok(info)
    }

    /// Close an active session. Official schema defines session/close as a
    /// request/response method; -32002 (unknown session) counts as success.
    pub async fn session_close(&self, session_id: &str) -> ExternalResult<()> {
        match self
            .request(
                "session/close",
                json!({ "sessionId": session_id }),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(err) if is_unknown_session_error(&err) => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// Delete a session from agent history; -32002 counts as success.
    pub async fn session_delete(&self, session_id: &str) -> ExternalResult<()> {
        match self
            .request(
                "session/delete",
                json!({ "sessionId": session_id }),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(err) if is_unknown_session_error(&err) => Ok(()),
            Err(err) => Err(err),
        }
    }

    pub async fn session_fork(
        &self,
        session_id: &str,
        params: &SessionNewParams,
    ) -> ExternalResult<AcpSessionInfo> {
        let res = self
            .request(
                "session/fork",
                params.lifecycle_params(Some(session_id)),
                ACP_HANDSHAKE_TIMEOUT,
            )
            .await?;
        let info = parse_session_info(&res, "")?;
        self.set_active_session(Some(info.session_id.clone()));
        Ok(info)
    }

    /// List known sessions. Returns raw session objects plus nextCursor.
    pub async fn session_list(
        &self,
        cwd: Option<&Path>,
        cursor: Option<&str>,
    ) -> ExternalResult<(Vec<Value>, Option<String>)> {
        let mut obj = Map::new();
        if let Some(cwd) = cwd {
            obj.insert(
                "cwd".to_string(),
                Value::String(normalize_absolute_cwd(cwd).to_string_lossy().to_string()),
            );
        }
        if let Some(cursor) = cursor.map(str::trim).filter(|s| !s.is_empty()) {
            obj.insert("cursor".to_string(), Value::String(cursor.to_string()));
        }
        let res = self
            .request("session/list", Value::Object(obj), ACP_HANDSHAKE_TIMEOUT)
            .await?;
        let sessions = res
            .get("sessions")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let next_cursor = res
            .get("nextCursor")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Ok((sessions, next_cursor))
    }

    pub async fn set_mode(&self, session_id: &str, mode_id: &str) -> ExternalResult<Value> {
        self.request(
            "session/set_mode",
            json!({ "sessionId": session_id, "modeId": mode_id }),
            ACP_HANDSHAKE_TIMEOUT,
        )
        .await
    }

    /// Protocol-driven authentication for one advertised method id.
    /// Terminal-type methods must not be sent here.
    pub async fn authenticate(&self, method_id: &str) -> ExternalResult<Value> {
        self.request(
            "authenticate",
            json!({ "methodId": method_id }),
            ACP_HANDSHAKE_TIMEOUT,
        )
        .await
    }

    /// Drive the first advertised non-terminal auth method, if any.
    /// Best-effort: an already-authenticated agent (cached token) or a
    /// method that needs variables may reject `authenticate`; the following
    /// `session/new`/`session/prompt` then surfaces the agent's own auth
    /// error instead of failing this handshake. Terminal methods are
    /// skipped (see `authenticatable_auth_method_id`).
    async fn authenticate_advertised_methods(&self, info: &InitializeInfo) {
        for method in &info.auth_methods {
            let Some(method_id) = authenticatable_auth_method_id(method) else {
                continue;
            };
            match self.authenticate(&method_id).await {
                Ok(_) => {
                    debug!(acp = %self.inner.label, method_id = %method_id, "ACP authenticate succeeded");
                    return;
                }
                Err(err) => {
                    warn!(acp = %self.inner.label, method_id = %method_id, error = %err, "ACP authenticate rejected; trying next advertised method");
                }
            }
        }
    }

    pub async fn set_config_option(
        &self,
        session_id: &str,
        config_id: &str,
        value: &str,
    ) -> ExternalResult<Value> {
        self.request(
            "session/set_config_option",
            json!({ "sessionId": session_id, "configId": config_id, "value": value }),
            ACP_HANDSHAKE_TIMEOUT,
        )
        .await
    }

    /// Apply the requested model/effort to the session. Returns non-fatal
    /// warnings for settings the agent ignored. An explicitly requested
    /// model that the agent rejects through both `session/set_config_option`
    /// and `session/set_model` is fatal: the turn must not silently continue
    /// on the session-default model the user did not ask for. The refusal
    /// is reported as [`ExternalError::ModelRejected`] so the manager can
    /// retry once on `auto` instead of failing the turn (see
    /// `ExternalAgentManager::run_acp_prompt_with_model_fallback`).
    pub async fn configure_session(
        &self,
        info: &AcpSessionInfo,
        model: &str,
        effort: Option<&str>,
    ) -> ExternalResult<Vec<String>> {
        let mut warnings: Vec<String> = Vec::new();
        let model_trimmed = model.trim();
        if !model_trimmed.is_empty()
            && !model_trimmed.eq_ignore_ascii_case("auto")
            && !model_trimmed.eq_ignore_ascii_case("default")
        {
            let cfg_id = info.model_config_id.as_deref().unwrap_or("model");
            if let Err(err) = self
                .set_config_option(&info.session_id, cfg_id, model_trimmed)
                .await
            {
                debug!(acp = %self.inner.label, error = %err, "session/set_config_option failed; falling back to session/set_model");
                if let Err(fallback_err) = self
                    .request(
                        "session/set_model",
                        json!({ "sessionId": info.session_id, "modelId": model_trimmed }),
                        ACP_HANDSHAKE_TIMEOUT,
                    )
                    .await
                {
                    return Err(ExternalError::ModelRejected {
                        model: model_trimmed.to_string(),
                        detail: format!(
                            "session/set_config_option: {err}; session/set_model: {fallback_err}"
                        ),
                    });
                }
            }
        }
        if let Some(eff) = effort.map(str::trim).filter(|s| !s.is_empty()) {
            match info.effort_config_id.as_deref() {
                Some(cfg_id) => {
                    if let Err(err) = self.set_config_option(&info.session_id, cfg_id, eff).await {
                        warn!(acp = %self.inner.label, error = %err, "ACP agent ignored effort setting");
                        warnings.push(format!(
                            "Effort '{eff}' ayarı ACP ajanı tarafından yok sayıldı."
                        ));
                    }
                }
                None => {
                    warn!(acp = %self.inner.label, effort = %eff, "ACP agent advertises no effort config option; requested effort cannot be applied");
                    warnings.push(format!(
                        "Effort '{eff}' istendi ancak ACP ajanı effort config seçeneği sunmuyor; oturum varsayılanı kullanıldı."
                    ));
                }
            }
        }
        Ok(warnings)
    }

    pub async fn prompt_blocks(
        &self,
        session_id: &str,
        blocks: Vec<Value>,
    ) -> ExternalResult<PromptOutcome> {
        let res = self
            .request(
                "session/prompt",
                json!({ "sessionId": session_id, "prompt": blocks }),
                ACP_PROMPT_TIMEOUT,
            )
            .await?;
        Ok(parse_prompt_outcome(&res))
    }

    pub async fn prompt(
        &self,
        session_id: &str,
        prompt_text: &str,
    ) -> ExternalResult<PromptOutcome> {
        self.prompt_blocks(
            session_id,
            vec![json!({ "type": "text", "text": prompt_text })],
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

    /// Soft cancel for persistent sessions: wakes anything blocked on the
    /// permission bridge and ends the active prompt, but keeps the process
    /// and the session alive for the next turn.
    pub async fn cancel_soft(&self, session_id: &str) {
        self.inner.cancel_notify.notify_waiters();
        let _ = self
            .notify("session/cancel", json!({ "sessionId": session_id }))
            .await;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_initialize_info_extracts_version_capabilities_and_auth_methods() {
        let res = json!({
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": true,
                "sessionCapabilities": { "close": {}, "resume": {} }
            },
            "authMethods": [{ "id": "agent-login", "name": "Agent login" }],
            "agentInfo": { "name": "mock" }
        });
        let info = parse_initialize_info(res.clone());
        assert_eq!(info.protocol_version, 1);
        assert_eq!(info.agent_capabilities["loadSession"], json!(true));
        assert_eq!(
            info.session_capabilities,
            json!({ "close": {}, "resume": {} })
        );
        assert!(info.supports_load_session());
        assert!(info.supports_session_resume());
        assert!(info.supports_session_close());
        assert_eq!(info.auth_methods.len(), 1);
        assert_eq!(info.auth_methods[0]["id"], json!("agent-login"));
        assert_eq!(info.raw, res);

        // No capabilities block: every optional lifecycle method stays off,
        // so load/resume/close are never attempted.
        let bare = parse_initialize_info(json!({ "protocolVersion": 1 }));
        assert!(bare.auth_methods.is_empty());
        assert_eq!(bare.agent_capabilities, json!({}));
        assert_eq!(bare.session_capabilities, json!({}));
        assert!(!bare.supports_load_session());
        assert!(!bare.supports_session_resume());
        assert!(!bare.supports_session_close());

        // Null capability entries mean unsupported (schema: omitted/null =
        // not advertised, `{}` = supported).
        let null_caps = parse_initialize_info(json!({
            "protocolVersion": 1,
            "agentCapabilities": { "sessionCapabilities": { "resume": null, "close": null } }
        }));
        assert!(!null_caps.supports_session_resume());
        assert!(!null_caps.supports_session_close());
    }

    #[test]
    fn authenticatable_auth_method_id_skips_terminal_methods_and_blank_ids() {
        // Terminal methods run an interactive login command; they must never
        // be sent to `authenticate` (OpenCode/Antigravity login shape).
        assert_eq!(
            authenticatable_auth_method_id(&json!({ "id": "opencode-login", "type": "terminal" })),
            None
        );
        assert_eq!(
            authenticatable_auth_method_id(&json!({ "id": "agy-login", "type": " Terminal " })),
            None
        );
        // Agent-type and legacy untyped methods are driven via `authenticate`.
        assert_eq!(
            authenticatable_auth_method_id(&json!({ "id": "api-key-login", "type": "agent" })),
            Some("api-key-login".to_string())
        );
        assert_eq!(
            authenticatable_auth_method_id(&json!({ "id": "agent-login", "name": "Agent login" })),
            Some("agent-login".to_string())
        );
        // No usable id: nothing to call.
        assert_eq!(
            authenticatable_auth_method_id(&json!({ "type": "agent" })),
            None
        );
        assert_eq!(authenticatable_auth_method_id(&json!({ "id": "  " })), None);
        assert_eq!(authenticatable_auth_method_id(&json!("agent-login")), None);
    }

    #[test]
    fn prompt_outcome_marks_end_turn_and_cancelled() {
        let ended = parse_prompt_outcome(&json!({ "stopReason": "end_turn" }));
        assert!(ended.is_end_turn());
        assert!(!ended.is_cancelled());
        let cancelled = parse_prompt_outcome(&json!({ "stopReason": "cancelled" }));
        assert!(!cancelled.is_end_turn());
        assert!(cancelled.is_cancelled());
        let unknown = parse_prompt_outcome(&json!({}));
        assert!(!unknown.is_end_turn());
        assert!(!unknown.is_cancelled());
    }

    #[test]
    fn extract_modes_parses_canonical_modes_object() {
        let res = json!({ "sessionId": "sess_1", "modes": { "currentModeId": "ask", "availableModes": [{ "id": "ask", "name": "Ask", "description": "Request permission first" }, { "id": "code", "name": "Code" }] } });
        let (current, modes) = extract_modes(&res);
        assert_eq!(current.as_deref(), Some("ask"));
        assert_eq!(modes.len(), 2);
        assert_eq!(modes[0].id, "ask");
        assert_eq!(
            modes[0].description.as_deref(),
            Some("Request permission first")
        );
        assert_eq!(modes[1].description, None);
    }

    #[test]
    fn extract_modes_returns_empty_when_agent_advertises_no_modes() {
        let res = json!({ "sessionId": "sess_1" });
        let (current, modes) = extract_modes(&res);
        assert_eq!(current, None);
        assert!(modes.is_empty());
        let bare_array = json!({ "modes": [{ "id": "plan" }], "currentModeId": "plan" });
        let (current, modes) = extract_modes(&bare_array);
        assert_eq!(current.as_deref(), Some("plan"));
        assert_eq!(modes.len(), 1);
        assert_eq!(modes[0].name, "plan");
    }

    #[test]
    fn parse_prompt_outcome_reads_stop_reason_and_usage() {
        let res = json!({ "stopReason": "end_turn", "usage": { "inputTokens": 1200, "outputTokens": 340, "totalTokens": 1540 } });
        let outcome = parse_prompt_outcome(&res);
        assert_eq!(outcome.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(
            outcome.usage.expect("usage present")["totalTokens"],
            json!(1540)
        );
        let plain = parse_prompt_outcome(&json!({ "stopReason": "cancelled" }));
        assert_eq!(plain.stop_reason.as_deref(), Some("cancelled"));
        assert_eq!(plain.usage, None);
        let empty = parse_prompt_outcome(&json!({}));
        assert_eq!(empty.stop_reason, None);
        assert_eq!(empty.usage, None);
    }

    #[test]
    fn parse_session_info_falls_back_to_passed_session_id() {
        let info = parse_session_info(&json!({}), "sess_kept").unwrap();
        assert_eq!(info.session_id, "sess_kept");
        assert!(info.modes.is_empty());
        assert!(parse_session_info(&json!({}), "").is_err());
    }

    #[test]
    fn lifecycle_params_omit_empty_additional_directories() {
        // Use the current dir: normalize on a non-existent path still yields an absolute path.
        let params = SessionNewParams::new(".");
        let value = params.lifecycle_params(None);
        assert!(value["cwd"].as_str().map(|s| s.len() > 1).unwrap_or(false));
        assert_eq!(value["mcpServers"], json!([]));
        assert!(value.get("additionalDirectories").is_none());
        assert!(value.get("sessionId").is_none());
        let with_extras = SessionNewParams {
            cwd: PathBuf::from("."),
            mcp_servers: vec![json!({ "name": "fs" })],
            additional_directories: vec![PathBuf::from(".")],
        };
        let value = with_extras.lifecycle_params(Some("sess_9"));
        assert_eq!(value["sessionId"], json!("sess_9"));
        assert_eq!(
            value["additionalDirectories"].as_array().map(|a| a.len()),
            Some(1)
        );
    }
}
