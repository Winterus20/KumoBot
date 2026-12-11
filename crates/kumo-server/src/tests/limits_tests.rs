use super::*;
use tower::ServiceBuilder;

use super::ws_tests::{spawn_server, RawWsClient};

// ---------------------------------------------------------------
// Transport hardening: body limit, CORS, timeout, concurrency
// ---------------------------------------------------------------

#[tokio::test]
async fn oversized_request_body_is_rejected_with_413() {
    let h = setup_test_app().await;
    let oversized = json!({
        "name": "a".repeat(MAX_REQUEST_BODY_BYTES * 2),
        "role": "worker",
        "provider": "open_ai_compat",
        "model": "test-v1",
        "system_prompt": "too big",
    });
    let body = serde_json::to_vec(&oversized).unwrap();
    assert!(body.len() > 2 * 1024 * 1024, "test body must exceed 2 MiB");

    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/bots")
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // A normal-sized request still succeeds, proving the limit is a cap only.
    let ok_body = serde_json::to_vec(&json!({
        "name": "Small Bot",
        "role": "worker",
        "provider": "open_ai_compat",
        "model": "test-v1",
        "system_prompt": "fine",
    }))
    .unwrap();
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/bots")
                .header("content-type", "application/json")
                .body(Body::from(ok_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn cors_allows_loopback_and_configured_origins_only() {
    let limits = ServerLimits {
        allowed_origins: vec!["https://kumo.example.test".to_string()],
        ..ServerLimits::default()
    };
    let h = setup_test_app_with_limits(limits).await;

    for allowed in [
        "http://localhost:5173",
        "http://127.0.0.1:8787",
        "https://localhost",
        "tauri://localhost",
        "http://tauri.localhost",
        "https://kumo.example.test",
    ] {
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .header("origin", allowed)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "origin {allowed}");
        let acao = resp
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        assert_eq!(
            acao.as_deref(),
            Some(allowed),
            "origin {allowed} must be echoed"
        );
    }

    for denied in [
        "https://evil.example",
        "http://localhost.evil.example",
        "http://127.0.0.1.evil.example",
        "null",
        "https://tauri.localhost.evil.example",
    ] {
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .header("origin", denied)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            resp.headers().get("access-control-allow-origin").is_none(),
            "origin {denied} must not be allowed"
        );
    }

    // Preflight for an allowed origin is answered; a denied one gets no CORS headers.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/bots")
                .header("origin", "http://localhost:5173")
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(resp.status().is_success());
    assert_eq!(
        resp.headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:5173")
    );

    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/bots")
                .header("origin", "https://evil.example")
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(resp.headers().get("access-control-allow-origin").is_none());
}

#[test]
fn origin_allowlist_rejects_lookalikes() {
    let extra = vec!["https://kumo.example.test/".to_string()];
    assert!(origin_allowed("http://localhost:3000", &extra));
    assert!(origin_allowed("http://127.0.0.1", &extra));
    assert!(origin_allowed("http://[::1]:5173", &extra));
    assert!(origin_allowed("tauri://localhost", &extra));
    assert!(origin_allowed("https://kumo.example.test", &extra));

    assert!(!origin_allowed("https://evil.example", &extra));
    assert!(!origin_allowed("null", &extra));
    assert!(!origin_allowed("", &extra));
    assert!(!origin_allowed("localhost:3000", &extra));
    assert!(!origin_allowed("http://localhost@evil.example", &extra));
    assert!(!origin_allowed("http://evil.example/localhost", &extra));
    assert!(!origin_allowed("file://localhost", &extra));
}

#[tokio::test]
async fn api_timeout_returns_408_and_ws_still_upgrades() {
    // Same layer stack as `build_router`, but with a handler that outlives the deadline.
    let api = Router::new()
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                "too late"
            }),
        )
        .layer(
            ServiceBuilder::new()
                .layer(HandleErrorLayer::new(handle_timeout_error))
                .layer(TimeoutLayer::new(std::time::Duration::from_millis(50))),
        );
    let app: Router = Router::new().nest("/api", api);
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/slow")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::REQUEST_TIMEOUT);

    // `/ws` must not be killed by that deadline. A real socket is required here:
    // `oneshot` cannot carry hyper's `OnUpgrade` extension, so axum answers 426
    // before the upgrade runs. The scoping in `build_router` keeps the deadline on
    // the `/api` sub-router only; this asserts the observable outcome (101).
    let h = setup_test_app_with_limits(
        ServerLimits {
            request_timeout: std::time::Duration::from_millis(50),
            ..ServerLimits::default()
        },
    )
    .await;
    let server = spawn_server(h.state.clone()).await;
    let client = RawWsClient::connect(server.addr, "/ws").await;
    assert_eq!(
        client.accepted_status, "HTTP/1.1 101 Switching Protocols",
        "the websocket route must still upgrade under a 50ms API deadline"
    );
}

#[tokio::test]
async fn concurrency_limit_rejects_when_saturated() {
    let app = limit_concurrency(
        Router::new().route(
            "/slow",
            get(|| async {
                tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                "done"
            }),
        ),
        1,
        std::time::Duration::from_millis(150),
    );

    let first = tokio::spawn({
        let app = app.clone();
        async move {
            app.oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
                .await
                .unwrap()
                .status()
        }
    });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let second = app
        .oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status();
    assert_eq!(second, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(first.await.unwrap(), StatusCode::OK);
}

#[tokio::test]
async fn saturation_is_reported_as_503() {
    // Same composition as `build_router`. A request that cannot get a permit must
    // be answered as overload (503), never dropped or converted into a handler error.
    let api = Router::new()
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                "done"
            }),
        )
        .layer(
            ServiceBuilder::new()
                .layer(HandleErrorLayer::new(handle_timeout_error))
                .layer(TimeoutLayer::new(std::time::Duration::from_secs(30))),
        );
    let app = limit_concurrency(api, 1, std::time::Duration::from_millis(100));

    let first = tokio::spawn({
        let app = app.clone();
        async move {
            app.oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
                .await
                .unwrap()
                .status()
        }
    });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let second = app
        .oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status();
    assert_eq!(
        second,
        StatusCode::SERVICE_UNAVAILABLE,
        "a request that cannot acquire a permit must be told the server is at capacity"
    );
    assert_eq!(first.await.unwrap(), StatusCode::OK);
}

/// Minimal HTTP/1.1 GET against a live server; returns the status code.
async fn http_get_status(addr: SocketAddr, path: &str) -> u16 {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    String::from_utf8_lossy(&raw)
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .expect("HTTP status line")
}

#[tokio::test]
async fn open_websocket_does_not_consume_an_api_concurrency_permit() {
    let h = setup_test_app_with_limits(
        ServerLimits {
            concurrency_limit: 1,
            ..ServerLimits::default()
        },
    )
    .await;
    let server = spawn_server(h.state.clone()).await;

    // With a single permit, this pins the contract that `/ws` is outside the
    // admission-control layer: a socket must never be able to starve `/api`.
    let _client = RawWsClient::connect(server.addr, "/ws").await;
    for _ in 0..3 {
        assert_eq!(
            http_get_status(server.addr, "/api/health").await,
            200,
            "API must stay reachable while a websocket is open"
        );
    }
}

#[tokio::test]
async fn health_reports_turn_counts_without_breaking_existing_fields() {
    let h = setup_test_app().await;
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let raw: serde_json::Value = read_json(resp).await;

    // Fields `apps/kumo-ui` depends on keep their old names and types.
    assert_eq!(raw["status"], json!("ok"));
    assert!(raw["version"].is_string());
    assert!(raw["uptime_secs"].is_u64());
    assert!(raw["active_bots"].is_u64());
    assert!(raw["active_plugins"].is_u64());

    // ... and the clarified turn counters are additive.
    assert_eq!(raw["active_bots"], raw["active_turns"]);
    assert_eq!(raw["journal_running_turns"], json!(0));
    assert_eq!(raw["queued_turns"], json!(0));
    assert!(raw["active_turn_semantics"].is_string());
}
