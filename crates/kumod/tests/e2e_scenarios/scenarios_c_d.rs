use std::sync::Arc;

use kumo_proto::EventKind;
use kumo_provider::{MockProvider, MockTurn};

use super::*;

#[tokio::test]
async fn scenario_c_compaction_and_fts5_recall() {
    let dir = TempDirGuard::new("scenario_c");
    let daemon = boot_e2e_daemon(&dir, dir.plugins_dir(), true).await;

    let mut turns = Vec::new();
    for i in 1..=55 {
        if i == 2 {
            turns.push(MockTurn::text(
                "Turn 2 recorded critical secretless token KUMO_UNIQUE_OMEGA_9472 for archival recall.",
            ));
        } else {
            turns.push(MockTurn::text(format!(
                "Synthetic assistant reply for turn {i}."
            )));
        }
    }
    turns.push(tool_call_turn(
        "call_recall_1",
        "recall_history",
        "{\"query\":\"KUMO_UNIQUE_OMEGA_9472\",\"limit\":5}".to_string(),
    ));
    turns.push(MockTurn::text(
        "Recalled KUMO_UNIQUE_OMEGA_9472 from SQLite FTS5 history.",
    ));

    let mock = Arc::new(MockProvider::from_turns(turns));
    let primary = ensure_primary_bot(&daemon).await;
    daemon
        .state
        .agent_loop
        .register_provider(&primary.id, mock.clone());
    let bot_id = primary.id.clone();

    for i in 1..=55 {
        let user_msg = if i == 2 {
            "Remember KUMO_UNIQUE_OMEGA_9472 carefully."
        } else {
            "Continue synthetic conversation."
        };
        let ack = daemon
            .state
            .agent_loop
            .run_turn(&bot_id, user_msg)
            .await
            .expect("synthetic turn succeeds");
        assert!(ack.accepted);
    }

    let state = daemon
        .state
        .db
        .get_bot_compaction_state(&bot_id)
        .await
        .unwrap()
        .unwrap();
    let summary = state
        .summary_markdown
        .as_deref()
        .expect("compaction summary must be stored after 55 turns");
    assert!(summary.contains("# Chat Summary"));
    assert!(summary.contains("## Goals & Context"));
    assert!(summary.contains("## Key Decisions & Facts"));
    assert!(summary.contains("## Open Threads"));
    assert!(state.compacted_up_to_message_id.is_some());

    // Raw messages remain completely intact in SQLite
    let all_msgs = daemon.state.db.list_messages(&bot_id).await.unwrap();
    assert!(all_msgs.len() >= 110);
    assert!(all_msgs
        .iter()
        .any(|m| m.content_text.contains("KUMO_UNIQUE_OMEGA_9472")));

    // Turn 56: invoke `recall_history` tool via HTTP turn and verify FTS5 retrieval
    let (status, recall_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{bot_id}/messages"),
        Some("{\"content\":\"What was the unique omega token from turn 2?\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn56_id = extract_json_string(&recall_resp, "turn_id").unwrap();
    let ev56 = wait_for_turn_event(&daemon, &bot_id, &turn56_id).await;
    assert!(matches!(ev56.kind, EventKind::TurnCompleted { .. }));

    let recorded = mock.recorded_requests();
    let last_req = recorded.last().expect("recorded recall follow-up request");
    let saw_recalled_token = last_req
        .messages
        .iter()
        .any(|m| m.content.contains("KUMO_UNIQUE_OMEGA_9472"));
    assert!(
        saw_recalled_token,
        "recall_history FTS5 output must surface turn 2 token back to the LLM"
    );

    daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn scenario_d_mcp_stdio_crash_isolation() {
    let dir = TempDirGuard::new("scenario_d");
    let daemon = boot_e2e_daemon(&dir, dir.plugins_dir(), true).await;

    let mcp_script = r#"
const readline = require("readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.method === "initialize") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: { protocolVersion: "2024-11-05", capabilities: { tools: {} }, serverInfo: { name: "e2e-mcp", version: "0.1.0" } }
    }) + "\n");
  } else if (msg.method === "tools/list") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        tools: [
          { name: "ping", description: "Ping MCP server", inputSchema: { type: "object", properties: { msg: { type: "string" } } } },
          { name: "crash_now", description: "Crash MCP server", inputSchema: { type: "object", properties: {} } }
        ]
      }
    }) + "\n");
  } else if (msg.method === "tools/call") {
    const name = msg.params && msg.params.name;
    const args = (msg.params && msg.params.arguments) || {};
    if (name === "crash_now") {
      process.exit(1);
    }
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: { content: [{ type: "text", text: "pong:" + String(args.msg || "") }], isError: false }
    }) + "\n");
  }
});
"#;

    let mcp_cfg = format!(
        "{{\"id\":\"mock-tools\",\"name\":\"Mock Tools\",\"command\":\"node\",\"args\":[\"-e\",{}],\"env\":{{}},\"enabled\":true}}",
        json_escape(mcp_script)
    );
    let (status, mcp_resp) =
        http_request(daemon.addr, "POST", "/api/mcp/servers", Some(&mcp_cfg)).await;
    assert_eq!(status, 200);
    assert!(mcp_resp.contains("\"status\":\"connected\""));

    let mock = Arc::new(MockProvider::from_turns(vec![
        tool_call_turn(
            "call_mcp_ping",
            "mcp__mock-tools__ping",
            "{\"msg\":\"hello\"}".to_string(),
        ),
        MockTurn::text("MCP ping succeeded."),
        tool_call_turn(
            "call_mcp_crash",
            "mcp__mock-tools__crash_now",
            "{}".to_string(),
        ),
        MockTurn::text("Recovered cleanly after MCP crash."),
        MockTurn::text("Worker bot still fully operational."),
    ]));
    let primary = ensure_primary_bot(&daemon).await;
    daemon
        .state
        .agent_loop
        .register_provider(&primary.id, mock.clone());
    let bot_id = primary.id.clone();

    // Turn 1: healthy MCP call
    let (status, m1) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{bot_id}/messages"),
        Some("{\"content\":\"Ping MCP\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let t1 = extract_json_string(&m1, "turn_id").unwrap();
    let ev1 = wait_for_turn_event(&daemon, &bot_id, &t1).await;
    assert!(matches!(ev1.kind, EventKind::TurnCompleted { .. }));

    // Turn 2: intentional MCP crash (`process.exit(1)`)
    let (status, m2) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{bot_id}/messages"),
        Some("{\"content\":\"Trigger MCP crash\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let t2 = extract_json_string(&m2, "turn_id").unwrap();
    let ev2 = wait_for_turn_event(&daemon, &bot_id, &t2).await;
    assert!(matches!(ev2.kind, EventKind::TurnCompleted { .. }));

    // MCP server marked Error while kumod remains healthy
    let (status, servers_json) = http_request(daemon.addr, "GET", "/api/mcp/servers", None).await;
    assert_eq!(status, 200);
    assert!(servers_json.contains("\"id\":\"mock-tools\""));
    assert!(servers_json.contains("\"status\":\"error\""));

    let (status, health_json) = http_request(daemon.addr, "GET", "/api/health", None).await;
    assert_eq!(status, 200);
    assert!(health_json.contains("\"status\":\"ok\""));

    // Another bot keeps operating without interruption
    let (status, worker_json) = http_request(
        daemon.addr,
        "POST",
        "/api/bots",
        Some("{\"name\":\"Resilient Worker\",\"role\":\"worker\",\"provider\":\"open_ai_compat\",\"model\":\"test-v1\",\"system_prompt\":\"Stay resilient.\"}"),
    )
    .await;
    assert_eq!(status, 201);
    let worker_id = extract_json_string(&worker_json, "id").unwrap();
    daemon
        .state
        .agent_loop
        .register_provider(&worker_id, mock.clone());

    let (status, m3) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/bots/{worker_id}/messages"),
        Some("{\"content\":\"Verify worker continues after MCP crash\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let t3 = extract_json_string(&m3, "turn_id").unwrap();
    let ev3 = wait_for_turn_event(&daemon, &worker_id, &t3).await;
    assert!(matches!(ev3.kind, EventKind::TurnCompleted { .. }));

    daemon.shutdown().await.unwrap();
}
