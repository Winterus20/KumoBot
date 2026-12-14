use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{oneshot, Mutex, Notify};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::{ExternalAgentEvent, ExternalError, ExternalResult};

use super::command::spawn_acp_child;
use super::permission::{handle_permission_request, AcpPermissionContext};
use super::reverse::{handle_reverse_request, is_reverse_method, ReverseContext};
use super::updates::parse_session_update_events;

pub(super) const ACP_PROTOCOL_VERSION: u64 = 1;
pub(super) const ACP_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
pub(super) const ACP_PROMPT_TIMEOUT: Duration = Duration::from_secs(600);
pub(super) const ACP_APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

pub(super) type PendingMap = Arc<StdMutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

/// Shared, replaceable event sink. The reader forwards session updates to
/// whichever sender currently occupies the slot; detaching it (None) drops
/// the last sender clone so the receiver channel closes at turn end even
/// though a persistent process stays alive.
pub(super) type EventSink = Arc<StdMutex<Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>>>>;

pub(super) fn current_event_sink(
    sink: &EventSink,
) -> Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>> {
    sink.lock().ok().and_then(|guard| guard.clone())
}

pub(super) struct AcpClientInner {
    pub(super) label: String,
    pub(super) stdin: Arc<Mutex<ChildStdin>>,
    pub(super) child: StdMutex<Option<Child>>,
    pub(super) pending: PendingMap,
    pub(super) next_id: AtomicU64,
    pub(super) alive: Arc<AtomicBool>,
    pub(super) reader_task: StdMutex<Option<JoinHandle<()>>>,
    pub(super) stderr_task: StdMutex<Option<JoinHandle<()>>>,
    pub(super) cancel_notify: Arc<Notify>,
    pub(super) event_sink: EventSink,
    pub(super) active_session: Arc<StdMutex<Option<String>>>,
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
    pub(super) inner: Arc<AcpClientInner>,
}

impl AcpClient {
    /// Spawn the ACP process and wire stdout/stderr readers + reverse permission handler.
    #[allow(clippy::too_many_arguments)]
    pub async fn spawn(
        label: impl Into<String>,
        binary: &Path,
        args: &[String],
        working_dir: Option<&Path>,
        env: &BTreeMap<String, String>,
        event_tx: Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>>,
        permission_ctx: Option<AcpPermissionContext>,
        workspace_root: PathBuf,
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

        let event_sink: EventSink = Arc::new(StdMutex::new(event_tx.clone()));
        let reverse_ctx = ReverseContext::new(
            permission_ctx.clone(),
            workspace_root,
            Arc::clone(&event_sink),
        );
        let reader_reverse_ctx = reverse_ctx.clone();
        let reader_pending = Arc::clone(&pending);
        let reader_alive = Arc::clone(&alive);
        let reader_label = label.clone();
        let reader_stdin = Arc::clone(&stdin);
        let reader_cancel = Arc::clone(&cancel_notify);
        let reader_sink = Arc::clone(&event_sink);
        let active_session: Arc<StdMutex<Option<String>>> = Arc::new(StdMutex::new(None));
        let reader_active_session = Arc::clone(&active_session);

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
                                    let tx_opt = current_event_sink(&reader_sink);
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
                                } else if is_reverse_method(method_name) {
                                    let stdin_ref = Arc::clone(&reader_stdin);
                                    let method_owned = method_name.to_string();
                                    let ctx_ref = reader_reverse_ctx.clone();
                                    let cancel_ref = Arc::clone(&reader_cancel);
                                    tokio::spawn(async move {
                                        let resp = match handle_reverse_request(
                                            &ctx_ref,
                                            &method_owned,
                                            params,
                                            &cancel_ref,
                                        )
                                        .await
                                        {
                                            Ok(result) => json!({
                                                "jsonrpc": "2.0",
                                                "id": req_id,
                                                "result": result,
                                            }),
                                            Err(err) => {
                                                let mut error = json!({
                                                    "code": err.code,
                                                    "message": err.message,
                                                });
                                                if let Some(data) = err.data {
                                                    error["data"] = data;
                                                }
                                                json!({
                                                    "jsonrpc": "2.0",
                                                    "id": req_id,
                                                    "error": error,
                                                })
                                            }
                                        };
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
                                if let Some(tx) = current_event_sink(&reader_sink) {
                                    let params = msg.get("params").unwrap_or(&Value::Null);
                                    let active = reader_active_session
                                        .lock()
                                        .ok()
                                        .and_then(|guard| guard.clone());
                                    let update_session =
                                        params.get("sessionId").and_then(|v| v.as_str());
                                    let is_child_session = params
                                        .get("_meta")
                                        .and_then(|m| m.get("opencode/child-session"))
                                        .is_some();
                                    let belongs_here = match (active.as_deref(), update_session) {
                                        (Some(expected), Some(actual)) => {
                                            expected == actual || is_child_session
                                        }
                                        _ => true,
                                    };
                                    if belongs_here {
                                        for ev in parse_session_update_events(params) {
                                            let _ = tx.send(ev).await;
                                        }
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
                                    let data_suffix =
                                        match err_obj.get("data").filter(|d| !d.is_null()) {
                                            Some(data) => format!(" data={data}"),
                                            None => String::new(),
                                        };
                                    let _ = tx.send(Err(format!(
                                        "jsonrpc({code}): {message}{data_suffix}"
                                    )));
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
                event_sink,
                active_session,
            }),
        })
    }

    /// Replace (or detach, with None) the event sink the reader forwards
    /// session updates to. Detaching at turn end closes the receiver channel
    /// so turn loops waiting on it can finish while the process stays alive
    /// for reuse; the next turn attaches a fresh sender.
    pub fn set_event_sink(&self, tx: Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>>) {
        match self.inner.event_sink.lock() {
            Ok(mut guard) => *guard = tx,
            Err(_) => {
                warn!(acp = %self.inner.label, "event sink lock poisoned; sink update skipped")
            }
        }
    }

    /// Mark the session whose updates belong to the live turn. Updates for
    /// other sessions are dropped by the reader (late replay from a timed-out
    /// load, or a previous session on a reused process), except subagent
    /// child-session updates, which carry their own session id by design.
    pub fn set_active_session(&self, session_id: Option<String>) {
        if let Ok(mut guard) = self.inner.active_session.lock() {
            *guard = session_id;
        }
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
