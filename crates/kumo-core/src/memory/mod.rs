//! Default Rust memory, early tool-output pruning, compaction engine, and FTS5 recall.

use std::collections::BTreeSet;

use chrono::Utc;
use kumo_proto::{
    EventEnvelope, EventKind, HookDecision, HookPoint, MemoryItemDto, MessageDto, MessageRole,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::broadcast;

use crate::hooks::{HookError, PluginManager};
use crate::provider::ChatMessage;
use crate::store::{Db, NewMemory, StoreError};

/// Configuration thresholds for pruning, compaction, and context assembly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryConfig {
    /// Tool outputs exceeding this character count are marked `is_pruned = 1` early.
    pub tool_output_prune_chars: usize,
    /// Number of leading characters kept in the compact pruned stub shown to the LLM.
    pub tool_output_preview_chars: usize,
    /// Trigger compaction when active (uncompacted) messages exceed this count.
    pub compact_after_messages: usize,
    /// Trigger compaction when total tokens across active messages exceed this budget.
    pub compact_after_tokens: u32,
    /// Number of most recent messages retained verbatim in the active window after compaction.
    pub keep_recent_messages: usize,
    /// Maximum number of long-term memories surfaced during `on_context_build`.
    pub recall_memory_limit: usize,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            tool_output_prune_chars: 2_000,
            tool_output_preview_chars: 240,
            compact_after_messages: 32,
            compact_after_tokens: 12_000,
            keep_recent_messages: 6,
            recall_memory_limit: 6,
        }
    }
}

/// Errors returned by the memory and compaction subsystem.
#[derive(Debug, Error)]
pub enum MemoryError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("hook error: {0}")]
    Hook(#[from] HookError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("session '{0}' not found")]
    SessionNotFound(String),
}

pub type MemoryResult<T> = Result<T, MemoryError>;

/// Result of `MemoryEngine::build_context` ready for `ModelProvider::stream_chat`.
#[derive(Debug, Clone)]
pub struct BuiltContext {
    pub messages: Vec<ChatMessage>,
    pub recalled_memories: Vec<MemoryItemDto>,
    pub summary_markdown: Option<String>,
}

/// Summary report emitted when compaction runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionReport {
    pub session_id: String,
    pub compacted_up_to_msg_id: String,
    pub compacted_message_count: usize,
    pub extracted_facts_count: usize,
    pub summary_markdown: String,
}

/// Unified hit returned by FTS5 `recall_history`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecallHit {
    pub source: String,
    pub id: String,
    pub role_or_kind: String,
    pub is_pruned: bool,
    pub content: String,
    pub created_at: String,
}

/// Default Rust Memory & Compaction Engine.
#[derive(Clone)]
pub struct MemoryEngine {
    db: Db,
    plugin_manager: PluginManager,
    event_tx: broadcast::Sender<EventEnvelope>,
    config: MemoryConfig,
}

impl MemoryEngine {
    pub fn new(
        db: Db,
        plugin_manager: PluginManager,
        event_tx: broadcast::Sender<EventEnvelope>,
        config: MemoryConfig,
    ) -> Self {
        Self {
            db,
            plugin_manager,
            event_tx,
            config,
        }
    }

    pub fn config(&self) -> &MemoryConfig {
        &self.config
    }

    /// Scans active tool outputs in `session_id` and marks any exceeding `tool_output_prune_chars`
    /// as `is_pruned = 1` in SQLite while preserving raw `content_text` intact.
    pub async fn prune_oversized_tool_outputs(
        &self,
        session_id: &str,
    ) -> MemoryResult<Vec<String>> {
        let active = self.db.list_active_messages(session_id).await?;
        let mut pruned_ids = Vec::new();
        for msg in active {
            if msg.role == MessageRole::Tool
                && !msg.is_pruned
                && msg.content_text.chars().count() > self.config.tool_output_prune_chars
                && self.db.mark_message_pruned(&msg.id, None).await?
            {
                pruned_ids.push(msg.id);
            }
        }
        Ok(pruned_ids)
    }

    /// Builds the prompt-cache-safe message sequence for the current turn via `on_context_build`.
    ///
    /// Never mutates the fixed system prompt prefix; any session compaction summary, recalled
    /// memories, and queued `system_updates` are appended as `<system-update>` messages at the tail.
    pub async fn build_context(
        &self,
        session_id: &str,
        bot_id: &str,
        user_query: &str,
        queued_system_updates: &[String],
    ) -> MemoryResult<BuiltContext> {
        let session = self
            .db
            .get_session(session_id)
            .await?
            .ok_or_else(|| MemoryError::SessionNotFound(session_id.to_string()))?;

        let active_messages = self.db.list_active_messages(session_id).await?;
        let preview_chars = self.config.tool_output_preview_chars;

        let mut base_messages: Vec<ChatMessage> = active_messages
            .iter()
            .map(|m| {
                let content = if m.is_pruned && m.role == MessageRole::Tool {
                    format_pruned_stub(m, preview_chars)
                } else {
                    m.content_text.clone()
                };
                ChatMessage {
                    role: m.role,
                    content,
                    tool_calls: m.tool_calls.clone(),
                    tool_call_id: m.tool_call_id.clone(),
                    cache_control: false,
                }
            })
            .collect();

        let recalled = self
            .recall_relevant_memories(bot_id, user_query, self.config.recall_memory_limit)
            .await?;

        let payload = serde_json::json!({
            "session_id": session_id,
            "bot_id": bot_id,
            "user_query": user_query,
            "summary_markdown": session.summary_markdown,
            "messages": base_messages,
            "memories": recalled,
            "system_updates": queued_system_updates,
        });

        let db = self.db.clone();
        let summary_clone = session.summary_markdown.clone();
        let memories_clone = recalled.clone();
        let updates_clone = queued_system_updates.to_vec();

        let decision = self
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnContextBuild, payload, move |mut p| async move {
                // Default Rust handler (priority 0): append summary, recalled memories, and
                // queued `<system-update>` notifications at the tail so the system prompt prefix
                // and prior message prefix stay cache-stable.
                let _ = &db;
                let mut tail_updates: Vec<String> = Vec::new();
                if let Some(summary) = summary_clone.as_deref().filter(|s| !s.trim().is_empty()) {
                    tail_updates.push(format!(
                        "<system-update type=\"session_summary\">\n{summary}\n</system-update>"
                    ));
                }
                if !memories_clone.is_empty() {
                    let lines: Vec<String> = memories_clone
                        .iter()
                        .map(|m| format!("- [{}] {}", m.kind, m.content))
                        .collect();
                    tail_updates.push(format!(
                        "<system-update type=\"recalled_memories\">\n{}\n</system-update>",
                        lines.join("\n")
                    ));
                }
                for upd in updates_clone {
                    if !upd.trim().is_empty() {
                        if upd.trim_start().starts_with("<system-update") {
                            tail_updates.push(upd);
                        } else {
                            tail_updates.push(format!("<system-update>\n{upd}\n</system-update>"));
                        }
                    }
                }

                if !tail_updates.is_empty() {
                    let mut msgs: Vec<ChatMessage> = p
                        .get("messages")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    for upd in tail_updates {
                        msgs.push(ChatMessage::system_update(upd));
                    }
                    p["messages"] = serde_json::to_value(msgs)
                        .map_err(|e| HookError::HandlerFailed(e.to_string()))?;
                    return Ok(HookDecision::Modify { payload: p });
                }
                Ok(HookDecision::Continue)
            })
            .await?;

        let final_messages = match decision {
            HookDecision::Modify { payload } => {
                if let Some(msgs_val) = payload.get("messages") {
                    serde_json::from_value::<Vec<ChatMessage>>(msgs_val.clone())?
                } else {
                    base_messages
                }
            }
            HookDecision::Block { .. } => {
                // On context build block, still keep minimal user conversation safe rather than dropping.
                std::mem::take(&mut base_messages)
            }
            HookDecision::Continue => {
                // If an override plugin returned Continue without modifying `messages`,
                // still append queued system updates at the tail.
                for upd in queued_system_updates {
                    if !upd.trim().is_empty() {
                        base_messages.push(ChatMessage::system_update(upd.clone()));
                    }
                }
                base_messages
            }
        };

        Ok(BuiltContext {
            messages: final_messages,
            recalled_memories: recalled,
            summary_markdown: session.summary_markdown,
        })
    }

    async fn recall_relevant_memories(
        &self,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> MemoryResult<Vec<MemoryItemDto>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut items = if query.trim().is_empty() {
            Vec::new()
        } else {
            self.db.search_memories(bot_id, query, limit).await?
        };
        if items.is_empty() {
            items = self.db.list_memories(bot_id, None, limit).await?;
        }
        Ok(items)
    }

    /// Checks whether active messages exceed `compact_after_messages` or `compact_after_tokens`,
    /// and if so performs compaction.
    pub async fn maybe_compact(
        &self,
        session_id: &str,
        bot_id: &str,
    ) -> MemoryResult<Option<CompactionReport>> {
        let active = self.db.list_active_messages(session_id).await?;
        let total_tokens: u32 = active.iter().map(|m| m.token_count).sum();

        let needs_compact = active.len() > self.config.compact_after_messages
            || total_tokens > self.config.compact_after_tokens;
        if !needs_compact {
            return Ok(None);
        }

        self.compact_session(session_id, bot_id, false).await
    }

    /// Compacts older active messages into a fixed Markdown summary template, extracts durable
    /// facts via `on_before_compact`, advances `compacted_up_to_msg_id`, and emits
    /// `EventKind::SessionCompacted`.
    pub async fn compact_session(
        &self,
        session_id: &str,
        bot_id: &str,
        force: bool,
    ) -> MemoryResult<Option<CompactionReport>> {
        let session = self
            .db
            .get_session(session_id)
            .await?
            .ok_or_else(|| MemoryError::SessionNotFound(session_id.to_string()))?;

        let active = self.db.list_active_messages(session_id).await?;
        let keep = self.config.keep_recent_messages.min(active.len().saturating_sub(1));
        let compact_count = active.len().saturating_sub(keep);

        if compact_count == 0 || (!force && compact_count < 2) {
            return Ok(None);
        }

        let to_compact = &active[..compact_count];
        let cutoff_msg = &to_compact[to_compact.len() - 1];
        let cutoff_msg_id = cutoff_msg.id.clone();

        let hook_payload = serde_json::json!({
            "session_id": session_id,
            "bot_id": bot_id,
            "cutoff_msg_id": cutoff_msg_id,
            "messages": to_compact,
            "extracted_facts": [],
        });

        let to_compact_owned = to_compact.to_vec();
        let decision = self
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnBeforeCompact, hook_payload, move |mut p| async move {
                let facts = extract_default_facts(&to_compact_owned);
                p["extracted_facts"] = serde_json::to_value(&facts)
                    .map_err(|e| HookError::HandlerFailed(e.to_string()))?;
                Ok(HookDecision::Modify { payload: p })
            })
            .await?;

        if let HookDecision::Block { .. } = decision {
            return Ok(None);
        }

        let extracted_facts: Vec<String> = match &decision {
            HookDecision::Modify { payload } => payload
                .get("extracted_facts")
                .or_else(|| payload.get("facts"))
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| item.as_str().map(str::trim))
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            HookDecision::Continue | HookDecision::Block { .. } => Vec::new(),
        };

        let mut persisted_facts = 0usize;
        for fact in &extracted_facts {
            self.db
                .add_memory(NewMemory {
                    id: None,
                    bot_id: bot_id.to_string(),
                    scope: "session_fact".to_string(),
                    kind: "fact".to_string(),
                    content: fact.clone(),
                    source_session_id: Some(session_id.to_string()),
                })
                .await?;
            persisted_facts += 1;
        }

        let summary_markdown = format_fixed_compaction_summary(
            session.summary_markdown.as_deref(),
            to_compact,
            &extracted_facts,
        );

        self.db
            .update_session_compaction(session_id, &summary_markdown, &cutoff_msg_id)
            .await?;

        let event_kind = EventKind::SessionCompacted {
            session_id: session_id.to_string(),
            compacted_up_to_msg_id: cutoff_msg_id.clone(),
            summary_markdown: summary_markdown.clone(),
        };
        if let Ok(env) = self.db.append_event(Some(session_id), &event_kind).await {
            let _ = self.event_tx.send(env);
        }

        let after_payload = serde_json::json!({
            "session_id": session_id,
            "bot_id": bot_id,
            "compacted_up_to_msg_id": cutoff_msg_id,
            "compacted_count": compact_count,
            "summary_markdown": summary_markdown,
        });
        let _ = self
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnAfterCompact, after_payload, |_p| async {
                Ok(HookDecision::Continue)
            })
            .await;

        Ok(Some(CompactionReport {
            session_id: session_id.to_string(),
            compacted_up_to_msg_id: cutoff_msg_id,
            compacted_message_count: compact_count,
            extracted_facts_count: persisted_facts,
            summary_markdown,
        }))
    }

    /// Searches raw SQLite `messages_fts` and `memories_fts`, returning full unpruned content.
    pub async fn recall_history(
        &self,
        session_id: &str,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> MemoryResult<Vec<RecallHit>> {
        let limit = limit.clamp(1, 50);
        let mut hits = Vec::new();
        let mut seen_ids = BTreeSet::new();

        // Direct message ID lookup if caller passed a message ID (e.g. from a pruned stub).
        let trimmed = query.trim();
        if !trimmed.is_empty() {
            if let Some(msg) = self.db.get_message(trimmed).await? {
                if msg.session_id == session_id {
                    seen_ids.insert(msg.id.clone());
                    hits.push(RecallHit {
                        source: "message".into(),
                        id: msg.id,
                        role_or_kind: format!("{:?}", msg.role).to_lowercase(),
                        is_pruned: msg.is_pruned,
                        content: msg.content_text,
                        created_at: msg.created_at,
                    });
                }
            }
        }

        let msg_matches = self.db.search_messages(session_id, query, limit).await?;
        for msg in msg_matches {
            if seen_ids.insert(msg.id.clone()) {
                hits.push(RecallHit {
                    source: "message".into(),
                    id: msg.id,
                    role_or_kind: format!("{:?}", msg.role).to_lowercase(),
                    is_pruned: msg.is_pruned,
                    content: msg.content_text,
                    created_at: msg.created_at,
                });
            }
        }

        let mem_matches = self.db.search_memories(bot_id, query, limit).await?;
        for mem in mem_matches {
            hits.push(RecallHit {
                source: "memory".into(),
                id: mem.id,
                role_or_kind: mem.kind,
                is_pruned: false,
                content: mem.content,
                created_at: mem.created_at,
            });
        }

        hits.truncate(limit);
        Ok(hits)
    }
}

/// Formats a compact stub for a pruned tool message without modifying raw SQLite `content_text`.
pub fn format_pruned_stub(msg: &MessageDto, preview_chars: usize) -> String {
    let total_chars = msg.content_text.chars().count();
    let preview: String = msg.content_text.chars().take(preview_chars).collect();
    let ellipsis = if total_chars > preview_chars { "..." } else { "" };
    format!(
        "[Tool output pruned ({total_chars} chars, msg_id={}). Preview: {preview}{ellipsis} — Use `recall_history` with query or message_id '{}' to inspect raw output.]",
        msg.id, msg.id
    )
}

fn extract_default_facts(messages: &[MessageDto]) -> Vec<String> {
    let mut facts = Vec::new();
    let mut seen = BTreeSet::new();

    for msg in messages {
        if msg.role == MessageRole::User || msg.role == MessageRole::Assistant {
            let trimmed = msg.content_text.trim();
            if trimmed.is_empty() {
                continue;
            }
            for line in trimmed.lines() {
                let line = line.trim();
                let lower = line.to_ascii_lowercase();
                let is_durable = lower.contains("remember")
                    || lower.contains("prefer")
                    || lower.contains("decided")
                    || lower.contains("port ")
                    || lower.contains("host ")
                    || lower.contains("deploy")
                    || lower.contains("token")
                    || lower.contains("api")
                    || (msg.role == MessageRole::User && line.chars().count() <= 180);

                if is_durable && !line.is_empty() {
                    let clipped: String = line.chars().take(220).collect();
                    if seen.insert(clipped.clone()) {
                        facts.push(clipped);
                    }
                    if facts.len() >= 12 {
                        return facts;
                    }
                }
            }
        }
    }

    facts
}

/// Renders the fixed Markdown summary template combining prior summary bullets and newly compacted messages.
pub fn format_fixed_compaction_summary(
    previous_summary: Option<&str>,
    compacted_messages: &[MessageDto],
    extracted_facts: &[String],
) -> String {
    let mut goals = Vec::new();
    let mut tools = Vec::new();
    let mut threads = Vec::new();

    if let Some(prev) = previous_summary {
        for line in prev.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("- ") && goals.len() < 6 {
                goals.push(trimmed.to_string());
            }
        }
    }

    for msg in compacted_messages {
        let preview: String = msg.content_text.trim().chars().take(140).collect();
        match msg.role {
            MessageRole::User => {
                if !preview.is_empty() {
                    goals.push(format!("- User: {preview}"));
                }
            }
            MessageRole::Assistant => {
                for tc in &msg.tool_calls {
                    tools.push(format!("- Called `{}`", tc.name));
                }
                if !preview.is_empty() {
                    threads.push(format!("- Assistant: {preview}"));
                }
            }
            MessageRole::Tool => {
                let chars = msg.content_text.chars().count();
                tools.push(format!("- Tool output (`{}`): {chars} chars", msg.id));
            }
            MessageRole::System => {}
        }
    }

    let goals_block = if goals.is_empty() {
        "- (none recorded)".to_string()
    } else {
        goals.into_iter().take(10).collect::<Vec<_>>().join("\n")
    };

    let facts_block = if extracted_facts.is_empty() {
        "- (none extracted)".to_string()
    } else {
        extracted_facts
            .iter()
            .take(12)
            .map(|f| format!("- {f}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let tools_block = if tools.is_empty() {
        "- (no tool invocations)".to_string()
    } else {
        tools.into_iter().take(12).collect::<Vec<_>>().join("\n")
    };

    let threads_block = if threads.is_empty() {
        "- (none)".to_string()
    } else {
        threads
            .into_iter()
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        "# Session Summary\n\n\
         _Compacted at {} ({} messages archived in SQLite)_\n\n\
         ## Goals & Context\n{}\n\n\
         ## Key Decisions & Facts\n{}\n\n\
         ## Tool Activity & Artifacts\n{}\n\n\
         ## Open Threads\n{}",
        Utc::now().to_rfc3339(),
        compacted_messages.len(),
        goals_block,
        facts_block,
        tools_block,
        threads_block
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{BotRole, CreateBotRequest, CreateSessionRequest, ProviderKind};
    use std::path::PathBuf;
    use uuid::Uuid;

    use crate::security::{ApprovalGate, Vault};
    use crate::store::NewMessage;

    struct MemoryTestEnv {
        dir: PathBuf,
        db: Db,
        mgr: PluginManager,
        engine: MemoryEngine,
        bot_id: String,
        session_id: String,
    }

    impl MemoryTestEnv {
        async fn new(label: &str, cfg: MemoryConfig) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "kumo_mem_{label}_{}",
                Uuid::new_v4().simple()
            ));
            let plugins_dir = dir.join("plugins");
            std::fs::create_dir_all(&plugins_dir).unwrap();
            let db = Db::open_in_memory().unwrap();
            let vault = Vault::open(dir.join("vault.json"), Some("mem-test-key")).unwrap();
            let (tx, _rx) = broadcast::channel(64);
            let gate = ApprovalGate::with_broadcaster(db.clone(), tx.clone());
            let mgr = PluginManager::new(&plugins_dir, db.clone(), vault, gate, tx.clone());
            let engine = MemoryEngine::new(db.clone(), mgr.clone(), tx, cfg);

            let bot = db
                .create_bot(CreateBotRequest {
                    name: "MemBot".into(),
                    role: Some(BotRole::Primary),
                    provider: ProviderKind::Mock,
                    model: "mock".into(),
                    base_url: None,
                    provider_config: None,
                    system_prompt: "Fixed system".into(),
                    is_primary: Some(true),
                    enabled_plugins: None,
                    max_delegation_depth: None,
                })
                .await
                .unwrap();

            let sess = db
                .create_session(CreateSessionRequest {
                    bot_id: bot.id.clone(),
                    title: Some("Memory Test".into()),
                })
                .await
                .unwrap();

            Self {
                dir,
                db,
                mgr,
                engine,
                bot_id: bot.id,
                session_id: sess.id,
            }
        }
    }

    impl Drop for MemoryTestEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn early_pruning_preserves_raw_sqlite_text_and_recall_history_retrieves_it() {
        let cfg = MemoryConfig {
            tool_output_prune_chars: 100,
            tool_output_preview_chars: 30,
            ..Default::default()
        };
        let env = MemoryTestEnv::new("prune", cfg).await;

        let raw_output = format!(
            "DEPLOY_TARGET=vps-alpha-9988 {}",
            "log_line_padding ".repeat(20)
        );
        let tool_msg = env
            .db
            .append_message(NewMessage {
                id: None,
                session_id: env.session_id.clone(),
                role: MessageRole::Tool,
                content_text: raw_output.clone(),
                tool_calls: vec![],
                tool_call_id: Some("call_1".into()),
                token_count: 150,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        let pruned = env
            .engine
            .prune_oversized_tool_outputs(&env.session_id)
            .await
            .unwrap();
        assert_eq!(pruned, vec![tool_msg.id.clone()]);

        // Raw content_text in SQLite MUST remain intact!
        let stored = env.db.get_message(&tool_msg.id).await.unwrap().unwrap();
        assert!(stored.is_pruned);
        assert_eq!(stored.content_text, raw_output);

        // Built LLM context shows compact stub instead of the huge raw output
        let ctx = env
            .engine
            .build_context(&env.session_id, &env.bot_id, "status", &[])
            .await
            .unwrap();
        assert_eq!(ctx.messages.len(), 1);
        assert!(ctx.messages[0].content.contains("[Tool output pruned"));
        assert!(!ctx.messages[0].content.contains(&"log_line_padding ".repeat(10)));

        // FTS5 recall_history retrieves full unpruned raw output from SQLite
        let hits = env
            .engine
            .recall_history(&env.session_id, &env.bot_id, "vps-alpha-9988", 5)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].is_pruned);
        assert_eq!(hits[0].content, raw_output);
    }

    #[tokio::test]
    async fn compaction_runs_before_hook_uses_fixed_template_and_advances_cursor() {
        let cfg = MemoryConfig {
            compact_after_messages: 4,
            keep_recent_messages: 2,
            ..Default::default()
        };
        let env = MemoryTestEnv::new("compact", cfg).await;

        for i in 0..6 {
            let role = if i % 2 == 0 {
                MessageRole::User
            } else {
                MessageRole::Assistant
            };
            let content = if i == 0 {
                "Remember that production port is 8787 and database is wal_mode_primary.".to_string()
            } else {
                format!("Turn message number {i}")
            };
            env.db
                .append_message(NewMessage {
                    id: None,
                    session_id: env.session_id.clone(),
                    role,
                    content_text: content,
                    tool_calls: vec![],
                    tool_call_id: None,
                    token_count: 25,
                    raw_artifact_path: None,
                })
                .await
                .unwrap();
        }

        let report = env
            .engine
            .maybe_compact(&env.session_id, &env.bot_id)
            .await
            .unwrap()
            .expect("compaction should trigger");

        assert_eq!(report.compacted_message_count, 4);
        assert!(report.extracted_facts_count >= 1);
        assert!(report.summary_markdown.contains("# Session Summary"));
        assert!(report.summary_markdown.contains("## Goals & Context"));
        assert!(report.summary_markdown.contains("## Key Decisions & Facts"));
        assert!(report.summary_markdown.contains("## Tool Activity & Artifacts"));
        assert!(report.summary_markdown.contains("## Open Threads"));

        let active_after = env
            .db
            .list_active_messages(&env.session_id)
            .await
            .unwrap();
        assert_eq!(active_after.len(), 2);

        let sess = env.db.get_session(&env.session_id).await.unwrap().unwrap();
        assert_eq!(
            sess.compacted_up_to_msg_id.as_deref(),
            Some(report.compacted_up_to_msg_id.as_str())
        );

        // Old compacted message is still searchable via FTS5 recall_history!
        let hits = env
            .engine
            .recall_history(&env.session_id, &env.bot_id, "wal_mode_primary", 5)
            .await
            .unwrap();
        assert!(!hits.is_empty());
        assert!(hits.iter().any(|h| h.content.contains("8787")));
    }

    #[tokio::test]
    async fn on_before_compact_override_plugin_replaces_default_fact_extraction() {
        let cfg = MemoryConfig {
            compact_after_messages: 3,
            keep_recent_messages: 1,
            ..Default::default()
        };
        let env = MemoryTestEnv::new("compact_override", cfg).await;

        let pdir = env.dir.join("plugins").join("custom-compactor");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(
            pdir.join("kumo.toml"),
            r#"
[plugin]
id = "custom-compactor"
name = "Custom Compactor"
version = "0.1.0"
entry = "init.luau"

[permissions]
override_hooks = ["on_before_compact"]
"#,
        )
        .unwrap();
        std::fs::write(
            pdir.join("init.luau"),
            r#"
kumo.on("on_before_compact", { override = true }, function(payload)
    payload.extracted_facts = { "custom-luau-fact-only" }
    return { action = "modify", payload = payload }
end)
"#,
        )
        .unwrap();

        env.mgr
            .load_or_reload_plugin("custom-compactor", true)
            .await
            .unwrap();

        for i in 0..4 {
            env.db
                .append_message(NewMessage {
                    id: None,
                    session_id: env.session_id.clone(),
                    role: MessageRole::User,
                    content_text: format!("Remember default fact {i}"),
                    tool_calls: vec![],
                    tool_call_id: None,
                    token_count: 10,
                    raw_artifact_path: None,
                })
                .await
                .unwrap();
        }

        let report = env
            .engine
            .maybe_compact(&env.session_id, &env.bot_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(report.extracted_facts_count, 1);

        let memories = env.db.list_memories(&env.bot_id, None, 10).await.unwrap();
        assert_eq!(memories.len(), 1);
        assert_eq!(memories[0].content, "custom-luau-fact-only");
    }
}
