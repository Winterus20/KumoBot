use std::collections::BTreeSet;

use kumo_hooks::HookError;
use kumo_proto::{
    AttachmentDto, HookDecision, HookPoint, MemoryItemDto, MessageDto, MessageRole, ToolCallDto,
};
use kumo_provider::ChatMessage;

use super::config::{estimate_tokens, ContextBudget, MemoryError, MemoryResult};
use super::engine::MemoryEngine;
use super::pruning::pruned_stub;

/// Number of most recent tool results that the in-context eviction ladder never elides.
const PROTECTED_RECENT_TOOL_RESULTS: usize = 3;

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

impl MemoryEngine {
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
    pub(crate) fn evict_to_budget(
        &self,
        working: &mut Vec<WorkingMessage>,
        budget: u32,
    ) -> EvictionReport {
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
}

/// Renders the attachment manifest appended to a user message in model
/// context. Deliberately a suffix of the message (never the system prompt):
/// the cacheable prefix stays untouched.
pub fn attachment_manifest(attachments: &[AttachmentDto]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\n\n[Bu mesaja ekler bırakıldı (içerik buraya eklenmedi; dosyalar çalışma alanında):",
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
pub(crate) struct WorkingMessage {
    pub(crate) id: String,
    pub(crate) role: MessageRole,
    pub(crate) content: String,
    pub(crate) tool_calls: Vec<ToolCallDto>,
    pub(crate) tool_call_id: Option<String>,
    pub(crate) tokens: u32,
    /// True once this row's content is a stub rather than the raw payload.
    pub(crate) elided: bool,
}

impl WorkingMessage {
    fn into_chat_message(self) -> ChatMessage {
        ChatMessage {
            role: self.role,
            content: self.content,
            // Rebuilt from the store: text only, by construction. The
            // ephemeral turn images (Faz D §4.2) never reach this path.
            images: Vec::new(),
            tool_calls: self.tool_calls,
            tool_call_id: self.tool_call_id,
            cache_control: false,
        }
    }
}

/// What the eviction ladder removed, journaled by the caller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct EvictionReport {
    pub(crate) evicted_tool_results: usize,
    pub(crate) evicted_turns: usize,
    pub(crate) needs_compaction: bool,
}

/// Token estimate for one rendered message, including its tool-call arguments.
pub(crate) fn message_tokens(content: &str, tool_calls: &[ToolCallDto]) -> u32 {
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
/// The hint lands on assistant and tool rows too, so every adapter that can express a
/// breakpoint must render it on all of them: `build_anthropic_request_body` does that today
/// (user/system text block, assistant text block, the `tool_use` block that closes an assistant
/// tool turn, and the last block of the coalesced `tool_result` turn), which is what keeps the
/// breakpoint alive across a tool loop. The OpenAI-compatible adapter carries no explicit marker
/// by design: those rails cache prompt prefixes implicitly (see
/// `build_openai_request_body`).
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
