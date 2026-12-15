use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use kumo_proto::{ApprovalKind, ApprovalStatus};
use serde_json::{json, Map, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::sync::Notify;
use tracing::debug;

use crate::ExternalAgentEvent;

use super::command::{apply_allowlisted_env, build_os_command, normalize_absolute_cwd};
use super::permission::{request_tool_approval_and_wait, AcpPermissionContext};
use super::transport::EventSink;

use std::sync::OnceLock;

/// Roots the reverse (agent-to-client) filesystem and terminal handlers
/// must never touch: the daemon data dir (Vault key material, the
/// isolated-profile tree) is registered once at bootstrap, because the
/// ACP transport's reverse context is built deep inside the spawn chain
/// that does not carry the data dir. Tests run without a registration and
/// keep the historical behaviour.
static PROTECTED_ROOTS: OnceLock<StdMutex<Vec<PathBuf>>> = OnceLock::new();

/// Register absolute, canonicalized roots that reverse fs/terminal must
/// refuse. Called once by the daemon when it binds its data dir.
pub(crate) fn set_protected_roots(roots: Vec<PathBuf>) {
    let mut normalized = Vec::new();
    for root in roots {
        let root = normalize_absolute_cwd(&root);
        let canonical = std::fs::canonicalize(&root).unwrap_or(root);
        if !normalized.contains(&canonical) {
            normalized.push(canonical);
        }
    }
    let slot = PROTECTED_ROOTS.get_or_init(|| StdMutex::new(Vec::new()));
    if let Ok(mut list) = slot.lock() {
        *list = normalized;
    }
}

/// Refuse a path that resolves inside a registered protected root.
fn ensure_outside_protected(root: &Path, resolved: &Path) -> Result<(), ReverseError> {
    let Some(list) = PROTECTED_ROOTS.get() else {
        return Ok(());
    };
    let Ok(list) = list.lock() else {
        return Ok(());
    };
    let canonical_resolved =
        std::fs::canonicalize(resolved).unwrap_or_else(|_| resolved.to_path_buf());
    for protected in list.iter() {
        if canonical_resolved.starts_with(protected) || root.starts_with(protected) {
            return Err(ReverseError::permission_denied());
        }
    }
    Ok(())
}

// Reverse (agent-to-client) method handlers: fs/*, terminal/*, elicitation/create.
// Every handler runs on its own spawned task; the transport reader never blocks on us.

pub(super) const MAX_READ_BYTES: usize = 8 * 1024 * 1024;
pub(super) const DEFAULT_TERMINAL_OUTPUT_LIMIT: usize = 1024 * 1024;
pub(super) const MAX_TERMINAL_OUTPUT_LIMIT: usize = 16 * 1024 * 1024;

const JSONRPC_INVALID_PARAMS: i64 = -32602;
const JSONRPC_INTERNAL_ERROR: i64 = -32603;
const JSONRPC_PERMISSION_DENIED: i64 = -32001;

static NEXT_TERMINAL_ID: AtomicU64 = AtomicU64::new(1);

/// Error returned to the agent as a JSON-RPC error object.
#[derive(Debug, Clone)]
pub(super) struct ReverseError {
    pub(super) code: i64,
    pub(super) message: String,
    pub(super) data: Option<Value>,
}

impl ReverseError {
    pub(super) fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: JSONRPC_INVALID_PARAMS,
            message: message.into(),
            data: None,
        }
    }
    pub(super) fn internal(message: impl Into<String>) -> Self {
        Self {
            code: JSONRPC_INTERNAL_ERROR,
            message: message.into(),
            data: None,
        }
    }
    pub(super) fn permission_denied() -> Self {
        Self {
            code: JSONRPC_PERMISSION_DENIED,
            message: "permission denied".to_string(),
            data: None,
        }
    }
}

type TerminalRegistry = Arc<StdMutex<HashMap<String, Arc<TerminalEntry>>>>;

/// Shared context for reverse handlers. `session_cwd` is the confinement
/// root for fs and terminal cwd checks: it is the session's own working
/// directory (the same value the session was created with), NOT the
/// daemon's global workspace root — a bot whose working directory lives
/// outside the global root must still reach its own files, and must
/// still be refused everything outside its session directory.
/// Permission is only an approval gate.
#[derive(Clone)]
pub(super) struct ReverseContext {
    permission: Option<AcpPermissionContext>,
    session_cwd: PathBuf,
    event_tx: EventSink,
    terminals: TerminalRegistry,
}

impl ReverseContext {
    pub(super) fn new(
        permission: Option<AcpPermissionContext>,
        session_cwd: PathBuf,
        event_tx: EventSink,
    ) -> Self {
        Self {
            permission,
            session_cwd: normalize_absolute_cwd(&session_cwd),
            event_tx,
            terminals: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    pub(super) fn event_tx(&self) -> Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>> {
        super::transport::current_event_sink(&self.event_tx)
    }
}

#[derive(Debug, Clone)]
struct TerminalExit {
    exit_code: Option<i32>,
    signal: Option<String>,
}

struct TerminalEntry {
    child: Arc<StdMutex<Option<tokio::process::Child>>>,
    output: Arc<StdMutex<Vec<u8>>>,
    truncated: Arc<AtomicBool>,
    exit_status: Arc<StdMutex<Option<TerminalExit>>>,
}

impl TerminalEntry {
    fn exit_json(&self) -> Option<Value> {
        let info = self.exit_status.lock().ok().and_then(|g| g.clone());
        info.map(|e| json!({ "exitCode": e.exit_code, "signal": e.signal }))
    }
}

pub(super) fn is_reverse_method(method: &str) -> bool {
    matches!(
        method,
        "elicitation/create"
            | "fs/read_text_file"
            | "fs/write_text_file"
            | "terminal/create"
            | "terminal/output"
            | "terminal/wait_for_exit"
            | "terminal/kill"
            | "terminal/release"
    )
}

/// Dispatch one reverse request. cancel_notify lets pending approvals unwind
/// when the ACP client is cancelled or dropped.
pub(super) async fn handle_reverse_request(
    ctx: &ReverseContext,
    method: &str,
    params: Value,
    cancel_notify: &Notify,
) -> Result<Value, ReverseError> {
    match method {
        "fs/read_text_file" => fs_read_text_file(ctx, &params).await,
        "fs/write_text_file" => fs_write_text_file(ctx, &params, cancel_notify).await,
        "terminal/create" => terminal_create(ctx, &params, cancel_notify).await,
        "terminal/output" => terminal_output(ctx, &params),
        "terminal/wait_for_exit" => terminal_wait_for_exit(ctx, &params).await,
        "terminal/kill" => terminal_kill(ctx, &params),
        "terminal/release" => terminal_release(ctx, &params),
        "elicitation/create" => elicitation_create(ctx, &params, cancel_notify).await,
        other => Err(ReverseError::invalid_params(format!(
            "unsupported reverse method: {other}"
        ))),
    }
}

/// Ask the user through the approval gate.
///
/// Every reverse request is created explicit-none: the external agent owns its
/// payload, so no durable `tool_policies` grant may ever be derived from it
/// (V7/M4). A pending request therefore always prompts; the ACP adapter's own
/// `allow_always` option is honored only as the in-memory session cache in
/// `permission.rs`.
async fn request_approval(
    ctx: &ReverseContext,
    cancel_notify: &Notify,
    kind: ApprovalKind,
    summary: String,
    payload: Value,
) -> ApprovalStatus {
    if let Some(tx) = ctx.event_tx() {
        let _ = tx
            .send(ExternalAgentEvent::ApprovalNeeded {
                summary: summary.clone(),
                payload: payload.clone(),
            })
            .await;
    }
    let Some(perm) = &ctx.permission else {
        if let Some(tx) = ctx.event_tx() {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalDeclined {
                    summary,
                    reason: Some("approval gate unavailable".to_string()),
                })
                .await;
        }
        return ApprovalStatus::Denied;
    };
    let status = request_tool_approval_and_wait(
        &perm.approval_gate,
        Some(perm.bot_id.clone()),
        kind,
        summary.clone(),
        payload,
        perm.timeout,
        cancel_notify,
        None,
    )
    .await;
    if status != ApprovalStatus::Approved {
        if let Some(tx) = ctx.event_tx() {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalDeclined {
                    summary,
                    reason: Some(format!("{status:?}")),
                })
                .await;
        }
    }
    status
}

fn require_approved(status: ApprovalStatus) -> Result<(), ReverseError> {
    if status == ApprovalStatus::Approved {
        Ok(())
    } else {
        Err(ReverseError::permission_denied())
    }
}

fn required_str(params: &Value, field: &str) -> Result<String, ReverseError> {
    params
        .get(field)
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| {
            ReverseError::invalid_params(format!("missing or invalid string field: {field}"))
        })
}

// ---- Workspace confinement ----

/// Resolve an existing path and require it to stay inside root after
/// canonicalization, so symlink escapes are rejected.
pub(super) fn confine_existing(root: &Path, requested: &Path) -> Result<PathBuf, ReverseError> {
    if !requested.is_absolute() {
        return Err(ReverseError::invalid_params(format!(
            "path must be absolute: {}",
            requested.display()
        )));
    }
    let root_c = normalize_absolute_cwd(root);
    let target_c = std::fs::canonicalize(requested)
        .map(|p| normalize_absolute_cwd(&p))
        .map_err(|e| {
            ReverseError::invalid_params(format!(
                "path is not accessible: {} ({e})",
                requested.display()
            ))
        })?;
    if target_c.strip_prefix(&root_c).is_ok() {
        Ok(target_c)
    } else {
        Err(ReverseError::invalid_params(format!(
            "path is outside the session working directory: {}",
            requested.display()
        )))
    }
}

/// Resolve a (possibly not yet existing) write target inside root.
/// The longest existing ancestor is canonicalized and checked, then the
/// remaining suffix is joined with ParentDir components clamped so the
/// result can never climb above that ancestor.
pub(super) fn confine_for_write(root: &Path, requested: &Path) -> Result<PathBuf, ReverseError> {
    if !requested.is_absolute() {
        return Err(ReverseError::invalid_params(format!(
            "path must be absolute: {}",
            requested.display()
        )));
    }
    let root_c = normalize_absolute_cwd(root);
    let mut ancestor = requested.to_path_buf();
    while !ancestor.exists() {
        match ancestor.parent() {
            Some(parent) => ancestor = parent.to_path_buf(),
            None => {
                return Err(ReverseError::invalid_params(
                    "path has no existing ancestor",
                ))
            }
        }
    }
    let ancestor_c = std::fs::canonicalize(&ancestor)
        .map(|p| normalize_absolute_cwd(&p))
        .map_err(|e| {
            ReverseError::invalid_params(format!(
                "path is not accessible: {} ({e})",
                requested.display()
            ))
        })?;
    if ancestor_c.strip_prefix(&root_c).is_err() {
        return Err(ReverseError::invalid_params(format!(
            "path is outside the session working directory: {}",
            requested.display()
        )));
    }
    let suffix = requested.strip_prefix(&ancestor).unwrap_or(Path::new(""));
    let mut target = ancestor_c.clone();
    for component in suffix.components() {
        use std::path::Component;
        match component {
            Component::Normal(part) => target.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if target == ancestor_c || !target.pop() {
                    return Err(ReverseError::invalid_params(
                        "path escapes the session working directory",
                    ));
                }
            }
            _ => {
                return Err(ReverseError::invalid_params(
                    "path contains a non-filesystem component",
                ))
            }
        }
    }
    Ok(target)
}

// ---- fs/read_text_file and fs/write_text_file ----

fn take_char_prefix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

async fn fs_read_text_file(ctx: &ReverseContext, params: &Value) -> Result<Value, ReverseError> {
    let path = PathBuf::from(required_str(params, "path")?);
    let target = confine_existing(&ctx.session_cwd, &path)?;
    ensure_outside_protected(&ctx.session_cwd, &target)?;
    let start_line = params
        .get("line")
        .and_then(|v| v.as_u64())
        .unwrap_or(1)
        .max(1);
    let line_limit = params.get("limit").and_then(|v| v.as_u64());
    let file = tokio::fs::File::open(&target)
        .await
        .map_err(|e| ReverseError::internal(format!("failed to open {}: {e}", target.display())))?;
    let mut reader = BufReader::new(file);
    let mut content = String::new();
    let mut line_no: u64 = 0;
    let mut collected: u64 = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await.map_err(|e| {
            ReverseError::internal(format!("failed to read {}: {e}", target.display()))
        })?;
        if n == 0 {
            break;
        }
        line_no += 1;
        if line_no < start_line {
            continue;
        }
        if content.len() >= MAX_READ_BYTES {
            break;
        }
        content.push_str(take_char_prefix(&line, MAX_READ_BYTES - content.len()));
        collected += 1;
        if let Some(limit) = line_limit {
            if collected >= limit {
                break;
            }
        }
    }
    Ok(json!({ "content": content }))
}

async fn fs_write_text_file(
    ctx: &ReverseContext,
    params: &Value,
    cancel_notify: &Notify,
) -> Result<Value, ReverseError> {
    let path = PathBuf::from(required_str(params, "path")?);
    let content = required_str(params, "content")?;
    let target = confine_for_write(&ctx.session_cwd, &path)?;
    ensure_outside_protected(&ctx.session_cwd, &target)?;
    let summary = format!("Write text file: {}", target.display());
    let status = request_approval(
        ctx,
        cancel_notify,
        ApprovalKind::FsWrite,
        summary,
        params.clone(),
    )
    .await;
    require_approved(status)?;
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| {
            ReverseError::internal(format!(
                "failed to create parent directory {}: {e}",
                parent.display()
            ))
        })?;
    }
    // Re-resolve after directory creation and approval wait, then write.
    let target = confine_for_write(&ctx.session_cwd, &target)?;
    ensure_outside_protected(&ctx.session_cwd, &target)?;
    tokio::fs::write(&target, content).await.map_err(|e| {
        ReverseError::internal(format!("failed to write {}: {e}", target.display()))
    })?;
    Ok(json!({}))
}

// ---- terminal/* ----

/// Deterministic candidate for a `terminal/create` approval: the program plus
/// its argv joined by single spaces, with no shell quoting. A grant recorded
/// against this candidate therefore names the exact command line the user
/// approved (`git push --force`), never the bare program (`git`, which would
/// also wave through `git status`/`git clean`). An empty argv keeps the
/// program unchanged.
fn terminal_candidate(command: &str, args: &[String]) -> String {
    if args.is_empty() {
        command.to_string()
    } else {
        format!("{command} {}", args.join(" "))
    }
}

/// Approval payload for a `terminal/create` request: the original params with
/// `command` replaced by the combined candidate, so the gate derives the
/// durable identity from the same string the user sees and approves. Only the
/// approval payload is rewritten; execution still uses the separate
/// program/argv pair.
fn terminal_approval_payload(params: &Value, candidate: &str) -> Value {
    let mut payload = params.clone();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("command".to_string(), json!(candidate));
        return payload;
    }
    json!({ "command": candidate })
}

fn parse_terminal_env(params: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    match params.get("env") {
        Some(Value::Array(items)) => {
            for item in items {
                let name = item.get("name").and_then(|v| v.as_str());
                let value = item.get("value").and_then(|v| v.as_str()).unwrap_or("");
                if let Some(name) = name {
                    out.push((name.to_string(), value.to_string()));
                }
            }
        }
        Some(Value::Object(map)) => {
            for (name, value) in map {
                if let Some(value) = value.as_str() {
                    out.push((name.clone(), value.to_string()));
                }
            }
        }
        _ => {}
    }
    out
}

fn append_output(
    output: &Arc<StdMutex<Vec<u8>>>,
    truncated: &Arc<AtomicBool>,
    limit: usize,
    chunk: &[u8],
) {
    if let Ok(mut buf) = output.lock() {
        buf.extend_from_slice(chunk);
        if buf.len() > limit {
            let excess = buf.len() - limit;
            buf.drain(..excess);
            truncated.store(true, Ordering::SeqCst);
        }
    }
}

async fn pump_output<R: AsyncRead + Unpin>(
    mut reader: R,
    output: Arc<StdMutex<Vec<u8>>>,
    truncated: Arc<AtomicBool>,
    limit: usize,
) {
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => append_output(&output, &truncated, limit, &buf[..n]),
        }
    }
}

fn exit_info_from_status(status: &std::process::ExitStatus) -> TerminalExit {
    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map(|s| format!("SIG{s}"))
    };
    #[cfg(not(unix))]
    let signal: Option<String> = None;
    TerminalExit {
        exit_code: status.code(),
        signal,
    }
}

fn spawn_exit_watcher(entry: Arc<TerminalEntry>) {
    tokio::spawn(async move {
        loop {
            let polled = {
                let mut guard = entry.child.lock().ok();
                match guard.as_mut().and_then(|c| c.as_mut()) {
                    Some(child) => child.try_wait(),
                    None => Ok(None),
                }
            };
            match polled {
                Ok(Some(status)) => {
                    let info = exit_info_from_status(&status);
                    if let Ok(mut slot) = entry.exit_status.lock() {
                        *slot = Some(info);
                    }
                    break;
                }
                Ok(None) => tokio::time::sleep(Duration::from_millis(25)).await,
                Err(err) => {
                    debug!(error = %err, "terminal exit poll failed");
                    if let Ok(mut slot) = entry.exit_status.lock() {
                        *slot = Some(TerminalExit {
                            exit_code: None,
                            signal: None,
                        });
                    }
                    break;
                }
            }
        }
    });
}

async fn terminal_create(
    ctx: &ReverseContext,
    params: &Value,
    cancel_notify: &Notify,
) -> Result<Value, ReverseError> {
    let command_str = required_str(params, "command")?;
    if command_str.trim().is_empty() {
        return Err(ReverseError::invalid_params("command must not be empty"));
    }
    let args: Vec<String> = params
        .get("args")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let env_pairs = parse_terminal_env(params);
    let cwd = match params.get("cwd").and_then(|v| v.as_str()) {
        Some(raw) => {
            let resolved = confine_existing(&ctx.session_cwd, Path::new(raw))?;
            ensure_outside_protected(&ctx.session_cwd, &resolved)?;
            let meta = std::fs::metadata(&resolved).map_err(|e| {
                ReverseError::internal(format!("terminal cwd is not accessible: {e}"))
            })?;
            if !meta.is_dir() {
                return Err(ReverseError::invalid_params(
                    "terminal cwd must be a directory",
                ));
            }
            resolved
        }
        None => ctx.session_cwd.clone(),
    };
    let byte_limit = params
        .get("outputByteLimit")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0)
        .map(|v| (v as usize).min(MAX_TERMINAL_OUTPUT_LIMIT))
        .unwrap_or(DEFAULT_TERMINAL_OUTPUT_LIMIT);
    let candidate = terminal_candidate(&command_str, &args);
    // The combined command line is display evidence only: the user sees the
    // exact program + argv that will run. The approval row is explicit-none
    // (external agents carry no trusted tool identity), so an always click
    // stands as allow-once and never becomes a native shell policy.
    let approval_payload = terminal_approval_payload(params, &candidate);
    let status = request_approval(
        ctx,
        cancel_notify,
        ApprovalKind::ShellExec,
        format!("Run command: {candidate}"),
        approval_payload,
    )
    .await;
    require_approved(status)?;
    let mut cmd = build_os_command(Path::new(&command_str), &args);
    // Same regime as the ACP child itself: the daemon environment is
    // inherited only through the allowlist, and the terminal's own env
    // pairs are the sanctioned overlay. Otherwise a promptless
    // `powershell -c $env:KUMO_MASTER_KEY` would read Vault key material.
    let overlay: std::collections::BTreeMap<String, String> = env_pairs.into_iter().collect();
    apply_allowlisted_env(&mut cmd, &overlay);
    cmd.current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| ReverseError::internal(format!("failed to start terminal command: {e}")))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| ReverseError::internal("terminal stdout was not captured"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| ReverseError::internal("terminal stderr was not captured"))?;
    let entry = Arc::new(TerminalEntry {
        child: Arc::new(StdMutex::new(Some(child))),
        output: Arc::new(StdMutex::new(Vec::new())),
        truncated: Arc::new(AtomicBool::new(false)),
        exit_status: Arc::new(StdMutex::new(None)),
    });
    tokio::spawn(pump_output(
        stdout,
        Arc::clone(&entry.output),
        Arc::clone(&entry.truncated),
        byte_limit,
    ));
    tokio::spawn(pump_output(
        stderr,
        Arc::clone(&entry.output),
        Arc::clone(&entry.truncated),
        byte_limit,
    ));
    spawn_exit_watcher(Arc::clone(&entry));
    let serial = NEXT_TERMINAL_ID.fetch_add(1, Ordering::SeqCst);
    let terminal_id = format!("term_{}_{}", std::process::id(), serial);
    if let Ok(mut map) = ctx.terminals.lock() {
        map.insert(terminal_id.clone(), entry);
    }
    Ok(json!({ "terminalId": terminal_id }))
}

fn lookup_terminal(
    ctx: &ReverseContext,
    params: &Value,
) -> Result<Arc<TerminalEntry>, ReverseError> {
    let terminal_id = required_str(params, "terminalId")?;
    ctx.terminals
        .lock()
        .ok()
        .and_then(|map| map.get(&terminal_id).cloned())
        .ok_or_else(|| ReverseError::invalid_params(format!("unknown terminalId: {terminal_id}")))
}

fn terminal_output(ctx: &ReverseContext, params: &Value) -> Result<Value, ReverseError> {
    let entry = lookup_terminal(ctx, params)?;
    let bytes = entry.output.lock().map(|g| g.clone()).unwrap_or_default();
    let mut obj = Map::new();
    obj.insert(
        "output".to_string(),
        Value::String(String::from_utf8_lossy(&bytes).into_owned()),
    );
    obj.insert(
        "truncated".to_string(),
        Value::Bool(entry.truncated.load(Ordering::SeqCst)),
    );
    if let Some(exit) = entry.exit_json() {
        obj.insert("exitStatus".to_string(), exit);
    }
    Ok(Value::Object(obj))
}

async fn wait_for_terminal_exit(entry: &TerminalEntry) -> TerminalExit {
    loop {
        if let Ok(slot) = entry.exit_status.lock() {
            if let Some(info) = slot.as_ref() {
                return info.clone();
            }
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn terminal_wait_for_exit(
    ctx: &ReverseContext,
    params: &Value,
) -> Result<Value, ReverseError> {
    let entry = lookup_terminal(ctx, params)?;
    let info = wait_for_terminal_exit(&entry).await;
    Ok(json!({ "exitCode": info.exit_code, "signal": info.signal }))
}

fn kill_terminal(entry: &TerminalEntry) {
    if let Ok(mut guard) = entry.child.lock() {
        if let Some(child) = guard.as_mut() {
            let _ = child.start_kill();
        }
    }
}

fn terminal_kill(ctx: &ReverseContext, params: &Value) -> Result<Value, ReverseError> {
    let entry = lookup_terminal(ctx, params)?;
    kill_terminal(&entry);
    Ok(json!({}))
}

fn terminal_release(ctx: &ReverseContext, params: &Value) -> Result<Value, ReverseError> {
    let terminal_id = required_str(params, "terminalId")?;
    let removed = ctx
        .terminals
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&terminal_id));
    let entry = removed.ok_or_else(|| {
        ReverseError::invalid_params(format!("unknown terminalId: {terminal_id}"))
    })?;
    kill_terminal(&entry);
    Ok(json!({}))
}

// ---- elicitation/create (form mode) ----

fn default_value_for_property(prop: &Value) -> Option<Value> {
    if let Some(def) = prop.get("default") {
        return Some(def.clone());
    }
    if let Some(first) = prop
        .get("enum")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
    {
        return Some(first.clone());
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(variant) = prop
            .get(key)
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
        {
            if let Some(value) = default_value_for_property(variant) {
                return Some(value);
            }
        }
    }
    match prop.get("type").and_then(|v| v.as_str()) {
        Some("string") => Some(json!("")),
        Some("integer") => Some(json!(0)),
        Some("number") => Some(json!(0.0)),
        Some("boolean") => Some(json!(false)),
        Some("array") => Some(json!([])),
        _ => None,
    }
}

/// Fill form content from schema defaults, first enum options, and type zeroes.
pub(super) fn build_elicitation_content(params: &Value) -> Value {
    let mut content = Map::new();
    if let Some(props) = params
        .get("requestedSchema")
        .and_then(|s| s.get("properties"))
        .and_then(|p| p.as_object())
    {
        for (key, prop) in props {
            if let Some(value) = default_value_for_property(prop) {
                content.insert(key.clone(), value);
            }
        }
    }
    Value::Object(content)
}

async fn elicitation_create(
    ctx: &ReverseContext,
    params: &Value,
    cancel_notify: &Notify,
) -> Result<Value, ReverseError> {
    let mode = params.get("mode").and_then(|v| v.as_str()).unwrap_or("");
    if mode != "form" {
        return Err(ReverseError::invalid_params(format!(
            "unsupported elicitation mode: {mode}"
        )));
    }
    let message = params
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("Elicitation request")
        .to_string();
    let status = request_approval(
        ctx,
        cancel_notify,
        ApprovalKind::Custom,
        format!("Elicitation: {message}"),
        params.clone(),
    )
    .await;
    Ok(match status {
        ApprovalStatus::Approved => {
            json!({ "action": "accept", "content": build_elicitation_content(params) })
        }
        ApprovalStatus::Expired => json!({ "action": "cancel" }),
        _ => json!({ "action": "decline" }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::ComputerPermissionLevel;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "kumo_acp_reverse_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn confine_existing_allows_inside_and_rejects_outside_and_relative() {
        let root = temp_root("confine");
        let inside = root.join("a.txt");
        std::fs::write(&inside, "hello").unwrap();
        let resolved = confine_existing(&root, &inside).unwrap();
        assert!(resolved.ends_with("a.txt"));
        let outside = root.parent().unwrap().join("outside_secret.txt");
        std::fs::write(&outside, "secret").unwrap();
        assert!(confine_existing(&root, &outside).is_err());
        assert!(confine_existing(&root, Path::new("relative.txt")).is_err());
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn confine_for_write_allows_nested_new_file_and_rejects_escape() {
        let root = temp_root("writeconfine");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let nested = confine_for_write(&root, &root.join("sub/new/file.txt")).unwrap();
        assert!(nested.ends_with(Path::new("sub/new/file.txt").file_name().unwrap()));
        assert!(confine_for_write(&root, &root.join("../escape.txt")).is_err());
        assert!(confine_for_write(&root, Path::new("relative.txt")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn confine_existing_rejects_symlink_escape_when_link_can_be_created() {
        let root = temp_root("symlink");
        let outside_dir = temp_root("symlink_out");
        let outside = outside_dir.join("secret.txt");
        std::fs::write(&outside, "secret").unwrap();
        let link = root.join("link.txt");
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&outside, &link).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&outside, &link).is_ok();
        #[cfg(not(any(unix, windows)))]
        let linked = false;
        if linked {
            assert!(confine_existing(&root, &link).is_err());
        }
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside_dir);
    }

    #[test]
    fn elicitation_content_uses_defaults_first_options_and_type_zeroes() {
        let params = json!({
            "mode": "form",
            "requestedSchema": {
                "type": "object",
                "properties": {
                    "strategy": { "type": "string", "enum": ["conservative", "balanced"] },
                    "depth": { "type": "integer", "default": 3 },
                    "label": { "type": "string" },
                    "enabled": { "type": "boolean" },
                    "mystery": {}
                }
            }
        });
        let content = build_elicitation_content(&params);
        assert_eq!(content["strategy"], json!("conservative"));
        assert_eq!(content["depth"], json!(3));
        assert_eq!(content["label"], json!(""));
        assert_eq!(content["enabled"], json!(false));
        assert!(content.get("mystery").is_none());
    }

    #[tokio::test]
    async fn fs_read_handler_slices_lines_inside_workspace() {
        let root = temp_root("readslice");
        std::fs::write(root.join("notes.txt"), "line1\nline2\nline3\n").unwrap();
        let ctx = ReverseContext::new(None, root.clone(), Arc::new(StdMutex::new(None)));
        let params = json!({ "sessionId": "s1", "path": root.join("notes.txt").to_string_lossy().to_string(), "line": 2, "limit": 1 });
        let out = handle_reverse_request(&ctx, "fs/read_text_file", params, &Notify::new())
            .await
            .unwrap();
        assert_eq!(out["content"], json!("line2\n"));
        let outside = root
            .parent()
            .unwrap()
            .join("definitely_outside_reverse_test.txt");
        let params = json!({ "sessionId": "s1", "path": outside.to_string_lossy().to_string() });
        let err = handle_reverse_request(&ctx, "fs/read_text_file", params, &Notify::new())
            .await
            .unwrap_err();
        assert_eq!(err.code, JSONRPC_INVALID_PARAMS);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn fs_write_is_denied_without_permission_context() {
        let root = temp_root("writedeny");
        let ctx = ReverseContext::new(None, root.clone(), Arc::new(StdMutex::new(None)));
        let target = root.join("new.txt");
        let params = json!({ "sessionId": "s1", "path": target.to_string_lossy().to_string(), "content": "data" });
        let err = handle_reverse_request(&ctx, "fs/write_text_file", params, &Notify::new())
            .await
            .unwrap_err();
        assert_eq!(err.code, JSONRPC_PERMISSION_DENIED);
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn fs_read_is_confined_to_session_cwd_not_global_workspace_root() {
        // Faz 0 regression: confinement used to be the daemon's global
        // workspace root, so a bot whose working_dir lived outside it was
        // refused its own files. The root is now the session cwd itself:
        // inside-the-session passes even when outside the global root,
        // and inside-the-global-root still fails when outside the session.
        let base = temp_root("sessionroot");
        let global_ws = base.join("global_ws");
        let session_cwd = base.join("elsewhere").join("botdir");
        std::fs::create_dir_all(&global_ws).unwrap();
        std::fs::create_dir_all(&session_cwd).unwrap();
        std::fs::write(session_cwd.join("notes.txt"), "bot own file\n").unwrap();
        std::fs::write(global_ws.join("shared.txt"), "global file\n").unwrap();

        let ctx = ReverseContext::new(None, session_cwd.clone(), Arc::new(StdMutex::new(None)));

        let params = json!({
            "sessionId": "s1",
            "path": session_cwd.join("notes.txt").to_string_lossy().to_string(),
        });
        let out = handle_reverse_request(&ctx, "fs/read_text_file", params, &Notify::new())
            .await
            .unwrap();
        assert_eq!(out["content"], json!("bot own file\n"));

        let params = json!({
            "sessionId": "s1",
            "path": global_ws.join("shared.txt").to_string_lossy().to_string(),
        });
        let err = handle_reverse_request(&ctx, "fs/read_text_file", params, &Notify::new())
            .await
            .unwrap_err();
        assert_eq!(err.code, JSONRPC_INVALID_PARAMS);
        assert!(err.message.contains("session working directory"), "{err:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn terminal_candidate_joins_argv_so_grants_never_name_the_bare_program() {
        // V4/F9: a grant recorded against the program name alone (`git`) also
        // waved through `git status`/`git clean`. The approval candidate is
        // the full command line, deterministic spaces, no quoting.
        let force_push = vec!["push".to_string(), "--force".to_string()];
        assert_eq!(terminal_candidate("git", &force_push), "git push --force");
        assert_eq!(
            terminal_candidate("git", &["status".to_string()]),
            "git status"
        );
        assert_eq!(terminal_candidate("git", &[]), "git");
        assert_ne!(
            terminal_candidate("git", &force_push),
            terminal_candidate("git", &["status".to_string()]),
            "sibling subcommands must not share the force-push candidate"
        );
    }

    #[test]
    fn terminal_approval_payload_carries_the_combined_candidate_for_display() {
        let params = json!({
            "sessionId": "s1",
            "command": "git",
            "args": ["push", "--force"],
            "cwd": "C:\\work",
        });
        let candidate = terminal_candidate("git", &["push".to_string(), "--force".to_string()]);
        let payload = terminal_approval_payload(&params, &candidate);
        assert_eq!(payload["command"], json!("git push --force"));
        assert_eq!(payload["cwd"], json!("C:\\work"), "other params survive");
        assert_eq!(payload["args"], json!(["push", "--force"]));
        // The combined line is display evidence; it must never degrade to the
        // bare program (which would describe a broader action than runs).
        assert_ne!(payload["command"], json!("git"));
    }

    #[tokio::test]
    async fn terminal_create_approval_requests_the_combined_command_line() {
        let root = temp_root("terminalrequest");
        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, mut event_rx) = tokio::sync::broadcast::channel(64);
        let gate = kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let perm = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_reverse_terminal".to_string(),
            permission_level: ComputerPermissionLevel::AskAll,
            flight: None,
            db: db.clone(),
            timeout: std::time::Duration::from_secs(10),
            workspace_root: root.clone(),
        };
        let ctx = ReverseContext::new(Some(perm), root.clone(), Arc::new(StdMutex::new(None)));
        // A binary that cannot exist: approval runs first, so the approval
        // identity is observable before the guaranteed spawn failure.
        let params = json!({
            "sessionId": "s_terminal",
            "command": "kumo-reverse-no-such-binary",
            "args": ["push", "--force"],
            "cwd": root.to_string_lossy().to_string(),
        });
        let handler = tokio::spawn(async move {
            let cancel = Notify::new();
            handle_reverse_request(&ctx, "terminal/create", params, &cancel).await
        });

        let env = event_rx.recv().await.expect("approval requested");
        let approval = match env.kind {
            kumo_proto::EventKind::ApprovalRequested { approval } => approval,
            other => panic!("unexpected event: {other:?}"),
        };
        assert_eq!(
            approval.summary,
            "Run command: kumo-reverse-no-such-binary push --force"
        );
        assert_eq!(
            approval.payload["command"],
            json!("kumo-reverse-no-such-binary push --force")
        );

        // V7/M4: external-agent approvals are explicit-none even when the
        // display payload carries a shell-shaped `command`.
        let outcome = gate
            .decide_with_evidence(
                &approval.id,
                kumo_proto::DecideApprovalRequest {
                    decision: kumo_proto::ApprovalDecision::Approve,
                    decided_by: "test-user".into(),
                    reason: None,
                    always: true,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            outcome.evidence,
            kumo_security::PolicyEvidence::ExplicitNone,
            "external-agent terminal approvals must carry no durable identity"
        );
        assert!(
            db.find_tool_policy(Some("bot_reverse_terminal"), "shell_exec")
                .await
                .unwrap()
                .is_none(),
            "an always decision through the reverse path must not write a native shell policy"
        );

        let err = handler.await.unwrap().unwrap_err();
        assert_eq!(
            err.code, JSONRPC_INTERNAL_ERROR,
            "approval passed; only the spawn failed: {err:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn terminal_create_never_reuses_a_durable_grant() {
        let root = temp_root("terminalgrant");
        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, mut event_rx) = tokio::sync::broadcast::channel(64);
        let gate = kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let bot_id = "bot_reverse_grant";
        // Even a policy that matches the exact combined line must not skip the
        // prompt: the reverse bridge is explicit-none, so external-agent
        // approvals can never ride a native shell grant.
        gate.record_tool_policy(
            bot_id,
            "shell_exec",
            "\u{0}kumo-reverse-no-such-binary push --force",
        )
        .await
        .unwrap();
        let perm = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: bot_id.to_string(),
            permission_level: ComputerPermissionLevel::AskAll,
            flight: None,
            db: db.clone(),
            timeout: std::time::Duration::from_secs(10),
            workspace_root: root.clone(),
        };
        let ctx = ReverseContext::new(Some(perm), root.clone(), Arc::new(StdMutex::new(None)));

        let params = json!({
            "sessionId": "s_grant",
            "command": "kumo-reverse-no-such-binary",
            "args": ["push", "--force"],
            "cwd": root.to_string_lossy().to_string(),
        });
        let handler = tokio::spawn(async move {
            let cancel = Notify::new();
            handle_reverse_request(&ctx, "terminal/create", params, &cancel).await
        });
        let env = event_rx
            .recv()
            .await
            .expect("a durable grant must not skip the prompt");
        let approval = match env.kind {
            kumo_proto::EventKind::ApprovalRequested { approval } => approval,
            other => panic!("unexpected event: {other:?}"),
        };
        assert_eq!(
            approval.payload["command"],
            json!("kumo-reverse-no-such-binary push --force")
        );
        gate.decide(
            &approval.id,
            kumo_proto::DecideApprovalRequest {
                decision: kumo_proto::ApprovalDecision::Deny,
                decided_by: "test-user".into(),
                reason: None,
                always: false,
            },
        )
        .await
        .unwrap();
        let err = handler.await.unwrap().unwrap_err();
        assert_eq!(err.code, JSONRPC_PERMISSION_DENIED);
        let _ = std::fs::remove_dir_all(&root);
    }
}
