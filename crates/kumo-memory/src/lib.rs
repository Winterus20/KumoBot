//! Default Rust memory, early tool-output pruning, compaction engine, and FTS5 recall.

use std::collections::BTreeSet;
use std::path::PathBuf;

use chrono::Utc;
use kumo_proto::{
    AttachmentDto, EventEnvelope, EventKind, HookDecision, HookPoint, MemoryItemDto, MessageDto,
    MessageRole, ToolCallDto,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::broadcast;

use kumo_hooks::{HookError, PluginManager};
use kumo_provider::ChatMessage;
use kumo_store::{Db, NewMemory, StoreError};

/// Prefix of every rendered pruned-tool stub, so an already stubbed payload is never re-stubbed.
const PRUNED_STUB_PREFIX: &str = "[Tool output pruned";

/// Number of most recent tool results that the in-context eviction ladder never elides.
const PROTECTED_RECENT_TOOL_RESULTS: usize = 3;

fn default_context_budget_ratio() -> f32 {
    0.70
}

fn default_reserve_output_tokens() -> u32 {
    8_192
}

fn default_tool_output_max_tokens() -> u32 {
    25_000
}

fn default_true() -> bool {
    true
}

fn default_recall_min_term_len() -> usize {
    3
}

/// Configuration thresholds for pruning, compaction, and context assembly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryConfig {
    /// Tool outputs exceeding this character count are marked `is_pruned = 1` early.
    pub tool_output_prune_chars: usize,
    /// Number of leading characters kept in the compact pruned stub shown to the LLM.
    pub tool_output_preview_chars: usize,
    /// Trigger compaction when active (uncompacted) messages exceed this count.
    pub compact_after_messages: usize,
    /// Trigger compaction when total tokens across active messages exceed this budget.
    ///
    /// Also serves as the input budget when the model context window is unknown.
    pub compact_after_tokens: u32,
    /// Number of most recent messages retained verbatim in the active window after compaction.
    pub keep_recent_messages: usize,
    /// Maximum number of long-term memories surfaced during `on_context_build`.
    pub recall_memory_limit: usize,
    /// Model context window in tokens, resolved per model by the caller; `0` means unknown.
    #[serde(default)]
    pub context_window: u32,
    /// Fraction of the context window usable for input; the rest absorbs output and cache churn.
    #[serde(default = "default_context_budget_ratio")]
    pub context_budget_ratio: f32,
    /// Tokens reserved for the model's own completion when sizing the input budget.
    #[serde(default = "default_reserve_output_tokens")]
    pub reserve_output_tokens: u32,
    /// Tool results estimated above this many tokens are stubbed in context and offloaded to disk.
    #[serde(default = "default_tool_output_max_tokens")]
    pub tool_output_max_tokens: u32,
    /// Master switch for the single per-message prompt-cache breakpoint.
    #[serde(default = "default_true")]
    pub enable_message_cache_breakpoint: bool,
    /// Minimum term length considered when building progressive recall fallback queries.
    #[serde(default = "default_recall_min_term_len")]
    pub recall_min_term_len: usize,
    /// Workspace root used for `artifacts/tool_output` offloads; `None` uses the process cwd.
    #[serde(default)]
    pub workspace_root: Option<PathBuf>,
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
            context_window: 0,
            context_budget_ratio: default_context_budget_ratio(),
            reserve_output_tokens: default_reserve_output_tokens(),
            tool_output_max_tokens: default_tool_output_max_tokens(),
            enable_message_cache_breakpoint: true,
            recall_min_term_len: default_recall_min_term_len(),
            workspace_root: None,
        }
    }
}

/// Token budget derived from a model context window.
///
/// `window == 0` means the window is unknown and `usable_input` falls back to the legacy
/// `compact_after_tokens` threshold instead of inventing a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextBudget {
    pub window: u32,
    pub reserve_output: u32,
    pub usable_input: u32,
}

impl ContextBudget {
    /// True when the budget was derived from a real model context window.
    pub fn is_known(&self) -> bool {
        self.window > 0
    }
}

impl MemoryConfig {
    /// Resolves the input-token budget for `window` (the caller-resolved, per-model context
    /// window). When both `window` and `context_window` are unset/zero, the budget degrades to
    /// the legacy `compact_after_tokens` threshold.
    pub fn budget_for(&self, window: Option<u64>) -> ContextBudget {
        let window = window
            .filter(|w| *w > 0)
            .or_else(|| (self.context_window > 0).then_some(u64::from(self.context_window)));
        match window {
            Some(raw) => {
                let window = u32::try_from(raw).unwrap_or(u32::MAX).max(1);
                let ratio = if self.context_budget_ratio > 0.0 && self.context_budget_ratio <= 1.0 {
                    self.context_budget_ratio
                } else {
                    default_context_budget_ratio()
                };
                let gross_input = (f64::from(window) * f64::from(ratio)).round().max(1.0) as u32;
                ContextBudget {
                    window,
                    reserve_output: self.reserve_output_tokens,
                    usable_input: gross_input
                        .saturating_sub(self.reserve_output_tokens)
                        .max(1),
                }
            }
            None => ContextBudget {
                window: 0,
                reserve_output: self.reserve_output_tokens,
                usable_input: self.compact_after_tokens.max(1),
            },
        }
    }
}

/// Cheap chars/4 token estimate shared by the memory layer and the agent loop.
pub fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count();
    chars.div_ceil(4).max(1) as u32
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
    #[error("bot '{0}' not found")]
    BotNotFound(String),
    #[error("failed to write artifact at '{path}': {message}")]
    ArtifactWrite { path: String, message: String },
}

pub type MemoryResult<T> = Result<T, MemoryError>;

/// Result of `MemoryEngine::build_context` ready for `ModelProvider::stream_chat`.
#[derive(Debug, Clone)]
pub struct BuiltContext {
    pub messages: Vec<ChatMessage>,
    pub recalled_memories: Vec<MemoryItemDto>,
    pub summary_markdown: Option<String>,
    /// Estimated prompt tokens of `messages` after all eviction tiers ran.
    pub estimated_tokens: u32,
    /// Number of tool results elided to a stub by tier 1.
    pub evicted_tool_results: usize,
    /// Number of whole turns dropped by tier 2.
    pub evicted_turns: usize,
    /// Tiers 1-2 could not get under budget; the caller should run `compact_bot`.
    pub needs_compaction: bool,
}

/// Summary report emitted when compaction runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionReport {
    pub bot_id: String,
    pub compacted_up_to_message_id: String,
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

    /// Overrides the workspace root used for `artifacts/tool_output` offloads.
    ///
    /// The process cwd is a poor default for a daemon, so the orchestrator should set the same
    /// workspace root it hands to the tool executor.
    pub fn with_workspace_root(mut self, workspace_root: impl Into<PathBuf>) -> Self {
        self.config.workspace_root = Some(workspace_root.into());
        self
    }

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

    /// Builds the prompt-cache-safe message sequence for the current turn via `on_context_build`.
    ///
    /// Never mutates the fixed system prompt prefix; any bot compaction summary, recalled
    /// memories, and queued `system_updates` are appended as `<system-update>` messages at the tail.
    pub async fn build_context(
        &self,
        bot_id: &str,
        user_query: &str,
        queued_system_updates: &[String],
    ) -> MemoryResult<BuiltContext> {
        self.build_context_with_window(bot_id, user_query, queued_system_updates, None)
            .await
    }

    /// Same as [`Self::build_context`] but sizes the input budget from a caller-resolved,
    /// per-model context window. `None` falls back to `MemoryConfig::context_window`, and then to
    /// the legacy `compact_after_tokens` threshold when no window is known at all.
    pub async fn build_context_with_window(
        &self,
        bot_id: &str,
        user_query: &str,
        queued_system_updates: &[String],
        context_window: Option<u64>,
    ) -> MemoryResult<BuiltContext> {
        self.db
            .get_bot(bot_id)
            .await?
            .ok_or_else(|| MemoryError::BotNotFound(bot_id.to_string()))?;
        let budget = self.config.budget_for(context_window);

        let active_messages = self.db.list_active_messages(bot_id).await?;
        let effective_updates: Vec<String> = queued_system_updates.to_vec();
        let compaction_state = self.db.get_bot_compaction_state(bot_id).await?;
        let summary_markdown = compaction_state
            .as_ref()
            .and_then(|state| state.summary_markdown.clone());

        let mut working = self.prepare_working_messages(&active_messages).await?;
        let mut evicted = self.evict_to_budget(&mut working, budget.usable_input);

        // Tier 3: tiers 1-2 only elide and drop, they never summarize. When the window is *still*
        // over budget the durable fix is compaction, so delegate once and rebuild from the
        // surviving rows; the fresh summary then arrives as a `<system-update>` tail block.
        //
        // Turns dropped by tier 2 stay in SQLite: they are reachable through `recall_history`, and
        // the next end-of-turn `maybe_compact` summarizes them since the rows are still active.
        let mut compacted = false;
        if evicted.needs_compaction {
            if let Ok(Some(_)) = self.compact_bot(bot_id, true).await {
                let remaining = self.db.list_active_messages(bot_id).await?;
                working = self.prepare_working_messages(&remaining).await?;
                let after = self.evict_to_budget(&mut working, budget.usable_input);
                evicted.evicted_tool_results += after.evicted_tool_results;
                evicted.evicted_turns += after.evicted_turns;
                evicted.needs_compaction = after.needs_compaction;
                compacted = true;
            }
        }
        if compacted {
            // Compaction rewrote `summary_markdown`; re-read so the tail block is fresh.
            if let Some(refreshed) = self.db.get_bot_compaction_state(bot_id).await? {
                return self
                    .finish_context(
                        refreshed.summary_markdown,
                        working,
                        bot_id,
                        user_query,
                        &effective_updates,
                        budget,
                        evicted,
                    )
                    .await;
            }
        }

        self.finish_context(
            summary_markdown,
            working,
            bot_id,
            user_query,
            &effective_updates,
            budget,
            evicted,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish_context(
        &self,
        summary_markdown: Option<String>,
        working: Vec<WorkingMessage>,
        bot_id: &str,
        user_query: &str,
        queued_system_updates: &[String],
        budget: ContextBudget,
        evicted: EvictionReport,
    ) -> MemoryResult<BuiltContext> {
        let working_ids: BTreeSet<String> = working.iter().map(|m| m.id.clone()).collect();
        let mut base_messages: Vec<ChatMessage> = working
            .into_iter()
            .map(WorkingMessage::into_chat_message)
            .collect();

        // Recalled context order: pinned memories first (always surfaced, deduped by id),
        // then query-relevant memories, then up to 5 vault hits (archived messages of this
        // bot, formatted as memory-like entries). Vault hits already present verbatim in
        // the working window are skipped so the tail never duplicates the conversation.
        let mut recalled: Vec<MemoryItemDto> = Vec::new();
        let mut seen_ids: BTreeSet<String> = BTreeSet::new();
        let mut seen_contents: BTreeSet<String> = BTreeSet::new();
        for mem in self.db.list_pinned_memories(bot_id).await? {
            if seen_ids.insert(mem.id.clone()) {
                seen_contents.insert(mem.content.clone());
                recalled.push(mem);
            }
        }
        for mem in self
            .recall_relevant_memories(bot_id, user_query, self.config.recall_memory_limit)
            .await?
        {
            if !mem.id.is_empty() && !seen_ids.insert(mem.id.clone()) {
                continue;
            }
            seen_contents.insert(mem.content.clone());
            recalled.push(mem);
        }
        if !user_query.trim().is_empty() {
            let hits = self
                .db
                .search_messages_for_bot(bot_id, user_query, 5)
                .await?;
            let mut vault_added = 0usize;
            for hit in hits {
                if vault_added >= 5 {
                    break;
                }
                if working_ids.contains(&hit.id) {
                    continue;
                }
                let trimmed = hit.content_text.trim();
                let mut content: String = trimmed.chars().take(500).collect();
                if trimmed.chars().count() > 500 {
                    content.push_str("...");
                }
                if content.is_empty() || !seen_contents.insert(content.clone()) {
                    continue;
                }
                recalled.push(MemoryItemDto {
                    id: String::new(),
                    bot_id: bot_id.to_string(),
                    scope: "vault".to_string(),
                    kind: "message".to_string(),
                    content,
                    created_at: hit.created_at.clone(),
                    updated_at: hit.created_at,
                    pinned: false,
                });
                vault_added += 1;
            }
        }

        let payload = serde_json::json!({
            "bot_id": bot_id,
            "user_query": user_query,
            "summary_markdown": summary_markdown,
            "messages": base_messages,
            "memories": recalled,
            "system_updates": queued_system_updates,
        });

        let summary_clone = summary_markdown.clone();
        let memories_clone = recalled.clone();
        let updates_clone = queued_system_updates.to_vec();

        let decision = self
            .plugin_manager
            .invoke_hook_pipeline(
                HookPoint::OnContextBuild,
                payload,
                move |mut p| async move {
                    // Default Rust handler (priority 0): append summary, recalled memories, and
                    // queued `<system-update>` notifications at the tail so the system prompt prefix
                    // and prior message prefix stay cache-stable.
                    let mut tail_updates: Vec<String> = Vec::new();
                    if let Some(summary) = summary_clone.as_deref().filter(|s| !s.trim().is_empty())
                    {
                        tail_updates.push(format!(
                            "<system-update type=\"chat_summary\">\n{summary}\n</system-update>"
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
                                tail_updates
                                    .push(format!("<system-update>\n{upd}\n</system-update>"));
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
                },
            )
            .await?;

        let mut final_messages = match decision {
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

        // The breakpoint must be the last message that stays byte-identical on the next request.
        // `<system-update>` blocks are dynamic, so they are appended after it and never selected.
        apply_cache_breakpoint(
            &mut final_messages,
            self.config.enable_message_cache_breakpoint,
        );

        let estimated_tokens = estimate_context_tokens(&final_messages);
        Ok(BuiltContext {
            messages: final_messages,
            recalled_memories: recalled,
            summary_markdown,
            estimated_tokens,
            evicted_tool_results: evicted.evicted_tool_results,
            evicted_turns: evicted.evicted_turns,
            needs_compaction: evicted.needs_compaction || estimated_tokens > budget.usable_input,
        })
    }

    /// Loads the active window into an evictable working set, applying the hard per-tool-output
    /// cap (offload to disk + stub) before any budget-driven tier runs.
    async fn prepare_working_messages(
        &self,
        active: &[MessageDto],
    ) -> MemoryResult<Vec<WorkingMessage>> {
        let preview_chars = self.config.tool_output_preview_chars;
        let max_tool_tokens = self.config.tool_output_max_tokens.max(1);
        let mut working = Vec::with_capacity(active.len());

        for msg in active {
            let already_elided = msg.is_pruned && msg.role == MessageRole::Tool;
            let mut content = if already_elided {
                pruned_stub(
                    &msg.id,
                    &msg.content_text,
                    preview_chars,
                    msg.raw_artifact_path.as_deref(),
                )
            } else {
                msg.content_text.clone()
            };
            let mut elided = already_elided;

            // Uploaded files are not inlined into the prompt: the model gets
            // a manifest with workspace-relative paths and reads the bytes
            // itself (`fs_read` for text, shell tools for the rest).
            if !msg.attachments.is_empty() {
                content = format!("{content}{}", attachment_manifest(&msg.attachments));
            }

            // The loop's cheap pruner may already have stubbed this row without an artifact path,
            // so the offload decision keys off the raw text and whether we still have a file for
            // it — not off `is_pruned`, which would silently skip every row the pruner touched.
            let oversized = msg.role == MessageRole::Tool
                && !msg.content_text.trim().is_empty()
                && estimate_tokens(&msg.content_text) > max_tool_tokens;
            if oversized && msg.raw_artifact_path.is_none() {
                match self
                    .offload_tool_output(&msg.bot_id, &msg.id, &msg.content_text)
                    .await
                {
                    Ok(path) => {
                        // Persisting the path is what makes the offload survive a restart:
                        // the next context build sees `raw_artifact_path` set and reuses the
                        // file instead of re-writing it. Until this row exists the offload
                        // would be redone on every build.
                        if let Err(err) = self.db.mark_message_pruned(&msg.id, Some(&path)).await {
                            tracing::warn!(
                                msg_id = msg.id,
                                error = %err,
                                "failed to persist tool-output offload path"
                            );
                        }
                        content =
                            pruned_stub(&msg.id, &msg.content_text, preview_chars, Some(&path));
                        elided = true;
                    }
                    Err(err) => {
                        tracing::warn!(
                            msg_id = msg.id,
                            error = %err,
                            "tool-output offload failed; keeping raw output in context"
                        );
                    }
                }
            }

            let tokens = message_tokens(&content, &msg.tool_calls);
            working.push(WorkingMessage {
                id: msg.id.clone(),
                role: msg.role,
                content,
                tool_calls: msg.tool_calls.clone(),
                tool_call_id: msg.tool_call_id.clone(),
                tokens,
                elided,
            });
        }

        Ok(working)
    }

    /// Runs the eviction ladder: tier 1 (tool-result elision), then tier 2 (drop whole old
    /// turns). Returns how much was evicted and whether the window is still over budget.
    fn evict_to_budget(&self, working: &mut Vec<WorkingMessage>, budget: u32) -> EvictionReport {
        let mut evicted_tool_results = 0usize;
        let mut evicted_turns = 0usize;
        let preview_chars = self.config.tool_output_preview_chars;
        let mut total: u32 = working.iter().map(|m| m.tokens).sum();

        // Tier 1: elide the oldest tool results, keeping the assistant `tool_calls` visible and
        // never touching the most recent `PROTECTED_RECENT_TOOL_RESULTS` results.
        let tool_positions: Vec<usize> = working
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role == MessageRole::Tool)
            .map(|(i, _)| i)
            .collect();
        let protected_from = tool_positions
            .len()
            .saturating_sub(PROTECTED_RECENT_TOOL_RESULTS);

        let candidates: Vec<usize> = tool_positions[..protected_from]
            .iter()
            .copied()
            .filter(|i| !working[*i].elided)
            .collect();
        for idx in candidates {
            if total <= budget {
                break;
            }
            let original = working[idx].content.clone();
            let stub = pruned_stub(&working[idx].id, &original, preview_chars, None);
            let stub_tokens = message_tokens(&stub, &working[idx].tool_calls);
            total = total
                .saturating_sub(working[idx].tokens)
                .saturating_add(stub_tokens);
            working[idx].content = stub;
            working[idx].tokens = stub_tokens;
            working[idx].elided = true;
            evicted_tool_results += 1;
        }

        // Tier 2: drop whole old turns. Groups are delimited at `User` boundaries, so a group can
        // never split an assistant-with-`tool_calls` and its `Tool` rows. Only a contiguous prefix
        // may be dropped, and at least one group (the current turn) always survives.
        if total > budget && working.len() > 1 {
            let groups = turn_groups(working);
            let mut drop_upto = 0usize;
            let mut remaining_turns = groups.len();
            for (_, end) in &groups {
                if remaining_turns <= 1 || total <= budget {
                    break;
                }
                for msg in &working[drop_upto..*end] {
                    total = total.saturating_sub(msg.tokens);
                }
                drop_upto = *end;
                remaining_turns -= 1;
                evicted_turns += 1;
            }
            if drop_upto > 0 {
                working.drain(..drop_upto);
            }
            // Defensive: a window must never begin with an orphaned tool result.
            while working
                .first()
                .map(|m| m.role == MessageRole::Tool)
                .unwrap_or(false)
            {
                if let Some(dropped) = working.first() {
                    total = total.saturating_sub(dropped.tokens);
                }
                working.remove(0);
            }
        }

        let total = working
            .iter()
            .map(|m| m.tokens)
            .fold(0u32, u32::saturating_add);

        EvictionReport {
            evicted_tool_results,
            evicted_turns,
            needs_compaction: total > budget,
        }
    }

    /// Recalls durable memories relevant to `query` with a progressive fallback ladder.
    ///
    /// The store's FTS5 query joins terms with a space, i.e. implicit AND, so a natural-language
    /// query almost never matches. Rather than collapsing straight to recency, we retry with the
    /// query's longest terms: full query, then the longest 3, then the longest 2 — and then
    /// nothing: unrelated recency must not be injected as if it were relevant.
    async fn recall_relevant_memories(
        &self,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> MemoryResult<Vec<MemoryItemDto>> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        for attempt in recall_query_ladder(query, self.config.recall_min_term_len) {
            let items = self.db.search_memories(bot_id, &attempt, limit).await?;
            if !items.is_empty() {
                return Ok(items);
            }
        }

        Ok(Vec::new())
    }

    /// Checks whether active messages exceed the token budget (`compact_after_tokens`, or the
    /// window-derived budget when `context_window` is configured) or `compact_after_messages`,
    /// and if so performs compaction.
    pub async fn maybe_compact(&self, bot_id: &str) -> MemoryResult<Option<CompactionReport>> {
        self.maybe_compact_with_window(bot_id, None).await
    }

    /// [`Self::maybe_compact`] with an explicit, caller-resolved model context window.
    pub async fn maybe_compact_with_window(
        &self,
        bot_id: &str,
        context_window: Option<u64>,
    ) -> MemoryResult<Option<CompactionReport>> {
        let active = self.db.list_active_messages(bot_id).await?;
        let total_tokens: u32 = active.iter().map(|m| m.token_count).sum();
        let budget = self.config.budget_for(context_window);

        let needs_compact =
            active.len() > self.config.compact_after_messages || total_tokens > budget.usable_input;
        if !needs_compact {
            return Ok(None);
        }

        self.compact_bot(bot_id, false).await
    }

    /// Compacts older active messages into a fixed Markdown summary template, extracts durable
    /// facts via `on_before_compact`, advances `compacted_up_to_msg_id`, and emits
    /// `EventKind::BotCompacted`.
    pub async fn compact_bot(
        &self,
        bot_id: &str,
        force: bool,
    ) -> MemoryResult<Option<CompactionReport>> {
        self.db
            .get_bot(bot_id)
            .await?
            .ok_or_else(|| MemoryError::BotNotFound(bot_id.to_string()))?;
        let compaction_state = self.db.get_bot_compaction_state(bot_id).await?;
        let previous_summary = compaction_state
            .as_ref()
            .and_then(|state| state.summary_markdown.clone());

        let active = self.db.list_active_messages(bot_id).await?;
        // Tool-group-safe cut: the first message that stays active must be a user message or a
        // plain assistant reply, never an orphaned `Tool` row whose `tool_calls` were summarized.
        let compact_count = safe_compact_boundary(&active, self.config.keep_recent_messages, true);

        if compact_count == 0 || (!force && compact_count < 2) {
            return Ok(None);
        }

        let to_compact = &active[..compact_count];
        let cutoff_msg = &to_compact[to_compact.len() - 1];
        let cutoff_msg_id = cutoff_msg.id.clone();

        let hook_payload = serde_json::json!({
            "bot_id": bot_id,
            "cutoff_msg_id": cutoff_msg_id,
            "messages": to_compact,
            "extracted_facts": [],
        });

        let to_compact_owned = to_compact.to_vec();
        let decision = self
            .plugin_manager
            .invoke_hook_pipeline(
                HookPoint::OnBeforeCompact,
                hook_payload,
                move |mut p| async move {
                    let facts = extract_default_facts(&to_compact_owned);
                    p["extracted_facts"] = serde_json::to_value(&facts)
                        .map_err(|e| HookError::HandlerFailed(e.to_string()))?;
                    Ok(HookDecision::Modify { payload: p })
                },
            )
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
                    scope: "chat_fact".to_string(),
                    kind: "fact".to_string(),
                    content: fact.clone(),
                })
                .await?;
            persisted_facts += 1;
        }

        let summary_markdown = format_fixed_compaction_summary(
            previous_summary.as_deref(),
            to_compact,
            &extracted_facts,
        );

        self.db
            .update_bot_compaction(bot_id, Some(&summary_markdown), Some(&cutoff_msg_id))
            .await?;

        let event_kind = EventKind::BotCompacted {
            bot_id: bot_id.to_string(),
            compacted_up_to_msg_id: cutoff_msg_id.clone(),
            summary_markdown: summary_markdown.clone(),
        };
        if let Ok(env) = self.db.append_event(Some(bot_id), &event_kind).await {
            let _ = self.event_tx.send(env);
        }

        let after_payload = serde_json::json!({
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
            bot_id: bot_id.to_string(),
            compacted_up_to_message_id: cutoff_msg_id,
            compacted_message_count: compact_count,
            extracted_facts_count: persisted_facts,
            summary_markdown,
        }))
    }

    /// Extracts durable facts from the bot's still-active messages (via the same
    /// `on_before_compact` pipeline compaction uses) and persists new ones as
    /// `chat_fact` memories. Used when a bot chat is cleared: the facts survive even
    /// though the messages are archived right afterwards. Returns how many facts were
    /// inserted; exact-duplicate content already stored for the bot is skipped.
    pub async fn flush_bot_facts(&self, bot_id: &str) -> MemoryResult<u32> {
        let messages = self.db.list_active_messages(bot_id).await?;
        if messages.is_empty() {
            return Ok(0);
        }
        let cutoff_msg_id = messages.last().map(|m| m.id.clone()).unwrap_or_default();
        let messages_owned = messages.clone();
        let hook_payload = serde_json::json!({
            "bot_id": bot_id,
            "cutoff_msg_id": cutoff_msg_id,
            "messages": messages,
            "extracted_facts": [],
        });
        let decision = self
            .plugin_manager
            .invoke_hook_pipeline(
                HookPoint::OnBeforeCompact,
                hook_payload,
                move |mut p| async move {
                    let facts = extract_default_facts(&messages_owned);
                    p["extracted_facts"] = serde_json::to_value(&facts)
                        .map_err(|e| HookError::HandlerFailed(e.to_string()))?;
                    Ok(HookDecision::Modify { payload: p })
                },
            )
            .await?;

        if let HookDecision::Block { .. } = decision {
            return Ok(0);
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

        let mut seen: BTreeSet<String> = self
            .db
            .list_memories(bot_id, None, 1000)
            .await?
            .into_iter()
            .map(|m| m.content)
            .collect();
        let mut inserted = 0u32;
        for fact in &extracted_facts {
            let fact = fact.trim();
            if fact.is_empty() || !seen.insert(fact.to_string()) {
                continue;
            }
            self.db
                .add_memory(NewMemory {
                    id: None,
                    bot_id: bot_id.to_string(),
                    scope: "chat_fact".to_string(),
                    kind: "fact".to_string(),
                    content: fact.to_string(),
                })
                .await?;
            inserted += 1;
        }
        Ok(inserted)
    }
    /// Searches raw SQLite `messages_fts` and `memories_fts`, returning full unpruned content.
    pub async fn recall_history(
        &self,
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
                if msg.bot_id == bot_id {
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

        let msg_matches = self
            .db
            .search_messages_for_bot(bot_id, query, limit)
            .await?;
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
    pruned_stub(
        &msg.id,
        &msg.content_text,
        preview_chars,
        msg.raw_artifact_path.as_deref(),
    )
}

/// Renders the compact stub shown to the model in place of a pruned/elided tool result.
fn pruned_stub(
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

/// Renders the attachment manifest appended to a user message in model
/// context. Deliberately a suffix of the message (never the system prompt):
/// the cacheable prefix stays untouched.
pub fn attachment_manifest(attachments: &[AttachmentDto]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\n\n[Bu mesaja ekler bırakıldı (içerik buraya eklenmedi; dosyalar çalışma alanında):"
    );
    for att in attachments {
        out.push_str(&format!(
            "\n- `{}` ({} bayt) — metin için fs_read, ikili/belge için shell aracını kullan",
            att.rel_path, att.size_bytes
        ));
    }
    out.push_str("\n]");
    out
}

/// A message in the eviction working set: its rendered content plus the running token estimate.
#[derive(Debug, Clone)]
struct WorkingMessage {
    id: String,
    role: MessageRole,
    content: String,
    tool_calls: Vec<ToolCallDto>,
    tool_call_id: Option<String>,
    tokens: u32,
    /// True once this row's content is a stub rather than the raw payload.
    elided: bool,
}

impl WorkingMessage {
    fn into_chat_message(self) -> ChatMessage {
        ChatMessage {
            role: self.role,
            content: self.content,
            tool_calls: self.tool_calls,
            tool_call_id: self.tool_call_id,
            cache_control: false,
        }
    }
}

/// What the eviction ladder removed, journaled by the caller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct EvictionReport {
    evicted_tool_results: usize,
    evicted_turns: usize,
    needs_compaction: bool,
}

/// Token estimate for one rendered message, including its tool-call arguments.
fn message_tokens(content: &str, tool_calls: &[ToolCallDto]) -> u32 {
    let mut tokens = estimate_tokens(content);
    for tc in tool_calls {
        tokens = tokens.saturating_add(estimate_tokens(&tc.name));
        tokens = tokens.saturating_add(estimate_tokens(&tc.arguments.to_string()));
    }
    tokens
}

/// Whole-turn spans `[start, end)`: a `User` message up to (but excluding) the next `User`
/// message. An assistant-with-`tool_calls` and all of its `Tool` rows always land in one span,
/// so dropping a span can never orphan a tool result.
fn turn_groups(messages: &[WorkingMessage]) -> Vec<(usize, usize)> {
    if messages.is_empty() {
        return Vec::new();
    }
    let mut bounds: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == MessageRole::User)
        .map(|(i, _)| i)
        .collect();
    if bounds.first().copied() != Some(0) {
        bounds.insert(0, 0);
    }
    let mut groups = Vec::with_capacity(bounds.len());
    for (i, start) in bounds.iter().copied().enumerate() {
        let end = bounds.get(i + 1).copied().unwrap_or(messages.len());
        if end > start {
            groups.push((start, end));
        }
    }
    groups
}

/// Marks exactly one message (the last cache-stable one) as the prompt-cache breakpoint.
///
/// The chosen message is the last assistant/tool row of the current turn — or, on the turn's
/// first iteration, the user message that opened it. `<system-update>` tails are appended after
/// the breakpoint and are never selected, so a changing roster/memory block cannot invalidate
/// the cached prefix.
///
/// Note for the provider adapters: this sets the hint on assistant and tool rows too. An adapter
/// that only renders `cache_control` on user/system text blocks (as `build_anthropic_request_body`
/// does today) will silently drop the breakpoint during a tool loop; it should emit
/// `cache_control` on the assistant text block and on the `tool_result` block to honor this.
fn apply_cache_breakpoint(messages: &mut [ChatMessage], enabled: bool) {
    for msg in messages.iter_mut() {
        msg.cache_control = false;
    }
    if !enabled {
        return;
    }
    let is_stable = |m: &ChatMessage| {
        m.role != MessageRole::System && !m.content.trim_start().starts_with("<system-update")
    };
    let target = messages.iter().rposition(is_stable);
    if let Some(idx) = target {
        messages[idx].cache_control = true;
    }
}

/// Estimated prompt tokens for a fully assembled context.
fn estimate_context_tokens(messages: &[ChatMessage]) -> u32 {
    messages
        .iter()
        .fold(0u32, |acc, m| {
            acc.saturating_add(message_tokens(&m.content, &m.tool_calls))
        })
        .max(1)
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

/// Builds the progressive recall queries for `raw`: the full query, then its longest 3 terms,
/// then its longest 2 terms. Terms shorter than `min_term_len` are dropped because they match
/// almost everything in FTS5. The result is ordered from most to least specific and deduplicated.
fn recall_query_ladder(raw: &str, min_term_len: usize) -> Vec<String> {
    let min_len = min_term_len.max(1);
    let mut terms: Vec<&str> = raw
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map(str::trim)
        .filter(|t| t.chars().count() >= min_len)
        .collect();
    terms.sort_unstable();
    terms.dedup();

    let mut ladder: Vec<String> = Vec::new();
    let full = raw.trim();
    if !full.is_empty() {
        ladder.push(full.to_string());
    }

    for take in [3usize, 2] {
        if terms.len() <= take {
            continue;
        }
        let mut best = terms.clone();
        best.sort_by_key(|t| std::cmp::Reverse(t.chars().count()));
        let candidate = best[..take].join(" ");
        if !ladder.iter().any(|q| q.eq_ignore_ascii_case(&candidate)) {
            ladder.push(candidate);
        }
    }

    ladder
}

/// Chooses the compaction cut index so the first surviving message is a `User` message or an
/// assistant without `tool_calls`, never an orphaned `Tool` row.
///
/// `keep` is the requested number of trailing messages to retain, so the requested cut is
/// `len - keep`. The boundary is walked *backwards* whenever it would land inside a tool group,
/// so the cut only ever moves earlier than requested. When no clean boundary exists at or before
/// the requested cut, `fallback_from_end` decides the failure mode: `true` scans forward for the
/// next clean boundary (compacting more), `false` returns `0`, which callers read as "nothing to
/// compact" — a malformed window is never split.
fn safe_compact_boundary(active: &[MessageDto], keep: usize, fallback_from_end: bool) -> usize {
    // A single message is the whole window: there is nothing to compact and no boundary index
    // that could be valid.
    if active.len() < 2 {
        return 0;
    }
    let is_clean = |msg: &MessageDto| match msg.role {
        MessageRole::User => true,
        MessageRole::Assistant => msg.tool_calls.is_empty(),
        MessageRole::Tool | MessageRole::System => false,
    };

    let keep = keep.min(active.len() - 1);
    let requested = (active.len() - keep).clamp(1, active.len() - 1);
    if let Some(idx) = (1..=requested).rev().find(|idx| is_clean(&active[*idx])) {
        return idx;
    }
    if !fallback_from_end {
        return 0;
    }
    ((requested + 1)..active.len())
        .find(|idx| is_clean(&active[*idx]))
        .unwrap_or(0)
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
        "# Chat Summary\n\n\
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
    use kumo_proto::{BotRole, CreateBotRequest, ProviderKind};
    use std::path::PathBuf;
    use uuid::Uuid;

    use kumo_security::{ApprovalGate, Vault};
    use kumo_store::NewMessage;

    struct MemoryTestEnv {
        dir: PathBuf,
        db: Db,
        mgr: PluginManager,
        engine: MemoryEngine,
        bot_id: String,
    }

    impl MemoryTestEnv {
        async fn new(label: &str, cfg: MemoryConfig) -> Self {
            let dir =
                std::env::temp_dir().join(format!("kumo_mem_{label}_{}", Uuid::new_v4().simple()));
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
                    provider: ProviderKind::OpenAiCompat,
                    model: "test-model".into(),
                    base_url: None,
                    provider_config: None,
                    system_prompt: "Fixed system".into(),
                    is_primary: Some(true),
                    enabled_plugins: None,
                    max_delegation_depth: None,
                    appearance: None,
                })
                .await
                .unwrap();

            Self {
                dir,
                db,
                mgr,
                engine,
                bot_id: bot.id,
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
                bot_id: env.bot_id.clone(),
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
            .prune_oversized_tool_outputs(&env.bot_id)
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
            .build_context(&env.bot_id, "status", &[])
            .await
            .unwrap();
        assert_eq!(ctx.messages.len(), 1);
        assert!(ctx.messages[0].content.contains("[Tool output pruned"));
        assert!(!ctx.messages[0]
            .content
            .contains(&"log_line_padding ".repeat(10)));

        // FTS5 recall_history retrieves full unpruned raw output from SQLite
        let hits = env
            .engine
            .recall_history(&env.bot_id, "vps-alpha-9988", 5)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].is_pruned);
        assert_eq!(hits[0].content, raw_output);
    }

    #[tokio::test]
    async fn flush_bot_facts_inserts_once_and_dedups() {
        let env = MemoryTestEnv::new("flush", MemoryConfig::default()).await;
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "Remember the deploy host is alpha-777".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 10,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        let inserted = env.engine.flush_bot_facts(&env.bot_id).await.unwrap();
        assert!(
            inserted >= 1,
            "expected at least one flushed fact, got {inserted}"
        );

        let again = env.engine.flush_bot_facts(&env.bot_id).await.unwrap();
        assert_eq!(again, 0, "exact-duplicate facts must not be inserted twice");

        let mems = env.db.list_memories(&env.bot_id, None, 10).await.unwrap();
        assert!(mems
            .iter()
            .any(|m| m.scope == "chat_fact" && m.content.contains("alpha-777")));
    }

    #[tokio::test]
    async fn build_context_surfaces_pinned_first_vault_hits() {
        let env = MemoryTestEnv::new("vaultctx", MemoryConfig::default()).await;
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "vaultsecret zqxw12345 archived phrase".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 10,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        let pinned = env
            .db
            .add_memory(NewMemory {
                id: None,
                bot_id: env.bot_id.clone(),
                scope: "chat_fact".into(),
                kind: "fact".into(),
                content: "always-surface-pinned-fact".into(),
            })
            .await
            .unwrap();
        let pinned = env
            .db
            .set_memory_pinned(&pinned.id, true)
            .await
            .unwrap()
            .expect("pinned memory row");
        assert!(pinned.pinned);

        // Archived rows leave the working window but stay reachable via vault search.
        let archived = env.db.archive_bot_messages(&env.bot_id).await.unwrap();
        assert_eq!(archived, 1);

        let built = env
            .engine
            .build_context(&env.bot_id, "zqxw12345", &[])
            .await
            .unwrap();
        assert_eq!(
            built.recalled_memories.first().map(|m| m.id.as_str()),
            Some(pinned.id.as_str()),
            "pinned memories must surface first: {:?}",
            built.recalled_memories
        );
        assert!(built
            .recalled_memories
            .iter()
            .any(|m| m.scope == "vault" && m.content.contains("zqxw12345")));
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
                "Remember that production port is 8787 and database is wal_mode_primary."
                    .to_string()
            } else {
                format!("Turn message number {i}")
            };
            env.db
                .append_message(NewMessage {
                    id: None,
                    bot_id: env.bot_id.clone(),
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
            .maybe_compact(&env.bot_id)
            .await
            .unwrap()
            .expect("compaction should trigger");

        assert_eq!(report.compacted_message_count, 4);
        assert!(report.extracted_facts_count >= 1);
        assert!(report.summary_markdown.contains("# Chat Summary"));
        assert!(report.summary_markdown.contains("## Goals & Context"));
        assert!(report.summary_markdown.contains("## Key Decisions & Facts"));
        assert!(report
            .summary_markdown
            .contains("## Tool Activity & Artifacts"));
        assert!(report.summary_markdown.contains("## Open Threads"));

        let active_after = env.db.list_active_messages(&env.bot_id).await.unwrap();
        assert_eq!(active_after.len(), 2);

        let state = env
            .db
            .get_bot_compaction_state(&env.bot_id)
            .await
            .unwrap()
            .expect("bot compaction state");
        assert_eq!(
            state.compacted_up_to_message_id.as_deref(),
            Some(report.compacted_up_to_message_id.as_str())
        );

        // Old compacted message is still searchable via FTS5 recall_history!
        let hits = env
            .engine
            .recall_history(&env.bot_id, "wal_mode_primary", 5)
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
                    bot_id: env.bot_id.clone(),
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
            .maybe_compact(&env.bot_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(report.extracted_facts_count, 1);

        let memories = env.db.list_memories(&env.bot_id, None, 10).await.unwrap();
        assert_eq!(memories.len(), 1);
        assert_eq!(memories[0].content, "custom-luau-fact-only");
    }

    // ---------------------------------------------------------------- context budget

    #[test]
    fn budget_for_known_window_applies_ratio_then_reserve() {
        let cfg = MemoryConfig {
            context_budget_ratio: 0.70,
            reserve_output_tokens: 8_192,
            ..Default::default()
        };
        let budget = cfg.budget_for(Some(200_000));
        assert_eq!(budget.window, 200_000);
        assert_eq!(budget.reserve_output, 8_192);
        assert_eq!(budget.usable_input, 200_000u32 * 70 / 100 - 8_192);
        assert!(budget.is_known());
    }

    #[test]
    fn budget_for_unknown_window_falls_back_to_legacy_token_threshold() {
        let cfg = MemoryConfig {
            compact_after_tokens: 9_000,
            ..Default::default()
        };
        let budget = cfg.budget_for(None);
        assert_eq!(budget.window, 0);
        assert_eq!(budget.usable_input, 9_000);
        assert!(!budget.is_known());

        // An explicit zero is "unknown" too, and the configured window wins over the fallback.
        assert_eq!(cfg.budget_for(Some(0)).usable_input, 9_000);
        let with_window = MemoryConfig {
            context_window: 1_000_000,
            ..cfg.clone()
        };
        assert_eq!(with_window.budget_for(None).window, 1_000_000);
    }

    #[test]
    fn estimate_tokens_matches_chars_over_four() {
        assert_eq!(estimate_tokens(""), 1);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_tokens(&"x".repeat(4_000)), 1_000);
    }

    // ------------------------------------------------------------- eviction boundaries

    fn dto(id: &str, role: MessageRole, tool_calls: Vec<ToolCallDto>) -> MessageDto {
        MessageDto {
            id: id.to_string(),
            bot_id: "s".into(),
            role,
            content_text: format!("content {id}"),
            tool_calls,
            tool_call_id: None,
            token_count: 10,
            is_pruned: false,
            raw_artifact_path: None,
            attachments: Vec::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    fn call(id: &str) -> ToolCallDto {
        ToolCallDto {
            id: id.to_string(),
            name: "shell_exec".into(),
            arguments: serde_json::json!({ "cmd": "ls" }),
        }
    }

    #[test]
    fn safe_compact_boundary_never_leaves_an_orphaned_tool_row_first() {
        // u0 a1 u2 a3(tool_calls: c3a,c3b) t3a t3b u4 a5 u6 a7
        //      0  1  2   3                    4   5   6  7  8  9
        let active = vec![
            dto("u0", MessageRole::User, vec![]),
            dto("a1", MessageRole::Assistant, vec![]),
            dto("u2", MessageRole::User, vec![]),
            dto("a3", MessageRole::Assistant, vec![call("c3a"), call("c3b")]),
            dto("t3a", MessageRole::Tool, vec![]),
            dto("t3b", MessageRole::Tool, vec![]),
            dto("u4", MessageRole::User, vec![]),
            dto("a5", MessageRole::Assistant, vec![]),
            dto("u6", MessageRole::User, vec![]),
            dto("a7", MessageRole::Assistant, vec![]),
        ];

        // keep = 6 requests a cut at index 4, which is inside the a3 tool group (4 = t3a).
        // The walk steps back past the tool rows and their owning assistant to the user turn
        // that opens the group, so no group is ever split.
        let cut = safe_compact_boundary(&active, 6, true);
        assert_eq!(cut, 2);
        assert_eq!(active[cut].role, MessageRole::User);
        assert_ne!(active[cut].role, MessageRole::Tool);

        // Every keep value must keep the surviving window free of an orphaned Tool row, and the
        // cut never moves forward past the requested boundary (it only ever compacts less).
        for keep in 0..active.len() {
            let cut = safe_compact_boundary(&active, keep, true);
            if cut == 0 {
                continue;
            }
            let requested = active
                .len()
                .saturating_sub(keep.min(active.len() - 1))
                .clamp(1, active.len() - 1);
            assert!(
                cut <= requested,
                "keep={keep}: cut {cut} must not compact more than the requested {requested}"
            );
            assert_ne!(
                active[cut].role,
                MessageRole::Tool,
                "keep={keep} cut={cut} left an orphaned Tool row first"
            );
        }

        // Requesting a cut that only leaves trailing tool rows has no clean boundary at or before
        // it, so the backward walk lands on the owning assistant.
        let cut = safe_compact_boundary(&active[..6], 1, true);
        assert_eq!(cut, 2);
        assert_ne!(active[cut].role, MessageRole::Tool);
    }

    #[test]
    fn safe_compact_boundary_compacts_nothing_when_no_clean_boundary_exists() {
        let active = vec![
            dto("t0", MessageRole::Tool, vec![]),
            dto("t1", MessageRole::Tool, vec![]),
            dto("t2", MessageRole::Tool, vec![]),
        ];
        assert_eq!(safe_compact_boundary(&active, 0, false), 0);
        assert_eq!(safe_compact_boundary(&[], 3, true), 0);
        // Force-only path may scan forward and still finds nothing clean.
        assert_eq!(safe_compact_boundary(&active, 1, true), 0);

        // A one-message window has no compactable boundary at all (and must not underflow).
        let single = vec![dto("t0", MessageRole::Tool, vec![])];
        assert_eq!(safe_compact_boundary(&single, 0, true), 0);
        assert_eq!(safe_compact_boundary(&single, 5, true), 0);

        // Two messages: keep=0 asks for a cut at index 2, which is out of range for the survivor
        // set, so it clamps to 1 and keeps only the final message.
        let pair = vec![
            dto("u0", MessageRole::User, vec![]),
            dto("u1", MessageRole::User, vec![]),
        ];
        assert_eq!(safe_compact_boundary(&pair, 0, true), 1);
        assert_eq!(safe_compact_boundary(&pair, 1, true), 1);
    }

    fn working(
        id: &str,
        role: MessageRole,
        chars: usize,
        tool_calls: Vec<ToolCallDto>,
    ) -> WorkingMessage {
        let content = "x".repeat(chars);
        let tokens = message_tokens(&content, &tool_calls);
        WorkingMessage {
            id: id.to_string(),
            role,
            content,
            tool_calls,
            tool_call_id: None,
            tokens,
            elided: false,
        }
    }

    async fn engine_for_eviction(label: &str) -> MemoryTestEnv {
        MemoryTestEnv::new(label, MemoryConfig::default()).await
    }

    #[tokio::test]
    async fn tier1_elision_keeps_most_recent_three_tool_results() {
        let env = engine_for_eviction("tier1").await;
        // One user turn with an assistant calling 6 tools, results of 4_000 chars each (~1_000
        // tokens). A 3_500-token budget forces tier 1 but not tier 2.
        let mut messages = vec![
            working("u0", MessageRole::User, 40, vec![]),
            working(
                "a0",
                MessageRole::Assistant,
                40,
                (0..6).map(|i| call(&format!("c{i}"))).collect(),
            ),
        ];
        for i in 0..6 {
            messages.push(working(&format!("t{i}"), MessageRole::Tool, 4_000, vec![]));
        }

        let report = env.engine.evict_to_budget(&mut messages, 3_500);

        assert!(report.evicted_tool_results > 0);
        assert_eq!(
            report.evicted_turns, 0,
            "tier 1 alone must satisfy the budget"
        );
        assert!(!report.needs_compaction);

        // The three most recent tool results (t3, t4, t5) stay byte-identical.
        for (idx, msg) in messages.iter().enumerate().skip(2) {
            let protected = idx >= 5;
            if protected {
                assert_eq!(
                    msg.content,
                    "x".repeat(4_000),
                    "{} must not be elided",
                    msg.id
                );
                assert!(!msg.elided);
            } else if msg.elided {
                assert!(
                    msg.content.starts_with(PRUNED_STUB_PREFIX),
                    "{} was elided but is not a stub",
                    msg.id
                );
            }
        }
        // Elision always starts from the oldest tool result, never from the middle.
        let first_live = messages
            .iter()
            .skip(2)
            .position(|m| !m.elided)
            .map(|p| p + 2);
        if let Some(first_live) = first_live {
            assert!(
                messages[first_live..].iter().all(|m| !m.elided),
                "elision must be a prefix of the tool results"
            );
        }
        // Only tool results are ever elided; the assistant's tool_calls stay visible.
        assert!(messages[0..2].iter().all(|m| !m.elided));
        assert_eq!(messages[1].tool_calls.len(), 6);

        // Elision stops the moment the window fits: restoring the last elided result must push
        // it back over budget.
        let total: u32 = messages
            .iter()
            .map(|m| message_tokens(&m.content, &m.tool_calls))
            .sum();
        assert!(total <= 3_500, "elision must reach the budget, got {total}");
        let last_elided = messages
            .iter()
            .rposition(|m| m.elided)
            .expect("at least one result was elided");
        let restored = total
            + message_tokens(&"x".repeat(4_000), &messages[last_elided].tool_calls)
            - message_tokens(
                &messages[last_elided].content,
                &messages[last_elided].tool_calls,
            );
        assert!(
            restored > 3_500,
            "eliding one fewer result should still exceed the budget, got {restored}"
        );
    }

    #[tokio::test]
    async fn tier2_drops_whole_turns_without_splitting_tool_groups() {
        let env = engine_for_eviction("tier2").await;
        // 4 turns. Turn 1 has a 2-call tool group; turns 2-4 are plain exchanges. A tiny budget
        // forces tier 2 after tier 1 has nothing left to elide.
        let mut messages = vec![working("u0", MessageRole::User, 400, vec![])];
        messages.push(working(
            "a0",
            MessageRole::Assistant,
            400,
            vec![call("c0a"), call("c0b")],
        ));
        messages.push(working("t0a", MessageRole::Tool, 400, vec![]));
        messages.push(working("t0b", MessageRole::Tool, 400, vec![]));
        for turn in 1..4 {
            messages.push(working(&format!("u{turn}"), MessageRole::User, 400, vec![]));
            messages.push(working(
                &format!("a{turn}"),
                MessageRole::Assistant,
                400,
                vec![],
            ));
        }

        let report = env.engine.evict_to_budget(&mut messages, 100);

        assert!(report.evicted_turns > 0);
        assert_ne!(
            messages.first().map(|m| m.role),
            Some(MessageRole::Tool),
            "the surviving window must not start with an orphaned Tool row"
        );
        // The assistant that owns the group and both of its tool rows survive or vanish together.
        let owns_group = messages.iter().any(|m| m.id == "a0");
        let has_first = messages.iter().any(|m| m.id == "t0a");
        let has_second = messages.iter().any(|m| m.id == "t0b");
        assert_eq!(
            owns_group, has_first,
            "tool group was split: assistant dropped but tool rows remained"
        );
        assert_eq!(has_first, has_second, "tool group lost one of its results");
        // Every remaining Tool row still belongs to a visible assistant call.
        for (idx, msg) in messages.iter().enumerate() {
            if msg.role == MessageRole::Tool {
                let owner = messages[..idx]
                    .iter()
                    .rev()
                    .find(|m| m.role == MessageRole::Assistant && !m.tool_calls.is_empty());
                assert!(
                    owner.is_some(),
                    "Tool row {} survived without its owning assistant",
                    msg.id
                );
            }
        }
    }

    // ------------------------------------------------------------- cache breakpoints

    #[tokio::test]
    async fn cache_breakpoint_is_single_and_never_on_a_system_update() {
        let env = MemoryTestEnv::new("cache_bp", MemoryConfig::default()).await;
        for (role, text) in [
            (MessageRole::User, "hello there"),
            (MessageRole::Assistant, "hi, how can I help?"),
            (MessageRole::User, "check the deploy"),
        ] {
            env.db
                .append_message(NewMessage {
                    id: None,
                    bot_id: env.bot_id.clone(),
                    role,
                    content_text: text.into(),
                    tool_calls: vec![],
                    tool_call_id: None,
                    token_count: 8,
                    raw_artifact_path: None,
                })
                .await
                .unwrap();
        }

        let ctx = env
            .engine
            .build_context(
                &env.bot_id,
                "deploy status",
                &["bot-worker joined the roster".to_string()],
            )
            .await
            .unwrap();

        let marked: Vec<usize> = ctx
            .messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.cache_control)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            marked.len(),
            1,
            "exactly one message may carry the breakpoint"
        );

        let idx = marked[0];
        assert_eq!(ctx.messages[idx].role, MessageRole::User);
        assert_eq!(ctx.messages[idx].content, "check the deploy");
        // The breakpoint sits *before* every `<system-update>` tail block.
        for (i, msg) in ctx.messages.iter().enumerate() {
            if msg.content.trim_start().starts_with("<system-update") {
                assert!(
                    i > idx,
                    "system-update at {i} must come after the breakpoint"
                );
                assert!(!msg.cache_control);
            }
        }
        assert!(ctx.messages.last().unwrap().content.contains("bot-worker"));
        assert!(ctx.estimated_tokens > 0);
        assert_eq!(ctx.evicted_tool_results, 0);
        assert_eq!(ctx.evicted_turns, 0);
    }

    #[tokio::test]
    async fn cache_breakpoint_can_be_disabled() {
        let env = MemoryTestEnv::new(
            "cache_bp_off",
            MemoryConfig {
                enable_message_cache_breakpoint: false,
                ..Default::default()
            },
        )
        .await;
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "hello".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 2,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        let ctx = env
            .engine
            .build_context(&env.bot_id, "hello", &[])
            .await
            .unwrap();
        assert!(ctx.messages.iter().all(|m| !m.cache_control));
    }

    #[tokio::test]
    async fn cache_breakpoint_follows_the_tool_loop_and_skips_the_dynamic_tail() {
        let env = MemoryTestEnv::new("cache_bp_tools", MemoryConfig::default()).await;
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "read two files".into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 5,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: String::new(),
                tool_calls: vec![call("call_a"), call("call_b")],
                tool_call_id: None,
                token_count: 5,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
        for (idx, call_id) in ["call_a", "call_b"].iter().enumerate() {
            env.db
                .append_message(NewMessage {
                    id: None,
                    bot_id: env.bot_id.clone(),
                    role: MessageRole::Tool,
                    content_text: format!("result {idx}"),
                    tool_calls: vec![],
                    tool_call_id: Some((*call_id).into()),
                    token_count: 5,
                    raw_artifact_path: None,
                })
                .await
                .unwrap();
        }

        let ctx = env
            .engine
            .build_context(&env.bot_id, "read two files", &[])
            .await
            .unwrap();

        let marked: Vec<usize> = ctx
            .messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.cache_control)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(marked.len(), 1);
        // Mid tool-loop the stable tail is the last tool result, not the assistant call.
        assert_eq!(marked[0], ctx.messages.len() - 1);
        assert_eq!(ctx.messages[marked[0]].role, MessageRole::Tool);
        assert_eq!(ctx.messages[marked[0]].content, "result 1");
    }

    // ---------------------------------------------------------- tier 3: compaction

    #[tokio::test]
    async fn tier3_compacts_when_elision_and_dropping_cannot_fit_the_window() {
        let env = MemoryTestEnv::new(
            "tier3",
            MemoryConfig {
                keep_recent_messages: 2,
                tool_output_preview_chars: 20,
                ..Default::default()
            },
        )
        .await;

        // Four turns of plain dialogue where every message is far larger than the whole window.
        for turn in 0..4 {
            env.db
                .append_message(NewMessage {
                    id: None,
                    bot_id: env.bot_id.clone(),
                    role: MessageRole::User,
                    content_text: format!("Remember goal {turn}: {}", "z".repeat(2_000)),
                    tool_calls: vec![],
                    tool_call_id: None,
                    token_count: 600,
                    raw_artifact_path: None,
                })
                .await
                .unwrap();
            env.db
                .append_message(NewMessage {
                    id: None,
                    bot_id: env.bot_id.clone(),
                    role: MessageRole::Assistant,
                    content_text: "y".repeat(2_000),
                    tool_calls: vec![],
                    tool_call_id: None,
                    token_count: 600,
                    raw_artifact_path: None,
                })
                .await
                .unwrap();
        }

        // A 4k window with an 8k reserve yields a 1-token usable input: nothing can fit.
        let ctx = env
            .engine
            .build_context_with_window(&env.bot_id, "goal 3", &[], Some(4_000))
            .await
            .unwrap();

        let summary = ctx
            .summary_markdown
            .as_deref()
            .expect("tier 3 must have compacted and produced a summary");
        assert!(summary.contains("# Chat Summary"));

        // The summary is delivered as a tail block, after the cache-stable prefix.
        let tail = ctx.messages.last().unwrap();
        assert_eq!(tail.role, MessageRole::System);
        assert!(tail.content.starts_with("<system-update"));
        assert!(!tail.cache_control);
        assert!(
            ctx.messages
                .iter()
                .any(|m| m.content.contains("type=\"chat_summary\"")),
            "the fresh summary must reach the model as a tail block"
        );

        // Compaction happened, so the surviving window is a safe tail rather than a split group.
        assert_ne!(
            ctx.messages.first().map(|m| m.role),
            Some(MessageRole::Tool)
        );
        // The window is still over the (pathologically small) budget, and says so.
        assert!(ctx.needs_compaction);
    }

    // ------------------------------------------------------------ tool output offload

    #[tokio::test]
    async fn oversized_tool_output_is_offloaded_to_disk_and_stubbed_in_context() {
        let dir =
            std::env::temp_dir().join(format!("kumo_mem_offload_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let env = MemoryTestEnv::new(
            "offload",
            MemoryConfig {
                tool_output_max_tokens: 10,
                workspace_root: Some(dir.clone()),
                ..Default::default()
            },
        )
        .await;

        let raw = "T".repeat(4_000);
        let tool_msg = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Tool,
                content_text: raw.clone(),
                tool_calls: vec![],
                tool_call_id: Some("call_big".into()),
                token_count: 1_000,
                raw_artifact_path: None,
            })
            .await
            .unwrap();

        let path = env
            .engine
            .offload_tool_output(&env.bot_id, &tool_msg.id, &raw)
            .await
            .unwrap();
        assert!(path.ends_with(&format!("{}.txt", tool_msg.id)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);

        let ctx = env
            .engine
            .build_context(&env.bot_id, "status", &[])
            .await
            .unwrap();
        assert_eq!(ctx.messages.len(), 1);
        assert!(ctx.messages[0].content.starts_with(PRUNED_STUB_PREFIX));
        assert!(ctx.messages[0].content.contains(&path));

        // Raw text stays recoverable in SQLite, and the offload path is persisted.
        let stored = env.db.get_message(&tool_msg.id).await.unwrap().unwrap();
        assert_eq!(stored.content_text, raw);
        assert_eq!(stored.raw_artifact_path.as_deref(), Some(path.as_str()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------ recall ladder

    #[test]
    fn recall_ladder_prefers_full_query_then_longest_terms() {
        let ladder = recall_query_ladder("what did we deploy to production yesterday", 3);
        assert_eq!(ladder[0], "what did we deploy to production yesterday");
        assert_eq!(ladder[1], "production yesterday deploy");
        assert_eq!(ladder[2], "production yesterday");
        assert_eq!(ladder.len(), 3);

        // Short/noisy queries produce no narrower variants, and blanks produce nothing at all.
        assert_eq!(recall_query_ladder("deploy prod", 3), vec!["deploy prod"]);
        assert!(recall_query_ladder("   ", 3).is_empty());
    }
}
