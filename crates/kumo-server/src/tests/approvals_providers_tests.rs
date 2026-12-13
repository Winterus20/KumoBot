use super::*;

#[tokio::test]
async fn approval_decide_endpoint_is_idempotent_and_vault_masks_secrets() {
    let h = setup_test_app().await;

    let apr = h
        .state
        .approval_gate
        .request_approval(
            None,
            ApprovalKind::ShellExec,
            "Run cargo test".into(),
            json!({ "command": "cargo test" }),
        )
        .await
        .unwrap();

    let decide_req = DecideApprovalRequest {
        decision: ApprovalDecision::Approve,
        decided_by: "tester".into(),
        reason: None,
        always: false,
    };

    let resp1 = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/approvals/{}/decide", apr.id))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&decide_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);
    let d1: DecideApprovalResponse = read_json(resp1).await;
    assert_eq!(d1.approval.status, ApprovalStatus::Approved);
    assert!(!d1.idempotent_replay);

    // Second call with Deny must replay Approved idempotently!
    let deny_req = DecideApprovalRequest {
        decision: ApprovalDecision::Deny,
        decided_by: "second-client".into(),
        reason: None,
        always: false,
    };
    let resp2 = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/approvals/{}/decide", apr.id))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&deny_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);
    let d2: DecideApprovalResponse = read_json(resp2).await;
    assert_eq!(d2.approval.status, ApprovalStatus::Approved);
    assert!(d2.idempotent_replay);

    // Vault set + list masks secret value
    let vault_req = SetVaultKeyRequest {
        key_name: "openai_api_key".into(),
        secret_value: "sk-super-secret-value-12345".into(),
        provider_hint: Some("openai".into()),
    };
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/vault/keys")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&vault_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let entry: VaultKeyEntry = read_json(resp).await;
    assert!(!entry.masked_preview.contains("super-secret"));
}

#[tokio::test]
async fn vault_delete_by_canonical_name_removes_aliased_secret() {
    let h = setup_test_app().await;

    // Saved under the short alias the catalog also counts as the
    // TokenHarbor key.
    let alias_req = SetVaultKeyRequest {
        key_name: "tokenharbor".into(),
        secret_value: "th-secret-value-12345".into(),
        provider_hint: Some("tokenharbor".into()),
    };
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/vault/keys")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&alias_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // The provider card deletes by canonical name; the alias must go.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/vault/keys/tokenharbor_api_key")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = read_json(resp).await;
    assert_eq!(body["deleted"], json!(true));

    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/vault/keys")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let keys: Vec<VaultKeyEntry> = read_json(resp).await;
    assert!(keys.is_empty(), "aliased secret survived delete: {keys:?}");
}

#[tokio::test]
async fn providers_catalog_test_and_bot_provider_config_roundtrip() {
    use kumo_proto::{
        ProviderCatalogEntry, ProviderConfig, ProviderTestRequest, ProviderTestResponse,
        WireProtocol,
    };

    let h = setup_test_app().await;

    // GET /api/providers
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/providers")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let catalog: Vec<ProviderCatalogEntry> = read_json(resp).await;
    assert!(catalog.iter().any(|c| c.id == "token_harbor"));
    assert!(catalog.iter().any(|c| c.id == "acp_opencode"));
    assert!(catalog.iter().any(|c| c.id == "acp_antigravity"));
    assert!(catalog.iter().any(|c| c.id == "copilot_sdk"));

    // POST /api/bots with TokenHarbor provider_config
    let create_th = CreateBotRequest {
        computer: None,
        name: "TokenHarbor Prime".into(),
        role: Some(BotRole::Worker),
        provider: ProviderKind::TokenHarbor,
        model: "deepseek-v4.1-flash:free".into(),
        base_url: Some("https://tokenharbor.ai/v1".into()),
        provider_config: Some(ProviderConfig {
            wire_protocol: Some(WireProtocol::Anthropic),
            ..Default::default()
        }),
        system_prompt: "TokenHarbor bot".into(),
        is_primary: Some(false),
        enabled_plugins: None,
        max_delegation_depth: Some(2),
        appearance: None,
    };
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/bots")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&create_th).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let created_bot: BotProfile = read_json(resp).await;
    assert_eq!(created_bot.provider, ProviderKind::TokenHarbor);
    assert_eq!(
        created_bot
            .provider_config
            .as_ref()
            .and_then(|c| c.wire_protocol),
        Some(WireProtocol::Anthropic)
    );

    // POST /api/providers/test without Vault key returns ok=false cleanly
    let test_req = ProviderTestRequest {
        provider: ProviderKind::TokenHarbor,
        acp_preset: None,
        base_url: None,
        model: None,
        provider_config: None,
        bot_id: None,
    };
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/providers/test")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&test_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let test_res: ProviderTestResponse = read_json(resp).await;
    assert!(!test_res.ok);
    assert!(test_res
        .error
        .as_deref()
        .unwrap_or("")
        .contains("tokenharbor_api_key"));
}

#[tokio::test]
async fn missing_cli_is_reported_as_a_client_error_never_a_gateway_error() {
    let h = setup_test_app().await;

    // A missing CLI is a local setup gap the user can fix, so the API must
    // answer 4xx. A 5xx would be rewritten by Cloudflare (and other proxies)
    // into their own HTML error page, hiding the JSON message entirely.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/providers/models?provider=acp_external&acp_preset=opencode")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        !resp.status().is_server_error(),
        "a missing CLI must never surface as {}, got {}",
        "5xx",
        resp.status()
    );
    if resp.status() == StatusCode::UNPROCESSABLE_ENTITY {
        let body: serde_json::Value = read_json(resp).await;
        assert!(body["error"]
            .as_str()
            .unwrap_or("")
            .contains("not found on PATH"));
    }

    // Requesting an install for a rail with no CLI dependency is a bad request,
    // not a silent no-op: it means the caller and the catalog disagree.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/providers/install")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "rail_id": "token_harbor" })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn background_install_rejects_rail_without_spec() {
    let h = setup_test_app().await;
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/providers/install")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "rail_id": "token_harbor", "background": true }))
                        .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn install_status_unknown_session_is_not_found() {
    let h = setup_test_app().await;
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/providers/install/status")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "rail_id": "acp_opencode",
                        "session_id": "no-such-session"
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let body: serde_json::Value = read_json(resp).await;
    assert!(body["error"]
        .as_str()
        .unwrap_or("")
        .contains("not found or expired"));
}

#[tokio::test]
async fn ui_model_prefs_default_empty_then_put_get_roundtrip() {
    let h = setup_test_app().await;

    // GET before any PUT is the empty default document, never an error.
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/ui/model-prefs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let prefs: kumo_proto::UiModelPrefs = read_json(resp).await;
    assert_eq!(prefs, kumo_proto::UiModelPrefs::default());

    let sent = serde_json::json!({
        "visible": { "acp_opencode": ["opencode/free-one"] },
        "pinned": [{ "entry_id": "acp_opencode", "model_id": "opencode/free-one" }],
        "recents": [],
        "efforts": { "opencode/free-one": "high" },
        "custom": { "acp_opencode": ["my/custom"] }
    });
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/ui/model-prefs")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&sent).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let echoed: kumo_proto::UiModelPrefs = read_json(resp).await;
    assert_eq!(echoed.pinned.len(), 1);
    assert_eq!(
        echoed.efforts.get("opencode/free-one").map(String::as_str),
        Some("high")
    );

    // A fresh GET reads back exactly what was PUT (persisted via the store).
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/ui/model-prefs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let prefs: kumo_proto::UiModelPrefs = read_json(resp).await;
    assert_eq!(prefs, echoed);
    assert_eq!(
        prefs.visible.get("acp_opencode").map(Vec::as_slice),
        Some(["opencode/free-one".to_string()].as_slice())
    );

    // An oversized document is a 400 and does not overwrite the stored one.
    let oversized = serde_json::json!({
        "pinned": (0..513)
            .map(|i| json!({ "entry_id": "acp_opencode", "model_id": format!("m{i}") }))
            .collect::<Vec<_>>()
    });
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/ui/model-prefs")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&oversized).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn provider_login_rejects_non_whitelisted_rails() {
    let h = setup_test_app().await;
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/providers/login")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "rail_id": "token_harbor" })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn catalog_advertises_install_for_missing_cli_backed_rails() {
    let h = setup_test_app().await;

    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/providers")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let catalog: Vec<ProviderCatalogEntry> = read_json(resp).await;

    for entry in &catalog {
        if entry.id == "acp_opencode" && entry.setup_step == ProviderSetupStep::InstallCli {
            assert_eq!(entry.install_kind, Some(ProviderInstallKind::Automatic));
            assert_eq!(
                entry.install_command.as_deref(),
                Some("npm install -g @opencode/cli")
            );
        }
        if entry.id == "acp_antigravity" && entry.setup_step == ProviderSetupStep::InstallCli {
            assert_eq!(entry.install_kind, Some(ProviderInstallKind::Automatic));
            assert!(entry
                .install_command
                .as_deref()
                .unwrap_or("")
                .contains("antigravity.google"));
        }
        if entry.id == "acp_antigravity" && entry.setup_step == ProviderSetupStep::PasteOAuthCode {
            assert!(
                !entry.available,
                "installed but signed-out Antigravity must not be available"
            );
            assert!(entry.install_kind.is_none());
        }
        if entry.id == "acp_opencode" {
            assert!(
                !entry.device_sign_in_available,
                "opencode must not advertise device sign-in (the free tier needs no auth)"
            );
        }
        // A ready entry may still carry install fields when an update is
        // available: the UI reuses them for its Update button.
        if !entry.update_available
            && (entry.available || entry.setup_step != ProviderSetupStep::InstallCli)
        {
            assert!(
                entry.install_kind.is_none(),
                "{} should not advertise an install when setup_step is {:?}",
                entry.id,
                entry.setup_step
            );
        }
    }

    // The Copilot runtime is linked into the daemon, so it never advertises an
    // install. Its availability must instead track the credential: a Vault
    // token, an environment token, or a signed-in GitHub CLI account (whose
    // user token Copilot can reuse) all count; with none of them it is
    // unusable, and saying otherwise would render a green card that cannot
    // answer a request. This mirrors copilot_needs_auth in the provider
    // catalog, so the check is bidirectional: a gh-signed-in machine with
    // no environment token must report available, and a machine with no
    // credential at all must not.
    let copilot = catalog
        .iter()
        .find(|c| c.id == "copilot_sdk")
        .expect("copilot entry");
    assert!(copilot.install_kind.is_none());
    let has_env_token = ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|k| {
            std::env::var(k)
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
        });
    let has_gh_user = kumo_provider::auth_probe::github_cli_signed_in_user().is_some();
    let expected_available = copilot.has_vault_key || has_env_token || has_gh_user;
    assert_eq!(
        copilot.available, expected_available,
        "copilot availability must track its credential channels (has_vault_key={}, has_env_token={}, has_gh_user={})",
        copilot.has_vault_key, has_env_token, has_gh_user
    );
}
