use super::models::{extract_models_items, is_commandcode_rail};
use super::*;
use crate::{ProviderErrorClass, StreamAccumulator};
use serde_json::json;

fn request_with_tools() -> ProviderRequest {
    ProviderRequest {
        model: "gpt-test".into(),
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
fn extract_pricing_and_capabilities_from_openrouter_shape() {
    let item = json!({
        "id": "x/y",
        "pricing": {"prompt": "0.000003", "completion": "0.000015"},
        "architecture": {"input_modalities": ["text", "image"]},
        "supported_parameters": ["tools", "temperature"]
    });
    let (input, output) = extract_pricing_micro(&item);
    assert_eq!(input, Some(3_000_000));
    assert_eq!(output, Some(15_000_000));
    let (vision, tools, reasoning) = extract_openai_capabilities(&item, &["high".to_string()]);
    assert_eq!(vision, Some(true));
    assert_eq!(tools, Some(true));
    assert!(reasoning);
}

#[test]
fn openai_tool_content_carries_image_url_data_uri() {
    // Faz D §4.3: a tool result with an ephemeral image serializes as a
    // part array (text + image_url data URI); the text-only shape is
    // the plain string, unchanged.
    let mut req = request_with_tools();
    let image = crate::ToolImageBlock {
        mime: "image/png".into(),
        data_base64: "aW1nLWJ5dGVz".into(),
    };
    req.messages = vec![
        crate::ChatMessage::assistant(
            "",
            vec![kumo_proto::ToolCallDto {
                id: "call_1".into(),
                name: "get_desktop_state".into(),
                arguments: json!({}),
            }],
        ),
        crate::ChatMessage::tool_result_with_images("call_1", "desktop tree", vec![image]),
    ];
    let body = build_openai_request_body(&req, true);
    let msgs = body["messages"].as_array().unwrap();
    let tool_msg = msgs
        .iter()
        .find(|m| m["role"] == "tool")
        .expect("tool message present");
    let parts = tool_msg["content"].as_array().unwrap();
    assert_eq!(parts.len(), 2, "text + image parts: {parts:?}");
    assert_eq!(parts[0]["type"], "text");
    assert_eq!(parts[0]["text"], "desktop tree");
    assert_eq!(parts[1]["type"], "image_url");
    assert_eq!(
        parts[1]["image_url"]["url"],
        "data:image/png;base64,aW1nLWJ5dGVz"
    );

    // Vision-less fallback: no images attached -> the string shape.
    req.messages[1] = crate::ChatMessage::tool_result("call_1", "desktop tree");
    let body = build_openai_request_body(&req, true);
    let msgs = body["messages"].as_array().unwrap();
    let tool_msg = msgs.iter().find(|m| m["role"] == "tool").unwrap();
    assert_eq!(tool_msg["content"], "desktop tree", "body: {body}");
}

/// Every object key that names a prompt-cache field — `prompt_cache_key`,
/// `prompt_cache_options`, `prompt_cache_breakpoint`, or the Anthropic spelling
/// `cache_control` — found anywhere in the payload, nested arrays included.
fn explicit_cache_keys(value: &serde_json::Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![value];
    while let Some(node) = stack.pop() {
        match node {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    if key == "cache_control" || key.contains("prompt_cache") {
                        found.push(key.clone());
                    }
                    stack.push(child);
                }
            }
            serde_json::Value::Array(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
    found
}

#[test]
fn openai_compat_body_never_carries_a_cache_control_field() {
    // Decision (not an oversight): this adapter serves rails that cache prompt
    // prefixes implicitly (OpenAI, OpenRouter, TokenHarbor, Ollama, DeepSeek,
    // Cline), and explicit breakpoint fields are newer-model/first-party only
    // — an unknown field is a 400 on strict proxies. The hint is ignored
    // outright: no cache field of any name may reach this wire.
    let mut req = request_with_tools();
    req.messages = vec![
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::user("read it")
        },
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::assistant(
                "",
                vec![kumo_proto::ToolCallDto {
                    id: "call_1".into(),
                    name: "fs_read".into(),
                    arguments: json!({ "path": "a.txt" }),
                }],
            )
        },
        crate::ChatMessage {
            cache_control: true,
            ..crate::ChatMessage::tool_result("call_1", "contents")
        },
    ];

    let body = build_openai_request_body(&req, true);
    let cache_keys = explicit_cache_keys(&body);
    assert!(
        cache_keys.is_empty(),
        "no prompt-cache field may reach this wire, found {cache_keys:?}: {body}"
    );
    assert!(!body.to_string().contains("cache_control"), "body: {body}");
    // The hinted rows still render as the roles the wire expects, unchanged
    // and in order: system prefix, user, assistant tool call, tool result.
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 4, "body: {body}");
    assert_eq!(msgs[0]["role"], "system");
    assert_eq!(msgs[1]["role"], "user");
    assert_eq!(msgs[1]["content"], "read it");
    assert_eq!(msgs[2]["role"], "assistant");
    assert_eq!(
        msgs[2]["tool_calls"].as_array().map(|calls| calls.len()),
        Some(1),
        "body: {body}"
    );
    assert_eq!(msgs[3]["role"], "tool");
    assert_eq!(msgs[3]["tool_call_id"], "call_1");
    assert_eq!(msgs[3]["content"], "contents");
}

#[test]
fn tool_choice_none_serializes_to_none_on_the_openai_wire() {
    let mut req = request_with_tools();
    req.tool_choice = Some(ToolChoice::None);
    let body = build_openai_request_body(&req, true);
    assert_eq!(body["tool_choice"], json!("none"));
}

#[test]
fn tool_choice_variants_serialize_to_openai_shapes() {
    let mut req = request_with_tools();
    for (choice, expected) in [
        (ToolChoice::Auto, json!("auto")),
        (ToolChoice::Required, json!("required")),
        (
            ToolChoice::Tool {
                name: "fs_read".into(),
            },
            json!({"type":"function","function":{"name":"fs_read"}}),
        ),
    ] {
        req.tool_choice = Some(choice);
        let body = build_openai_request_body(&req, true);
        assert_eq!(body["tool_choice"], expected);
    }

    // Absent when None so providers with a strict schema are unaffected.
    req.tool_choice = None;
    let body = build_openai_request_body(&req, true);
    assert!(body.get("tool_choice").is_none());
}

#[test]
fn stream_without_done_sentinel_is_reported_as_truncated() {
    let mut parser = OpenAiSseParser::default();
    let mut acc = StreamAccumulator::default();
    for ev in parser
        .push_bytes(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n")
        .unwrap()
    {
        acc.push(ev);
    }
    // EOF with no `[DONE]`: finish() must not fabricate a Done chunk.
    for ev in parser.finish().unwrap() {
        acc.push(ev);
    }
    assert!(!parser.saw_done());
    assert_eq!(acc.text, "Hel", "already-emitted deltas stay valid");
    assert_eq!(acc.stop_reason, None);

    let err = parser.verify_complete().expect_err("must be truncated");
    assert!(matches!(err, ProviderError::TruncatedStream { .. }));
    assert_eq!(err.class(), ProviderErrorClass::Retryable);
}

#[test]
fn stream_with_done_sentinel_verifies_complete() {
    let mut parser = OpenAiSseParser::default();
    let chunks = parser
            .push_bytes(
                b"data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            )
            .unwrap();
    assert_eq!(chunks.len(), 2);
    assert!(matches!(
        chunks[1],
        ProviderStreamChunk::Done { ref stop_reason } if stop_reason.as_deref() == Some("stop")
    ));
    assert!(parser.saw_done());
    assert!(parser.verify_complete().is_ok());
}

#[test]
fn garbage_data_line_is_skipped_and_stream_still_completes() {
    let mut parser = OpenAiSseParser::default();
    let mut acc = StreamAccumulator::default();
    let stream = concat!(
        ": keepalive\n\n",
        "data: not-json-at-all\n\n",
        "data: {\"unexpected\":true}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"still \"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"fine\"}}]}\n\n",
        "data: [DONE]\n\n",
    );
    for ev in parser.push_bytes(stream.as_bytes()).unwrap() {
        acc.push(ev);
    }
    for ev in parser.finish().unwrap() {
        acc.push(ev);
    }
    assert_eq!(acc.text, "still fine");
    assert!(parser.verify_complete().is_ok());
}

#[test]
fn done_sentinel_without_trailing_newline_still_completes() {
    let mut parser = OpenAiSseParser::default();
    let mut acc = StreamAccumulator::default();
    for ev in parser
        .push_bytes(b"data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n")
        .unwrap()
    {
        acc.push(ev);
    }
    // EOF immediately after `[DONE]` with no final newline.
    for ev in parser.push_bytes(b"data: [DONE]").unwrap() {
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
fn partial_usage_frames_accumulate_field_wise() {
    let mut parser = OpenAiSseParser::default();
    let mut acc = StreamAccumulator::default();
    let stream = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}],\"usage\":{\"prompt_tokens_details\":{\"cached_tokens\":64}}}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":25}}\n\n",
            "data: [DONE]\n\n",
        );
    for ev in parser.push_bytes(stream.as_bytes()).unwrap() {
        acc.push(ev);
    }
    for ev in parser.finish().unwrap() {
        acc.push(ev);
    }
    // The second (final) frame omits cache details; the first frame's value survives.
    assert_eq!(
        acc.usage,
        ProviderUsage {
            prompt_tokens: 100,
            completion_tokens: 25,
            cached_tokens: 64,
            cache_creation_tokens: 0,
        }
    );
}

#[test]
fn multibyte_text_split_across_reads_is_not_corrupted() {
    let stream =
        "data: {\"choices\":[{\"delta\":{\"content\":\"şeker ıığ🎉\"}}]}\n\ndata: [DONE]\n\n";
    let bytes = stream.as_bytes();
    let mut parser = OpenAiSseParser::default();
    let mut acc = StreamAccumulator::default();
    // Feed one byte at a time so every multi-byte char is split.
    for b in bytes {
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
fn in_band_error_frames_keep_their_vendor_class() {
    let mut parser = OpenAiSseParser::default();
    let err = parser
            .push_bytes(
                b"data: {\"error\":{\"message\":\"Rate limit reached\",\"type\":\"requests\",\"code\":\"rate_limit_exceeded\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
    assert_eq!(err.class(), ProviderErrorClass::RateLimited);
    assert!(err.to_string().contains("Rate limit reached"));
    assert_eq!(err.status(), None);

    let mut parser = OpenAiSseParser::default();
    let err = parser
            .push_bytes(
                b"data: {\"error\":{\"message\":\"The server is overloaded\",\"type\":\"server_error\"}}\n\n",
            )
            .expect_err("error frames must fail the turn");
    assert_eq!(err.class(), ProviderErrorClass::Retryable);
}

#[tokio::test]
async fn http_stream_that_closes_early_fails_with_truncated_stream() {
    use axum::routing::post;
    use axum::Router;

    // A well-formed SSE prefix whose socket closes before `data: [DONE]`.
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            (
                [("content-type", "text/event-stream")],
                "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let provider = OpenAiCompatProvider::new("sk-test", Some(format!("http://{addr}/v1")));
    let (tx, mut rx) = mpsc::channel(8);
    let err = provider
        .stream_chat(request_with_tools(), tx)
        .await
        .expect_err("missing [DONE] must fail the turn");
    assert!(matches!(err, ProviderError::TruncatedStream { .. }));
    assert_eq!(err.class(), ProviderErrorClass::Retryable);

    // The deltas that arrived before EOF are still delivered to the consumer.
    let mut acc = StreamAccumulator::default();
    while let Ok(chunk) = rx.try_recv() {
        acc.push(chunk);
    }
    assert_eq!(acc.text, "partial");

    server_task.abort();
}

#[tokio::test]
async fn stalled_stream_errors_out_instead_of_hanging() {
    use axum::routing::post;
    use axum::Router;
    use std::time::Duration;

    // Emit one delta then never finish the body: with `read_timeout` the client
    // must surface an error rather than blocking the turn indefinitely.
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            let first = futures_util::stream::once(async {
                Ok::<_, std::io::Error>(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"tick\"}}]}\n\n",
                )
            });
            let stalled = futures_util::stream::once(std::future::pending::<
                Result<&'static str, std::io::Error>,
            >());
            (
                [("content-type", "text/event-stream")],
                axum::body::Body::from_stream(futures_util::StreamExt::boxed(first.chain(stalled))),
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let client = reqwest::Client::builder()
        .read_timeout(Duration::from_millis(250))
        .build()
        .unwrap();
    let provider =
        OpenAiCompatProvider::new("sk-test", Some(format!("http://{addr}/v1"))).with_client(client);

    let (tx, _rx) = mpsc::channel(8);
    let outcome = tokio::time::timeout(
        Duration::from_secs(15),
        provider.stream_chat(request_with_tools(), tx),
    )
    .await
    .expect("the call must not hang past its read timeout");

    let err = outcome.expect_err("a stalled stream must fail");
    match &err {
        ProviderError::Http(http) => {
            assert!(http.is_timeout(), "expected a timeout error, got {http:?}");
        }
        other => panic!("expected an http timeout error, got {other:?}"),
    }
    assert_eq!(err.class(), ProviderErrorClass::Retryable);

    server_task.abort();
}

#[tokio::test]
async fn http_429_with_retry_after_header_is_rate_limited_end_to_end() {
    use axum::routing::post;
    use axum::Router;
    use std::time::Duration;

    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            (
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", "2")],
                r#"{"error":{"message":"Rate limit reached for requests","type":"requests"}}"#,
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let provider = OpenAiCompatProvider::new("sk-test", Some(format!("http://{addr}/v1")));
    let (tx, _rx) = mpsc::channel(8);
    let err = provider
        .stream_chat(request_with_tools(), tx)
        .await
        .expect_err("429 must fail");

    assert_eq!(err.class(), ProviderErrorClass::RateLimited);
    assert_eq!(err.retry_after(), Some(Duration::from_secs(2)));
    assert_eq!(err.status(), Some(429));
    assert!(
        err.to_string().contains("Rate limit reached"),
        "message must be preserved, got: {err}"
    );

    server_task.abort();
}

#[test]
fn cline_host_variants_carry_x_response_format_header() {
    // The Cline rail needs X-Response-Format: openai or the response
    // comes back in the legacy data envelope. Matching is by host, so
    // scheme, port, path-suffix, trailing-slash, case and surrounding
    // whitespace variants of the same rail all match.
    for base in [
        "https://api.cline.bot/api/v1",
        "https://api.cline.bot/api/v1/",
        "HTTPS://API.CLINE.BOT/API/V1",
        "http://api.cline.bot/api/v1",
        "https://api.cline.bot:443/api/v1",
        "https://api.cline.bot/api/v1/extra/path",
        "https://api.cline.bot",
        "  https://api.cline.bot/api/v1  ",
    ] {
        assert_eq!(
            base_url_extra_headers(base),
            vec![("X-Response-Format".to_string(), "openai".to_string())],
            "base {base} must carry the header"
        );
    }
}

#[test]
fn other_bases_get_no_extra_headers() {
    for base in [
        "https://api.openai.com/v1",
        "https://openrouter.ai/api/v1",
        "https://api.commandcode.ai/provider/v1",
        "http://localhost:11434/v1",
        "https://api.cline.bot.evil.example/api/v1",
        "https://cline.bot/api/v1",
        "https://api.openai.com/v1?next=https://api.cline.bot/api/v1",
    ] {
        assert!(
            base_url_extra_headers(base).is_empty(),
            "base {base} must not gain extra headers"
        );
    }
}

#[test]
fn commandcode_chat_endpoint_filter_reads_supported_endpoints() {
    // A whole `chat` path segment counts (/chat/completions, bare chat,
    // any case); /messages-only and /responses-only models are excluded
    // on the CommandCode rail.
    assert!(item_supports_chat_endpoint(
        &json!({"supported_endpoints": ["/chat/completions", "/responses"]})
    ));
    assert!(item_supports_chat_endpoint(
        &json!({"supported_endpoints": ["chat"]})
    ));
    assert!(item_supports_chat_endpoint(
        &json!({"supported_endpoints": ["/Chat/Completions"]})
    ));
    assert!(item_supports_chat_endpoint(
        &json!({"supported_endpoints": "/chat/completions"})
    ));
    assert!(!item_supports_chat_endpoint(
        &json!({"supported_endpoints": ["/messages"]})
    ));
    assert!(!item_supports_chat_endpoint(
        &json!({"supported_endpoints": ["/responses"]})
    ));
    // Segment match, not substring: lookalike segments must not count.
    assert!(!item_supports_chat_endpoint(
        &json!({"supported_endpoints": ["/chat-embeddings"]})
    ));
    assert!(!item_supports_chat_endpoint(
        &json!({"supported_endpoints": ["/chatter"]})
    ));
    assert!(!item_supports_chat_endpoint(
        &json!({"supported_endpoints": "/chat-embeddings"})
    ));
    // Empty list, null and absent field all mean "unknown": keep the
    // model (schema drift must not hide every model).
    assert!(item_supports_chat_endpoint(
        &json!({"supported_endpoints": []})
    ));
    assert!(item_supports_chat_endpoint(
        &json!({"supported_endpoints": null})
    ));
    assert!(item_supports_chat_endpoint(&json!({"id": "x"})));
}

#[test]
fn commandcode_rail_detection_is_host_based() {
    for base in [
        "https://api.commandcode.ai/provider/v1",
        "http://api.commandcode.ai/provider/v1",
        "https://api.commandcode.ai:443/provider/v1",
        "https://api.commandcode.ai/other/path",
        "HTTPS://API.COMMANDCODE.AI/PROVIDER/V1",
        "  https://api.commandcode.ai/provider/v1/  ",
    ] {
        assert!(
            is_commandcode_rail(base),
            "base {base} must be the CommandCode rail"
        );
    }
    for base in [
        "https://api.openai.com/v1",
        "https://api.commandcode.ai.evil.example/provider/v1",
        "https://commandcode.ai/provider/v1",
        "not a url",
    ] {
        assert!(
            !is_commandcode_rail(base),
            "base {base} must not be the CommandCode rail"
        );
    }
}

#[test]
fn models_body_without_data_envelope_errors_instead_of_empty_list() {
    // A 200 body that is not a data[] envelope (or bare array) must
    // surface as an error, not a silently empty catalog.
    let err = extract_models_items(&json!({"unexpected": true}))
        .expect_err("missing envelope must error");
    assert!(matches!(err, ProviderError::ApiStatus { status: 200, .. }));
    assert!(
        err.to_string().contains("missing `data[]` envelope"),
        "got: {err}"
    );

    let err =
        extract_models_items(&json!({"data": {"id": "x"}})).expect_err("non-array data must error");
    assert!(matches!(err, ProviderError::ApiStatus { status: 200, .. }));
    assert!(
        err.to_string().contains("`data` field is not an array"),
        "got: {err}"
    );

    assert!(extract_models_items(&json!({"data": null})).is_err());
}

#[test]
fn models_body_data_envelope_and_bare_array_still_parse() {
    // A legitimately empty catalog stays an empty Ok list.
    assert_eq!(extract_models_items(&json!({"data": []})).unwrap().len(), 0);
    let items = extract_models_items(&json!({"data": [{"id": "a"}]})).unwrap();
    assert_eq!(items[0]["id"], "a");
    // Bare top-level array (some compat endpoints) is still accepted.
    let bare = extract_models_items(&json!([{"id": "b"}])).unwrap();
    assert_eq!(bare[0]["id"], "b");
}

#[tokio::test]
async fn models_fetch_without_data_envelope_errors_end_to_end() {
    use axum::routing::get;
    use axum::Router;

    let app = Router::new().route(
        "/v1/models",
        get(|| async {
            (
                [("content-type", "application/json")],
                r#"{"unexpected":true}"#,
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let err = fetch_openai_models(&format!("http://{addr}/v1"), "sk-test")
        .await
        .expect_err("missing data[] envelope must fail the fetch");
    assert!(matches!(err, ProviderError::ApiStatus { status: 200, .. }));
    assert!(
        err.to_string().contains("missing `data[]` envelope"),
        "got: {err}"
    );

    server_task.abort();
}

#[test]
fn constructor_trims_base_url_whitespace() {
    // The stored base URL must be the trimmed value (Anthropic pattern):
    // otherwise the chat URL built from it diverges from the /models
    // fetch, which trims. Debug prints the stored field, so assert on it.
    let provider =
        OpenAiCompatProvider::new("sk-test", Some("  https://example.com/v1/  ".to_string()));
    let dbg = format!("{provider:?}");
    assert!(
        dbg.contains("\"https://example.com/v1\""),
        "stored base must be trimmed, got: {dbg}"
    );

    // Whitespace-only and absent bases fall back to the default.
    for provider in [
        OpenAiCompatProvider::new("sk-test", Some("   ".to_string())),
        OpenAiCompatProvider::new("sk-test", None),
    ] {
        let dbg = format!("{provider:?}");
        assert!(
            dbg.contains("\"https://api.openai.com/v1\""),
            "expected default base, got: {dbg}"
        );
    }
}
