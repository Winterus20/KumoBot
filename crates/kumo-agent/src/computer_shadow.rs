//! Live wiring for the shadow measurement arm of the decision layer.
//!
//! [`crate::decision_shadow`] knows how to ask the cheap closed-set decision
//! layer for an opinion and how to score it afterwards. This module is the
//! one that plugs that arm into the real computer path: it narrows the
//! candidate set from an observation the gate already holds, fires the call
//! **off the turn's path**, and scores the answer against the element the
//! main model actually chose.
//!
//! Four rules hold for every line below (research plane,
//! `brain/research/2026-12-14-karar-katmani-oruntuleri.md`):
//!
//! - **Measure, never act.** Nothing here mints an `element_token`, grants
//!   permission, declares `risk` or writes into the turn's messages. A
//!   recommendation is a counter, not a control signal.
//! - **Off the path.** [`ComputerShadow::observe`] hands the work to
//!   `tokio::spawn` and returns immediately; the gate never awaits it and
//!   never keeps the handle. A panic inside the task is contained by tokio
//!   (it lands in the discarded [`JoinHandle`]), so the turn cannot see it.
//! - **Fail closed.** No goal text, no usable candidates, or a pick outside
//!   the narrowed set means *no call at all*, counted as a skip. The
//!   decision layer's own failures (`Unavailable`, timeout, 4xx/5xx,
//!   malformed answer) collapse into `Fallback` inside
//!   [`crate::decision_shadow`] and bump its `unavailable` counter.
//! - **Screen text stays home.** Candidate labels travel inside the request
//!   payload (the decision API needs them); every trace line and every
//!   exported counter records counts only. [`ComputerShadow`]'s `Debug` is
//!   counts plus a boolean, never a label.
//!
//! # Where the goal comes from
//!
//! The goal is the turn's own request text. The computer gate does not hold
//! it: `computer_gate::execute_computer_tool_call` receives the provider, the
//! control port, cancellation, the tool name and the tool arguments — no
//! message history. So the production seam is the
//! [`ShadowRequest::goal`] field, and today the only populated source is the
//! bench/operator knob [`SHADOW_GOAL_ENV`]. Both paths are fail-closed: with
//! neither, every observation lands in [`ShadowSkips::no_goal`] and no
//! request is sent. Threading the turn goal for real is a one-field change
//! at that call site, not a redesign (`tool_exec.rs` holds `ctx`, the turn
//! text itself lives in `turn_loop.rs`).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use kumo_provider::{DecisionClient, MAX_CHOICE_OPTIONS};
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinHandle;

use crate::decision_shadow::{
    CandidateKind, ShadowCandidate, ShadowDecider, ShadowResult, ShadowStats,
};

/// Opt-in flag. Only the exact word `shadow` enables the arm; `off`, unset
/// and anything else leave it disabled. The value is read once per process
/// by [`global`] and once per [`ShadowConfig::from_env`] call elsewhere.
pub const SHADOW_FLAG_ENV: &str = "KUMO_DECISION_SHADOW";

/// Decisions API key. Blank is legal: every call then answers
/// `Unavailable`, which is counted and costs no network round trip.
pub const SHADOW_KEY_ENV: &str = "KUMO_DECISION_KEY";

/// Endpoint override (proxy, regional endpoint, test double).
pub const SHADOW_ENDPOINT_ENV: &str = "KUMO_DECISION_ENDPOINT";

/// Goal text supplied out of band, for bench runs and operator measurement.
///
/// This is a *stopgap*, not the design: the honest goal is the turn's own
/// request text, which the gate cannot reach yet (see the module docs).
pub const SHADOW_GOAL_ENV: &str = "KUMO_DECISION_SHADOW_GOAL";

/// Confidence threshold, fixed for the whole shadow run.
///
/// Research §3.3 (FrugalGPT's per-scene 0.96 vs 0.37) says a single global
/// threshold is the mistake; it is acceptable *only* while nothing acts on
/// the answer. Retuning it mid-run makes coverage and precision
/// incomparable (§5.5), so this is a documented constant, not a knob.
pub const SHADOW_THRESHOLD: f32 = 0.8;

/// Deadline for one decision request. The layer is meant to answer inside a
/// 150-250 ms envelope; anything past a second is already slower than the
/// main-model turn it would have replaced, and the shadow must not keep a
/// task (or a quota unit) alive longer than that.
pub const SHADOW_TIMEOUT: Duration = Duration::from_millis(800);

/// Fixed top-K the run narrows to (research §5.5: the same K, the same type
/// filter and the same ordering for the whole run, or the measurement is not
/// comparable). 200+ options is exactly the catalog-bloat region where
/// closed-set accuracy collapses (§4).
pub const SHADOW_CANDIDATE_LIMIT: usize = 32;

/// Hard API ceiling, mirrored from `kumo-provider`: above this the layer
/// would truncate silently, and truncation is how the wrong element wins.
pub const MAX_SHADOW_CANDIDATES: usize = MAX_CHOICE_OPTIONS;

/// Per-candidate label budget. Long `StaticText` blobs would otherwise
/// dominate the request without adding an option id.
pub const MAX_CANDIDATE_LABEL_CHARS: usize = 160;

/// Whole-excerpt budget. [`crate::decision_shadow`] caps at 16K characters
/// in turn; staying well under it keeps the request inside the documented
/// latency envelope.
pub const MAX_SHADOW_EXCERPT_CHARS: usize = 8_192;

/// Per-line excerpt budget.
const MAX_EXCERPT_LABEL_CHARS: usize = 240;

/// One element as the shadow sees it: exactly what the gate already read.
///
/// Deliberately *not* the gate's [`crate::computer_gate::ElementMeta`]: the
/// shadow takes a token, a label and a role, and nothing else. A value
/// readback (which can hold typed text) is never part of the request.
#[derive(Debug, Clone, Copy)]
pub struct ShadowElementRef<'a> {
    pub token: &'a str,
    pub label: &'a str,
    pub role: &'a str,
}

/// One live measurement request, assembled by the caller from data it
/// already holds. Building it never issues a read.
pub struct ShadowRequest<'a> {
    /// Goal the turn is pursuing, when the caller can reach it. `None` falls
    /// back to the configured [`SHADOW_GOAL_ENV`] text.
    pub goal: Option<&'a str>,
    /// Action family of the call being measured; it narrows the candidate set.
    pub action: CandidateKind,
    /// The pre-action observation's element table, exactly as the caller
    /// already read it. Narrowing and the excerpt happen inside
    /// [`ComputerShadow::observe`] and only once a goal exists, so a
    /// goal-less turn copies no label text at all.
    pub elements: &'a [ShadowElementRef<'a>],
    /// The candidate token the main model actually chose. The measurement is
    /// skipped when this token is not in the narrowed set: a pick outside it
    /// is not comparable, and scoring it would read as a structural 0% hit
    /// rate.
    pub actual_token: &'a str,
}

/// Calls that produced no measurement, and why. Counts only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShadowSkips {
    /// No goal text was reachable: there is nothing to decide against.
    pub no_goal: u64,
    /// The observation carried no usable candidates (blank labels, no
    /// element table, or an empty family filter).
    pub no_candidates: u64,
    /// The model's own pick is not in the narrowed set (family filter,
    /// blank label or hard-class drop), so the answer is not comparable.
    pub actual_not_candidate: u64,
}

impl ShadowSkips {
    /// Total skipped observations.
    pub fn total(&self) -> u64 {
        self.no_goal + self.no_candidates + self.actual_not_candidate
    }
}

/// Process-level configuration for the shadow arm.
#[derive(Debug, Clone, Default)]
pub struct ShadowConfig {
    /// [`flag_enabled`] of [`SHADOW_FLAG_ENV`].
    pub enabled: bool,
    /// Out-of-band goal text ([`SHADOW_GOAL_ENV`]); blank counts as absent.
    pub goal: Option<String>,
    /// Decisions API key ([`SHADOW_KEY_ENV`]); blank is legal.
    pub api_key: String,
    /// Endpoint override ([`SHADOW_ENDPOINT_ENV`]).
    pub endpoint: Option<String>,
}

impl ShadowConfig {
    /// Reads the four environment knobs. Never fails: a missing variable is
    /// the default (off / no goal / blank key / default endpoint).
    pub fn from_env() -> Self {
        Self {
            enabled: flag_enabled(std::env::var(SHADOW_FLAG_ENV).ok().as_deref()),
            goal: trimmed(std::env::var(SHADOW_GOAL_ENV).ok()),
            api_key: std::env::var(SHADOW_KEY_ENV).unwrap_or_default(),
            endpoint: trimmed(std::env::var(SHADOW_ENDPOINT_ENV).ok()),
        }
    }
}

/// `true` only for the exact word `shadow` (surrounding space and case
/// ignored). `off`, `on`, `1` and `true` all leave the arm disabled: an
/// implicit opt-in is how a measurement arm ends up shipping by accident.
pub fn flag_enabled(raw: Option<&str>) -> bool {
    raw.map(str::trim)
        .is_some_and(|value| value.eq_ignore_ascii_case("shadow"))
}

/// The shadow measurement arm: one decider, its counters and its recent
/// snapshot.
///
/// One instance per process is the intended shape ([`global`]); the calls
/// it makes are serialised through one async mutex, which is exactly what
/// keeps a burst of computer steps from turning into a burst of quota
/// units. Serialisation costs *shadow* latency only — nothing waits on it.
pub struct ComputerShadow {
    decider: Arc<AsyncMutex<ShadowDecider>>,
    /// Last settled copy of the decider's counters. `snapshot()` is sync by
    /// design (bench and log call it from anywhere); while a call is in
    /// flight the mirror is at most one decision behind, which is the
    /// documented staleness.
    last_stats: Arc<Mutex<ShadowStats>>,
    skips: Arc<Mutex<ShadowSkips>>,
    goal: Option<String>,
    #[cfg(test)]
    panic_next: std::sync::atomic::AtomicBool,
}

impl ComputerShadow {
    /// Builds the arm from explicit configuration and an explicit decider.
    /// `None` when the flag is off — the absent-instance shape is what
    /// makes "flag off ⇒ zero calls" structural rather than a branch.
    pub fn new(config: ShadowConfig, decider: ShadowDecider) -> Option<Self> {
        if !config.enabled {
            return None;
        }
        Some(Self {
            decider: Arc::new(AsyncMutex::new(decider)),
            last_stats: Arc::new(Mutex::new(ShadowStats::default())),
            skips: Arc::new(Mutex::new(ShadowSkips::default())),
            goal: config.goal.filter(|goal| !goal.trim().is_empty()),
            #[cfg(test)]
            panic_next: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Builds the arm from the environment; `None` when [`SHADOW_FLAG_ENV`]
    /// is off. A blank key is accepted: the decision arm then answers
    /// `Unavailable` for every call and still counts it — never an error,
    /// never a request.
    pub fn from_env() -> Option<Self> {
        let config = ShadowConfig::from_env();
        if !config.enabled {
            return None;
        }
        let decider = decision_arm(&config);
        Self::new(config, decider)
    }

    /// Counters of the decision arm (calls, agreements, disagreements,
    /// unavailable, confidence buckets). Sync by design.
    pub fn snapshot(&self) -> ShadowStats {
        *self
            .last_stats
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Observations that produced no measurement, and why.
    pub fn skips(&self) -> ShadowSkips {
        *self
            .skips
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The threshold this run is scored at.
    pub fn threshold(&self) -> f32 {
        SHADOW_THRESHOLD
    }

    /// Hands one observation to the background measurement arm.
    ///
    /// Returns the task handle so tests can await it; callers on a turn path
    /// **drop it** (dropping detaches, the task runs to completion) and must
    /// never await it. There is no `Result`: the turn cannot be failed by a
    /// measurement.
    pub fn observe(&self, request: ShadowRequest<'_>) -> Option<JoinHandle<()>> {
        let Some(goal) = request
            .goal
            .map(str::trim)
            .filter(|goal| !goal.is_empty())
            .or(self.goal.as_deref())
        else {
            self.note_skip(|skips| skips.no_goal += 1);
            return None;
        };

        // Only now, with a goal in hand, is screen text copied: narrowing
        // builds labels and the excerpt joins them.
        let candidates = narrow_candidates(request.action, request.elements);
        if candidates.is_empty() || candidates.len() > MAX_SHADOW_CANDIDATES {
            self.note_skip(|skips| skips.no_candidates += 1);
            return None;
        }

        let actual = request.actual_token.trim();
        if actual.is_empty() || !candidates.iter().any(|candidate| candidate.token == actual) {
            self.note_skip(|skips| skips.actual_not_candidate += 1);
            return None;
        }

        let excerpt = excerpt_from_elements(request.elements);
        let goal = goal.to_string();
        let actual = actual.to_string();
        let decider = Arc::clone(&self.decider);
        let last_stats = Arc::clone(&self.last_stats);
        let threshold = SHADOW_THRESHOLD;
        #[cfg(test)]
        let panic_now = self
            .panic_next
            .swap(false, std::sync::atomic::Ordering::SeqCst);

        Some(tokio::spawn(async move {
            // Test-only containment probe: proves a panicking task cannot
            // travel back to the caller that spawned it.
            #[cfg(test)]
            if panic_now {
                panic!("shadow background task panic (test probe)");
            }

            let recommended = {
                let decider = decider.lock().await;
                match decider
                    .recommend(&goal, &excerpt, &candidates, threshold)
                    .await
                {
                    ShadowResult::Recommend(recommendation) => recommendation.token,
                    // `Fallback` covers "answered below threshold",
                    // "unavailable" and "unusable input": the decider's own
                    // counters already told them apart.
                    ShadowResult::Fallback => None,
                }
            };

            let stats = {
                let mut decider = decider.lock().await;
                // Only an *answered* call is scored. `Fallback` means the
                // layer had no opinion (no key, timeout, 4xx/5xx, unusable
                // input, or confidence under threshold), and scoring "no
                // pick" against the model's pick would record an outage as a
                // disagreement — the one way `hit_rate()` could read as 0%
                // because the API was down. `unavailable` already carries it.
                if let Some(pick) = recommended.as_deref() {
                    decider.observe_agreement(Some(pick), Some(actual.as_str()));
                }
                let stats = decider.stats();
                drop(decider);
                stats
            };

            if let Ok(mut last) = last_stats.lock() {
                *last = stats;
            }
            // Counts only: the recommendation token is opaque and the screen
            // text never leaves the request payload.
            tracing::debug!(
                calls = stats.calls,
                agreements = stats.agreements,
                disagreements = stats.disagreements,
                unavailable = stats.unavailable,
                recommended = recommended.is_some(),
                "shadow observation settled"
            );
        }))
    }

    /// Forces the next background task to panic. Test-only: production
    /// builds carry no such field.
    #[cfg(test)]
    pub(crate) fn force_background_panic(&self) {
        self.panic_next
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn note_skip(&self, mutate: impl FnOnce(&mut ShadowSkips)) {
        let mut skips = self
            .skips
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mutate(&mut skips);
    }
}

impl std::fmt::Debug for ComputerShadow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ComputerShadow")
            .field("threshold", &SHADOW_THRESHOLD)
            .field("goal_configured", &self.goal.is_some())
            .field("stats", &self.snapshot())
            .field("skips", &self.skips())
            .finish()
    }
}

/// The process-wide arm, initialised once from the environment.
///
/// A measurement singleton is the right shape here: the flag is a
/// process-level opt-in, the counters are process-level, and the gate has no
/// place to thread an instance through (`execute_computer_tool_call` takes
/// no agent state, and `AgentLoopInner` is outside this package's change
/// surface). `None` for the whole process lifetime when the flag is off.
pub fn global() -> Option<&'static Arc<ComputerShadow>> {
    static SHADOW: OnceLock<Option<Arc<ComputerShadow>>> = OnceLock::new();
    SHADOW
        .get_or_init(|| ComputerShadow::from_env().map(Arc::new))
        .as_ref()
}

/// The API arm: one client with the shadow deadline, so a hung endpoint
/// cannot outlive one background task.
fn decision_arm(config: &ShadowConfig) -> ShadowDecider {
    let mut client = DecisionClient::new(config.api_key.clone()).with_timeout(SHADOW_TIMEOUT);
    if let Some(endpoint) = config.endpoint.as_deref() {
        client = client.with_endpoint(endpoint);
    }
    ShadowDecider::with_client(client)
}

/// Narrows one observation to the candidate set the run scores.
///
/// Fixed rules, identical for every call (§5.5):
///
/// 1. drop tokens and labels that are blank (an option id the API could not
///    key, or a label it could not score);
/// 2. drop duplicate tokens (the request map would collapse them and one
///    candidate would silently lose its option);
/// 3. keep only the roles that belong to the action's family, so a click
///    never competes against paragraphs;
/// 4. order by a stable hash of the token instead of tree order, which is
///    the position-bias fix (§3.4: the middle of a long list is under-picked);
/// 5. cap at [`SHADOW_CANDIDATE_LIMIT`].
///
/// The hash is FNV-1a over the token: deterministic, dependency-free, and
/// identical for every call on the same set, so the ordering is reproducible
/// without a random source.
pub fn narrow_candidates(
    action: CandidateKind,
    elements: &[ShadowElementRef<'_>],
) -> Vec<ShadowCandidate> {
    let mut seen: HashSet<&str> = HashSet::with_capacity(elements.len());
    let mut narrowed: Vec<(u64, ShadowCandidate)> = Vec::with_capacity(elements.len());
    for element in elements {
        let token = element.token.trim();
        let label = element.label.trim();
        if token.is_empty() || label.is_empty() {
            continue;
        }
        if !seen.insert(token) {
            continue;
        }
        let kind = kind_from_role(element.role);
        if !family_matches(action, kind) {
            continue;
        }
        narrowed.push((
            fnv1a(token.as_bytes()),
            ShadowCandidate {
                token: token.to_string(),
                label: collapse(label, MAX_CANDIDATE_LABEL_CHARS),
                kind,
            },
        ));
    }
    narrowed.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.token.cmp(&right.1.token))
    });
    narrowed.truncate(SHADOW_CANDIDATE_LIMIT);
    narrowed.into_iter().map(|(_, candidate)| candidate).collect()
}

/// Renders one observation as the request's excerpt: `role: label` lines,
/// capped. Labels only — a `ElementMeta::value` readback can hold typed text
/// (a password after a failed write, a pasted address) and is never part of
/// the request.
pub fn excerpt_from_elements(elements: &[ShadowElementRef<'_>]) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for element in elements {
        let label = element.label.trim();
        if label.is_empty() {
            continue;
        }
        let line = format!(
            "- {}: {}\n",
            element.role.trim(),
            collapse(label, MAX_EXCERPT_LABEL_CHARS)
        );
        if used + line.len() > MAX_SHADOW_EXCERPT_CHARS {
            out.push_str("[...truncated]\n");
            break;
        }
        used += line.len();
        out.push_str(&line);
    }
    out
}

/// Coarse role → action-kind mapping, used **only** to narrow candidates.
/// It never grants permission and never names a token: a role that does not
/// match lands in [`CandidateKind::Other`] and simply does not compete.
fn kind_from_role(role: &str) -> CandidateKind {
    let role = role.to_ascii_uppercase();
    // A `StaticText` label is a paragraph, not a text field — matched first
    // so the `TEXT` needle below cannot pull it into the write family.
    if role.contains("STATICTEXT") || role.contains("TEXTBLOCK") {
        return CandidateKind::Other;
    }
    if [
        "EDIT", "TEXT", "DOCUMENT", "COMBO", "SEARCH", "FIELD", "TEXTAREA",
    ]
    .iter()
    .any(|needle| role.contains(needle))
    {
        return CandidateKind::Type;
    }
    if [
        "BUTTON", "MENU", "TAB", "LINK", "ITEM", "CHECK", "RADIO", "LIST", "TREE", "CELL", "SPLIT",
        "IMAGE", "SCROLL",
    ]
    .iter()
    .any(|needle| role.contains(needle))
    {
        return CandidateKind::Click;
    }
    CandidateKind::Other
}

/// Whether a candidate of `kind` belongs in the candidate set for `action`.
///
/// Scroll and other mutations have no reliable role family (a scroll target
/// is a container, not a role the driver names consistently), so they skip
/// the filter and rely on the top-K cap alone rather than dropping every
/// candidate.
fn family_matches(action: CandidateKind, kind: CandidateKind) -> bool {
    match action {
        CandidateKind::Click => matches!(kind, CandidateKind::Click),
        CandidateKind::Type => matches!(kind, CandidateKind::Type),
        CandidateKind::Scroll | CandidateKind::Other => true,
    }
}

/// FNV-1a, 64-bit: stable ordering key with no dependency and no seed.
fn fnv1a(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Collapses whitespace runs to one space and caps at `max_chars`.
fn collapse(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars));
    let mut used = 0usize;
    let mut pending_space = false;
    for ch in text.chars() {
        if used >= max_chars {
            break;
        }
        if ch.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            used += 1;
            pending_space = false;
            if used >= max_chars {
                break;
            }
        }
        out.push(ch);
        used += 1;
    }
    out
}

fn trimmed(raw: Option<String>) -> Option<String> {
    raw.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(token: &'static str, label: &'static str, role: &'static str) -> ShadowElementRef<'static> {
        ShadowElementRef {
            token,
            label,
            role,
        }
    }

    fn enabled(goal: Option<&str>) -> ShadowConfig {
        ShadowConfig {
            enabled: true,
            goal: goal.map(str::to_string),
            api_key: String::new(),
            endpoint: None,
        }
    }

    fn buttons() -> Vec<ShadowElementRef<'static>> {
        vec![
            element("s1:1", "Settings page", "Button"),
            element("s1:2", "Inbox messages", "Button"),
        ]
    }

    #[test]
    fn flag_off_builds_no_arm_at_all() {
        assert!(!flag_enabled(None));
        assert!(!flag_enabled(Some("")));
        assert!(!flag_enabled(Some("off")));
        assert!(!flag_enabled(Some("on")));
        assert!(!flag_enabled(Some("1")));
        assert!(!flag_enabled(Some("true")));
        assert!(flag_enabled(Some("shadow")));
        assert!(flag_enabled(Some(" SHADOW ")));

        let mut config = enabled(Some("open settings"));
        config.enabled = false;
        assert!(
            ComputerShadow::new(config, ShadowDecider::heuristic()).is_none(),
            "the disabled config builds no arm: flag off is an absent instance, not a branch"
        );
    }

    #[tokio::test]
    async fn enabled_shadow_scores_the_models_own_pick_as_a_hit() {
        let shadow =
            ComputerShadow::new(enabled(Some("open the settings page")), ShadowDecider::heuristic())
                .expect("flag on builds the arm");
        let elements = buttons();
        assert_eq!(
            narrow_candidates(CandidateKind::Click, &elements).len(),
            2,
            "both buttons are clickable"
        );

        let handle = shadow
            .observe(ShadowRequest {
                goal: None,
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:1",
            })
            .expect("the request is measurable");
        handle.await.expect("background task completes");

        let stats = shadow.snapshot();
        assert_eq!(stats.calls, 1);
        assert_eq!(stats.agreements, 1);
        assert_eq!(stats.disagreements, 0);
        assert_eq!(stats.unavailable, 0);
        assert_eq!(stats.hit_rate(), Some(1.0));
        assert_eq!(shadow.skips().total(), 0);
    }

    #[tokio::test]
    async fn a_different_pick_is_a_disagreement_not_an_outage() {
        let shadow =
            ComputerShadow::new(enabled(Some("open the settings page")), ShadowDecider::heuristic())
                .expect("flag on builds the arm");
        let elements = buttons();
        let handle = shadow
            .observe(ShadowRequest {
                goal: None,
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:2",
            })
            .expect("the request is measurable");
        handle.await.expect("background task completes");

        let stats = shadow.snapshot();
        assert_eq!(stats.calls, 1);
        assert_eq!(stats.disagreements, 1);
        assert_eq!(stats.unavailable, 0);
        assert_eq!(stats.hit_rate(), Some(0.0));
    }

    #[tokio::test]
    async fn unavailable_decision_layer_is_counted_and_the_turn_is_untouched() {
        // Blank key: the client answers `Unavailable` before any request is
        // built, so this test opens no socket and still exercises the arm.
        let shadow = ComputerShadow::new(
            enabled(Some("open the settings page")),
            decision_arm(&enabled(Some("open the settings page"))),
        )
        .expect("flag on builds the arm");
        let elements = buttons();
        let handle = shadow
            .observe(ShadowRequest {
                goal: None,
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:1",
            })
            .expect("a request was attempted");
        let joined = handle.await;
        assert!(
            joined.is_ok(),
            "the background task itself never fails the caller"
        );

        let stats = shadow.snapshot();
        assert_eq!(stats.calls, 1);
        assert_eq!(stats.unavailable, 1);
        assert_eq!(stats.agreements, 0);
        assert_eq!(stats.disagreements, 0);
        assert!(stats.hit_rate().is_none(), "an outage must not read as 0%");
        // `observe` returns no `Result` at all: there is no error channel a
        // turn could trip over.
        assert_eq!(shadow.skips().total(), 0);
    }

    #[tokio::test]
    async fn missing_goal_makes_no_call_and_counts_the_skip() {
        let shadow =
            ComputerShadow::new(enabled(None), ShadowDecider::heuristic()).expect("flag on builds the arm");
        let elements = buttons();
        assert!(shadow
            .observe(ShadowRequest {
                goal: None,
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:1",
            })
            .is_none());
        assert!(shadow
            .observe(ShadowRequest {
                goal: Some("   "),
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:1",
            })
            .is_none());

        assert_eq!(
            shadow.snapshot().calls,
            0,
            "fail closed: no call, no counter"
        );
        assert_eq!(shadow.skips().no_goal, 2);
    }

    #[tokio::test]
    async fn candidates_outside_the_narrowed_set_and_empty_sets_are_skipped() {
        let shadow =
            ComputerShadow::new(enabled(Some("open the settings page")), ShadowDecider::heuristic())
                .expect("flag on builds the arm");
        let elements = buttons();

        assert!(shadow
            .observe(ShadowRequest {
                goal: None,
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:9",
            })
            .is_none());
        assert_eq!(shadow.skips().actual_not_candidate, 1);

        assert!(shadow
            .observe(ShadowRequest {
                goal: None,
                action: CandidateKind::Click,
                elements: &[],
                actual_token: "s1:1",
            })
            .is_none());
        assert_eq!(shadow.skips().no_candidates, 1);
        assert_eq!(shadow.snapshot().calls, 0);
    }

    #[tokio::test]
    async fn a_panicking_background_task_never_reaches_the_caller() {
        let shadow =
            ComputerShadow::new(enabled(Some("open the settings page")), ShadowDecider::heuristic())
                .expect("flag on builds the arm");
        shadow.force_background_panic();
        let elements = buttons();
        let handle = shadow
            .observe(ShadowRequest {
                goal: None,
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:1",
            })
            .expect("the request is measurable");

        // The caller already holds its return value; the panic is stored in
        // the handle we drop, so it can never unwind into the turn.
        assert!(handle.await.is_err(), "the panic stays inside the task");
        assert_eq!(shadow.snapshot().calls, 0, "the decider was never reached");
    }

    #[tokio::test]
    async fn screen_text_never_reaches_debug_or_the_counters() {
        let secret = "confidential-payroll.xlsx";
        let shadow =
            ComputerShadow::new(enabled(Some("open the payroll export")), ShadowDecider::heuristic())
                .expect("flag on builds the arm");
        let elements = [
            element("s1:1", secret, "Button"),
            element("s1:2", "Inbox messages", "Button"),
        ];
        let handle = shadow
            .observe(ShadowRequest {
                goal: Some("open the payroll export"),
                action: CandidateKind::Click,
                elements: &elements,
                actual_token: "s1:1",
            })
            .expect("the request is measurable");
        handle.await.expect("background task completes");

        assert!(!format!("{shadow:?}").contains(secret));
        assert!(!format!("{:?}", shadow.snapshot()).contains(secret));
        assert!(!format!("{:?}", shadow.skips()).contains(secret));
        assert!(format!("{shadow:?}").contains("goal_configured"));
    }

    #[test]
    fn narrowing_drops_blanks_duplicates_and_wrong_families_and_orders_by_hash() {
        let elements = [
            element("s1:1", "Settings page", "Button"),
            element("s1:1", "Settings page duplicate", "Button"),
            element("s1:2", "   ", "Button"),
            element("", "Typeless", "Button"),
            element("s1:3", "Search box", "Edit"),
            element("s1:4", "Release notes", "StaticText"),
            element("s1:5", "Files pane", "Pane"),
        ];
        let click = narrow_candidates(CandidateKind::Click, &elements);
        assert_eq!(click.len(), 1, "only the one labelled button survives");
        assert_eq!(click[0].token, "s1:1");

        let write = narrow_candidates(CandidateKind::Type, &elements);
        assert_eq!(write.len(), 1);
        assert_eq!(write[0].token, "s1:3");
        assert_eq!(write[0].kind, CandidateKind::Type);

        // Deterministic (hash) order, stable across runs, and independent of
        // the tree order the read produced.
        let wide: Vec<ShadowElementRef<'_>> = (0..8)
            .map(|index| {
                let token: &'static str = Box::leak(format!("s1:{index}").into_boxed_str());
                element(token, "Settings page", "Button")
            })
            .collect();
        let mut reversed = wide.clone();
        reversed.reverse();
        let first = narrow_candidates(CandidateKind::Click, &wide);
        let second = narrow_candidates(CandidateKind::Click, &reversed);
        let tokens: Vec<&str> = first.iter().map(|candidate| candidate.token.as_str()).collect();
        assert_eq!(
            tokens,
            second
                .iter()
                .map(|candidate| candidate.token.as_str())
                .collect::<Vec<_>>(),
            "the same set narrows to the same order whatever the tree order was"
        );
    }

    #[test]
    fn excerpt_is_label_lines_and_bounded() {
        let elements = [
            element("s1:1", "Settings  page", "Button"),
            element("s1:2", "", "Button"),
        ];
        let excerpt = excerpt_from_elements(&elements);
        assert_eq!(excerpt, "- Button: Settings page\n");

        let long = "x".repeat(MAX_EXCERPT_LABEL_CHARS);
        let leaked: &'static str = Box::leak(long.into_boxed_str());
        let huge: Vec<ShadowElementRef<'_>> = (0..(MAX_SHADOW_EXCERPT_CHARS / MAX_EXCERPT_LABEL_CHARS + 40))
            .map(|index| {
                let token: &'static str = Box::leak(format!("s1:{index}").into_boxed_str());
                element(token, leaked, "StaticText")
            })
            .collect();
        let excerpt = excerpt_from_elements(&huge);
        assert!(excerpt.contains("[...truncated]"));
        assert!(
            excerpt.len() <= MAX_SHADOW_EXCERPT_CHARS + MAX_EXCERPT_LABEL_CHARS + 64,
            "one line may overshoot the budget, the whole excerpt may not"
        );
    }

    #[test]
    fn candidate_cap_and_hard_api_ceiling_hold() {
        let wide: Vec<ShadowElementRef<'_>> = (0..(SHADOW_CANDIDATE_LIMIT + 40))
            .map(|index| {
                let token: &'static str = Box::leak(format!("s1:{index}").into_boxed_str());
                element(token, "Settings page", "Button")
            })
            .collect();
        assert_eq!(
            narrow_candidates(CandidateKind::Click, &wide).len(),
            SHADOW_CANDIDATE_LIMIT
        );
        const { assert!(SHADOW_CANDIDATE_LIMIT <= MAX_SHADOW_CANDIDATES) };
        assert_eq!(MAX_SHADOW_CANDIDATES, 255);
    }
}
