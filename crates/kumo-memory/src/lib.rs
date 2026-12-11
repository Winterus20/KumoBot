//! Default Rust memory, early tool-output pruning, compaction engine, and FTS5 recall.

mod compaction;
mod config;
mod context;
mod engine;
mod pruning;
mod recall;

#[cfg(test)]
mod tests;

pub use compaction::{format_fixed_compaction_summary, CompactionReport};
pub use config::{estimate_tokens, ContextBudget, MemoryConfig, MemoryError, MemoryResult};
pub use context::{attachment_manifest, BuiltContext};
pub use engine::MemoryEngine;
pub use pruning::format_pruned_stub;
pub use recall::RecallHit;

#[cfg(test)]
pub(crate) use compaction::safe_compact_boundary;
#[cfg(test)]
pub(crate) use context::{message_tokens, WorkingMessage};
#[cfg(test)]
pub(crate) use pruning::PRUNED_STUB_PREFIX;
#[cfg(test)]
pub(crate) use recall::recall_query_ladder;
