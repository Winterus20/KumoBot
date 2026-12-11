    use super::*;
    use crate::cursor::InMemoryCursorStore;
    use futures_util::SinkExt;
    use std::sync::Arc;
    use tokio_tungstenite::tungstenite::Message;
    use std::time::Duration;
    use tokio::net::TcpListener;

    fn envelope_json(event_id: i64, delta: &str) -> String {
        // Built with json! so no manual brace escaping can drift.
        serde_json::json!({
            "event_id": event_id,
            "bot_id": "bot-1",
            "kind": {
                "type": "text_delta",
                "data": {"turn_id": "t1", "delta": delta},
            },
            "created_at": "2026-01-01T00:00:00Z",
        })
        .to_string()
    }

    #[test]
    fn backoff_curve_is_1s_doubling_to_30s_cap() {
        let expected_secs = [1u64, 2, 4, 8, 16, 30, 30, 30];
        for (index, secs) in expected_secs.iter().enumerate() {
            let attempt = index as u32 + 1;
            assert_eq!(
                backoff_base_delay(attempt),
                Duration::from_secs(*secs),
                "attempt {attempt}"
            );
        }
        assert_eq!(backoff_base_delay(0), Duration::from_secs(1));
        assert_eq!(backoff_base_delay(u32::MAX), Duration::from_secs(30));
    }

    #[test]
    fn backoff_delay_adds_jitter_on_top_of_base() {
        assert_eq!(
            backoff_delay(1, Duration::from_millis(399)),
            Duration::from_millis(1399)
        );
        assert_eq!(
            backoff_delay(9, Duration::from_millis(1)),
            Duration::from_secs(30) + Duration::from_millis(1)
        );
    }

    #[test]
    fn parse_single_envelope_frame() {
        let outcome = parse_ws_frame(&envelope_json(7, "hi"));
        assert_eq!(outcome.malformed, 0);
        assert_eq!(outcome.events.len(), 1);
        assert_eq!(outcome.events[0].event_id, 7);
    }

    #[test]
    fn parse_array_frame_fans_out() {
        let text = format!("[{},{}]", envelope_json(1, "a"), envelope_json(2, "b"));
        let outcome = parse_ws_frame(&text);
        assert_eq!(outcome.malformed, 0);
        assert_eq!(outcome.events.len(), 2);
        assert_eq!(outcome.events[1].event_id, 2);
    }

    #[test]
    fn parse_garbage_frame_counts_one_malformed() {
        let outcome = parse_ws_frame("this is not json {");
        assert!(outcome.events.is_empty());
        assert_eq!(outcome.malformed, 1);
        let outcome = parse_ws_frame("42");
        assert_eq!(outcome.malformed, 1);
    }

    #[test]
    fn parse_array_with_one_bad_element_keeps_good_and_counts_bad() {
        let text = format!("[{},{{\"nope\":true}}]", envelope_json(3, "x"));
        let outcome = parse_ws_frame(&text);
        assert_eq!(outcome.events.len(), 1);
        assert_eq!(outcome.events[0].event_id, 3);
        assert_eq!(outcome.malformed, 1);
    }

    #[test]
    fn parse_object_missing_fields_counts_malformed() {
        let outcome = parse_ws_frame(r#"{"event_id":1}"#);
        assert!(outcome.events.is_empty());
        assert_eq!(outcome.malformed, 1);
    }

    #[tokio::test]
    async fn mock_ws_stream_advances_cursor_and_counts_malformed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://127.0.0.1:{port}");

        let server_handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            // Persisted envelope, garbage frame, ephemeral delta (id 0),
            // then a batched array frame.
            socket
                .send(Message::Text(envelope_json(41, "a").into()))
                .await
                .unwrap();
            socket
                .send(Message::Text("garbage{".to_string().into()))
                .await
                .unwrap();
            socket
                .send(Message::Text(envelope_json(0, "streaming").into()))
                .await
                .unwrap();
            let batch = format!("[{}]", envelope_json(42, "b"));
            socket.send(Message::Text(batch.into())).await.unwrap();
            tokio::time::sleep(Duration::from_millis(150)).await;
        });

        let store = Arc::new(InMemoryCursorStore::new());
        let client = KumoWsClient::new(&base_url, Arc::clone(&store) as Arc<dyn CursorStore>);
        let mut events = client.take_events().unwrap();
        client.start();

        let mut received_ids = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while received_ids.len() < 3 {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let envelope = tokio::time::timeout(remaining, events.recv())
                .await
                .expect("timed out waiting for ws envelopes")
                .expect("events channel closed");
            received_ids.push(envelope.event_id);
        }
        assert_eq!(received_ids, vec![41, 0, 42]);

        // Cursor persisted at the last persisted id; ephemeral 0 never moved it.
        assert_eq!(client.cursor(), 42);
        assert_eq!(store.load(&base_url), 42);
        assert_eq!(client.malformed_count(), 1);
        assert_eq!(client.status().0, WsStatus::Connected);

        client.stop();
        client.shutdown().await;
        let _ = server_handle.await;
    }

    #[tokio::test]
    async fn mock_ws_resume_cursor_sent_on_connect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://127.0.0.1:{port}");

        let (request_tx, request_rx) = tokio::sync::oneshot::channel::<String>();
        let server_handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            // Peek (without consuming) at the HTTP upgrade request so the
            // handshake below still sees the full request on the stream.
            let mut peek_buf = [0u8; 4096];
            let mut request_text = String::new();
            for _ in 0..50 {
                match stream.peek(&mut peek_buf).await {
                    Ok(n) => {
                        request_text = String::from_utf8_lossy(&peek_buf[..n]).to_string();
                        if request_text.contains("\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let _ = request_tx.send(request_text);
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
            let _ = socket.send(Message::Close(None)).await;
        });

        let store = Arc::new(InMemoryCursorStore::new());
        store.save(&base_url, 99);
        let client = KumoWsClient::new(&base_url, Arc::clone(&store) as Arc<dyn CursorStore>);
        client.start();
        let request_text = tokio::time::timeout(Duration::from_secs(5), request_rx)
            .await
            .expect("timed out waiting for the ws handshake")
            .unwrap();
        let request_line = request_text.lines().next().unwrap_or_default();
        assert!(
            request_line.contains("/ws?resume_from=99"),
            "handshake must resume from the persisted cursor, got: {request_line}"
        );
        assert_eq!(client.cursor(), 99);
        client.shutdown().await;
        let _ = server_handle.await;
    }
