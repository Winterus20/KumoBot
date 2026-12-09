use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kumo_provider::{MockProvider, MockTurn, ProviderStreamChunk, ProviderUsage};
use kumo_proto::{
    ApprovalKind, ApprovalStatus, BotProfile, BotRole, CreateBotRequest, EventEnvelope,
    EventKind, MessageRole, PluginStatus, ProviderKind,
};
use kumod::{DaemonOptions, RunningDaemon, start_daemon};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kumod_e2e_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(path.join("data")).unwrap();
        std::fs::create_dir_all(path.join("plugins")).unwrap();
        Self { path }
    }

    fn data_dir(&self) -> PathBuf {
        self.path.join("data")
    }

    fn plugins_dir(&self) -> PathBuf {
        self.path.join("plugins")
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

async fn boot_e2e_daemon(
    dir: &TempDirGuard,
    plugins_dir: PathBuf,
    auto_approve: bool,
) -> RunningDaemon {
    start_daemon(DaemonOptions {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir: dir.data_dir(),
        plugins_dir,
        ui_dist: None,
        workspace_dir: dir.path.clone(),
        auto_approve_builtin_plugins: auto_approve,
        master_key: Some("e2e-test-master-key".to_string()),
        ..DaemonOptions::default()
    })
    .await
    .expect("start_daemon")
}

async fn ensure_primary_bot(daemon: &RunningDaemon) -> BotProfile {
    if let Some(primary) = daemon.state.bot_manager.get_primary_bot().await.unwrap() {
        return primary;
    }
    daemon
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            name: "Kumo Prime".to_string(),
            role: Some(BotRole::Primary),
            provider: ProviderKind::OpenAiCompat,
            // `:free` keeps the usage-meter cost at a verified $0 in scenario E.
            model: "test-v1:free".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: "You are Kumo Prime, the primary assistant.".to_string(),
            is_primary: Some(true),
            enabled_plugins: Some(Vec::new()),
            max_delegation_depth: Some(3),
            appearance: None,
        })
        .await
        .unwrap()
}

async fn http_request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect HTTP");
    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n"
    );
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    if !payload.is_empty() {
        stream.write_all(payload.as_bytes()).await.unwrap();
    }
    stream.flush().await.unwrap();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let raw_str = String::from_utf8_lossy(&raw);
    let (head, body_part) = raw_str
        .split_once("\r\n\r\n")
        .expect("valid HTTP response");

    let status_line = head.lines().next().expect("HTTP status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("HTTP status code")
        .parse()
        .expect("numeric status code");

    let is_chunked = head
        .lines()
        .any(|l| l.to_ascii_lowercase().contains("transfer-encoding: chunked"));
    let decoded_body = if is_chunked {
        decode_chunked_body(body_part)
    } else {
        body_part.to_string()
    };

    (status, decoded_body)
}

fn decode_chunked_body(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some((len_line, after_len)) = rest.split_once("\r\n") {
        let len_hex = len_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(len_hex, 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        if after_len.len() < len {
            out.push_str(after_len);
            break;
        }
        out.push_str(&after_len[..len]);
        rest = after_len[len..].strip_prefix("\r\n").unwrap_or(&after_len[len..]);
    }
    out
}

struct WsTestClient {
    stream: TcpStream,
    buf: Vec<u8>,
}

impl WsTestClient {
    async fn connect(addr: SocketAddr, path: &str) -> Self {
        let mut stream = TcpStream::connect(addr).await.expect("connect WS");
        let handshake = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(handshake.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();

        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        let header_end = loop {
            let n = stream.read(&mut tmp).await.unwrap();
            assert!(n > 0, "EOF before WebSocket handshake completed");
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let header_str = String::from_utf8_lossy(&buf[..header_end]);
        assert!(
            header_str.starts_with("HTTP/1.1 101"),
            "expected 101 Switching Protocols, got: {header_str}"
        );
        let leftover = buf.split_off(header_end);
        Self {
            stream,
            buf: leftover,
        }
    }

    async fn read_exact_buffered(&mut self, needed: usize) {
        let mut tmp = [0u8; 4096];
        while self.buf.len() < needed {
            let n = self.stream.read(&mut tmp).await.expect("read WS bytes");
            assert!(n > 0, "unexpected EOF on WebSocket stream");
            self.buf.extend_from_slice(&tmp[..n]);
        }
    }

    async fn next_text_frame(&mut self, timeout: Duration) -> String {
        tokio::time::timeout(timeout, async {
            loop {
                self.read_exact_buffered(2).await;
                let opcode = self.buf[0] & 0x0f;
                let masked = (self.buf[1] & 0x80) != 0;
                let len_byte = (self.buf[1] & 0x7f) as usize;
                let mut offset = 2;

                let payload_len = if len_byte < 126 {
                    len_byte
                } else if len_byte == 126 {
                    self.read_exact_buffered(4).await;
                    offset = 4;
                    u16::from_be_bytes([self.buf[2], self.buf[3]]) as usize
                } else {
                    self.read_exact_buffered(10).await;
                    offset = 10;
                    u64::from_be_bytes([
                        self.buf[2],
                        self.buf[3],
                        self.buf[4],
                        self.buf[5],
                        self.buf[6],
                        self.buf[7],
                        self.buf[8],
                        self.buf[9],
                    ]) as usize
                };

                let mask_offset = if masked { 4 } else { 0 };
                self.read_exact_buffered(offset + mask_offset + payload_len)
                    .await;
                let mut frame: Vec<u8> =
                    self.buf.drain(..offset + mask_offset + payload_len).collect();
                let mask = if masked {
                    Some([
                        frame[offset],
                        frame[offset + 1],
                        frame[offset + 2],
                        frame[offset + 3],
                    ])
                } else {
                    None
                };
                let payload = &mut frame[offset + mask_offset..];
                if let Some(mask) = mask {
                    for (i, b) in payload.iter_mut().enumerate() {
                        *b ^= mask[i % 4];
                    }
                }

                match opcode {
                    1 => return String::from_utf8(payload.to_vec()).expect("UTF-8 WS frame"),
                    9 => {
                        // Ping -> ignore or continue
                        continue;
                    }
                    8 => panic!("WebSocket closed unexpectedly"),
                    _ => continue,
                }
            }
        })
        .await
        .expect("timed out waiting for WebSocket text frame")
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = json.find(&needle)? + needle.len();
    let rest = &json[start..];
    let mut escaped = false;
    let mut out = String::new();
    for ch in rest.chars() {
        if escaped {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

async fn wait_for_turn_event(
    daemon: &RunningDaemon,
    session_id: &str,
    turn_id: &str,
) -> EventEnvelope {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let events = daemon.state.db.events_since(0, None).await.unwrap();
        for ev in events {
            if ev.session_id.as_deref() != Some(session_id) {
                continue;
            }
            match &ev.kind {
                EventKind::TurnCompleted { turn_id: tid, .. }
                | EventKind::TurnError { turn_id: tid, .. }
                | EventKind::TurnCancelled { turn_id: tid, .. }
                    if tid == turn_id =>
                {
                    return ev;
                }
                _ => {}
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for turn {turn_id}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn tool_call_turn(call_id: &str, tool_name: &str, args_json: String) -> MockTurn {
    MockTurn {
        chunks: vec![
            ProviderStreamChunk::ToolCallDelta {
                index: 0,
                id: Some(call_id.to_string()),
                name: Some(tool_name.to_string()),
                arguments_delta: args_json,
            },
            ProviderStreamChunk::Usage(ProviderUsage {
                prompt_tokens: 15,
                completion_tokens: 10,
                cached_tokens: 0,
                cache_creation_tokens: 0,
            }),
            ProviderStreamChunk::Done {
                stop_reason: Some("tool_use".to_string()),
            },
        ],
        error: None,
    }
}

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
    daemon.state.agent_loop.register_provider(&primary.id, mock.clone());
    let (status, sess_json) = http_request(
        daemon.addr,
        "POST",
        "/api/sessions",
        Some(&format!(
            "{{\"bot_id\":\"{}\",\"title\":\"Scenario A\"}}",
            primary.id
        )),
    )
    .await;
    assert_eq!(status, 201);
    let session_id = extract_json_string(&sess_json, "id").unwrap();

    // Turn 1: assistant calls `create_luau_plugin` -> stages plugin as pending_approval
    let (status, msg_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/sessions/{session_id}/messages"),
        Some("{\"content\":\"Add a word-counter Luau plugin with a UI card\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn1_id = extract_json_string(&msg_resp, "turn_id").unwrap();
    let ev1 = wait_for_turn_event(&daemon, &session_id, &turn1_id).await;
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
        &format!("/api/sessions/{session_id}/messages"),
        Some("{\"content\":\"Count words now\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn2_id = extract_json_string(&msg2_resp, "turn_id").unwrap();
    let ev2 = wait_for_turn_event(&daemon, &session_id, &turn2_id).await;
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
        &format!("/api/sessions/{session_id}/messages"),
        Some("{\"content\":\"Count two more words\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn3_id = extract_json_string(&msg3_resp, "turn_id").unwrap();
    let ev3 = wait_for_turn_event(&daemon, &session_id, &turn3_id).await;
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
    let (status, sess_json) = http_request(
        daemon.addr,
        "POST",
        "/api/sessions",
        Some(&format!(
            "{{\"bot_id\":\"{}\",\"title\":\"Scenario B\"}}",
            primary.id
        )),
    )
    .await;
    assert_eq!(status, 201);
    let session_id = extract_json_string(&sess_json, "id").unwrap();

    let mut ws = WsTestClient::connect(daemon.addr, "/ws?resume_from=0").await;

    let (status, msg_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/sessions/{session_id}/messages"),
        Some("{\"content\":\"Run echo check\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn_id = extract_json_string(&msg_resp, "turn_id").unwrap();

    // Wait for `approval_requested` over WebSocket
    let approval_id = loop {
        let frame = ws.next_text_frame(Duration::from_secs(5)).await;
        if frame.contains("\"type\":\"approval_requested\"") {
            break extract_json_string(&frame, "id").expect("approval id in WS frame");
        }
    };

    // Also verify /api/events?since=0 carries approval_requested
    let (status, events_before) = http_request(daemon.addr, "GET", "/api/events?since=0", None).await;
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
            turns.push(MockTurn::text(format!("Synthetic assistant reply for turn {i}.")));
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
    daemon.state.agent_loop.register_provider(&primary.id, mock.clone());
    let (status, sess_json) = http_request(
        daemon.addr,
        "POST",
        "/api/sessions",
        Some(&format!(
            "{{\"bot_id\":\"{}\",\"title\":\"Scenario C\"}}",
            primary.id
        )),
    )
    .await;
    assert_eq!(status, 201);
    let session_id = extract_json_string(&sess_json, "id").unwrap();

    for i in 1..=55 {
        let user_msg = if i == 2 {
            "Remember KUMO_UNIQUE_OMEGA_9472 carefully."
        } else {
            "Continue synthetic conversation."
        };
        let ack = daemon
            .state
            .agent_loop
            .run_turn(&session_id, user_msg)
            .await
            .expect("synthetic turn succeeds");
        assert!(ack.accepted);
    }

    let sess = daemon
        .state
        .db
        .get_session(&session_id)
        .await
        .unwrap()
        .unwrap();
    let summary = sess
        .summary_markdown
        .as_deref()
        .expect("compaction summary must be stored after 55 turns");
    assert!(summary.contains("# Session Summary"));
    assert!(summary.contains("## Goals & Context"));
    assert!(summary.contains("## Key Decisions & Facts"));
    assert!(summary.contains("## Open Threads"));
    assert!(sess.compacted_up_to_msg_id.is_some());

    // Raw messages remain completely intact in SQLite
    let all_msgs = daemon.state.db.list_messages(&session_id).await.unwrap();
    assert!(all_msgs.len() >= 110);
    assert!(
        all_msgs
            .iter()
            .any(|m| m.content_text.contains("KUMO_UNIQUE_OMEGA_9472"))
    );

    // Turn 56: invoke `recall_history` tool via HTTP turn and verify FTS5 retrieval
    let (status, recall_resp) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/sessions/{session_id}/messages"),
        Some("{\"content\":\"What was the unique omega token from turn 2?\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let turn56_id = extract_json_string(&recall_resp, "turn_id").unwrap();
    let ev56 = wait_for_turn_event(&daemon, &session_id, &turn56_id).await;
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
        tool_call_turn("call_mcp_crash", "mcp__mock-tools__crash_now", "{}".to_string()),
        MockTurn::text("Recovered cleanly after MCP crash."),
        MockTurn::text("Worker bot still fully operational."),
    ]));
    let primary = ensure_primary_bot(&daemon).await;
    daemon.state.agent_loop.register_provider(&primary.id, mock.clone());
    let (status, sess_json) = http_request(
        daemon.addr,
        "POST",
        "/api/sessions",
        Some(&format!(
            "{{\"bot_id\":\"{}\",\"title\":\"Scenario D\"}}",
            primary.id
        )),
    )
    .await;
    assert_eq!(status, 201);
    let session_id = extract_json_string(&sess_json, "id").unwrap();

    // Turn 1: healthy MCP call
    let (status, m1) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/sessions/{session_id}/messages"),
        Some("{\"content\":\"Ping MCP\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let t1 = extract_json_string(&m1, "turn_id").unwrap();
    let ev1 = wait_for_turn_event(&daemon, &session_id, &t1).await;
    assert!(matches!(ev1.kind, EventKind::TurnCompleted { .. }));

    // Turn 2: intentional MCP crash (`process.exit(1)`)
    let (status, m2) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/sessions/{session_id}/messages"),
        Some("{\"content\":\"Trigger MCP crash\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let t2 = extract_json_string(&m2, "turn_id").unwrap();
    let ev2 = wait_for_turn_event(&daemon, &session_id, &t2).await;
    assert!(matches!(ev2.kind, EventKind::TurnCompleted { .. }));

    // MCP server marked Error while kumod remains healthy
    let (status, servers_json) = http_request(daemon.addr, "GET", "/api/mcp/servers", None).await;
    assert_eq!(status, 200);
    assert!(servers_json.contains("\"id\":\"mock-tools\""));
    assert!(servers_json.contains("\"status\":\"error\""));

    let (status, health_json) = http_request(daemon.addr, "GET", "/api/health", None).await;
    assert_eq!(status, 200);
    assert!(health_json.contains("\"status\":\"ok\""));

    // Another bot + session keeps operating without interruption
    let (status, worker_json) = http_request(
        daemon.addr,
        "POST",
        "/api/bots",
        Some("{\"name\":\"Resilient Worker\",\"role\":\"worker\",\"provider\":\"open_ai_compat\",\"model\":\"test-v1\",\"system_prompt\":\"Stay resilient.\"}"),
    )
    .await;
    assert_eq!(status, 201);
    let worker_id = extract_json_string(&worker_json, "id").unwrap();
    daemon.state.agent_loop.register_provider(&worker_id, mock.clone());

    let (status, wsess_json) = http_request(
        daemon.addr,
        "POST",
        "/api/sessions",
        Some(&format!(
            "{{\"bot_id\":\"{worker_id}\",\"title\":\"Worker Post-Crash\"}}"
        )),
    )
    .await;
    assert_eq!(status, 201);
    let wsess_id = extract_json_string(&wsess_json, "id").unwrap();

    let (status, m3) = http_request(
        daemon.addr,
        "POST",
        &format!("/api/sessions/{wsess_id}/messages"),
        Some("{\"content\":\"Verify worker continues after MCP crash\"}"),
    )
    .await;
    assert_eq!(status, 200);
    let t3 = extract_json_string(&m3, "turn_id").unwrap();
    let ev3 = wait_for_turn_event(&daemon, &wsess_id, &t3).await;
    assert!(matches!(ev3.kind, EventKind::TurnCompleted { .. }));

    daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn scenario_e_usage_meter_rides_the_message_tail_without_touching_the_system_prompt() {
    let dir = TempDirGuard::new("scenario_e");
    let daemon = boot_e2e_daemon(&dir, dir.plugins_dir(), true).await;

    let mock = Arc::new(MockProvider::from_turns(vec![
        MockTurn::text("First metered reply."),
        MockTurn::text("Second metered reply."),
    ]));
    let primary = ensure_primary_bot(&daemon).await;
    daemon.state.agent_loop.register_provider(&primary.id, mock.clone());
    let (status, sess_json) = http_request(
        daemon.addr,
        "POST",
        "/api/sessions",
        Some(&format!(
            "{{\"bot_id\":\"{}\",\"title\":\"Scenario E\"}}",
            primary.id
        )),
    )
    .await;
    assert_eq!(status, 201);
    let session_id = extract_json_string(&sess_json, "id").unwrap();

    for content in ["First request", "Second request"] {
        let (status, msg_resp) = http_request(
            daemon.addr,
            "POST",
            &format!("/api/sessions/{session_id}/messages"),
            Some(&format!("{{\"content\":\"{content}\"}}")),
        )
        .await;
        assert_eq!(status, 200);
        let turn_id = extract_json_string(&msg_resp, "turn_id").unwrap();
        let ev = wait_for_turn_event(&daemon, &session_id, &turn_id).await;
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
    assert!(tail.content.starts_with("<system-update type=\"usage_meter\">"));
    assert!(tail.content.contains("turn: calls=1 in=10 cache_read=0 cache_write=0 out=20 est_cost=$0.0000"));
    assert!(tail
        .content
        .contains("session: calls=1 in=10 cache_read=0 cache_write=0 out=20 est_cost=$0.0000"));
    assert!(tail
        .content
        .contains("note: advisory only - do not finish early or shrink scope because of this meter."));
    assert!(tail.content.ends_with("</system-update>"));
    assert_eq!(recorded[1].tools.len(), recorded[0].tools.len());

    // Telemetry exposes the priced totals plus the new truthfulness counters.
    let (status, tel_json) = http_request(daemon.addr, "GET", "/api/telemetry", None).await;
    assert_eq!(status, 200);
    assert!(tel_json.contains("\"cost_unknown_records\":0"));
    assert!(tel_json.contains("\"estimated_usage_records\":0"));
    assert!(tel_json.contains("\"quota\":null"));
    assert!(tel_json.contains("\"total_prompt_tokens\":20"));

    // The meter is never persisted as a message, so a reload of the session sees only chat.
    let (status, msgs_json) = http_request(
        daemon.addr,
        "GET",
        &format!("/api/sessions/{session_id}/messages"),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert!(!msgs_json.contains("usage_meter"));

    daemon.shutdown().await.unwrap();
}

#[tokio::test]
async fn builtin_plugins_channel_telegram_and_sample_status_panel_load_in_kumod() {
    let dir = TempDirGuard::new("builtin_plugins");
    let repo_plugins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let daemon = boot_e2e_daemon(&dir, repo_plugins, true).await;

    let plugins = daemon.state.plugin_manager.list_plugins().await;
    assert!(
        plugins
            .iter()
            .any(|p| p.id == "channel-telegram" && p.status == PluginStatus::Active),
        "channel-telegram must load as Active, got: {plugins:?}"
    );
    assert!(
        plugins
            .iter()
            .any(|p| p.id == "sample-status-panel" && p.status == PluginStatus::Active),
        "sample-status-panel must load as Active, got: {plugins:?}"
    );

    let (status, plugins_json) = http_request(daemon.addr, "GET", "/api/plugins", None).await;
    assert_eq!(status, 200);
    assert!(plugins_json.contains("\"id\":\"channel-telegram\""));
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
