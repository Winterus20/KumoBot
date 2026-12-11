use std::time::Duration;

    use super::*;

    fn http_error(status: u16, body: &str, retry_after: Option<Duration>) -> ProviderError {
        ProviderError::from_http_status(status, truncate_err(body), retry_after)
    }

    #[test]
    fn retry_after_parses_seconds_http_date_and_rejects_garbage() {
        assert_eq!(parse_retry_after_value("2"), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after_value(" 0 "), Some(Duration::ZERO));
        assert_eq!(
            parse_retry_after_value("1.5"),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(parse_retry_after_value("soon"), None);
        assert_eq!(parse_retry_after_value(""), None);
        assert_eq!(parse_retry_after_value("-3"), None);

        let future = (chrono::Utc::now() + chrono::Duration::seconds(30)).to_rfc2822();
        let parsed = parse_retry_after_value(&future).expect("rfc2822 date should parse");
        assert!(
            parsed > Duration::from_secs(25) && parsed <= Duration::from_secs(31),
            "unexpected retry-after delta: {parsed:?}"
        );

        // An HTTP-date in the past means "retry now", not a negative duration.
        assert_eq!(
            parse_retry_after_value("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn http_429_classifies_rate_limited_and_keeps_status_and_retry_after() {
        let err = http_error(
            429,
            r#"{"error":{"message":"Rate limit reached for requests","type":"requests"}}"#,
            Some(Duration::from_secs(2)),
        );
        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
        assert_eq!(err.retry_after(), Some(Duration::from_secs(2)));
        assert_eq!(err.status(), Some(429));
        assert!(err.to_string().contains("Rate limit reached"));
    }

    #[test]
    fn http_429_without_header_still_rate_limited_with_no_retry_after() {
        let err = http_error(429, "slow down", None);
        assert_eq!(err.class(), ProviderErrorClass::RateLimited);
        assert_eq!(err.retry_after(), None);
    }

    #[test]
    fn http_400_with_context_length_phrasing_is_context_overflow() {
        for body in [
            r#"{"error":{"code":"context_length_exceeded","message":"too long"}}"#,
            r#"{"error":{"message":"This model's maximum context length is 8192 tokens"}}"#,
            "prompt is too long: 210000 tokens > 200000 maximum",
            "too many tokens please retry",
            "input length and max_tokens exceed the model limit",
        ] {
            let err = http_error(400, body, None);
            assert_eq!(
                err.class(),
                ProviderErrorClass::ContextOverflow,
                "body should classify as overflow: {body}"
            );
            assert_eq!(err.status(), Some(400));
            assert_eq!(err.retry_after(), None);
        }
    }

    #[test]
    fn http_400_without_context_phrasing_is_terminal() {
        let err = http_error(
            400,
            r#"{"error":{"message":"invalid 'tools' field"}}"#,
            None,
        );
        assert_eq!(err.class(), ProviderErrorClass::Terminal);
        assert_eq!(err.status(), Some(400));
    }

    #[test]
    fn status_matrix_matches_retry_policy() {
        assert_eq!(
            http_error(408, "timeout", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(409, "conflict", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(500, "boom", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(502, "bad gw", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(503, "unavailable", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(529, "overloaded", None).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            http_error(401, "bad key", None).class(),
            ProviderErrorClass::Auth
        );
        assert_eq!(
            http_error(403, "forbidden", None).class(),
            ProviderErrorClass::Auth
        );
        assert_eq!(
            http_error(404, "no such model", None).class(),
            ProviderErrorClass::Terminal
        );
        assert!(ProviderErrorClass::Retryable.is_retryable());
        assert!(ProviderErrorClass::RateLimited.is_retryable());
        assert!(!ProviderErrorClass::ContextOverflow.is_retryable());
    }

    #[test]
    fn vendor_stream_error_types_map_to_actionable_classes() {
        let cases: &[(&str, ProviderErrorClass)] = &[
            ("overloaded_error", ProviderErrorClass::Retryable),
            ("server_error", ProviderErrorClass::Retryable),
            ("api_error", ProviderErrorClass::Retryable),
            ("timeout_error", ProviderErrorClass::Retryable),
            ("rate_limit_error", ProviderErrorClass::RateLimited),
            ("rate_limit_exceeded", ProviderErrorClass::RateLimited),
            ("authentication_error", ProviderErrorClass::Auth),
            ("permission_error", ProviderErrorClass::Auth),
            (
                "context_length_exceeded",
                ProviderErrorClass::ContextOverflow,
            ),
            ("invalid_request_error", ProviderErrorClass::Terminal),
        ];
        for (vendor, expected) in cases {
            let err = ProviderError::stream_error(*vendor, "boom");
            assert_eq!(err.class(), *expected, "vendor type: {vendor}");
            assert_eq!(err.status(), None, "in-band frames carry no HTTP status");
            assert_eq!(err.retry_after(), None);
        }
    }

    #[test]
    fn vendor_stream_error_falls_back_to_message_phrasing() {
        assert_eq!(
            ProviderError::stream_error("", "Rate limit reached, slow down").class(),
            ProviderErrorClass::RateLimited
        );
        assert_eq!(
            ProviderError::stream_error("", "The server is overloaded").class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            ProviderError::stream_error("", "unknown failure").class(),
            ProviderErrorClass::Terminal
        );
    }

    #[test]
    fn transport_parse_and_truncation_errors_are_retryable() {
        assert_eq!(
            ProviderError::SseParse("bad frame".into()).class(),
            ProviderErrorClass::Retryable
        );
        assert_eq!(
            ProviderError::truncated_stream("ended early").class(),
            ProviderErrorClass::Retryable
        );
        assert!(matches!(
            ProviderError::truncated_stream("ended early"),
            ProviderError::TruncatedStream { .. }
        ));
    }

    #[test]
    fn truncated_utf8_error_body_does_not_panic() {
        // 511 ASCII bytes followed by a 2-byte char straddling the 512-byte cut.
        let mut body = "a".repeat(511);
        body.push('\u{0131}');
        body.push_str(&"b".repeat(32));
        let truncated = truncate_err(&body);
        assert_eq!(truncated, format!("{}...", "a".repeat(511)));

        // 4-byte emoji at the boundary, and a body that is entirely multibyte.
        let mut emoji = "a".repeat(511);
        emoji.push('🎉');
        assert_eq!(truncate_err(&emoji), format!("{}...", "a".repeat(511)));
        let wide = "ı".repeat(600);
        let cut = truncate_err(&wide);
        assert!(cut.ends_with("..."));
        assert!(cut.len() <= wide.len());
        assert!(wide.starts_with(cut.trim_end_matches("...")));

        // Short bodies are returned untouched.
        assert_eq!(truncate_err("kısa hata"), "kısa hata");
    }

    #[test]
    fn usage_last_wins_so_a_final_zero_corrects_an_earlier_value() {
        let mut acc = StreamAccumulator::default();
        acc.push(ProviderStreamChunk::Usage(ProviderUsage {
            prompt_tokens: 100,
            completion_tokens: 20,
            cached_tokens: 64,
            cache_creation_tokens: 12,
        }));
        acc.push(ProviderStreamChunk::Usage(ProviderUsage {
            prompt_tokens: 100,
            completion_tokens: 20,
            cached_tokens: 0,
            cache_creation_tokens: 0,
        }));
        assert_eq!(
            acc.usage,
            ProviderUsage {
                prompt_tokens: 100,
                completion_tokens: 20,
                cached_tokens: 0,
                cache_creation_tokens: 0,
            }
        );
    }

    #[test]
    fn provider_request_default_roundtrips_with_tool_choice() {
        let mut req = ProviderRequest::default();
        assert_eq!(req.tool_choice, None);
        req.tool_choice = Some(ToolChoice::None);
        req.tools.push(ChatToolDef {
            name: "fs_read".into(),
            description: "Read a file".into(),
            input_schema: serde_json::json!({"type":"object"}),
        });
        assert_ne!(
            req,
            ProviderRequest::default(),
            "PartialEq must see tool_choice"
        );
        let wire = serde_json::to_string(&req).unwrap();
        assert!(wire.contains("\"tool_choice\":\"none\""), "{wire}");
        let back: ProviderRequest = serde_json::from_str(&wire).unwrap();
        assert_eq!(back, req);
        let legacy: ProviderRequest =
            serde_json::from_str(r#"{"model":"m","system_prompt":"","messages":[]}"#).unwrap();
        assert_eq!(legacy.tool_choice, None);
    }
