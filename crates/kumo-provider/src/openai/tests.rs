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
        let (vision, tools, reasoning) =
            extract_openai_capabilities(&item, &["high".to_string()]);
        assert_eq!(vision, Some(true));
        assert_eq!(tools, Some(true));
        assert!(reasoning);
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
                    axum::body::Body::from_stream(futures_util::StreamExt::boxed(
                        first.chain(stalled),
                    )),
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
        let provider = OpenAiCompatProvider::new("sk-test", Some(format!("http://{addr}/v1")))
            .with_client(client);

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
