use axum::extract::State;
use axum::Json;
use kumo_proto::{ProviderUsageSummary, QuotaSummary, QuotaWindowSummary, TelemetrySummary};
use kumo_store::{rail_id_for_provider, Db, QuotaObservation, UsageTotals};
use serde::Deserialize;

use super::ApiError;
use crate::AppState;

pub async fn get_telemetry(
    State(state): State<AppState>,
) -> Result<Json<TelemetrySummary>, ApiError> {
    let totals = state.db.get_usage_totals().await?;
    let by_provider = state.db.get_usage_totals_by_provider().await?;
    let today_requests = state.db.get_today_request_counts().await?;
    let providers = build_provider_usage_summaries(&state.db, by_provider, today_requests).await?;
    // Quota is a separate axis from token spend: telemetry reports the newest observation
    // in the database (telemetry is global, not per-bot) and never folds it into USD.
    let quota = state
        .db
        .latest_quota_observation_any()
        .await?
        .map(|obs| QuotaSummary {
            remaining_percentage: obs.remaining_percentage,
            used: obs.used,
            size: obs.size,
            reset_at: obs.reset_at,
            is_unlimited: obs.is_unlimited,
            source: obs.source,
        });
    let active_plugins = state.plugin_manager.active_plugin_count().await;
    Ok(Json(TelemetrySummary {
        total_prompt_tokens: totals.total_prompt_tokens,
        total_completion_tokens: totals.total_completion_tokens,
        total_cached_tokens: totals.total_cached_tokens,
        estimated_cost_usd: totals.estimated_cost_usd,
        cost_unknown_records: totals.cost_unknown_records,
        estimated_usage_records: totals.estimated_records,
        quota,
        providers,
        active_bots: state.agent_loop.active_turn_count(),
        active_plugins,
    }))
}

/// Canonical display order for quota windows in provider summaries.
/// Windows not listed here (model-group labels) sort after these, alphabetically.
const QUOTA_WINDOW_PRIORITY: &[&str] = &[
    "plan",
    "5h",
    "weekly",
    "monthly",
    "credits",
    "session_credits",
    "free",
    "wallet",
    "requests",
    "quota",
];

#[derive(Default)]
struct ProviderUsageAcc {
    totals: Option<UsageTotals>,
    today_requests: Option<u64>,
    /// window label -> (summary, observed_at of the winning observation)
    windows: std::collections::HashMap<String, (QuotaWindowSummary, String)>,
    wallet_usd: Option<f64>,
}

fn quota_window_rank(label: &str) -> usize {
    QUOTA_WINDOW_PRIORITY
        .iter()
        .position(|known| *known == label)
        .unwrap_or(usize::MAX)
}

/// Merges per-provider usage totals, today counts and latest quota windows
/// into one summary per rail.
///
/// Stored provider values are translated through `rail_id_for_provider`; a
/// value with no rail mapping keeps its raw name as the rail id so its rows
/// stay visible instead of being dropped. Quota rows are read under both
/// stored spellings (Debug kind name and rail id). Windows sort by
/// `QUOTA_WINDOW_PRIORITY`, then alphabetically. `estimated_cost_usd` is
/// `None` when any row had no verified price (never a fabricated $0) or
/// when the rail has no usage rows at all.
async fn build_provider_usage_summaries(
    db: &Db,
    by_provider: Vec<(String, UsageTotals)>,
    today: Vec<(String, u64)>,
) -> Result<Vec<ProviderUsageSummary>, ApiError> {
    fn rail_key(provider: &str) -> String {
        rail_id_for_provider(provider)
            .map(str::to_string)
            .unwrap_or_else(|| provider.to_string())
    }
    let mut acc: std::collections::HashMap<String, ProviderUsageAcc> =
        std::collections::HashMap::new();
    let mut raw_keys: Vec<String> = by_provider
        .iter()
        .map(|(provider, _)| provider.clone())
        .chain(today.iter().map(|(provider, _)| provider.clone()))
        .collect();
    for (provider, totals) in by_provider {
        let entry = acc.entry(rail_key(&provider)).or_default();
        match &mut entry.totals {
            Some(cur) => {
                cur.total_prompt_tokens += totals.total_prompt_tokens;
                cur.total_completion_tokens += totals.total_completion_tokens;
                cur.total_cached_tokens += totals.total_cached_tokens;
                cur.total_cache_creation_tokens += totals.total_cache_creation_tokens;
                cur.estimated_cost_usd += totals.estimated_cost_usd;
                cur.records += totals.records;
                cur.cost_unknown_records += totals.cost_unknown_records;
                cur.estimated_records += totals.estimated_records;
            }
            None => entry.totals = Some(totals),
        }
    }
    for (provider, count) in today {
        let entry = acc.entry(rail_key(&provider)).or_default();
        entry.today_requests = Some(entry.today_requests.unwrap_or(0) + count);
    }
    raw_keys.extend(
        [
            "token_harbor",
            "TokenHarbor",
            "acp_opencode",
            "AcpExternal",
            "acp_antigravity",
            "copilot_sdk",
            "CopilotSdk",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    raw_keys.sort();
    raw_keys.dedup();
    for key in &raw_keys {
        let observations = db.latest_quota_observations_for_provider(key).await?;
        if observations.is_empty() {
            continue;
        }
        let entry = acc.entry(rail_key(key)).or_default();
        if entry.wallet_usd.is_none() {
            // Wallet balance comes from the wallet-window observation;
            // any other spelling that carried one is only a fallback.
            entry.wallet_usd = observations
                .iter()
                .find(|o| o.window_label == "wallet")
                .and_then(|o| o.wallet_usd)
                .or_else(|| observations.iter().find_map(|o| o.wallet_usd));
        }
        for obs in observations {
            let summary = QuotaWindowSummary {
                label: obs.window_label.clone(),
                remaining_percentage: obs.remaining_percentage,
                used: obs.used,
                size: obs.size,
                reset_at: obs.reset_at,
                is_unlimited: obs.is_unlimited,
            };
            match entry.windows.get(&obs.window_label) {
                Some((_, seen_at)) if *seen_at >= obs.observed_at => {}
                _ => {
                    entry
                        .windows
                        .insert(obs.window_label.clone(), (summary, obs.observed_at.clone()));
                }
            }
        }
    }
    let mut providers: Vec<ProviderUsageSummary> = acc
        .into_iter()
        .map(|(rail_id, entry)| {
            let ProviderUsageAcc {
                totals,
                today_requests,
                windows,
                wallet_usd,
            } = entry;
            let observed_at = windows
                .values()
                .map(|(_, ts)| ts.clone())
                .filter(|ts| !ts.trim().is_empty())
                .max();
            let mut windows: Vec<QuotaWindowSummary> =
                windows.into_values().map(|(w, _)| w).collect();
            windows.sort_by(|a, b| {
                quota_window_rank(&a.label)
                    .cmp(&quota_window_rank(&b.label))
                    .then_with(|| a.label.cmp(&b.label))
            });
            let totals = totals.unwrap_or_default();
            ProviderUsageSummary {
                rail_id,
                windows,
                total_prompt_tokens: totals.total_prompt_tokens,
                total_completion_tokens: totals.total_completion_tokens,
                total_cached_tokens: totals.total_cached_tokens,
                estimated_cost_usd: if totals.cost_unknown_records > 0 || totals.records == 0 {
                    None
                } else {
                    Some(totals.estimated_cost_usd)
                },
                wallet_usd,
                today_requests,
                estimated: totals.estimated_records > 0,
                observed_at,
            }
        })
        .collect();
    providers.sort_by(|a, b| a.rail_id.cmp(&b.rail_id));
    Ok(providers)
}

/// Request body for `POST /api/telemetry/refresh`. Both fields optional:
/// an empty body refreshes every rail.
#[derive(Debug, Default, Deserialize)]
pub struct RefreshTelemetryRequest {
    #[serde(default)]
    pub rail_id: Option<String>,
}

/// Probes fresh quota windows (one rail, or all rails when `rail_id` is
/// absent), persists each result as a quota observation, then returns the
/// refreshed telemetry. Without a wired prober this is a plain telemetry
/// read, so the endpoint never 404s for embedders that skip probes.
pub async fn refresh_telemetry(
    State(state): State<AppState>,
    body: Option<Json<RefreshTelemetryRequest>>,
) -> Result<Json<TelemetrySummary>, ApiError> {
    if let Some(prober) = state.quota_prober.as_ref() {
        let rail_id = body
            .as_ref()
            .and_then(|b| b.0.rail_id.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let results = match rail_id {
            Some(rail) => prober.refresh_rail(rail).await,
            None => prober.refresh_all().await,
        };
        for result in results {
            if let Err(err) = state
                .db
                .record_quota_observation(QuotaObservation {
                    bot_id: String::new(),
                    provider: result.rail_id.clone(),
                    source: "probe".to_string(),
                    window_label: result.window_label.clone(),
                    wallet_usd: result.wallet_usd,
                    remaining_percentage: result.remaining_pct,
                    used: result.used,
                    size: result.size,
                    reset_at: result.reset_at.clone(),
                    is_unlimited: result.unlimited,
                    raw_json: result.raw_json.clone(),
                    observed_at: String::new(),
                })
                .await
            {
                tracing::warn!(
                    rail = %result.rail_id,
                    window = %result.window_label,
                    error = %err,
                    "failed to record refreshed quota observation"
                );
            }
        }
    }
    get_telemetry(State(state)).await
}
