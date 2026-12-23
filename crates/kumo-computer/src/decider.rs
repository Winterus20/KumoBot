//! Decider backends: cheap closed-set decisions behind one trait.
//!
//! The decision layer never *plans* and never approves. It answers three
//! narrow question shapes — yes/no, single-select, rubric score — that the
//! engine already knows how to consume:
//!
//! - [`LocalHeuristic`] answers a `Choice` from token overlap alone (no
//!   network, no cost) and honestly refuses to answer open-ended questions.
//! - [`GeminiDecisions`] wraps `kumo_provider::decisions` (the only network
//!   client this crate touches) and applies the confidence gate.
//!
//! Two rules hold for every backend: a failure is a **fallback signal** (the
//! caller hands the step back to the main model), and no failure ever carries
//! screen text.

use async_trait::async_trait;
use kumo_provider::decisions::{DecisionAnswer, DecisionClient, DecisionError, DecisionQuestion};
use thiserror::Error;

use crate::normalize::tokens_of;

/// Default confidence gate shared by the backends.
pub const DEFAULT_DECIDER_THRESHOLD: f32 = 0.85;

/// A yes/no question about the observed screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PredicateQuestion {
    /// Caller-defined key; the provider never sees it.
    pub id: String,
    /// Full question text (the provider sees only this, never the id).
    pub instructions: String,
    /// The observation the question is about.
    pub input: String,
}

/// A single-select question over a closed option set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceQuestion {
    /// Caller-defined key; the provider never sees it.
    pub id: String,
    /// Full question text.
    pub instructions: String,
    /// Option id plus the description of when that option applies.
    pub options: Vec<(String, String)>,
    /// The observation the question is about.
    pub input: String,
}

/// A rubric-score question over ordered criteria levels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreQuestion {
    /// Caller-defined key; the provider never sees it.
    pub id: String,
    /// Full question text.
    pub instructions: String,
    /// Ordered rubric levels, lowest first.
    pub criteria: Vec<String>,
    /// The observation the question is about.
    pub input: String,
}

/// Every way a decision attempt can fail. All of them mean "let the main
/// model decide"; none of them carries prompt or screen text.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DecisionFailure {
    /// The layer is not configured (no key, or a backend that cannot judge).
    #[error("decider unavailable")]
    Unavailable,
    /// The per-request deadline expired.
    #[error("decider timed out")]
    Timeout,
    /// Transport failure before a response.
    #[error("decider transport failure")]
    Transport,
    /// The provider rejected the request itself (HTTP 4xx).
    #[error("decider api rejected the request (status {0})")]
    Client(u16),
    /// Provider-side failure (HTTP 5xx).
    #[error("decider api failed (status {0})")]
    Server(u16),
    /// The response did not parse, or the asked question came back missing.
    #[error("decider response unusable")]
    BadResponse,
    /// The answer's confidence/probability did not clear the gate, or the
    /// question was answerable only below the backend's own margin.
    #[error("decider answer below threshold")]
    BelowThreshold,
}

/// One decider implementation: yes/no, single-select, rubric score.
#[async_trait]
pub trait DeciderBackend: Send + Sync {
    /// Stable backend label for telemetry and A/B comparison.
    fn name(&self) -> &'static str;

    /// Answer a yes/no question.
    async fn predicate(&self, question: &PredicateQuestion) -> Result<bool, DecisionFailure>;

    /// Return the winning option id, or [`DecisionFailure::BelowThreshold`]
    /// when the set is too close to call.
    async fn choose(&self, question: &ChoiceQuestion) -> Result<String, DecisionFailure>;

    /// Return a rubric score in `0.0..=1.0`.
    async fn score(&self, question: &ScoreQuestion) -> Result<f32, DecisionFailure>;

    /// Confidence gate this backend applies to its own answers.
    fn threshold(&self) -> f32 {
        DEFAULT_DECIDER_THRESHOLD
    }
}

/// Deterministic, network-free backend: token overlap plus a margin rule.
///
/// It answers exactly the question a lexical matcher can answer — "which of
/// these known options does the observation talk about most clearly" — and
/// refuses everything else. `predicate` and `score` return
/// [`DecisionFailure::Unavailable`] on purpose: a yes/no question or a rubric
/// level cannot be judged from word overlap, and pretending otherwise would
/// silently steer steps with a guess.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalHeuristic;

/// Score floor a heuristic winner must clear.
const HEURISTIC_FLOOR: f32 = 0.5;

/// Lead over the runner-up a heuristic winner must hold.
const HEURISTIC_MARGIN: f32 = 0.15;

#[async_trait]
impl DeciderBackend for LocalHeuristic {
    fn name(&self) -> &'static str {
        "local_heuristic"
    }

    async fn predicate(&self, _question: &PredicateQuestion) -> Result<bool, DecisionFailure> {
        Err(DecisionFailure::Unavailable)
    }

    async fn choose(&self, question: &ChoiceQuestion) -> Result<String, DecisionFailure> {
        let input_tokens = tokens_of(&question.input);
        if input_tokens.is_empty() || question.options.is_empty() {
            return Err(DecisionFailure::BelowThreshold);
        }

        // Coverage of each option's own wording by the input, so a long option
        // cannot win by accident on one shared word.
        let mut scored: Vec<(usize, f32)> = Vec::with_capacity(question.options.len());
        for (index, (_, description)) in question.options.iter().enumerate() {
            let option_tokens = tokens_of(description);
            if option_tokens.is_empty() {
                continue;
            }
            let shared = option_tokens
                .iter()
                .filter(|token| input_tokens.contains(token))
                .count();
            scored.push((index, shared as f32 / option_tokens.len() as f32));
        }
        if scored.is_empty() {
            return Err(DecisionFailure::BelowThreshold);
        }

        // Stable: equal coverage keeps the caller's option order.
        scored.sort_by(|left, right| right.1.total_cmp(&left.1));
        let (best_index, best) = scored[0];
        let second = scored.get(1).map(|(_, score)| *score).unwrap_or(0.0);
        if best >= HEURISTIC_FLOOR && (best - second) >= HEURISTIC_MARGIN {
            return Ok(question.options[best_index].0.clone());
        }
        Err(DecisionFailure::BelowThreshold)
    }

    async fn score(&self, _question: &ScoreQuestion) -> Result<f32, DecisionFailure> {
        Err(DecisionFailure::Unavailable)
    }
}

/// Decisions API backend (`kumo_provider::decisions`).
pub struct GeminiDecisions {
    client: DecisionClient,
    threshold: f32,
}

impl GeminiDecisions {
    /// Wrap a client. `threshold` is the confidence an answer must clear before
    /// it may steer a step; non-finite values fall back to
    /// [`DEFAULT_DECIDER_THRESHOLD`].
    pub fn new(client: DecisionClient, threshold: f32) -> Self {
        let threshold = if threshold.is_finite() {
            threshold.clamp(0.0, 1.0)
        } else {
            DEFAULT_DECIDER_THRESHOLD
        };
        Self { client, threshold }
    }

    async fn ask(
        &self,
        id: &str,
        input: &str,
        question: &DecisionQuestion,
    ) -> Result<DecisionAnswer, DecisionFailure> {
        let response = self
            .client
            .decide(input, std::slice::from_ref(question))
            .await
            .map_err(|err| map_decision_error(&err))?;
        response
            .answers
            .into_iter()
            .find(|answer| answer.id == id)
            .ok_or(DecisionFailure::BadResponse)
    }
}

#[async_trait]
impl DeciderBackend for GeminiDecisions {
    fn name(&self) -> &'static str {
        "gemini_decisions"
    }

    async fn predicate(&self, question: &PredicateQuestion) -> Result<bool, DecisionFailure> {
        let wire = DecisionQuestion::YesNo {
            id: question.id.clone(),
            instructions: question.instructions.clone(),
        };
        let answer = self.ask(&question.id, &question.input, &wire).await?;
        // For a `noul` answer the gate is the calibrated confidence
        // (`max(P(yes), 1 - P(yes))`): a confident "no" must pass the gate too,
        // otherwise the backend could never answer "no".
        confidence_gate(answer.confidence, self.threshold)?;
        let yes = answer.yes.unwrap_or(answer.probability);
        Ok(yes >= 0.5)
    }

    async fn choose(&self, question: &ChoiceQuestion) -> Result<String, DecisionFailure> {
        let wire = DecisionQuestion::Choice {
            id: question.id.clone(),
            instructions: question.instructions.clone(),
            criteria: question.options.clone(),
        };
        let answer = self.ask(&question.id, &question.input, &wire).await?;
        // For a `choice` answer the gate is the winning option's probability.
        validate_choice_answer(
            answer.choice.as_deref(),
            answer.probability,
            self.threshold,
            &question.options,
        )
    }

    async fn score(&self, question: &ScoreQuestion) -> Result<f32, DecisionFailure> {
        let wire = DecisionQuestion::Score {
            id: question.id.clone(),
            instructions: question.instructions.clone(),
            criteria: question.criteria.clone(),
        };
        let answer = self.ask(&question.id, &question.input, &wire).await?;
        confidence_gate(answer.confidence, self.threshold)?;
        let score = answer.score.ok_or(DecisionFailure::BadResponse)?;
        Ok(score.clamp(0.0, 1.0))
    }

    fn threshold(&self) -> f32 {
        self.threshold
    }
}

/// Map one `DecisionError` onto the engine's failure enum.
///
/// Pure and public so the mapping stays testable without a network round trip;
/// the transport message itself is dropped because it can echo request detail.
pub fn map_decision_error(err: &DecisionError) -> DecisionFailure {
    match err {
        DecisionError::Unavailable => DecisionFailure::Unavailable,
        DecisionError::Timeout => DecisionFailure::Timeout,
        DecisionError::Transport(_) => DecisionFailure::Transport,
        DecisionError::ClientError { status } => DecisionFailure::Client(*status),
        DecisionError::ServerError { status } => DecisionFailure::Server(*status),
        DecisionError::BadResponse(_) => DecisionFailure::BadResponse,
    }
}

/// Pure confidence gate: an answer may only steer a step when its calibrated
/// confidence or probability clears the threshold.
pub fn confidence_gate(confidence: f32, threshold: f32) -> Result<(), DecisionFailure> {
    if !confidence.is_finite() || confidence < threshold {
        return Err(DecisionFailure::BelowThreshold);
    }
    Ok(())
}

/// Validate a `choice` decision answer: the probability must clear `threshold`
/// and the returned option ID must exist in `options`.
pub fn validate_choice_answer(
    choice: Option<&str>,
    probability: f32,
    threshold: f32,
    options: &[(String, String)],
) -> Result<String, DecisionFailure> {
    confidence_gate(probability, threshold)?;
    let selected = choice
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or(DecisionFailure::BadResponse)?;
    if !options.iter().any(|(id, _)| id == selected) {
        return Err(DecisionFailure::BadResponse);
    }
    Ok(selected.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(input: &str, options: &[(&str, &str)]) -> ChoiceQuestion {
        ChoiceQuestion {
            id: "next_target".to_string(),
            instructions: "Which element should be used next?".to_string(),
            options: options
                .iter()
                .map(|(id, description)| (id.to_string(), description.to_string()))
                .collect(),
            input: input.to_string(),
        }
    }

    #[tokio::test]
    async fn local_heuristic_picks_the_clear_winner() {
        let question = choice(
            "click the Save button in the toolbar",
            &[("t1", "Save button"), ("t2", "Cancel button")],
        );
        assert_eq!(LocalHeuristic.choose(&question).await, Ok("t1".to_string()));
        assert_eq!(LocalHeuristic.name(), "local_heuristic");
    }

    #[tokio::test]
    async fn local_heuristic_refuses_an_ambiguous_set() {
        // Both options cover a single shared word: no margin, no answer.
        let question = choice("save", &[("t1", "Save file"), ("t2", "Save button")]);
        assert_eq!(
            LocalHeuristic.choose(&question).await,
            Err(DecisionFailure::BelowThreshold)
        );

        // Nothing shared at all.
        let unrelated = choice("cancel", &[("t1", "Save button"), ("t2", "Print dialog")]);
        assert_eq!(
            LocalHeuristic.choose(&unrelated).await,
            Err(DecisionFailure::BelowThreshold)
        );

        // No options, and no input words.
        let empty_options = choice("save", &[]);
        assert_eq!(
            LocalHeuristic.choose(&empty_options).await,
            Err(DecisionFailure::BelowThreshold)
        );
        let empty_input = choice("", &[("t1", "Save button")]);
        assert_eq!(
            LocalHeuristic.choose(&empty_input).await,
            Err(DecisionFailure::BelowThreshold)
        );
    }

    #[tokio::test]
    async fn local_heuristic_is_honest_about_open_ended_questions() {
        let predicate = PredicateQuestion {
            id: "step_done".to_string(),
            instructions: "Is the task finished?".to_string(),
            input: "the window shows a saved document".to_string(),
        };
        assert_eq!(
            LocalHeuristic.predicate(&predicate).await,
            Err(DecisionFailure::Unavailable)
        );
        let score = ScoreQuestion {
            id: "urgency".to_string(),
            instructions: "How urgent is this?".to_string(),
            criteria: vec!["low".to_string(), "high".to_string()],
            input: "a warning dialog".to_string(),
        };
        assert_eq!(
            LocalHeuristic.score(&score).await,
            Err(DecisionFailure::Unavailable)
        );
    }

    #[test]
    fn decision_errors_map_one_to_one() {
        assert_eq!(
            map_decision_error(&DecisionError::Unavailable),
            DecisionFailure::Unavailable
        );
        assert_eq!(
            map_decision_error(&DecisionError::Timeout),
            DecisionFailure::Timeout
        );
        assert_eq!(
            map_decision_error(&DecisionError::Transport("connect refused".to_string())),
            DecisionFailure::Transport
        );
        assert_eq!(
            map_decision_error(&DecisionError::ClientError { status: 429 }),
            DecisionFailure::Client(429)
        );
        assert_eq!(
            map_decision_error(&DecisionError::ServerError { status: 503 }),
            DecisionFailure::Server(503)
        );
        assert_eq!(
            map_decision_error(&DecisionError::BadResponse("no answer".to_string())),
            DecisionFailure::BadResponse
        );
    }

    #[test]
    fn confidence_gate_rejects_low_and_non_finite_values() {
        assert_eq!(confidence_gate(0.90, 0.85), Ok(()));
        assert_eq!(confidence_gate(0.85, 0.85), Ok(()));
        assert_eq!(confidence_gate(0.60, 0.85), Err(DecisionFailure::BelowThreshold));
        assert_eq!(
            confidence_gate(f32::NAN, 0.85),
            Err(DecisionFailure::BelowThreshold),
            "a NaN can never satisfy a threshold"
        );
        assert_eq!(
            confidence_gate(1.0, 0.85),
            Ok(()),
            "a clamped probability of 1 passes"
        );
    }

    #[tokio::test]
    async fn gemini_backend_without_a_key_is_unavailable_and_never_asks_the_api() {
        // An empty key makes `DecisionClient::decide` fail before any request
        // is built, so this proves the mapping without touching the network.
        let backend = GeminiDecisions::new(DecisionClient::new(""), 0.85);
        assert_eq!(backend.threshold(), 0.85);
        assert_eq!(backend.name(), "gemini_decisions");

        let predicate = PredicateQuestion {
            id: "step_done".to_string(),
            instructions: "Is the task finished?".to_string(),
            input: "screen text".to_string(),
        };
        assert_eq!(
            backend.predicate(&predicate).await,
            Err(DecisionFailure::Unavailable)
        );
        let choice = choice("save", &[("t1", "Save button")]);
        assert_eq!(
            backend.choose(&choice).await,
            Err(DecisionFailure::Unavailable)
        );
        let score = ScoreQuestion {
            id: "urgency".to_string(),
            instructions: "How urgent is this?".to_string(),
            criteria: vec!["low".to_string()],
            input: "screen text".to_string(),
        };
        assert_eq!(backend.score(&score).await, Err(DecisionFailure::Unavailable));
    }

    #[test]
    fn gemini_threshold_is_clamped_and_never_nan() {
        let backend = GeminiDecisions::new(DecisionClient::new("key"), f32::NAN);
        assert_eq!(backend.threshold(), DEFAULT_DECIDER_THRESHOLD);
        let backend = GeminiDecisions::new(DecisionClient::new("key"), 2.0);
        assert_eq!(backend.threshold(), 1.0);
        let backend = GeminiDecisions::new(DecisionClient::new("key"), -1.0);
        assert_eq!(backend.threshold(), 0.0);
    }

    #[test]
    fn validate_choice_rejects_hallucinated_and_empty_ids() {
        let options = vec![
            ("t1".to_string(), "Save".to_string()),
            ("t2".to_string(), "Cancel".to_string()),
        ];
        assert_eq!(
            validate_choice_answer(Some("t1"), 0.90, 0.85, &options),
            Ok("t1".to_string())
        );
        assert_eq!(
            validate_choice_answer(Some("t999"), 0.95, 0.85, &options),
            Err(DecisionFailure::BadResponse)
        );
        assert_eq!(
            validate_choice_answer(Some("   "), 0.95, 0.85, &options),
            Err(DecisionFailure::BadResponse)
        );
        assert_eq!(
            validate_choice_answer(None, 0.95, 0.85, &options),
            Err(DecisionFailure::BadResponse)
        );
        assert_eq!(
            validate_choice_answer(Some("t1"), 0.50, 0.85, &options),
            Err(DecisionFailure::BelowThreshold)
        );
    }

    #[tokio::test]
    async fn gemini_choose_rejects_hallucinated_option_id_from_api() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let body = serde_json::json!({
                "answers": {
                    "next_target": {
                        "type": "choice",
                        "choice": "hallucinated_id",
                        "probabilities": { "t1": 0.1, "hallucinated_id": 0.95 },
                        "confidence": 0.95
                    }
                }
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        });

        let client = DecisionClient::new("test-key")
            .with_endpoint(format!("http://{addr}/decisions"));
        let backend = GeminiDecisions::new(client, 0.85);
        let question = choice("save", &[("t1", "Save button"), ("t2", "Cancel button")]);
        assert_eq!(
            backend.choose(&question).await,
            Err(DecisionFailure::BadResponse)
        );
        server.abort();
    }

    #[test]
    fn failures_never_carry_prompt_text() {
        let rendered = format!("{}", DecisionFailure::BadResponse);
        assert!(!rendered.contains("Save button"));
        assert_eq!(format!("{}", DecisionFailure::Client(400)), "decider api rejected the request (status 400)");
        assert_eq!(
            format!("{}", DecisionFailure::BelowThreshold),
            "decider answer below threshold"
        );
    }
}
