use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kumo_proto::{
    BotProfile, BotRole, ComputerConfig, ComputerPermissionLevel, CreateBotRequest, EventEnvelope,
    EventKind, ProviderKind,
};
use kumo_provider::{MockTurn, ProviderStreamChunk, ProviderUsage};
use kumod::{start_daemon, DaemonOptions, RunningDaemon};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

mod scenarios_a_b;
mod scenarios_c_d;
mod scenarios_e;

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
            // The approval-sync scenario drives `shell_exec`, which only asks
            // at `AskAll`/`Automatic`; the shipped default is `Open` (ask
            // nothing, audit everything), so a bare bot would never raise
            // `approval_requested` and the scenario would wait forever.
            computer: Some(ComputerConfig {
                permission_level: ComputerPermissionLevel::AskAll,
                ..ComputerConfig::default()
            }),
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
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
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
    let (head, body_part) = raw_str.split_once("\r\n\r\n").expect("valid HTTP response");

    let status_line = head.lines().next().expect("HTTP status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("HTTP status code")
        .parse()
        .expect("numeric status code");

    let is_chunked = head.lines().any(|l| {
        l.to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
    });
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
        rest = after_len[len..]
            .strip_prefix("\r\n")
            .unwrap_or(&after_len[len..]);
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
                let mut frame: Vec<u8> = self
                    .buf
                    .drain(..offset + mask_offset + payload_len)
                    .collect();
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

async fn wait_for_turn_event(daemon: &RunningDaemon, bot_id: &str, turn_id: &str) -> EventEnvelope {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let events = daemon.state.db.events_since(0, None).await.unwrap();
        for ev in events {
            if ev.bot_id.as_deref() != Some(bot_id) {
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
