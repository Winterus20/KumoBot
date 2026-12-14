use std::collections::BTreeSet;

use chrono::Utc;
use kumo_hooks::HookError;
use kumo_proto::{EventKind, HookDecision, HookPoint, MessageDto, MessageRole};
use kumo_store::NewMemory;
use serde::{Deserialize, Serialize};

use super::config::{MemoryError, MemoryResult};
use super::engine::MemoryEngine;

/// Summary report emitted when compaction runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionReport {
    pub bot_id: String,
    pub compacted_up_to_message_id: String,
    pub compacted_message_count: usize,
    pub extracted_facts_count: usize,
    pub summary_markdown: String,
}

impl MemoryEngine {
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
pub(crate) fn safe_compact_boundary(
    active: &[MessageDto],
    keep: usize,
    fallback_from_end: bool,
) -> usize {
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
