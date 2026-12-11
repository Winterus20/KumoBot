use serde_json::Value;
use tracing::{debug, warn};

use kumo_security::Vault;

use super::{
    fetch_bearer_text, get_f64, get_str, probe_result, remaining_from_used_pct, vault_key,
    FetchOutcome, OPENCODE_GO_USAGE_URL, QuotaProbeResult, RAIL_OPENCODE,
};

// OpenCode Go probe and parser.

/// Parses the OpenCode Go usage payload into 5h/weekly/monthly windows.
///
/// The wire percent is the USED percentage, so remaining is 100 - percent.
/// A rate-limited status overrides the computed value with zero remaining.
pub(crate) fn parse_opencode_go_usage(body: &Value, raw_json: &str) -> Vec<QuotaProbeResult> {
    let usage = body.get("usage").unwrap_or(body);
    let mut out = Vec::new();
    for (key, label) in [
        ("rolling", "5h"),
        ("weekly", "weekly"),
        ("monthly", "monthly"),
    ] {
        let Some(meter) = usage.get(key).filter(|v| v.is_object()) else {
            continue;
        };
        let rate_limited = meter.get("status").and_then(|v| v.as_str()) == Some("rate-limited");
        let remaining_pct = if rate_limited {
            Some(0.0)
        } else {
            get_f64(meter, &["percent", "used_pct", "usedPercent"]).map(remaining_from_used_pct)
        };
        let Some(remaining_pct) = remaining_pct else {
            continue;
        };
        out.push(probe_result(
            RAIL_OPENCODE,
            label,
            Some(remaining_pct),
            get_str(meter, &["resetsAt", "resets_at", "resetAt", "reset_at"]),
            raw_json,
        ));
    }
    out
}

/// Probes the OpenCode Go subscription windows with the shared console key.
///
/// A 403 means the account has no Go subscription; that is logged at debug
/// level and yields no windows (the free tier fallback lives elsewhere).
pub async fn probe_opencode_go(vault: &Vault) -> Vec<QuotaProbeResult> {
    let Some(api_key) = vault_key(vault, &["opencode_api_key"]) else {
        debug!("OpenCode Go quota probe skipped: no Vault API key");
        return Vec::new();
    };
    match fetch_bearer_text(OPENCODE_GO_USAGE_URL, &api_key).await {
        FetchOutcome::Text(text) => match serde_json::from_str::<Value>(&text) {
            Ok(body) => parse_opencode_go_usage(&body, &text),
            Err(err) => {
                warn!(error = %err, "OpenCode Go usage payload is not JSON");
                Vec::new()
            }
        },
        FetchOutcome::Status(403) => {
            debug!("OpenCode Go quota probe: no Go subscription (403)");
            Vec::new()
        }
        FetchOutcome::Status(status) => {
            warn!(status, "OpenCode Go usage probe failed");
            Vec::new()
        }
        FetchOutcome::Failed(err) => {
            warn!(error = %err, "OpenCode Go usage probe request failed");
            Vec::new()
        }
    }
}
