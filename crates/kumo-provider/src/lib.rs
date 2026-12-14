//! Stateless `ModelProvider` trait and OpenAI-compat / Anthropic adapters.

use std::sync::OnceLock;
use std::time::Duration;

mod anthropic;
pub mod auth_probe;
pub mod catalog;
pub mod decisions;
pub mod install;
pub mod login;
#[cfg(feature = "test-util")]
mod mock;
mod openai;
pub mod pricing;
mod types;

pub use anthropic::{
    build_anthropic_request_body, fetch_anthropic_models, AnthropicProvider, AnthropicSseParser,
};
pub use auth_probe::{antigravity_signed_in, opencode_lists_models};
pub use catalog::{
    build_provider_catalog, build_tokenharbor_provider, find_first_secret, is_external_provider,
    resolve_cli_binary, resolve_context_window, resolve_models_base_url,
    vault_candidates_for_openai_base, vault_candidates_for_provider, vault_key_for_openai_base,
    DEFAULT_ANTHROPIC_BASE_URL, DEFAULT_OPENAI_BASE_URL, TOKENHARBOR_ANTHROPIC_BASE_URL,
    TOKENHARBOR_OPENAI_BASE_URL,
};
pub use decisions::{
    build_decisions_request_body, DecisionAnswer, DecisionClient, DecisionError, DecisionQuestion,
    DecisionResponse, DECISIONS_ENDPOINT, DEFAULT_DECISION_MODEL, DEFAULT_DECISION_TIMEOUT,
    MAX_CHOICE_OPTIONS,
};
pub use install::{InstallJobError, InstallJobSnapshot, ProviderInstallManager};
pub use login::{login_rail_allowed, setup_step_after_install, ProviderLoginManager};
#[cfg(feature = "test-util")]
pub use mock::{MockProvider, MockTurn};
pub use openai::{
    build_openai_request_body, fetch_openai_models, infer_api_model_efforts, OpenAiCompatProvider,
    OpenAiSseParser,
};
pub use pricing::{
    estimate_cost, normalize_inclusive_both, normalize_usage, price_for, ModelPrice,
    NormalizedUsage, UsageAccounting,
};
pub use types::{
    ChatMessage, ChatToolDef, ExternalToolProvider, ModelProvider, ProviderError,
    ProviderErrorClass, ProviderRequest, ProviderResult, ProviderStreamChunk, ProviderUsage,
    StreamAccumulator, ToolCallOutcome, ToolCallPayload, ToolChoice, ToolImageBlock,
};

/// Timeout for establishing a TCP/TLS connection to a provider.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Per-read timeout while consuming an SSE stream; resets on every successful read,
/// so a stalled stream errors out instead of hanging the turn forever.
pub const STREAM_READ_TIMEOUT: Duration = Duration::from_secs(90);
/// Total deadline for one-shot (non-streaming) provider calls such as `/models`.
/// Applied per-request, never to the shared client: a total deadline there would
/// also cap the lifetime of legitimate long SSE streams.
pub const NON_STREAMING_TIMEOUT: Duration = Duration::from_secs(120);
/// Tighter deadline for the cheap `/models` catalogue listing so a hung provider
/// does not stall the settings UI; preserves the pre-existing 15s behaviour.
pub const MODELS_TIMEOUT: Duration = Duration::from_secs(15);
/// How long an idle keep-alive connection may stay in the pool.
pub const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

static SHARED_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// Process-wide pooled HTTP client for all provider traffic.
///
/// Built once and cloned by adapters (`reqwest::Client` is reference-counted and
/// shares its connection pool), so the agent loop's iterations reuse warm
/// connections instead of constructing a new client each turn.
///
/// There is deliberately no total request timeout here; streaming calls are
/// bounded by [`STREAM_READ_TIMEOUT`] and non-streaming calls must apply
/// [`NON_STREAMING_TIMEOUT`] on the request builder.
pub fn shared_client() -> &'static reqwest::Client {
    SHARED_CLIENT.get_or_init(|| {
        match reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(STREAM_READ_TIMEOUT)
            .pool_idle_timeout(POOL_IDLE_TIMEOUT)
            .user_agent(concat!("kumobot/", env!("CARGO_PKG_VERSION")))
            .build()
        {
            Ok(client) => client,
            Err(err) => {
                tracing::error!(%err, "failed to build configured provider HTTP client; using defaults");
                reqwest::Client::new()
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{MessageRole, ProviderKind, ToolCallDto};
    use serde_json::json;
    use tokio::sync::mpsc;

    #[test]
    fn openai_sse_parser_handles_fragmented_text_and_tool_calls() {
        let mut parser = OpenAiSseParser::default();

        let chunk1 = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n";
        let chunk2 = b"data: {\"choices\":[{\"delta\":{\"content\":\"lo\",\"tool_calls\":[{\"index\":0,\"id\":\"call_abc\",\"function\":{\"name\":\"fs_read\",\"arguments\":\"{\\\"pa\"}}]}}]}\r\n";
        // Split across TCP boundary mid-line!
        let chunk3_part1 = b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"th\\\":\\\"a.txt\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n";
        let chunk3_part2 = b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":25,\"prompt_tokens_details\":{\"cached_tokens\":64}}}\n";
        let chunk4 = b"data: [DONE]\n\n";

        let mut acc = StreamAccumulator::default();
        for bytes in [
            chunk1.as_slice(),
            chunk2.as_slice(),
            chunk3_part1.as_slice(),
            chunk3_part2.as_slice(),
            chunk4.as_slice(),
        ] {
            for ev in parser.push_bytes(bytes).unwrap() {
                acc.push(ev);
            }
        }
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }

        assert_eq!(acc.text, "Hello");
        assert_eq!(acc.usage.prompt_tokens, 100);
        assert_eq!(acc.usage.completion_tokens, 25);
        assert_eq!(acc.usage.cached_tokens, 64);
        assert_eq!(acc.stop_reason.as_deref(), Some("tool_calls"));

        let calls = acc.into_tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call_abc");
        assert_eq!(calls[0].name, "fs_read");
        assert_eq!(calls[0].arguments, json!({ "path": "a.txt" }));
    }

    #[test]
    fn anthropic_request_sets_ephemeral_cache_and_coalesces_tool_results() {
        let req = ProviderRequest {
            model: "claude-sonnet-4-20250514".into(),
            system_prompt: "Fixed immutable system prompt".into(),
            messages: vec![
                ChatMessage::user("Read two files"),
                ChatMessage::assistant(
                    "",
                    vec![
                        ToolCallDto {
                            id: "tu_1".into(),
                            name: "fs_read".into(),
                            arguments: json!({ "path": "a.txt" }),
                        },
                        ToolCallDto {
                            id: "tu_2".into(),
                            name: "fs_read".into(),
                            arguments: json!({ "path": "b.txt" }),
                        },
                    ],
                ),
                ChatMessage::tool_result("tu_1", "contents of a"),
                ChatMessage::tool_result("tu_2", "contents of b"),
            ],
            tools: vec![ChatToolDef {
                name: "fs_read".into(),
                description: "Read a file".into(),
                input_schema: json!({"type": "object"}),
            }],
            max_tokens: Some(1024),
            temperature: Some(0.2),
            enable_prompt_cache: true,
            reasoning_effort: None,
            tool_choice: None,
        };

        let body = build_anthropic_request_body(&req);
        assert_eq!(
            body["system"][0]["cache_control"],
            json!({ "type": "ephemeral" })
        );
        assert_eq!(
            body["tools"][0]["cache_control"],
            json!({ "type": "ephemeral" })
        );
        // Consecutive tool results coalesced into a single user message with 2 tool_result blocks
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2]["role"], "user");
        assert_eq!(msgs[2]["content"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn anthropic_sse_parser_handles_text_tool_use_and_cache_usage() {
        let mut parser = AnthropicSseParser::default();
        let sse_stream = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":50,\"cache_read_input_tokens\":400,\"cache_creation_input_tokens\":10}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Checking \"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"file.\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_01\",\"name\":\"shell_exec\",\"input\":{}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"cmd\\\":\\\"ls\\\"}\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":33}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );

        let mut acc = StreamAccumulator::default();
        // Feed byte slices of awkward length (17 bytes) to stress line buffering
        for chunk in sse_stream.as_bytes().chunks(17) {
            for ev in parser.push_bytes(chunk).unwrap() {
                acc.push(ev);
            }
        }
        for ev in parser.finish().unwrap() {
            acc.push(ev);
        }

        assert_eq!(acc.text, "Checking file.");
        assert_eq!(acc.usage.prompt_tokens, 50);
        assert_eq!(acc.usage.cached_tokens, 400);
        assert_eq!(acc.usage.cache_creation_tokens, 10);
        assert_eq!(acc.usage.completion_tokens, 33);
        assert_eq!(acc.stop_reason.as_deref(), Some("tool_use"));

        let calls = acc.into_tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "toolu_01");
        assert_eq!(calls[0].name, "shell_exec");
        assert_eq!(calls[0].arguments, json!({ "cmd": "ls" }));
    }

    #[tokio::test]
    async fn mock_provider_streams_scripted_turns_and_records_requests() {
        let mock = MockProvider::from_turns([
            MockTurn::tool_call("call_1", "recall_history", json!({ "query": "deploy" })),
            MockTurn::text_deltas(["Done ", "deploying!"]),
        ]);
        assert_eq!(mock.kind(), ProviderKind::OpenAiCompat);

        let req = ProviderRequest {
            model: "mock-model".into(),
            system_prompt: "Fixed system".into(),
            messages: vec![ChatMessage {
                role: MessageRole::User,
                content: "Where did we deploy?".into(),
                images: vec![],
                tool_calls: vec![],
                tool_call_id: None,
                cache_control: false,
            }],
            ..Default::default()
        };

        let (tx1, mut rx1) = mpsc::channel(16);
        mock.stream_chat(req.clone(), tx1).await.unwrap();
        let mut acc1 = StreamAccumulator::default();
        while let Some(c) = rx1.recv().await {
            acc1.push(c);
        }
        let calls = acc1.into_tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "recall_history");

        let (tx2, mut rx2) = mpsc::channel(16);
        mock.stream_chat(req, tx2).await.unwrap();
        let mut acc2 = StreamAccumulator::default();
        while let Some(c) = rx2.recv().await {
            acc2.push(c);
        }
        assert_eq!(acc2.text, "Done deploying!");
        assert_eq!(mock.recorded_requests().len(), 2);
    }

    #[tokio::test]
    async fn tokenharbor_builds_openai_and_anthropic_protocols_and_fetches_models() {
        use axum::extract::State;
        use axum::http::HeaderMap;
        use axum::routing::get;
        use axum::{Json, Router};
        use kumo_proto::{ProviderConfig, WireProtocol};
        use std::sync::{Arc, Mutex};

        let openai_p = build_tokenharbor_provider("thk_live_test".into(), None, None);
        assert_eq!(openai_p.kind(), ProviderKind::TokenHarbor);
        assert_eq!(openai_p.name(), "tokenharbor");

        let anthropic_cfg = ProviderConfig {
            wire_protocol: Some(WireProtocol::Anthropic),
            ..Default::default()
        };
        let anth_p = build_tokenharbor_provider("thk_live_test".into(), None, Some(&anthropic_cfg));
        assert_eq!(anth_p.kind(), ProviderKind::TokenHarbor);
        assert_eq!(anth_p.name(), "tokenharbor");

        let seen_auth = Arc::new(Mutex::new(None::<String>));
        let app =
            Router::new()
                .route(
                    "/v1/models",
                    get(
                        |State(auth_slot): State<Arc<Mutex<Option<String>>>>,
                         headers: HeaderMap| async move {
                            let auth = headers
                                .get("authorization")
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string);
                            *auth_slot.lock().unwrap() = auth;
                            Json(json!({
                                "data": [
                                    {
                                        "id": "deepseek-v4.1-flash:free",
                                        "name": "DeepSeek Flash Free",
                                        "context_length": 131072
                                    },
                                    {
                                        "id": "claude-opus-5.5",
                                        "name": "Claude Opus 5.5"
                                    }
                                ]
                            }))
                        },
                    ),
                )
                .with_state(Arc::clone(&seen_auth));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let base = format!("http://{addr}/v1");
        let models = fetch_openai_models(&base, "thk_live_abc").await.unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "deepseek-v4.1-flash:free");
        assert!(models[0].is_free);
        assert_eq!(models[0].context_window, Some(131072));
        assert!(!models[1].is_free);
        assert_eq!(
            seen_auth.lock().unwrap().as_deref(),
            Some("Bearer thk_live_abc")
        );

        server_task.abort();
    }

    #[test]
    fn openai_and_anthropic_requests_serialize_reasoning_effort() {
        let req = ProviderRequest {
            model: "claude-opus-4-6".into(),
            system_prompt: "Fixed system prompt".into(),
            messages: vec![ChatMessage::user("Solve this cleanly")],
            reasoning_effort: Some("high".into()),
            ..Default::default()
        };

        let openai_body = build_openai_request_body(&req, true);
        assert_eq!(openai_body["reasoning_effort"], json!("high"));

        let anth_body = build_anthropic_request_body(&req);
        assert_eq!(anth_body["output_config"]["effort"], json!("high"));
    }

    #[tokio::test]
    async fn fetch_openai_models_extracts_explicit_and_inferred_efforts() {
        use axum::routing::get;
        use axum::{Json, Router};

        let app = Router::new().route(
            "/v1/models",
            get(|| async {
                Json(json!({
                    "data": [
                        {
                            "id": "custom/model-explicit",
                            "supported_reasoning_efforts": ["high", "low", "max"],
                            "default_reasoning_effort": "high"
                        },
                        {
                            "id": "custom/param-only",
                            "supported_parameters": ["temperature", "reasoning_effort"]
                        },
                        { "id": "deepseek-v4.1-flash:free" },
                        { "id": "anthropic/claude-opus-4-6" },
                        { "id": "openai/gpt-5.2" },
                        { "id": "o4-mini" },
                        { "id": "gpt-4.1" }
                    ]
                }))
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let base = format!("http://{addr}/v1");
        let models = fetch_openai_models(&base, "thk_live_test").await.unwrap();
        assert_eq!(models.len(), 7);

        assert_eq!(models[0].supported_efforts, vec!["low", "high", "max"]);
        assert_eq!(models[0].default_effort.as_deref(), Some("high"));

        assert_eq!(models[1].supported_efforts, vec!["low", "medium", "high"]);
        assert_eq!(models[1].default_effort.as_deref(), Some("medium"));

        assert_eq!(models[2].supported_efforts, vec!["low", "medium", "high"]);
        assert_eq!(
            models[3].supported_efforts,
            vec!["low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(models[3].default_effort.as_deref(), Some("high"));

        assert_eq!(
            models[4].supported_efforts,
            vec!["low", "medium", "high", "xhigh"]
        );
        assert_eq!(models[5].supported_efforts, vec!["low", "medium", "high"]);
        assert!(models[6].supported_efforts.is_empty());
        assert_eq!(models[6].default_effort, None);

        server_task.abort();
    }
}
