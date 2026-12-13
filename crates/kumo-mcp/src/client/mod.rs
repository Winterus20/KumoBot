use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use serde_json::Value;
use tokio::process::{Child, ChildStdin};
use tokio::sync::{oneshot, Mutex};
use tokio::task::JoinHandle;

use super::{McpError, McpResult};

mod rpc;
mod transport;

pub(crate) use rpc::call_output_from_result;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

type PendingMap = Arc<StdMutex<HashMap<u64, oneshot::Sender<McpResult<Value>>>>>;

/// One image block carried by an MCP `tools/call` result.
///
/// Kept for non-model channels (the computer frame slot). The model path
/// (`call_tool`) always drops blocks and returns text only. Hard cap,
/// enforced at extraction: at most one block, at most 1 MiB of base64.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpImageBlock {
    pub mime: String,
    pub data_base64: String,
}

/// Output returned by an MCP `tools/call` invocation.
#[derive(Debug, Clone)]
pub struct McpCallOutput {
    pub text: String,
    pub is_error: bool,
    /// At most one block, at most 1 MiB of base64 (see [`McpImageBlock`]).
    pub images: Vec<McpImageBlock>,
    /// The result's `structuredContent`, when the server sent one. Driver
    /// revision/effect/delivery fields live here and cannot be recovered
    /// from `text`.
    pub structured_json: Option<Value>,
}

struct McpClientInner {
    server_id: String,
    stdin: Mutex<ChildStdin>,
    child: StdMutex<Option<Child>>,
    pending: PendingMap,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    reader_task: StdMutex<Option<JoinHandle<()>>>,
    stderr_task: StdMutex<Option<JoinHandle<()>>>,
}

impl Drop for McpClientInner {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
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
        fail_all_pending(
            &self.pending,
            &self.server_id,
            "MCP client dropped before response arrived",
        );
    }
}

/// Standard MCP stdio JSON-RPC 2.0 client managing a single isolated OS child process.
#[derive(Clone)]
pub struct McpClient {
    inner: Arc<McpClientInner>,
    request_timeout: Duration,
}

impl std::fmt::Debug for McpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpClient")
            .field("server_id", &self.inner.server_id)
            .field("alive", &self.is_alive())
            .finish()
    }
}

fn fail_all_pending(pending: &PendingMap, server_id: &str, reason: &str) {
    if let Ok(mut map) = pending.lock() {
        for (_id, tx) in map.drain() {
            let _ = tx.send(Err(McpError::ProcessExited {
                server_id: server_id.to_string(),
                reason: reason.to_string(),
            }));
        }
    }
}
