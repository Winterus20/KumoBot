//! Daemon-side glue for the verified action-replay cache.
//!
//! `kumo_computer::replay` owns the rules (key shape, signature, the
//! store gate and the read-only predicate). This module owns the wire: it
//! turns one driver read into [`ElementDescriptor`]s, derives the cache key
//! from the call plus that read, describes an approved plan without any
//! snapshot token, and rebuilds a stored plan over **fresh** tokens.
//!
//! Every rule here is pure, so the whole store/lookup contract is unit-testable
//! without a desktop: nothing in this file performs I/O.
//!
//! Two deliberate narrowings, both fail-closed:
//!
//! 1. Only target-addressed, text-free verbs are stored (`click`,
//!    `double_click`, `right_click`). `kumo_computer::replay::ReplayStep`
//!    carries verb + role + label and nothing else, so a step that needs typed
//!    text, a key, a drag destination or a menu path can never be reproduced
//!    faithfully — storing it would replay a plan nobody described.
//! 2. A read with no elements, and a stored plan with no steps, are never
//!    reused: an empty picture proves nothing, and an empty sequence is not a
//!    plan.

use kumo_computer::replay::{
    intent_norm, replay_predicate_holds, verify_before_store, ReplayKey, ReplayStep,
};
use kumo_computer::resolve::ElementDescriptor;
use kumo_computer::semantic::{ActStep, StepVerb};
use serde_json::{json, Value};

/// Driver read used to verify a stored plan (read-only, never a mutation).
pub const OBSERVATION_TOOL: &str = "get_window_state";

/// App id used when the read names no window class or title.
pub const FALLBACK_APP_ID: &str = "desktop";

/// Intent used when the call named none and the steps describe nothing.
pub const FALLBACK_INTENT: &str = "computer act";

/// The stored plan could not be decoded (corrupt row, unknown verb, no step).
pub const MISS_UNREADABLE: &str = "stored_steps_unreadable";
/// The current read no longer shows the stored picture.
pub const MISS_PREDICATE: &str = "predicate_mismatch";
/// The read carried no elements at all.
pub const MISS_EMPTY_READ: &str = "observation_empty";
/// A verified step's role/label no longer resolves to a live element token.
pub const MISS_TARGET: &str = "fresh_target_missing";
/// A verified step's role/label matched multiple live elements (ambiguous).
pub const MISS_AMBIGUOUS: &str = "fresh_target_ambiguous";

/// The read the replay decision was taken against.
///
/// Held after the decision so a successful normal execution can store the plan
/// under the element table it was planned on, not under a picture nobody
/// verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedTree {
    /// Bot the read belongs to (part of the cache key).
    pub bot_id: String,
    /// App identity derived from the read ([`app_id_from_observation`]).
    pub app_id: String,
    /// Signature of this read ([`tree_signature`]).
    pub tree_sig: String,
    /// The elements of this read.
    pub elements: Vec<ElementDescriptor>,
}

/// The replay key of one call over one read: `(bot, app, intent, picture)`.
pub fn replay_key(tree: &ObservedTree, intent_norm: String) -> ReplayKey {
    ReplayKey {
        bot_id: tree.bot_id.clone(),
        app_id: tree.app_id.clone(),
        intent_norm,
        tree_sig: tree.tree_sig.clone(),
    }
}

/// What the verified-replay cache decided for one `computer_act` call.
#[derive(Debug, Clone, PartialEq)]
pub enum ReplayAttempt {
    /// No reuse decision was possible: not a `computer_act`, nothing storable,
    /// or no cached row for this bot. The reason is telemetry, never a refusal.
    Skipped(&'static str),
    /// A cached plan was checked against the current read and could not be
    /// reused; the caller runs the planner as usual.
    Miss(&'static str),
    /// A cached plan verified against the current read and is ready to execute.
    Hit {
        /// `computer_act` arguments carrying the rebuilt steps (fresh tokens).
        steps: Value,
        /// Row id of the reused entry, for the hit counter.
        entry_id: String,
    },
}

impl ReplayAttempt {
    /// True when the plan came from the cache.
    pub fn is_hit(&self) -> bool {
        matches!(self, Self::Hit { .. })
    }

    /// The rebuilt `computer_act` arguments of a hit.
    pub fn hit_steps(&self) -> Option<&Value> {
        match self {
            Self::Hit { steps, .. } => Some(steps),
            _ => None,
        }
    }

    /// Stable telemetry token: `replay_hit`, `replay_miss` or `replay_skipped`.
    pub fn token(&self) -> &'static str {
        match self {
            Self::Skipped(_) => "replay_skipped",
            Self::Miss(_) => "replay_miss",
            Self::Hit { .. } => "replay_hit",
        }
    }

    /// Audit reason for this attempt.
    ///
    /// The documented gate reason stays the prefix; a consulted cache appends
    /// its token, and a call that never consulted the cache keeps the reason
    /// untouched so no reader sees a meaningless suffix.
    pub fn audit_reason(&self, reason: &str) -> String {
        match self {
            Self::Skipped(_) => reason.to_string(),
            _ => format!("{reason}+{}", self.token()),
        }
    }

    /// The detailed code behind a skip or a miss (`None` for a hit).
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Skipped(code) | Self::Miss(code) => Some(*code),
            Self::Hit { .. } => None,
        }
    }
}

/// Whether this verb may be cached and replayed without extra arguments.
///
/// See module docs: only the click family needs nothing but its target.
pub fn replayable_verb(verb: StepVerb) -> bool {
    matches!(
        verb,
        StepVerb::Click | StepVerb::DoubleClick | StepVerb::RightClick
    )
}

/// The observation object of one read payload.
///
/// A direct `get_window_state` read puts its fields at the top level; the
/// engine's batch/`computer_act` result nests the same read under
/// `observation` (and some wrappers under `state`). Both shapes are read here
/// so store and lookup always compare like with like.
pub fn observation_object(structured: &Value) -> Option<&Value> {
    if !structured.is_object() {
        return None;
    }
    for key in ["observation", "state"] {
        if let Some(inner) = structured.get(key) {
            if inner.is_object() {
                return Some(inner);
            }
        }
    }
    Some(structured)
}

/// Elements of one read, in the order the read reported them.
///
/// `index` is the read's own `element_index` when it names one, otherwise the
/// row position — the signature is taken in this order, so it must be stable
/// across two reads of the same picture.
pub fn observation_elements(structured: &Value) -> Vec<ElementDescriptor> {
    let Some(observation) = observation_object(structured) else {
        return Vec::new();
    };
    let Some(elements) = observation.get("elements").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut descriptors = Vec::with_capacity(elements.len());
    for (position, element) in elements.iter().enumerate() {
        let Some(element_token) = element.get("element_token").and_then(Value::as_str) else {
            continue;
        };
        if element_token.trim().is_empty() {
            continue;
        }
        let index = element
            .get("element_index")
            .or_else(|| element.get("index"))
            .and_then(Value::as_u64)
            .unwrap_or(position as u64);
        descriptors.push(ElementDescriptor {
            element_token: element_token.to_string(),
            role: element
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            label: element
                .get("name")
                .or_else(|| element.get("label"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string),
            index,
            // Interactive = the read said so, or the element advertises
            // actions. Never guessed upward: resolving is not this module's
            // job, and an unknown answer here must not claim an action.
            interactive: element.get("interactive").and_then(Value::as_bool).unwrap_or(false)
                || element
                    .get("actions")
                    .and_then(Value::as_array)
                    .is_some_and(|actions| !actions.is_empty()),
            offscreen: element.get("offscreen").and_then(Value::as_bool).unwrap_or(false)
                || element
                    .get("visible")
                    .and_then(Value::as_bool)
                    .is_some_and(|visible| !visible),
            // Positive password signal only. The driver's `is_password` is
            // tri-state, and the fail-closed "a silent read is sensitive"
            // rule belongs to the **text-write** gate
            // (`kumo-agent::computer_gate`), which this descriptor never feeds:
            // the replay cache stores no text at all (see `replayable_verb`),
            // so an unknown flag here cannot leak a secret — while an explicit
            // `true` still refuses the plan.
            password: element
                .get("is_password")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            // Per-element hard class is not part of the read; the plan-level
            // word list (`kumo-server`'s own `detect_hard_class`) carries it.
            hard_class: false,
        });
    }
    descriptors
}

/// App id of one read: the window class first (stable across title changes),
/// then the title, then [`FALLBACK_APP_ID`].
pub fn app_id_from_observation(structured: &Value) -> String {
    let Some(observation) = observation_object(structured) else {
        return FALLBACK_APP_ID.to_string();
    };
    let text = |key: &str| {
        observation
            .get(key)
            .and_then(Value::as_str)
            .or_else(|| {
                observation
                    .get("window")
                    .and_then(|window| window.get(key))
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(intent_norm)
            .filter(|value| !value.is_empty())
    };
    for key in ["app_id", "class", "window_class", "title", "window_title"] {
        if let Some(value) = text(key) {
            return value;
        }
    }
    FALLBACK_APP_ID.to_string()
}

/// Canonical intent of one `computer_act` call.
///
/// The model's own `intent` argument wins. Otherwise the call is described by
/// its steps — verb plus the target's role and label — which is stable across
/// token churn and independent of arg ordering. A call that describes nothing
/// falls back to [`FALLBACK_INTENT`] so the key is never blank.
pub fn intent_for(arguments: &Value, steps: &[ActStep], elements: &[ElementDescriptor]) -> String {
    if let Some(named) = arguments.get("intent").and_then(Value::as_str) {
        let folded = intent_norm(named);
        if !folded.is_empty() {
            return folded;
        }
    }

    let mut described = Vec::with_capacity(steps.len());
    for step in steps {
        match step_element(step, elements) {
            Some(element) => described.push(format!(
                "{} {} {}",
                step.verb.as_str(),
                element.role,
                element.label.clone().unwrap_or_default()
            )),
            None => described.push(step.verb.as_str().to_string()),
        }
    }
    let folded = intent_norm(&described.join(" "));
    if folded.is_empty() {
        FALLBACK_INTENT.to_string()
    } else {
        folded
    }
}

/// Would this plan be a candidate for storage at all (before the read)?
///
/// Deliberately shallow: it rules out ambiguous shapes (no steps, a step with
/// no target, a verb that needs content the cache cannot keep) without looking
/// at a read. The password and hard-class gates run later, against the real
/// element table.
pub fn plan_shape_storable(steps: &[ActStep]) -> bool {
    !steps.is_empty()
        && steps.iter().all(|step| {
            replayable_verb(step.verb)
                && step
                    .target
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|target| !target.is_empty())
        })
}

/// Store form of an approved plan: verb + role + label, no token, no text.
///
/// `None` means "do not store": a step could not be described over this read,
/// or the plan is hard-class / touches a password field. The gate itself is
/// [`verify_before_store`], so the daemon cannot drift from the engine rule.
pub fn stored_steps_json(
    steps: &[ActStep],
    elements: &[ElementDescriptor],
    hard_class: bool,
) -> Option<String> {
    if elements.is_empty() || !plan_shape_storable(steps) {
        return None;
    }

    let mut described: Vec<Value> = Vec::with_capacity(steps.len());
    let mut contains_password = false;
    for step in steps {
        let element = step_element(step, elements)?;
        contains_password |= element.password || element.hard_class;
        described.push(json!({
            "verb": step.verb.as_str(),
            "role": element.role,
            "label": element.label,
        }));
    }
    if described.is_empty() {
        return None;
    }
    // Every stored verb is a mutation by construction (`replayable_verb`), so
    // "has a mutating step" is the tuple this plan already proves.
    if !verify_before_store(hard_class, contains_password, true) {
        return None;
    }
    serde_json::to_string(&Value::Array(described)).ok()
}

/// Decode one stored plan into replay steps (tokens are never trusted).
pub fn replay_steps_from_store(steps_json: &str) -> Result<Vec<ReplayStep>, &'static str> {
    let parsed: Vec<Value> = serde_json::from_str(steps_json).map_err(|_| MISS_UNREADABLE)?;
    let mut steps = Vec::with_capacity(parsed.len());
    for raw in parsed {
        let verb_raw = raw
            .get("verb")
            .and_then(Value::as_str)
            .filter(|verb| !verb.trim().is_empty())
            .ok_or(MISS_UNREADABLE)?;
        let verb = StepVerb::parse(verb_raw)
            .filter(|verb| replayable_verb(*verb))
            .ok_or(MISS_UNREADABLE)?;
        let role = text_field(&raw, "role");
        let label = text_field(&raw, "label");
        if role.is_none() && label.is_none() {
            return Err(MISS_UNREADABLE);
        }
        steps.push(ReplayStep {
            verb,
            role,
            label,
            // The stored token is never used for matching; nothing is kept.
            element_token: None,
        });
    }
    if steps.is_empty() {
        return Err(MISS_UNREADABLE);
    }
    Ok(steps)
}

/// Rebuild a stored plan over the **current** read: fresh tokens, nothing else.
///
/// Every returned step is `{verb, target: <fresh element_token>}`, the shape
/// `computer_act` takes, so a hit goes through exactly the same dispatch path
/// as a planned call. A step whose role/label no longer matches the read
/// refuses the whole plan ([`MISS_TARGET`]), and multiple matches refuse the
/// plan ([`MISS_AMBIGUOUS`]) — a stale or ambiguous selector is never clicked.
pub fn act_steps_from_replay(
    steps: &[ReplayStep],
    elements: &[ElementDescriptor],
) -> Result<Vec<Value>, &'static str> {
    let mut rebuilt = Vec::with_capacity(steps.len());
    for step in steps {
        let mut matches = elements
            .iter()
            .filter(|element| replay_element_matches(element, step));
        let element = matches.next().ok_or(MISS_TARGET)?;
        if matches.next().is_some() {
            return Err(MISS_AMBIGUOUS);
        }
        rebuilt.push(json!({
            "verb": step.verb.as_str(),
            "target": element.element_token,
        }));
    }
    Ok(rebuilt)
}

/// The whole hit decision for one stored row.
///
/// Order: decode → the read must carry elements → [`replay_predicate_holds`]
/// against the *current* observation → fresh tokens. Any failure is a miss, and
/// the caller falls through to the planner instead of acting on a stale
/// picture.
pub fn replay_steps_for_entry(
    steps_json: &str,
    elements: &[ElementDescriptor],
    stored_sig: &str,
) -> Result<Vec<Value>, &'static str> {
    let steps = replay_steps_from_store(steps_json)?;
    if elements.is_empty() {
        return Err(MISS_EMPTY_READ);
    }
    if !replay_predicate_holds(&steps, elements, stored_sig) {
        return Err(MISS_PREDICATE);
    }
    act_steps_from_replay(&steps, elements)
}

fn step_element<'a>(
    step: &ActStep,
    elements: &'a [ElementDescriptor],
) -> Option<&'a ElementDescriptor> {
    let target = step.target.as_deref().map(str::trim).filter(|t| !t.is_empty())?;
    elements
        .iter()
        .find(|element| element.element_token == target)
        .or_else(|| {
            let key = intent_norm(target);
            if key.is_empty() {
                return None;
            }
            elements.iter().find(|element| {
                element
                    .label
                    .as_deref()
                    .map(intent_norm)
                    .is_some_and(|label| label == key)
            })
        })
}

/// Does this element still answer to the stored role/label pair?
///
/// The same rule [`replay_predicate_holds`] applies internally (role and label
/// both present ⇒ both must match), expressed with the one folding helper
/// `kumo-computer` exposes so the two cannot drift on Turkish case.
fn replay_element_matches(element: &ElementDescriptor, step: &ReplayStep) -> bool {
    if let Some(role) = folded(step.role.as_deref()) {
        if folded(Some(element.role.as_str())) != Some(role) {
            return false;
        }
    }
    if let Some(label) = folded(step.label.as_deref()) {
        if folded(element.label.as_deref()) != Some(label) {
            return false;
        }
    }
    true
}

fn folded(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(intent_norm)
        .filter(|text| !text.is_empty())
}

fn text_field(raw: &Value, key: &str) -> Option<String> {
    raw.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_computer::replay::tree_signature;

    fn read(elements: Value) -> Value {
        json!({
            "pid": 4242,
            "window_id": 991,
            "ui_tree_revision": 7,
            "window": { "class": "Notepad", "title": "Adsız - Not Defteri" },
            "elements": elements,
        })
    }

    fn element(token: &str, role: &str, label: &str, index: u64) -> Value {
        json!({
            "element_token": token,
            "role": role,
            "name": label,
            "element_index": index,
            "actions": ["invoke"],
        })
    }

    fn two_element_read() -> Value {
        read(json!([
            element("s1:1", "Button", "Kaydet", 1),
            element("s1:2", "Edit", "Ad", 2),
        ]))
    }

    fn click_step(target: &str) -> ActStep {
        ActStep {
            verb: StepVerb::Click,
            target: Some(target.to_string()),
            text: None,
            keys: None,
            direction: None,
            repeat: 1,
            wait_ms: 0,
            risk: None,
        }
    }

    #[test]
    fn elements_are_read_with_password_and_offscreen_flags() {
        let structured = read(json!([
            element("s1:1", "Button", "Kaydet", 1),
            {
                "element_token": "s1:2",
                "role": "Edit",
                "name": "Şifre",
                "element_index": 2,
                "is_password": true,
                "offscreen": true
            },
            // No token: not an element this engine can act on.
            { "role": "Text", "name": "başlık" }
        ]));
        let elements = observation_elements(&structured);
        assert_eq!(elements.len(), 2, "a token-less row is dropped");
        let buttons = &elements[0];
        assert_eq!(buttons.element_token, "s1:1");
        assert_eq!(buttons.role, "Button");
        assert_eq!(buttons.label.as_deref(), Some("Kaydet"));
        assert_eq!(buttons.index, 1);
        assert!(buttons.interactive, "actions[] non-empty means interactive");
        assert!(!buttons.password);
        assert!(!buttons.offscreen);
        let password = &elements[1];
        assert!(password.password, "an explicit is_password:true is kept");
        assert!(password.offscreen);
    }

    #[test]
    fn a_read_that_never_says_is_password_leaves_no_positive_password_signal() {
        let structured = read(json!([{
            "element_token": "s1:1",
            "role": "Edit",
            "name": "Kullanıcı",
            "element_index": 1
        }]));
        let elements = observation_elements(&structured);
        assert!(
            !elements[0].password,
            "a silent read is not a positive password signal"
        );
        assert!(!elements[0].interactive, "no actions and no flag");
    }

    #[test]
    fn nested_batch_observation_parses_like_a_direct_read() {
        let direct = two_element_read();
        let nested = json!({ "observed": true, "observation": direct.clone() });
        assert_eq!(
            observation_elements(&nested),
            observation_elements(&direct),
            "the engine's nested shape is the same picture"
        );
        assert_eq!(app_id_from_observation(&nested), app_id_from_observation(&direct));
        assert_eq!(
            observation_object(&nested),
            observation_object(&direct),
            "the nested read is unwrapped before the app id is read"
        );
        assert!(observation_object(&json!({ "observed": false })).is_some());
        assert!(observation_object(&json!([])).is_none(), "an array is never a read");
        assert_eq!(tree_signature(&observation_elements(&json!({}))).len(), 16);
    }

    #[test]
    fn app_id_prefers_the_window_class_then_a_title_then_desktop() {
        let structured = two_element_read();
        assert_eq!(app_id_from_observation(&structured), "notepad");
        let title_only = json!({ "window": { "title": "Adsız - Not Defteri" } });
        assert_eq!(app_id_from_observation(&title_only), "adsiz not defteri");
        assert_eq!(app_id_from_observation(&json!({})), FALLBACK_APP_ID);
        assert_eq!(
            app_id_from_observation(&json!({ "window": { "class": "   " } })),
            FALLBACK_APP_ID,
            "a blank class is not an app"
        );
    }

    #[test]
    fn a_plan_is_described_without_tokens_and_a_hard_class_plan_is_never_stored() {
        let structured = two_element_read();
        let elements = observation_elements(&structured);
        let steps = [click_step("s1:1"), click_step("Kaydet")];

        let stored = stored_steps_json(&steps, &elements, false).expect("a plain plan stores");
        let parsed: Vec<Value> = serde_json::from_str(&stored).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0]["verb"], json!("click"));
        assert_eq!(parsed[0]["role"], json!("Button"));
        assert_eq!(parsed[0]["label"], json!("Kaydet"));
        assert!(
            parsed.iter().all(|step| step.get("target").is_none()
                && step.get("element_token").is_none()),
            "no token is ever stored: {stored}"
        );

        // The store gate is `verify_before_store`: hard class refuses it.
        assert_eq!(stored_steps_json(&steps, &elements, true), None);

        // A password target refuses the whole plan.
        let mut secret_read = two_element_read();
        secret_read["elements"][0]["is_password"] = json!(true);
        let secret_elements = observation_elements(&secret_read);
        assert_eq!(stored_steps_json(&steps, &secret_elements, false), None);

        // Content the cache cannot keep (typed text) is not stored either.
        let mut typed = click_step("s1:2");
        typed.verb = StepVerb::TypeText;
        typed.text = Some("gizli".to_string());
        assert_eq!(stored_steps_json(&[typed], &elements, false), None);

        // An empty read proves nothing.
        assert_eq!(stored_steps_json(&steps, &[], false), None);
        // No steps, nothing to replay.
        assert_eq!(stored_steps_json(&[], &elements, false), None);
        // A target the read never showed cannot be described.
        assert_eq!(stored_steps_json(&[click_step("s1:99")], &elements, false), None);
    }

    #[test]
    fn a_hit_rebuilds_the_stored_plan_with_fresh_tokens() {
        let stored_read = two_element_read();
        let stored_elements = observation_elements(&stored_read);
        let steps = [click_step("s1:1")];
        let steps_json = stored_steps_json(&steps, &stored_elements, false).unwrap();
        let stored_sig = tree_signature(&stored_elements);

        // The same picture, re-read later: new snapshot id, new index prefix.
        let fresh_read = read(json!([
            element("s7:1", "Button", "Kaydet", 1),
            element("s7:2", "Edit", "Ad", 2),
        ]));
        let fresh_elements = observation_elements(&fresh_read);
        assert_eq!(
            tree_signature(&fresh_elements),
            stored_sig,
            "tokens are snapshot-scoped and never part of the signature"
        );

        let rebuilt = replay_steps_for_entry(&steps_json, &fresh_elements, &stored_sig)
            .expect("the same picture verifies");
        assert_eq!(rebuilt.len(), 1, "one stored step, one executed step");
        assert_eq!(rebuilt[0]["verb"], json!("click"));
        assert_eq!(
            rebuilt[0]["target"],
            json!("s7:1"),
            "the current read's token, never the stored snapshot's"
        );
    }

    #[test]
    fn a_selector_drift_is_a_miss_and_never_a_click() {
        let stored_read = two_element_read();
        let stored_elements = observation_elements(&stored_read);
        let steps = [click_step("s1:1")];
        let steps_json = stored_steps_json(&steps, &stored_elements, false).unwrap();
        let stored_sig = tree_signature(&stored_elements);

        // Drift: the button is there, but it is no longer the one we stored.
        let drifted_read = read(json!([
            element("s2:1", "Button", "İptal", 1),
            element("s2:2", "Edit", "Ad", 2),
        ]));
        let drifted_elements = observation_elements(&drifted_read);
        assert_eq!(
            replay_steps_for_entry(&steps_json, &drifted_elements, &stored_sig),
            Err(MISS_PREDICATE),
            "a stale row falls through to the planner"
        );
        // Even with the drifted signature, the stored role/label no longer holds.
        assert_eq!(
            replay_steps_for_entry(
                &steps_json,
                &drifted_elements,
                &tree_signature(&drifted_elements)
            ),
            Err(MISS_PREDICATE)
        );

        // An entry whose steps cannot be decoded never replays.
        assert_eq!(
            replay_steps_for_entry("{\"verb\":\"click\"}", &stored_elements, &stored_sig),
            Err(MISS_UNREADABLE)
        );
        assert_eq!(
            replay_steps_for_entry("[]", &stored_elements, &stored_sig),
            Err(MISS_UNREADABLE)
        );
        // An empty read can never satisfy a stored picture.
        assert_eq!(
            replay_steps_for_entry(&steps_json, &[], &stored_sig),
            Err(MISS_EMPTY_READ)
        );
    }

    #[test]
    fn a_step_stored_with_a_role_only_still_rebuilds() {
        let elements = observation_elements(&two_element_read());
        let stored = r#"[{"verb":"double_click","role":"Button"}]"#;
        let rebuilt = act_steps_from_replay(&replay_steps_from_store(stored).unwrap(), &elements)
            .expect("a role-only step resolves");
        assert_eq!(rebuilt[0]["target"], json!("s1:1"));

        let missing = r#"[{"verb":"click","role":"Slider","label":"Ses"}]"#;
        assert_eq!(
            act_steps_from_replay(&replay_steps_from_store(missing).unwrap(), &elements),
            Err(MISS_TARGET)
        );
        // A verb that needs content the cache cannot keep is not replayable.
        assert_eq!(
            replay_steps_from_store(r#"[{"verb":"type_text","role":"Edit","label":"Ad"}]"#),
            Err(MISS_UNREADABLE)
        );
        assert_eq!(
            replay_steps_from_store(r#"[{"verb":"click"}]"#),
            Err(MISS_UNREADABLE),
            "a step that names nothing cannot be verified"
        );
    }

    #[test]
    fn intent_is_the_named_goal_or_the_steps_themselves() {
        let elements = observation_elements(&two_element_read());
        let steps = [click_step("s1:1")];

        let named = json!({ "steps": [], "intent": "  Kaydet (Ctrl+S) " });
        assert_eq!(intent_for(&named, &steps, &elements), "kaydet ctrl s");

        let described = intent_for(&json!({}), &steps, &elements);
        assert_eq!(described, "click button kaydet");
        assert_eq!(
            intent_for(&json!({}), &steps, &elements),
            described,
            "the canonical step description is stable"
        );

        // Nothing said and nothing describable: a non-blank fallback.
        assert_eq!(
            intent_for(&json!({ "intent": "   " }), &[], &[]),
            intent_norm(FALLBACK_INTENT)
        );
    }

    #[test]
    fn the_key_is_bot_app_intent_and_picture() {
        let structured = two_element_read();
        let tree = ObservedTree {
            bot_id: "bot_1".to_string(),
            app_id: app_id_from_observation(&structured),
            tree_sig: tree_signature(&observation_elements(&structured)),
            elements: observation_elements(&structured),
        };
        let key = replay_key(&tree, intent_for(&json!({ "intent": "kaydet" }), &[], &tree.elements));
        assert_eq!(key.bot_id, "bot_1");
        assert_eq!(key.app_id, "notepad");
        assert_eq!(key.intent_norm, "kaydet");
        assert_eq!(key.tree_sig, tree.tree_sig);
        assert_eq!(key.tree_sig.len(), 16);

        // A different picture (and a different app) is a different row.
        let other = ObservedTree {
            app_id: "paint".to_string(),
            ..tree.clone()
        };
        let other_key = replay_key(&other, "kaydet".to_string());
        assert_eq!(other_key.intent_norm, "kaydet");
        assert_ne!(other_key.app_id, key.app_id);
    }

    #[test]
    fn ambiguous_role_and_label_matches_fail_closed() {
        let elements = observation_elements(&read(json!([
            element("s1:1", "Button", "Kaydet", 1),
            element("s1:2", "Button", "Kaydet", 2),
        ])));
        let stored = r#"[{"verb":"click","role":"Button","label":"Kaydet"}]"#;
        let steps = replay_steps_from_store(stored).unwrap();
        assert_eq!(act_steps_from_replay(&steps, &elements), Err(MISS_AMBIGUOUS));
        let sig = tree_signature(&elements);
        assert_eq!(
            replay_steps_for_entry(stored, &elements, &sig),
            Err(MISS_AMBIGUOUS)
        );
    }
}
