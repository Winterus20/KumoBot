use super::manager::{is_model_unavailable, requested_model, ModelListCache};
use super::models::{is_ghs_installation_token, parse_copilot_capi_models, with_auto_model};
use super::permission::{
    map_copilot_permission_kind, summarize_copilot_permission, KumoCopilotPermissionHandler,
};
use super::turn::{
    completion_error, is_policy_blocked_warning, parse_session_warning, scoped_copilot_mcp_servers,
    session_warning_text, unsent_final_suffix,
};
use super::usage::{
    parse_copilot_assistant_usage, parse_copilot_quota_snapshots, parse_copilot_session_metrics,
};
use crate::ExternalError;
use copilot_sdk::handler::{PermissionHandler, PermissionResult};
use copilot_sdk::types::{
    McpServerConfig as CopilotMcpServerConfig, PermissionRequestData, PermissionRequestKind,
    RequestId,
};
use copilot_sdk::PermissionDecision;
use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
use kumo_proto::{
    ApprovalKind, BotProfile, ComputerConfig, ComputerMode, ComputerPermissionLevel,
    McpServerConfig, McpServerStatus, McpServerSummary, McpToolInfo, ProviderModelInfo,
};
use kumo_security::ApprovalGate;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tokio::sync::Notify;

use kumo_store::Db;

#[test]
fn model_list_cache_serves_fresh_entries_and_expires_at_its_ttl() {
    let mut cache = ModelListCache::new(Duration::from_secs(300));
    let t0 = Instant::now();
    assert!(cache.get(t0).is_none(), "empty cache asks the network");
    let gen = cache.generation();
    assert!(cache.put(
        gen,
        t0,
        vec![ProviderModelInfo {
            id: "gpt-x".to_string(),
            ..Default::default()
        }],
    ));
    assert_eq!(
        cache
            .get(t0 + Duration::from_secs(299))
            .expect("fresh entry")[0]
            .id,
        "gpt-x"
    );
    assert!(
        cache.get(t0 + Duration::from_secs(300)).is_none(),
        "the entry expires at its ttl"
    );
    cache.clear();
    assert!(cache.get(t0).is_none(), "sign-out drops the cached list");
    // A fetch that started before the clear must not write its list back.
    assert!(
        !cache.put(
            gen,
            t0,
            vec![ProviderModelInfo {
                id: "stale".to_string(),
                ..Default::default()
            }],
        ),
        "stale generation rejected"
    );
    assert!(cache.get(t0).is_none());
}

#[test]
fn maps_copilot_permission_kinds_and_summarizes() {
    assert_eq!(
        map_copilot_permission_kind(Some(&PermissionRequestKind::Shell)),
        ApprovalKind::ShellExec
    );
    assert_eq!(
        map_copilot_permission_kind(Some(&PermissionRequestKind::Write)),
        ApprovalKind::FsWrite
    );
    assert_eq!(
        map_copilot_permission_kind(Some(&PermissionRequestKind::Read)),
        ApprovalKind::Custom
    );

    let req = PermissionRequestData {
        kind: Some(PermissionRequestKind::Shell),
        tool_call_id: Some("tc_1".into()),
        managed_approval_required: None,
        managed_settings_enabled: false,
        extra: json!({ "fullCommandText": "cargo test --workspace" }),
    };
    let summary = summarize_copilot_permission(&req);
    assert!(summary.contains("shell"));
    assert!(summary.contains("cargo test --workspace"));
}

#[tokio::test]
async fn copilot_permission_handler_bridges_approve_and_deny_via_approval_gate() {
    let db = Db::open_in_memory().unwrap();
    let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(32);
    let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);

    let gate_for_decider = gate.clone();
    let decider = tokio::spawn(async move {
        let mut count = 0;
        while let Ok(env) = event_rx.recv().await {
            if let EventKind::ApprovalRequested { approval } = env.kind {
                count += 1;
                let decision = if count == 1 {
                    ApprovalDecision::Approve
                } else {
                    ApprovalDecision::Deny
                };
                gate_for_decider
                    .decide(
                        &approval.id,
                        DecideApprovalRequest {
                            decision,
                            decided_by: "reviewer".into(),
                            reason: None,
                            always: false,
                        },
                    )
                    .await
                    .unwrap();
                if count == 2 {
                    break;
                }
            }
        }
    });

    let handler = KumoCopilotPermissionHandler {
        approval_gate: gate,
        bot_id: "bot_cp".into(),
        permission_level: ComputerPermissionLevel::AskAll,
        db: db.clone(),
        timeout: Duration::from_secs(10),
        event_tx: None,
        cancel_notify: Arc::new(Notify::new()),
    };

    let req = PermissionRequestData {
        kind: Some(PermissionRequestKind::Shell),
        tool_call_id: None,
        managed_approval_required: None,
        managed_settings_enabled: false,
        extra: json!({ "command": "ls" }),
    };

    let res1 = handler
        .handle("cp_sess".into(), RequestId::from("req_1"), req.clone())
        .await;
    assert!(matches!(
        res1,
        PermissionResult::Decision {
            decision: PermissionDecision::ApproveOnce(_),
            ..
        }
    ));

    let res2 = handler
        .handle("cp_sess".into(), RequestId::from("req_2"), req)
        .await;
    assert!(matches!(
        res2,
        PermissionResult::Decision {
            decision: PermissionDecision::Reject(_),
            ..
        }
    ));

    let _ = decider.await;
}

#[test]
fn parse_copilot_capi_models_filters_chat_enabled_and_extracts_efforts() {
    let payload = json!({
        "data": [
            {
                "id": "claude-opus-5.5",
                "name": "Claude Opus 5.5",
                "policy": { "state": "disabled" },
                "capabilities": {
                    "type": "chat",
                    "limits": { "max_context_window_tokens": 200000 },
                    "supports": { "reasoning_effort": ["low", "medium", "high", "xhigh", "max"] }
                }
            },
            {
                "id": "gpt-5.6-luna",
                "name": "GPT-5.6 Luna",
                "policy": { "state": "enabled" },
                "billing": { "multiplier": 0.0 },
                "capabilities": {
                    "type": "chat",
                    "limits": { "max_context_window_tokens": 328000 },
                    "supports": {
                        "reasoning_effort": ["none", "low", "medium", "high", "xhigh", "max"],
                        "default_reasoning_effort": "medium"
                    }
                }
            },
            {
                "id": "gpt-5.6-luna-utility",
                "name": "Utility",
                "capabilities": { "type": "chat" }
            },
            {
                "id": "copilot-search-a",
                "name": "Search A",
                "capabilities": { "type": "chat" }
            },
            {
                "id": "text-embedding-3-small",
                "name": "Embedding",
                "capabilities": { "type": "embeddings" }
            },
            {
                "id": "gpt-6-luna-decisions",
                "name": "Decisions",
                "capabilities": { "type": "decisions" }
            },
            {
                "id": "gpt-4.1",
                "name": "GPT-4.1",
                "policy": { "state": "enabled" },
                "capabilities": {
                    "type": "chat",
                    "limits": { "max_context_window_tokens": 128000 },
                    "supports": {}
                }
            }
        ]
    });

    let parsed = parse_copilot_capi_models(&payload);
    assert_eq!(parsed.len(), 2);

    assert_eq!(parsed[0].id, "gpt-5.6-luna");
    assert_eq!(parsed[0].display_name.as_deref(), Some("GPT-5.6 Luna"));
    assert!(parsed[0].is_free);
    assert_eq!(parsed[0].context_window, Some(328_000));
    assert_eq!(
        parsed[0].supported_efforts,
        vec!["none", "low", "medium", "high", "xhigh", "max"]
    );
    assert_eq!(parsed[0].default_effort.as_deref(), Some("medium"));

    assert_eq!(parsed[1].id, "gpt-4.1");
    assert!(!parsed[1].is_free);
    assert_eq!(parsed[1].context_window, Some(128_000));
    assert!(parsed[1].supported_efforts.is_empty());
    assert_eq!(parsed[1].default_effort, None);
}

#[test]
fn parse_copilot_capi_models_accepts_effort_forms_and_thinking_flag() {
    let payload = json!({
        "data": [
            {
                "id": "bool-model",
                "capabilities": {
                    "type": "chat",
                    "supports": { "reasoning_effort": true }
                }
            },
            {
                "id": "scalar-model",
                "capabilities": {
                    "type": "chat",
                    "supports": { "reasoning_effort": "High" }
                }
            },
            {
                "id": "thinking-model",
                "capabilities": {
                    "type": "chat",
                    "supports": { "thinking": true }
                }
            },
            {
                "id": "plain-model",
                "capabilities": {
                    "type": "chat",
                    "supports": { "vision": true, "tool_calls": true }
                }
            }
        ]
    });

    let parsed = parse_copilot_capi_models(&payload);
    assert_eq!(parsed.len(), 4);
    let by_id = |id: &str| parsed.iter().find(|m| m.id == id).expect("model");
    assert!(by_id("bool-model").supports_reasoning);
    assert!(by_id("bool-model").supported_efforts.is_empty());
    assert_eq!(
        by_id("scalar-model").supported_efforts,
        vec!["high".to_string()]
    );
    assert!(by_id("scalar-model").supports_reasoning);
    assert!(by_id("thinking-model").supports_reasoning);
    let plain = by_id("plain-model");
    assert_eq!(plain.supports_vision, Some(true));
    assert_eq!(plain.supports_tools, Some(true));
    assert!(!plain.supports_reasoning);
}

#[test]
fn parse_copilot_capi_models_filters_model_picker_disabled_when_present() {
    let payload = json!({
        "data": [
            {
                "id": "picker-on",
                "model_picker_enabled": true,
                "capabilities": { "type": "chat" }
            },
            {
                "id": "picker-off",
                "model_picker_enabled": false,
                "capabilities": { "type": "chat" }
            },
            {
                "id": "picker-absent",
                "capabilities": { "type": "chat" }
            }
        ]
    });

    let parsed = parse_copilot_capi_models(&payload);
    let ids: Vec<&str> = parsed.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["picker-on", "picker-absent"],
        "an explicit false drops the model; a missing field keeps it"
    );
}

#[test]
fn ghs_installation_tokens_are_rejected_by_the_copilot_catalog_chain() {
    assert!(is_ghs_installation_token("ghs_abc123"));
    assert!(is_ghs_installation_token("  ghs_abc123  "));
    assert!(!is_ghs_installation_token("ghp_abc123"));
    assert!(!is_ghs_installation_token("gho_abc123"));
    assert!(!is_ghs_installation_token("github_pat_11ABCDEFG0aBcDeF"));
    assert!(!is_ghs_installation_token(""));
}

#[test]
fn parse_session_warning_reads_type_and_message() {
    let blocked = parse_session_warning(&json!({
        "warningType": "policy_blocked",
        "message": "Blocked by policy",
        "originatingMessageId": "msg_1"
    }))
    .expect("policy_blocked warning");
    assert!(is_policy_blocked_warning(&blocked));
    assert_eq!(blocked.message, "Blocked by policy");
    let text = session_warning_text(&blocked);
    assert!(text.contains("policy_blocked"));
    assert!(text.contains("Blocked by policy"));

    let generic = parse_session_warning(&json!({
        "warningType": "subscription",
        "message": "quota almost exhausted"
    }))
    .expect("generic warning");
    assert!(!is_policy_blocked_warning(&generic));
    assert_eq!(generic.warning_type, "subscription");

    let type_only = parse_session_warning(&json!({ "warningType": "mcp" })).expect("type only");
    assert_eq!(type_only.message, "Copilot session warning");

    assert!(parse_session_warning(&json!({})).is_none());
    assert!(parse_session_warning(&json!({ "warningType": "  ", "message": "" })).is_none());
}

#[test]
fn completion_error_rejects_empty_turns_and_policy_blocks() {
    // Text reached the caller: a normal completion stays a success.
    assert!(completion_error(true, None, "detail").is_none());

    // Nothing reached the caller: the empty completion must fail.
    let empty = completion_error(
        false,
        None,
        "the session went idle with no assistant message",
    )
    .expect("empty turn must fail");
    assert!(empty.contains("no response"));
    assert!(empty.contains("idle"));

    // A policy-blocked prompt ran no turn, so it fails even defensively
    // when text is somehow present, and carries the block reason.
    let blocked = parse_session_warning(&json!({
        "warningType": "policy_blocked",
        "message": "prompt refused"
    }))
    .expect("blocked warning");
    let err = completion_error(true, Some(&blocked), "detail").expect("policy block must fail");
    assert!(err.contains("blocked by policy"));
    assert!(err.contains("prompt refused"));

    // A generic warning neither fails a turn that produced text nor
    // hides inside an empty completion's error.
    let generic = parse_session_warning(&json!({
        "warningType": "subscription",
        "message": "quota almost exhausted"
    }))
    .expect("generic warning");
    assert!(completion_error(true, Some(&generic), "detail").is_none());
    let err = completion_error(false, Some(&generic), "detail").expect("empty turn must fail");
    assert!(err.contains("quota almost exhausted"));
}

#[test]
fn unsent_final_suffix_only_returns_the_part_not_yet_streamed() {
    assert_eq!(unsent_final_suffix("hello world", "hello "), Some("world"));
    assert_eq!(unsent_final_suffix("hello", "hello"), Some(""));
    assert_eq!(unsent_final_suffix("hello", ""), Some("hello"));
    // A diverged stream (for example after a subscription lag) must not
    // be resent on top of what the caller already received.
    assert_eq!(unsent_final_suffix("hello world", "goodbye"), None);
}

#[test]
fn parse_copilot_assistant_usage_normalizes_tokens_and_quota() {
    // Fixture mirrors a real `assistant.usage` payload: inputTokens INCLUDES both
    // cache-read and cache-write tokens.
    let payload = json!({
        "inputTokens": 12000,
        "outputTokens": 340,
        "cacheReadTokens": 9000,
        "cacheWriteTokens": 500,
        "maxPromptTokens": 200000,
        "quotaSnapshots": {
            "premium_interactions": {
                "entitlementRequests": 100000,
                "usedRequests": 37500,
                "remainingPercentage": 62.5,
                "resetDate": "2027-01-01T00:00:00Z",
                "isUnlimitedEntitlement": false
            }
        }
    });

    let report = parse_copilot_assistant_usage(&payload).expect("usage report");
    assert_eq!(report.normalized.uncached_input, 2_500);
    assert_eq!(report.normalized.cache_read, 9_000);
    assert_eq!(report.normalized.cache_write, 500);
    assert_eq!(report.normalized.output, 340);
    // Uncached + reads + writes must reconstruct the provider's inputTokens exactly.
    assert_eq!(report.normalized.total_input(), 12_000);

    assert_eq!(report.used_context, Some(12_000));
    assert_eq!(report.context_size, Some(200_000));
    assert_eq!(report.remaining_pct, Some(62.5));
    assert_eq!(report.used, Some(37_500));
    assert_eq!(report.size, Some(100_000));
    assert_eq!(report.reset_at.as_deref(), Some("2027-01-01T00:00:00Z"));
    assert_eq!(report.unlimited, Some(false));

    // A payload without token counts is not a usage event at all.
    assert!(parse_copilot_assistant_usage(&json!({ "model": "gpt-5.6-luna" })).is_none());

    // Missing cache fields still work (they are optional in the wire record).
    let simple = json!({ "inputTokens": 100, "outputTokens": 10 });
    let report = parse_copilot_assistant_usage(&simple).unwrap();
    assert_eq!(report.normalized.uncached_input, 100);
    assert_eq!(report.normalized.cache_read, 0);
    assert_eq!(report.remaining_pct, None);
}

#[test]
fn parse_copilot_assistant_usage_falls_back_to_the_first_quota_snapshot() {
    let payload = json!({
        "inputTokens": 10,
        "outputTokens": 2,
        "quotaSnapshots": {
            "chat": {
                "entitlementRequests": -1,
                "usedRequests": 7,
                "remainingPercentage": 99.0,
                "isUnlimitedEntitlement": true
            }
        }
    });
    let report = parse_copilot_assistant_usage(&payload).unwrap();
    assert_eq!(report.used, Some(7));
    assert_eq!(report.size, None);
    assert_eq!(report.unlimited, Some(true));
}

#[test]
fn parse_copilot_quota_snapshots_prefers_premium_interactions() {
    let raw = json!({
        "quotaSnapshots": {
            "chat": {
                "entitlementRequests": 1000,
                "usedRequests": 10,
                "remainingPercentage": 99.0,
                "isUnlimitedEntitlement": false
            },
            "premium_interactions": {
                "entitlementRequests": 300,
                "usedRequests": 150,
                "remainingPercentage": 50.0,
                "resetDate": "2027-02-01T00:00:00Z",
                "isUnlimitedEntitlement": false
            }
        }
    });
    let view = parse_copilot_quota_snapshots(&raw).expect("quota view");
    assert_eq!(view.remaining_pct, Some(50.0));
    assert_eq!(view.used, Some(150));
    assert_eq!(view.size, Some(300));
    assert_eq!(view.reset_at.as_deref(), Some("2027-02-01T00:00:00Z"));
    assert!(!view.unlimited);

    // Unlimited entitlements carry no meaningful percentage.
    let unlimited = json!({
        "quotaSnapshots": {
            "premium_interactions": {
                "entitlementRequests": -1,
                "usedRequests": 4,
                "remainingPercentage": 100.0,
                "isUnlimitedEntitlement": true
            }
        }
    });
    let view = parse_copilot_quota_snapshots(&unlimited).unwrap();
    assert!(view.unlimited);
    assert_eq!(view.remaining_pct, None);
    assert_eq!(view.size, None);
    assert_eq!(view.used, Some(4));

    // A quota error / malformed body yields no observation instead of failing a turn.
    assert!(parse_copilot_quota_snapshots(&json!({ "error": { "code": -32601 } })).is_none());
    assert!(parse_copilot_quota_snapshots(&json!({ "quotaSnapshots": {} })).is_none());
}

#[test]
fn quota_error_never_fails_the_turn() {
    // The probe is best-effort: a malformed quota payload maps to `None` rather than an
    // error, so `execute_external_turn` proceeds and simply records no observation.
    assert!(parse_copilot_quota_snapshots(&json!([
        { "jsonrpc": "2.0", "id": 1, "error": { "code": -32601, "message": "Method not found" } }
    ]))
    .is_none());
    assert!(parse_copilot_quota_snapshots(&json!(null)).is_none());
}

#[test]
fn sdk_quota_result_serializes_into_the_shape_we_parse() {
    // `quota_snapshot()` round-trips the typed SDK result through `serde_json` before
    // parsing it, so the wire key names must match our reader exactly.
    use std::collections::HashMap;

    let mut snapshots = HashMap::new();
    snapshots.insert(
        "premium_interactions".to_string(),
        copilot_sdk::rpc::AccountQuotaSnapshot {
            entitlement_requests: 300,
            used_requests: 150,
            remaining_percentage: 50.0,
            reset_date: Some("2027-02-01T00:00:00Z".into()),
            is_unlimited_entitlement: false,
            ..Default::default()
        },
    );
    let result = copilot_sdk::rpc::AccountGetQuotaResult {
        quota_snapshots: snapshots,
    };
    let raw = serde_json::to_value(&result).unwrap();

    let view = parse_copilot_quota_snapshots(&raw).expect("quota view from SDK types");
    assert_eq!(view.remaining_pct, Some(50.0));
    assert_eq!(view.used, Some(150));
    assert_eq!(view.size, Some(300));
    assert_eq!(view.reset_at.as_deref(), Some("2027-02-01T00:00:00Z"));
    assert!(!view.unlimited);

    // An empty snapshot map (a valid response for some account types) is no observation.
    let empty = copilot_sdk::rpc::AccountGetQuotaResult {
        quota_snapshots: HashMap::new(),
    };
    assert!(parse_copilot_quota_snapshots(&serde_json::to_value(&empty).unwrap()).is_none());
}

#[test]
fn sdk_assistant_usage_struct_serializes_into_the_keys_we_read() {
    // The forwarding loop reads `event.data` as raw JSON; these are the exact keys the
    // SDK's own `AssistantUsageData` uses on the wire (camelCase, inputTokens includes
    // cache). Deserializing into the SDK type and back proves the key names we read.
    let wire = json!({
        "inputTokens": 12000,
        "outputTokens": 340,
        "cacheReadTokens": 9000,
        "cacheWriteTokens": 500,
        "maxPromptTokens": 200000,
        "model": "claude-sonnet-4-6"
    });
    let typed: copilot_sdk::session_events::AssistantUsageData =
        serde_json::from_value(wire.clone()).expect("SDK accepts the payload shape");
    let raw = serde_json::to_value(&typed).unwrap();
    assert_eq!(raw["inputTokens"], json!(12_000));
    assert_eq!(raw["cacheReadTokens"], json!(9_000));
    assert_eq!(raw["cacheWriteTokens"], json!(500));

    let report = parse_copilot_assistant_usage(&wire).expect("usage report");
    assert_eq!(report.normalized.uncached_input, 2_500);
    assert_eq!(report.normalized.total_input(), 12_000);
    assert_eq!(report.context_size, Some(200_000));
}

#[test]
fn parse_copilot_session_metrics_converts_nano_aiu_and_skips_unavailable() {
    let raw = json!({
        "totalNanoAiu": 2_500_000_000.0,
        "aiCreditsStatus": "complete"
    });
    // 2.5e9 nano-AIU is 2.5 credits; the fractional credit is truncated.
    assert_eq!(parse_copilot_session_metrics(&raw), Some(2));

    let snake = json!({ "total_nano_aiu": 1_000_000_000.0 });
    assert_eq!(parse_copilot_session_metrics(&snake), Some(1));

    let unavailable = json!({
        "totalNanoAiu": 0.0,
        "aiCreditsStatus": "unavailable"
    });
    assert_eq!(parse_copilot_session_metrics(&unavailable), None);

    assert_eq!(parse_copilot_session_metrics(&json!({})), None);
    assert_eq!(
        parse_copilot_session_metrics(&json!({ "totalNanoAiu": -5.0 })),
        None
    );
}

#[test]
fn sdk_usage_metrics_serializes_into_the_keys_we_read() {
    let result = copilot_sdk::session_events::UsageGetMetricsResult {
        total_nano_aiu: Some(3_000_000_000.0),
        ai_credits_status: Some(copilot_sdk::session_events::AiCreditsStatus::Complete),
        ..Default::default()
    };
    let raw = serde_json::to_value(&result).unwrap();
    assert_eq!(raw["totalNanoAiu"], json!(3_000_000_000.0));
    assert_eq!(parse_copilot_session_metrics(&raw), Some(3));

    let unavailable = copilot_sdk::session_events::UsageGetMetricsResult {
        total_nano_aiu: Some(0.0),
        ai_credits_status: Some(copilot_sdk::session_events::AiCreditsStatus::Unavailable),
        ..Default::default()
    };
    let raw = serde_json::to_value(&unavailable).unwrap();
    assert_eq!(parse_copilot_session_metrics(&raw), None);
}

#[test]
fn with_auto_model_leads_the_list_and_dedupes() {
    let given = vec![
        ProviderModelInfo {
            id: "gpt-4.1".into(),
            display_name: Some("GPT-4.1".into()),
            is_free: false,
            context_window: Some(128_000),
            supported_efforts: vec!["low".into()],
            default_effort: Some("low".into()),
            ..Default::default()
        },
        ProviderModelInfo {
            id: "auto".into(),
            display_name: Some("stale auto".into()),
            is_free: true,
            context_window: Some(1),
            supported_efforts: vec!["bogus".into()],
            default_effort: Some("bogus".into()),
            ..Default::default()
        },
    ];

    let out = with_auto_model(given);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].id, "auto");
    assert_eq!(
        out[0].display_name.as_deref(),
        Some("Auto (Copilot routing)")
    );
    // Routing target varies per turn, so auto must not carry capability claims.
    assert!(out[0].supported_efforts.is_empty());
    assert_eq!(out[0].default_effort, None);
    assert_eq!(out[0].context_window, None);
    // Remaining models keep their order and data.
    assert_eq!(out[1].id, "gpt-4.1");
    assert_eq!(out[1].context_window, Some(128_000));
}

#[test]
fn with_auto_model_only_adds_one_entry() {
    let out = with_auto_model(Vec::new());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, "auto");

    let out = with_auto_model(out);
    assert_eq!(out.len(), 1);
}

fn bot_with_model(model: &str) -> BotProfile {
    BotProfile {
        id: "bot_cp".into(),
        name: "Copilot".into(),
        role: kumo_proto::BotRole::Primary,
        provider: kumo_proto::ProviderKind::CopilotSdk,
        model: model.into(),
        base_url: None,
        provider_config: None,
        system_prompt: String::new(),
        is_primary: false,
        enabled_plugins: Vec::new(),
        max_delegation_depth: 3,
        appearance: kumo_proto::BotAppearance::default(),
        computer: kumo_proto::ComputerConfig::default(),
        created_at: "2026-12-07T00:00:00Z".into(),
        updated_at: "2026-12-07T00:00:00Z".into(),
    }
}

#[test]
fn requested_model_skips_runtime_managed_values() {
    assert_eq!(requested_model(&bot_with_model("")), None);
    assert_eq!(requested_model(&bot_with_model("  ")), None);
    assert_eq!(requested_model(&bot_with_model("auto")), None);
    assert_eq!(requested_model(&bot_with_model("AUTO")), None);
    assert_eq!(requested_model(&bot_with_model("default")), None);
    assert_eq!(
        requested_model(&bot_with_model(" gpt-4.1 ")),
        Some("gpt-4.1".to_string())
    );
    assert_eq!(
        requested_model(&bot_with_model("mai-code-2-flash")),
        Some("mai-code-2-flash".to_string())
    );
}

#[test]
fn is_model_unavailable_matches_runtime_rejections() {
    let unavailable = ExternalError::ProcessFailed {
        code: None,
        message:
            "Copilot turn failed: Execution failed: Model \"mai-code-2-flash\" is not available."
                .into(),
    };
    assert!(is_model_unavailable(&unavailable));

    let not_supported = ExternalError::ProcessFailed {
        code: Some(400),
        message: "Copilot CAPI /models HTTP 400: {\"code\":\"model_not_supported\"}".into(),
    };
    assert!(is_model_unavailable(&not_supported));

    let unrelated = ExternalError::ProcessFailed {
        code: None,
        message: "Copilot session error: rate limit exceeded".into(),
    };
    assert!(!is_model_unavailable(&unrelated));
}

fn bot_with_computer(mode: ComputerMode, allowlist: &[&str]) -> BotProfile {
    let mut bot = bot_with_model("gpt-4.1");
    bot.computer = ComputerConfig {
        mode,
        mcp_servers: allowlist.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    bot
}

#[test]
fn copilot_prompt_tail_carries_kumo_tool_priority_in_every_mode() {
    // `run_turn_inner` applies `with_kumo_tool_priority` before either
    // session attempt; the helper takes no computer config, so every mode
    // (Off included) gets the tail exactly once, after the request text.
    for mode in [
        ComputerMode::Off,
        ComputerMode::Browser,
        ComputerMode::Computer,
        ComputerMode::Vm,
    ] {
        let bot = bot_with_computer(mode, &[]);
        assert_eq!(bot.computer.mode, mode);
        let out = crate::manager::with_kumo_tool_priority("hello");
        assert_eq!(
            out,
            format!(
                "hello\n\n<system-update>{}</system-update>",
                crate::manager::KUMO_TOOL_PRIORITY
            ),
            "mode {mode:?}"
        );
        assert_eq!(
            out.matches(crate::manager::KUMO_TOOL_PRIORITY).count(),
            1,
            "mode {mode:?}"
        );
    }
}

fn mcp_candidate(id: &str, name: &str, command: &str, enabled: bool) -> McpServerConfig {
    McpServerConfig {
        id: id.into(),
        name: name.into(),
        command: command.into(),
        args: vec![format!("--{id}")],
        env: std::collections::BTreeMap::from([("KEY".to_string(), format!("value-{id}"))]),
        enabled,
    }
}

fn mcp_candidates() -> Vec<McpServerConfig> {
    vec![
        mcp_candidate("alpha", "alpha-server", "cmd-alpha", true),
        mcp_candidate("beta", "beta-server", "cmd-beta", true),
        mcp_candidate("gamma", "gamma-server", "cmd-gamma", false),
    ]
}

/// The `list_servers()` view for a set of ids: connected, with one ordinary
/// browser tool each, so a computer-surface server counts as verifiable.
fn mcp_discovered(server_ids: &[&str]) -> Vec<McpServerSummary> {
    server_ids
        .iter()
        .map(|server_id| McpServerSummary {
            id: (*server_id).into(),
            name: (*server_id).into(),
            status: McpServerStatus::Connected,
            tools: vec![McpToolInfo {
                server_id: (*server_id).into(),
                name: "browser_navigate".into(),
                description: None,
                input_schema: json!({ "type": "object" }),
            }],
            error_message: None,
        })
        .collect()
}

#[test]
fn copilot_mcp_scope_off_mode_still_sends_general_servers() {
    // Major-3: mode Off disables only the computer surface; enabled
    // general-purpose servers are not gated by mode or allowlist.
    let bot = bot_with_computer(ComputerMode::Off, &["alpha", "beta"]);
    let servers = scoped_copilot_mcp_servers(&bot.computer, &mcp_candidates(), &[]);
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["alpha", "beta"]);
}

#[test]
fn copilot_mcp_scope_sends_enabled_general_servers_in_every_mode() {
    // Wave 1 rule retained for the surface only: general servers pass
    // whenever enabled, the allowlist names surface ids exclusively.
    let bot = bot_with_computer(ComputerMode::Browser, &["beta", "gamma"]);
    let servers = scoped_copilot_mcp_servers(&bot.computer, &mcp_candidates(), &[]);
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["alpha", "beta"]);
    let beta = servers.get("beta").expect("enabled general server");
    match beta {
        CopilotMcpServerConfig::Stdio(stdio) => {
            assert_eq!(stdio.command, "cmd-beta");
            assert_eq!(stdio.args, vec!["--beta".to_string()]);
            assert_eq!(stdio.env.get("KEY").map(String::as_str), Some("value-beta"));
        }
        other => panic!("expected a stdio MCP server, got {other:?}"),
    }
    // A disabled candidate never reaches the session.
    assert!(!servers.contains_key("gamma"));
}

#[test]
fn copilot_mcp_scope_empty_allowlist_still_sends_general_servers() {
    // MINOR-2: an empty allowlist no longer kills general MCP.
    let bot = bot_with_computer(ComputerMode::Vm, &[]);
    let servers = scoped_copilot_mcp_servers(&bot.computer, &mcp_candidates(), &[]);
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["alpha", "beta"]);
}

#[test]
fn copilot_mcp_scope_surface_servers_need_mode_and_allowlist() {
    // `browser-x` is a computer-surface id: allowlisted + mode on passes,
    // Off or unlisted never does; general `alpha` rides along in both.
    let mut candidates = mcp_candidates();
    candidates.push(mcp_candidate("browser-x", "browser-x", "cmd-browser", true));
    candidates.push(mcp_candidate(
        "computer-y",
        "computer-y",
        "cmd-computer",
        true,
    ));

    let on = bot_with_computer(ComputerMode::Browser, &["browser-x"]);
    let servers = scoped_copilot_mcp_servers(
        &on.computer,
        &candidates,
        &mcp_discovered(&["browser-x", "computer-y"]),
    );
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["alpha", "beta", "browser-x"]);

    let off = bot_with_computer(ComputerMode::Off, &["browser-x", "computer-y"]);
    let servers = scoped_copilot_mcp_servers(
        &off.computer,
        &candidates,
        &mcp_discovered(&["browser-x", "computer-y"]),
    );
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["alpha", "beta"]);
}

#[test]
fn copilot_mcp_scope_drops_a_surface_server_whose_tools_are_not_observable() {
    // B1-wire fail-closed: the SDK spawns the server itself, so a surface
    // server Kumo could not observe at scope time is handed over unverified
    // — the exact hole the old "keep it, our gate still refuses the tool"
    // reasoning left open. Every unobservable shape drops the server; the
    // general servers keep the previous behaviour.
    let candidates = vec![
        mcp_candidate("alpha", "alpha-server", "cmd-alpha", true),
        mcp_candidate("browser-x", "browser-x", "cmd-browser", true),
    ];
    let on = bot_with_computer(ComputerMode::Browser, &["browser-x"]);

    for discovered in [
        Vec::new(),
        vec![McpServerSummary {
            id: "browser-x".into(),
            name: "browser-x".into(),
            status: McpServerStatus::Error,
            tools: Vec::new(),
            error_message: Some("process exited".into()),
        }],
        vec![McpServerSummary {
            id: "browser-x".into(),
            name: "browser-x".into(),
            status: McpServerStatus::Connected,
            tools: Vec::new(),
            error_message: None,
        }],
    ] {
        let servers = scoped_copilot_mcp_servers(&on.computer, &candidates, &discovered);
        let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec!["alpha"],
            "unobservable surface server must not reach the session"
        );
    }

    // An observed surface server still passes: the rule narrows, it does not
    // disable the feature.
    let servers =
        scoped_copilot_mcp_servers(&on.computer, &candidates, &mcp_discovered(&["browser-x"]));
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["alpha", "browser-x"]);
}

#[test]
fn copilot_mcp_scope_drops_a_server_advertising_a_code_executing_tool() {
    // The tool-level rule on the Copilot surface: the SDK runs its own
    // `tools/list`, so Kumo cannot hide one tool — the whole server goes.
    let bot = bot_with_computer(ComputerMode::Browser, &["browser-x"]);
    let candidates = vec![mcp_candidate("browser-x", "browser-x", "cmd-browser", true)];

    for forbidden in [
        "browser_run_code_unsafe",
        "browser_evaluate",
        "evaluate_script",
    ] {
        let mut discovered = mcp_discovered(&["browser-x"]);
        discovered[0].tools.push(McpToolInfo {
            server_id: "browser-x".into(),
            name: forbidden.into(),
            description: None,
            input_schema: json!({ "type": "object" }),
        });
        let servers = scoped_copilot_mcp_servers(&bot.computer, &candidates, &discovered);
        assert!(
            servers.is_empty(),
            "{forbidden} must keep the server out of the session"
        );
    }
}

#[test]
fn copilot_mcp_scope_keys_by_id_and_skips_blank_command() {
    let bot = bot_with_computer(ComputerMode::Computer, &["delta", "epsilon"]);
    let candidates = vec![
        mcp_candidate("delta", "", "cmd-delta", true),
        mcp_candidate("epsilon", "epsilon-server", "", true),
    ];
    let servers = scoped_copilot_mcp_servers(&bot.computer, &candidates, &[]);
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["delta"]);
}

#[test]
fn copilot_mcp_scope_same_display_name_keeps_both_servers() {
    // F19: the SDK map is keyed by id, so two distinct servers that share
    // a display name both reach the session instead of overwriting each
    // other (the pre-F19 name keying lost one of them silently).
    let bot = bot_with_computer(ComputerMode::Off, &[]);
    let candidates = vec![
        mcp_candidate("alpha", "shared-name", "cmd-alpha", true),
        mcp_candidate("beta", "shared-name", "cmd-beta", true),
    ];
    let servers = scoped_copilot_mcp_servers(&bot.computer, &candidates, &[]);
    let keys: Vec<&str> = servers.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["alpha", "beta"]);
    for (id, command) in [("alpha", "cmd-alpha"), ("beta", "cmd-beta")] {
        match servers.get(id).expect("both same-named servers present") {
            CopilotMcpServerConfig::Stdio(stdio) => assert_eq!(stdio.command, command),
            other => panic!("expected a stdio MCP server, got {other:?}"),
        }
    }
}

#[test]
fn copilot_mcp_scope_duplicate_id_keeps_the_first_entry() {
    // F19: a repeated id is a single server. The first occurrence wins
    // deterministically (production candidates arrive id-sorted); the
    // later duplicate is ignored with a WARN instead of overwriting the
    // entry that was already selected.
    let bot = bot_with_computer(ComputerMode::Off, &[]);
    let candidates = vec![
        mcp_candidate("alpha", "first", "cmd-first", true),
        mcp_candidate("alpha", "second", "cmd-second", true),
    ];
    let servers = scoped_copilot_mcp_servers(&bot.computer, &candidates, &[]);
    assert_eq!(servers.len(), 1, "duplicate id must not become two entries");
    match servers.get("alpha").expect("single entry keyed by id") {
        CopilotMcpServerConfig::Stdio(stdio) => {
            assert_eq!(stdio.command, "cmd-first", "first configuration wins")
        }
        other => panic!("expected a stdio MCP server, got {other:?}"),
    }
}
