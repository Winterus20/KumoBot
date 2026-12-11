use std::time::Duration;

use copilot_sdk::session::Session;
use serde_json::Value;
use tracing::debug;

use kumo_provider::{normalize_inclusive_both, NormalizedUsage};
use kumo_store::QuotaView;

/// Token and quota numbers parsed out of one Copilot `assistant.usage` event.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopilotUsageReport {
    /// `inputTokens` minus cache reads and writes: the uncached remainder.
    pub normalized: NormalizedUsage,
    pub used_context: Option<u64>,
    pub context_size: Option<u64>,
    pub remaining_pct: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub unlimited: Option<bool>,
}

/// Parses a Copilot `assistant.usage` payload.
///
/// `inputTokens` INCLUDES `cacheReadTokens` and `cacheWriteTokens`
/// (see `AssistantUsageData`), so both are subtracted before pricing. `quotaSnapshots`
/// is an undocumented-extra (`#[doc(hidden)]`) map keyed by quota type; the
/// `premium_interactions` entry is preferred, else the first entry is used so a renamed
/// key still surfaces something.
pub fn parse_copilot_assistant_usage(data: &Value) -> Option<CopilotUsageReport> {
    let read_u64 = |key: &str| data.get(key).and_then(|v| v.as_u64());
    let input = read_u64("inputTokens");
    let output = read_u64("outputTokens");
    let cache_read = read_u64("cacheReadTokens").unwrap_or(0);
    let cache_write = read_u64("cacheWriteTokens").unwrap_or(0);

    if input.is_none() && output.is_none() {
        return None;
    }

    let normalized = normalize_inclusive_both(
        input.unwrap_or(0),
        cache_read,
        cache_write,
        output.unwrap_or(0),
    );

    let mut report = CopilotUsageReport {
        normalized,
        // The prompt that was actually sent is the context in use, and the runtime
        // reports the effective prompt cap alongside it.
        used_context: input.filter(|v| *v > 0),
        context_size: read_u64("maxPromptTokens"),
        ..Default::default()
    };

    if let Some(snapshots) = data.get("quotaSnapshots").and_then(|v| v.as_object()) {
        let chosen = snapshots
            .get("premium_interactions")
            .or_else(|| snapshots.values().next());
        if let Some(snapshot) = chosen {
            report.remaining_pct = snapshot.get("remainingPercentage").and_then(|v| v.as_f64());
            report.used = snapshot.get("usedRequests").and_then(|v| v.as_u64());
            report.size = snapshot.get("entitlementRequests").and_then(|v| v.as_u64());
            report.reset_at = snapshot
                .get("resetDate")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            report.unlimited = snapshot
                .get("isUnlimitedEntitlement")
                .and_then(|v| v.as_bool());
        }
    }

    Some(report)
}

/// Maps an `account.getQuota` JSON payload onto the meter's quota axis.
///
/// Prefers the `premium_interactions` snapshot and falls back to the first one. A
/// negative/absent `entitlementRequests` means an unlimited entitlement, matching the
/// SDK docs. An error payload, an empty snapshot map, or a malformed body yields `None`
/// so the caller records no observation and the turn proceeds untouched.
pub fn parse_copilot_quota_snapshots(raw: &Value) -> Option<QuotaView> {
    let snapshots = raw.get("quotaSnapshots")?.as_object()?;
    let snapshot = snapshots
        .get("premium_interactions")
        .or_else(|| snapshots.values().next())?;

    let unlimited = snapshot
        .get("isUnlimitedEntitlement")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let size = snapshot
        .get("entitlementRequests")
        .and_then(|v| v.as_i64())
        .and_then(|v| u64::try_from(v).ok());
    let used = snapshot
        .get("usedRequests")
        .and_then(|v| v.as_i64())
        .and_then(|v| u64::try_from(v).ok());
    let remaining = snapshot
        .get("remainingPercentage")
        .and_then(|v| v.as_f64())
        .filter(|p| p.is_finite());

    Some(QuotaView {
        remaining_pct: if unlimited { None } else { remaining },
        used,
        size,
        reset_at: snapshot
            .get("resetDate")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        unlimited,
        ..Default::default()
    })
}

/// Parses a Copilot session.usage.getMetrics payload into whole AI credits.
///
/// totalNanoAiu is in nano-AI-units; one AI credit is 1e9 nano-AIU, and the
/// fractional remainder is truncated. An aiCreditsStatus of unavailable means
/// no amount was reported at all (zero is not a zero-cost claim), so the
/// payload yields None. Snake-case keys are accepted as a fallback.
pub fn parse_copilot_session_metrics(raw: &Value) -> Option<u64> {
    let status = raw
        .get("aiCreditsStatus")
        .or_else(|| raw.get("ai_credits_status"))
        .and_then(|v| v.as_str());
    if status.is_some_and(|s| s.eq_ignore_ascii_case("unavailable")) {
        return None;
    }
    let total_nano_aiu = raw
        .get("totalNanoAiu")
        .or_else(|| raw.get("total_nano_aiu"))
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0)?;
    Some((total_nano_aiu / 1_000_000_000.0) as u64)
}

/// Best-effort session credit tally via the experimental
/// session.rpc().usage().get_metrics() call.
///
/// Returns the whole AI credits plus the verbatim metrics JSON. Any failure
/// (experimental API unavailable, timeout, unparseable payload) is logged at
/// debug level and yields None - a quota probe must never fail a turn.
pub(crate) async fn session_usage_metrics(session: &Session) -> Option<(u64, String)> {
    let result =
        tokio::time::timeout(Duration::from_secs(5), session.rpc().usage().get_metrics()).await;
    match result {
        Ok(Ok(metrics)) => {
            let raw = serde_json::to_value(&metrics).ok()?;
            let credits = parse_copilot_session_metrics(&raw)?;
            Some((credits, raw.to_string()))
        }
        Ok(Err(err)) => {
            debug!(error = %err, "Copilot session usage metrics probe failed (experimental API)");
            None
        }
        Err(_) => {
            debug!("Copilot session usage metrics probe timed out (experimental API)");
            None
        }
    }
}
