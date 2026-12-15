use serde_json::{json, Value};

use std::ffi::OsString;

use super::client::{
    classify_message, codex_app_server_args, codex_app_server_args_with_mcp,
    codex_mcp_override_args, encode_message, filtered_child_env, initialize_params, parse_line,
    sanitize_log_text, CodexAppServerClient, MessageKind,
};
use super::events::{
    completed_agent_text, map_notification, parse_codex_models, parse_next_cursor,
    parse_token_usage,
};
use crate::{ExternalAgentEvent, OutputStream};

#[test]
fn encode_message_is_single_ndjson_line() {
    let out = encode_message(&json!({ "method": "initialize", "id": 1 }));
    assert!(out.ends_with('\n'));
    assert_eq!(out.matches('\n').count(), 1);
    let parsed: Value = serde_json::from_str(out.trim()).expect("valid json");
    assert_eq!(parsed["method"], "initialize");
}

#[test]
fn parse_line_skips_empty_and_garbage() {
    assert!(parse_line("").is_none());
    assert!(parse_line("   ").is_none());
    assert!(parse_line("not json").is_none());
    let v = parse_line("{\"id\": 7, \"result\": {}}").expect("valid line");
    assert_eq!(v["id"], 7);
}

#[test]
fn classify_routes_response_notification_and_server_request() {
    let response = json!({ "id": 3, "result": {} });
    assert_eq!(
        classify_message(&response),
        Some(MessageKind::Response { id: 3 })
    );
    let notif = json!({ "method": "turn/started", "params": {} });
    assert_eq!(
        classify_message(&notif),
        Some(MessageKind::Notification {
            method: "turn/started".to_string(),
        })
    );
    let server_req = json!({ "method": "item/commandExecution/requestApproval", "id": 9, "params": {} });
    assert_eq!(
        classify_message(&server_req),
        Some(MessageKind::ServerRequest {
            id: json!(9),
            method: "item/commandExecution/requestApproval".to_string(),
        })
    );
    assert_eq!(classify_message(&json!({})), None);
}

#[test]
fn classify_accepts_string_numeric_response_id() {
    // MINOR-2: a string-encoded numeric id still routes to its waiter.
    let string_id = json!({ "id": "12", "result": {} });
    assert_eq!(
        classify_message(&string_id),
        Some(MessageKind::Response { id: 12 })
    );
    let junk_id = json!({ "id": "not-a-number", "result": {} });
    assert_eq!(classify_message(&junk_id), None);
}

#[test]
fn filtered_env_keeps_allowlist_only() {
    // MINOR-4: daemon secrets must not reach the codex child.
    let vars = vec![
        (OsString::from("PATH"), OsString::from("/bin")),
        (OsString::from("CODEX_HOME"), OsString::from("/home/u/.codex")),
        (OsString::from("OPENAI_API_KEY"), OsString::from("sk-x")),
        (OsString::from("MY_SECRET_TOKEN"), OsString::from("hunter2")),
        (OsString::from("appdata"), OsString::from("C:\\Users\\u\\AppData")),
    ];
    let kept: Vec<String> = filtered_child_env(vars)
        .into_iter()
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    assert_eq!(kept, vec!["PATH", "CODEX_HOME", "appdata"]);
}

#[test]
fn sanitize_masks_credentials_and_caps_length() {
    let out = sanitize_log_text("token=abc123 path=/very/long ok", 300);
    assert!(out.contains("token=***"), "got: {out}");
    assert!(!out.contains("abc123"), "secret leaked: {out}");
    let capped = sanitize_log_text(&"x".repeat(500), 100);
    assert_eq!(capped.chars().count(), 103);
    assert!(capped.ends_with("..."), "got: {capped}");
    let clean = sanitize_log_text("plain message", 300);
    assert_eq!(clean, "plain message");
}

#[test]
fn initialize_params_identify_client_without_credential_material() {
    let params = initialize_params();
    assert_eq!(params["clientInfo"]["name"], "kumo_bot");
    assert_eq!(params["clientInfo"]["title"], "KumoBot");
    assert!(!params["clientInfo"]["version"].as_str().unwrap_or("").is_empty());
    // ADR 0006: nothing credential-shaped may ride the handshake.
    let serialized = params.to_string().to_ascii_lowercase();
    for forbidden in ["token", "auth", "secret", "api_key", "apikey", "authorization"] {
        assert!(!serialized.contains(forbidden), "leaked: {forbidden}");
    }
}

#[test]
fn spawn_args_are_stdio_app_server() {
    assert_eq!(
        codex_app_server_args(),
        vec![
            "app-server".to_string(),
            "--listen".to_string(),
            "stdio://".to_string(),
        ]
    );
}

#[test]
fn agent_message_delta_maps_to_stdout_chunk() {
    let events = map_notification(
        "item/agentMessage/delta",
        &json!({ "threadId": "thr_1", "turnId": "turn_1", "itemId": "i1", "delta": "Hello" }),
    );
    assert_eq!(
        events,
        vec![ExternalAgentEvent::OutputChunk {
            stream: OutputStream::Stdout,
            text: "Hello".to_string(),
        }]
    );
}

#[test]
fn reasoning_delta_maps_to_thought_activity() {
    let events = map_notification(
        "item/reasoning/summaryTextDelta",
        &json!({ "delta": "  checking tests  " }),
    );
    assert_eq!(
        events,
        vec![ExternalAgentEvent::ToolActivity {
            name: "thought".to_string(),
            summary: "checking tests".to_string(),
        }]
    );
    assert!(map_notification(
        "item/reasoning/summaryTextDelta",
        &json!({ "delta": "   " }),
    )
    .is_empty());
}

#[test]
fn command_item_maps_to_tool_activity() {
    let started = map_notification(
        "item/started",
        &json!({ "item": { "type": "commandExecution", "id": "c1", "command": "cargo test", "status": "inProgress" } }),
    );
    assert_eq!(
        started,
        vec![ExternalAgentEvent::ToolActivity {
            name: "command".to_string(),
            summary: "Running cargo test".to_string(),
        }]
    );
    let done = map_notification(
        "item/completed",
        &json!({ "item": { "type": "commandExecution", "id": "c1", "command": "cargo test", "status": "completed", "exitCode": 0 } }),
    );
    assert_eq!(
        done,
        vec![ExternalAgentEvent::ToolActivity {
            name: "command".to_string(),
            summary: "Command completed (exit 0)".to_string(),
        }]
    );
}

#[test]
fn command_output_delta_never_becomes_assistant_text() {
    // MAJOR-7: raw command output is a tool-activity summary, never an
    // OutputChunk that the agent loop would append to the transcript.
    let events = map_notification(
        "item/commandExecution/outputDelta",
        &json!({ "delta": "test output line\n" }),
    );
    assert_eq!(
        events,
        vec![ExternalAgentEvent::ToolActivity {
            name: "command output".to_string(),
            summary: "test output line".to_string(),
        }]
    );
    assert!(map_notification(
        "item/commandExecution/outputDelta",
        &json!({ "delta": "   " }),
    )
    .is_empty());
}

#[test]
fn turn_plan_updated_maps_to_plan_event() {
    let events = map_notification(
        "turn/plan/updated",
        &json!({ "turnId": "t1", "plan": [{ "step": "Read code", "status": "completed" }, { "step": "Edit", "status": "pending" }] }),
    );
    match &events[..] {
        [ExternalAgentEvent::Plan { entries }] => {
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].content, "Read code");
            assert_eq!(entries[1].status, "pending");
        }
        other => panic!("unexpected events: {other:?}"),
    }
}

#[test]
fn rerouted_and_warning_and_error_map() {
    assert_eq!(
        map_notification("model/rerouted", &json!({ "toModel": "gpt-x" })),
        vec![ExternalAgentEvent::ModelResolved {
            model: "gpt-x".to_string(),
        }]
    );
    assert_eq!(
        map_notification("warning", &json!({ "message": "careful" })),
        vec![ExternalAgentEvent::Warning {
            message: "careful".to_string(),
        }]
    );
    assert_eq!(
        map_notification(
            "error",
            &json!({ "error": { "message": "boom" }, "willRetry": true }),
        ),
        vec![ExternalAgentEvent::Warning {
            message: "boom".to_string(),
        }]
    );
    assert_eq!(
        map_notification(
            "error",
            &json!({ "error": { "message": "dead" }, "willRetry": false }),
        ),
        vec![ExternalAgentEvent::Failed {
            error: "dead".to_string(),
        }]
    );
}

#[test]
fn completed_agent_message_itself_maps_to_nothing() {
    // Deltas carry the text; completed is the turn-loop fallback only.
    assert!(map_notification(
        "item/completed",
        &json!({ "item": { "type": "agentMessage", "id": "a1", "text": "final" } }),
    )
    .is_empty());
    let params = json!({ "turn": { "items": [{ "type": "agentMessage", "text": "final answer" }] } });
    assert_eq!(
        completed_agent_text(&params).as_deref(),
        Some("final answer")
    );
}

#[test]
fn parse_codex_models_uses_slug_and_efforts() {
    let result = json!({
        "data": [
            {
                "id": "gpt-x",
                "model": "gpt-x",
                "displayName": "GPT X",
                "hidden": false,
                "defaultReasoningEffort": "medium",
                "supportedReasoningEfforts": [
                    { "reasoningEffort": "low", "description": "fast" },
                    { "reasoningEffort": "medium", "description": "balanced" }
                ],
                "inputModalities": ["text", "image"],
                "isDefault": true
            },
            {
                "id": "legacy-slug",
                "hidden": false
            },
            {
                "id": "secret-model",
                "model": "secret-model",
                "hidden": true
            }
        ],
        "nextCursor": null
    });
    let models = parse_codex_models(&result);
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "gpt-x");
    assert_eq!(models[0].display_name.as_deref(), Some("GPT X"));
    assert_eq!(models[0].supported_efforts, vec!["low", "medium"]);
    assert_eq!(models[0].default_effort.as_deref(), Some("medium"));
    assert_eq!(models[0].supports_vision, Some(true));
    assert!(models[0].supports_reasoning);
    // MINOR-8: tool support is not asserted from the catalogue shape.
    assert_eq!(models[0].supports_tools, None);
    assert_eq!(models[1].id, "legacy-slug");
}

#[test]
fn parse_next_cursor_reads_only_nonempty_cursor() {
    // MINOR-1: follow the cursor only when the server actually sent one.
    assert_eq!(parse_next_cursor(&json!({ "nextCursor": null })), None);
    assert_eq!(parse_next_cursor(&json!({})), None);
    assert_eq!(parse_next_cursor(&json!({ "nextCursor": "  " })), None);
    assert_eq!(
        parse_next_cursor(&json!({ "nextCursor": "abc-2" })).as_deref(),
        Some("abc-2")
    );
}

#[test]
fn token_usage_canonical_thread_notification_shape() {
    // openai/codex ThreadTokenUsageUpdatedNotification + TokenUsageBreakdown
    let event = parse_token_usage(&json!({
        "threadId": "thr",
        "turnId": "turn",
        "tokenUsage": {
            "modelContextWindow": 200000,
            "total": {
                "totalTokens": 215,
                "inputTokens": 200,
                "cachedInputTokens": 50,
                "cacheWriteInputTokens": 3,
                "outputTokens": 15,
                "reasoningOutputTokens": 0
            },
            "last": {
                "totalTokens": 1,
                "inputTokens": 1,
                "cachedInputTokens": 0,
                "outputTokens": 0,
                "reasoningOutputTokens": 0
            }
        }
    }));
    match event {
        Some(ExternalAgentEvent::Usage {
            normalized: Some(n),
            used_context,
            context_size,
            ..
        }) => {
            assert_eq!(n.uncached_input, 150);
            assert_eq!(n.cache_read, 50);
            assert_eq!(n.cache_write, 3);
            assert_eq!(n.output, 15);
            assert_eq!(used_context, Some(215));
            assert_eq!(context_size, Some(200000));
        }
        other => panic!("unexpected usage event: {other:?}"),
    }
}

#[test]
fn token_usage_parses_common_spellings_only() {
    let event = parse_token_usage(&json!({
        "inputTokens": 100,
        "outputTokens": 25,
        "cachedInputTokens": 40
    }));
    match event {
        Some(ExternalAgentEvent::Usage { normalized: Some(n), source, .. }) => {
            assert_eq!(n.uncached_input, 60);
            assert_eq!(n.cache_read, 40);
            assert_eq!(n.output, 25);
            assert_eq!(source, "codex_appserver");
        }
        other => panic!("unexpected usage event: {other:?}"),
    }
    assert!(parse_token_usage(&json!({ "mystery": 1 })).is_none());
}

#[test]
fn token_usage_nested_holder_wins_over_root() {
    // MINOR-3: values inside usage/tokenUsage shadow stray root fields;
    // the snake_case total spelling is accepted too.
    let event = parse_token_usage(&json!({
        "inputTokens": 999,
        "usage": { "inputTokens": 100, "outputTokens": 7, "total_tokens": 107 }
    }));
    match event {
        Some(ExternalAgentEvent::Usage {
            normalized: Some(n),
            used_context,
            ..
        }) => {
            assert_eq!(n.uncached_input, 100);
            assert_eq!(n.output, 7);
            assert_eq!(used_context, Some(107));
        }
        other => panic!("unexpected usage event: {other:?}"),
    }
}

/// Binary-guarded smoke test (MINOR-10): without a codex binary on PATH
/// this is a no-op. With one, spawn + initialize + model/list framing
/// against the real binary is proven (no turn is started, so no login
/// quota is spent) and any spawn/initialize failure FAILS the test: a
/// present-but-broken install is a regression, not an environment skip.
#[tokio::test]
async fn codex_binary_smoke_initialize_and_model_list() {
    let Some(binary) = kumo_provider::resolve_cli_binary("codex") else {
        return;
    };
    let cwd = std::env::temp_dir();
    let client = CodexAppServerClient::spawn(&binary, Some(&cwd))
        .await
        .expect("codex binary is present; spawn must succeed");
    if let Err(err) = client.initialize().await {
        client.terminate().await;
        panic!("codex binary is present; initialize must succeed: {err}");
    }
    let result = client
        .request("model/list", json!({ "limit": 100, "includeHidden": false }))
        .await
        .expect("model/list should answer after initialize");
    let _models = parse_codex_models(&result);
    client.terminate().await;
}

#[test]
fn codex_mcp_override_args_emits_command_and_args_and_skips_env_secrets() {
    use std::collections::HashMap;
    use kumo_proto::McpServerConfig;

    let mut env = HashMap::new();
    env.insert("API_TOKEN".to_string(), "super-secret-token".to_string());
    let server = McpServerConfig {
        id: "computer-bot1".to_string(),
        name: "Computer".to_string(),
        command: "C:\\Program Files\\kumod.exe".to_string(),
        args: vec![
            "computer-proxy".to_string(),
            "--bot-id".to_string(),
            "bot1".to_string(),
        ],
        env,
        enabled: true,
        auto_approve_read: false,
    };

    let args = codex_app_server_args_with_mcp(&[server]);
    let joined = args.join(" ");
    assert!(joined.contains("mcp_servers.\"computer-bot1\".command="), "{joined}");
    assert!(joined.contains("computer-proxy"), "{joined}");
    assert!(!joined.contains("super-secret-token"), "env secret leaked into argv: {joined}");
    assert!(!joined.contains("API_TOKEN"), "env key leaked into argv: {joined}");
    assert!(args.ends_with(&codex_app_server_args()));
    assert!(codex_mcp_override_args(&[]).is_empty());
}
