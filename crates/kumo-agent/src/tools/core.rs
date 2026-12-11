use std::time::Duration;

/// Default byte budget for any single tool result that reaches the model.
pub const DEFAULT_TOOL_OUTPUT_MAX_BYTES: usize = 64 * 1024;
/// Default wall-clock limit for `shell_exec`.
///
/// Kept as the documented default even though the dispatcher now takes the timeout from
/// `AgentConfig`; tests and embedders use it as the reference value.
#[allow(dead_code)]
pub const DEFAULT_SHELL_TIMEOUT_SECS: u64 = 30;

/// Runs a tool future under a wall-clock limit so a hung tool cannot wedge the
/// whole turn. Errors are phrased for the model to self-correct from.
pub async fn with_tool_timeout<F, T>(
    tool_name: &str,
    timeout: Duration,
    fut: F,
) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    match tokio::time::timeout(timeout, fut).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "{tool_name} timed out after {} ms. Narrow the request (smaller line range, simpler command) or split it into several calls.",
            timeout.as_millis()
        )),
    }
}

/// Truncates `text` to at most `max_bytes` bytes on a UTF-8 char boundary and
/// appends an explicit marker describing the loss. Never returns invalid UTF-8
/// and never truncates silently.
pub fn cap_tool_output(text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut cut = max_bytes;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let total = text.len();
    let mut out = String::with_capacity(cut + 160);
    out.push_str(&text[..cut]);
    append_truncation_marker(&mut out, cut, Some(total));
    out
}

/// Appends the truncation marker, using a blank-line separator only when the
/// body is non-empty (so a zero-byte body still starts with `[truncated:`).
pub(crate) fn append_truncation_marker(
    out: &mut String,
    kept_bytes: usize,
    total_bytes: Option<usize>,
) {
    let marker = truncation_marker(kept_bytes, total_bytes);
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(&marker);
}

fn truncation_marker(kept_bytes: usize, total_bytes: Option<usize>) -> String {
    match total_bytes {
        Some(total) => format!(
            "[truncated: kept {kept_bytes} of {total} bytes. Re-run with a narrower range or use recall_history for the stored output.]"
        ),
        None => format!(
            "[truncated: kept {kept_bytes} bytes; the remaining output was discarded. Re-run with a narrower range or use recall_history for the stored output.]"
        ),
    }
}
