//! Stdio NDJSON JSON-RPC transport for the official codex app-server.
//!
//! Wire shape (verified against the official app-server documentation,
//! https://developers.openai.com/codex/app-server, on 2026-12-12): JSON-RPC
//! 2.0 messages over newline-delimited JSON on stdio with the jsonrpc 2.0
//! header omitted on the wire. Requests carry method/params/id; responses
//! echo id with result or error; notifications omit id; the initialize
//! handshake is a single initialize request followed by an initialized
//! notification.
//!
//! SECURITY / ADR 0006 conditions: this client NEVER reads
//! ~/.codex/auth.json, never copies an access token anywhere, never
//! writes a credential into the Vault, and never logs credential
//! material. The child runs with a minimal allowlisted environment
//! (PATH, home/AppData dirs, CODEX_HOME, ...) so the daemon's other
//! secrets never leak into the codex process tree; no token is read,
//! passed, or observed by KumoBot at any point.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kumo_proto::McpServerConfig;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{mpsc, oneshot, Mutex};
use tracing::{debug, warn};

use crate::{ExternalError, ExternalResult};

pub(super) const CODEX_TURN_TIMEOUT: Duration = Duration::from_secs(600);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// Bounded wait for a killed child to actually exit (BLOCKER-1/MAJOR-4):
/// terminate must never block forever on a wedged process.
const TERMINATE_TIMEOUT: Duration = Duration::from_secs(5);
/// Hard cap on one stdout NDJSON line; longer lines are skipped (the
/// reader warns) so a newline-less flood cannot balloon memory.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;
/// Cap for log/error text leaving this module (MINOR-4).
const LOG_TEXT_LIMIT: usize = 300;

/// Resolve the codex binary on PATH (npm .cmd shim included, via the
/// shared provider resolver). Missing binary is a user-fixable setup gap.
pub(super) fn codex_binary() -> ExternalResult<PathBuf> {
    kumo_provider::resolve_cli_binary("codex").ok_or_else(|| ExternalError::ProcessFailed {
        code: None,
        message: "codex CLI not found on PATH; install Codex and run 'codex login' first"
            .to_string(),
    })
}

/// Spawn arguments for the stdio app-server. '--listen stdio://' is the
/// documented default stdio transport, named explicitly per ADR 0006.
pub(super) fn codex_app_server_args() -> Vec<String> {
    vec![
        "app-server".to_string(),
        "--listen".to_string(),
        "stdio://".to_string(),
    ]
}

/// Escape a string as a TOML basic string literal (`"..."`).
fn toml_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Build `-c` TOML config override flags for scoped MCP servers.
/// Only `command` and `args` are emitted; `env` is deliberately skipped so
/// no secret ever crosses argv.
pub(super) fn codex_mcp_override_args(servers: &[McpServerConfig]) -> Vec<String> {
    let mut out = Vec::new();
    for server in servers {
        let id = server.id.trim();
        let command = server.command.trim();
        if id.is_empty() || command.is_empty() {
            continue;
        }
        let key_prefix = format!("mcp_servers.{}", toml_quote(id));
        out.push("-c".to_string());
        out.push(format!("{key_prefix}.command={}", toml_quote(command)));
        if !server.args.is_empty() {
            let quoted_args: Vec<String> = server.args.iter().map(|a| toml_quote(a)).collect();
            out.push("-c".to_string());
            out.push(format!("{key_prefix}.args=[{}]", quoted_args.join(", ")));
        }
    }
    out
}

/// Spawn arguments for the stdio app-server with scoped MCP `-c` overrides
/// placed before the `app-server` subcommand.
pub(super) fn codex_app_server_args_with_mcp(servers: &[McpServerConfig]) -> Vec<String> {
    let mut args = codex_mcp_override_args(servers);
    args.extend(codex_app_server_args());
    args
}

/// The initialize handshake params. Only clientInfo identification is
/// sent: no capabilities opt-ins, and (ADR 0006) no credential material
/// of any kind is read or attached here.
pub(super) fn initialize_params() -> Value {
    json!({
        "clientInfo": {
            "name": "kumo_bot",
            "title": "KumoBot",
            "version": env!("CARGO_PKG_VERSION"),
        }
    })
}

/// Serialize one wire message as a single NDJSON line.
pub(super) fn encode_message(value: &Value) -> String {
    format!("{value}\n")
}

/// Parse one NDJSON line; empty/garbage lines yield None and are skipped
/// by the reader (their content is never logged).
pub(super) fn parse_line(line: &str) -> Option<Value> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str(trimmed).ok()
}

/// How one inbound wire message is routed.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum MessageKind {
    /// Response to one of our requests, keyed by numeric id.
    Response { id: i64 },
    /// Server notification (method, no id).
    Notification { method: String },
    /// Server-initiated request (method + id); the id is echoed verbatim.
    ServerRequest { id: Value, method: String },
}

pub(super) fn classify_message(value: &Value) -> Option<MessageKind> {
    let method = value.get("method").and_then(Value::as_str);
    let raw_id = value.get("id");
    match (method, raw_id) {
        (Some(m), Some(id)) => Some(MessageKind::ServerRequest {
            id: id.clone(),
            method: m.to_string(),
        }),
        (Some(m), None) => Some(MessageKind::Notification {
            method: m.to_string(),
        }),
        (None, Some(id)) => {
            let parsed = id
                .as_i64()
                .or_else(|| id.as_str().and_then(|s| s.trim().parse::<i64>().ok()));
            match parsed {
                Some(i) => Some(MessageKind::Response { id: i }),
                None => {
                    debug!("codex app-server response with non-numeric id dropped");
                    None
                }
            }
        }
        (None, None) => None,
    }
}

fn process_failed(message: String) -> ExternalError {
    ExternalError::ProcessFailed {
        code: None,
        message,
    }
}

/// Keywords that mark a key=value / key: value pair as credential-shaped
/// (MINOR-4). Matching is scoped to the part before the separator.
const SENSITIVE_MARKERS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "authorization",
    "credential",
];

fn scrub_token(token: &str) -> String {
    let Some(sep) = token.find(['=', ':']) else {
        return token.to_string();
    };
    let key = token[..sep].to_ascii_lowercase();
    if SENSITIVE_MARKERS.iter().any(|m| key.contains(m)) {
        format!("{}{}***", &token[..sep], &token[sep..sep + 1])
    } else {
        token.to_string()
    }
}

/// Make arbitrary child/server text safe to log or surface: control
/// characters become spaces, credential-shaped values are masked, and
/// the result is truncated to `limit` chars (MINOR-4).
pub(super) fn sanitize_log_text(text: &str, limit: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut masked = String::with_capacity(cleaned.len());
    let mut first = true;
    for token in cleaned.split_whitespace() {
        if !first {
            masked.push(' ');
        }
        first = false;
        masked.push_str(&scrub_token(token));
    }
    if masked.chars().count() > limit {
        let head: String = masked.chars().take(limit).collect();
        format!("{head}...")
    } else {
        masked
    }
}

/// Environment keys the codex child legitimately needs (MINOR-4): PATH
/// for the npm shim/node, home/AppData dirs and CODEX_HOME for its own
/// login session, and the handful of OS/terminal basics. Everything
/// else in the daemon environment (other providers' secrets included)
/// stays behind. Compared case-insensitively for Windows.
const CHILD_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "PATHEXT",
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "SystemRoot",
    "WINDIR",
    "TEMP",
    "TMP",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "SHELL",
    "COMSPEC",
    "USERNAME",
    "USER",
    "OS",
    "HOMEDRIVE",
    "HOMEPATH",
    "CODEX_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];

pub(super) fn filtered_child_env<I>(vars: I) -> Vec<(OsString, OsString)>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    vars.into_iter()
        .filter(|(key, _)| {
            let key = key.to_string_lossy();
            CHILD_ENV_ALLOWLIST
                .iter()
                .any(|a| a.eq_ignore_ascii_case(&key))
        })
        .collect()
}

/// Spawn the codex child with the same OS-command construction as the
/// ACP transport (Windows .cmd shim via cmd.exe /C) but a cleared,
/// allowlisted environment instead of the daemon's full one.
fn spawn_codex_child(
    binary: &Path,
    args: &[String],
    cwd: Option<&Path>,
) -> std::io::Result<Child> {
    let mut cmd = crate::acp::build_os_command(binary, args);
    cmd.env_clear();
    for (key, value) in filtered_child_env(std::env::vars_os()) {
        cmd.env(key, value);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = cwd {
        if dir.exists() {
            cmd.current_dir(dir);
        }
    }
    cmd.spawn()
}

/// Kill a Windows process tree by pid ('taskkill /PID <pid> /T /F').
/// Best-effort: any spawn/wait failure is ignored because the caller
/// still kills the direct child afterwards.
#[cfg(windows)]
async fn kill_windows_tree(pid: u32) {
    if let Ok(mut proc) = tokio::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        let _ = tokio::time::timeout(TERMINATE_TIMEOUT, proc.wait()).await;
    }
}

/// Cloneable write end of the child stdin, used by the turn loop and by
/// turn cancellation (turn/interrupt) from another task.
#[derive(Clone)]
pub(super) struct CodexClientHandle {
    stdin: Arc<Mutex<ChildStdin>>,
    next_id: Arc<AtomicI64>,
}

impl CodexClientHandle {
    fn alloc_id(&self) -> i64 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }

    pub(super) async fn send_value(&self, value: &Value) -> ExternalResult<()> {
        let line = encode_message(value);
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| process_failed(format!("codex app-server stdin write failed: {e}")))?;
        stdin.flush().await.map_err(|e| {
            process_failed(format!("codex app-server stdin flush failed: {e}"))
        })?;
        Ok(())
    }

    pub(super) async fn notify(&self, method: &str, params: Value) -> ExternalResult<()> {
        self.send_value(&json!({ "method": method, "params": params }))
            .await
    }

    /// Fire-and-forget request (used for turn/interrupt during cancel):
    /// allocates an id but never awaits the response.
    pub(super) async fn request_fire_and_forget(
        &self,
        method: &str,
        params: Value,
    ) -> ExternalResult<()> {
        let id = self.alloc_id();
        self.send_value(&json!({ "method": method, "id": id, "params": params }))
            .await
    }
}

/// One live codex app-server child plus its single reader task. Responses
/// are routed to pending oneshots; notifications and server requests are
/// forwarded verbatim (as Value) to the single event consumer.
pub(super) struct CodexAppServerClient {
    child: Arc<Mutex<Child>>,
    handle: CodexClientHandle,
    pending: Arc<Mutex<HashMap<i64, oneshot::Sender<ExternalResult<Value>>>>>,
    event_rx: Mutex<Option<mpsc::UnboundedReceiver<Value>>>,
}

impl std::fmt::Debug for CodexAppServerClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodexAppServerClient").finish_non_exhaustive()
    }
}

impl CodexAppServerClient {
    #[cfg(test)]
    pub(super) async fn spawn(binary: &Path, cwd: Option<&Path>) -> ExternalResult<Self> {
        Self::spawn_with_mcp(binary, cwd, &[]).await
    }

    pub(super) async fn spawn_with_mcp(
        binary: &Path,
        cwd: Option<&Path>,
        mcp_servers: &[McpServerConfig],
    ) -> ExternalResult<Self> {
        let args = codex_app_server_args_with_mcp(mcp_servers);
        let mut child = spawn_codex_child(binary, &args, cwd).map_err(|e| {
            process_failed(format!("failed to spawn 'codex app-server': {e}"))
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| process_failed("codex app-server stdin unavailable".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| process_failed("codex app-server stdout unavailable".to_string()))?;
        let stderr = child.stderr.take();

        // Drain stderr so the child can never block on a full pipe; lines
        // are debug-logged only, after credential scrubbing and a length
        // cap (mirrors the ACP transport pattern, hardened per MINOR-4).
        if let Some(err_stream) = stderr {
            tokio::spawn(async move {
                let mut lines = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let safe = sanitize_log_text(trimmed, LOG_TEXT_LIMIT);
                        debug!(stderr = %safe, "codex app-server stderr");
                    }
                }
            });
        }

        let pending: Arc<Mutex<HashMap<i64, oneshot::Sender<ExternalResult<Value>>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let (events_tx, events_rx) = mpsc::unbounded_channel::<Value>();
        {
            let pending = Arc::clone(&pending);
            tokio::spawn(async move {
                // Byte-oriented reading (MINOR-2): one invalid-UTF8 or
                // over-long line must not silently kill the whole reader
                // or misreport the failure cause to pending requests.
                let mut reader = BufReader::with_capacity(64 * 1024, stdout);
                let mut buf: Vec<u8> = Vec::with_capacity(64 * 1024);
                let mut reader_error: Option<String> = None;
                loop {
                    buf.clear();
                    match reader.read_until(b'\n', &mut buf).await {
                        Ok(0) => break,
                        Ok(_) => {
                            if buf.len() > MAX_LINE_BYTES {
                                warn!(
                                    bytes = buf.len(),
                                    "codex app-server stdout line exceeded limit; skipped"
                                );
                                continue;
                            }
                            let line = String::from_utf8_lossy(&buf);
                            let Some(value) = parse_line(&line) else {
                                continue;
                            };
                            match classify_message(&value) {
                                Some(MessageKind::Response { id }) => {
                                    let tx = pending.lock().await.remove(&id);
                                    if let Some(tx) = tx {
                                        let _ = tx.send(Ok(value));
                                    }
                                }
                                Some(MessageKind::Notification { .. })
                                | Some(MessageKind::ServerRequest { .. }) => {
                                    let _ = events_tx.send(value);
                                }
                                None => {}
                            }
                        }
                        Err(err) => {
                            reader_error = Some(format!(
                                "codex app-server stdout reader failed: {err}"
                            ));
                            break;
                        }
                    }
                }
                // Child stdout closed (or the reader failed): fail every
                // waiter instead of letting them run into their request
                // timeouts, reporting the real cause when there is one.
                let failure = reader_error.unwrap_or_else(|| {
                    "codex app-server process exited".to_string()
                });
                let mut guard = pending.lock().await;
                for (_, tx) in guard.drain() {
                    let _ = tx.send(Err(process_failed(failure.clone())));
                }
            });
        }

        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            handle: CodexClientHandle {
                stdin: Arc::new(Mutex::new(stdin)),
                next_id: Arc::new(AtomicI64::new(1)),
            },
            pending,
            event_rx: Mutex::new(Some(events_rx)),
        })
    }

    pub(super) fn handle(&self) -> CodexClientHandle {
        self.handle.clone()
    }

    /// Take the notification stream (exactly one consumer per client).
    pub(super) async fn take_events(&self) -> Option<mpsc::UnboundedReceiver<Value>> {
        self.event_rx.lock().await.take()
    }

    /// Send one request and await its response (60s budget). On an error
    /// response the server code is surfaced and the message is scrubbed
    /// and capped before it can reach a log or the UI (MINOR-4).
    pub(super) async fn request(&self, method: &str, params: Value) -> ExternalResult<Value> {
        let id = self.handle.alloc_id();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        if let Err(err) = self
            .handle
            .send_value(&json!({ "method": method, "id": id, "params": params }))
            .await
        {
            self.pending.lock().await.remove(&id);
            return Err(err);
        }
        let response = match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(response)) => response?,
            Ok(Err(_)) => {
                return Err(process_failed(format!(
                    "codex app-server request '{method}' response channel closed"
                )));
            }
            Err(_) => {
                self.pending.lock().await.remove(&id);
                return Err(process_failed(format!(
                    "codex app-server request '{method}' timed out"
                )));
            }
        };
        if let Some(error) = response.get("error").filter(|e| !e.is_null()) {
            let code = error.get("code").and_then(Value::as_i64);
            let message = sanitize_log_text(
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown app-server error"),
                LOG_TEXT_LIMIT,
            );
            return Err(ExternalError::ProcessFailed {
                code: code.and_then(|c| i32::try_from(c).ok()),
                message: format!("codex app-server '{method}' error {code:?}: {message}"),
            });
        }
        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    }

    /// The single initialize handshake followed by initialized.
    pub(super) async fn initialize(&self) -> ExternalResult<()> {
        self.request("initialize", initialize_params()).await?;
        self.handle.notify("initialized", json!({})).await
    }

    /// Terminate the child (and, on Windows, its whole process tree).
    ///
    /// BLOCKER-1: the npm 'codex' install spawns node as a grandchild of
    /// cmd.exe, so killing only the direct child orphans the real
    /// app-server process. On Windows the tree is killed with
    /// 'taskkill /PID <pid> /T /F' first; the direct-child kill remains
    /// as the fallback everywhere. The wait is bounded (MAJOR-4) so a
    /// wedged child can never hang the turn or shutdown forever.
    /// Best-effort synchronous kill of the direct child, for Drop paths
    /// with no runtime available to spawn the full terminate (BLOCKER-2
    /// fallback). The Windows process tree is then not walked; the
    /// runtime-available path always goes through terminate().
    pub(super) fn kill_child_sync(&self) {
        if let Ok(mut child) = self.child.try_lock() {
            let _ = child.start_kill();
        }
    }

    pub(super) async fn terminate(&self) {
        let mut child = self.child.lock().await;
        #[cfg(windows)]
        if let Some(pid) = child.id() {
            kill_windows_tree(pid).await;
        }
        let _ = child.kill().await;
        match tokio::time::timeout(TERMINATE_TIMEOUT, child.wait()).await {
            Ok(_) => {}
            Err(_) => {
                warn!(
                    pid = ?child.id(),
                    "codex app-server child did not exit after kill; abandoning wait"
                );
            }
        }
    }
}
