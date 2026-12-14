//! Thin HTTP client for the Gemini Decisions API (`v1beta/decisions`).
//!
//! Contract implemented here (Google AI Studio docs, 2026-12-14):
//!
//! ```text
//! POST https://generativelanguage.googleapis.com/v1beta/decisions
//! x-goog-api-key: <key>
//! { "model": "gemini-decision-1",
//!   "input": "...",
//!   "questions": { "<id>": { "type": "noul" | "choice" | "score",
//!                            "instructions": "...",
//!                            "criteria": ... } } }
//! ```
//!
//! `noul` answers carry `noul` (P(yes), clamped by the API into `0.01..=0.99`)
//! and `confidence` (`max(noul, 1 - noul)`); `choice` answers carry `choice`,
//! a `probabilities` map summing to 1 and `confidence` (the winning
//! probability); `score` answers carry a probability-weighted `score`.
//!
//! Two rules shape this module:
//!
//! - **Every failure is a fallback signal.** [`DecisionError`] never aborts a
//!   turn: the caller reads `Err` and hands the decision back to the main
//!   model. There is no retry loop here on purpose — a 3 s deadline is the
//!   whole point of the layer.
//! - **Screen text never reaches the logs.** The request body carries the
//!   observation because the API needs it, but every trace line records only
//!   character counts and question counts, and the API key is redacted from
//!   `Debug`.
//!
//! This module deliberately contains no approval/action semantics: a decision
//! answer is a probability, never a permission.

use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Map, Value};
use thiserror::Error;

use crate::shared_client;

/// Default endpoint for the Decisions API (Beta, `v1beta` only).
pub const DECISIONS_ENDPOINT: &str =
    "https://generativelanguage.googleapis.com/v1beta/decisions";

/// Default decision model.
pub const DEFAULT_DECISION_MODEL: &str = "gemini-decision-1";

/// Default per-request deadline. The layer exists to answer inside a
/// 150-250 ms envelope; anything past this budget is already slower than the
/// main-model turn it would have replaced.
pub const DEFAULT_DECISION_TIMEOUT: Duration = Duration::from_secs(3);

/// Highest number of `choice` options the API accepts.
pub const MAX_CHOICE_OPTIONS: usize = 255;

/// One question in a decision batch.
///
/// Question ids are caller-defined keys: the model never sees them, so every
/// `instructions` value must spell the question out in full.
#[derive(Debug, Clone, PartialEq)]
pub enum DecisionQuestion {
    /// Yes/no question; the answer carries P(yes).
    YesNo { id: String, instructions: String },
    /// Single-select over 2-255 option ids, each with a description of when
    /// it applies. Ids are sorted by the API in UTF-8 order before scoring.
    Choice {
        id: String,
        instructions: String,
        criteria: Vec<(String, String)>,
    },
    /// Ordered rubric levels, lowest first (index 0 is the lowest level).
    Score {
        id: String,
        instructions: String,
        criteria: Vec<String>,
    },
}

impl DecisionQuestion {
    /// Caller-defined question id.
    pub fn id(&self) -> &str {
        match self {
            Self::YesNo { id, .. } | Self::Choice { id, .. } | Self::Score { id, .. } => id,
        }
    }

    /// Wire `type` value (`noul`, `choice`, `score`).
    pub fn wire_type(&self) -> &'static str {
        match self {
            Self::YesNo { .. } => "noul",
            Self::Choice { .. } => "choice",
            Self::Score { .. } => "score",
        }
    }

    fn to_wire(&self) -> Value {
        match self {
            Self::YesNo { instructions, .. } => json!({
                "type": "noul",
                "instructions": instructions,
            }),
            Self::Choice {
                instructions,
                criteria,
                ..
            } => {
                let mut map = Map::new();
                for (option, description) in criteria {
                    map.insert(option.clone(), json!(description));
                }
                json!({
                    "type": "choice",
                    "instructions": instructions,
                    "criteria": Value::Object(map),
                })
            }
            Self::Score {
                instructions,
                criteria,
                ..
            } => json!({
                "type": "score",
                "instructions": instructions,
                "criteria": criteria,
            }),
        }
    }
}

/// One calibrated answer, keyed back to its question id.
#[derive(Debug, Clone, PartialEq)]
pub struct DecisionAnswer {
    /// Question id this answer belongs to.
    pub id: String,
    /// Winning option for `choice` questions; `None` for `noul`/`score`.
    pub choice: Option<String>,
    /// Probability of the top answer: P(yes) for `noul`, the winning
    /// probability for `choice`, the top level's probability for `score`.
    pub probability: f32,
    /// Calibrated 0..=1 confidence in the top answer.
    pub confidence: f32,
    /// P(yes) for `noul` questions; `None` otherwise.
    pub yes: Option<f32>,
    /// Probability-weighted rubric value for `score` questions.
    pub score: Option<f32>,
}

/// Parsed Decisions API response.
#[derive(Debug, Clone, PartialEq)]
pub struct DecisionResponse {
    /// Answers in request order (one per requested question).
    pub answers: Vec<DecisionAnswer>,
    /// `usage.total_input_tokens`; output tokens are always 0 on this API.
    pub input_tokens: u64,
}

/// Every variant is a fallback signal: the caller hands the decision back to
/// the main model. None of them should abort a turn.
#[derive(Debug, Error)]
pub enum DecisionError {
    /// No API key configured (the decision layer is opt-in). Detected before
    /// any request is built, so no screen text leaves the process.
    #[error("decision layer unavailable: no API key configured")]
    Unavailable,
    /// The 3 s (or configured) deadline expired.
    #[error("decision request timed out")]
    Timeout,
    /// Transport failure before an HTTP response (connect, TLS, body read).
    #[error("decision transport error: {0}")]
    Transport(String),
    /// HTTP 4xx: the request itself was rejected; retrying the same body
    /// cannot help.
    #[error("decision api rejected the request (status {status})")]
    ClientError { status: u16 },
    /// HTTP 5xx: provider-side failure.
    #[error("decision api failed (status {status})")]
    ServerError { status: u16 },
    /// The 2xx body did not parse into the documented shape, or a requested
    /// question came back unanswered / mistyped.
    #[error("decision response unusable: {0}")]
    BadResponse(String),
}

/// Thin, stateless client for one Decisions API endpoint.
#[derive(Clone)]
pub struct DecisionClient {
    endpoint: String,
    model: String,
    timeout: Duration,
    api_key: String,
    client: reqwest::Client,
}

impl fmt::Debug for DecisionClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecisionClient")
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("timeout", &self.timeout)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl DecisionClient {
    /// Build a client for the given key. A blank key is kept as-is so
    /// [`DecisionClient::decide`] can fail fast with
    /// [`DecisionError::Unavailable`] instead of sending an unauthenticated
    /// request.
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            endpoint: DECISIONS_ENDPOINT.to_string(),
            model: DEFAULT_DECISION_MODEL.to_string(),
            timeout: DEFAULT_DECISION_TIMEOUT,
            api_key: api_key.into().trim().to_string(),
            client: shared_client().clone(),
        }
    }

    /// Replace the full endpoint URL (tests, proxies, regional endpoints).
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into().trim().to_string();
        self
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = model.into().trim().to_string();
        self
    }

    /// Replace the per-request deadline (the whole request, body included).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Replace the HTTP client (tests that need a different pool/timeout).
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
    }

    /// Evaluate `questions` against one shared `input` in a single call.
    ///
    /// One HTTP round trip, no retry: the caller is expected to fall back to
    /// the main model on any [`DecisionError`].
    pub async fn decide(
        &self,
        input: &str,
        questions: &[DecisionQuestion],
    ) -> Result<DecisionResponse, DecisionError> {
        if self.api_key.is_empty() {
            return Err(DecisionError::Unavailable);
        }

        let body = build_decisions_request_body(&self.model, input, questions);
        // Privacy: character counts only. The payload itself never reaches a
        // log line; it carries the observation text by design.
        tracing::debug!(
            input_chars = input.chars().count(),
            question_count = questions.len(),
            model = %self.model,
            "decisions request"
        );

        let response = self
            .client
            .post(&self.endpoint)
            .header("x-goog-api-key", &self.api_key)
            .timeout(self.timeout)
            .json(&body)
            .send()
            .await
            .map_err(map_transport_error)?;

        let status = response.status().as_u16();
        if !response.status().is_success() {
            tracing::debug!(status, "decisions request rejected");
            return Err(status_error(status));
        }

        let text = response.text().await.map_err(map_transport_error)?;
        parse_response(&text, questions)
    }
}

/// Build the `v1beta/decisions` JSON payload.
///
/// Kept public so callers can hash or size the payload for an audit row
/// without sending it (the observation text itself is never stored there).
pub fn build_decisions_request_body(
    model: &str,
    input: &str,
    questions: &[DecisionQuestion],
) -> Value {
    let mut wire = Map::new();
    for question in questions {
        wire.insert(question.id().to_string(), question.to_wire());
    }
    json!({
        "model": model,
        "input": input,
        "questions": Value::Object(wire),
    })
}

fn map_transport_error(err: reqwest::Error) -> DecisionError {
    if err.is_timeout() {
        DecisionError::Timeout
    } else {
        DecisionError::Transport(err.to_string())
    }
}

fn status_error(status: u16) -> DecisionError {
    if status >= 500 {
        DecisionError::ServerError { status }
    } else {
        DecisionError::ClientError { status }
    }
}

#[derive(Debug, Deserialize)]
struct WireResponse {
    #[serde(default)]
    answers: HashMap<String, WireAnswer>,
    #[serde(default)]
    usage: Option<WireUsage>,
}

#[derive(Debug, Deserialize)]
struct WireUsage {
    #[serde(default)]
    total_input_tokens: u64,
}

#[derive(Debug, Deserialize)]
struct WireAnswer {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    noul: Option<f32>,
    #[serde(default)]
    choice: Option<String>,
    #[serde(default)]
    probabilities: Option<HashMap<String, f32>>,
    #[serde(default)]
    score: Option<f32>,
    #[serde(default)]
    confidence: Option<f32>,
}

fn parse_response(
    body: &str,
    requested: &[DecisionQuestion],
) -> Result<DecisionResponse, DecisionError> {
    let wire: WireResponse = serde_json::from_str(body).map_err(|err| {
        DecisionError::BadResponse(format!("decision response is not valid JSON: {err}"))
    })?;

    let mut answers = Vec::with_capacity(requested.len());
    for question in requested {
        let id = question.id();
        let raw = wire.answers.get(id).ok_or_else(|| {
            DecisionError::BadResponse(format!("decision response has no answer for '{id}'"))
        })?;
        answers.push(parse_answer(question, id, raw)?);
    }

    Ok(DecisionResponse {
        answers,
        input_tokens: wire.usage.map_or(0, |usage| usage.total_input_tokens),
    })
}

fn parse_answer(
    question: &DecisionQuestion,
    id: &str,
    raw: &WireAnswer,
) -> Result<DecisionAnswer, DecisionError> {
    if let Some(kind) = raw.kind.as_deref() {
        if kind != question.wire_type() {
            return Err(DecisionError::BadResponse(format!(
                "decision answer '{id}' has type '{kind}', expected '{}'",
                question.wire_type()
            )));
        }
    }

    match question {
        DecisionQuestion::YesNo { .. } => {
            let yes = raw.noul.ok_or_else(|| {
                DecisionError::BadResponse(format!("decision answer '{id}' has no 'noul' value"))
            })?;
            let yes = clamp_unit(yes);
            let confidence = raw
                .confidence
                .map(clamp_unit)
                .unwrap_or_else(|| yes.max(1.0 - yes));
            Ok(DecisionAnswer {
                id: id.to_string(),
                choice: None,
                probability: yes,
                confidence,
                yes: Some(yes),
                score: None,
            })
        }
        DecisionQuestion::Choice { .. } => {
            let choice = raw.choice.clone().ok_or_else(|| {
                DecisionError::BadResponse(format!("decision answer '{id}' has no 'choice' value"))
            })?;
            let probability = raw
                .probabilities
                .as_ref()
                .and_then(|map| map.get(&choice).copied())
                .map(clamp_unit)
                .unwrap_or_else(|| raw.confidence.map(clamp_unit).unwrap_or(0.0));
            let confidence = raw.confidence.map(clamp_unit).unwrap_or(probability);
            Ok(DecisionAnswer {
                id: id.to_string(),
                choice: Some(choice),
                probability,
                confidence,
                yes: None,
                score: None,
            })
        }
        DecisionQuestion::Score { .. } => {
            let score = raw.score.ok_or_else(|| {
                DecisionError::BadResponse(format!("decision answer '{id}' has no 'score' value"))
            })?;
            let score = if score.is_finite() { score } else { 0.0 };
            let probability = raw
                .probabilities
                .as_ref()
                .map(|map| map.values().copied().fold(0.0_f32, f32::max))
                .map(clamp_unit)
                .unwrap_or(0.0);
            let confidence = raw.confidence.map(clamp_unit).unwrap_or(probability);
            Ok(DecisionAnswer {
                id: id.to_string(),
                choice: None,
                probability,
                confidence,
                yes: None,
                score: Some(score),
            })
        }
    }
}

/// Clamp a wire probability/confidence into `0..=1`, mapping non-finite
/// values (and absent fallbacks) to 0 so a NaN can never satisfy a threshold.
fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use axum::{Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn choice_question() -> DecisionQuestion {
        DecisionQuestion::Choice {
            id: "next_action".into(),
            instructions: "Which candidate should be used next?".into(),
            criteria: vec![
                ("t1".into(), "Settings button".into()),
                ("t2".into(), "Files pane".into()),
            ],
        }
    }

    async fn spawn(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}"), task)
    }

    #[test]
    fn builds_noul_choice_and_score_question_bodies() {
        let body = build_decisions_request_body(
            DEFAULT_DECISION_MODEL,
            "observation text",
            &[
                DecisionQuestion::YesNo {
                    id: "is_defect".into(),
                    instructions: "Is the customer reporting a defect?".into(),
                },
                choice_question(),
                DecisionQuestion::Score {
                    id: "urgency".into(),
                    instructions: "How urgent is this?".into(),
                    criteria: vec!["low".into(), "medium".into(), "high".into()],
                },
            ],
        );

        assert_eq!(body["model"], json!(DEFAULT_DECISION_MODEL));
        assert_eq!(body["input"], json!("observation text"));
        assert_eq!(body["questions"]["is_defect"]["type"], json!("noul"));
        assert_eq!(
            body["questions"]["is_defect"]["instructions"],
            json!("Is the customer reporting a defect?")
        );
        // `noul` questions take no criteria.
        assert!(body["questions"]["is_defect"].get("criteria").is_none());
        assert_eq!(body["questions"]["next_action"]["type"], json!("choice"));
        assert_eq!(
            body["questions"]["next_action"]["criteria"]["t1"],
            json!("Settings button")
        );
        assert_eq!(
            body["questions"]["next_action"]["criteria"]["t2"],
            json!("Files pane")
        );
        assert_eq!(body["questions"]["urgency"]["type"], json!("score"));
        assert_eq!(
            body["questions"]["urgency"]["criteria"],
            json!(["low", "medium", "high"])
        );
    }

    #[test]
    fn parses_noul_and_choice_answers_with_probabilities() {
        let requested = [
            DecisionQuestion::YesNo {
                id: "is_damaged".into(),
                instructions: "Did the item arrive damaged?".into(),
            },
            choice_question(),
        ];
        let body = r#"{
            "answers": {
                "is_damaged": {"type": "noul", "noul": 0.93, "confidence": 0.93},
                "next_action": {
                    "type": "choice",
                    "choice": "t1",
                    "probabilities": {"t1": 0.72, "t2": 0.28},
                    "confidence": 0.72
                }
            },
            "usage": {"total_input_tokens": 152, "total_output_tokens": 0}
        }"#;

        let parsed = parse_response(body, &requested).unwrap();
        assert_eq!(parsed.input_tokens, 152);
        assert_eq!(parsed.answers.len(), 2);

        let yes = &parsed.answers[0];
        assert_eq!(yes.id, "is_damaged");
        assert_eq!(yes.yes, Some(0.93));
        assert!((yes.confidence - 0.93).abs() < 1e-6);
        assert_eq!(yes.choice, None);

        let choice = &parsed.answers[1];
        assert_eq!(choice.id, "next_action");
        assert_eq!(choice.choice.as_deref(), Some("t1"));
        assert!((choice.probability - 0.72).abs() < 1e-6);
        assert!((choice.confidence - 0.72).abs() < 1e-6);
        assert_eq!(choice.yes, None);
    }

    #[test]
    fn noul_answer_derives_confidence_when_field_is_absent() {
        let requested = [DecisionQuestion::YesNo {
            id: "is_spill".into(),
            instructions: "Is there a spill?".into(),
        }];
        let body = r#"{"answers": {"is_spill": {"type": "noul", "noul": 0.03}}}"#;
        let parsed = parse_response(body, &requested).unwrap();
        assert_eq!(parsed.answers[0].yes, Some(0.03));
        assert!((parsed.answers[0].confidence - 0.97).abs() < 1e-6);
        assert_eq!(parsed.input_tokens, 0);
    }

    #[test]
    fn score_answer_carries_value_and_top_probability() {
        let requested = [DecisionQuestion::Score {
            id: "urgency".into(),
            instructions: "How urgent is this?".into(),
            criteria: vec!["low".into(), "high".into()],
        }];
        let body = r#"{"answers": {"urgency": {"type": "score", "score": 0.41,
            "probabilities": {"low": 0.59, "high": 0.41}, "confidence": 0.41}}}"#;
        let parsed = parse_response(body, &requested).unwrap();
        assert_eq!(parsed.answers[0].score, Some(0.41));
        assert!((parsed.answers[0].probability - 0.59).abs() < 1e-6);
    }

    #[test]
    fn missing_or_mistyped_answer_is_a_bad_response() {
        let requested = [choice_question()];

        let missing = r#"{"answers": {"other": {"type": "choice", "choice": "t1"}
            }}"#;
        let err = parse_response(missing, &requested).unwrap_err();
        assert!(matches!(err, DecisionError::BadResponse(_)));

        let mistyped = r#"{"answers": {"next_action": {"type": "noul", "noul": 0.5}}}"#;
        let err = parse_response(mistyped, &requested).unwrap_err();
        assert!(matches!(err, DecisionError::BadResponse(_)));

        let not_json = "service unavailable";
        assert!(matches!(
            parse_response(not_json, &requested).unwrap_err(),
            DecisionError::BadResponse(_)
        ));
    }

    #[tokio::test]
    async fn empty_api_key_is_unavailable_without_a_request() {
        let hits = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/decisions",
                post(|State(hits): State<Arc<AtomicUsize>>| async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    StatusCode::INTERNAL_SERVER_ERROR
                }),
            )
            .with_state(Arc::clone(&hits));

        let (base, server) = spawn(app).await;
        let client = DecisionClient::new("")
            .with_endpoint(format!("{base}/decisions"))
            .with_timeout(Duration::from_millis(200));
        let err = client
            .decide("screen text", &[choice_question()])
            .await
            .unwrap_err();
        assert!(matches!(err, DecisionError::Unavailable));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "no request may be sent");
        server.abort();
    }

    #[tokio::test]
    async fn successful_call_sends_key_and_body_and_parses_answers() {
        type Capture = Arc<Mutex<Option<(Option<String>, Value)>>>;
        let captured: Capture = Arc::new(Mutex::new(None));

        let app = Router::new()
            .route(
                "/decisions",
                post(
                    |State(captured): State<Capture>, headers: HeaderMap, Json(body): Json<Value>| async move {
                        let key = headers
                            .get("x-goog-api-key")
                            .and_then(|value| value.to_str().ok())
                            .map(str::to_string);
                        *captured.lock().unwrap() = Some((key, body));
                        Json(json!({
                            "answers": {
                                "is_damaged": {"type": "noul", "noul": 0.97, "confidence": 0.97},
                                "next_action": {
                                    "type": "choice",
                                    "choice": "t2",
                                    "probabilities": {"t1": 0.2, "t2": 0.8},
                                    "confidence": 0.8
                                }
                            },
                            "usage": {"total_input_tokens": 321, "total_output_tokens": 0}
                        }))
                    },
                ),
            )
            .with_state(Arc::clone(&captured));

        let (base, server) = spawn(app).await;
        let client = DecisionClient::new("test-key")
            .with_endpoint(format!("{base}/decisions"))
            .with_timeout(Duration::from_millis(500));

        let requested = [
            DecisionQuestion::YesNo {
                id: "is_damaged".into(),
                instructions: "Did the item arrive damaged?".into(),
            },
            choice_question(),
        ];
        let parsed = client.decide("observation text", &requested).await.unwrap();
        assert_eq!(parsed.answers[1].choice.as_deref(), Some("t2"));
        assert_eq!(parsed.input_tokens, 321);

        let (key, body) = captured.lock().unwrap().clone().unwrap();
        assert_eq!(key.as_deref(), Some("test-key"));
        assert_eq!(body["input"], json!("observation text"));
        assert_eq!(body["questions"]["next_action"]["type"], json!("choice"));

        server.abort();
    }

    #[tokio::test]
    async fn http_4xx_and_5xx_map_to_distinct_fallback_errors() {
        let app = Router::new()
            .route(
                "/client",
                post(|| async { StatusCode::TOO_MANY_REQUESTS }),
            )
            .route(
                "/server",
                post(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
            );

        let (base, server) = spawn(app).await;
        let err = DecisionClient::new("test-key")
            .with_endpoint(format!("{base}/client"))
            .with_timeout(Duration::from_millis(500))
            .decide("screen text", &[choice_question()])
            .await
            .unwrap_err();
        assert!(matches!(err, DecisionError::ClientError { status: 429 }));

        let err = DecisionClient::new("test-key")
            .with_endpoint(format!("{base}/server"))
            .with_timeout(Duration::from_millis(500))
            .decide("screen text", &[choice_question()])
            .await
            .unwrap_err();
        assert!(matches!(err, DecisionError::ServerError { status: 500 }));

        server.abort();
    }

    #[tokio::test]
    async fn slow_endpoint_maps_to_timeout() {
        let app = Router::new().route(
            "/slow",
            post(|| async {
                tokio::time::sleep(Duration::from_millis(150)).await;
                Json(json!({"answers": {}}))
            }),
        );

        let (base, server) = spawn(app).await;
        let client = DecisionClient::new("test-key")
            .with_endpoint(format!("{base}/slow"))
            .with_timeout(Duration::from_millis(30));

        let err = client.decide("screen text", &[choice_question()]).await.unwrap_err();
        assert!(matches!(err, DecisionError::Timeout));
        server.abort();
    }

    #[tokio::test]
    async fn unreachable_endpoint_maps_to_transport() {
        let client = DecisionClient::new("test-key")
            .with_endpoint("http://127.0.0.1:1/decisions")
            .with_timeout(Duration::from_millis(200));
        let err = client.decide("screen text", &[choice_question()]).await.unwrap_err();
        assert!(matches!(
            err,
            DecisionError::Timeout | DecisionError::Transport(_)
        ));
    }

    #[test]
    fn debug_never_prints_the_api_key() {
        let rendered = format!(
            "{:?}",
            DecisionClient::new("super-secret-key").with_endpoint("https://example.test")
        );
        assert!(!rendered.contains("super-secret-key"));
        assert!(rendered.contains("[REDACTED]"));
    }
}
