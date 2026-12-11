use serde_json::Value;
use tracing::{debug, warn};

use kumo_security::Vault;

use super::{
    fetch_bearer_text, get_f64, get_str, json_f64, probe_result, remaining_from_used_pct,
    unwrap_data, vault_key, FetchOutcome, QuotaProbeResult, RAIL_TOKEN_HARBOR,
    TOKENHARBOR_BALANCE_URL, TOKENHARBOR_FREE_TIER_URL,
};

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
