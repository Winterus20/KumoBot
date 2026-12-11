//! Token-usage telemetry and subscription-quota observations.

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Db, StoreError, StoreResult};

/// Persisted token/cost usage record for telemetry aggregation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageRecord {
    pub bot_id: Option<String>,
    pub provider: String,
    pub model: String,
    /// Uncached input tokens (prompt cache reads and writes excluded).
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// Prompt-cache read tokens, billed at the cache-read rate.
    pub cached_tokens: u64,
    /// Prompt-cache write tokens, billed above the base input rate (1.25x for the 5m TTL).
    ///
    /// Recorded separately because a cache write is usually more expensive than the
    /// uncached input it replaces: dropping the column silently undercounts every
    /// Anthropic turn that warms a cache.
    #[serde(default)]
    pub cache_creation_tokens: u64,
    pub estimated_cost_usd: f64,
    /// `false` when no verified price existed, so `estimated_cost_usd` carries no meaning.
    pub cost_known: bool,
    /// `true` when the token counts were derived locally because the provider reported none.
    pub usage_estimated: bool,
    /// Where the numbers came from: `api_priced`, `agent_reported` or `unpriced`.
    pub meter_source: String,
}

/// Aggregated token/cost totals returned from `usage_records`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageTotals {
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_cached_tokens: u64,
    /// Sum of recorded cache-write tokens. Pre-v3 rows contribute 0 because the value was
    /// never stored, so this total is a lower bound across a migrated database.
    pub total_cache_creation_tokens: u64,
    pub estimated_cost_usd: f64,
    /// Number of usage rows aggregated (one per model call), surfaced as `calls=N`.
    pub records: u64,
    /// Rows whose price was unknown (including locally estimated rows). Their
    /// contribution to `estimated_cost_usd` is zero, so that total is a lower bound
    /// whenever this is non-zero.
    pub cost_unknown_records: u64,
    /// Rows whose token counts were locally estimated rather than provider-reported.
    pub estimated_records: u64,
}

/// Default window label for observations recorded before per-window quotas existed.
fn default_quota_window_label() -> String {
    "quota".to_string()
}

/// One observed subscription-quota snapshot (never a charge, never converted to USD).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct QuotaObservation {
    pub bot_id: String,
    pub provider: String,
    /// Who reported it: `copilot` or `acp`.
    pub source: String,
    /// Which quota window this describes: `plan`, `free`, `wallet`, `5h`,
    /// `weekly`, `monthly`, `credits`, `session_credits`, `requests`, the legacy
    /// `quota`, or a model-group label such as `<group> 5h`.
    #[serde(default = "default_quota_window_label")]
    pub window_label: String,
    pub remaining_percentage: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub is_unlimited: bool,
    /// Wallet balance in USD when the provider reported one. A balance, not a
    /// charge: never folded into token spend totals.
    #[serde(default)]
    pub wallet_usd: Option<f64>,
    pub raw_json: String,
    pub observed_at: String,
}

/// Subscription quota as a separate axis from token spend.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuotaView {
    pub remaining_pct: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub unlimited: bool,
    /// Provider the observation was recorded for, as stored (for example
    /// `CopilotSdk` or a rail id such as `copilot_sdk`).
    pub provider: String,
    /// Window the observation describes; `quota` for pre-v8 rows.
    pub window_label: String,
    /// Wallet balance in USD when the provider reported one.
    pub wallet_usd: Option<f64>,
}

impl From<&QuotaObservation> for QuotaView {
    fn from(obs: &QuotaObservation) -> Self {
        Self {
            remaining_pct: obs.remaining_percentage,
            used: obs.used,
            size: obs.size,
            reset_at: obs.reset_at.clone(),
            unlimited: obs.is_unlimited,
            provider: obs.provider.clone(),
            window_label: if obs.window_label.trim().is_empty() {
                default_quota_window_label()
            } else {
                obs.window_label.clone()
            },
            wallet_usd: obs.wallet_usd,
        }
    }
}

/// Maps a stored provider value to its wire rail id.
///
/// Usage and quota rows store the provider kind's Debug name (for example
/// `CopilotSdk`), while the telemetry DTO and the UI speak in rail ids, so the
/// breakdown layer translates through this helper. A value that already is a rail
/// id maps to itself; anything unknown stays unmapped rather than guessed.
pub fn rail_id_for_provider(provider: &str) -> Option<&'static str> {
    match provider {
        "CopilotSdk" | "copilot_sdk" => Some("copilot_sdk"),
        "AcpExternal" | "acp_opencode" => Some("acp_opencode"),
        "TokenHarbor" | "token_harbor" => Some("token_harbor"),
        "acp_antigravity" => Some("acp_antigravity"),
        _ => None,
    }
}

impl Db {
    // -------------------------------------------------------------------------
    // Telemetry Usage Records
    // -------------------------------------------------------------------------

    pub async fn record_usage(&self, usage: UsageRecord) -> StoreResult<()> {
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                r#"
                INSERT INTO usage_records (
                    bot_id, provider, model,
                    prompt_tokens, completion_tokens, cached_tokens, cache_creation_tokens,
                    estimated_cost_usd, cost_known, usage_estimated, meter_source, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                "#,
                params![
                    usage.bot_id,
                    usage.provider,
                    usage.model,
                    usage.prompt_tokens as i64,
                    usage.completion_tokens as i64,
                    usage.cached_tokens as i64,
                    usage.cache_creation_tokens as i64,
                    usage.estimated_cost_usd,
                    if usage.cost_known { 1 } else { 0 },
                    if usage.usage_estimated { 1 } else { 0 },
                    usage.meter_source,
                    now
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn get_usage_totals(&self) -> StoreResult<UsageTotals> {
        self.call(|conn| usage_totals_for(conn, None)).await
    }

    /// Totals for one bot (served by `idx_usage_records_bot_id`), used by the
    /// per-turn usage meter so the model sees only its own conversation's spend.
    pub async fn get_usage_totals_for_bot(&self, bot_id: &str) -> StoreResult<UsageTotals> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| usage_totals_for(conn, Some(&bot_id)))
            .await
    }

    /// Per-provider token/cost totals (one entry per stored provider value).
    ///
    /// Same aggregation as get_usage_totals, grouped by provider, so the
    /// telemetry breakdown can attribute spend to a rail without re-deriving the
    /// cost rules. Providers the caller cannot map to a rail are still returned;
    /// mapping stays the caller's job via rail_id_for_provider.
    pub async fn get_usage_totals_by_provider(&self) -> StoreResult<Vec<(String, UsageTotals)>> {
        self.call(|conn| usage_totals_by_provider(conn)).await
    }

    /// Number of usage rows recorded today (UTC) per provider.
    ///
    /// One row is one model call, so this is the per-provider request count for
    /// the current UTC day - the counter the OpenCode free-tier fallback limits on.
    pub async fn get_today_request_counts(&self) -> StoreResult<Vec<(String, u64)>> {
        self.call(|conn| today_request_counts(conn)).await
    }

    /// Appends a subscription-quota observation. Observations are append-only history:
    /// they are never summed with token charges and never converted into dollars.
    pub async fn record_quota_observation(&self, obs: QuotaObservation) -> StoreResult<()> {
        self.call(move |conn| {
            let observed_at = if obs.observed_at.trim().is_empty() {
                Utc::now().to_rfc3339()
            } else {
                obs.observed_at
            };
            // An empty label means the caller predates per-window quotas; store the
            // legacy label rather than an empty window that would never group.
            let window_label = if obs.window_label.trim().is_empty() {
                default_quota_window_label()
            } else {
                obs.window_label
            };
            conn.execute(
                r#"
                INSERT INTO usage_quota_observations (
                    bot_id, provider, source, remaining_percentage, used, size,
                    reset_at, is_unlimited, raw_json, observed_at,
                    window_label, wallet_usd
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                "#,
                params![
                    obs.bot_id,
                    obs.provider,
                    obs.source,
                    obs.remaining_percentage,
                    obs.used.map(|v| v as i64),
                    obs.size.map(|v| v as i64),
                    obs.reset_at,
                    if obs.is_unlimited { 1 } else { 0 },
                    obs.raw_json,
                    observed_at,
                    window_label,
                    obs.wallet_usd
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn latest_quota_observation(
        &self,
        bot_id: &str,
    ) -> StoreResult<Option<QuotaObservation>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| latest_quota_observation_sync(conn, &bot_id))
            .await
    }

    /// Most recent quota observation across every bot for `provider`, so telemetry
    /// can show the quota axis even when no bot is actively streaming.
    pub async fn latest_quota_observation_for_provider(
        &self,
        provider: &str,
    ) -> StoreResult<Option<QuotaObservation>> {
        let provider = provider.to_string();
        self.call(move |conn| {
            conn.query_row(
                r#"
                SELECT bot_id, provider, source, remaining_percentage, used, size,
                       reset_at, is_unlimited, raw_json, observed_at,
                       COALESCE(window_label, 'quota'), wallet_usd
                FROM usage_quota_observations
                WHERE provider = ?1
                ORDER BY observed_at DESC, id DESC
                LIMIT 1
                "#,
                params![provider],
                row_to_quota_observation,
            )
            .optional()
            .map_err(StoreError::from)
        })
        .await
    }

    /// Newest quota observation per window label for the provider.
    ///
    /// A provider can report several windows at once (5h, weekly, wallet), so this
    /// returns the latest row of each window instead of only the single newest row
    /// latest_quota_observation_for_provider returns. Rows written before
    /// migration v8 group under the legacy quota label.
    pub async fn latest_quota_observations_for_provider(
        &self,
        provider: &str,
    ) -> StoreResult<Vec<QuotaObservation>> {
        let provider = provider.to_string();
        self.call(move |conn| {
            let mut stmt = conn.prepare(
                r#"
                SELECT bot_id, provider, source, remaining_percentage, used, size,
                       reset_at, is_unlimited, raw_json, observed_at,
                       COALESCE(window_label, 'quota'), wallet_usd
                FROM (
                    SELECT *,
                           ROW_NUMBER() OVER (
                               PARTITION BY COALESCE(window_label, 'quota')
                               ORDER BY observed_at DESC, id DESC
                           ) AS rn
                    FROM usage_quota_observations
                    WHERE provider = ?1
                )
                WHERE rn = 1
                ORDER BY observed_at DESC, id DESC
                "#,
            )?;
            let rows = stmt.query_map(params![provider], row_to_quota_observation)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(StoreError::from)
        })
        .await
    }

    /// Most recent quota observation in the whole database (any bot, any provider).
    ///
    /// Telemetry is a global dashboard rather than a bot view, so it shows the newest
    /// snapshot there is; the per-bot meter uses [`Self::latest_quota_observation`].
    pub async fn latest_quota_observation_any(&self) -> StoreResult<Option<QuotaObservation>> {
        self.call(|conn| {
            conn.query_row(
                r#"
                SELECT bot_id, provider, source, remaining_percentage, used, size,
                       reset_at, is_unlimited, raw_json, observed_at,
                       COALESCE(window_label, 'quota'), wallet_usd
                FROM usage_quota_observations
                ORDER BY observed_at DESC, id DESC
                LIMIT 1
                "#,
                [],
                row_to_quota_observation,
            )
            .optional()
            .map_err(StoreError::from)
        })
        .await
    }
}

/// Aggregates `usage_records`, optionally restricted to one bot.
///
/// `estimated_cost_usd` sums only rows whose price was verified (`cost_known = 1`), so
/// it is never inflated by guessed token counts. Unknown-price and estimated rows are
/// counted separately instead: their cost is absent from the sum, which makes the total
/// a documented lower bound whenever either counter is non-zero.
///
/// `cache_creation_tokens` is summed straight from the v3 column. Rows written before v3
/// carry the column's `DEFAULT 0` because the value was never recorded, so this sum is
/// also a lower bound on a migrated database.
fn usage_totals_for(conn: &Connection, bot_id: Option<&str>) -> StoreResult<UsageTotals> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            COALESCE(SUM(prompt_tokens), 0),
            COALESCE(SUM(completion_tokens), 0),
            COALESCE(SUM(cached_tokens), 0),
            COALESCE(SUM(cache_creation_tokens), 0),
            COALESCE(SUM(CASE WHEN cost_known = 1 THEN estimated_cost_usd ELSE 0.0 END), 0.0),
            COUNT(*),
            COALESCE(SUM(CASE WHEN cost_known = 0 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN usage_estimated = 1 THEN 1 ELSE 0 END), 0)
        FROM usage_records
        WHERE (?1 IS NULL OR bot_id = ?1)
        "#,
    )?;
    let totals = stmt.query_row(params![bot_id], |row| {
        let p: i64 = row.get(0)?;
        let c: i64 = row.get(1)?;
        let cached: i64 = row.get(2)?;
        let created: i64 = row.get(3)?;
        let cost: f64 = row.get(4)?;
        let records: i64 = row.get(5)?;
        let unknown: i64 = row.get(6)?;
        let estimated: i64 = row.get(7)?;
        Ok(UsageTotals {
            total_prompt_tokens: p.max(0) as u64,
            total_completion_tokens: c.max(0) as u64,
            total_cached_tokens: cached.max(0) as u64,
            total_cache_creation_tokens: created.max(0) as u64,
            estimated_cost_usd: cost,
            records: records.max(0) as u64,
            cost_unknown_records: unknown.max(0) as u64,
            estimated_records: estimated.max(0) as u64,
        })
    })?;
    Ok(totals)
}

/// Aggregates usage_records grouped by provider.
///
/// Mirrors usage_totals_for exactly - including the cost_known CASE that keeps
/// guessed prices out of the dollar sum - so the per-provider breakdown and the
/// global total are two views of the same numbers, never two different formulas.
fn usage_totals_by_provider(conn: &Connection) -> StoreResult<Vec<(String, UsageTotals)>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT
            provider,
            COALESCE(SUM(prompt_tokens), 0),
            COALESCE(SUM(completion_tokens), 0),
            COALESCE(SUM(cached_tokens), 0),
            COALESCE(SUM(cache_creation_tokens), 0),
            COALESCE(SUM(CASE WHEN cost_known = 1 THEN estimated_cost_usd ELSE 0.0 END), 0.0),
            COUNT(*),
            COALESCE(SUM(CASE WHEN cost_known = 0 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN usage_estimated = 1 THEN 1 ELSE 0 END), 0)
        FROM usage_records
        GROUP BY provider
        ORDER BY provider
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        let provider: String = row.get(0)?;
        let p: i64 = row.get(1)?;
        let c: i64 = row.get(2)?;
        let cached: i64 = row.get(3)?;
        let created: i64 = row.get(4)?;
        let cost: f64 = row.get(5)?;
        let records: i64 = row.get(6)?;
        let unknown: i64 = row.get(7)?;
        let estimated: i64 = row.get(8)?;
        Ok((
            provider,
            UsageTotals {
                total_prompt_tokens: p.max(0) as u64,
                total_completion_tokens: c.max(0) as u64,
                total_cached_tokens: cached.max(0) as u64,
                total_cache_creation_tokens: created.max(0) as u64,
                estimated_cost_usd: cost,
                records: records.max(0) as u64,
                cost_unknown_records: unknown.max(0) as u64,
                estimated_records: estimated.max(0) as u64,
            },
        ))
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(StoreError::from)
}

/// Counts usage rows recorded today (UTC) per provider.
///
/// created_at is stored as an RFC3339 UTC timestamp, and date('now') is UTC in
/// SQLite, so the plain date comparison is the UTC-day boundary with no
/// application-side timezone conversion to drift.
fn today_request_counts(conn: &Connection) -> StoreResult<Vec<(String, u64)>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT provider, COUNT(*)
        FROM usage_records
        WHERE date(created_at) = date('now')
        GROUP BY provider
        ORDER BY provider
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        let provider: String = row.get(0)?;
        let count: i64 = row.get(1)?;
        Ok((provider, count.max(0) as u64))
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(StoreError::from)
}

fn row_to_quota_observation(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuotaObservation> {
    let used: Option<i64> = row.get(4)?;
    let size: Option<i64> = row.get(5)?;
    let is_unlimited: i64 = row.get(7)?;
    // The SELECTs COALESCE the label, but stay defensive: a NULL or empty value
    // (a hand-written row, an older backup) reads as the legacy quota window.
    let window_label: Option<String> = row.get(10)?;
    Ok(QuotaObservation {
        bot_id: row.get(0)?,
        provider: row.get(1)?,
        source: row.get(2)?,
        window_label: match window_label {
            Some(label) if !label.trim().is_empty() => label,
            _ => default_quota_window_label(),
        },
        remaining_percentage: row.get(3)?,
        used: used.map(|v| v.max(0) as u64),
        size: size.map(|v| v.max(0) as u64),
        reset_at: row.get(6)?,
        is_unlimited: is_unlimited != 0,
        wallet_usd: row.get(11)?,
        raw_json: row.get(8)?,
        observed_at: row.get(9)?,
    })
}

fn latest_quota_observation_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Option<QuotaObservation>> {
    conn.query_row(
        r#"
        SELECT bot_id, provider, source, remaining_percentage, used, size,
               reset_at, is_unlimited, raw_json, observed_at,
               COALESCE(window_label, 'quota'), wallet_usd
        FROM usage_quota_observations
        WHERE bot_id = ?1
        ORDER BY observed_at DESC, id DESC
        LIMIT 1
        "#,
        params![bot_id],
        row_to_quota_observation,
    )
    .optional()
    .map_err(StoreError::from)
}
