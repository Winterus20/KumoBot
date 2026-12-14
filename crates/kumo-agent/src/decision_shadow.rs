//! Shadow decision layer: recommendations only, never actions.
//!
//! This module is the measurement arm of the decision-layer plan
//! (`brain/research/2026-12-14-karar-katmani-oruntuleri.md` §5): the cheap
//! closed-set decision is asked for an opinion, the recommendation is logged
//! against what the main model actually did, and **nothing is executed**.
//! There is no approval path here, no `risk` argument, and no token minting:
//!
//! - `element_token` freshness comes from a full read; this module only
//!   *names* a candidate token that the executor must resolve against a fresh
//!   read before acting, or drop.
//! - Hard-class actions (send/pay/delete) are filtered out by the caller
//!   **before** candidates are built. A shadow recommendation can therefore
//!   never be mistaken for permission.
//!
//! Failure semantics: [`ShadowDecider::recommend`] never returns `Result`
//! and never panics on a decision failure. A missing key, a timeout, a 5xx or
//! an unusable answer all collapse into [`ShadowResult::Fallback`] and bump
//! the `unavailable` counter, so a shadow call can only ever cost latency,
//! never the turn.
//!
//! Privacy: candidates carry screen labels because the decision API scores
//! them, but nothing in this module stores or logs that text. Stats hold
//! counts only; the single trace line records character counts.

use std::collections::HashSet;
use std::sync::Mutex;

use kumo_provider::{DecisionClient, DecisionError, DecisionQuestion, DecisionResponse, MAX_CHOICE_OPTIONS};

/// Confidence is bucketed into five equal `0.2`-wide buckets for calibration
/// (research §5.2 recommends 0.1 bins; five bins keep ≥20 answers a usable
/// threshold on a shadow run of ~100+ decisions).
const CONFIDENCE_BUCKETS: usize = 5;

/// Character cap for the observation excerpt. This is a *character* cap, not
/// a token cap: a typical UIA excerpt (~3-4k tokens) passes through intact,
/// while a pathological paste cannot turn a 200 ms decision into a multi-second
/// one. The documented 150-250 ms envelope only holds up to ~16K tokens, and
/// `tokens > chars`, so this cap stays inside it.
const MAX_OBSERVATION_CHARS: usize = 16_384;

/// Question id used for the action choice.
const ACTION_QUESTION_ID: &str = "next_action";

/// Which action family a candidate belongs to. The decision layer tunes
/// thresholds per class (research §3.3: one global threshold is the mistake),
/// so the kind travels with the candidate even though this package asks a
/// single threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CandidateKind {
    /// A click-family target.
    Click,
    /// A text-write target.
    Type,
    /// A scroll container or scroll action.
    Scroll,
    /// Anything else (screenshot, wait, escalate).
    Other,
}

impl CandidateKind {
    /// Short wire-friendly name used in the option description.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Type => "type",
            Self::Scroll => "scroll",
            Self::Other => "other",
        }
    }
}

/// One narrowed candidate from the current observation.
///
/// The caller is responsible for narrowing (top-K + type filter) and for
/// filtering hard-class elements out before building this list; this module
/// accepts at most [`MAX_CHOICE_OPTIONS`] and falls back beyond that instead
/// of silently truncating (truncation is how the wrong element gets picked).
#[derive(Debug, Clone)]
pub struct ShadowCandidate {
    /// `element_token`-style id the caller already read. This module never
    /// mints one.
    pub token: String,
    /// The text a human sees for this candidate; the only thing the decision
    /// model scores.
    pub label: String,
    pub kind: CandidateKind,
}

/// Which arm produced a recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowAdapter {
    /// Gemini Decisions API (`gemini-decision-1`).
    Decisions,
    /// Local lexical baseline, used when the decision layer is not configured.
    Heuristic,
}

/// A recommendation. Advisory only: the executor still acts (or asks) on its
/// own terms.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowRecommendation {
    /// Candidate token the shadow layer would have picked. `None` means
    /// "no candidate worth naming"; callers must then let the main model act.
    pub token: Option<String>,
    /// Calibrated confidence in the pick, `0..=1`.
    pub confidence: f32,
    /// Arm that produced this recommendation.
    pub adapter: ShadowAdapter,
}

/// Outcome of one shadow call.
#[derive(Debug, Clone, PartialEq)]
pub enum ShadowResult {
    /// Confidence met the threshold; `token` names the shadow pick.
    Recommend(ShadowRecommendation),
    /// No usable decision (below threshold, API failure, unusable input).
    /// The main model decides; nothing was executed.
    Fallback,
}

/// Agreement counters for a shadow run. Counts only — no screen text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShadowStats {
    /// Shadow calls attempted.
    pub calls: u64,
    /// Calls where the shadow pick matched the actual action.
    pub agreements: u64,
    /// Calls that answered but disagreed with the actual action.
    pub disagreements: u64,
    /// Calls that could not produce a usable decision (missing key, timeout,
    /// 4xx/5xx, malformed answer, unusable candidate list).
    pub unavailable: u64,
    /// Confidence distribution over five `0.2`-wide buckets for calibration.
    pub confidence_buckets: [u64; CONFIDENCE_BUCKETS],
}

impl ShadowStats {
    /// Agreement rate over answered calls; `None` until at least one
    /// agreement or disagreement was observed (an API outage must not read
    /// as a 0% hit rate).
    pub fn hit_rate(&self) -> Option<f32> {
        let answered = self.agreements + self.disagreements;
        if answered == 0 {
            None
        } else {
            Some(self.agreements as f32 / answered as f32)
        }
    }
}

/// Shadow decision layer. Holds counters and, when opted in, one decision
/// client. Cheap to construct: no client means heuristic-only.
pub struct ShadowDecider {
    client: Option<DecisionClient>,
    stats: Mutex<ShadowStats>,
}

impl ShadowDecider {
    /// Heuristic-only arm: no network, no key, no screen text leaves the
    /// process. Useful as the shadow baseline the API arm is compared against.
    pub fn heuristic() -> Self {
        Self {
            client: None,
            stats: Mutex::new(ShadowStats::default()),
        }
    }

    /// Decision-API arm. An empty key is allowed; every call then yields
    /// [`DecisionError::Unavailable`] and a counted fallback.
    pub fn with_client(client: DecisionClient) -> Self {
        Self {
            client: Some(client),
            stats: Mutex::new(ShadowStats::default()),
        }
    }

    /// Snapshot of the counters.
    pub fn stats(&self) -> ShadowStats {
        *self.lock_stats()
    }

    /// Ask for a recommendation. Never executes, never returns `Err`, never
    /// panics: every failure path is [`ShadowResult::Fallback`].
    pub async fn recommend(
        &self,
        goal: &str,
        observation_excerpt: &str,
        candidates: &[ShadowCandidate],
        threshold: f32,
    ) -> ShadowResult {
        self.mutate_stats(|stats| stats.calls += 1);

        let Some(usable) = usable_candidates(candidates) else {
            return self.on_unusable_input();
        };

        // Privacy: lengths only. The labels below are the only screen text
        // that leaves the process, and only inside the API payload.
        tracing::debug!(
            goal_chars = goal.chars().count(),
            excerpt_chars = observation_excerpt.chars().count(),
            candidate_count = usable.len(),
            "shadow decision request"
        );

        let input = build_input(goal, observation_excerpt);
        match &self.client {
            None => self.recommend_heuristic(goal, &usable, threshold),
            Some(client) => {
                let question = action_question(&usable);
                match client.decide(&input, std::slice::from_ref(&question)).await {
                    Ok(response) => self.settle_from_response(&usable, response, threshold),
                    Err(err) => self.on_decision_error(&err),
                }
            }
        }
    }

    /// Record whether the shadow pick matched what actually happened.
    ///
    /// `(None, None)` means no decision was in play and counts nothing; a
    /// named pick against no action is a disagreement, because the main model
    /// chose to do something else (or to act where the shadow said not to).
    pub fn observe_agreement(&mut self, recommended: Option<&str>, actual: Option<&str>) {
        let delta = match (recommended, actual) {
            (None, None) => return,
            (Some(recommended), Some(actual)) if recommended == actual => Agreement::Hit,
            _ => Agreement::Miss,
        };
        self.mutate_stats(|stats| match delta {
            Agreement::Hit => stats.agreements += 1,
            Agreement::Miss => stats.disagreements += 1,
        });
    }

    fn on_unusable_input(&self) -> ShadowResult {
        self.mutate_stats(|stats| stats.unavailable += 1);
        ShadowResult::Fallback
    }

    /// Any decision-layer failure is a fallback signal, never a turn failure
    /// and never a silent switch to another adapter (a heuristic pick would
    /// be misattributed in the measurement).
    fn on_decision_error(&self, err: &DecisionError) -> ShadowResult {
        tracing::debug!(
            reason = decision_error_label(err),
            "shadow decision unavailable"
        );
        self.mutate_stats(|stats| stats.unavailable += 1);
        ShadowResult::Fallback
    }

    fn settle_from_response(
        &self,
        usable: &[&ShadowCandidate],
        response: DecisionResponse,
        threshold: f32,
    ) -> ShadowResult {
        let Some(answer) = response
            .answers
            .iter()
            .find(|answer| answer.id == ACTION_QUESTION_ID)
        else {
            return self.on_unusable_input();
        };
        let Some(choice) = answer.choice.as_deref() else {
            return self.on_unusable_input();
        };
        let Some(candidate) = usable.iter().find(|candidate| candidate.token == choice) else {
            // A key we never offered cannot be resolved to a candidate, and
            // guessing one would be exactly the silent-wrong-click failure
            // the gate exists to prevent.
            return self.on_unusable_input();
        };
        self.settle(
            &candidate.token,
            answer.confidence,
            ShadowAdapter::Decisions,
            threshold,
        )
    }

    fn recommend_heuristic(
        &self,
        goal: &str,
        usable: &[&ShadowCandidate],
        threshold: f32,
    ) -> ShadowResult {
        let goal_terms = terms(goal);
        let mut best: Option<(&ShadowCandidate, f32)> = None;
        for candidate in usable {
            let label_terms = terms(&candidate.label);
            if label_terms.is_empty() {
                continue;
            }
            let overlap = label_terms.intersection(&goal_terms).count();
            let score = overlap as f32 / label_terms.len() as f32;
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((candidate, score));
            }
        }

        match best {
            Some((candidate, score)) if score > 0.0 => {
                self.settle(&candidate.token, score, ShadowAdapter::Heuristic, threshold)
            }
            // No lexical evidence at all: do not name a candidate, do not
            // record a confidence (there is none).
            _ => ShadowResult::Fallback,
        }
    }

    /// Threshold rule shared by both arms: the exact threshold counts as a
    /// recommendation (`>=`), and a non-finite threshold can never pass.
    fn settle(
        &self,
        token: &str,
        confidence: f32,
        adapter: ShadowAdapter,
        threshold: f32,
    ) -> ShadowResult {
        let confidence = sanitize_unit(confidence);
        self.mutate_stats(|stats| {
            stats.confidence_buckets[bucket_index(confidence)] += 1;
        });
        if !threshold.is_finite() || confidence < threshold {
            return ShadowResult::Fallback;
        }
        ShadowResult::Recommend(ShadowRecommendation {
            token: Some(token.to_string()),
            confidence,
            adapter,
        })
    }

    fn lock_stats(&self) -> std::sync::MutexGuard<'_, ShadowStats> {
        self.stats
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn mutate_stats(&self, mutate: impl FnOnce(&mut ShadowStats)) {
        let mut stats = self.lock_stats();
        mutate(&mut stats);
    }
}

impl std::fmt::Debug for ShadowDecider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShadowDecider")
            .field("adapter", &self.client.as_ref().map(|_| ShadowAdapter::Decisions))
            .field("stats", &self.stats())
            .finish()
    }
}

enum Agreement {
    Hit,
    Miss,
}

/// Drop candidates the decision model could not score (no id, no label) and
/// reject lists that are empty, oversized or ambiguous. `None` means "no
/// usable decision", which the caller records as unavailable.
fn usable_candidates(candidates: &[ShadowCandidate]) -> Option<Vec<&ShadowCandidate>> {
    if candidates.is_empty() || candidates.len() > MAX_CHOICE_OPTIONS {
        return None;
    }
    let usable: Vec<&ShadowCandidate> = candidates
        .iter()
        .filter(|candidate| {
            !candidate.token.trim().is_empty() && !candidate.label.trim().is_empty()
        })
        .collect();
    if usable.is_empty() {
        return None;
    }
    let mut seen = HashSet::with_capacity(usable.len());
    if !usable
        .iter()
        .all(|candidate| seen.insert(candidate.token.as_str()))
    {
        // Duplicate option ids collapse in the request map, so one candidate
        // would silently lose its option.
        return None;
    }
    Some(usable)
}

fn action_question(usable: &[&ShadowCandidate]) -> DecisionQuestion {
    DecisionQuestion::Choice {
        id: ACTION_QUESTION_ID.to_string(),
        instructions: "Which candidate element should be used next to make progress toward the stated goal?"
            .to_string(),
        criteria: usable
            .iter()
            .map(|candidate| {
                (
                    candidate.token.clone(),
                    format!("{} (kind: {})", candidate.label, candidate.kind.as_str()),
                )
            })
            .collect(),
    }
}

fn build_input(goal: &str, observation_excerpt: &str) -> String {
    let excerpt = truncate_chars(observation_excerpt, MAX_OBSERVATION_CHARS);
    if excerpt.is_empty() {
        format!("Goal: {goal}")
    } else {
        format!("Goal: {goal}\n\nObservation excerpt:\n{excerpt}")
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut truncated: String = text.chars().take(max_chars).collect();
    truncated.push_str("\n[...truncated]");
    truncated
}

fn sanitize_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn bucket_index(confidence: f32) -> usize {
    let confidence = sanitize_unit(confidence);
    ((confidence * CONFIDENCE_BUCKETS as f32) as usize).min(CONFIDENCE_BUCKETS - 1)
}

/// Words a goal and a label can share without any evidence of a match.
const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "into", "onto", "from", "this", "that", "these", "those",
    "open", "click", "press", "select", "then", "next", "menu", "item", "items", "button",
    "buttons", "should", "which", "what", "make", "use", "using", "toward", "towards",
];

fn terms(text: &str) -> HashSet<String> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .map(str::to_lowercase)
        .filter(|word| !STOPWORDS.contains(&word.as_str()))
        .collect()
}

fn decision_error_label(err: &DecisionError) -> &'static str {
    match err {
        DecisionError::Unavailable => "unavailable",
        DecisionError::Timeout => "timeout",
        DecisionError::Transport(_) => "transport",
        DecisionError::ClientError { .. } => "client_error",
        DecisionError::ServerError { .. } => "server_error",
        DecisionError::BadResponse(_) => "bad_response",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_provider::{DecisionAnswer, DEFAULT_DECISION_TIMEOUT};

    fn candidate(token: &str, label: &str, kind: CandidateKind) -> ShadowCandidate {
        ShadowCandidate {
            token: token.to_string(),
            label: label.to_string(),
            kind,
        }
    }

    fn response_with_choice(choice: &str, confidence: f32) -> DecisionResponse {
        DecisionResponse {
            answers: vec![DecisionAnswer {
                id: ACTION_QUESTION_ID.to_string(),
                choice: Some(choice.to_string()),
                probability: confidence,
                confidence,
                yes: None,
                score: None,
            }],
            input_tokens: 0,
        }
    }

    fn usable(candidates: &[ShadowCandidate]) -> Vec<&ShadowCandidate> {
        usable_candidates(candidates).expect("candidates are usable")
    }

    #[test]
    fn exact_threshold_recommends_and_a_hair_above_falls_back() {
        let decider = ShadowDecider::heuristic();
        let candidates = [
            candidate("t1", "Settings page", CandidateKind::Click),
            candidate("t2", "Files pane", CandidateKind::Click),
        ];
        let usable = usable(&candidates);
        let response = response_with_choice("t1", 0.70);

        let at_threshold = decider.settle_from_response(&usable, response.clone(), 0.70);
        match at_threshold {
            ShadowResult::Recommend(recommendation) => {
                assert_eq!(recommendation.token.as_deref(), Some("t1"));
                assert_eq!(recommendation.adapter, ShadowAdapter::Decisions);
                assert!((recommendation.confidence - 0.70).abs() < 1e-6);
            }
            ShadowResult::Fallback => panic!("confidence == threshold must recommend"),
        }

        let above_threshold = decider.settle_from_response(&usable, response, 0.71);
        assert!(matches!(above_threshold, ShadowResult::Fallback));
        assert_eq!(decider.stats().confidence_buckets[bucket_index(0.70)], 2);
    }

    #[test]
    fn unknown_or_missing_choice_counts_as_unavailable() {
        let decider = ShadowDecider::heuristic();
        let candidates = [candidate("t1", "Settings page", CandidateKind::Click)];
        let usable = usable(&candidates);

        let unknown = decider.settle_from_response(&usable, response_with_choice("t9", 0.99), 0.5);
        assert!(matches!(unknown, ShadowResult::Fallback));
        assert_eq!(decider.stats().unavailable, 1);

        let none = ShadowDecider::heuristic();
        let no_choice = DecisionResponse {
            answers: vec![DecisionAnswer {
                id: ACTION_QUESTION_ID.to_string(),
                choice: None,
                probability: 0.0,
                confidence: 0.0,
                yes: Some(0.5),
                score: None,
            }],
            input_tokens: 0,
        };
        let result = none.settle_from_response(&usable, no_choice, 0.5);
        assert!(matches!(result, ShadowResult::Fallback));
        assert_eq!(none.stats().unavailable, 1);
    }

    #[test]
    fn timeout_and_other_errors_are_fallback_signals() {
        let decider = ShadowDecider::heuristic();
        assert!(matches!(
            decider.on_decision_error(&DecisionError::Timeout),
            ShadowResult::Fallback
        ));
        assert!(matches!(
            decider.on_decision_error(&DecisionError::ClientError { status: 429 }),
            ShadowResult::Fallback
        ));
        assert!(matches!(
            decider.on_decision_error(&DecisionError::ServerError { status: 503 }),
            ShadowResult::Fallback
        ));
        assert!(matches!(
            decider.on_decision_error(&DecisionError::BadResponse("x".into())),
            ShadowResult::Fallback
        ));
        assert_eq!(decider.stats().unavailable, 4);
    }

    #[tokio::test]
    async fn missing_key_client_falls_back_without_panicking() {
        let decider = ShadowDecider::with_client(
            DecisionClient::new("")
                .with_endpoint("http://127.0.0.1:1/decisions")
                .with_timeout(DEFAULT_DECISION_TIMEOUT),
        );
        let candidates = [candidate("t1", "Settings page", CandidateKind::Click)];
        let result = decider
            .recommend("open settings", "settings pane is visible", &candidates, 0.5)
            .await;
        assert!(matches!(result, ShadowResult::Fallback));
        let stats = decider.stats();
        assert_eq!(stats.calls, 1);
        assert_eq!(stats.unavailable, 1);
        assert!(stats.hit_rate().is_none());
    }

    #[test]
    fn oversized_or_ambiguous_candidate_lists_fall_back() {
        let decider = ShadowDecider::heuristic();
        let oversized: Vec<ShadowCandidate> = (0..=MAX_CHOICE_OPTIONS)
            .map(|index| candidate(&format!("t{index}"), "Settings page", CandidateKind::Click))
            .collect();
        assert!(usable_candidates(&oversized).is_none());
        assert!(matches!(decider.on_unusable_input(), ShadowResult::Fallback));

        let duplicates = [
            candidate("t1", "Settings page", CandidateKind::Click),
            candidate("t1", "Settings tab", CandidateKind::Click),
        ];
        assert!(usable_candidates(&duplicates).is_none());

        let blank = [candidate("t1", "   ", CandidateKind::Click), candidate("", "Files", CandidateKind::Click)];
        assert!(usable_candidates(&blank).is_none());
    }

    #[test]
    fn heuristic_picks_the_label_that_shares_goal_terms() {
        let decider = ShadowDecider::heuristic();
        let candidates = [
            candidate("t1", "Settings page", CandidateKind::Click),
            candidate("t2", "Inbox messages", CandidateKind::Click),
        ];
        let usable = usable(&candidates);
        let result = decider.recommend_heuristic("open the settings page", &usable, 0.5);
        match result {
            ShadowResult::Recommend(recommendation) => {
                assert_eq!(recommendation.token.as_deref(), Some("t1"));
                assert_eq!(recommendation.adapter, ShadowAdapter::Heuristic);
                assert!((recommendation.confidence - 1.0).abs() < 1e-6);
            }
            ShadowResult::Fallback => panic!("goal/label overlap must recommend"),
        }

        let strong = ShadowDecider::heuristic();
        let result = strong.recommend_heuristic("open the settings page", &usable, 1.01);
        assert!(matches!(result, ShadowResult::Fallback));
    }

    #[test]
    fn heuristic_without_evidence_neither_recommends_nor_buckets() {
        let decider = ShadowDecider::heuristic();
        let candidates = [
            candidate("t1", "Quux", CandidateKind::Click),
            candidate("t2", "Zorp", CandidateKind::Click),
        ];
        let usable = usable(&candidates);
        let result = decider.recommend_heuristic("send the quarterly report", &usable, 0.0);
        assert!(matches!(result, ShadowResult::Fallback));
        assert_eq!(decider.stats().confidence_buckets, [0; CONFIDENCE_BUCKETS]);
    }

    #[test]
    fn confidence_buckets_split_at_twenty_percent_steps() {
        let decider = ShadowDecider::heuristic();
        let candidates = [candidate("t1", "Settings page", CandidateKind::Click)];
        let usable = usable(&candidates);
        for confidence in [0.1_f32, 0.3, 0.5, 0.7, 1.0] {
            let result =
                decider.settle_from_response(&usable, response_with_choice("t1", confidence), 0.0);
            assert!(matches!(result, ShadowResult::Recommend(_)));
        }
        assert_eq!(
            decider.stats().confidence_buckets,
            [1, 1, 1, 1, 1],
            "0.1/0.3/0.5/0.7/1.0 land in one bucket each"
        );
    }

    #[test]
    fn agreement_counters_ignore_double_none() {
        let mut decider = ShadowDecider::heuristic();
        assert!(decider.stats().hit_rate().is_none());

        decider.observe_agreement(None, None);
        assert_eq!(decider.stats().agreements, 0);
        assert_eq!(decider.stats().disagreements, 0);

        decider.observe_agreement(Some("t1"), Some("t1"));
        decider.observe_agreement(Some("t1"), Some("t2"));
        decider.observe_agreement(Some("t1"), None);
        decider.observe_agreement(None, Some("t2"));

        let stats = decider.stats();
        assert_eq!(stats.agreements, 1);
        assert_eq!(stats.disagreements, 3);
        assert!((stats.hit_rate().unwrap() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn observation_cap_truncates_instead_of_shipping_the_whole_window() {
        let goal = "open settings";
        let huge = "x".repeat(MAX_OBSERVATION_CHARS + 500);
        let input = build_input(goal, &huge);
        assert!(input.contains("[...truncated]"));
        assert!(input.chars().count() <= goal.chars().count() + MAX_OBSERVATION_CHARS + 64);

        let short = build_input(goal, "settings pane");
        assert!(short.contains("settings pane"));
        assert!(!short.contains("[...truncated]"));

        let empty = build_input(goal, "");
        assert_eq!(empty, "Goal: open settings");
    }

    #[tokio::test]
    async fn recommendations_never_carry_observation_text_in_debug() {
        let decider = ShadowDecider::heuristic();
        let secret_label = "confidential-payroll.xlsx";
        let candidates = [candidate("t1", secret_label, CandidateKind::Click)];
        let result = decider
            .recommend("open the payroll export", "spreadsheet row 4", &candidates, 0.0)
            .await;
        let rendered = format!("{result:?}");
        assert!(!rendered.contains(secret_label));
        assert!(!rendered.contains("spreadsheet row 4"));
        assert!(rendered.contains("t1"));
        let stats = format!("{:?}", decider.stats());
        assert!(!stats.contains(secret_label));
    }

    #[tokio::test]
    async fn heuristic_recommend_counts_the_call() {
        let decider = ShadowDecider::heuristic();
        let candidates = [candidate("t1", "Settings page", CandidateKind::Click)];
        let result = decider
            .recommend("open the settings page", "settings pane", &candidates, 0.5)
            .await;
        assert!(matches!(result, ShadowResult::Recommend(_)));
        assert_eq!(decider.stats().calls, 1);
        assert_eq!(decider.stats().unavailable, 0);
    }
}
