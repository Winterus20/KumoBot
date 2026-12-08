use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Subscription quota snapshot as a separate axis from token spend.
///
/// A quota is an observation of remaining entitlement, not a charge: its percentage is
/// never converted into dollars and never summed with `estimated_cost_usd`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuotaSummary {
    /// Percentage of entitlement remaining, 0-100. `None` when unlimited or unknown.
    pub remaining_percentage: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub is_unlimited: bool,
    /// Reporting adapter: `copilot` or `acp`.
    pub source: String,
}

/// Aggregated token usage and runtime telemetry exposed by `kumod`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TelemetrySummary {
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cached_tokens: u64,
    pub estimated_cost_usd: f64,
    /// Usage rows with no verified price; the dollar total is a lower bound when non-zero.
    pub cost_unknown_records: u64,
    /// Usage rows whose token counts were locally estimated rather than provider-reported.
    pub estimated_usage_records: u64,
    /// Most recent subscription quota observation, when one was ever recorded.
    pub quota: Option<QuotaSummary>,
    pub active_sessions: u32,
    pub active_plugins: u32,
}
