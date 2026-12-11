use std::collections::BTreeSet;

use kumo_proto::MemoryItemDto;
use serde::{Deserialize, Serialize};

use super::config::MemoryResult;
use super::engine::MemoryEngine;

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

impl MemoryEngine {
    /// Recalls durable memories relevant to `query` with a progressive fallback ladder.
    ///
    /// The store's FTS5 query joins terms with a space, i.e. implicit AND, so a natural-language
    /// query almost never matches. Rather than collapsing straight to recency, we retry with the
    /// query's longest terms: full query, then the longest 3, then the longest 2 — and then
    /// nothing: unrelated recency must not be injected as if it were relevant.
    pub(crate) async fn recall_relevant_memories(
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

/// Builds the progressive recall queries for `raw`: the full query, then its longest 3 terms,
/// then its longest 2 terms. Terms shorter than `min_term_len` are dropped because they match
/// almost everything in FTS5. The result is ordered from most to least specific and deduplicated.
pub(crate) fn recall_query_ladder(raw: &str, min_term_len: usize) -> Vec<String> {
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
