use std::sync::Arc;
use std::time::Duration;

use kumo_proto::{ApprovalKind, ApprovalStatus, EventKind};
use kumo_provider::{MockProvider, MockTurn};

use super::*;

#[tokio::test]
async fn scenario_a_live_luau_plugin_hot_reload_and_sdui() {
    let dir = TempDirGuard::new("scenario_a");
    let daemon = boot_e2e_daemon(&dir, dir.plugins_dir(), true).await;

    let luau_script = r#"
kumo.on("on_turn_end", { priority = 10 }, function(payload)
    local text = ""
    if type(payload) == "table" and type(payload.response_text) == "string" then
        text = payload.response_text
    end
    local words = 0
    for _ in string.gmatch(text, "%S+") do
        words = words + 1
    end
    local prev = tonumber(kumo.kv.get("total_words")) or 0
    kumo.kv.set("total_words", prev + words)
    return { action = "continue" }
end)

kumo.ui.register_panel("word-counter", "Word Counter", function(_action)
    local total = tonumber(kumo.kv.get("total_words")) or 0
    return {
        title = "Word Counter",
        blocks = {
            {
                type = "card",
                title = "Conversation Word Count",
                subtitle = "Live Luau on_turn_end hook",
                children = {
                    {
                        type = "stat",
                        label = "Total Words",
                        value = tostring(total),
                        hint = "Persisted in kumo.kv",
                        tone = "info"
                    }
                }
            }
        }
    }
end)
"#;

    let create_args = format!(
        "{{\"plugin_id\":\"word-counter\",\"name\":\"Word Counter\",\"hooks\":[\"on_turn_end\"],\"kv\":\"read_write\",\"ui\":true,\"script\":{}}}",
        json_escape(luau_script)
    );

    let mock = Arc::new(MockProvider::from_turns(vec![
        tool_call_turn("call_create_plugin", "create_luau_plugin", create_args),
        MockTurn::text("Word counter plugin staged for approval."),
        MockTurn::text("one two three four five"),
        MockTurn::text("six seven"),
    ]));
    let primary = ensure_primary_bot(&daemon).await;
    daemon
        .state
        .agent_loop
        .register_provider(&primary.id, mock.clone());
    let bot_id = primary.id.clone();

    // Turn 1: assistant calls `create_luau_plugin` -> stages plugin as pending_approval
    let (status, msg_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{bot_id}/messages"),
        Some("{\"content\":\"Add a word-counter Luau plugin with a UI card\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn1_id = extract_json_string(&msg_resp, "turn_id").unwrap();
    let ev1 = wait_for_turn_event(&daemon, &bot_id, &turn1_id).await;
    assert!(matches!(ev1.kind, EventKind::TurnCompleted { .. }));

    let (status, plugins_json) = http_request(daemon.addr, "GET", "/api/plugins", None).await;
    assert_eq!(status, 200);
    assert!(plugins_json.contains("\"id\":\"word-counter\""));
    assert!(plugins_json.contains("\"pending_approval\""));

    let pending_aprs = daemon
        .state
        .approval_gate
        .list(Some(ApprovalStatus::Pending))
        .await
        .unwrap();
    assert!(
        pending_aprs
            .iter()
            .any(|a| a.kind == ApprovalKind::PluginPermission),
        "expected PluginPermission approval request"
    );

    // Approve permissions WITHOUT restarting kumod
    let (status, approved_json) = http_request(
        daemon.addr,
        "POST",
        "/api/plugins/word-counter/approve",
        Some("{}"),
    )
    .await;
    assert_eq!(status, 200);
    assert!(approved_json.contains("\"active\""));

    // Turn 2: 5 words -> on_turn_end increments KV to 5
    let (status, msg2_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{bot_id}/messages"),
        Some("{\"content\":\"Count words now\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn2_id = extract_json_string(&msg2_resp, "turn_id").unwrap();
    let ev2 = wait_for_turn_event(&daemon, &bot_id, &turn2_id).await;
    assert!(matches!(ev2.kind, EventKind::TurnCompleted { .. }));

    let (status, panels_json) = http_request(daemon.addr, "GET", "/api/ui/panels", None).await;
    assert_eq!(status, 200);
    assert!(panels_json.contains("\"id\":\"word-counter\""));
    assert!(panels_json.contains("\"type\":\"card\""));
    assert!(panels_json.contains("\"type\":\"stat\""));
    assert!(panels_json.contains("\"value\":\"5\""));

    // Hot-reload WITHOUT restarting kumod and run Turn 3 (2 more words -> total 7)
    let (status, reloaded_json) = http_request(
        daemon.addr,
        "POST",
        "/api/plugins/word-counter/reload",
        Some("{}"),
    )
    .await;
    assert_eq!(status, 200);
    assert!(reloaded_json.contains("\"active\""));

    let (status, msg3_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{bot_id}/messages"),
        Some("{\"content\":\"Count two more words\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn3_id = extract_json_string(&msg3_resp, "turn_id").unwrap();
    let ev3 = wait_for_turn_event(&daemon, &bot_id, &turn3_id).await;
    assert!(matches!(ev3.kind, EventKind::TurnCompleted { .. }));

    let (status, panels_after_reload) =
        http_request(daemon.addr, "GET", "/api/ui/panels", None).await;
    assert_eq!(status, 200);
    assert!(panels_after_reload.contains("\"value\":\"7\""));

    daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn scenario_b_idempotent_approval_sync() {
    let dir = TempDirGuard::new("scenario_b");
    let daemon = boot_e2e_daemon(&dir, dir.plugins_dir(), true).await;

    let mock = Arc::new(MockProvider::from_turns(vec![
        tool_call_turn(
            "call_shell_1",
            "shell_exec",
            "{\"command\":\"echo approval-sync-ok\"}".to_string(),
        ),
        MockTurn::text("Shell command finished cleanly."),
    ]));
    let primary = ensure_primary_bot(&daemon).await;
    daemon.state.agent_loop.register_provider(&primary.id, mock);
    let bot_id = primary.id.clone();

    let mut ws = WsTestClient::connect(daemon.addr, "/ws?resume_from=0").await;

    let (status, msg_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{bot_id}/messages"),
        Some("{\"content\":\"Run echo check\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn_id = extract_json_string(&msg_resp, "turn_id").unwrap();

    // Wait for `approval_requested` over WebSocket. Bounded: an approval that
    // never arrives must fail loudly instead of parking the test forever (the
    // default permission level is `Open`, which raises none).
    let approval_id = {
        let mut waits = 0u32;
        loop {
            let frame = ws.next_text_frame(Duration::from_secs(5)).await;
            if frame.contains("\"type\":\"approval_requested\"") {
                break extract_json_string(&frame, "id").expect("approval id in WS frame");
            }
            waits += 1;
            assert!(
                waits <= 6,
                "no approval_requested frame after {waits} waits; the bot must be at \
                 AskAll/Automatic for shell_exec to ask (frame tail: {frame})"
            );
        }
    };

    // Also verify /api/events?since=0 carries approval_requested
    let (status, events_before) =
        http_request(daemon.addr, "GET", "/api/events?since=0", None).await;
    assert_eq!(status, 200);
    assert!(events_before.contains(&approval_id));

    // First approval decision (Telegram client)
    let (status, decide1) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/approvals/{approval_id}/decide"),
        Some("{\"decision\":\"approve\",\"decided_by\":\"telegram-user\",\"reason\":null}"),
    )
    .await;
    assert_eq!(status, 200);
    assert!(decide1.contains("\"status\":\"approved\""));
    assert!(decide1.contains("\"idempotent_replay\":false"));

    // Confirm WebSocket receives `approval_resolved` and `turn_completed`
    let mut saw_resolved = false;
    let mut saw_completed = false;
    while !saw_resolved || !saw_completed {
        let frame = ws.next_text_frame(Duration::from_secs(10)).await;
        if frame.contains("\"type\":\"approval_resolved\"") && frame.contains(&approval_id) {
            assert!(frame.contains("\"status\":\"approved\""));
            saw_resolved = true;
        }
        if frame.contains("\"type\":\"turn_completed\"") && frame.contains(&turn_id) {
            saw_completed = true;
        }
    }

    // Second conflicting/duplicate click (Web UI) must be an idempotent replay
    let (status, decide2) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/approvals/{approval_id}/decide"),
        Some("{\"decision\":\"deny\",\"decided_by\":\"web-ui\",\"reason\":\"duplicate click\"}"),
    )
    .await;
    assert_eq!(status, 200);
    assert!(decide2.contains("\"status\":\"approved\""));
    assert!(decide2.contains("\"idempotent_replay\":true"));

    // Verify only ONE ApprovalResolved event was persisted in SQLite for this approval_id
    let all_events = daemon.state.db.events_since(0, None).await.unwrap();
    let resolved_count = all_events
        .iter()
        .filter(|e| matches!(&e.kind, EventKind::ApprovalResolved { approval } if approval.id == approval_id))
        .count();
    assert_eq!(resolved_count, 1);

    daemon.shutdown().await.unwrap();
}
