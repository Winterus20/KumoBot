use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Aggregated token usage and runtime telemetry exposed by `kumod`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TelemetrySummary {
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cached_tokens: u64,
    pub estimated_cost_usd: f64,
    pub active_sessions: u32,
    pub active_plugins: u32,
}
