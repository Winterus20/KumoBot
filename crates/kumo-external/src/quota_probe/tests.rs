use super::antigravity::parse_agy_usage_output;
use super::opencode_go::parse_opencode_go_usage;
use super::tokenharbor::{parse_tokenharbor_balance, parse_tokenharbor_free_tier};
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
