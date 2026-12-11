use super::*;

#[test]
fn static_ui_dir_env_parsing_defaults_to_disabled() {
    assert_eq!(parse_static_ui_dir(None), None);
    assert_eq!(parse_static_ui_dir(Some("".into())), None);
    assert_eq!(parse_static_ui_dir(Some("   ".into())), None);
    assert_eq!(
        parse_static_ui_dir(Some("ui-dist".into())),
        Some(PathBuf::from("ui-dist"))
    );
}

#[tokio::test]
async fn static_ui_hosting_is_opt_in_and_preserves_api_behavior() {
    let h = setup_test_app().await;
    let ui_dir = h.temp_dir.join("ui");
    std::fs::create_dir_all(&ui_dir).unwrap();
    std::fs::write(ui_dir.join("index.html"), "<html>kumo ui</html>").unwrap();
    std::fs::write(ui_dir.join("app.js"), "console.log(1)").unwrap();
    std::fs::write(ui_dir.join("app.wasm"), [0x00, 0x61, 0x73, 0x6d]).unwrap();

    let router = build_router_with_static_dir(h.state.clone(), Some(ui_dir));

    // Root serves index.html.
    let resp = get_with_router(&router, "/").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let content_type = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(content_type.contains("text/html"), "{content_type}");
    assert_eq!(body_text(resp).await, "<html>kumo ui</html>");

    // Assets are served by extension, wasm with its dedicated MIME type.
    let resp = get_with_router(&router, "/app.js").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let content_type = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(content_type.contains("javascript"), "{content_type}");

    let resp = get_with_router(&router, "/app.wasm").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap(),
        "application/wasm"
    );

    // Unknown non-API GET falls back to index.html (SPA routing).
    let resp = get_with_router(&router, "/some/deep/route").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(body_text(resp).await, "<html>kumo ui</html>");

    // API behavior is unchanged: health works...
    let resp = get_with_router(&router, "/api/health").await;
    assert_eq!(resp.status(), StatusCode::OK);

    // ...and unknown API routes stay JSON 404s, never the SPA fallback.
    let resp = get_with_router(&router, "/api/nonexistent").await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let content_type = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(content_type.contains("json"), "{content_type}");
    assert!(body_text(resp).await.contains("not found"));

    // Non-GET requests to non-API paths keep the API-only 404.
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/some/deep/route")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}
