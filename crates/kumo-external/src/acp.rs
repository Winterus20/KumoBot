//! Shared ACP (Agent Client Protocol) stdio JSON-RPC 2.0 client & runner.
//!
//! Supports `opencode acp`, `agy acp` (Antigravity), and custom ACP servers over
//! newline-delimited UTF-8 JSON-RPC 2.0 on `stdin`/`stdout`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use kumo_proto::{AcpPreset, ApprovalKind, ApprovalStatus, ProviderConfig, ProviderModelInfo};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex, Notify};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use kumo_provider::resolve_cli_binary;
use kumo_security::ApprovalGate;

use super::{ExternalAgentEvent, ExternalError, ExternalResult, OutputStream};

const ACP_PROTOCOL_VERSION: u64 = 1;
const ACP_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
const ACP_PROMPT_TIMEOUT: Duration = Duration::from_secs(600);
const ACP_APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

type PendingMap = Arc<StdMutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

/// Session metadata returned by ACP `session/new`.
#[derive(Debug, Clone, Default)]
pub struct AcpSessionInfo {
    pub session_id: String,
    pub models: Vec<ProviderModelInfo>,
    pub model_config_id: Option<String>,
    pub effort_config_id: Option<String>,
}

/// Permission bridge context passed to an ACP session so `session/request_permission`
/// flows cleanly into KumoBot's `ApprovalGate`.
#[derive(Clone)]
pub struct AcpPermissionContext {
    pub approval_gate: ApprovalGate,
    pub bot_id: String,
    pub timeout: Duration,
}

/// Build the resolved executable path and CLI argument vector for an ACP preset.
///
/// NOTE: Never passes `--model`, `--effort`, or `--mode` CLI flags to `agy acp` or
/// `opencode acp`; those are negotiated over ACP JSON-RPC instead.
pub fn build_acp_command(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
) -> ExternalResult<(PathBuf, Vec<String>)> {
    match preset {
        AcpPreset::OpenCode => {
            let bin =
                resolve_cli_binary("opencode").ok_or_else(|| ExternalError::ProcessFailed {
                    code: None,
                    message: "opencode CLI not found on PATH".to_string(),
                })?;
            Ok((bin, vec!["acp".to_string()]))
        }
        AcpPreset::Antigravity => {
            let bin = resolve_cli_binary("agy").ok_or_else(|| ExternalError::ProcessFailed {
                code: None,
                message: "agy CLI (Antigravity) not found on PATH".to_string(),
            })?;
            let mut args = vec!["acp".to_string()];
            if let Some(c) = cfg {
                if c.acp_sandbox == Some(true) {
                    args.push("--sandbox".to_string());
                }
                if let Some(agent) = c
                    .acp_agent
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    args.push("--agent".to_string());
                    args.push(agent.to_string());
                }
            }
            Ok((bin, args))
        }
        AcpPreset::Custom => {
            let cmd_name = cfg
                .and_then(|c| c.acp_command.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ExternalError::ProcessFailed {
                    code: None,
                    message: "custom ACP preset requires provider_config.acp_command".to_string(),
                })?;
            let bin = resolve_cli_binary(cmd_name).ok_or_else(|| ExternalError::ProcessFailed {
                code: None,
                message: format!("custom ACP command '{cmd_name}' not found on PATH"),
            })?;
            let args = cfg.and_then(|c| c.acp_args.clone()).unwrap_or_default();
            Ok((bin, args))
        }
    }
}

/// Spawn a subprocess safely across Windows (`.cmd`/`.bat` via `cmd.exe /C`) and Unix.
pub fn spawn_acp_child(
    binary: &Path,
    args: &[String],
    working_dir: Option<&Path>,
    env: &BTreeMap<String, String>,
) -> std::io::Result<Child> {
    let mut cmd = build_os_command(binary, args);
    cmd.envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = working_dir {
        if dir.exists() {
            cmd.current_dir(dir);
        }
    }
    cmd.spawn()
}

pub(crate) fn build_os_command(binary: &Path, args: &[String]) -> Command {
    #[cfg(windows)]
    {
        let is_batch = binary
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
            .unwrap_or(false);
        if is_batch {
            let mut cmd = Command::new("cmd.exe");
            cmd.arg("/C").arg(binary).args(args);
            return cmd;
        }
    }
    let mut cmd = Command::new(binary);
    cmd.args(args);
    cmd
}

struct AcpClientInner {
    label: String,
    stdin: Arc<Mutex<ChildStdin>>,
    child: StdMutex<Option<Child>>,
    pending: PendingMap,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    reader_task: StdMutex<Option<JoinHandle<()>>>,
    stderr_task: StdMutex<Option<JoinHandle<()>>>,
    cancel_notify: Arc<Notify>,
}

impl Drop for AcpClientInner {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        self.cancel_notify.notify_waiters();
        if let Ok(mut guard) = self.reader_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.stderr_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.start_kill();
            }
        }
        fail_all_pending(&self.pending, &self.label, "ACP client dropped");
    }
}

/// Live stdio JSON-RPC 2.0 connection to a single ACP agent process.
#[derive(Clone)]
pub struct AcpClient {
    inner: Arc<AcpClientInner>,
}

impl AcpClient {
    /// Spawn the ACP process and wire stdout/stderr readers + reverse permission handler.
    pub async fn spawn(
        label: impl Into<String>,
        binary: &Path,
        args: &[String],
        working_dir: Option<&Path>,
        env: &BTreeMap<String, String>,
        event_tx: Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>>,
        permission_ctx: Option<AcpPermissionContext>,
    ) -> ExternalResult<Self> {
        let label = label.into();
        let mut child = spawn_acp_child(binary, args, working_dir, env).map_err(|e| {
            ExternalError::ProcessFailed {
                code: None,
                message: format!("failed to spawn ACP process '{}': {e}", binary.display()),
            }
        })?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| ExternalError::ProcessFailed {
                code: None,
                message: "failed to capture ACP child stdin".to_string(),
            })?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ExternalError::ProcessFailed {
                code: None,
                message: "failed to capture ACP child stdout".to_string(),
            })?;
        let stderr = child.stderr.take();

        let stdin = Arc::new(Mutex::new(stdin));
        let pending: PendingMap = Arc::new(StdMutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let cancel_notify = Arc::new(Notify::new());

        let reader_pending = Arc::clone(&pending);
        let reader_alive = Arc::clone(&alive);
        let reader_label = label.clone();
        let reader_stdin = Arc::clone(&stdin);
        let reader_cancel = Arc::clone(&cancel_notify);

        let reader_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let msg: Value = match serde_json::from_str(trimmed) {
                            Ok(v) => v,
                            Err(err) => {
                                debug!(acp = %reader_label, error = %err, "ignoring non-JSON ACP stdout line");
                                continue;
                            }
                        };

                        let method = msg.get("method").and_then(|v| v.as_str());
                        let id_val = msg.get("id").filter(|v| !v.is_null()).cloned();

                        if let Some(method_name) = method {
                            if let Some(req_id) = id_val {
                                // Server-initiated JSON-RPC request: spawn so reader NEVER blocks!
                                let params = msg.get("params").cloned().unwrap_or(Value::Null);
                                if method_name == "session/request_permission" {
                                    let stdin_ref = Arc::clone(&reader_stdin);
                                    let perm_opt = permission_ctx.clone();
                                    let tx_opt = event_tx.clone();
                                    let cancel_ref = Arc::clone(&reader_cancel);
                                    tokio::spawn(async move {
                                        let result = handle_permission_request(
                                            params,
                                            perm_opt,
                                            tx_opt,
                                            &cancel_ref,
                                        )
                                        .await;
                                        let resp = json!({
                                            "jsonrpc": "2.0",
                                            "id": req_id,
                                            "result": result,
                                        });
                                        let _ = write_json_line(&stdin_ref, &resp).await;
                                    });
                                } else {
                                    let stdin_ref = Arc::clone(&reader_stdin);
                                    let method_owned = method_name.to_string();
                                    tokio::spawn(async move {
                                        let resp = json!({
                                            "jsonrpc": "2.0",
                                            "id": req_id,
                                            "error": {
                                                "code": -32601,
                                                "message": format!("Unsupported client method: {method_owned}")
                                            }
                                        });
                                        let _ = write_json_line(&stdin_ref, &resp).await;
                                    });
                                }
                            } else if method_name == "session/update" {
                                if let Some(tx) = &event_tx {
                                    let params = msg.get("params").unwrap_or(&Value::Null);
                                    for ev in parse_session_update_events(params) {
                                        let _ = tx.send(ev).await;
                                    }
                                }
                            }
                            continue;
                        }

                        // Standard JSON-RPC response to our outgoing request
                        if let Some(id_num) = id_val.as_ref().and_then(|v| v.as_u64()) {
                            let tx = reader_pending
                                .lock()
                                .ok()
                                .and_then(|mut map| map.remove(&id_num));
                            if let Some(tx) = tx {
                                if let Some(err_obj) = msg.get("error") {
                                    let code = err_obj
                                        .get("code")
                                        .and_then(|c| c.as_i64())
                                        .unwrap_or(-32603);
                                    let message = err_obj
                                        .get("message")
                                        .and_then(|m| m.as_str())
                                        .unwrap_or("ACP JSON-RPC error")
                                        .to_string();
                                    let _ = tx.send(Err(format!("jsonrpc({code}): {message}")));
                                } else {
                                    let result = msg.get("result").cloned().unwrap_or(Value::Null);
                                    let _ = tx.send(Ok(result));
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        reader_alive.store(false, Ordering::SeqCst);
                        fail_all_pending(
                            &reader_pending,
                            &reader_label,
                            "ACP process closed stdout",
                        );
                        break;
                    }
                    Err(err) => {
                        reader_alive.store(false, Ordering::SeqCst);
                        fail_all_pending(
                            &reader_pending,
                            &reader_label,
                            &format!("ACP stdout read failure: {err}"),
                        );
                        break;
                    }
                }
            }
        });

        let stderr_label = label.clone();
        let stderr_task = stderr.map(|err_stream| {
            tokio::spawn(async move {
                let mut lines = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        debug!(acp = %stderr_label, stderr = %trimmed, "ACP stderr");
                    }
                }
            })
        });

        Ok(Self {
            inner: Arc::new(AcpClientInner {
                label,
                stdin,
                child: StdMutex::new(Some(child)),
                pending,
                next_id: AtomicU64::new(1),
                alive,
                reader_task: StdMutex::new(Some(reader_task)),
                stderr_task: StdMutex::new(stderr_task),
                cancel_notify,
            }),
        })
    }

    pub async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> ExternalResult<Value> {
        if !self.inner.alive.load(Ordering::SeqCst) {
            return Err(ExternalError::ProcessFailed {
                code: None,
                message: format!("ACP process '{}' is not running", self.inner.label),
            });
        }

        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        {
            let mut guard =
                self.inner
                    .pending
                    .lock()
                    .map_err(|_| ExternalError::ProcessFailed {
                        code: None,
                        message: "ACP pending map lock poisoned".to_string(),
                    })?;
            guard.insert(id, tx);
        }

        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });

        if let Err(err) = write_json_line(&self.inner.stdin, &req).await {
            if let Ok(mut guard) = self.inner.pending.lock() {
                guard.remove(&id);
            }
            return Err(ExternalError::ProcessFailed {
                code: None,
                message: format!("failed writing ACP request '{method}': {err}"),
            });
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(val))) => Ok(val),
            Ok(Ok(Err(rpc_err))) => Err(ExternalError::ProcessFailed {
                code: None,
                message: format!("ACP '{method}' error: {rpc_err}"),
            }),
            Ok(Err(_)) => Err(ExternalError::ProcessFailed {
                code: None,
                message: format!("ACP '{method}' response channel closed"),
            }),
            Err(_) => {
                if let Ok(mut guard) = self.inner.pending.lock() {
                    guard.remove(&id);
                }
                Err(ExternalError::ProcessFailed {
                    code: None,
                    message: format!("ACP '{method}' timed out after {}s", timeout.as_secs()),
                })
            }
        }
    }

    pub async fn notify(&self, method: &str, params: Value) -> ExternalResult<()> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        write_json_line(&self.inner.stdin, &msg)
            .await
            .map_err(|e| ExternalError::ProcessFailed {
                code: None,
                message: format!("failed writing ACP notification '{method}': {e}"),
            })
    }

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

/// Normalize a workspace directory into a clean absolute path without Windows `\\?\` prefixes.
pub(crate) fn normalize_absolute_cwd(cwd: &Path) -> PathBuf {
    let candidate = if cwd.is_absolute() {
        cwd.to_path_buf()
    } else if let Ok(current) = std::env::current_dir() {
        current.join(cwd)
    } else {
        cwd.to_path_buf()
    };

    let resolved = std::fs::canonicalize(&candidate).unwrap_or(candidate);

    #[cfg(windows)]
    {
        let raw = resolved.to_string_lossy();
        if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        if let Some(stripped) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }

    resolved
}

/// Probe live models advertised by an ACP preset (`initialize` -> `session/new` -> terminate).
/// For `AcpPreset::OpenCode`, falls back to `opencode models` if `session/new` omits models.
pub async fn probe_acp_models(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
    cwd: &Path,
    env: &BTreeMap<String, String>,
) -> ExternalResult<Vec<ProviderModelInfo>> {
    let abs_cwd = normalize_absolute_cwd(cwd);
    let (binary, args) = build_acp_command(preset, cfg)?;
    let client = AcpClient::spawn(
        format!("probe-{preset:?}"),
        &binary,
        &args,
        Some(&abs_cwd),
        env,
        None,
        None,
    )
    .await?;

    let _init = client.initialize().await?;
    let session = client.session_new(&abs_cwd).await?;
    client.terminate().await;

    if !session.models.is_empty() {
        return Ok(session.models);
    }

    if preset == AcpPreset::OpenCode {
        if let Ok(cli_models) = probe_opencode_cli_models(&binary, &abs_cwd, env).await {
            if !cli_models.is_empty() {
                return Ok(cli_models);
            }
        }
    }

    Ok(session.models)
}

/// Probe real supported effort levels for a specific ACP model (`session/new` -> `session/set_config_option`).
pub async fn probe_acp_model_efforts(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
    cwd: &Path,
    env: &BTreeMap<String, String>,
    model_id: &str,
) -> ExternalResult<ProviderModelInfo> {
    let abs_cwd = normalize_absolute_cwd(cwd);
    let model_trimmed = model_id.trim();
    let (binary, args) = build_acp_command(preset, cfg)?;
    let client = AcpClient::spawn(
        format!("probe-effort-{preset:?}"),
        &binary,
        &args,
        Some(&abs_cwd),
        env,
        None,
        None,
    )
    .await?;

    let _init = client.initialize().await?;
    let session = client.session_new(&abs_cwd).await?;
    let cfg_id = session.model_config_id.as_deref().unwrap_or("model");

    let mut supported_efforts = Vec::new();
    let mut default_effort = None;

    match client
        .set_config_option(&session.session_id, cfg_id, model_trimmed)
        .await
    {
        Ok(res) => {
            if let Some(configs) = res.get("configOptions").and_then(|v| v.as_array()) {
                let (_eid, efforts, def) = extract_effort_options_from_configs(configs);
                supported_efforts = efforts;
                default_effort = def;
            }
        }
        Err(_) => {
            let _ = client
                .request(
                    "session/set_model",
                    json!({
                        "sessionId": session.session_id,
                        "modelId": model_trimmed,
                    }),
                    ACP_HANDSHAKE_TIMEOUT,
                )
                .await;
        }
    }

    client.terminate().await;

    let base_match = session.models.into_iter().find(|m| m.id == model_trimmed);
    if supported_efforts.is_empty() {
        if let Some(ref matched) = base_match {
            if !matched.supported_efforts.is_empty() {
                supported_efforts = matched.supported_efforts.clone();
                if default_effort.is_none() {
                    default_effort = matched.default_effort.clone();
                }
            }
        }
    }

    let lower = model_trimmed.to_ascii_lowercase();
    let is_free = base_match.as_ref().map(|m| m.is_free).unwrap_or_else(|| {
        lower.contains(":free") || lower.contains("-free") || lower.starts_with("opencode/")
    });

    let supports_reasoning = !supported_efforts.is_empty();
    Ok(ProviderModelInfo {
        id: model_trimmed.to_string(),
        display_name: base_match.and_then(|m| m.display_name),
        is_free,
        context_window: None,
        supported_efforts,
        default_effort,
        supports_reasoning,
        ..Default::default()
    })
}

async fn probe_opencode_cli_models(
    binary: &Path,
    cwd: &Path,
    env: &BTreeMap<String, String>,
) -> ExternalResult<Vec<ProviderModelInfo>> {
    let args = vec!["models".to_string()];
    let mut cmd = build_os_command(binary, &args);
    cmd.envs(env);
    cmd.current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = tokio::time::timeout(Duration::from_secs(12), cmd.output())
        .await
        .map_err(|_| ExternalError::ProcessFailed {
            code: None,
            message: "opencode models timed out".to_string(),
        })?
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("failed running opencode models: {e}"),
        })?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.contains(' ') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let is_free =
            lower.contains(":free") || lower.contains("-free") || lower.starts_with("opencode/");
        out.push(ProviderModelInfo {
            id: trimmed.to_string(),
            display_name: None,
            is_free,
            context_window: None,
            supported_efforts: Vec::new(),
            default_effort: None,
            ..Default::default()
        });
    }
    Ok(out)
}

const KNOWN_EFFORT_ORDER: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

fn sort_efforts_canonical(efforts: &mut Vec<String>) {
    efforts.sort_by(|a, b| {
        let ia = KNOWN_EFFORT_ORDER
            .iter()
            .position(|k| k.eq_ignore_ascii_case(a))
            .unwrap_or(usize::MAX);
        let ib = KNOWN_EFFORT_ORDER
            .iter()
            .position(|k| k.eq_ignore_ascii_case(b))
            .unwrap_or(usize::MAX);
        ia.cmp(&ib).then_with(|| a.cmp(b))
    });
    efforts.dedup();
}

fn is_free_model_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.contains(":free") || lower.contains("-free") || lower.starts_with("opencode/")
}

fn extract_effort_options_from_configs(
    configs: &[Value],
) -> (Option<String>, Vec<String>, Option<String>) {
    for cfg in configs {
        let cid = cfg.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let category = cfg.get("category").and_then(|v| v.as_str()).unwrap_or("");
        if (category == "thought_level" || cid.contains("effort") || cid.contains("reasoning"))
            && !cid.is_empty()
        {
            let mut efforts = Vec::new();
            if let Some(opts) = cfg.get("options").and_then(|v| v.as_array()) {
                for opt in opts {
                    if let Some(val) = opt
                        .get("value")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    {
                        efforts.push(val.to_string());
                    }
                }
            }
            sort_efforts_canonical(&mut efforts);
            let default_effort = cfg
                .get("currentValue")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                .map(str::to_string);
            return (Some(cid.to_string()), efforts, default_effort);
        }
    }
    (None, Vec::new(), None)
}

fn extract_models_from_session_new(
    res: &Value,
) -> (Vec<ProviderModelInfo>, Option<String>, Option<String>) {
    let mut avail_models = Vec::new();
    let mut cfg_models = Vec::new();
    let mut model_config_id = None;
    let mut current_model_id: Option<String> = None;
    let mut effort_config_id = None;
    let mut session_efforts = Vec::new();
    let mut session_default_effort = None;

    let raw_models = res
        .get("availableModels")
        .and_then(|v| v.as_array())
        .or_else(|| {
            res.get("models")
                .and_then(|m| m.get("availableModels"))
                .and_then(|v| v.as_array())
        });

    if let Some(arr) = raw_models {
        for item in arr {
            let Some(id) = item
                .get("modelId")
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let display_name = item
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            avail_models.push(ProviderModelInfo {
                id: id.to_string(),
                display_name,
                is_free: is_free_model_id(id),
                context_window: None,
                supported_efforts: Vec::new(),
                default_effort: None,
                ..Default::default()
            });
        }
    }

    if let Some(configs) = res.get("configOptions").and_then(|v| v.as_array()) {
        let (eff_id, eff_list, def_eff) = extract_effort_options_from_configs(configs);
        effort_config_id = eff_id;
        session_efforts = eff_list;
        session_default_effort = def_eff;

        for cfg in configs {
            let cid = cfg.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let category = cfg.get("category").and_then(|v| v.as_str()).unwrap_or("");
            if category == "model" || cid == "model" {
                if !cid.is_empty() {
                    model_config_id = Some(cid.to_string());
                }
                if current_model_id.is_none() {
                    current_model_id = cfg
                        .get("currentValue")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                }
                if let Some(opts) = cfg.get("options").and_then(|v| v.as_array()) {
                    for opt in opts {
                        let Some(val) = opt
                            .get("value")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };
                        let display_name =
                            opt.get("name").and_then(|v| v.as_str()).map(str::to_string);
                        cfg_models.push(ProviderModelInfo {
                            id: val.to_string(),
                            display_name,
                            is_free: is_free_model_id(val),
                            context_window: None,
                            supported_efforts: Vec::new(),
                            default_effort: None,
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    let models = if !cfg_models.is_empty() && !avail_models.is_empty() {
        // Collapse `agy`-style `{base_id}-{effort}` entries in `availableModels` onto clean base models.
        let mut consumed_avail = vec![false; avail_models.len()];
        for base in &mut cfg_models {
            let mut matched_efforts = Vec::new();
            for (idx, av) in avail_models.iter().enumerate() {
                if av.id == base.id {
                    consumed_avail[idx] = true;
                    continue;
                }
                if let Some(suffix) = av.id.strip_prefix(&format!("{}-", base.id)) {
                    let suffix_lc = suffix.to_ascii_lowercase();
                    if KNOWN_EFFORT_ORDER.contains(&suffix_lc.as_str()) {
                        consumed_avail[idx] = true;
                        matched_efforts.push(suffix_lc);
                    }
                }
            }
            sort_efforts_canonical(&mut matched_efforts);
            base.supported_efforts = matched_efforts;
            if Some(base.id.as_str()) == current_model_id.as_deref()
                && !base.supported_efforts.is_empty()
            {
                base.default_effort = session_default_effort.clone();
            }
        }
        for (idx, av) in avail_models.into_iter().enumerate() {
            if !consumed_avail[idx] && !cfg_models.iter().any(|b| b.id == av.id) {
                cfg_models.push(av);
            }
        }
        cfg_models
    } else if !cfg_models.is_empty() {
        if let Some(cur) = current_model_id.as_deref() {
            if let Some(entry) = cfg_models.iter_mut().find(|m| m.id == cur) {
                entry.supported_efforts = session_efforts;
                entry.default_effort = session_default_effort;
            }
        }
        cfg_models
    } else {
        if let Some(cur) = current_model_id.as_deref() {
            if let Some(entry) = avail_models.iter_mut().find(|m| m.id == cur) {
                entry.supported_efforts = session_efforts;
                entry.default_effort = session_default_effort;
            }
        }
        avail_models
    };

    (models, model_config_id, effort_config_id)
}

fn parse_session_update_events(params: &Value) -> Vec<ExternalAgentEvent> {
    let mut out = Vec::new();
    let update = params.get("update").unwrap_or(params);
    let kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    match kind {
        "agent_message_chunk" => {
            if let Some(text) = extract_text_from_update(update) {
                if !text.is_empty() {
                    out.push(ExternalAgentEvent::OutputChunk {
                        stream: OutputStream::Stdout,
                        text,
                    });
                }
            }
        }
        "agent_thought_chunk" => {
            if let Some(text) = extract_text_from_update(update) {
                let summary = text.trim();
                if !summary.is_empty() {
                    out.push(ExternalAgentEvent::ToolActivity {
                        name: "thought".to_string(),
                        summary: truncate_summary(summary, 240),
                    });
                }
            }
        }
        "tool_call" | "tool_call_update" => {
            let name = update
                .get("kind")
                .or_else(|| update.get("toolCallId"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            let title = update
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(&name);
            let status = update.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let summary = if status.is_empty() {
                title.to_string()
            } else {
                format!("{title} [{status}]")
            };
            out.push(ExternalAgentEvent::ToolActivity {
                name,
                summary: truncate_summary(&summary, 240),
            });
        }
        "usage_update" => {
            // ACP v1 `usage_update`: `used`/`size` are required uint64 context counters;
            // `cost` is optional and carries its own currency, which may be `credits`
            // rather than an ISO 4217 code. We forward both verbatim and let the meter
            // decide that a non-USD cost must not be rendered as dollars.
            let used_context = update
                .get("used")
                .or_else(|| update.get("usedTokens"))
                .and_then(json_u64);
            let context_size = update
                .get("size")
                .or_else(|| update.get("sizeTokens"))
                .and_then(json_u64);
            let cost_block = update.get("cost");
            let cost = cost_block
                .and_then(|c| c.get("amount").or(Some(c)))
                .and_then(json_f64);
            let currency = cost_block
                .and_then(|c| c.get("currency"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            if used_context.is_some()
                || context_size.is_some()
                || cost.is_some()
                || currency.is_some()
            {
                out.push(ExternalAgentEvent::Usage {
                    normalized: None,
                    used_context,
                    context_size,
                    cost,
                    currency,
                    remaining_pct: None,
                    reset_at: None,
                    unlimited: None,
                    source: "acp".to_string(),
                });
            }
        }
        _ => {}
    }

    out
}

/// Reads a JSON number (or numeric string) as `u64`.
fn json_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f as u64)
    })
}

/// Reads a JSON number (or numeric string) as `f64`.
fn json_f64(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| {
        v.as_str()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|f| f.is_finite())
    })
}

fn extract_text_from_update(update: &Value) -> Option<String> {
    if let Some(content) = update.get("content") {
        if let Some(s) = content.as_str() {
            return Some(s.to_string());
        }
        if let Some(s) = content.get("text").and_then(|v| v.as_str()) {
            return Some(s.to_string());
        }
        if let Some(arr) = content.as_array() {
            let mut joined = String::new();
            for item in arr {
                if let Some(s) = item.get("text").and_then(|v| v.as_str()) {
                    joined.push_str(s);
                }
            }
            if !joined.is_empty() {
                return Some(joined);
            }
        }
    }
    update
        .get("delta")
        .or_else(|| update.get("text"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

async fn handle_permission_request(
    params: Value,
    perm_ctx: Option<AcpPermissionContext>,
    event_tx: Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>>,
    cancel_notify: &Notify,
) -> Value {
    let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
    let title = tool_call
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("External agent tool action")
        .to_string();
    let kind_str = tool_call.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let approval_kind = match kind_str {
        "execute" | "terminal" => ApprovalKind::ShellExec,
        "edit" | "write" | "delete" | "move" => ApprovalKind::FsWrite,
        _ => ApprovalKind::Custom,
    };
    let options = params
        .get("options")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    if let Some(tx) = &event_tx {
        let _ = tx
            .send(ExternalAgentEvent::ApprovalNeeded {
                summary: title.clone(),
                payload: tool_call.clone(),
            })
            .await;
    }

    let Some(ctx) = perm_ctx else {
        return choose_permission_outcome(&options, false);
    };

    let timeout = if ctx.timeout.is_zero() {
        ACP_APPROVAL_TIMEOUT
    } else {
        ctx.timeout
    };

    let status = ctx
        .approval_gate
        .request_and_wait(
            Some(ctx.bot_id),
            approval_kind,
            title,
            params.clone(),
            timeout,
            Some(cancel_notify),
        )
        .await
        .unwrap_or(ApprovalStatus::Denied);

    let approved = status == ApprovalStatus::Approved;
    choose_permission_outcome(&options, approved)
}

fn choose_permission_outcome(options: &[Value], approved: bool) -> Value {
    let pick = |needles: &[&str]| -> Option<String> {
        for needle in needles {
            for opt in options {
                let kind = opt
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if kind.contains(needle) {
                    if let Some(id) = opt.get("optionId").and_then(|v| v.as_str()) {
                        return Some(id.to_string());
                    }
                }
            }
        }
        None
    };

    let chosen = if approved {
        pick(&["allow_once", "allow"]).or_else(|| {
            options
                .first()
                .and_then(|o| o.get("optionId"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
    } else {
        pick(&["reject_once", "reject", "deny"])
    };

    match chosen {
        Some(option_id) => json!({
            "outcome": {
                "outcome": "selected",
                "optionId": option_id,
            }
        }),
        None => json!({
            "outcome": {
                "outcome": "cancelled"
            }
        }),
    }
}

async fn write_json_line(stdin: &Arc<Mutex<ChildStdin>>, payload: &Value) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(payload)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    bytes.push(b'\n');
    let mut guard = stdin.lock().await;
    guard.write_all(&bytes).await?;
    guard.flush().await?;
    Ok(())
}

fn fail_all_pending(pending: &PendingMap, label: &str, reason: &str) {
    if let Ok(mut guard) = pending.lock() {
        for (_, tx) in guard.drain() {
            let _ = tx.send(Err(format!("{label}: {reason}")));
        }
    }
}

fn truncate_summary(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push_str("...");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope};
    use tokio::sync::broadcast;
    use uuid::Uuid;

    use kumo_store::Db;

    #[test]
    fn antigravity_command_never_passes_model_effort_or_mode_cli_flags() {
        if resolve_cli_binary("agy").is_none() {
            return;
        }
        let cfg = ProviderConfig {
            acp_preset: Some(AcpPreset::Antigravity),
            acp_effort: Some("high".into()),
            acp_sandbox: Some(true),
            acp_agent: Some("coder".into()),
            ..Default::default()
        };
        let (_bin, args) = build_acp_command(AcpPreset::Antigravity, Some(&cfg)).unwrap();
        assert_eq!(args[0], "acp");
        assert!(args.contains(&"--sandbox".to_string()));
        assert!(args.contains(&"--agent".to_string()));
        assert!(!args
            .iter()
            .any(|a| a == "--model" || a == "--effort" || a == "--mode"));
    }

    #[tokio::test]
    async fn acp_client_handles_handshake_model_fallback_streaming_permissions_and_cancel() {
        let Some(node_bin) = resolve_cli_binary("node") else {
            return;
        };

        let temp_dir =
            std::env::temp_dir().join(format!("kumo_acp_test_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let script_path = temp_dir.join("mock_acp.mjs");
        let mock_script = r#"
import readline from "node:readline";

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
let pendingPerm = null;
let slowTimer = null;

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);

  if (msg.id !== undefined && !msg.method) {
    // Response to server-initiated session/request_permission
    if (pendingPerm && msg.id === pendingPerm.id) {
      const outcome = msg.result?.outcome ?? {};
      const selected = outcome.optionId || outcome.outcome || "unknown";
      send({
        jsonrpc: "2.0",
        method: "session/update",
        params: {
          sessionId: "acp_sess_1",
          update: {
            sessionUpdate: "agent_message_chunk",
            content: { type: "text", text: `perm=${selected} ` }
          }
        }
      });
      const promptReqId = pendingPerm.promptReqId;
      pendingPerm = null;
      send({ jsonrpc: "2.0", id: promptReqId, result: { stopReason: "end_turn" } });
    }
    return;
  }

  if (msg.method === "initialize") {
    send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: 1 } });
  } else if (msg.method === "session/new") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        sessionId: "acp_sess_1",
        availableModels: [
          { modelId: "opencode/free-coder:free", name: "Free Coder" },
          { modelId: "gemini-4-neon", name: "Gemini 4 Neon" }
        ]
      }
    });
  } else if (msg.method === "session/set_config_option") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32601, message: "Method not found" }
    });
  } else if (msg.method === "session/set_model") {
    send({ jsonrpc: "2.0", id: msg.id, result: { modelId: msg.params?.modelId } });
  } else if (msg.method === "session/prompt") {
    const text = msg.params?.prompt?.[0]?.text ?? "";
    if (text === "slow") {
      slowTimer = setTimeout(() => {
        send({ jsonrpc: "2.0", id: msg.id, result: { stopReason: "end_turn" } });
      }, 15000);
      return;
    }
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_sess_1",
        update: {
          sessionUpdate: "usage_update",
          used: 4210,
          size: 200000,
          cost: { amount: 0.0134, currency: "USD" }
        }
      }
    });
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_sess_1",
        update: {
          sessionUpdate: "tool_call",
          toolCallId: "tc_1",
          kind: "execute",
          title: "Run unit test",
          status: "in_progress"
        }
      }
    });
    pendingPerm = { id: 9001, promptReqId: msg.id };
    send({
      jsonrpc: "2.0",
      id: 9001,
      method: "session/request_permission",
      params: {
        sessionId: "acp_sess_1",
        toolCall: { toolCallId: "tc_1", kind: "execute", title: "Run cargo test" },
        options: [
          { optionId: "allow_once", kind: "allow_once", name: "Allow" },
          { optionId: "reject_once", kind: "reject_once", name: "Reject" }
        ]
      }
    });
  } else if (msg.method === "session/cancel") {
    if (slowTimer) clearTimeout(slowTimer);
    process.exit(0);
  }
});
"#;
        std::fs::write(&script_path, mock_script).unwrap();

        let db = Db::open_in_memory().unwrap();
        let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(64);
        let gate = ApprovalGate::with_broadcaster(db, event_tx);

        // Auto-approve the incoming approval request from the mock ACP agent
        let gate_approver = gate.clone();
        let approver_task = tokio::spawn(async move {
            while let Ok(env) = event_rx.recv().await {
                if let kumo_proto::EventKind::ApprovalRequested { approval } = env.kind {
                    gate_approver
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "test-user".into(),
                                reason: None,
                            },
                        )
                        .await
                        .unwrap();
                    break;
                }
            }
        });

        let (tx, mut rx) = tokio::sync::mpsc::channel(32);
        let args = vec![script_path.to_string_lossy().to_string()];
        let client = AcpClient::spawn(
            "mock-acp",
            &node_bin,
            &args,
            Some(&temp_dir),
            &BTreeMap::new(),
            Some(tx),
            Some(AcpPermissionContext {
                approval_gate: gate.clone(),
                bot_id: "bot_acp_1".into(),
                timeout: Duration::from_secs(10),
            }),
        )
        .await
        .unwrap();

        let _init = client.initialize().await.unwrap();
        let sess = client.session_new(&temp_dir).await.unwrap();
        assert_eq!(sess.models.len(), 2);
        assert!(sess.models[0].is_free);

        client
            .configure_session(&sess, "opencode/free-coder:free", None)
            .await;

        let _prompt_res = client.prompt(&sess.session_id, "run check").await.unwrap();
        let _ = approver_task.await;
        client.terminate().await;

        let mut chunks = String::new();
        let mut saw_tool = false;
        let mut saw_approval = false;
        let mut saw_usage = None;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                ExternalAgentEvent::OutputChunk { text, .. } => chunks.push_str(&text),
                ExternalAgentEvent::ToolActivity { .. } => saw_tool = true,
                ExternalAgentEvent::ApprovalNeeded { .. } => saw_approval = true,
                ExternalAgentEvent::Usage {
                    used_context,
                    context_size,
                    cost,
                    currency,
                    source,
                    ..
                } => saw_usage = Some((used_context, context_size, cost, currency, source)),
                _ => {}
            }
        }
        assert!(saw_tool);
        assert!(saw_approval);
        assert!(chunks.contains("perm=allow_once"));

        // ACP v1 `usage_update` must surface as ExternalAgentEvent::Usage with the
        // context counters and the agent-reported cost plus its currency.
        let (used, size, cost, currency, source) = saw_usage.expect("usage_update event");
        assert_eq!(used, Some(4210));
        assert_eq!(size, Some(200_000));
        assert_eq!(cost, Some(0.0134));
        assert_eq!(currency.as_deref(), Some("USD"));
        assert_eq!(source, "acp");

        // Verify cancel path on slow prompt
        let client2 = AcpClient::spawn(
            "mock-acp-cancel",
            &node_bin,
            &args,
            Some(&temp_dir),
            &BTreeMap::new(),
            None,
            None,
        )
        .await
        .unwrap();
        let _ = client2.initialize().await.unwrap();
        let sess2 = client2.session_new(&temp_dir).await.unwrap();
        let c2_clone = client2.clone();
        let sid2 = sess2.session_id.clone();
        let prompt_handle = tokio::spawn(async move { c2_clone.prompt(&sid2, "slow").await });
        tokio::time::sleep(Duration::from_millis(80)).await;
        client2.cancel(&sess2.session_id).await;
        let slow_res = prompt_handle.await.unwrap();
        assert!(slow_res.is_err());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn normalize_absolute_cwd_resolves_dot_without_verbatim_prefix() {
        let normalized = normalize_absolute_cwd(Path::new("."));
        assert!(
            normalized.is_absolute(),
            "expected absolute path, got: {}",
            normalized.display()
        );
        let text = normalized.to_string_lossy();
        assert!(!text.ends_with('.'), "trailing dot remained: {text}");
        assert!(
            !text.starts_with(r"\\?\"),
            "unexpected verbatim prefix in: {text}"
        );
    }

    #[test]
    fn extract_models_collapses_agy_effort_variants_onto_base_models() {
        let res = serde_json::json!({
            "availableModels": [
                { "modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)" },
                { "modelId": "gemini-4-neon-xhigh", "name": "Gemini 4 Neon (XHigh)" },
                { "modelId": "gemini-4-neon-medium", "name": "Gemini 4 Neon (Medium)" },
                { "modelId": "gemini-4-neon-low", "name": "Gemini 4 Neon (Low)" },
                { "modelId": "gemini-4-carbon-high", "name": "Gemini 4 Carbon (High)" },
                { "modelId": "gemini-4-carbon-low", "name": "Gemini 4 Carbon (Low)" },
                { "modelId": "gemini-pro-orchestrator", "name": "Orchestrator (Carbon)" }
            ],
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "currentValue": "gemini-4-neon",
                    "options": [
                        { "value": "gemini-4-neon", "name": "Gemini 4 Neon" },
                        { "value": "gemini-4-carbon", "name": "Gemini 4 Carbon" },
                        { "value": "gemini-pro-orchestrator", "name": "Orchestrator (Carbon)" }
                    ]
                },
                {
                    "id": "thought_level",
                    "category": "thought_level",
                    "currentValue": "high",
                    "options": [
                        { "value": "low", "name": "Low" },
                        { "value": "medium", "name": "Medium" },
                        { "value": "high", "name": "High" },
                        { "value": "xhigh", "name": "Extra" }
                    ]
                }
            ]
        });

        let (models, model_cfg, effort_cfg) = extract_models_from_session_new(&res);
        assert_eq!(model_cfg.as_deref(), Some("model"));
        assert_eq!(effort_cfg.as_deref(), Some("thought_level"));
        assert_eq!(models.len(), 3);

        let neon = models.iter().find(|m| m.id == "gemini-4-neon").unwrap();
        assert_eq!(
            neon.supported_efforts,
            vec!["low", "medium", "high", "xhigh"]
        );
        assert_eq!(neon.default_effort.as_deref(), Some("high"));

        let carbon = models.iter().find(|m| m.id == "gemini-4-carbon").unwrap();
        assert_eq!(carbon.supported_efforts, vec!["low", "high"]);
        assert_eq!(carbon.default_effort, None);

        let orch = models
            .iter()
            .find(|m| m.id == "gemini-pro-orchestrator")
            .unwrap();
        assert!(orch.supported_efforts.is_empty());
    }

    #[test]
    fn extract_models_attaches_opencode_effort_to_current_model() {
        let res = serde_json::json!({
            "availableModels": [],
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "currentValue": "opencode/grok-code",
                    "options": [
                        { "value": "opencode/grok-code", "name": "OpenCode / Grok Code Fast" },
                        { "value": "commandcode/qwen3", "name": "CommandCode / Qwen3" }
                    ]
                },
                {
                    "id": "effort",
                    "category": "thought_level",
                    "currentValue": "default",
                    "options": [
                        { "value": "high", "name": "High" },
                        { "value": "max", "name": "Max" },
                        { "value": "default", "name": "Default" }
                    ]
                }
            ]
        });

        let (models, _m, eff_cfg) = extract_models_from_session_new(&res);
        assert_eq!(eff_cfg.as_deref(), Some("effort"));
        let grok = models
            .iter()
            .find(|m| m.id == "opencode/grok-code")
            .unwrap();
        assert_eq!(grok.supported_efforts, vec!["high", "max"]);
        assert_eq!(grok.default_effort, None);

        let qwen = models.iter().find(|m| m.id == "commandcode/qwen3").unwrap();
        assert!(qwen.supported_efforts.is_empty());
    }

    #[test]
    fn usage_update_reports_context_and_cost_in_its_own_currency() {
        let usd = serde_json::json!({
            "sessionId": "acp_sess_1",
            "update": {
                "sessionUpdate": "usage_update",
                "used": 4210,
                "size": 200000,
                "cost": { "amount": 0.0134, "currency": "USD" }
            }
        });
        let events = parse_session_update_events(&usd);
        assert_eq!(events.len(), 1);
        match &events[0] {
            ExternalAgentEvent::Usage {
                normalized,
                used_context,
                context_size,
                cost,
                currency,
                remaining_pct,
                reset_at,
                unlimited,
                source,
            } => {
                assert!(
                    normalized.is_none(),
                    "ACP reports context, not token buckets"
                );
                assert_eq!(*used_context, Some(4210));
                assert_eq!(*context_size, Some(200_000));
                assert_eq!(*cost, Some(0.0134));
                assert_eq!(currency.as_deref(), Some("USD"));
                assert!(remaining_pct.is_none());
                assert!(reset_at.is_none());
                assert!(unlimited.is_none());
                assert_eq!(source, "acp");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // A non-USD currency is carried verbatim so the meter knows not to print dollars.
        let credits = serde_json::json!({
            "update": {
                "sessionUpdate": "usage_update",
                "used": 100,
                "size": 1000,
                "cost": { "amount": 12.5, "currency": "credits" }
            }
        });
        let events = parse_session_update_events(&credits);
        match &events[0] {
            ExternalAgentEvent::Usage { cost, currency, .. } => {
                assert_eq!(*cost, Some(12.5));
                assert_eq!(currency.as_deref(), Some("credits"));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // No cost block: context fill only, and cost stays absent rather than zero.
        let no_cost = serde_json::json!({
            "update": { "sessionUpdate": "usage_update", "used": 10, "size": 20 }
        });
        match &parse_session_update_events(&no_cost)[0] {
            ExternalAgentEvent::Usage {
                cost,
                currency,
                used_context,
                context_size,
                ..
            } => {
                assert_eq!(*cost, None);
                assert_eq!(*currency, None);
                assert_eq!(*used_context, Some(10));
                assert_eq!(*context_size, Some(20));
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
