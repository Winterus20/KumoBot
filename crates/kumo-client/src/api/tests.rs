use super::*;
use kumo_proto::SendMessageRequest;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Serves exactly one canned HTTP response and captures the raw request.
async fn serve_once(
    status_line: &str,
    body: &str,
) -> (String, Arc<Mutex<String>>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured = Arc::new(Mutex::new(String::new()));
    let captured_writer = Arc::clone(&captured);
    let status_line = status_line.to_string();
    let body = body.to_string();
    let handle = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let request = read_http_request(&mut stream).await;
            if let Ok(mut slot) = captured_writer.lock() {
                *slot = request;
            }
            let response = format!(
                    "HTTP/1.1 {status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    (format!("http://127.0.0.1:{port}"), captured, handle)
}

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(header_end) = text.find("\r\n\r\n") {
                    let headers = &text[..header_end];
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let lower = line.to_ascii_lowercase();
                            lower
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if text.len() >= header_end + 4 + content_length {
                        break;
                    }
                }
            }
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

fn request_line(captured: &Arc<Mutex<String>>) -> String {
    captured
        .lock()
        .unwrap()
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn timeout_table_matches_api_ts() {
    assert_eq!(DEFAULT_TIMEOUT, Duration::from_secs(10));
    assert_eq!(HEALTH_TIMEOUT, Duration::from_secs(15));
    assert_eq!(EVENTS_TIMEOUT, Duration::from_secs(30));
    assert_eq!(PROVIDER_MODELS_TIMEOUT, Duration::from_secs(25));
    assert_eq!(PROVIDER_TEST_TIMEOUT, Duration::from_secs(25));
    assert_eq!(PROVIDER_LOGIN_TIMEOUT, Duration::from_secs(120));
    assert_eq!(PROVIDER_INSTALL_TIMEOUT, Duration::from_secs(180));
}

#[tokio::test]
async fn mock_server_list_bots_parses_array() {
    let body = r#"[{"id":"b1","name":"Kumo","role":"primary","provider":"anthropic","model":"m","base_url":null,"provider_config":null,"system_prompt":"s","is_primary":true,"enabled_plugins":[],"max_delegation_depth":3,"appearance":{},"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}]"#;
    let (base, captured, handle) = serve_once("200 OK", body).await;
    let client = KumoApiClient::new(&base);
    let bots = client.list_bots().await.unwrap();
    handle.await.unwrap();
    assert_eq!(request_line(&captured), "GET /api/bots HTTP/1.1");
    assert_eq!(bots.len(), 1);
    assert_eq!(bots[0].id, "b1");
}

#[tokio::test]
async fn mock_server_error_body_maps_to_api_error() {
    let body = r#"{"error":"bot 'nope' not found"}"#;
    let (base, _captured, handle) = serve_once("404 Not Found", body).await;
    let client = KumoApiClient::new(&base);
    let err = client.list_memories("nope").await.unwrap_err();
    handle.await.unwrap();
    match err {
        ClientError::Http(api_err) => {
            assert_eq!(api_err.status, 404);
            // TS falls back Parsed.error ?? Parsed.message ?? text.
            assert_eq!(api_err.message, "bot 'nope' not found");
            assert_eq!(api_err.body_text, body);
        }
        other => panic!("expected Http error, got {other:?}"),
    }
}

#[tokio::test]
async fn mock_server_plain_text_error_kept_verbatim() {
    let (base, _captured, handle) = serve_once("500 Internal Server Error", "boom").await;
    let client = KumoApiClient::new(&base);
    let err = client.get_health().await.unwrap_err();
    handle.await.unwrap();
    match err {
        ClientError::Http(api_err) => {
            assert_eq!(api_err.status, 500);
            assert_eq!(api_err.message, "boom");
        }
        other => panic!("expected Http error, got {other:?}"),
    }
}

#[tokio::test]
async fn mock_server_send_message_encodes_bot_id_in_path() {
    let body = r#"{"bot_id":"bot 1/x","user_message_id":"u1","turn_id":"t1","accepted":true}"#;
    let (base, captured, handle) = serve_once("200 OK", body).await;
    let client = KumoApiClient::new(&base);
    let ack = client
        .send_message(
            "bot 1/x",
            &SendMessageRequest {
                content: "hi".to_string(),
                attachment_ids: Vec::new(),
            },
        )
        .await
        .unwrap();
    handle.await.unwrap();
    assert!(ack.accepted);
    assert_eq!(
        request_line(&captured),
        "POST /api/bots/bot%201%2Fx/messages HTTP/1.1"
    );
}

#[tokio::test]
async fn mock_server_provider_models_query_encoding() {
    let (base, captured, handle) = serve_once("200 OK", "[]").await;
    let client = KumoApiClient::new(&base);
    let query = ProviderModelsQuery {
        provider: ProviderKind::Anthropic,
        acp_preset: None,
        base_url: Some(" https://gw.example/v1 ".to_string()),
        bot_id: Some("  ".to_string()),
        model: None,
    };
    let models = client.list_provider_models(&query).await.unwrap();
    handle.await.unwrap();
    assert!(models.is_empty());
    let line = request_line(&captured);
    assert!(
        line.contains("/api/providers/models?provider=anthropic"),
        "{line}"
    );
    // base_url is trimmed (api.ts) then percent-encoded.
    assert!(
        line.contains("base_url=https%3A%2F%2Fgw.example%2Fv1"),
        "{line}"
    );
    assert!(!line.contains("bot_id="), "{line}");
}

#[tokio::test]
async fn mock_server_delete_vault_key_returns_deleted_flag() {
    let (base, captured, handle) =
        serve_once("200 OK", r#"{"key_name":"my/key","deleted":true}"#).await;
    let client = KumoApiClient::new(&base);
    let resp = client.delete_vault_key("my/key").await.unwrap();
    assert!(resp.deleted);
    assert_eq!(resp.key_name, "my/key");
    handle.await.unwrap();
    assert_eq!(
        request_line(&captured),
        "DELETE /api/vault/keys/my%2Fkey HTTP/1.1"
    );
}

#[tokio::test]
async fn mock_server_rewind_bot_encodes_paths_and_posts_mode() {
    let body = r#"{"bot_id":"bot 1/x","message_id":"msg 2/y","mode":"everything","prompt":"redo","removed_messages":4,"restored_files":2,"deleted_files":1,"workspace_restored":true,"warning":null}"#;
    let (base, captured, handle) = serve_once("200 OK", body).await;
    let client = KumoApiClient::new(&base);
    let resp = client
        .rewind_bot("bot 1/x", "msg 2/y", kumo_proto::RewindMode::Everything)
        .await
        .unwrap();
    handle.await.unwrap();
    assert_eq!(
        request_line(&captured),
        "POST /api/bots/bot%201%2Fx/messages/msg%202%2Fy/rewind HTTP/1.1"
    );
    let raw = captured.lock().unwrap().clone();
    assert!(raw.contains(r#""mode":"everything""#), "{raw}");
    assert_eq!(resp.bot_id, "bot 1/x");
    assert_eq!(resp.message_id, "msg 2/y");
    assert_eq!(resp.mode, kumo_proto::RewindMode::Everything);
    assert_eq!(resp.prompt, "redo");
    assert_eq!(resp.removed_messages, 4);
    assert_eq!(resp.restored_files, 2);
    assert_eq!(resp.deleted_files, 1);
    assert!(resp.workspace_restored);
    assert_eq!(resp.warning, None);
}

#[tokio::test]
async fn mock_server_rewind_bot_maps_conflict_to_api_error() {
    let body = r#"{"error":"bot 'b1' has a running turn; stop it before rewinding"}"#;
    let (base, _captured, handle) = serve_once("409 Conflict", body).await;
    let client = KumoApiClient::new(&base);
    let err = client
        .rewind_bot("b1", "m1", kumo_proto::RewindMode::Conversation)
        .await
        .unwrap_err();
    handle.await.unwrap();
    match err {
        ClientError::Http(api_err) => {
            assert_eq!(api_err.status, 409);
            assert_eq!(
                api_err.message,
                "bot 'b1' has a running turn; stop it before rewinding"
            );
        }
        other => panic!("expected Http error, got {other:?}"),
    }
}

#[tokio::test]
async fn mock_server_rewind_preview_encodes_paths_and_posts_empty_object() {
    let body = r#"{"removed_messages":4,"restored_files":["src/a.rs","src/b.rs"],"deleted_files":["tmp/x.txt"],"workspace_restored":true,"warning":null}"#;
    let (base, captured, handle) = serve_once("200 OK", body).await;
    let client = KumoApiClient::new(&base);
    let resp = client.rewind_preview("bot 1/x", "msg 2/y").await.unwrap();
    handle.await.unwrap();
    assert_eq!(
        request_line(&captured),
        "POST /api/bots/bot%201%2Fx/messages/msg%202%2Fy/rewind/preview HTTP/1.1"
    );
    let raw = captured.lock().unwrap().clone();
    assert!(raw.contains("content-type: application/json"), "{raw}");
    assert!(raw.ends_with("{}"), "{raw}");
    assert_eq!(resp.removed_messages, 4);
    assert_eq!(
        resp.restored_files,
        vec!["src/a.rs".to_string(), "src/b.rs".to_string()]
    );
    assert_eq!(resp.deleted_files, vec!["tmp/x.txt".to_string()]);
    assert!(resp.workspace_restored);
    assert_eq!(resp.warning, None);
}

#[tokio::test]
async fn mock_server_rewind_preview_maps_not_found_to_api_error() {
    let body = r#"{"error":"message 'm1' not found"}"#;
    let (base, _captured, handle) = serve_once("404 Not Found", body).await;
    let client = KumoApiClient::new(&base);
    let err = client.rewind_preview("b1", "m1").await.unwrap_err();
    handle.await.unwrap();
    match err {
        ClientError::Http(api_err) => {
            assert_eq!(api_err.status, 404);
            assert_eq!(api_err.message, "message 'm1' not found");
        }
        other => panic!("expected Http error, got {other:?}"),
    }
}

#[tokio::test]
async fn mock_server_search_messages_maps_a_400_to_api_error() {
    let body = r#"{"error":"search query is too long"}"#;
    let (base, _captured, handle) = serve_once("400 Bad Request", body).await;
    let client = KumoApiClient::new(&base);
    let err = client
        .search_messages("b1", &"x".repeat(300), 20)
        .await
        .unwrap_err();
    handle.await.unwrap();
    match err {
        ClientError::Http(api_err) => {
            assert_eq!(api_err.status, 400);
            assert_eq!(api_err.message, "search query is too long");
        }
        other => panic!("expected Http error, got {other:?}"),
    }
}

#[tokio::test]
async fn mock_server_search_messages_encodes_query_and_limit() {
    let body = r#"[{"id":"m1","bot_id":"bot 1/x","role":"user","content_text":"deploy the alpha-7 build","tool_calls":[],"tool_call_id":null,"token_count":1,"is_pruned":false,"raw_artifact_path":null,"attachments":[],"created_at":"2026-01-01T00:00:00Z"}]"#;
    let (base, captured, handle) = serve_once("200 OK", body).await;
    let client = KumoApiClient::new(&base);
    let hits = client
        .search_messages("bot 1/x", "alpha 7 & more", 50)
        .await
        .unwrap();
    handle.await.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "m1");
    assert_eq!(hits[0].bot_id, "bot 1/x");
    let line = request_line(&captured);
    assert_eq!(
        line,
        "GET /api/bots/bot%201%2Fx/messages/search?q=alpha%207%20%26%20more&limit=50 HTTP/1.1"
    );
}

#[tokio::test]
async fn mock_server_search_messages_skips_blank_query() {
    // A closed port proves the blank query never leaves the client: any
    // request would surface a transport error instead of an empty list.
    let client = KumoApiClient::new("http://127.0.0.1:1");
    let hits = client.search_messages("b1", "   ", 20).await.unwrap();
    assert!(hits.is_empty());
}

#[tokio::test]
async fn mock_server_event_head_reads_the_health_field() {
    let (base, captured, handle) = serve_once("200 OK", r#"{"status":"ok","event_head":42}"#).await;
    let client = KumoApiClient::new(&base);
    let head = client.event_head().await.unwrap();
    handle.await.unwrap();
    assert_eq!(request_line(&captured), "GET /api/health HTTP/1.1");
    assert_eq!(head, Some(42));
}

#[tokio::test]
async fn mock_server_event_head_absent_on_older_daemons() {
    let (base, captured, handle) =
        serve_once("200 OK", r#"{"status":"ok","active_bots":0}"#).await;
    let client = KumoApiClient::new(&base);
    let head = client.event_head().await.unwrap();
    handle.await.unwrap();
    assert_eq!(request_line(&captured), "GET /api/health HTTP/1.1");
    assert_eq!(head, None);
}

#[tokio::test]
async fn mock_server_undecodable_success_body_is_decode_error() {
    let (base, _captured, handle) = serve_once("200 OK", "not-json").await;
    let client = KumoApiClient::new(&base);
    let err = client.list_bots().await.unwrap_err();
    handle.await.unwrap();
    match err {
        ClientError::Decode {
            status, body_text, ..
        } => {
            assert_eq!(status, 200);
            assert_eq!(body_text, "not-json");
        }
        other => panic!("expected Decode error, got {other:?}"),
    }
}
