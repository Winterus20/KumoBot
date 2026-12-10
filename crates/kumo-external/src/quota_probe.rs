//! Out-of-turn subscription-quota probes for the external rails.
//!
//! Each probe is best-effort: any failure (missing key, HTTP error, malformed
//! payload, missing CLI) is logged and yields an empty result, never an error,
//! so a probe can never block or fail a turn. Parsers are pure functions over
//! decoded JSON so their wire-shape handling is unit-testable offline.

use std::process::Stdio;
use std::time::Duration;

use kumo_provider::{find_first_secret, resolve_cli_binary, shared_client, MODELS_TIMEOUT};
use kumo_security::Vault;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{debug, warn};

use crate::acp::build_os_command;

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

// TokenHarbor probe and parsers.

/// Parses the TokenHarbor free-tier payload into plan/free windows.
///
/// activated=false yields no windows. The plan window exists only when
/// on_plan is true; the free window exists unless models_enabled is
/// explicitly false. Both report used percentages, so remaining is derived
/// as 100 - used and no absolute counters are fabricated.
pub(crate) fn parse_tokenharbor_free_tier(body: &Value, raw_json: &str) -> Vec<QuotaProbeResult> {
    let body = unwrap_data(body);
    if body.get("activated").and_then(|v| v.as_bool()) == Some(false) {
        return Vec::new();
    }
    let reset_at = get_str(body, &["reset_at", "period_ends_at"]);
    let mut out = Vec::new();
    if body.get("on_plan").and_then(|v| v.as_bool()) == Some(true) {
        if let Some(used_pct) = get_f64(body, &["plan_used_pct"]) {
            out.push(probe_result(
                RAIL_TOKEN_HARBOR,
                "plan",
                Some(remaining_from_used_pct(used_pct)),
                reset_at.clone(),
                raw_json,
            ));
        }
    }
    if body.get("models_enabled").and_then(|v| v.as_bool()) != Some(false) {
        if let Some(used_pct) = get_f64(body, &["used_pct"]) {
            out.push(probe_result(
                RAIL_TOKEN_HARBOR,
                "free",
                Some(remaining_from_used_pct(used_pct)),
                reset_at,
                raw_json,
            ));
        }
    }
    out
}

/// Scans a TokenHarbor balance payload for the first numeric wallet candidate.
///
/// The balance endpoint is undocumented, so key names are tried in contract
/// order and string numbers are accepted; a payload without any numeric
/// candidate yields None and therefore no wallet window.
pub(crate) fn parse_tokenharbor_balance(body: &Value) -> Option<f64> {
    const CANDIDATES: &[&str] = &[
        "balance_usd",
        "wallet_balance_usd",
        "available_usd",
        "credits_usd",
        "balance",
    ];
    fn scan(obj: &Value) -> Option<f64> {
        CANDIDATES
            .iter()
            .find_map(|key| obj.get(*key).and_then(json_f64))
    }
    let body = unwrap_data(body);
    if let Some(value) = scan(body) {
        return Some(value);
    }
    if let Some(map) = body.as_object() {
        for nested in map.values() {
            if nested.is_object() {
                if let Some(value) = scan(nested) {
                    return Some(value);
                }
            }
        }
    }
    None
}

/// Probes TokenHarbor allowance windows and, best-effort, the wallet balance.
pub async fn probe_tokenharbor(vault: &Vault) -> Vec<QuotaProbeResult> {
    let Some(api_key) = vault_key(vault, &["tokenharbor_api_key", "tokenharbor"]) else {
        debug!("TokenHarbor quota probe skipped: no Vault API key");
        return Vec::new();
    };

    let mut out = Vec::new();
    match fetch_bearer_text(TOKENHARBOR_FREE_TIER_URL, &api_key).await {
        FetchOutcome::Text(text) => match serde_json::from_str::<Value>(&text) {
            Ok(body) => out.extend(parse_tokenharbor_free_tier(&body, &text)),
            Err(err) => warn!(error = %err, "TokenHarbor free-tier payload is not JSON"),
        },
        FetchOutcome::Status(status) => {
            warn!(status, "TokenHarbor free-tier probe failed");
        }
        FetchOutcome::Failed(err) => {
            warn!(error = %err, "TokenHarbor free-tier probe request failed");
        }
    }

    if let FetchOutcome::Text(text) = fetch_bearer_text(TOKENHARBOR_BALANCE_URL, &api_key).await {
        if let Ok(body) = serde_json::from_str::<Value>(&text) {
            if let Some(wallet_usd) = parse_tokenharbor_balance(&body) {
                out.push(QuotaProbeResult {
                    rail_id: RAIL_TOKEN_HARBOR.to_string(),
                    window_label: "wallet".to_string(),
                    remaining_pct: None,
                    used: None,
                    size: None,
                    reset_at: None,
                    unlimited: false,
                    wallet_usd: Some(wallet_usd),
                    raw_json: text,
                });
            }
        }
    }

    out
}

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

// Antigravity (agy CLI) probe and parser.

const AGY_GROUP_KEYS: &[&str] = &[
    "group",
    "modelGroup",
    "name",
    "model_group",
    "groupName",
    "group_name",
];
const AGY_REMAINING_PCT_KEYS: &[&str] = &[
    "remainingPercent",
    "remaining_pct",
    "remainingPercentRemaining",
    "remaining_percentage",
    "remainingPercentage",
];
const AGY_REMAINING_COUNT_KEYS: &[&str] = &["remainingCount", "count", "remaining_count"];
const AGY_RESET_KEYS: &[&str] = &[
    "resetsAt",
    "reset_at",
    "resetAtEpoch",
    "resetAt",
    "resets_at",
];
const AGY_WINDOW_KEYS: &[&str] = &[
    "window",
    "period",
    "limitType",
    "limit_type",
    "windowLabel",
    "window_label",
    "label",
];
const AGY_CONTAINER_KEYS: &[&str] = &[
    "usage", "groups", "limits", "models", "data", "items", "results", "quotas", "windows",
    "entries",
];

fn agy_window_kind(entry: &Value) -> Option<&'static str> {
    for key in AGY_WINDOW_KEYS {
        let Some(text) = entry.get(*key).and_then(|v| v.as_str()) else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        if lower.contains("5h")
            || lower.contains("5-hour")
            || lower.contains("5 hour")
            || lower.contains("five")
        {
            return Some("5h");
        }
        if lower.contains("week") {
            return Some("weekly");
        }
        if lower.contains("month") {
            return Some("monthly");
        }
    }
    None
}

fn agy_reset_at(entry: &Value) -> Option<String> {
    for key in AGY_RESET_KEYS {
        let Some(value) = entry.get(*key) else {
            continue;
        };
        if let Some(text) = value.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(text.to_string());
        }
        if let Some(epoch) = value.as_i64().or_else(|| value.as_f64().map(|f| f as i64)) {
            let secs = if epoch > 10_000_000_000 {
                epoch / 1_000
            } else {
                epoch
            };
            return Some(epoch_to_rfc3339(secs));
        }
    }
    None
}

fn parse_agy_entry(entry: &Value) -> Option<QuotaProbeResult> {
    if !entry.is_object() {
        return None;
    }
    let unlimited = [
        "isUnlimited",
        "is_unlimited",
        "unlimited",
        "isUnlimitedEntitlement",
    ]
    .iter()
    .any(|key| entry.get(*key).and_then(|v| v.as_bool()) == Some(true));
    let remaining_pct = get_f64(entry, AGY_REMAINING_PCT_KEYS).map(clamp_pct);
    let remaining_count = get_u64(entry, AGY_REMAINING_COUNT_KEYS);
    if remaining_pct.is_none() && remaining_count.is_none() && !unlimited {
        return None;
    }
    let group = get_str(entry, AGY_GROUP_KEYS);
    let kind = agy_window_kind(entry);
    let window_label = match (group.as_deref(), kind) {
        (Some(group), Some(kind)) => format!("{group} {kind}"),
        (Some(group), None) => format!("{group} quota"),
        (None, Some(kind)) => kind.to_string(),
        (None, None) => "quota".to_string(),
    };
    let mut result = probe_result(
        RAIL_ANTIGRAVITY,
        &window_label,
        remaining_pct,
        agy_reset_at(entry),
        "",
    );
    result.unlimited = unlimited;
    Some(result)
}

fn agy_entry_like(obj: &serde_json::Map<String, Value>) -> bool {
    AGY_REMAINING_PCT_KEYS
        .iter()
        .chain(AGY_REMAINING_COUNT_KEYS.iter())
        .chain(AGY_GROUP_KEYS.iter())
        .chain(AGY_WINDOW_KEYS.iter())
        .any(|key| obj.contains_key(*key))
}

fn collect_agy_entries(value: &Value, out: &mut Vec<Value>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_agy_entries(item, out);
            }
        }
        Value::Object(map) => {
            if agy_entry_like(map) {
                out.push(value.clone());
                return;
            }
            for key in AGY_CONTAINER_KEYS {
                let Some(container) = map.get(*key) else {
                    continue;
                };
                match container {
                    Value::Array(items) => {
                        for item in items {
                            collect_agy_entries(item, out);
                        }
                        return;
                    }
                    Value::Object(named) => {
                        for (name, item) in named {
                            if item.is_object() {
                                let mut entry = item.clone();
                                let has_group =
                                    AGY_GROUP_KEYS.iter().any(|k| entry.get(*k).is_some());
                                if !has_group {
                                    if let Some(obj) = entry.as_object_mut() {
                                        obj.insert(
                                            "group".to_string(),
                                            Value::String(name.clone()),
                                        );
                                    }
                                }
                                out.push(entry);
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
            out.push(value.clone());
        }
        _ => {}
    }
}

/// Parses agy usage --json output defensively.
///
/// The exact shape is not pinned down, so the whole output is first read
/// as a single JSON value (array or object, possibly a container object);
/// failing that, each line is parsed as NDJSON and unparseable lines are
/// skipped. The verbatim output is attached to the first result only.
pub(crate) fn parse_agy_usage_output(output: &str) -> Vec<QuotaProbeResult> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        collect_agy_entries(&value, &mut entries);
    } else {
        for line in trimmed.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(line) {
                Ok(value) => collect_agy_entries(&value, &mut entries),
                Err(_) => continue,
            }
        }
    }
    let mut out: Vec<QuotaProbeResult> = entries.iter().filter_map(parse_agy_entry).collect();
    if let Some(first) = out.first_mut() {
        first.raw_json = output.to_string();
    }
    out
}

/// Probes Antigravity quota by running agy usage with --json and a short timeout.
pub async fn probe_antigravity() -> Vec<QuotaProbeResult> {
    let Some(binary) = resolve_cli_binary("agy") else {
        debug!("Antigravity quota probe skipped: agy CLI not found on PATH");
        return Vec::new();
    };
    let args = vec!["usage".to_string(), "--json".to_string()];
    let mut cmd = build_os_command(&binary, &args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let output = match tokio::time::timeout(AGY_USAGE_TIMEOUT, cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => {
            debug!(error = %err, "Antigravity quota probe: agy usage failed to run");
            return Vec::new();
        }
        Err(_) => {
            debug!("Antigravity quota probe: agy usage timed out");
            return Vec::new();
        }
    };
    if !output.status.success() {
        debug!(status = %output.status, "Antigravity quota probe: agy usage not successful (signed in?)");
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_agy_usage_output(&stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tokenharbor_free_tier_parses_plan_and_free_windows() {
        let body = json!({
            "activated": true,
            "on_plan": true,
            "plan_used_pct": 25.0,
            "used_pct": 40.0,
            "models_enabled": true,
            "reset_at": "2026-12-16T00:00:00Z",
            "period_ends_at": "2026-12-20T00:00:00Z"
        });
        let raw = body.to_string();
        let out = parse_tokenharbor_free_tier(&body, &raw);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].rail_id, "token_harbor");
        assert_eq!(out[0].window_label, "plan");
        assert_eq!(out[0].remaining_pct, Some(75.0));
        assert_eq!(out[0].reset_at.as_deref(), Some("2026-12-16T00:00:00Z"));
        assert_eq!(out[0].used, None);
        assert_eq!(out[0].size, None);
        assert!(!out[0].unlimited);
        assert_eq!(out[0].raw_json, raw);
        assert_eq!(out[1].window_label, "free");
        assert_eq!(out[1].remaining_pct, Some(60.0));
    }

    #[test]
    fn tokenharbor_free_tier_inactive_and_disabled_models_yield_no_windows() {
        let inactive =
            json!({ "activated": false, "on_plan": true, "plan_used_pct": 1.0, "used_pct": 2.0 });
        assert!(parse_tokenharbor_free_tier(&inactive, "raw").is_empty());

        let free_only = json!({
            "activated": true,
            "on_plan": false,
            "period_ends_at": "2026-12-16T00:00:00Z",
            "used_pct": 90.0
        });
        let out = parse_tokenharbor_free_tier(&free_only, "raw");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].window_label, "free");
        assert_eq!(out[0].remaining_pct, Some(10.0));
        assert_eq!(out[0].reset_at.as_deref(), Some("2026-12-16T00:00:00Z"));

        let disabled = json!({ "activated": true, "used_pct": 5.0, "models_enabled": false });
        assert!(parse_tokenharbor_free_tier(&disabled, "raw").is_empty());
    }

    #[test]
    fn tokenharbor_balance_scans_candidates_in_order() {
        let body = json!({
            "balance_usd": "unavailable",
            "wallet_balance_usd": 12.5,
            "balance": 99.0
        });
        assert_eq!(parse_tokenharbor_balance(&body), Some(12.5));

        let priority = json!({ "balance": 3.0, "balance_usd": 5.0 });
        assert_eq!(parse_tokenharbor_balance(&priority), Some(5.0));

        let string_number = json!({ "available_usd": "7.25" });
        assert_eq!(parse_tokenharbor_balance(&string_number), Some(7.25));

        let nested = json!({ "wallet": { "balance_usd": 4.0 } });
        assert_eq!(parse_tokenharbor_balance(&nested), Some(4.0));

        assert_eq!(parse_tokenharbor_balance(&json!({ "other": 1.0 })), None);
        assert_eq!(parse_tokenharbor_balance(&json!({})), None);
    }

    #[test]
    fn opencode_go_usage_parses_windows_and_rate_limit_override() {
        let body = json!({
            "usage": {
                "rolling": { "status": "ok", "percent": 80.0, "resetsAt": "2026-12-09T15:00:00Z" },
                "weekly": { "status": "ok", "percent": 50, "resetsAt": "2026-12-15T00:00:00Z" },
                "monthly": { "status": "rate-limited", "percent": 10.0, "resetsAt": "2027-01-01T00:00:00Z" }
            }
        });
        let raw = body.to_string();
        let out = parse_opencode_go_usage(&body, &raw);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].rail_id, "acp_opencode");
        assert_eq!(out[0].window_label, "5h");
        assert_eq!(out[0].remaining_pct, Some(20.0));
        assert_eq!(out[0].reset_at.as_deref(), Some("2026-12-09T15:00:00Z"));
        assert_eq!(out[1].window_label, "weekly");
        assert_eq!(out[1].remaining_pct, Some(50.0));
        assert_eq!(out[2].window_label, "monthly");
        assert_eq!(out[2].remaining_pct, Some(0.0));
        assert!(out.iter().all(|r| r.raw_json == raw));
    }

    #[test]
    fn opencode_go_usage_skips_missing_and_unusable_meters() {
        assert!(parse_opencode_go_usage(&json!({}), "raw").is_empty());
        let no_percent = json!({ "usage": { "weekly": { "status": "ok" } } });
        assert!(parse_opencode_go_usage(&no_percent, "raw").is_empty());
    }

    #[test]
    fn agy_ndjson_parses_candidate_keys_and_skips_bad_lines() {
        let output = concat!(
            "agy preamble that is not json\n",
            "{\"group\":\"Gemini\",\"remainingPercent\":42.5,\"window\":\"5h\",\"resetsAt\":\"2026-12-09T18:00:00Z\"}\n",
            "{\"modelGroup\":\"Claude\",\"remaining_pct\":10,\"period\":\"weekly\",\"reset_at\":\"2026-12-15T00:00:00Z\"}\n",
            "not json at all\n",
            "{\"name\":\"GPT\",\"remainingCount\":7,\"limitType\":\"weekly\"}\n",
        );
        let out = parse_agy_usage_output(output);
        assert_eq!(out.len(), 3);

        assert_eq!(out[0].rail_id, "acp_antigravity");
        assert_eq!(out[0].window_label, "Gemini 5h");
        assert_eq!(out[0].remaining_pct, Some(42.5));
        assert_eq!(out[0].reset_at.as_deref(), Some("2026-12-09T18:00:00Z"));
        assert_eq!(out[0].raw_json, output);

        assert_eq!(out[1].window_label, "Claude weekly");
        assert_eq!(out[1].remaining_pct, Some(10.0));
        assert_eq!(out[1].raw_json, "");

        assert_eq!(out[2].window_label, "GPT weekly");
        assert_eq!(out[2].remaining_pct, None);
        assert_eq!(out[2].used, None);
        assert_eq!(out[2].size, None);
    }

    #[test]
    fn agy_single_value_array_and_epoch_reset_parse() {
        let output = "[{\"group\":\"Gemini\",\"remainingPercentRemaining\":55,\"resetsAt\":1735689600,\"limitType\":\"5h\"}]";
        let out = parse_agy_usage_output(output);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].window_label, "Gemini 5h");
        assert_eq!(out[0].remaining_pct, Some(55.0));
        assert_eq!(out[0].reset_at.as_deref(), Some("2025-01-01T00:00:00Z"));
        assert_eq!(out[0].raw_json, output);
    }

    #[test]
    fn agy_unusable_output_yields_no_windows() {
        assert!(parse_agy_usage_output("").is_empty());
        assert!(parse_agy_usage_output("plain text only").is_empty());
        assert!(parse_agy_usage_output("{\"group\":\"Gemini\"}").is_empty());
    }

    #[test]
    fn epoch_conversion_handles_known_timestamps() {
        assert_eq!(epoch_to_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(epoch_to_rfc3339(1_735_689_600), "2025-01-01T00:00:00Z");
    }
}
