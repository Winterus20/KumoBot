//! Out-of-turn subscription-quota probes for the external rails.
//!
//! Each probe is best-effort: any failure (missing key, HTTP error, malformed
//! payload, missing CLI) is logged and yields an empty result, never an error,
//! so a probe can never block or fail a turn. Parsers are pure functions over
//! decoded JSON so their wire-shape handling is unit-testable offline.

mod antigravity;
mod opencode_go;
mod tokenharbor;

#[cfg(test)]
mod tests;

pub use antigravity::probe_antigravity;
pub use opencode_go::probe_opencode_go;
pub use tokenharbor::probe_tokenharbor;

use std::time::Duration;

use kumo_provider::{find_first_secret, shared_client, MODELS_TIMEOUT};
use kumo_security::Vault;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::debug;

/// External rails whose quota this module can probe.
pub const RAIL_TOKEN_HARBOR: &str = "token_harbor";
pub const RAIL_OPENCODE: &str = "acp_opencode";
pub const RAIL_ANTIGRAVITY: &str = "acp_antigravity";
pub const RAIL_COPILOT: &str = "copilot_sdk";

const TOKENHARBOR_FREE_TIER_URL: &str = "https://tokenharbor.ai/api/cli/free-tier";
const TOKENHARBOR_BALANCE_URL: &str = "https://tokenharbor.ai/api/cli/balance";
const OPENCODE_GO_USAGE_URL: &str = "https://opencode.ai/inference/go/v1/usage";
const AGY_USAGE_TIMEOUT: Duration = Duration::from_secs(12);

/// One observed quota window for one rail.
///
/// remaining_pct is a percentage (0-100) when the provider reports one;
/// used/size carry absolute counters when the provider reports those
/// instead. Fields the provider does not report stay None rather than being
/// fabricated. raw_json keeps the verbatim response for debugging.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QuotaProbeResult {
    pub rail_id: String,
    pub window_label: String,
    pub remaining_pct: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub unlimited: bool,
    pub wallet_usd: Option<f64>,
    pub raw_json: String,
}

fn probe_result(
    rail_id: &str,
    window_label: &str,
    remaining_pct: Option<f64>,
    reset_at: Option<String>,
    raw_json: &str,
) -> QuotaProbeResult {
    QuotaProbeResult {
        rail_id: rail_id.to_string(),
        window_label: window_label.to_string(),
        remaining_pct,
        used: None,
        size: None,
        reset_at,
        unlimited: false,
        wallet_usd: None,
        raw_json: raw_json.to_string(),
    }
}

/// Reads a finite f64 from a JSON number or a numeric string.
fn json_f64(value: &Value) -> Option<f64> {
    value.as_f64().filter(|f| f.is_finite()).or_else(|| {
        value
            .as_str()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|f| f.is_finite())
    })
}

fn get_f64(obj: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| obj.get(*key).and_then(json_f64))
}

fn get_u64(obj: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|key| {
        let value = obj.get(*key)?;
        value
            .as_u64()
            .or_else(|| json_f64(value).filter(|f| *f >= 0.0).map(|f| f as u64))
    })
}

fn get_str(obj: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        obj.get(*key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

fn clamp_pct(value: f64) -> f64 {
    value.clamp(0.0, 100.0)
}

fn remaining_from_used_pct(used_pct: f64) -> f64 {
    clamp_pct(100.0 - used_pct)
}

/// Unwraps a top-level data envelope when present, otherwise returns the body.
fn unwrap_data(body: &Value) -> &Value {
    body.get("data").filter(|v| v.is_object()).unwrap_or(body)
}

/// Converts epoch seconds to an RFC 3339 UTC timestamp (no chrono dependency).
fn epoch_to_rfc3339(epoch_secs: i64) -> String {
    let days = epoch_secs.div_euclid(86_400);
    let secs_of_day = epoch_secs.rem_euclid(86_400);
    let (hour, minute, second) = (
        secs_of_day / 3_600,
        (secs_of_day % 3_600) / 60,
        secs_of_day % 60,
    );
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Outcome of one bearer-authenticated GET, kept distinct so callers can log
/// HTTP failures at the level their probe contract requires.
enum FetchOutcome {
    Text(String),
    Status(u16),
    Failed(String),
}

/// GETs url with the shared pooled client, following the provider
/// fetch pattern (per-request timeout, bearer only when a key is present).
async fn fetch_bearer_text(url: &str, api_key: &str) -> FetchOutcome {
    let mut builder = shared_client().get(url).timeout(MODELS_TIMEOUT);
    let key = api_key.trim();
    if !key.is_empty() {
        builder = builder.bearer_auth(key);
    }
    match builder.send().await {
        Ok(resp) => {
            let status = resp.status();
            if status.is_success() {
                match resp.text().await {
                    Ok(text) => FetchOutcome::Text(text),
                    Err(err) => FetchOutcome::Failed(err.to_string()),
                }
            } else {
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if !retry_after.is_empty() {
                    debug!(url, retry_after, "quota probe rate limited by provider");
                }
                FetchOutcome::Status(status.as_u16())
            }
        }
        Err(err) => FetchOutcome::Failed(err.to_string()),
    }
}

fn vault_key(vault: &Vault, candidates: &[&str]) -> Option<String> {
    find_first_secret(vault, candidates)
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
