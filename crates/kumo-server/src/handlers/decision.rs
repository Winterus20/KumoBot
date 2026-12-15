//! `POST /api/decision/next` — the daemon's one gate onto the cheap
//! closed-set decision model for the external (ACP) path.
//!
//! Why the gate exists: an external agent runs its own process and holds
//! neither the Vault nor a provider key, yet the relay it talks to
//! (`kumod computer-proxy`) is the only thing that can describe a screen
//! observation. The daemon is the one side that may call the decision
//! model, so a relay asks *here* and gets a token back.
//!
//! Boundary of this module (deliberate, see the owner split in
//! `crates/kumo-mcp/src/proxy.rs`):
//!
//! - It **normalizes**, it does not decide. The confidence threshold
//!   (`threshold_pct`), candidate narrowing and "act or fall back" live in
//!   `kumo-agent/decision_drive.rs`. A choice returned here is never a
//!   permission; it is the model's pick inside the caller's closed set.
//! - It is **authenticated by a per-process token** minted by the daemon
//!   (`kumo_mcp::proxy::decision_token`) and handed to relays through their
//!   MCP config env. The token is never persisted, never logged, and never
//!   echoed in an error body.
//! - It **never panics on a missing key** and never leaks provider detail:
//!   a missing Vault key or a failed provider call answers HTTP 200 with a
//!   stable `{"error": "…"}` code, so a relay can fail closed quietly.
//!
//! Screen text (the goal and candidate labels) travels inside the provider
//! request because the model needs it; no trace line here records it.

use std::time::Duration;

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::Json;
use kumo_provider::{DecisionClient, DecisionError, DecisionQuestion, MAX_CHOICE_OPTIONS};
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::debug;

use super::ApiError;
use crate::AppState;

/// Deadline for the provider round trip *inside* the daemon.
///
/// The relay gives the whole channel `DECISION_CHANNEL_TIMEOUT` (1200 ms,
/// `kumo_client::decision`), so the upstream call has to finish first.
const DECISION_PROVIDER_TIMEOUT: Duration = Duration::from_millis(1000);

/// Provider endpoint override (regional endpoint, proxy, test double).
/// Unset means `kumo_provider::DECISIONS_ENDPOINT`.
pub(crate) const DECISION_PROVIDER_ENDPOINT_ENV: &str = "KUMO_DECISION_ENDPOINT";

/// Question id of the single `choice` question. The model never sees the id;
/// the answer is mapped back through it.
pub(crate) const NEXT_ACTION_QUESTION_ID: &str = "next_action";

/// Auth scheme accepted on the channel (`Authorization: Bearer <token>`).
const AUTH_SCHEME: &str = "bearer";

/// Stable error codes. None of them carries a key, a label or a body.
pub(crate) const ERR_UNAUTHORIZED: &str = "unauthorized";
pub(crate) const ERR_KEY_MISSING: &str = "decision key not configured";
pub(crate) const ERR_PROVIDER_FAILED: &str = "decision provider failed";
pub(crate) const ERR_ANSWER_OUTSIDE: &str = "decision answer outside candidates";
pub(crate) const ERR_ANSWER_MISSING: &str = "decision answer missing";

/// Wire body of `POST /api/decision/next`.
///
/// Mirrors `kumo_client::decision::DecisionNextRequest` field for field
/// (same JSON names). The DTO is not in the frozen `kumo-proto` set on
/// purpose: this is an internal, loopback-only channel, not a UI contract.
#[derive(Debug, Deserialize)]
pub(crate) struct DecisionNextRequest {
    bot_id: String,
    goal: String,
    model: String,
    threshold_pct: u8,
    vault_key: String,
    candidates: Vec<DecisionCandidate>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DecisionCandidate {
    token: String,
    name: String,
    role: String,
}

/// Answer one closed-set decision question for a relay.
///
/// Status contract:
/// - `401` when the bearer token is absent or wrong (no provider call runs).
/// - `400` when the body is malformed or a required field is empty.
/// - `200` + `{ choice, confidence, reason_code }` when the model picked one
///   of the caller's candidates.
/// - `200` + `{ error }` for every "no decision available" case: missing
///   Vault key, provider failure, or an answer outside the closed set.
pub async fn decide_next(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(raw): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    // Authorization first: a bad body must not outrank a missing token, and
    // an unauthorized caller must never reach the provider.
    let presented = bearer_token(&headers)
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, ERR_UNAUTHORIZED))?;
    if !token_matches(presented) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, ERR_UNAUTHORIZED));
    }

    let req: DecisionNextRequest = serde_json::from_value(raw)
        .map_err(|err| ApiError::bad_request(format!("invalid decision request: {err}")))?;
    validate_request(&req)?;

    let provider_endpoint =
        std::env::var(DECISION_PROVIDER_ENDPOINT_ENV)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

    // A missing (or empty) Vault key is a normal, non-fatal state: the
    // decision layer is opt-in, so the answer is a stable code, not an error.
    let key = match state.vault.get_secret(req.vault_key.trim())? {
        Some(value) if !value.trim().is_empty() => value,
        _ => {
            debug!(
                bot_id = %req.bot_id,
                vault_key = %req.vault_key.trim(),
                "decision gate: no key configured"
            );
            return Ok(Json(json!({ "error": ERR_KEY_MISSING })));
        }
    };

    let mut client = DecisionClient::new(key)
        .with_model(req.model.trim())
        .with_timeout(DECISION_PROVIDER_TIMEOUT);
    if let Some(endpoint) = provider_endpoint {
        client = client.with_endpoint(endpoint);
    }

    let question = choice_question(&req);
    debug!(
        bot_id = %req.bot_id,
        candidate_count = req.candidates.len(),
        model = %req.model.trim(),
        "decision gate: request"
    );

    let outcome = client.decide(req.goal.trim(), std::slice::from_ref(&question)).await;

    match outcome {
        Ok(response) => {
            let answer = match response.answers.into_iter().next() {
                Some(answer) => answer,
                None => return Ok(Json(json!({ "error": ERR_ANSWER_MISSING }))),
            };
            match answer.choice {
                Some(token) if req.candidates.iter().any(|c| c.token == token) => {
                    Ok(Json(json!({
                        "choice": token,
                        "confidence": clamp_unit(answer.confidence),
                        "reason_code": "choice",
                    })))
                }
                // The model may answer with a token the caller never offered
                // (or none at all). Fail closed: never resolve by guessing.
                Some(_) => Ok(Json(json!({ "error": ERR_ANSWER_OUTSIDE }))),
                None => Ok(Json(json!({ "error": ERR_ANSWER_MISSING }))),
            }
        }
        Err(err) => {
            // Counts only: a provider body may repeat screen text.
            debug!(error = %err, "decision gate: provider call failed");
            Ok(Json(json!({
                "error": if matches!(err, DecisionError::Unavailable) {
                    ERR_KEY_MISSING
                } else {
                    ERR_PROVIDER_FAILED
                }
            })))
        }
    }
}

/// Field checks that must fail *before* any provider call.
///
/// `threshold_pct` is validated for range but never applied here: the
/// threshold is the caller's decision, not this gate's.
fn validate_request(req: &DecisionNextRequest) -> Result<(), ApiError> {
    if req.bot_id.trim().is_empty() {
        return Err(ApiError::bad_request("bot_id must not be empty"));
    }
    if req.goal.trim().is_empty() {
        return Err(ApiError::bad_request("goal must not be empty"));
    }
    if req.model.trim().is_empty() {
        return Err(ApiError::bad_request("model must not be empty"));
    }
    if req.vault_key.trim().is_empty() {
        return Err(ApiError::bad_request("vault_key must not be empty"));
    }
    if req.threshold_pct > 100 {
        return Err(ApiError::bad_request("threshold_pct must be 0..=100"));
    }
    if req.candidates.is_empty() {
        return Err(ApiError::bad_request("candidates must not be empty"));
    }
    if req.candidates.len() > MAX_CHOICE_OPTIONS {
        return Err(ApiError::bad_request(format!(
            "at most {MAX_CHOICE_OPTIONS} candidates are accepted"
        )));
    }
    for candidate in &req.candidates {
        if candidate.token.trim().is_empty() {
            return Err(ApiError::bad_request("candidate token must not be empty"));
        }
        if candidate.name.trim().is_empty() {
            return Err(ApiError::bad_request("candidate name must not be empty"));
        }
    }
    Ok(())
}

/// Build the one `choice` question: the caller already narrowed the set,
/// this gate only transports it.
fn choice_question(req: &DecisionNextRequest) -> DecisionQuestion {
    DecisionQuestion::Choice {
        id: NEXT_ACTION_QUESTION_ID.to_string(),
        instructions: format!(
            "Pick the single element that best advances this goal: {}",
            req.goal.trim()
        ),
        criteria: req
            .candidates
            .iter()
            .map(|candidate| {
                (
                    candidate.token.clone(),
                    format!("{} ({})", candidate.name.trim(), candidate.role.trim()),
                )
            })
            .collect(),
    }
}

/// The presented token from `Authorization: Bearer <token>`.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case(AUTH_SCHEME) {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then_some(token)
}

/// Constant-time comparison against the daemon's channel token.
fn token_matches(presented: &str) -> bool {
    constant_time_eq(presented.as_bytes(), kumo_mcp::proxy::decision_token().as_bytes())
}

/// Byte-wise compare without an early exit, so a wrong token cannot be
/// recovered by a timing oracle on the loopback gate.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Clamp a wire confidence into `0..=1`, mapping non-finite values to 0.
fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, OnceLock};
    use std::time::Instant;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::post;
    use axum::Router;
    use kumo_agent::{AgentConfig, AgentLoop};
    use kumo_bots::BotManager;
    use kumo_external::ExternalAgentManager;
    use kumo_hooks::PluginManager;
    use kumo_mcp::McpManager;
    use kumo_memory::{MemoryConfig, MemoryEngine};
    use kumo_proto::{EventEnvelope, SetVaultKeyRequest};
    use kumo_provider::{ProviderInstallManager, ProviderLoginManager};
    use kumo_security::{ApprovalGate, ComputerControl, Vault};
    use kumo_store::Db;
    use tokio::sync::broadcast;
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::*;
    use crate::build_router_with_static_dir;
    use crate::computer::ComputerSessionManager;

    const VAULT_KEY: &str = "gemini_decision";

    /// Serializes the two tests that mutate the provider endpoint variable
    /// (nothing else in this crate's test binary reads it).
    fn endpoint_env_lock() -> &'static tokio::sync::Mutex<()> {
        static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
    }

    /// RAII guard for `KUMO_DECISION_ENDPOINT` (restores on drop, panic
    /// included) — the same shape the existing driver-env tests use.
    struct ProviderEndpointGuard {
        prior: Option<std::ffi::OsString>,
    }

    impl ProviderEndpointGuard {
        fn set_to(url: &str) -> Self {
            let prior = std::env::var_os(DECISION_PROVIDER_ENDPOINT_ENV);
            std::env::set_var(DECISION_PROVIDER_ENDPOINT_ENV, url);
            Self { prior }
        }
    }

    impl Drop for ProviderEndpointGuard {
        fn drop(&mut self) {
            match &self.prior {
                Some(value) => std::env::set_var(DECISION_PROVIDER_ENDPOINT_ENV, value),
                None => std::env::remove_var(DECISION_PROVIDER_ENDPOINT_ENV),
            }
        }
    }

    /// Router + temp dir. Dropping the harness removes the temp dir.
    struct TestGate {
        router: Router,
        temp_dir: PathBuf,
    }

    impl Drop for TestGate {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.temp_dir);
        }
    }

    async fn gate_with_vault_key(seed_key: Option<&str>) -> TestGate {
        let temp_dir = std::env::temp_dir().join(format!(
            "kumo_decision_gate_{}",
            Uuid::new_v4().simple()
        ));
        let plugins_dir = temp_dir.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();

        let db = Db::open_in_memory().unwrap();
        let vault = Vault::open(temp_dir.join("vault.json"), Some("test-master-key")).unwrap();
        if let Some(value) = seed_key {
            vault
                .set_secret(SetVaultKeyRequest {
                    key_name: VAULT_KEY.to_string(),
                    secret_value: value.to_string(),
                    provider_hint: None,
                })
                .unwrap();
        }
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(64);
        let approval_gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let plugin_manager = PluginManager::new(
            &plugins_dir,
            db.clone(),
            vault.clone(),
            approval_gate.clone(),
            event_tx.clone(),
        );
        let memory = MemoryEngine::new(
            db.clone(),
            plugin_manager.clone(),
            event_tx.clone(),
            MemoryConfig::default(),
        );
        let bot_manager = BotManager::new(db.clone(), event_tx.clone());
        let mcp_manager = McpManager::new();
        let external_agents =
            ExternalAgentManager::new(vault.clone(), approval_gate.clone(), &temp_dir, db.clone());
        let agent_loop = AgentLoop::new(
            db.clone(),
            vault.clone(),
            approval_gate.clone(),
            plugin_manager.clone(),
            memory.clone(),
            bot_manager.clone(),
            event_tx.clone(),
            &temp_dir,
            AgentConfig::default(),
        );
        let computer_control = Arc::new(ComputerControl::new());
        let state = AppState {
            db,
            vault: vault.clone(),
            approval_gate,
            plugin_manager,
            memory,
            bot_manager,
            agent_loop,
            mcp_manager,
            external_agents,
            quota_prober: None,
            provider_login: ProviderLoginManager::new(vault),
            provider_install: ProviderInstallManager::new(),
            event_tx,
            started_at: Instant::now(),
            server_limits: crate::ServerLimits::default(),
            computer_control: Some(computer_control.clone()),
            computer_sessions: ComputerSessionManager::new(Some(computer_control)),
        };
        let router = build_router_with_static_dir(state, None);
        TestGate { router, temp_dir }
    }

    /// Fake Decisions API: counts hits and answers one `choice` (or a status).
    async fn fake_provider(
        status: StatusCode,
    ) -> (String, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/decisions",
                post(
                    move |axum::extract::State(hits): axum::extract::State<Arc<AtomicUsize>>| async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        (
                            status,
                            Json(json!({
                                "answers": {
                                    NEXT_ACTION_QUESTION_ID: {
                                        "type": "choice",
                                        "choice": "t2",
                                        "probabilities": {"t1": 0.2, "t2": 0.8},
                                        "confidence": 0.8
                                    }
                                }
                            })),
                        )
                    },
                ),
            )
            .with_state(Arc::clone(&hits));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}/decisions"), hits, task)
    }

    fn valid_body() -> Value {
        json!({
            "bot_id": "bot_decision_1",
            "goal": "open the settings pane",
            "model": "gemini-decision-1",
            "threshold_pct": 60,
            "vault_key": VAULT_KEY,
            "candidates": [
                {"token": "t1", "name": "Settings button", "role": "button"},
                {"token": "t2", "name": "Files pane", "role": "list"}
            ]
        })
    }

    fn request_with(token: Option<&str>, body: Value) -> Request<Body> {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/decision/next")
            .header("content-type", "application/json");
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        builder.body(Body::from(body.to_string())).unwrap()
    }

    async fn body_json(response: axum::response::Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn valid_token_and_body_returns_the_decision_json() {
        let _lock = endpoint_env_lock().lock().await;
        let (url, hits, provider) = fake_provider(StatusCode::OK).await;
        let _env = ProviderEndpointGuard::set_to(&url);
        let gate = gate_with_vault_key(Some("fake-provider-key")).await;

        let token = kumo_mcp::proxy::decision_token().to_string();
        let response = gate
            .router
            .clone()
            .oneshot(request_with(Some(&token), valid_body()))
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["choice"], json!("t2"));
        assert!((body["confidence"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        assert_eq!(body["reason_code"], json!("choice"));
        assert_eq!(body["error"], Value::Null);
        assert_eq!(hits.load(Ordering::SeqCst), 1, "exactly one provider call");
        provider.abort();
    }

    #[tokio::test]
    async fn missing_or_wrong_token_is_401_and_no_decision_runs() {
        let _lock = endpoint_env_lock().lock().await;
        let (url, hits, provider) = fake_provider(StatusCode::OK).await;
        let _env = ProviderEndpointGuard::set_to(&url);
        let gate = gate_with_vault_key(Some("fake-provider-key")).await;

        let response = gate
            .router
            .clone()
            .oneshot(request_with(None, valid_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(response).await["error"], json!(ERR_UNAUTHORIZED));

        let response = gate
            .router
            .clone()
            .oneshot(request_with(Some("definitely-not-the-token"), valid_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(response).await["error"], json!(ERR_UNAUTHORIZED));

        assert_eq!(hits.load(Ordering::SeqCst), 0, "no provider call on 401");
        provider.abort();
    }

    #[tokio::test]
    async fn missing_vault_key_answers_a_stable_error_body_without_a_call() {
        let _lock = endpoint_env_lock().lock().await;
        let (url, hits, provider) = fake_provider(StatusCode::OK).await;
        let _env = ProviderEndpointGuard::set_to(&url);
        let gate = gate_with_vault_key(None).await;

        let token = kumo_mcp::proxy::decision_token().to_string();
        let response = gate
            .router
            .clone()
            .oneshot(request_with(Some(&token), valid_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["error"], json!(ERR_KEY_MISSING));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "no key, no provider call");
        provider.abort();
    }

    #[tokio::test]
    async fn provider_failure_answers_a_stable_error_body_not_a_panic() {
        let _lock = endpoint_env_lock().lock().await;
        let (url, hits, provider) = fake_provider(StatusCode::INTERNAL_SERVER_ERROR).await;
        let _env = ProviderEndpointGuard::set_to(&url);
        let gate = gate_with_vault_key(Some("fake-provider-key")).await;

        let token = kumo_mcp::proxy::decision_token().to_string();
        let response = gate
            .router
            .clone()
            .oneshot(request_with(Some(&token), valid_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["error"], json!(ERR_PROVIDER_FAILED));
        assert_eq!(hits.load(Ordering::SeqCst), 1, "the call was attempted once");
        provider.abort();
    }

    #[tokio::test]
    async fn missing_fields_are_400() {
        let gate = gate_with_vault_key(Some("fake-provider-key")).await;
        let token = kumo_mcp::proxy::decision_token().to_string();

        let response = gate
            .router
            .clone()
            .oneshot(request_with(Some(&token), json!({"bot_id": "bot_1"})))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let mut body = valid_body();
        body["candidates"] = json!([]);
        let response = gate
            .router
            .clone()
            .oneshot(request_with(Some(&token), body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn bearer_parsing_is_case_insensitive_and_strict() {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer abc".parse().unwrap());
        assert_eq!(bearer_token(&headers), Some("abc"));

        headers.insert(header::AUTHORIZATION, "bearer   abc  ".parse().unwrap());
        assert_eq!(bearer_token(&headers), Some("abc"));

        headers.insert(header::AUTHORIZATION, "Bearer".parse().unwrap());
        assert_eq!(bearer_token(&headers), None);

        headers.insert(header::AUTHORIZATION, "Basic abc".parse().unwrap());
        assert_eq!(bearer_token(&headers), None);
    }

    #[test]
    fn constant_time_compare_matches_only_identical_tokens() {
        assert!(constant_time_eq(b"token-123", b"token-123"));
        assert!(!constant_time_eq(b"token-123", b"token-124"));
        assert!(!constant_time_eq(b"token-123", b"token-12"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn threshold_is_validated_but_never_applied_by_the_gate() {
        let mut req: DecisionNextRequest = serde_json::from_value(valid_body()).unwrap();
        assert!(validate_request(&req).is_ok());
        req.threshold_pct = 101;
        assert!(matches!(
            validate_request(&req),
            Err(ApiError {
                status: StatusCode::BAD_REQUEST,
                ..
            })
        ));
        // A low-but-valid threshold still produces a normal question: the
        // gate carries the value, the caller enforces it.
        req.threshold_pct = 1;
        assert_eq!(choice_question(&req).wire_type(), "choice");
    }
}
