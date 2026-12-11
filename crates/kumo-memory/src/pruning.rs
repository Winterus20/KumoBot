use std::path::PathBuf;

use kumo_proto::{MessageDto, MessageRole};

use super::config::{estimate_tokens, MemoryError, MemoryResult};
use super::engine::MemoryEngine;

/// Prefix of every rendered pruned-tool stub, so an already stubbed payload is never re-stubbed.
pub(crate) const PRUNED_STUB_PREFIX: &str = "[Tool output pruned";

impl MemoryEngine {
    /// Scans active tool outputs in `bot_id` and marks any exceeding `tool_output_prune_chars`
    /// as `is_pruned = 1` in SQLite while preserving raw `content_text` intact.
    ///
    /// Rows above `tool_output_max_tokens` are additionally offloaded to
    /// `artifacts/tool_output/<msg_id>.txt` first and marked with that path, so the cap is
    /// enforced when the tool runs rather than only on the next `build_context`.
    pub async fn prune_oversized_tool_outputs(&self, bot_id: &str) -> MemoryResult<Vec<String>> {
        let active = self.db.list_active_messages(bot_id).await?;
        let max_tool_tokens = self.config.tool_output_max_tokens.max(1);
        let mut pruned_ids = Vec::new();
        for msg in active {
            if msg.role != MessageRole::Tool || msg.is_pruned {
                continue;
            }
            let too_large_chars =
                msg.content_text.chars().count() > self.config.tool_output_prune_chars;
            let too_large_tokens = estimate_tokens(&msg.content_text) > max_tool_tokens;
            if !too_large_chars && !too_large_tokens {
                continue;
            }

            let mut artifact_path: Option<String> = None;
            if too_large_tokens {
                match self
                    .offload_tool_output(&msg.bot_id, &msg.id, &msg.content_text)
                    .await
                {
                    Ok(path) => artifact_path = Some(path),
                    Err(err) => tracing::warn!(
                        msg_id = msg.id,
                        error = %err,
                        "tool-output offload failed; pruning in place without an artifact"
                    ),
                }
            }

            if self
                .db
                .mark_message_pruned(&msg.id, artifact_path.as_deref())
                .await?
            {
                pruned_ids.push(msg.id);
            }
        }
        Ok(pruned_ids)
    }

    /// Writes a tool output too large for the context window to
    /// `<workspace>/artifacts/tool_output/<msg_id>.txt` and returns the absolute path.
    ///
    /// The in-context copy is replaced by a stub; the raw text stays in SQLite and on disk so
    /// `recall_history` and a human can still recover it.
    pub async fn offload_tool_output(
        &self,
        bot_id: &str,
        msg_id: &str,
        text: &str,
    ) -> MemoryResult<String> {
        let workspace = self
            .config
            .workspace_root
            .clone()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let dir = workspace.join("artifacts").join("tool_output");
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| MemoryError::ArtifactWrite {
                path: dir.display().to_string(),
                message: e.to_string(),
            })?;
        let path = dir.join(format!("{}.txt", sanitize_artifact_name(msg_id)));
        tokio::fs::write(&path, text)
            .await
            .map_err(|e| MemoryError::ArtifactWrite {
                path: path.display().to_string(),
                message: e.to_string(),
            })?;
        tracing::debug!(
            bot_id,
            msg_id,
            path = %path.display(),
            "offloaded oversized tool output to artifact file"
        );
        Ok(std::fs::canonicalize(&path)
            .unwrap_or(path)
            .display()
            .to_string())
    }
}

/// Formats a compact stub for a pruned tool message without modifying raw SQLite `content_text`.
pub fn format_pruned_stub(msg: &MessageDto, preview_chars: usize) -> String {
    pruned_stub(
        &msg.id,
        &msg.content_text,
        preview_chars,
        msg.raw_artifact_path.as_deref(),
    )
}

/// Renders the compact stub shown to the model in place of a pruned/elided tool result.
pub(crate) fn pruned_stub(
    msg_id: &str,
    raw: &str,
    preview_chars: usize,
    artifact_path: Option<&str>,
) -> String {
    let total_chars = raw.chars().count();
    let preview: String = raw.chars().take(preview_chars).collect();
    let ellipsis = if total_chars > preview_chars {
        "..."
    } else {
        ""
    };
    let artifact = match artifact_path {
        Some(path) => format!(" Full output offloaded to `{path}`."),
        None => String::new(),
    };
    format!(
        "{PRUNED_STUB_PREFIX} ({total_chars} chars, msg_id={msg_id}). Preview: {preview}{ellipsis} — Use `recall_history` with query or message_id '{msg_id}' to inspect raw output.{artifact}]"
    )
}

/// Keeps artifact filenames filesystem-safe for arbitrary message ids / tool call ids.
fn sanitize_artifact_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "tool_output".to_string()
    } else {
        cleaned
    }
}
