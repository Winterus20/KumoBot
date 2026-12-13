use super::*;
use crate::{ProviderErrorClass, StreamAccumulator};
use axum::routing::post;
use axum::Router;
use kumo_proto::ProviderKind;
use serde_json::Value;
use std::time::Duration;

fn request_with_tools() -> ProviderRequest {
    ProviderRequest {
        model: "claude-test".into(),
        system_prompt: "Fixed".into(),
        messages: vec![crate::ChatMessage::user("hi")],
        tools: vec![crate::ChatToolDef {
            name: "fs_read".into(),
            description: "Read a file".into(),
            input_schema: json!({"type": "object"}),
        }],
        ..Default::default()
    }
}

#[test]
fn anthropic_tool_result_carries_image_block() {
    // Faz D §4.3: a tool result with an ephemeral image serializes as a
    // block array (text + base64 image); the text-only shape is the
    // plain string, unchanged.
    let mut req = request_with_tools();
    let image = crate::ToolImageBlock {
        mime: "image/png".into(),
        data_base64: "aW1nLWJ5dGVz".into(),
    };
    req.messages = vec![
        crate::ChatMessage::user("look"),
        crate::ChatMessage::assistant(
            "",
            vec![kumo_proto::ToolCallDto {
                id: "tu_1".into(),
                name: "get_desktop_state".into(),
                arguments: json!({}),
            }],
        ),
        crate::ChatMessage::tool_result_with_images("tu_1", "desktop tree", vec![image]),
    ];
    let body = build_anthropic_request_body(&req);
    let msgs = body["messages"].as_array().unwrap();
    let blocks = msgs.last().unwrap()["content"][0]["content"]
        .as_array()
        .unwrap();
    assert_eq!(blocks.len(), 2, "text + image blocks: {blocks:?}");
    assert_eq!(blocks[0]["type"], "text");
    assert_eq!(blocks[0]["text"], "desktop tree");
    assert_eq!(blocks[1]["type"], "image");
    assert_eq!(blocks[1]["source"]["type"], "base64");
    assert_eq!(blocks[1]["source"]["media_type"], "image/png");
    assert_eq!(blocks[1]["source"]["data"], "aW1nLWJ5dGVz");

    // Vision-less fallback: no images attached -> the string shape.
    req.messages[2] = crate::ChatMessage::tool_result("tu_1", "desktop tree");
    let body = build_anthropic_request_body(&req);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(
        msgs.last().unwrap()["content"][0]["content"],
        "desktop tree",
        "text-only tool_result stays a plain string: {body}"
    );
}

#[test]
fn temperature_is_sent_when_set_on_the_2023_06_01_wire() {
    // The 2023-06-01 pin accepts sampling parameters, so a caller-set
    // temperature must reach the body (HEAD parity). The reverted
    // 2026-10-21 bump rejected it with 400 — when the pin is bumped
    // past that version (live smoke first), this test flips with it.
    // See ANTHROPIC_API_VERSION.
    let mut req = request_with_tools();
    req.temperature = Some(0.5);
    let body = build_anthropic_request_body(&req);
    assert_eq!(body["temperature"], json!(0.5), "body: {body}");
    assert!(body.get("top_p").is_none());
    assert!(body.get("top_k").is_none());
}

/// A breakpoint on the last tool result must reach the wire. This is the case that
/// matters during a tool loop, where the stable prefix ends on a tool result rather
/// than on user text.
#[test]
fn cache_breakpoint_on_tool_result_reaches_the_wire() {
    let mut req = request_with_tools();
    req.messages = vec![
        crate::ChatMessage::user("read it"),
        crate::ChatMessage::assistant(
            "",
            vec![kumo_proto::ToolCallDto {
                id: "call_1".into(),
                name: "fs_read".into(),
                arguments: json!({ "path": "a.txt" }),
            }],
        ),
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::tool_result("call_1", "contents")
        },
    ];

    let body = build_anthropic_request_body(&req);
    let last = body["messages"].as_array().unwrap().last().unwrap();
    let blocks = last["content"].as_array().unwrap();
    assert_eq!(blocks[0]["type"], "tool_result");
    assert_eq!(
        blocks[0]["cache_control"],
        json!({ "type": "ephemeral" }),
        "tool_result breakpoint was dropped: {last}"
    );
}

/// The same for an assistant turn that carries tool calls.
#[test]
fn cache_breakpoint_on_assistant_tool_turn_reaches_the_wire() {
    let mut req = request_with_tools();
    req.messages = vec![
        crate::ChatMessage::user("read it"),
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::assistant(
                "reading",
                vec![kumo_proto::ToolCallDto {
                    id: "call_1".into(),
                    name: "fs_read".into(),
                    arguments: json!({ "path": "a.txt" }),
                }],
            )
        },
    ];

    let body = build_anthropic_request_body(&req);
    let last = body["messages"].as_array().unwrap().last().unwrap();
    let blocks = last["content"].as_array().unwrap();
    assert_eq!(blocks.last().unwrap()["type"], "tool_use");
    assert_eq!(
        blocks.last().unwrap()["cache_control"],
        json!({ "type": "ephemeral" }),
        "assistant tool_use breakpoint was dropped: {last}"
    );
}

/// One `fs_read` tool call, so every breakpoint test speaks the same tool-loop shape.
fn tool_call(id: &str, path: &str) -> kumo_proto::ToolCallDto {
    kumo_proto::ToolCallDto {
        id: id.into(),
        name: "fs_read".into(),
        arguments: json!({ "path": path }),
    }
}

/// Counts `cache_control` keys anywhere in a payload, nested arrays included.
fn cache_marker_count(value: &Value) -> usize {
    match value {
        Value::Object(map) => {
            usize::from(map.contains_key("cache_control"))
                + map.values().map(cache_marker_count).sum::<usize>()
        }
        Value::Array(items) => items.iter().map(cache_marker_count).sum(),
        _ => 0,
    }
}

/// Smallest SSE turn the parser accepts as complete.
const OK_MESSAGES_SSE: &str = concat!(
    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
    "data: {\"type\":\"message_stop\"}\n\n",
);

/// A real `/v1/messages` endpoint that records every posted body before
/// streaming the minimal valid turn back. Assertions then run against the bytes
/// that actually left `stream_chat` rather than a locally rebuilt payload
/// (`stream_chat` uses the same builder, so this pins the whole path).
async fn spawn_capture_server() -> (
    String,
    std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
    tokio::task::JoinHandle<()>,
) {
    use axum::body::Bytes;
    use axum::routing::post;
    use axum::Router;

    let captured: std::sync::Arc<std::sync::Mutex<Vec<Value>>> = Default::default();
    let sink = captured.clone();
    let app = Router::new().route(
        "/v1/messages",
        post(move |body: Bytes| {
            let sink = sink.clone();
            async move {
                let parsed: Value =
                    serde_json::from_slice(&body).expect("the adapter must post JSON");
                sink.lock().expect("capture mutex").push(parsed);
                ([("content-type", "text/event-stream")], OK_MESSAGES_SSE)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/v1"), captured, server_task)
}

/// End-to-end proof of the case that matters during a tool loop: the stable
/// prefix ends on the tool-result batch, so the breakpoint must be on its last
/// block in the JSON that reaches the endpoint.
#[tokio::test]
async fn tool_result_breakpoint_reaches_the_wire_end_to_end() {
    let (base_url, captured, server_task) = spawn_capture_server().await;
    let provider = AnthropicProvider::new("sk-test", Some(base_url));

    let mut req = request_with_tools();
    req.messages = vec![
        crate::ChatMessage::user("read two files"),
        crate::ChatMessage::assistant(
            "",
            vec![tool_call("call_1", "a.txt"), tool_call("call_2", "b.txt")],
        ),
        crate::ChatMessage::tool_result("call_1", "contents of a"),
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::tool_result("call_2", "contents of b")
        },
    ];

    let (tx, _rx) = mpsc::channel(16);
    provider
        .stream_chat(req, tx)
        .await
        .expect("the capture endpoint streams a complete turn");

    let bodies = captured.lock().expect("capture mutex");
    assert_eq!(bodies.len(), 1, "exactly one POST must reach the endpoint");
    let body = &bodies[0];

    // Fixed prefix: system text block and last tool definition.
    assert_eq!(
        body["system"][0]["cache_control"],
        json!({ "type": "ephemeral" }),
        "system breakpoint missing on the wire: {body}"
    );
    let tools = body["tools"].as_array().unwrap();
    assert_eq!(
        tools.last().unwrap()["cache_control"],
        json!({ "type": "ephemeral" }),
        "tool breakpoint missing on the wire: {body}"
    );

    // The two tool results coalesced into one user turn; the marker rides its
    // last block, never the earlier one.
    let msgs = body["messages"].as_array().unwrap();
    let batch = msgs.last().unwrap();
    assert_eq!(batch["role"], "user");
    let blocks = batch["content"].as_array().unwrap();
    assert_eq!(
        blocks.len(),
        2,
        "both tool results must land in one turn: {batch}"
    );
    assert_eq!(blocks[0]["type"], "tool_result");
    assert!(
        blocks[0].get("cache_control").is_none(),
        "only the turn's last block may carry the marker: {batch}"
    );
    assert_eq!(
        blocks[1]["cache_control"],
        json!({ "type": "ephemeral" }),
        "tool_result breakpoint was lost before the wire: {batch}"
    );

    // Three markers: system + tools + message, inside Anthropic's cap of four.
    assert_eq!(cache_marker_count(body), 3, "unexpected marker count: {body}");

    server_task.abort();
}

/// The same proof one iteration earlier, where the stable tail is the assistant
/// turn that asked for the tools.
#[tokio::test]
async fn assistant_tool_use_breakpoint_reaches_the_wire_end_to_end() {
    let (base_url, captured, server_task) = spawn_capture_server().await;
    let provider = AnthropicProvider::new("sk-test", Some(base_url));

    let mut req = request_with_tools();
    req.messages = vec![
        crate::ChatMessage::user("read it"),
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::assistant("", vec![tool_call("call_1", "a.txt")])
        },
    ];

    let (tx, _rx) = mpsc::channel(16);
    provider
        .stream_chat(req, tx)
        .await
        .expect("the capture endpoint streams a complete turn");

    let bodies = captured.lock().expect("capture mutex");
    assert_eq!(bodies.len(), 1);
    let body = &bodies[0];
    let msgs = body["messages"].as_array().unwrap();
    let turn = msgs.last().unwrap();
    assert_eq!(turn["role"], "assistant");
    let blocks = turn["content"].as_array().unwrap();
    assert_eq!(blocks.len(), 1, "empty text is dropped, tool_use remains");
    assert_eq!(blocks.last().unwrap()["type"], "tool_use");
    assert_eq!(
        blocks.last().unwrap()["cache_control"],
        json!({ "type": "ephemeral" }),
        "assistant tool_use breakpoint was lost before the wire: {turn}"
    );
    assert_eq!(cache_marker_count(body), 3, "unexpected marker count: {body}");

    server_task.abort();
}

/// `enable_prompt_cache = false` must leave the payload marker-free on every
/// role the hint can land on.
#[test]
fn prompt_cache_off_emits_no_breakpoint_anywhere() {
    let mut req = request_with_tools();
    req.enable_prompt_cache = false;
    req.messages = vec![
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::user("read it")
        },
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::assistant("", vec![tool_call("call_1", "a.txt")])
        },
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::tool_result("call_1", "contents")
        },
        crate::ChatMessage::system_update("<system-update>roster changed</system-update>"),
    ];

    let body = build_anthropic_request_body(&req);
    assert_eq!(
        cache_marker_count(&body),
        0,
        "cache-off requests must not carry a marker: {body}"
    );
    assert_eq!(
        body["system"],
        json!("Fixed"),
        "cache off keeps the plain string system prefix"
    );
    assert!(body["tools"][0].get("cache_control").is_none());
    assert_eq!(
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m.get("cache_control").is_some())
            .count(),
        0
    );
}

/// The marker belongs to the block that closes the cacheable prefix: a text
/// message that follows a tool batch must not inherit it, and a hint on that
/// text message must not retroactively mark the batch.
#[test]
fn breakpoint_stays_on_the_block_that_closes_the_prefix() {
    let mut req = request_with_tools();

    // Hint on a tool result, plain user text after it.
    req.messages = vec![
        crate::ChatMessage::user("read it"),
        crate::ChatMessage::assistant("", vec![tool_call("call_1", "a.txt")]),
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::tool_result("call_1", "contents")
        },
        crate::ChatMessage::user("next question"),
    ];
    let body = build_anthropic_request_body(&req);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 4);
    assert_eq!(
        msgs[2]["content"][0]["cache_control"],
        json!({ "type": "ephemeral" }),
        "the tool_result batch must keep its marker: {body}"
    );
    assert!(
        msgs[3].get("cache_control").is_none(),
        "trailing user text must not inherit the marker: {body}"
    );
    assert_eq!(msgs[3]["content"], "next question");
    assert_eq!(cache_marker_count(&body), 3, "unexpected marker count: {body}");

    // Hint on the user text instead: the batch stays clean, the text is marked.
    req.messages[2].cache_control = false;
    req.messages[3].cache_control = true;
    let body = build_anthropic_request_body(&req);
    let msgs = body["messages"].as_array().unwrap();
    assert!(
        msgs[2]["content"][0].get("cache_control").is_none(),
        "unhinted tool batch must stay clean: {body}"
    );
    assert_eq!(msgs[3]["content"][0]["type"], "text");
    assert_eq!(
        msgs[3]["content"][0]["cache_control"],
        json!({ "type": "ephemeral" }),
        "user text breakpoint missing: {body}"
    );
    assert_eq!(cache_marker_count(&body), 3, "unexpected marker count: {body}");
}

#[test]
fn tool_choice_none_serializes_to_none_on_the_anthropic_wire() {
    let mut req = request_with_tools();
    req.tool_choice = Some(ToolChoice::None);
    let body = build_anthropic_request_body(&req);
    assert_eq!(body["tool_choice"], json!({ "type": "none" }));
}

#[test]
fn tool_choice_variants_serialize_to_anthropic_shapes() {
    let mut req = request_with_tools();
    for (choice, expected) in [
        (ToolChoice::Auto, json!({"type":"auto"})),
        (ToolChoice::Required, json!({"type":"any"})),
        (
            ToolChoice::Tool {
                name: "fs_read".into(),
            },
            json!({"type":"tool","name":"fs_read"}),
        ),
    ] {
        req.tool_choice = Some(choice);
        let body = build_anthropic_request_body(&req);
        assert_eq!(body["tool_choice"], expected);
    }

    req.tool_choice = None;
    let body = build_anthropic_request_body(&req);
    assert!(body.get("tool_choice").is_none());
}

#[test]
fn stream_without_message_stop_is_reported_as_truncated() {
    let mut parser = AnthropicSseParser::default();
    let mut acc = StreamAccumulator::default();
    let partial = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":7}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"half\"}}\n\n",
        );
    for ev in parser.push_bytes(partial.as_bytes()).unwrap() {
        acc.push(ev);
    }
    for ev in parser.finish().unwrap() {
        acc.push(ev);
    }
    assert!(!parser.saw_done());
    assert_eq!(acc.text, "half", "already-emitted deltas stay valid");
    assert_eq!(acc.usage.prompt_tokens, 7, "real usage survives truncation");

    let err = parser.verify_complete().expect_err("must be truncated");
    assert!(matches!(err, ProviderError::TruncatedStream { .. }));
    assert_eq!(err.class(), ProviderErrorClass::Retryable);
}

#[test]
fn garbage_data_line_is_skipped_and_stream_still_completes() {
    let mut parser = AnthropicSseParser::default();
    let mut acc = StreamAccumulator::default();
    let stream = concat!(
            ": ping\n\n",
            "event: message_start\n",
            "data: {not json}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
    for ev in parser.push_bytes(stream.as_bytes()).unwrap() {
        acc.push(ev);
    }
    for ev in parser.finish().unwrap() {
        acc.push(ev);
    }
    assert_eq!(acc.text, "ok");
    assert!(parser.verify_complete().is_ok());
}

#[test]
fn message_stop_without_trailing_newline_still_completes() {
    let mut parser = AnthropicSseParser::default();
    let mut acc = StreamAccumulator::default();
    for ev in parser
            .push_bytes(
                b"data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
            )
            .unwrap()
        {
            acc.push(ev);
        }
    // EOF immediately after `message_stop` with no final newline.
    for ev in parser
        .push_bytes(b"data: {\"type\":\"message_stop\"}")
        .unwrap()
    {
        acc.push(ev);
    }
    assert!(
        !parser.saw_done(),
        "no newline yet, so the frame is still buffered"
    );
    for ev in parser.finish().unwrap() {
        acc.push(ev);
    }
    assert_eq!(acc.text, "ok");
    assert!(parser.saw_done());
    assert!(parser.verify_complete().is_ok());
}

#[test]
fn multibyte_text_split_across_reads_is_not_corrupted() {
    let stream = concat!(
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"şeker ıığ🎉\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
    let mut parser = AnthropicSseParser::default();
    let mut acc = StreamAccumulator::default();
    // Feed one byte at a time so every multi-byte char is split.
    for b in stream.as_bytes() {
        for ev in parser.push_bytes(std::slice::from_ref(b)).unwrap() {
            acc.push(ev);
        }
    }
    for ev in parser.finish().unwrap() {
        acc.push(ev);
    }
    assert_eq!(acc.text, "şeker ıığ🎉");
    assert!(parser.verify_complete().is_ok());
}

#[test]
fn overloaded_error_frame_is_retryable_not_a_blanket_500() {
    let mut parser = AnthropicSseParser::default();
    let err = parser
            .push_bytes(
                b"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
    assert_eq!(err.class(), ProviderErrorClass::Retryable);
    assert!(err.to_string().contains("Overloaded"));
    assert_eq!(err.status(), None);

    let mut parser = AnthropicSseParser::default();
    let err = parser
            .push_bytes(
                b"data: {\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\"message\":\"slow down\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
    assert_eq!(err.class(), ProviderErrorClass::RateLimited);
}

#[tokio::test]
async fn http_429_with_retry_after_header_is_rate_limited_end_to_end() {
    let app = Router::new().route(
            "/v1/messages",
            post(|| async {
                (
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", "2")],
                    r#"{"type":"error","error":{"type":"rate_limit_error","message":"Number of requests exceeded"}}"#,
                )
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let provider = AnthropicProvider::new("sk-test", Some(format!("http://{addr}/v1")));
    assert_eq!(provider.kind(), ProviderKind::Anthropic);
    let (tx, _rx) = mpsc::channel(8);
    let err = provider
        .stream_chat(request_with_tools(), tx)
        .await
        .expect_err("429 must fail");

    assert_eq!(err.class(), ProviderErrorClass::RateLimited);
    assert_eq!(err.retry_after(), Some(Duration::from_secs(2)));
    assert_eq!(err.status(), Some(429));
    assert!(
        err.to_string().contains("Number of requests exceeded"),
        "message must be preserved, got: {err}"
    );

    server_task.abort();
}

#[tokio::test]
async fn http_400_with_context_length_body_is_context_overflow_end_to_end() {
    let app = Router::new().route(
            "/v1/messages",
            post(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 250000 tokens > 200000 maximum"}}"#,
                )
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let provider = AnthropicProvider::new("sk-test", Some(format!("http://{addr}/v1")));
    let (tx, _rx) = mpsc::channel(8);
    let err = provider
        .stream_chat(request_with_tools(), tx)
        .await
        .expect_err("400 must fail");

    assert_eq!(err.class(), ProviderErrorClass::ContextOverflow);
    assert_eq!(err.status(), Some(400));
    assert_eq!(err.retry_after(), None);

    server_task.abort();
}

#[test]
fn models_page_parses_cursor_and_capability_efforts() {
    let body = json!({
        "data": [
            {
                "id": "claude-opus-5",
                "display_name": "Claude Opus 5",
                "max_input_tokens": 200000,
                "capabilities": {
                    "image_input": false,
                    "thinking": { "types": { "enabled": true } },
                    "effort": {
                        "supported": true,
                        "low": { "supported": true },
                        "medium": { "supported": true },
                        "high": { "supported": true },
                        "xhigh": { "supported": false },
                        "max": { "supported": true }
                    }
                }
            },
            {
                "id": "claude-sonnet-4-5",
                "max_input_tokens": 1000000
            }
        ],
        "has_more": true,
        "last_id": "claude-sonnet-4-5"
    });
    let (models, next) = super::provider::parse_anthropic_models_page(&body);
    assert_eq!(next.as_deref(), Some("claude-sonnet-4-5"));
    assert_eq!(models.len(), 2);

    let opus = &models[0];
    assert_eq!(opus.context_window, Some(200000));
    // Per-level gating: xhigh is unsupported on this model even
    // though max is; the inferred "high" default survives because
    // the payload supports it.
    assert_eq!(opus.supported_efforts, vec!["low", "medium", "high", "max"]);
    assert_eq!(opus.default_effort.as_deref(), Some("high"));
    assert_eq!(opus.supports_vision, Some(false));
    assert!(opus.supports_reasoning);

    // No capabilities block: static inference still applies and
    // vision stays unknown instead of claimed.
    let sonnet = &models[1];
    assert_eq!(sonnet.context_window, Some(1000000));
    assert!(!sonnet.supported_efforts.is_empty());
    assert_eq!(sonnet.supports_vision, None);
}

#[test]
fn models_page_without_has_more_has_no_cursor() {
    let body = json!({
        "data": [{ "id": "claude-haiku-4-5", "max_input_tokens": 200000 }],
        "has_more": false,
        "last_id": "claude-haiku-4-5"
    });
    let (models, next) = super::provider::parse_anthropic_models_page(&body);
    assert_eq!(next, None);
    assert_eq!(models.len(), 1);
}

#[test]
fn cursor_query_values_are_percent_encoded() {
    // m9: a cursor containing `&`/`=` must not reshape the request;
    // RFC 3986 unreserved characters stay literal.
    assert_eq!(percent_encode_query_value("abc-X_Y.z~1"), "abc-X_Y.z~1");
    assert_eq!(percent_encode_query_value("a&b=c d"), "a%26b%3Dc%20d");
    assert_eq!(percent_encode_query_value("é"), "%C3%A9");
}
