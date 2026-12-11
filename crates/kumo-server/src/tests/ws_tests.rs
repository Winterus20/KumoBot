use super::*;
use tokio::net::TcpListener;

// ---------------------------------------------------------------
// WebSocket: ephemeral sentinel + live transport
// ---------------------------------------------------------------

pub(super) struct TestServer {
    pub(super) addr: SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub(super) async fn spawn_server(state: AppState) -> TestServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(serve_with_shutdown(listener, state, async move {
        let _ = rx.await;
    }));
    TestServer {
        addr,
        shutdown: Some(tx),
        task: Some(task),
    }
}

pub(super) struct RawWsClient {
    stream: TcpStream,
    buf: Vec<u8>,
    pub(super) accepted_status: String,
}

impl RawWsClient {
    pub(super) async fn connect(addr: SocketAddr, path: &str) -> Self {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let handshake = format!(
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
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
        let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let accepted_status = head.lines().next().unwrap_or_default().to_string();
        let leftover = buf.split_off(header_end);
        Self {
            stream,
            buf: leftover,
            accepted_status,
        }
    }

    async fn read_exact_buffered(&mut self, needed: usize) -> Option<()> {
        let mut tmp = [0u8; 4096];
        while self.buf.len() < needed {
            match self.stream.read(&mut tmp).await {
                Ok(0) => return None,
                Ok(n) => self.buf.extend_from_slice(&tmp[..n]),
                Err(_) => return None,
            }
        }
        Some(())
    }

    /// Reads one complete text frame, or `None` if `timeout` elapses first.
    /// A timeout never corrupts the buffer: only fully received frames are drained.
    async fn try_next_text_frame(&mut self, timeout: std::time::Duration) -> Option<String> {
        tokio::time::timeout(timeout, async {
            loop {
                self.read_exact_buffered(2).await?;
                let opcode = self.buf[0] & 0x0f;
                let masked = (self.buf[1] & 0x80) != 0;
                let len_byte = (self.buf[1] & 0x7f) as usize;
                let mut offset = 2;
                let payload_len = if len_byte < 126 {
                    len_byte
                } else if len_byte == 126 {
                    self.read_exact_buffered(4).await?;
                    offset = 4;
                    u16::from_be_bytes([self.buf[2], self.buf[3]]) as usize
                } else {
                    self.read_exact_buffered(10).await?;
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
                let mask_len = if masked { 4 } else { 0 };
                self.read_exact_buffered(offset + mask_len + payload_len)
                    .await?;
                let mut frame: Vec<u8> =
                    self.buf.drain(..offset + mask_len + payload_len).collect();
                if masked {
                    let mask = [
                        frame[offset],
                        frame[offset + 1],
                        frame[offset + 2],
                        frame[offset + 3],
                    ];
                    for (i, b) in frame[offset + mask_len..].iter_mut().enumerate() {
                        *b ^= mask[i % 4];
                    }
                }
                match opcode {
                    1 => {
                        return Some(
                            String::from_utf8(frame[offset + mask_len..].to_vec()).unwrap(),
                        )
                    }
                    8 => panic!("WebSocket closed unexpectedly"),
                    _ => continue,
                }
            }
        })
        .await
        .ok()
        .flatten()
    }

    async fn try_frame_containing(
        &mut self,
        needle: &str,
        per_read_timeout: std::time::Duration,
    ) -> Option<String> {
        loop {
            let frame = self.try_next_text_frame(per_read_timeout).await?;
            if frame.contains(needle) {
                return Some(frame);
            }
        }
    }
}

/// Re-broadcasts `ev` until `client` sees a frame containing `needle`.
///
/// Broadcast delivery is not queued for subscribers that have not attached
/// yet, so the test would otherwise race the spawned `on_upgrade` callback.
/// Re-sending is safe: persisted ids are deduped by the cursor, and ephemeral
/// frames are idempotent for this assertion.
async fn broadcast_until_seen(
    state: &AppState,
    client: &mut RawWsClient,
    ev: &EventEnvelope,
    needle: &str,
    budget: std::time::Duration,
) -> String {
    let deadline = tokio::time::Instant::now() + budget;
    loop {
        let _ = state.event_tx.send(ev.clone());
        if let Some(frame) = client
            .try_frame_containing(needle, std::time::Duration::from_millis(150))
            .await
        {
            return frame;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for WS frame containing {needle}"
        );
    }
}

fn text_delta(turn_id: &str, delta: &str) -> EventKind {
    EventKind::TextDelta {
        turn_id: turn_id.to_string(),
        delta: delta.to_string(),
    }
}

fn ephemeral(kind: EventKind) -> EventEnvelope {
    EventEnvelope {
        event_id: 0,
        bot_id: Some("sess_ws".into()),
        kind,
        created_at: "2026-01-01T00:00:00Z".into(),
    }
}

#[tokio::test]
async fn ws_forwards_ephemeral_events_then_persisted_events() {
    let h = setup_test_app().await;
    let server = spawn_server(h.state.clone()).await;
    let mut client = RawWsClient::connect(server.addr, "/ws?resume_from=0").await;
    assert!(
        client.accepted_status.starts_with("HTTP/1.1 101"),
        "expected 101, got {}",
        client.accepted_status
    );

    let persisted_before = h.state.db.events_since(0, None).await.unwrap().len();

    // Streaming deltas are live-only: `event_id == 0`, never written to SQLite.
    let frame = broadcast_until_seen(
        &h.state,
        &mut client,
        &ephemeral(text_delta("turn_ephemeral", "streamed-delta")),
        "streamed-delta",
        std::time::Duration::from_secs(5),
    )
    .await;
    assert!(frame.contains("\"event_id\":0"), "ephemeral frame: {frame}");

    // ... and the ephemeral frame must not be persisted or replayed.
    let persisted_after = h.state.db.events_since(0, None).await.unwrap();
    assert_eq!(persisted_after.len(), persisted_before);
    assert!(persisted_after.iter().all(|ev| ev.event_id > 0));

    // A persisted event still reaches the same client, in order, with its real id.
    let persisted = h
        .state
        .db
        .append_event(Some("sess_ws"), &text_delta("turn_1", "persisted-delta"))
        .await
        .unwrap();
    assert!(persisted.event_id >= 1);
    let frame = broadcast_until_seen(
        &h.state,
        &mut client,
        &persisted,
        "persisted-delta",
        std::time::Duration::from_secs(5),
    )
    .await;
    assert!(
        frame.contains(&format!("\"event_id\":{}", persisted.event_id)),
        "persisted frame: {frame}"
    );
}

#[tokio::test]
async fn ws_resume_cursor_ignores_ephemeral_events_and_catches_up() {
    let h = setup_test_app().await;

    // Persisted before the client attaches so it is delivered by the SQLite replay path.
    let replayed = h
        .state
        .db
        .append_event(None, &text_delta("turn_a", "before-reconnect"))
        .await
        .unwrap();

    let server = spawn_server(h.state.clone()).await;
    let mut client = RawWsClient::connect(
        server.addr,
        &format!("/ws?resume_from={}", replayed.event_id),
    )
    .await;

    // An ephemeral frame arriving right after the replay must not move the cursor.
    let frame = broadcast_until_seen(
        &h.state,
        &mut client,
        &ephemeral(text_delta("turn_b", "live-only")),
        "live-only",
        std::time::Duration::from_secs(5),
    )
    .await;
    assert!(frame.contains("\"event_id\":0"));

    // Next persisted event must still be delivered (cursor was not advanced past it).
    let next = h
        .state
        .db
        .append_event(None, &text_delta("turn_c", "after-reconnect"))
        .await
        .unwrap();
    assert_eq!(next.event_id, replayed.event_id + 1);
    let frame = broadcast_until_seen(
        &h.state,
        &mut client,
        &next,
        "after-reconnect",
        std::time::Duration::from_secs(5),
    )
    .await;
    assert!(frame.contains(&format!("\"event_id\":{}", next.event_id)));
    // The already-delivered replay event must not be sent again.
    assert!(!frame.contains("before-reconnect"));
}

#[tokio::test]
async fn ws_connection_outlives_api_request_timeout() {
    let h = setup_test_app_with_limits(
        ServerLimits {
            // Aggressively short: any layer wrapping the upgrade would kill it.
            request_timeout: std::time::Duration::from_millis(100),
            ..ServerLimits::default()
        },
    )
    .await;
    let server = spawn_server(h.state.clone()).await;
    let mut client = RawWsClient::connect(server.addr, "/ws").await;
    assert!(client.accepted_status.starts_with("HTTP/1.1 101"));

    tokio::time::sleep(std::time::Duration::from_millis(400)).await;

    let ev = h
        .state
        .db
        .append_event(None, &text_delta("turn_after_timeout", "still-alive"))
        .await
        .unwrap();
    let frame = broadcast_until_seen(
        &h.state,
        &mut client,
        &ev,
        "still-alive",
        std::time::Duration::from_secs(5),
    )
    .await;
    assert!(frame.contains("\"turn_id\":\"turn_after_timeout\""));
}
