use std::path::PathBuf;
use std::sync::Arc;

use kumo_proto::{EventKind, MessageRole, PluginStatus};
use kumo_provider::{MockProvider, MockTurn};

use super::*;

#[tokio::test]
async fn scenario_e_usage_meter_rides_the_message_tail_without_touching_the_system_prompt() {
    let dir = TempDirGuard::new("scenario_e");
    let daemon = boot_e2e_daemon(&dir, dir.plugins_dir(), true).await;

    let mock = Arc::new(MockProvider::from_turns(vec![
        MockTurn::text("First metered reply."),
        MockTurn::text("Second metered reply."),
    ]));
    let primary = ensure_primary_bot(&daemon).await;
    daemon
        .state
        .agent_loop
        .register_provider(&primary.id, mock.clone());
    let bot_id = primary.id.clone();

    for content in ["First request", "Second request"] {
        let (status, msg_resp) = http_request(
            daemon.addr,
            "POST",
            &format!("/api/bots/{bot_id}/messages"),
            Some(&format!("{{\"content\":\"{content}\"}}")),
        )
        .await;
        assert_eq!(status, 200);
        let turn_id = extract_json_string(&msg_resp, "turn_id").unwrap();
        let ev = wait_for_turn_event(&daemon, &bot_id, &turn_id).await;
        assert!(matches!(ev.kind, EventKind::TurnCompleted { .. }));
    }

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);

    // The fixed system prompt is byte-identical: the meter never touches the cache prefix.
    assert_eq!(recorded[0].system_prompt, primary.system_prompt);
    assert_eq!(recorded[1].system_prompt, recorded[0].system_prompt);
    assert!(!recorded[1].system_prompt.contains("usage_meter"));

    // The second request's tail is the advisory meter for the first turn's spend.
    let tail = recorded[1].messages.last().expect("tail message");
    assert_eq!(tail.role, MessageRole::System);
    assert!(tail
        .content
        .starts_with("<system-update type=\"usage_meter\">"));
    assert!(tail
        .content
        .contains("turn: calls=1 in=10 cache_read=0 cache_write=0 out=20 est_cost=$0.0000"));
    assert!(tail
        .content
        .contains("bot: calls=1 in=10 cache_read=0 cache_write=0 out=20 est_cost=$0.0000"));
    assert!(tail.content.contains(
        "note: advisory only - do not finish early or shrink scope because of this meter."
    ));
    assert!(tail.content.ends_with("</system-update>"));
    assert_eq!(recorded[1].tools.len(), recorded[0].tools.len());

    // Telemetry exposes the priced totals plus the new truthfulness counters.
    let (status, tel_json) = http_request(daemon.addr, "GET", "/api/telemetry", None).await;
    assert_eq!(status, 200);
    assert!(tel_json.contains("\"cost_unknown_records\":0"));
    assert!(tel_json.contains("\"estimated_usage_records\":0"));
    assert!(tel_json.contains("\"quota\":null"));
    assert!(tel_json.contains("\"total_prompt_tokens\":20"));

    // The meter is never persisted as a message, so a reload of the bot chat sees only chat.
    let (status, msgs_json) = http_request(
        daemon.addr,
        "GET",
        &format!("/api/bots/{bot_id}/messages"),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert!(!msgs_json.contains("usage_meter"));

    daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn builtin_sample_status_panel_loads_in_kumod_without_telegram() {
    let dir = TempDirGuard::new("builtin_plugins");
    let repo_plugins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let daemon = boot_e2e_daemon(&dir, repo_plugins, true).await;

    let plugins = daemon.state.plugin_manager.list_plugins().await;
    assert!(
        !plugins.iter().any(|p| p.id == "channel-telegram"),
        "channel-telegram was deleted and must not load, got: {plugins:?}"
    );
    assert!(
        plugins
            .iter()
            .any(|p| p.id == "sample-status-panel" && p.status == PluginStatus::Active),
        "sample-status-panel must load as Active, got: {plugins:?}"
    );

    let (status, plugins_json) = http_request(daemon.addr, "GET", "/api/plugins", None).await;
    assert_eq!(status, 200);
    assert!(!plugins_json.contains("\"id\":\"channel-telegram\""));
    assert!(plugins_json.contains("\"id\":\"sample-status-panel\""));

    let (status, panels_json) = http_request(daemon.addr, "GET", "/api/ui/panels", None).await;
    assert_eq!(status, 200);
    assert!(panels_json.contains("\"id\":\"sample-status\""));
    assert!(panels_json.contains("\"type\":\"card\""));

    let (status, action_json) = http_request(
        daemon.addr,
        "POST",
        "/api/ui/panels/sample-status/action",
        Some("{\"panel_id\":\"sample-status\",\"action_id\":\"increment\",\"payload\":{}}"),
    )
    .await;
    assert_eq!(status, 200);
    assert!(action_json.contains("\"ok\":true"));
    assert!(action_json.contains("\"value\":\"1\""));

    daemon.shutdown().await.unwrap();
}
