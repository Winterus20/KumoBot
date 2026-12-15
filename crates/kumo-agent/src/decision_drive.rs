//! Decision-driven computer steps: one routine action taken by the fast
//! closed-set decision model before the main model is asked.
//!
//! The arm is opt-in per bot ([`kumo_proto::ComputerDecisionConfig`] on
//! `ComputerConfig.decision`): `enabled` plus a Vault key under `vault_key`.
//! With either missing there is **no drive object at all**, so the turn pays
//! no extra call and behaves exactly as it did before this module existed —
//! that is structural, not a branch the loop has to get right.
//!
//! # What one step is
//!
//! 1. **Read** (`get_window_state` with `content_only` + `compact`) through
//!    the ordinary tool path, so the gate's read rules — fresh-read
//!    bookkeeping, projection, the `<untrusted_content>` wrapping of anything
//!    it hands back — are the ones the model path already uses.
//! 2. **Decide** ([`DecisionDrive::try_step`]): the observation narrows to at
//!    most [`MAX_DECISION_CANDIDATES`] clickable candidates, sert-sınıf and
//!    sensitive elements are removed *before* the list exists, and the
//!    decision model answers with one of those candidate tokens.
//! 3. **Act** — only when the answer's confidence reaches
//!    `ComputerDecisionConfig::threshold()` **and** the token really is in the
//!    candidate set: the synthetic `click` goes through
//!    `execute_single_tool_with_goal`, i.e. the same approval gate, sert-sınıf
//!    baseline, audit row, fresh-read rule and single post-read a
//!    model-issued click takes. This module reimplements none of that.
//!
//! # Invariants
//!
//! - **Closed set.** The decision picks from the candidate list; a token
//!   outside it is refused (counted as an error) instead of being resolved by
//!   guessing. There is no free coordinate path here.
//! - **Sert sınıf is never a candidate.** Send/pay/delete/confirm/identity
//!   names ([`crate::policy::hard_class_for_element_name`]) and sensitive form
//!   targets ([`crate::computer_gate::classify_form_target`]) are filtered out
//!   before candidates are built, so a confident answer can never be "press
//!   Gönder".
//! - **The gate is unchanged.** No `risk` claim is invented for the synthetic
//!   click: the bot's permission level decides whether it asks, exactly as it
//!   does for the model (`Açık` auto-allows with an audit row, `HerŞeyiSor`
//!   asks, and an unclaimed action under `Otomatik` asks too). The audit row
//!   keeps the gate's own `decision`/`reason` vocabulary — it has no
//!   decision-vs-model column to fill — so a decision step is told apart by
//!   its tool-call id (`decision_…`), its timeline events and the `driver`
//!   field of the trace line.
//! - **Nobody dies.** Every failure — a failed read, a decision timeout, an
//!   HTTP error, a below-threshold answer — is [`StepOutcome::Fallback`] and
//!   the main model keeps the step. The layer has no error channel into the
//!   turn: [`AgentLoop::decision_step`] only returns `Err` for the tool path's
//!   own fatal errors, which the loop already owns.
//! - **Screen text stays in the payload.** Candidate labels travel inside the
//!   decision request; the counters and `Debug` carry counts only.
//! - **Prompt cache untouched.** A step only appends to the message tail (the
//!   assistant `tool_calls` row plus its tool result); the system-prompt
//!   prefix is never rebuilt, and nothing is written there.
//!
//! # Caps and cost
//!
//! [`MAX_DECISION_STEPS_PER_TURN`] bounds how many steps one turn pays for: an
//! attempt that issued a driver call counts, an absent arm does not. Past the
//! cap the loop is back on the main model for the rest of the turn.
//!
//! A turn only attempts at its **first** iteration or once it has already
//! dispatched a computer-surface call, so a chat turn on a computer-enabled
//! bot does not read the screen before every model call. While the drive is
//! active, each attempt costs one extra `get_window_state` walk (the decision
//! needs a fresh element table, and a stale token is the one thing this
//! module must never hand to the driver).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kumo_proto::{
    format_mcp_tool_name, BotProfile, ComputerDecisionConfig, ComputerMode, EventKind, MessageRole,
    ToolCallDto,
};
use kumo_provider::DecisionClient;
use kumo_store::NewMessage;
use serde_json::json;

use crate::computer_gate::{classify_form_target, ElementMeta, Sensitivity};
use crate::computer_shadow::{excerpt_from_elements, narrow_candidates, ShadowElementRef};
use crate::decision_shadow::{CandidateKind, ShadowCandidate, ShadowDecider, ShadowResult};
use crate::policy::hard_class_for_element_name;
use crate::{AgentLoop, AgentResult, TurnContext};

/// Steps one turn may pay for before the loop returns to the main model.
///
/// Not a tuning knob: a decision step that keeps acting without progress is
/// the failure mode this cap exists for (the non-progress breaker counts
/// failing outcomes separately, and a confidently wrong click is not one).
pub(crate) const MAX_DECISION_STEPS_PER_TURN: u32 = 8;

/// Deadline for one decision request. The layer answers inside a 150-250 ms
/// envelope; anything past a second is already slower than the main-model
/// call it replaced, so a hung endpoint may only cost the turn's latency, not
/// its life.
pub(crate) const DECISION_STEP_TIMEOUT: Duration = Duration::from_millis(800);

/// Candidate cap for one decision. 200+ options is the catalog-bloat region
/// where closed-set accuracy collapses, and truncation is how the wrong
/// element wins — so the list is narrowed *and* capped before it is offered.
pub(crate) const MAX_DECISION_CANDIDATES: usize = 32;

/// Character cap for the goal handed to the decision layer. One datum for a
/// cheap closed-set choice, not a second prompt: a pasted log must not inflate
/// a 200 ms request.
const MAX_GOAL_CHARS: usize = 2_000;

/// The driver read the decision layer observes through.
const READ_TOOL: &str = "get_window_state";

/// Window enumeration used to resolve the read target (list only, no tree).
const LIST_TOOL: &str = "list_windows";

/// The only mutation family this layer drives in this slice: a click on one
/// element of the candidate set. Typing is not driven (a text write needs a
/// value the decision layer has no business inventing).
pub(crate) const CLICK_TOOL: &str = "click";

/// Counting prefix for this layer's synthetic tool-call ids, which is also
/// how a decision step is told apart from a model step.
const DECISION_CALL_PREFIX: &str = "decision_";

/// Outcome of asking the decision layer about one observation.
///
/// `NotApplicable` is reserved for "this layer cannot run here" (no
/// configuration, no key, no driver, no surface) and therefore for calls that
/// issue **zero** driver requests. Once an observation read has been paid for,
/// the answer is `Decided` or `Fallback`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StepOutcome {
    /// Nothing to do here; the main model keeps the step untouched.
    NotApplicable,
    /// A candidate the layer is confident enough to press.
    Decided {
        /// `element_token` from the observation the candidates came from.
        token: String,
        /// Calibrated confidence of the decision model, `0..=1`.
        confidence: f32,
    },
    /// An answer that must not act (below threshold, unusable, unavailable).
    Fallback,
}

/// Counters for bench and log lines. Counts only — never a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct DriveStats {
    /// Steps the layer decided to act on (each one costs a turn iteration).
    pub steps: u64,
    /// Attempts that produced no action: no candidate, no answer, or an
    /// answer below the bot's threshold.
    pub fallbacks: u64,
    /// Attempts that failed to produce a usable decision at all: a failed
    /// observation read, an unusable API answer, or a token outside the
    /// candidate set.
    pub errors: u64,
}

/// One turn's decision drive: the bot's threshold, the arm behind it and the
/// counters. Boxed in an [`Arc`] because the turn loop and the step method
/// share it.
pub(crate) struct DecisionDrive {
    threshold: f32,
    arm: DecisionArm,
    stats: Mutex<DriveStats>,
}

impl DecisionDrive {
    /// Builds a live drive from the bot's configuration and its Vault key.
    ///
    /// `None` when the configuration is not usable (switch off, blank model or
    /// key name) or when the key is blank: both are "no arm", not "an arm that
    /// fails on every call".
    ///
    /// `timeout` is a property of the *caller's* budget, not of the arm shape:
    /// a single decision step answers within [`DECISION_STEP_TIMEOUT`], while
    /// a multi-step goal run that measures the layer at 0.5-0.7 s per step
    /// needs the wider bound its own module defines
    /// (`goal_step::GOAL_STEP_DECISION_TIMEOUT`).
    pub(crate) fn from_config_with_timeout(
        config: &ComputerDecisionConfig,
        api_key: &str,
        timeout: Duration,
    ) -> Option<Self> {
        if !config.is_usable() {
            return None;
        }
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return None;
        }
        let client = DecisionClient::new(api_key)
            .with_model(config.model.trim())
            .with_timeout(timeout);
        Some(Self {
            threshold: config.threshold(),
            arm: DecisionArm::Live(ShadowDecider::with_client(client)),
            stats: Mutex::new(DriveStats::default()),
        })
    }

    /// The confidence gate this arm acts at.
    pub(crate) fn threshold(&self) -> f32 {
        self.threshold
    }

    /// Snapshot of the counters.
    pub(crate) fn stats(&self) -> DriveStats {
        self.lock_stats().to_owned()
    }

    /// Records one attempt that could not even reach the decision layer (a
    /// failed or unusable observation read).
    pub(crate) fn note_error(&self) {
        self.bump(|stats| stats.errors += 1);
    }

    /// Asks the decision layer whether one of `elements` is obviously next.
    ///
    /// Never fails and never panics: every unusable answer is
    /// [`StepOutcome::Fallback`].
    pub(crate) async fn try_step(&self, goal: &str, elements: &[ElementMeta]) -> StepOutcome {
        // Sert sınıf and sensitivity are filtered here, before candidates
        // exist — never after scoring (a filtered pick could only be a bug).
        let refs = decision_elements(elements);
        if refs.is_empty() {
            // A screen with nothing this layer may press: paragraphs,
            // hard-class buttons, password fields. Normal, not an error.
            let breakdown = element_breakdown(elements);
            self.bump(|stats| stats.fallbacks += 1);
            tracing::debug!(
                elements = breakdown.total,
                sensitive = breakdown.sensitive,
                unlabelled = breakdown.unlabelled,
                hard_class = breakdown.hard_class,
                kept = breakdown.kept,
                reason = "no_pressable_element",
                "decision step skipped"
            );
            return StepOutcome::Fallback;
        }
        let candidates = decision_candidates(&refs);
        if candidates.is_empty() {
            self.bump(|stats| stats.fallbacks += 1);
            tracing::debug!(
                elements = elements.len(),
                labelled = refs.len(),
                reason = "no_click_candidate",
                "decision step skipped"
            );
            return StepOutcome::Fallback;
        }
        let excerpt = excerpt_from_elements(&refs);

        // Privacy: lengths only. The labels below are the only screen text
        // that leaves the process, and only inside the API payload.
        tracing::debug!(
            goal_chars = goal.chars().count(),
            excerpt_chars = excerpt.chars().count(),
            candidate_count = candidates.len(),
            threshold = self.threshold,
            "decision step request"
        );

        match self.arm.answer(goal, &excerpt, &candidates).await {
            ArmAnswer::Unavailable => {
                self.bump(|stats| stats.errors += 1);
                StepOutcome::Fallback
            }
            ArmAnswer::Empty => {
                self.bump(|stats| stats.fallbacks += 1);
                StepOutcome::Fallback
            }
            ArmAnswer::Pick { token, confidence } => {
                // Closed set first: a token the layer was never offered
                // cannot be resolved to a candidate, and resolving it anyway
                // is exactly the wrong-click this layer must not produce.
                if !candidates.iter().any(|candidate| candidate.token == token) {
                    tracing::debug!("decision answered outside the candidate set");
                    self.bump(|stats| stats.errors += 1);
                    return StepOutcome::Fallback;
                }
                if !confidence.is_finite() || confidence < self.threshold {
                    tracing::debug!(
                        confidence,
                        threshold = self.threshold,
                        "decision answer below threshold"
                    );
                    self.bump(|stats| stats.fallbacks += 1);
                    return StepOutcome::Fallback;
                }
                self.bump(|stats| stats.steps += 1);
                StepOutcome::Decided { token, confidence }
            }
        }
    }

    fn lock_stats(&self) -> std::sync::MutexGuard<'_, DriveStats> {
        self.stats
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn bump(&self, mutate: impl FnOnce(&mut DriveStats)) {
        let mut stats = self.lock_stats();
        mutate(&mut stats);
    }
}

impl std::fmt::Debug for DecisionDrive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecisionDrive")
            .field("threshold", &self.threshold)
            .field("arm", &self.arm.kind())
            .field("stats", &self.stats())
            .finish()
    }
}

impl Drop for DecisionDrive {
    fn drop(&mut self) {
        let stats = self.stats();
        tracing::debug!(
            decision_steps = stats.steps,
            decision_fallbacks = stats.fallbacks,
            decision_errors = stats.errors,
            threshold = self.threshold,
            "decision drive turn totals"
        );
    }
}

/// The arm behind a drive: the live Decisions API client, or a fixed answer
/// used by tests to hold the confidence constant.
enum DecisionArm {
    Live(ShadowDecider),
    #[cfg(test)]
    Fixed {
        token: Option<String>,
        confidence: f32,
    },
    /// Test-only: one answer per call, popped in order. A multi-step goal needs
    /// a different pick for each step, which a single fixed answer cannot
    /// express; an exhausted script answers "no opinion" (`Empty`).
    #[cfg(test)]
    Script(Mutex<std::collections::VecDeque<(Option<String>, f32)>>),
}

impl DecisionArm {
    /// `Live` never drops an answer for being "too confident": the drive
    /// applies the bot's threshold itself, so the decider is asked at
    /// `0.0` and `Fallback` means only "no usable answer".
    async fn answer(&self, goal: &str, excerpt: &str, candidates: &[ShadowCandidate]) -> ArmAnswer {
        match self {
            Self::Live(decider) => match decider.recommend(goal, excerpt, candidates, 0.0).await {
                ShadowResult::Recommend(recommendation) => match recommendation.token {
                    Some(token) => ArmAnswer::Pick {
                        token,
                        confidence: recommendation.confidence,
                    },
                    None => ArmAnswer::Unavailable,
                },
                ShadowResult::Fallback => ArmAnswer::Unavailable,
            },
            #[cfg(test)]
            Self::Fixed { token, confidence } => match token {
                Some(token) => ArmAnswer::Pick {
                    token: token.clone(),
                    confidence: *confidence,
                },
                None => ArmAnswer::Empty,
            },
            #[cfg(test)]
            Self::Script(answers) => {
                let next = answers
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .pop_front();
                match next {
                    Some((Some(token), confidence)) => ArmAnswer::Pick { token, confidence },
                    Some((None, _)) | None => ArmAnswer::Empty,
                }
            }
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Live(_) => "decisions-api",
            #[cfg(test)]
            Self::Fixed { .. } => "fixed",
            #[cfg(test)]
            Self::Script(_) => "scripted",
        }
    }
}

/// One arm answer, before the drive applies its own rules.
enum ArmAnswer {
    Pick { token: String, confidence: f32 },
    /// The arm had no opinion at all (no evidence in the request). Only the
    /// test arm can say this; the live arm reports "no usable answer" as
    /// [`ArmAnswer::Unavailable`], which is counted as an error instead of a
    /// silent fallback.
    #[cfg_attr(not(test), allow(dead_code))]
    Empty,
    /// The arm could not answer at all (no key, timeout, 4xx/5xx, malformed).
    Unavailable,
}

/// What one [`AgentLoop::decision_step`] left behind.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DriveStep {
    /// One decided click ran through the tool path and was persisted; the
    /// loop continues without a model call.
    Acted {
        tool_call: ToolCallDto,
        is_error: bool,
    },
    /// Nothing ran; the loop asks the main model as usual.
    Idle(StepOutcome),
}

/// The goal text handed to the decision layer: the turn's own request, trimmed
/// and capped. `None` for a blank request, which is "no goal" (fail-closed).
pub(crate) fn decision_goal(turn_text: &str) -> Option<String> {
    let trimmed = turn_text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_GOAL_CHARS).collect())
}

/// Whether a tool name belongs to a computer surface (`computer-` driver or a
/// `browser-` clone). The turn loop uses it to notice that this turn really is
/// a computer turn, which is what keeps a chat turn from paying for a screen
/// read before every model call.
pub(crate) fn is_computer_surface_tool(name: &str) -> bool {
    kumo_proto::mcp_server_id_from_tool_name(name)
        .is_some_and(kumo_proto::is_computer_surface_server)
}

/// The `computer-` server this bot drives, when it drives one.
///
/// Taken from the bot's own `computer.mcp_servers` allowlist so the synthetic
/// call names can never address a server the bot was not given (the dispatch
/// gate would refuse it, and refusing after a decision is wasted work).
pub(crate) fn decision_server(bot: &BotProfile) -> Option<String> {
    // Plan-only flight (dry-run): the decision layer exists to act, and a
    // dry-run bot acts on nothing. Closed here as well as in
    // `decision_drive()` so a drive that was resolved anyway (a registered
    // test drive, a future caller) still cannot read the screen.
    if bot.computer.flight.is_some_and(|flight| flight.is_dry_run()) {
        return None;
    }
    if !matches!(
        bot.computer.mode,
        ComputerMode::Computer | ComputerMode::Vm
    ) {
        return None;
    }
    bot.computer
        .mcp_servers
        .iter()
        .map(|server| server.trim())
        .find(|server| server.starts_with("computer-"))
        .map(str::to_string)
}

/// The observation narrowed to what the decision layer may choose from.
///
/// Dropped, in this order: elements with no readable label (the decision
/// scores labels, so an unlabelled row is not an option), any sensitive click
/// target ([`click_sensitive`]) and any sert-sınıf name
/// (send/delete/pay/confirm/identity…).
pub(crate) fn decision_elements<'a>(elements: &'a [ElementMeta]) -> Vec<ShadowElementRef<'a>> {
    elements
        .iter()
        .filter(|element| !click_sensitive(element))
        .filter_map(|element| {
            let label = element.name.as_deref()?.trim();
            if label.is_empty() || hard_class_for_element_name(label).is_some() {
                return None;
            }
            Some(ShadowElementRef {
                token: element.element_token.as_str(),
                label,
                role: element.role.as_str(),
            })
        })
        .collect()
}

/// Whether one element is off limits as a **click** candidate.
///
/// The gate's write classifier ([`classify_form_target`]) keeps an
/// unreported `is_password` flag as sensitive, which is right for a text
/// write — the write is what could land a secret. Reusing it verbatim here
/// filtered every element of a real read: the driver carries `is_password`
/// only on `Edit` rows, so each button/tab/menu row read as "unknown flag"
/// and the candidate set was always empty (measured on a live ACP turn,
/// 2026-12-15: 37 elements, 37 classified sensitive, 0 candidates).
/// A click types nothing, and the approval gate re-checks the element it is
/// about to press (name patterns, sert sınıf) before the driver sees it.
fn click_sensitive(element: &ElementMeta) -> bool {
    // A write-family target keeps the gate's fail-closed rule: a click into an
    // unlabelled password field is the step *before* typing into it, so it
    // stays out of the candidate set.
    if is_write_family_role(&element.role) {
        return classify_form_target(element) == Sensitivity::Sensitive;
    }
    // Every other row: the name patterns are the signal the driver's element
    // row actually carries (§8 second signal), so ask with the flag cleared.
    name_is_sensitive(element.name.as_deref())
}

/// Text-write role family (`Edit`, `Text`, `Document`, …), the roles the
/// driver attaches `is_password` to. Mirrors the narrowing arm's mapping
/// (`computer_shadow::kind_from_role`, private there) for the one branch this
/// module needs.
fn is_write_family_role(role: &str) -> bool {
    let role = role.to_ascii_uppercase();
    if role.contains("STATICTEXT") || role.contains("TEXTBLOCK") {
        return false;
    }
    [
        "EDIT", "TEXT", "DOCUMENT", "COMBO", "SEARCH", "FIELD", "TEXTAREA",
    ]
    .iter()
    .any(|needle| role.contains(needle))
}

/// Whether a label alone makes the element sensitive, via the gate's own
/// pattern list (never a second copy of it).
fn name_is_sensitive(name: Option<&str>) -> bool {
    let probe = ElementMeta {
        element_token: String::new(),
        role: String::new(),
        name: name.map(str::to_string),
        // The flag is cleared on purpose: this asks about the name only.
        is_password: false,
        value: None,
    };
    classify_form_target(&probe) == Sensitivity::Sensitive
}

/// Why an observation offered nothing: counts per drop reason, for the
/// diagnostic line only. Never a label.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct FilterBreakdown {
    total: usize,
    /// A sensitive click target (a password field, or a sensitive-looking
    /// name).
    sensitive: usize,
    /// No label to score.
    unlabelled: usize,
    /// A sert-sınıf name (send/pay/delete/confirm/identity…).
    hard_class: usize,
    kept: usize,
}

fn element_breakdown(elements: &[ElementMeta]) -> FilterBreakdown {
    let mut out = FilterBreakdown {
        total: elements.len(),
        ..FilterBreakdown::default()
    };
    for element in elements {
        if click_sensitive(element) {
            out.sensitive += 1;
            continue;
        }
        let Some(label) = element.name.as_deref().map(str::trim) else {
            out.unlabelled += 1;
            continue;
        };
        if label.is_empty() {
            out.unlabelled += 1;
        } else if hard_class_for_element_name(label).is_some() {
            out.hard_class += 1;
        } else {
            out.kept += 1;
        }
    }
    out
}

/// The clickable subset of `refs`, capped at [`MAX_DECISION_CANDIDATES`].
///
/// [`narrow_candidates`] owns the fixed rules (blank/duplicate drop, role
/// family, hash ordering against position bias, cap), so this layer cannot
/// drift from the measurement arm about what a candidate is.
pub(crate) fn decision_candidates(refs: &[ShadowElementRef<'_>]) -> Vec<ShadowCandidate> {
    let mut candidates = narrow_candidates(CandidateKind::Click, refs);
    // Belt and braces: the narrowing arm owns its own cap, and this slice must
    // never offer more than the closed set it can act on.
    candidates.truncate(MAX_DECISION_CANDIDATES);
    candidates
}

/// Arguments for the drive's own observation read.
///
/// `content_only` keeps a browser window at its content viewport (the
/// middleware returns the full tree when the window carries no web document,
/// so a desktop app is unaffected) and `compact` drops decorative rows:
/// together they keep the payload small without dropping a control the
/// decision may legitimately pick. No screenshot — the layer scores labels,
/// so pixels would only cost a capture.
///
/// The driver refuses a read without a window (it answers "Missing required
/// integer field pid"), so a step resolves the front window first and
/// addresses it explicitly. Without that the whole arm fell back on every
/// turn — measured on a live ACP turn, 2026-12-15.
fn decision_read_args(pid: u32, window_id: i64) -> serde_json::Value {
    json!({
        "pid": pid,
        "window_id": window_id,
        "content_only": true,
        "compact": true,
        "include_screenshot": false,
    })
}

/// A window the drive can address: `pid` plus the driver's `window_id`.
///
/// `pub(crate)` because a multi-step goal pins one target for the whole run
/// (`goal_step`): re-resolving every step would let a vanished window be
/// replaced by whatever the enumeration offers next, which is the silent
/// switch a goal run must never make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DecisionTarget {
    pub(crate) pid: u32,
    pub(crate) window_id: i64,
}

/// The window one step works on, and how it was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WindowPick {
    target: DecisionTarget,
    /// The pick came from a goal-word match; `false` means the front window
    /// was used because nothing matched.
    goal_matched: bool,
    /// On-screen windows the enumeration offered (a count, never a title).
    windows: usize,
}

/// One observation read through the ordinary tool path, for a step that acts
/// on it.
///
/// The element table is the whole payload a decision scores. Counts and tokens
/// travel; screen text never does.
pub(crate) struct DecisionObservation {
    /// The element table of the read the gate just recorded.
    pub(crate) elements: Vec<ElementMeta>,
}

/// Parses the driver's `list_windows` markdown.
///
/// The tool answers prose, not JSON: one `- <exe> (pid 123) "<title>"
/// [window_id: 456]` line per window, `[off-screen]` appended when it is not
/// on the current space. Returns the topmost on-screen window that matches
/// the goal's words when there is one, else the first on-screen window.
fn parse_windows(text: &str, goal: &str) -> Option<WindowPick> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches(['>', ' ']);
        if !line.starts_with("- ") || line.contains("[off-screen]") {
            continue;
        }
        let Some(pid_at) = line.find("(pid ") else {
            continue;
        };
        let digits: String = line[pid_at + 5..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        let Ok(pid) = digits.parse::<u32>() else {
            continue;
        };
        let Some(id_at) = line.find("[window_id: ") else {
            continue;
        };
        let digits: String = line[id_at + 12..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        let Ok(window_id) = digits.parse::<i64>() else {
            continue;
        };
        if window_id == 0 {
            continue;
        }
        out.push((
            DecisionTarget { pid, window_id },
            line.to_ascii_lowercase(),
        ));
    }
    let words: Vec<String> = goal
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .map(|w| w.to_lowercase())
        .collect();
    let windows = out.len();
    if let Some((target, _)) = out
        .iter()
        .find(|(_, hay)| words.iter().any(|w| hay.contains(w)))
    {
        return Some(WindowPick {
            target: *target,
            goal_matched: true,
            windows,
        });
    }
    out.first().map(|(target, _)| WindowPick {
        target: *target,
        // No window-carrying word in the goal: the front window is the frame
        // the step is about.
        goal_matched: false,
        windows,
    })
}

/// Test-only drive registry, keyed by bot id.
///
/// The drive lives inside the turn loop, and the loop is spawned by
/// `run_turn`, so a test cannot hand one in through a call argument. Bot ids
/// are unique per test harness (uuid-based), which makes one process-wide map
/// keyed by them safe under parallel tests.
#[cfg(test)]
mod fixed {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};

    use super::DecisionDrive;

    fn registry() -> &'static Mutex<HashMap<String, Arc<DecisionDrive>>> {
        static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<DecisionDrive>>>> = OnceLock::new();
        REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
    }

    /// Registers `drive` for `bot_id` for the rest of this process.
    pub(super) fn register(bot_id: &str, drive: Arc<DecisionDrive>) {
        registry()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(bot_id.to_string(), drive);
    }

    /// The drive registered for `bot_id`, if any.
    pub(super) fn drive_for(bot_id: &str) -> Option<Arc<DecisionDrive>> {
        registry()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(bot_id)
            .cloned()
    }
}

/// Test-only arm construction for other in-crate test modules.
///
/// The arm types are private to this module, so a test that needs a *scripted*
/// drive (a multi-step goal picks a different element per step) cannot build
/// one from outside. The production path (`decision_drive`) is untouched: this
/// registers a drive in the same per-bot test registry the module's own tests
/// use.
#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use kumo_proto::ComputerDecisionConfig;
    use kumo_provider::DecisionClient;

    use super::{fixed, DecisionArm, DecisionDrive, DriveStats};
    use crate::decision_shadow::ShadowDecider;

    /// Registers a drive whose arm answers `answers` in order, one per call
    /// (`None` = "no opinion" for that call; an exhausted script answers "no
    /// opinion" too). Returns the registered drive so a test can read its
    /// counters.
    pub(crate) fn register_scripted(
        bot_id: &str,
        answers: Vec<(Option<&str>, f32)>,
    ) -> Arc<DecisionDrive> {
        let queue: VecDeque<(Option<String>, f32)> = answers
            .into_iter()
            .map(|(token, confidence)| (token.map(str::to_string), confidence))
            .collect();
        let drive = Arc::new(DecisionDrive {
            threshold: ComputerDecisionConfig::default().threshold(),
            arm: DecisionArm::Script(Mutex::new(queue)),
            stats: Mutex::new(DriveStats::default()),
        });
        fixed::register(bot_id, drive.clone());
        drive
    }

    /// Registers a **live** drive pointed at `endpoint` with `timeout`.
    ///
    /// The exact structure [`super::DecisionDrive::from_config_with_timeout`]
    /// builds, so a test can hold the deadline and the arm's failure path
    /// without an outbound API call.
    pub(crate) fn register_live(
        bot_id: &str,
        endpoint: &str,
        timeout: Duration,
    ) -> Arc<DecisionDrive> {
        let client = DecisionClient::new("test-key")
            .with_endpoint(endpoint)
            .with_timeout(timeout);
        let drive = Arc::new(DecisionDrive {
            threshold: ComputerDecisionConfig::default().threshold(),
            arm: DecisionArm::Live(ShadowDecider::with_client(client)),
            stats: Mutex::new(DriveStats::default()),
        });
        fixed::register(bot_id, drive.clone());
        drive
    }
}

impl AgentLoop {
    /// The decision drive this turn runs with, or `None`.
    ///
    /// `None` is the whole "feature off" story: no configuration, an
    /// unusable configuration (switch off / blank model / blank key name),
    /// no key in the Vault under `vault_key`, or a plan-only flight.
    pub(crate) fn decision_drive(&self, bot: &BotProfile) -> Option<Arc<DecisionDrive>> {
        self.decision_drive_with_timeout(bot, DECISION_STEP_TIMEOUT)
    }

    /// [`Self::decision_drive`] with an explicit per-request deadline.
    ///
    /// The deadline belongs to the caller's budget, not to the arm shape: one
    /// decision step answers within [`DECISION_STEP_TIMEOUT`], while a
    /// multi-step goal run (`goal_step`) pays a read, a decision and a click
    /// per step and uses its own wider bound.
    pub(crate) fn decision_drive_with_timeout(
        &self,
        bot: &BotProfile,
        timeout: Duration,
    ) -> Option<Arc<DecisionDrive>> {
        // Plan-only flight (dry-run): the arm's only verb is to click, and a
        // dry-run bot's clicks are refused. Resolving the drive anyway would
        // buy one screen read per turn, have the gate refuse the step, and
        // count an `errors` entry for a turn that never wanted to act — so the
        // layer is off, exactly like an unconfigured bot. Checked before the
        // test registry for the same reason: no path may drive a dry-run bot.
        if bot.computer.flight.is_some_and(|flight| flight.is_dry_run()) {
            return None;
        }
        #[cfg(test)]
        if let Some(drive) = fixed::drive_for(&bot.id) {
            return Some(drive);
        }
        let config = bot.computer.decision.as_ref()?;
        if !config.is_usable() {
            return None;
        }
        let api_key = self
            .inner
            .vault
            .get_secret(config.vault_key.trim())
            .ok()
            .flatten()?;
        DecisionDrive::from_config_with_timeout(config, &api_key, timeout).map(Arc::new)
    }

    /// The window and its element table for one step that reads before it
    /// decides, through the ordinary tool path.
    ///
    /// [`Self::decision_resolve_target`] picks the window, then
    /// [`Self::decision_read_target`] reads it. The chain is the one a
    /// model-issued step takes: `list_windows` resolves the window (the driver
    /// refuses a tree read without one), then `get_window_state` — content
    /// projected, compact, no screenshot — records the read as this bot's last
    /// one, so the gate's fresh-read bookkeeping, its projection and the
    /// `<untrusted_content>` envelope of a surface result are exactly the ones
    /// the model path already uses. No second read shape exists here.
    ///
    /// `None` means the target or the read failed and is already traced
    /// (reason only, never screen text); each caller decides what that costs
    /// its own arm.
    pub(crate) async fn decision_observe(
        &self,
        ctx: &TurnContext,
        server: &str,
        goal: &str,
    ) -> AgentResult<Option<DecisionObservation>> {
        let Some(target) = self.decision_resolve_target(ctx, server, goal).await? else {
            return Ok(None);
        };
        self.decision_read_target(ctx, server, target).await
    }

    /// The window one step works on: one enumeration, goal words first, else
    /// the front on-screen window.
    ///
    /// The driver refuses a read without a window, so a step resolves its read
    /// target through the same tool path — no tree walk, one enumeration.
    /// `None` means no on-screen window could be named, already traced.
    pub(crate) async fn decision_resolve_target(
        &self,
        ctx: &TurnContext,
        server: &str,
        goal: &str,
    ) -> AgentResult<Option<DecisionTarget>> {
        let windows_call = ToolCallDto {
            id: decision_call_id("windows"),
            name: format_mcp_tool_name(server, LIST_TOOL),
            arguments: json!({}),
        };
        let windows_out = self
            .execute_single_tool_with_goal(ctx, &windows_call, None)
            .await?;
        let target = if windows_out.is_error {
            None
        } else {
            parse_windows(&windows_out.text, goal)
        };
        let Some(WindowPick {
            target: target_window,
            goal_matched,
            windows,
        }) = target
        else {
            tracing::debug!(
                bot_id = %ctx.bot_id,
                turn_id = %ctx.turn_id,
                driver = "decision",
                reason = "target_unresolved",
                "decision step fell back"
            );
            return Ok(None);
        };
        tracing::debug!(
            bot_id = %ctx.bot_id,
            turn_id = %ctx.turn_id,
            driver = "decision",
            pid = target_window.pid,
            window_id = target_window.window_id,
            windows,
            goal_matched,
            "decision step target resolved"
        );
        Ok(Some(target_window))
    }

    /// Reads the element table of one already-resolved window.
    ///
    /// The goal is `None` on every call on purpose: the shadow measurement arm
    /// scores the *model's* picks, and feeding it this layer's synthetic calls
    /// would corrupt that measurement.
    ///
    /// `None` means the read failed (or the gate recorded no observation), and
    /// is already traced. A caller that pinned the window earlier can read
    /// "target gone" into it — this layer only reports that the read did not
    /// produce a table.
    pub(crate) async fn decision_read_target(
        &self,
        ctx: &TurnContext,
        server: &str,
        target: DecisionTarget,
    ) -> AgentResult<Option<DecisionObservation>> {
        let Some(control) = self.computer_control() else {
            return Ok(None);
        };
        let read = ToolCallDto {
            id: decision_call_id("read"),
            name: format_mcp_tool_name(server, READ_TOOL),
            arguments: decision_read_args(target.pid, target.window_id),
        };
        let read_outcome = self.execute_single_tool_with_goal(ctx, &read, None).await?;
        if read_outcome.is_error {
            tracing::debug!(
                bot_id = %ctx.bot_id,
                turn_id = %ctx.turn_id,
                driver = "decision",
                reason = "observation_read_failed",
                "decision step fell back"
            );
            return Ok(None);
        }

        let Some(observation) = control.observation(&ctx.bot_id) else {
            tracing::debug!(
                bot_id = %ctx.bot_id,
                turn_id = %ctx.turn_id,
                driver = "decision",
                reason = "observation_absent",
                "decision step fell back"
            );
            return Ok(None);
        };
        tracing::debug!(
            bot_id = %ctx.bot_id,
            turn_id = %ctx.turn_id,
            driver = "decision",
            elements = observation.elements.len(),
            "decision step observation"
        );
        Ok(Some(DecisionObservation {
            elements: observation.elements,
        }))
    }

    /// One decision-layer step for this turn.
    ///
    /// [`DriveStep::Acted`] means the synthetic click really ran through the
    /// tool path (approval gate, sert-sınıf baseline, audit row, post-read
    /// included) and its result is persisted as an ordinary tool result. Every
    /// other outcome left the turn's state untouched and only says "ask the
    /// main model". `Err` is the tool path's own fatal error (cancellation, a
    /// store failure) and belongs to the loop, exactly as it does elsewhere.
    pub(crate) async fn decision_step(
        &self,
        ctx: &TurnContext,
        drive: &DecisionDrive,
        goal: &str,
    ) -> AgentResult<DriveStep> {
        let Some(server) = decision_server(&ctx.bot) else {
            return Ok(DriveStep::Idle(StepOutcome::NotApplicable));
        };
        if self.computer_control().is_none() {
            return Ok(DriveStep::Idle(StepOutcome::NotApplicable));
        }
        if self
            .inner
            .external_tools
            .read()
            .map(|guard| guard.is_none())
            .unwrap_or(true)
        {
            return Ok(DriveStep::Idle(StepOutcome::NotApplicable));
        }

        // (0)+(1) The window and its observation, through the ordinary read
        // path: [`Self::decision_observe`] owns the chain (`list_windows` →
        // `get_window_state`) and the tracing, and the gate records the read
        // as this bot's last one, which is also what the click below resolves
        // its `element_token` against.
        let Some(observation) = self.decision_observe(ctx, &server, goal).await? else {
            drive.note_error();
            return Ok(DriveStep::Idle(StepOutcome::Fallback));
        };

        // (2) The decision itself.
        let outcome = drive.try_step(goal, &observation.elements).await;
        let StepOutcome::Decided { token, confidence } = outcome else {
            return Ok(DriveStep::Idle(outcome));
        };

        // (3) The action, through the same dispatch the model uses. The gate
        // resolves the token against the read just recorded, re-checks sert
        // sınıf from the element name, asks per the bot's permission level,
        // writes the audit row and takes its single post-read.
        let tool_call = ToolCallDto {
            id: decision_call_id("step"),
            name: format_mcp_tool_name(&server, CLICK_TOOL),
            arguments: json!({ "element_token": token }),
        };
        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::ToolCallStart {
                turn_id: ctx.turn_id.clone(),
                tool_call: tool_call.clone(),
            },
        )
        .await;
        let outcome = self
            .execute_single_tool_with_goal(ctx, &tool_call, None)
            .await?;
        let is_error = outcome.is_error;
        let message = crate::turn_loop::tool_result_message(&ctx.bot_id, &tool_call, &outcome);
        let preview: String = message.content_text.chars().take(280).collect();

        // The assistant row and the tool row commit together, so the history
        // stays structurally valid for the next request (strict providers
        // reject a `tool_calls` row without its results).
        self.inner
            .db
            .append_assistant_tool_turn(
                NewMessage {
                    id: None,
                    bot_id: ctx.bot_id.clone(),
                    role: MessageRole::Assistant,
                    content_text: String::new(),
                    tool_calls: vec![tool_call.clone()],
                    tool_call_id: None,
                    token_count: 0,
                    raw_artifact_path: None,
                },
                vec![message],
            )
            .await?;
        let _ = self
            .inner
            .memory
            .prune_oversized_tool_outputs(&ctx.bot_id)
            .await;
        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::ToolCallResult {
                turn_id: ctx.turn_id.clone(),
                tool_call_id: tool_call.id.clone(),
                tool_name: tool_call.name.clone(),
                output_preview: preview,
                is_error,
            },
        )
        .await;
        // Counts and the confidence only: the element label stays on screen.
        tracing::debug!(
            bot_id = %ctx.bot_id,
            turn_id = %ctx.turn_id,
            driver = "decision",
            confidence,
            is_error,
            "decision step executed"
        );
        Ok(DriveStep::Acted { tool_call, is_error })
    }
}

/// A synthetic tool-call id. Prefixed so a decision step is recognisable in the
/// timeline and the stored history, and unique so it can never collide with a
/// model-issued id.
pub(crate) fn decision_call_id(kind: &str) -> String {
    format!(
        "{DECISION_CALL_PREFIX}{kind}_{}",
        uuid::Uuid::new_v4().simple()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer_gate::ElementMeta;
    use crate::turn_loop::tests::LoopEnv;
    use crate::AgentConfig;
    use kumo_provider::{ChatToolDef, ExternalToolProvider, MockProvider, MockTurn, ToolCallPayload};
    use kumo_proto::{
        ApprovalDecision, ApprovalKind, ComputerConfig, ComputerFlightConfig,
        ComputerPermissionLevel, DecideApprovalRequest, SetVaultKeyRequest,
    };
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::time::Duration;

    fn element(token: &str, role: &str, name: &str) -> ElementMeta {
        ElementMeta {
            element_token: token.to_string(),
            role: role.to_string(),
            name: Some(name.to_string()),
            is_password: false,
            value: None,
        }
    }

    fn fixed_drive(token: Option<&str>, confidence: f32) -> Arc<DecisionDrive> {
        Arc::new(DecisionDrive {
            threshold: ComputerDecisionConfig::default().threshold(),
            arm: DecisionArm::Fixed {
                token: token.map(str::to_string),
                confidence,
            },
            stats: Mutex::new(DriveStats::default()),
        })
    }

    /// The window enumeration the double answers, in the driver's own prose
    /// shape: `list_windows` is markdown, never JSON, and a step resolves its
    /// read target through it before any tree walk. Without this row the step
    /// falls back as `target_unresolved` — which is exactly what a harness
    /// that skipped this call produced when the target-resolution step was
    /// added (the workspace gate, 2026-12-15).
    const LIST_WINDOWS_TEXT: &str = "> - Calculator.exe (pid 100) \"Calculator\" [window_id: 42]";

    /// The computer-side driver double: answers the window list, the read with
    /// an element table and a click with a success payload, and records every
    /// call it saw.
    struct Surface {
        calls: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
        elements: Vec<serde_json::Value>,
        revision: AtomicU64,
        read_fails: bool,
    }

    impl Surface {
        fn new(names: &[(&str, &str, &str)]) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                elements: names
                    .iter()
                    .map(|(token, role, name)| {
                        json!({
                            "element_token": token,
                            "role": role,
                            "name": name,
                            // Fail-closed projection: only an explicit `false`
                            // classifies as a normal form target.
                            "is_password": false,
                        })
                    })
                    .collect(),
                revision: AtomicU64::new(1),
                read_fails: false,
            }
        }

        fn failing_read() -> Self {
            let mut surface = Self::new(&[]);
            surface.read_fails = true;
            surface
        }

        fn calls(&self) -> Vec<(String, serde_json::Value)> {
            self.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        fn clicks(&self) -> Vec<serde_json::Value> {
            self.calls()
                .into_iter()
                .filter(|(name, _)| name.ends_with("__click"))
                .map(|(_, args)| args)
                .collect()
        }

        /// Tool names in the order the double saw them, so a test can hold the
        /// chain (list → read → click) instead of only its parts.
        fn call_names(&self) -> Vec<String> {
            self.calls().into_iter().map(|(name, _)| name).collect()
        }

        fn reads(&self) -> usize {
            self.calls()
                .into_iter()
                .filter(|(name, _)| name.ends_with("__get_window_state"))
                .count()
        }
    }

    #[async_trait::async_trait]
    impl ExternalToolProvider for Surface {
        async fn list_tools(&self) -> Vec<ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(
            &self,
            _name: &str,
            _args: serde_json::Value,
        ) -> anyhow::Result<String> {
            anyhow::bail!("this double answers through call_tool_payload")
        }

        async fn call_tool_payload(
            &self,
            name: &str,
            args: serde_json::Value,
        ) -> anyhow::Result<ToolCallPayload> {
            self.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((name.to_string(), args));
            // The enumeration comes first on the real chain: a step cannot read
            // a tree before it knows which window it is reading.
            if name.ends_with("__list_windows") {
                return Ok(ToolCallPayload {
                    text: LIST_WINDOWS_TEXT.to_string(),
                    is_error: false,
                    images: Vec::new(),
                    structured: None,
                });
            }
            if name.ends_with("__get_window_state") {
                if self.read_fails {
                    return Ok(ToolCallPayload {
                        text: "window_minimized".to_string(),
                        is_error: true,
                        images: Vec::new(),
                        structured: None,
                    });
                }
                let revision = self.revision.fetch_add(1, Ordering::SeqCst);
                return Ok(ToolCallPayload {
                    text: "window tree".to_string(),
                    is_error: false,
                    images: Vec::new(),
                    structured: Some(json!({
                        "pid": 100,
                        "window_id": 42,
                        "ui_tree_revision": revision,
                        "snapshot_id": "s1",
                        "elements": self.elements.clone(),
                    })),
                });
            }
            let revision = self.revision.fetch_add(1, Ordering::SeqCst);
            Ok(ToolCallPayload {
                text: "clicked".to_string(),
                is_error: false,
                images: Vec::new(),
                structured: Some(json!({
                    "pid": 100,
                    "window_id": 42,
                    "ui_tree_revision": revision,
                    "snapshot_id": "s1",
                    "elements": self.elements.clone(),
                })),
            })
        }
    }

    fn decision_config() -> ComputerDecisionConfig {
        ComputerDecisionConfig {
            enabled: true,
            model: "gemini-decision-1".to_string(),
            threshold_pct: 85,
            vault_key: "gemini_decision".to_string(),
        }
    }

    fn computer_config(
        level: ComputerPermissionLevel,
        decision: Option<ComputerDecisionConfig>,
    ) -> ComputerConfig {
        ComputerConfig {
            mode: ComputerMode::Computer,
            permission_level: level,
            mcp_servers: vec!["computer-ccddeeff".to_string()],
            decision,
            ..Default::default()
        }
    }

    async fn env_with(
        label: &str,
        level: ComputerPermissionLevel,
        decision: Option<ComputerDecisionConfig>,
        surface: Arc<Surface>,
    ) -> (LoopEnv, Arc<AtomicUsize>) {
        let env = LoopEnv::new(label, AgentConfig::default()).await;
        env.set_computer(computer_config(level, decision)).await;
        env.agent.set_external_tools(surface);
        env.agent.set_computer_control(Arc::new(
            crate::computer_gate::SharedComputerControl::new(Arc::new(
                kumo_security::computer_control::ComputerControl::new(),
            )),
        ));
        let prompted = Arc::new(AtomicUsize::new(0));
        (env, prompted)
    }

    /// Answers every computer-action prompt with `approve`, counting prompts.
    /// Mirrors the gate harness in `policy` tests: the gate is the production
    /// one, only the human is scripted.
    fn script_approver(env: &LoopEnv, prompted: Arc<AtomicUsize>, approve: bool) {
        let mut rx = env.agent.inner.event_tx.subscribe();
        let gate = env.agent.inner.approval_gate.clone();
        tokio::spawn(async move {
            while let Ok(envelope) = rx.recv().await {
                let EventKind::ApprovalRequested { approval } = envelope.kind else {
                    continue;
                };
                if !matches!(approval.kind, ApprovalKind::ComputerAction) {
                    continue;
                }
                prompted.fetch_add(1, Ordering::SeqCst);
                let _ = gate
                    .decide(
                        &approval.id,
                        DecideApprovalRequest {
                            decision: if approve {
                                ApprovalDecision::Approve
                            } else {
                                ApprovalDecision::Deny
                            },
                            decided_by: "tester".into(),
                            reason: None,
                            always: false,
                        },
                    )
                    .await;
            }
        });
    }

    async fn ctx_for(env: &LoopEnv) -> TurnContext {
        let bot = env
            .agent
            .inner
            .db
            .get_bot(&env.bot_id)
            .await
            .expect("bot read")
            .expect("bot exists");
        TurnContext {
            bot_id: env.bot_id.clone(),
            bot,
            turn_id: "turn_decision_probe".into(),
            delegation_depth: 0,
            cancel: crate::CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        }
    }

    fn store_key(env: &LoopEnv, name: &str, value: &str) {
        env.agent
            .inner
            .vault
            .set_secret(SetVaultKeyRequest {
                key_name: name.to_string(),
                secret_value: value.to_string(),
                provider_hint: None,
            })
            .expect("vault write");
    }

    // ---- (a) no configuration, or no key: no extra call at all -----------

    #[tokio::test]
    async fn an_absent_arm_makes_no_extra_call_and_the_turn_is_unchanged() {
        // Switch off: the drive never exists, so the surface sees no read and
        // the model still answers the turn.
        let surface = Arc::new(Surface::new(&[("s1:0", "Button", "Settings page")]));
        let (env, _prompted) = env_with(
            "decision_off",
            ComputerPermissionLevel::Open,
            Some(ComputerDecisionConfig {
                enabled: false,
                ..decision_config()
            }),
            surface.clone(),
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
        env.agent.register_provider(&env.bot_id, mock.clone());
        let result = env.agent.run_turn(&env.bot_id, "open the settings page").await;
        assert!(result.is_ok(), "the turn completes through the model: {result:?}");
        assert_eq!(surface.reads(), 0, "flag off: not one driver call");
        assert_eq!(surface.calls().len(), 0, "flag off: no call at all");
        assert_eq!(mock.recorded_requests().len(), 1, "the model answered as before");

        // Switch on but no key in the Vault: same story — the arm is absent,
        // not an arm that fails on every call.
        let surface = Arc::new(Surface::new(&[("s1:0", "Button", "Settings page")]));
        let (env, _prompted) = env_with(
            "decision_no_key",
            ComputerPermissionLevel::Open,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
        env.agent.register_provider(&env.bot_id, mock.clone());
        let result = env.agent.run_turn(&env.bot_id, "open the settings page").await;
        assert!(result.is_ok(), "the turn completes through the model: {result:?}");
        assert_eq!(surface.calls().len(), 0, "no key: no driver call");
        assert_eq!(mock.recorded_requests().len(), 1);
        assert!(
            env.agent.decision_drive(&ctx_for(&env).await.bot).is_none(),
            "no key builds no drive"
        );

        // And with a key, the live arm answers `Unavailable` for a blank key
        // only after the configuration is usable — still no turn failure.
        assert!(DecisionDrive::from_config_with_timeout(&decision_config(), "", DECISION_STEP_TIMEOUT).is_none());
        assert!(DecisionDrive::from_config_with_timeout(
            &ComputerDecisionConfig {
                enabled: false,
                ..decision_config()
            },
            "live-key",
            DECISION_STEP_TIMEOUT,
        )
        .is_none());
        assert!(DecisionDrive::from_config_with_timeout(&decision_config(), "live-key", DECISION_STEP_TIMEOUT).is_some());
    }

    // ---- (b) a confident decision clicks through the approval gate -------

    #[tokio::test]
    async fn a_plan_only_flight_keeps_the_decision_layer_off() {
        // Dry-run: the arm's only verb is to click, and its clicks are
        // refused. Resolving the drive would buy a screen read per turn and
        // grow the `errors` counter for a turn that never wanted to act, so
        // the layer is off exactly like an unconfigured bot.
        let surface = Arc::new(Surface::new(&[("s1:1", "Button", "Settings page")]));
        let (env, _prompted) = env_with(
            "decision_dry_run",
            ComputerPermissionLevel::AskAll,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        env.set_computer(ComputerConfig {
            flight: Some(ComputerFlightConfig { dry_run: true }),
            ..computer_config(
                ComputerPermissionLevel::AskAll,
                Some(decision_config()),
            )
        })
        .await;
        store_key(&env, "gemini_decision", "test-key");
        // A drive exists for this bot in the test registry; the dry-run gate
        // must answer `None` anyway, so no path can drive a plan-only bot.
        let drive = fixed_drive(Some("s1:1"), 0.99);
        fixed::register(&env.bot_id, drive.clone());

        let ctx = ctx_for(&env).await;
        assert!(
            env.agent.decision_drive(&ctx.bot).is_none(),
            "dry-run resolves no drive, even with a usable config, a stored key \
             and a registered arm"
        );
        let step = env
            .agent
            .decision_step(&ctx, &drive, "open the settings page")
            .await
            .expect("a dry-run step never fails the turn");
        assert!(
            matches!(step, DriveStep::Idle(StepOutcome::NotApplicable)),
            "dry-run is 'not applicable', not a fallback: {step:?}"
        );
        assert!(
            surface.calls().is_empty(),
            "not one enumeration, read or click: {:?}",
            surface.call_names()
        );

        // The turn itself is the model's, exactly like an unconfigured bot.
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("plan: ...")]));
        env.agent.register_provider(&env.bot_id, mock.clone());
        let result = env
            .agent
            .run_turn(&env.bot_id, "open the settings page")
            .await;
        assert!(
            result.is_ok(),
            "the turn completes through the model: {result:?}"
        );
        assert_eq!(surface.calls().len(), 0, "dry-run: still no driver call");
        assert_eq!(mock.recorded_requests().len(), 1);
    }

    #[tokio::test]
    async fn a_confident_decision_clicks_through_the_approval_gate() {
        let surface = Arc::new(Surface::new(&[
            ("s1:0", "StaticText", "Release notes"),
            ("s1:1", "Button", "Settings page"),
        ]));
        let (env, prompted) = env_with(
            "decision_asks",
            ComputerPermissionLevel::AskAll,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        store_key(&env, "gemini_decision", "test-key");
        script_approver(&env, prompted.clone(), true);
        let drive = fixed_drive(Some("s1:1"), 0.93);
        fixed::register(&env.bot_id, drive.clone());
        assert!(
            DecisionDrive::from_config_with_timeout(&decision_config(), "test-key", DECISION_STEP_TIMEOUT).is_some(),
            "the live arm builds from a usable configuration and a stored key"
        );

        let ctx = ctx_for(&env).await;
        let step = env
            .agent
            .decision_step(&ctx, &drive, "open the settings page")
            .await
            .expect("the step never fails the turn");
        let DriveStep::Acted { tool_call, is_error } = step else {
            panic!("a confident decision acts: {step:?}");
        };
        assert!(!is_error, "the click itself succeeded");
        let names = surface.call_names();
        assert_eq!(
            names.len(),
            4,
            "one step is list → read → click → the gate's post-read: {names:?}"
        );
        assert!(
            names[0].ends_with("__list_windows"),
            "the enumeration resolves the window first: {names:?}"
        );
        assert!(
            names[1].ends_with("__get_window_state"),
            "the read follows the enumeration, on the window it named: {names:?}"
        );
        assert!(
            names[2].ends_with("__click"),
            "the action is the third call: {names:?}"
        );
        assert!(
            names[3].ends_with("__get_window_state"),
            "the gate takes its single post-read last: {names:?}"
        );
        assert_eq!(
            surface.clicks().len(),
            1,
            "exactly one synthetic click reached the driver"
        );
        assert_eq!(
            surface.clicks()[0]["element_token"], json!("s1:1"),
            "the click targets the candidate the decision picked"
        );
        assert_eq!(
            prompted.load(Ordering::SeqCst),
            1,
            "HerŞeyiSor asked the user before the click (the approval gate is on the path)"
        );
        assert!(tool_call.id.starts_with(DECISION_CALL_PREFIX));
        assert!(tool_call.name.ends_with("__click"));

        let rows = env
            .agent
            .inner
            .db
            .list_computer_action_audit(Some(&env.bot_id), 50)
            .await
            .expect("audit read");
        assert!(
            rows.iter()
                .any(|row| row.tool_name.ends_with("__click") && row.decision == "asked_approved"),
            "the gate wrote its own row for the click: {rows:?}"
        );

        // The pair the model reads next: an assistant `tool_calls` row plus
        // its persisted tool result, wrapped as data like every surface result.
        let messages = env
            .agent
            .inner
            .db
            .list_messages(&env.bot_id)
            .await
            .expect("message read");
        let last_two = &messages[messages.len() - 2..];
        assert_eq!(last_two[0].role, MessageRole::Assistant);
        assert_eq!(last_two[0].tool_calls.len(), 1, "the click is declared");
        assert_eq!(last_two[1].role, MessageRole::Tool);
        assert_eq!(
            last_two[1].tool_call_id.as_deref(),
            Some(tool_call.id.as_str()),
            "the result names the call it belongs to"
        );
        assert!(
            last_two[1].content_text.contains("untrusted_content"),
            "the surface result keeps its data envelope: {}",
            last_two[1].content_text
        );
    }

    #[tokio::test]
    async fn a_denied_decision_never_reaches_the_driver() {
        let surface = Arc::new(Surface::new(&[("s1:1", "Button", "Settings page")]));
        let (env, prompted) = env_with(
            "decision_denied",
            ComputerPermissionLevel::AskAll,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        store_key(&env, "gemini_decision", "test-key");
        script_approver(&env, prompted.clone(), false);
        let drive = fixed_drive(Some("s1:1"), 0.99);
        let ctx = ctx_for(&env).await;

        let step = env
            .agent
            .decision_step(&ctx, &drive, "open the settings page")
            .await
            .expect("a denial is a tool result, not a turn error");
        let DriveStep::Acted { is_error, .. } = step else {
            panic!("the step ran and was refused: {step:?}");
        };
        assert!(is_error, "the denial is reported as a failed action");
        assert!(surface.clicks().is_empty(), "the driver never saw the click");
        assert_eq!(prompted.load(Ordering::SeqCst), 1, "the user was asked");
    }

    // ---- (c) a low-confidence answer leaves the step to the model --------

    #[tokio::test]
    async fn a_low_confidence_answer_acts_on_nothing_and_the_model_keeps_the_step() {
        let surface = Arc::new(Surface::new(&[("s1:1", "Button", "Settings page")]));
        let (env, _prompted) = env_with(
            "decision_low",
            ComputerPermissionLevel::Open,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        store_key(&env, "gemini_decision", "test-key");
        let drive = fixed_drive(Some("s1:1"), 0.42);
        fixed::register(&env.bot_id, drive.clone());
        let ctx = ctx_for(&env).await;

        let step = env
            .agent
            .decision_step(&ctx, &drive, "open the settings page")
            .await
            .expect("below threshold is a fallback, not an error");
        assert_eq!(
            step,
            DriveStep::Idle(StepOutcome::Fallback),
            "0.42 < 0.85 must not act"
        );
        assert!(surface.clicks().is_empty(), "no click at low confidence");
        let stats = drive.stats();
        assert_eq!(stats.steps, 0, "not one step was taken");
        assert_eq!(stats.fallbacks, 1, "the attempt is counted as a fallback");
        assert_eq!(stats.errors, 0);

        // The model keeps the step: a real turn answers even with the arm
        // installed, because a fallback never blocks the request.
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
        env.agent.register_provider(&env.bot_id, mock.clone());
        let result = env.agent.run_turn(&env.bot_id, "open the settings page").await;
        assert!(result.is_ok(), "the model path still answers: {result:?}");
        assert!(surface.clicks().is_empty(), "still not one click");
        assert_eq!(mock.recorded_requests().len(), 1, "exactly the model's own call");
    }

    // ---- (d) sert sınıf is never a candidate -----------------------------

    #[tokio::test]
    async fn hard_class_and_sensitive_elements_are_never_candidates() {
        let elements = [
            element("s1:0", "Button", "Gönder"),
            element("s1:1", "Button", "Delete invoice"),
            element("s1:2", "Button", "Settings page"),
            ElementMeta {
                element_token: "s1:3".into(),
                role: "Edit".into(),
                name: Some("Password".into()),
                // Fail-closed classification: the name alone already
                // classifies sensitive.
                is_password: false,
                value: None,
            },
        ];
        let refs = decision_elements(&elements);
        assert_eq!(refs.len(), 1, "only the ordinary button survives: {refs:?}");
        assert_eq!(refs[0].token, "s1:2");
        assert_eq!(
            decision_candidates(&refs).len(),
            1,
            "the candidate list holds no sert-sınıf or sensitive element"
        );

        // A decision that names a hard-class token anyway is refused: the
        // closed-set rule is what makes this layer safe.
        let drive = fixed_drive(Some("s1:0"), 0.99);
        let outcome = drive.try_step("send the invoice", &elements).await;
        assert_eq!(outcome, StepOutcome::Fallback);
        assert_eq!(drive.stats().errors, 1, "an outside pick is an error");

        // The same arm naming a real candidate acts.
        let ok = fixed_drive(Some("s1:2"), 0.99);
        let outcome = ok.try_step("open the settings page", &elements).await;
        assert_eq!(
            outcome,
            StepOutcome::Decided {
                token: "s1:2".into(),
                confidence: 0.99,
            }
        );

        // No elements at all, and an arm with no opinion: both fall back, and
        // only the first of them is a counted fallback rather than an error.
        let empty = fixed_drive(Some("s1:2"), 0.99);
        assert_eq!(
            empty.try_step("open the settings page", &[]).await,
            StepOutcome::Fallback
        );
        let silent = fixed_drive(None, 1.0);
        assert_eq!(
            silent.try_step("open the settings page", &elements).await,
            StepOutcome::Fallback,
            "an arm with no opinion is a fallback, not an error"
        );
        assert_eq!(silent.stats().errors, 0);
    }

    /// The driver contract (`03-describe-get_window_state`): `is_password` is
    /// carried on `Edit` rows only, so the gate's fail-closed projection marks
    /// every button as "unknown flag" — sensitive. Measured on a live ACP turn
    /// (2026-12-15, 37 elements): reusing the write classifier verbatim left
    /// the candidate set empty forever. A click does not type, so the flag is
    /// asked only where the driver carries it.
    #[test]
    fn a_button_from_a_real_read_is_still_a_candidate() {
        let read_projection = [
            ElementMeta {
                element_token: "s1:4".into(),
                role: "Button".into(),
                name: Some("Yedi".into()),
                // What the gate records for a row the driver did not flag.
                is_password: true,
                value: None,
            },
            ElementMeta {
                element_token: "s1:5".into(),
                role: "Edit".into(),
                name: Some("Search".into()),
                is_password: true,
                value: None,
            },
            ElementMeta {
                element_token: "s1:6".into(),
                role: "Button".into(),
                name: Some("Show password".into()),
                is_password: false,
                value: None,
            },
        ];
        let refs = decision_elements(&read_projection);
        assert_eq!(refs.len(), 1, "only the ordinary button survives: {refs:?}");
        assert_eq!(refs[0].token, "s1:4");
        assert_eq!(decision_candidates(&refs).len(), 1);
        let breakdown = element_breakdown(&read_projection);
        assert_eq!(breakdown.total, 3);
        assert_eq!(breakdown.sensitive, 2, "the Edit and the named button");
        assert_eq!(breakdown.kept, 1);
    }

    #[test]
    fn the_window_list_markdown_resolves_the_goal_window_and_skips_off_screen() {
        // The driver answers prose with a `> ` prefix per line and an
        // `[off-screen]` suffix; the previous window of a live turn printed
        // exactly this and the parser dropped every row.
        let text = "<untrusted_content source=\"computer:list_windows\">\n\
                    > Found 3 window(s) across 3 app(s); 2 on-screen.\n\
                    > - msedge.exe (pid 16564) \"Hesap Makinesi - Edge\" [window_id: 983812] [off-screen]\n\
                    > - OpenCode.exe (pid 4596) \"Computer use\" [window_id: 131390]\n\
                    > - win32calc.exe (pid 23732) \"Hesap Makinesi\" [window_id: 3213132]\n\
                    </untrusted_content>";
        let pick = parse_windows(text, "Hesap Makinesi penceresinde 7 tusuna tikla")
            .expect("an on-screen window resolves");
        assert_eq!(pick.target.pid, 23732, "the goal's words pick the calculator");
        assert_eq!(pick.target.window_id, 3213132);
        assert!(pick.goal_matched);
        assert_eq!(pick.windows, 2, "the off-screen row never competes");

        // No goal word matches any title: the front on-screen window is used.
        let pick = parse_windows(text, "save the quarterly report").expect("front window");
        assert_eq!(pick.target.pid, 4596);
        assert!(!pick.goal_matched);

        // Nothing on screen parses: no target, and the caller falls back.
        assert!(parse_windows("> Found 1 window(s).", "open it").is_none());
        assert!(parse_windows(
            "> - msedge.exe (pid 1) \"X\" [window_id: 9] [off-screen]",
            "open it"
        )
        .is_none());
    }

    // ---- (e) the per-turn cap hands the turn back to the model ----------

    #[tokio::test]
    async fn the_per_turn_cap_hands_the_turn_back_to_the_model() {
        assert_eq!(MAX_DECISION_STEPS_PER_TURN, 8);
        let surface = Arc::new(Surface::new(&[("s1:1", "Button", "Settings page")]));
        let (env, _prompted) = env_with(
            "decision_cap",
            ComputerPermissionLevel::Open,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        store_key(&env, "gemini_decision", "test-key");
        fixed::register(&env.bot_id, fixed_drive(Some("s1:1"), 0.99));
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        let result = env.agent.run_turn(&env.bot_id, "open the settings page").await;
        assert!(result.is_ok(), "the model finishes the turn: {result:?}");
        assert_eq!(
            surface.clicks().len(),
            MAX_DECISION_STEPS_PER_TURN as usize,
            "the drive took exactly the cap, no more"
        );
        assert_eq!(
            mock.recorded_requests().len(),
            1,
            "past the cap the loop asks the main model exactly once"
        );
    }

    #[tokio::test]
    async fn a_refused_decision_is_not_retried_by_the_drive() {
        // One denial ends the drive for the turn: the layer must not hammer
        // the same approval prompt up to the step cap. The model reads the
        // refusal and decides what to do instead.
        let surface = Arc::new(Surface::new(&[("s1:1", "Button", "Settings page")]));
        let (env, prompted) = env_with(
            "decision_refused_once",
            ComputerPermissionLevel::AskAll,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        store_key(&env, "gemini_decision", "test-key");
        script_approver(&env, prompted.clone(), false);
        fixed::register(&env.bot_id, fixed_drive(Some("s1:1"), 0.99));
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        let result = env.agent.run_turn(&env.bot_id, "open the settings page").await;
        assert!(result.is_ok(), "the turn ends through the model: {result:?}");
        assert_eq!(
            prompted.load(Ordering::SeqCst),
            1,
            "the user is asked once, not once per remaining step"
        );
        assert!(surface.clicks().is_empty(), "the denial never reached the driver");
        assert_eq!(mock.recorded_requests().len(), 1, "the model took the next step");
    }

    // ---- a failing layer can never kill the turn ------------------------

    #[tokio::test]
    async fn a_failed_observation_read_falls_back_without_a_click() {
        let surface = Arc::new(Surface::failing_read());
        let (env, _prompted) = env_with(
            "decision_read_error",
            ComputerPermissionLevel::Open,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        store_key(&env, "gemini_decision", "test-key");
        let drive = fixed_drive(Some("s1:1"), 0.99);
        let ctx = ctx_for(&env).await;

        let step = env
            .agent
            .decision_step(&ctx, &drive, "open the settings page")
            .await
            .expect("a driver refusal is a fallback, never a turn error");
        assert_eq!(step, DriveStep::Idle(StepOutcome::Fallback));
        assert_eq!(drive.stats().errors, 1, "the failed read is counted");
        assert!(surface.clicks().is_empty(), "nothing was pressed");

        // And a decision timeout is the same shape: the live arm answers
        // `Unavailable` (no key, or a 4xx/5xx/timeout) and `try_step` falls
        // back instead of erroring.
        let no_answer = fixed_drive(None, 1.0);
        let elements = [element("s1:1", "Button", "Settings page")];
        let outcome = no_answer.try_step("open the settings page", &elements).await;
        assert_eq!(outcome, StepOutcome::Fallback);

        let config = decision_config();
        assert_eq!(config.threshold(), 0.85);
        assert_eq!(DECISION_STEP_TIMEOUT, Duration::from_millis(800));
        const {
            assert!(crate::computer_shadow::SHADOW_CANDIDATE_LIMIT <= MAX_DECISION_CANDIDATES);
        }
    }

    #[test]
    fn the_goal_is_the_turn_text_capped_and_a_blank_one_is_absent() {        assert_eq!(decision_goal("open the settings page").as_deref(), Some("open the settings page"));
        assert_eq!(decision_goal("   \n\t "), None);
        let long = "x".repeat(MAX_GOAL_CHARS + 40);
        assert_eq!(
            decision_goal(&long).expect("long goal").chars().count(),
            MAX_GOAL_CHARS
        );
    }

    #[test]
    fn a_computer_surface_name_is_recognised_and_a_general_tool_is_not() {
        assert!(is_computer_surface_tool("mcp__computer-ccddeeff__click"));
        assert!(is_computer_surface_tool("mcp__browser-b1__browser_click"));
        assert!(!is_computer_surface_tool("mcp__github__search"));
        assert!(!is_computer_surface_tool("fs_read"));
    }

    #[test]
    fn the_drive_refuses_to_name_itself_with_counts_of_screen_text() {
        let drive = fixed_drive(Some("s1:1"), 0.99);
        let rendered = format!("{drive:?}");
        assert!(rendered.contains("fixed"));
        assert!(rendered.contains("threshold"));
        assert!(!rendered.contains("Settings"));
    }

    #[tokio::test]
    async fn open_mode_asks_nothing_and_still_audits_the_decision_click() {
        // The permission level, not this layer, decides whether to ask: the
        // same configuration under `Açık` auto-allows with an audit row and
        // never prompts, exactly as it does for the model.
        let surface = Arc::new(Surface::new(&[("s1:1", "Button", "Settings page")]));
        let (env, prompted) = env_with(
            "decision_open_mode",
            ComputerPermissionLevel::Open,
            Some(decision_config()),
            surface.clone(),
        )
        .await;
        store_key(&env, "gemini_decision", "test-key");
        script_approver(&env, prompted.clone(), true);
        let drive = fixed_drive(Some("s1:1"), 0.95);
        let ctx = ctx_for(&env).await;
        let step = env
            .agent
            .decision_step(&ctx, &drive, "open the settings page")
            .await
            .expect("step");
        assert!(matches!(step, DriveStep::Acted { is_error: false, .. }));
        assert_eq!(prompted.load(Ordering::SeqCst), 0, "Açık asks nothing");
        let rows = env
            .agent
            .inner
            .db
            .list_computer_action_audit(Some(&env.bot_id), 50)
            .await
            .expect("audit read");
        assert!(
            rows.iter()
                .any(|row| row.tool_name.ends_with("__click") && row.reason == "open_mode"),
            "the silent pass is still audited: {rows:?}"
        );
    }
}
