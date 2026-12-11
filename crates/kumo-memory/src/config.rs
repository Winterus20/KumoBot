use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use kumo_hooks::HookError;
use kumo_store::StoreError;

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
