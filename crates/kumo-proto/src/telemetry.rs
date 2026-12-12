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

/// One subscription-quota window for a provider (for example a 5h, weekly or monthly
/// allowance), as a separate axis from token spend.
///
/// Windows are never converted into dollars and never summed with an estimated cost:
/// a percentage of remaining entitlement and a wallet balance are independent facts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuotaWindowSummary {
    /// Window label: `plan`, `free`, `wallet`, `5h`, `weekly`, `monthly`,
    /// `credits`, `session_credits`, `requests`, the legacy `quota`, or a
    /// model-group label such as `<group> 5h` / `<group> weekly`.
    pub label: String,
    /// Percentage of the window remaining, 0-100. `None` when unlimited or unknown.
    pub remaining_percentage: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub is_unlimited: bool,
}

/// Per-provider usage for the telemetry dashboard: quota windows plus the token and
/// cost totals recorded locally for that provider.
///
/// `rail_id` is the wire identifier shared with the UI `ProviderRailId` type
/// (`token_harbor`, `acp_opencode`, `acp_antigravity`, `copilot_sdk`).
/// `estimated_cost_usd` is `None` when no verified price existed for the provider,
/// so an unpriced provider never reads as a free one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderUsageSummary {
    pub rail_id: String,
    #[serde(default)]
    pub windows: Vec<QuotaWindowSummary>,
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cached_tokens: u64,
    pub estimated_cost_usd: Option<f64>,
    /// Wallet balance in USD when the provider reports one (TokenHarbor). This is a
    /// balance, not a charge, and is never folded into `estimated_cost_usd`.
    pub wallet_usd: Option<f64>,
    /// Requests recorded today (UTC) for this provider, when counted.
    pub today_requests: Option<u64>,
    /// `true` when the figures are locally derived estimates rather than
    /// provider-reported values, so the UI can mark them as approximate.
    pub estimated: bool,
    /// Timestamp of the newest quota observation behind `windows`, when any exists.
    pub observed_at: Option<String>,
}

/// Token usage of a single completed turn, carried by `EventKind::TurnCompleted`.
///
/// Buckets mirror the normalized accounting the daemon records for the turn:
/// `uncached_input` excludes both cache axes. `cache_read`/`cache_write` are
/// measured counts reported by the accounting layer; when the provider
/// exposed no cache axis the layer reports a measured zero, so the wire
/// value cannot distinguish "unreported" from "zero" (the `Option` only
/// guards against a layer that has no bucket at all). `estimated` is `true`
/// when at least one call of the turn was derived locally because the
/// provider reported no usage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TurnUsageDto {
    pub uncached_input: u64,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    pub output: u64,
    pub estimated: bool,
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
    /// Per-provider breakdown (quota windows, token totals, wallet and today's
    /// request count). Defaults to empty so older payloads stay readable.
    #[serde(default)]
    pub providers: Vec<ProviderUsageSummary>,
    pub active_bots: u32,
    pub active_plugins: u32,
}
