//! Semantic step planning: typed steps in, exact driver arguments out.
//!
//! `computer_act` carries a batch of steps, each naming a target by
//! `element_token` and never by a guess. This module owns the two halves of
//! that contract:
//!
//! - [`parse_act_steps`] — validate and clamp the batch (at most 20 steps),
//! - [`plan_step`] — build the arguments the cua-driver tool really takes, with
//!   the resolved token or coordinates, and **always** the window target
//!   (`pid`/`window_id`) when it is known (the one exception is `launch_app`,
//!   which targets a new process). That window target is what fixes the
//!   Phase-0 `scroll` gap: a scroll without `pid` could land in whatever window
//!   happened to have focus.
//!
//! Plus the two verification helpers the loop needs between steps:
//! [`predicate_holds`] (cheap UFO2 check over the last read) and
//! [`unverified_repeat_denial`] (no blind repeat of a token whose last action
//! left the tree revision unchanged).

use std::collections::HashSet;

use serde_json::{json, Map, Value};
use thiserror::Error;

use crate::normalize::{same_name, verb_key, Key};
use crate::resolve::ElementDescriptor;

/// Maximum steps in one `computer_act` batch.
pub const MAX_STEPS: usize = 20;

/// Maximum repeat count for one step.
pub const MAX_REPEAT: u32 = 20;

/// Maximum per-step wait.
pub const MAX_STEP_WAIT_MS: u64 = 2000;

/// Reason the batch was rejected or a step could not be planned.
///
/// Messages are Turkish (they surface in the chat) and always keep the stable
/// code at the end so callers and tests match on the code, not the prose.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SemanticError {
    #[error("adım listesi boş: `steps` en az bir adım içermeli (empty_steps)")]
    EmptySteps,
    #[error("çok fazla adım: {count} adım verildi, en çok 20 adım kabul edilir (too_many_steps)")]
    TooManySteps { count: usize },
    #[error("adım {index} bir nesne değil (invalid_step)")]
    InvalidStep { index: usize },
    #[error("adım {index} fiil belirtmiyor: `verb` ya da `tool` yok (missing_verb)")]
    MissingVerb { index: usize },
    #[error("bilinmeyen adım fiili: `{verb}` (unknown_verb)")]
    UnknownVerb { verb: String },
    #[error("`{verb}` adımı hedef gerektiriyor ama çözülmüş token/hedef yok (target_required)")]
    TargetRequired { verb: String },
    #[error("`{verb}` adımı metin gerektiriyor ama `text` boş (missing_text)")]
    MissingText { verb: String },
    #[error("`{verb}` adımı tuş gerektiriyor ama `keys` boş (missing_keys)")]
    MissingKeys { verb: String },
    #[error("`{verb}` adımı geçerli bir yön vermiyor: `{direction}` (invalid_direction)")]
    InvalidDirection { verb: String, direction: String },
    #[error("`{verb}` adımı geçerli koordinat vermiyor: `{text}` (missing_coords)")]
    MissingCoords { verb: String, text: String },
}

/// The verbs `computer_act` accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepVerb {
    Click,
    DoubleClick,
    RightClick,
    Drag,
    Scroll,
    TypeText,
    PressKey,
    Hotkey,
    SetValue,
    Wait,
    Focus,
    InvokeMenu,
    LaunchApp,
}

impl StepVerb {
    /// Canonical lowercase name of the verb.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::DoubleClick => "double_click",
            Self::RightClick => "right_click",
            Self::Drag => "drag",
            Self::Scroll => "scroll",
            Self::TypeText => "type_text",
            Self::PressKey => "press_key",
            Self::Hotkey => "hotkey",
            Self::SetValue => "set_value",
            Self::Wait => "wait",
            Self::Focus => "focus",
            Self::InvokeMenu => "invoke_menu",
            Self::LaunchApp => "launch_app",
        }
    }

    /// Parse one verb spelling (aliases included).
    pub fn parse(raw: &str) -> Option<Self> {
        let key = verb_key(raw);
        let aliases: &[(&[&str], Self)] = &[
            (&["click", "left_click"], Self::Click),
            (&["double_click", "doubleclick"], Self::DoubleClick),
            (&["right_click", "context_click"], Self::RightClick),
            (&["drag", "drag_and_drop"], Self::Drag),
            (&["scroll", "scroll_by"], Self::Scroll),
            (&["type_text", "type", "typetext", "text"], Self::TypeText),
            (&["press_key", "presskey", "press"], Self::PressKey),
            (&["hotkey", "hot_key", "hotkeys"], Self::Hotkey),
            (&["set_value", "setvalue"], Self::SetValue),
            (&["wait", "sleep", "delay"], Self::Wait),
            (&["focus", "bring_to_front", "bringtofront"], Self::Focus),
            (&["invoke_menu", "invokemenu", "menu"], Self::InvokeMenu),
            (&["launch_app", "launchapp", "launch", "open_app"], Self::LaunchApp),
        ];
        aliases
            .iter()
            .find(|(names, _)| names.iter().any(|name| same_name(&key, &verb_key(name))))
            .map(|(_, verb)| *verb)
    }
}

/// One typed step of a `computer_act` batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActStep {
    /// What the step does.
    pub verb: StepVerb,
    /// Target as the model named it (`@"doğal tanım"`-style label, a
    /// coordinate pair, or an already-resolved `element_token`).
    pub target: Option<String>,
    /// Text to type / value to set / drag destination coordinates / menu path.
    pub text: Option<String>,
    /// Key or key combination.
    pub keys: Option<String>,
    /// Scroll direction (`up`/`down`).
    pub direction: Option<String>,
    /// Repeat count, clamped to `1..=20`.
    pub repeat: u32,
    /// Wait in milliseconds, clamped to `0..=2000`.
    pub wait_ms: u64,
    /// The model's declared risk claim (`low`/`high`); never a driver argument.
    pub risk: Option<String>,
}

/// Parse and clamp a `computer_act` argument object.
///
/// Accepts the flat shape (`{verb|tool, target, text, keys, direction, repeat,
/// wait_ms, risk}`) and the legacy batch shape where those keys live under a
/// nested `args` object.
pub fn parse_act_steps(arguments: &Value) -> Result<Vec<ActStep>, SemanticError> {
    let steps = arguments
        .get("steps")
        .and_then(Value::as_array)
        .ok_or(SemanticError::EmptySteps)?;
    if steps.is_empty() {
        return Err(SemanticError::EmptySteps);
    }
    if steps.len() > MAX_STEPS {
        return Err(SemanticError::TooManySteps { count: steps.len() });
    }

    let mut parsed = Vec::with_capacity(steps.len());
    for (index, raw) in steps.iter().enumerate() {
        parsed.push(parse_step(index, raw)?);
    }
    Ok(parsed)
}

/// The plan for one step: which driver tool to call and with which arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct StepPlan {
    /// Driver tool name (`click`, `scroll`, `type_text`, ...).
    pub driver_tool: &'static str,
    /// Exact driver arguments.
    pub args: Value,
}

/// Build the driver call for one step.
///
/// `resolved_token` is the fresh `element_token` the resolver produced from the
/// last read; `window` is the bound `(pid, window_id)`. Both are injected when
/// known, and a step that needs a target but has neither a resolved token nor
/// coordinates is refused with [`SemanticError::TargetRequired`] instead of
/// clicking a guess.
pub fn plan_step(
    step: &ActStep,
    resolved_token: Option<&str>,
    window: Option<(u32, i64)>,
) -> Result<StepPlan, SemanticError> {
    let mut args = Map::new();
    // `launch_app` starts a *new* process: injecting the previously bound
    // window would raise (or retarget) the old app's window right before the
    // launch. Every other verb gets the bound window — that injection is what
    // fixes the Phase-0 `scroll` gap, where a scroll could land in whatever
    // window happened to have focus.
    if !matches!(step.verb, StepVerb::LaunchApp) {
        if let Some((pid, window_id)) = window {
            args.insert("pid".to_string(), json!(pid));
            args.insert("window_id".to_string(), json!(window_id));
        }
    }

    let verb_name = step.verb.as_str();
    let driver_tool = match step.verb {
        StepVerb::Click | StepVerb::DoubleClick | StepVerb::RightClick => {
            let point = require_point(step, resolved_token)?;
            insert_point(&mut args, &point);
            verb_name
        }
        StepVerb::Drag => {
            let from = require_point(step, resolved_token)?;
            let text = step.text.as_deref().unwrap_or_default();
            let destination = parse_coords(text).ok_or_else(|| SemanticError::MissingCoords {
                verb: verb_name.to_string(),
                text: text.to_string(),
            })?;
            args.insert(
                "from".to_string(),
                match from {
                    Point::Token(token) => json!({ "element_token": token }),
                    Point::Coords(x, y) => json!({ "x": x as f64, "y": y as f64 }),
                },
            );
            args.insert(
                "to".to_string(),
                json!({ "x": destination.0 as f64, "y": destination.1 as f64 }),
            );
            "drag"
        }
        StepVerb::Scroll => {
            let direction = step.direction.as_deref().unwrap_or_default();
            let normalized =
                normalize_direction(direction).ok_or_else(|| SemanticError::InvalidDirection {
                    verb: verb_name.to_string(),
                    direction: direction.to_string(),
                })?;
            args.insert("direction".to_string(), json!(normalized));
            args.insert("repeat".to_string(), json!(step.repeat));
            "scroll"
        }
        StepVerb::TypeText => {
            let text = require_text(step)?;
            // The gate refuses a token-less write: without element metadata it
            // cannot classify the field, so a password field could receive it.
            let token = require_token(step, resolved_token)?;
            args.insert("text".to_string(), json!(text));
            args.insert("element_token".to_string(), json!(token));
            "type_text"
        }
        StepVerb::PressKey => {
            let key = require_keys(step)?;
            args.insert("key".to_string(), json!(key));
            "press_key"
        }
        StepVerb::Hotkey => {
            let keys = require_keys(step)?;
            args.insert("keys".to_string(), json!(keys));
            "hotkey"
        }
        StepVerb::SetValue => {
            let token = require_token(step, resolved_token)?;
            let value = require_text(step)?;
            args.insert("element_token".to_string(), json!(token));
            args.insert("value".to_string(), json!(value));
            "set_value"
        }
        StepVerb::Wait => {
            args.insert("ms".to_string(), json!(step.wait_ms));
            "wait"
        }
        StepVerb::Focus => {
            // `bring_to_front` is a window call: a bound window is the target,
            // and without one there is nothing to raise.
            if window.is_none() {
                return Err(SemanticError::TargetRequired {
                    verb: verb_name.to_string(),
                });
            }
            "bring_to_front"
        }
        StepVerb::InvokeMenu => {
            let token = require_token(step, resolved_token)?;
            args.insert("element_token".to_string(), json!(token));
            if let Some(menu) = non_empty(step.text.as_deref()) {
                args.insert("menu_path".to_string(), json!(menu));
            }
            "invoke_menu"
        }
        StepVerb::LaunchApp => {
            let app = non_empty(step.target.as_deref()).ok_or_else(|| {
                SemanticError::TargetRequired {
                    verb: verb_name.to_string(),
                }
            })?;
            args.insert("app".to_string(), json!(app));
            "launch_app"
        }
    };

    Ok(StepPlan {
        driver_tool,
        args: Value::Object(args),
    })
}

/// A stepped UFO2 predicate: the cheap check that runs **between** steps and
/// decides whether the planned picture still holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PredicateKind {
    /// The token still exists in the read.
    ElementPresent { token: String },
    /// The token is gone from the read (dialog closed, row removed).
    ElementAbsent { token: String },
    /// Focus moved to this window.
    FocusChanged { pid: u32, window_id: i64 },
    /// A field's value changed.
    ValueChanged { token: String, value: String },
}

/// Evaluate one predicate against the last read and the current focus.
pub fn predicate_holds(
    kind: &PredicateKind,
    elements: &[ElementDescriptor],
    focus: Option<(u32, i64)>,
) -> bool {
    match kind {
        PredicateKind::ElementPresent { token } => element_exists(elements, token),
        PredicateKind::ElementAbsent { token } => !element_exists(elements, token),
        PredicateKind::FocusChanged { pid, window_id } => {
            focus == Some((*pid, *window_id))
        }
        PredicateKind::ValueChanged { .. } => {
            // `ElementDescriptor` carries no value field on purpose (values can
            // be secrets as easily as labels), so a value change is **not
            // observable** here. Answering `true` would claim a verification
            // nobody did; the caller has to re-read and compare itself.
            false
        }
    }
}

/// Refuse a step that reuses a token whose last action was `Unverified`
/// (the tree revision did not change), so the loop cannot blind-repeat.
///
/// Matches both exact tokens and Turkish-safe normalized target strings.
/// Returns the stable code, or `None` when no step reuses such a token.
pub fn unverified_repeat_denial(
    steps: &[ActStep],
    unverified_tokens: &HashSet<String>,
) -> Option<String> {
    if unverified_tokens.is_empty() {
        return None;
    }
    let unverified_keys = unverified_keys(unverified_tokens);
    if unverified_keys.is_empty() {
        return None;
    }
    let repeated = steps
        .iter()
        .filter_map(|step| step.target.as_deref())
        .any(|target| target_matches_unverified(target, &unverified_keys));
    repeated.then(|| "unverified_token_repeat_refused".to_string())
}

/// Refuse a step when either its raw target or a caller-resolved token matches
/// `unverified_tokens` (using Turkish-safe normalized comparison).
pub fn unverified_repeat_denial_with_resolved(
    steps: &[ActStep],
    resolved_tokens: &[Option<&str>],
    unverified_tokens: &HashSet<String>,
) -> Option<String> {
    if unverified_tokens.is_empty() {
        return None;
    }
    let unverified_keys = unverified_keys(unverified_tokens);
    if unverified_keys.is_empty() {
        return None;
    }
    let raw_repeated = steps
        .iter()
        .filter_map(|step| step.target.as_deref())
        .any(|target| target_matches_unverified(target, &unverified_keys));
    let resolved_repeated = resolved_tokens
        .iter()
        .flatten()
        .any(|token| target_matches_unverified(token, &unverified_keys));
    (raw_repeated || resolved_repeated).then(|| "unverified_token_repeat_refused".to_string())
}

/// Refuse a step when its raw target matches `unverified_tokens` or when a
/// natural-language target uniquely resolves against `elements` to a token in
/// `unverified_tokens`.
pub fn unverified_repeat_denial_with_elements(
    steps: &[ActStep],
    elements: &[ElementDescriptor],
    unverified_tokens: &HashSet<String>,
) -> Option<String> {
    if unverified_tokens.is_empty() {
        return None;
    }
    let unverified_keys = unverified_keys(unverified_tokens);
    if unverified_keys.is_empty() {
        return None;
    }
    let repeated = steps
        .iter()
        .filter_map(|step| step.target.as_deref())
        .any(|target| {
            if target_matches_unverified(target, &unverified_keys) {
                return true;
            }
            if parse_coords(target).is_some() {
                return false;
            }
            let outcome = crate::resolve::resolve(target, elements, 1);
            outcome.unique
                && outcome.candidates.first().is_some_and(|candidate| {
                    target_matches_unverified(&candidate.element_token, &unverified_keys)
                })
        });
    repeated.then(|| "unverified_token_repeat_refused".to_string())
}

fn unverified_keys(unverified_tokens: &HashSet<String>) -> Vec<Key> {
    unverified_tokens
        .iter()
        .map(|token| Key::new(token))
        .filter(|key| !key.is_empty())
        .collect()
}

fn target_matches_unverified(raw: &str, unverified_keys: &[Key]) -> bool {
    let key = Key::new(raw);
    !key.is_empty() && unverified_keys.iter().any(|unverified| key.same(unverified))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Point {
    Token(String),
    Coords(i64, i64),
}

fn parse_step(index: usize, raw: &Value) -> Result<ActStep, SemanticError> {
    let step = raw.as_object().ok_or(SemanticError::InvalidStep { index })?;
    let args = step.get("args").and_then(Value::as_object);

    let verb_raw = field(step, args, &["verb", "tool", "action"])
        .and_then(Value::as_str)
        .ok_or(SemanticError::MissingVerb { index })?;
    let verb = StepVerb::parse(verb_raw).ok_or_else(|| SemanticError::UnknownVerb {
        verb: verb_raw.trim().to_string(),
    })?;

    let target = text_field(step, args, &["target", "element_token", "ref"]);
    let text = text_field(step, args, &["text", "value", "input"]);
    let keys = text_field(step, args, &["keys", "key", "key_combination"]);
    let direction = text_field(step, args, &["direction", "dir"]);
    let repeat = number_field(step, args, &["repeat", "count"])
        .map(|value| value.clamp(1, u64::from(MAX_REPEAT)))
        .unwrap_or(1) as u32;
    let wait_ms = number_field(step, args, &["wait_ms", "delay_ms", "ms"])
        .map(|value| value.min(MAX_STEP_WAIT_MS))
        .unwrap_or(0);
    let risk = text_field(step, args, &["risk"]);

    Ok(ActStep {
        verb,
        target,
        text,
        keys,
        direction,
        repeat,
        wait_ms,
        risk,
    })
}

fn field<'a>(
    step: &'a Map<String, Value>,
    args: Option<&'a Map<String, Value>>,
    names: &[&str],
) -> Option<&'a Value> {
    for name in names {
        if let Some(value) = args.and_then(|nested| nested.get(*name)) {
            if !value.is_null() {
                return Some(value);
            }
        }
        if let Some(value) = step.get(*name) {
            if !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

fn text_field(
    step: &Map<String, Value>,
    args: Option<&Map<String, Value>>,
    names: &[&str],
) -> Option<String> {
    field(step, args, names)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn number_field(
    step: &Map<String, Value>,
    args: Option<&Map<String, Value>>,
    names: &[&str],
) -> Option<u64> {
    let value = field(step, args, names)?;
    if let Some(integer) = value.as_u64() {
        return Some(integer);
    }
    let float = value.as_f64()?;
    if !float.is_finite() || float < 0.0 {
        return None;
    }
    Some(float as u64)
}

fn require_point(step: &ActStep, resolved_token: Option<&str>) -> Result<Point, SemanticError> {
    if let Some(token) = non_empty(resolved_token) {
        return Ok(Point::Token(token.to_string()));
    }
    if let Some(coords) = step.target.as_deref().and_then(parse_coords) {
        return Ok(Point::Coords(coords.0, coords.1));
    }
    Err(SemanticError::TargetRequired {
        verb: step.verb.as_str().to_string(),
    })
}

fn require_token<'a>(
    step: &ActStep,
    resolved_token: Option<&'a str>,
) -> Result<&'a str, SemanticError> {
    non_empty(resolved_token).ok_or_else(|| SemanticError::TargetRequired {
        verb: step.verb.as_str().to_string(),
    })
}

fn require_text(step: &ActStep) -> Result<&str, SemanticError> {
    non_empty(step.text.as_deref()).ok_or_else(|| SemanticError::MissingText {
        verb: step.verb.as_str().to_string(),
    })
}

fn require_keys(step: &ActStep) -> Result<&str, SemanticError> {
    non_empty(step.keys.as_deref()).ok_or_else(|| SemanticError::MissingKeys {
        verb: step.verb.as_str().to_string(),
    })
}

fn insert_point(args: &mut Map<String, Value>, point: &Point) {
    match point {
        Point::Token(token) => {
            args.insert("element_token".to_string(), json!(token));
        }
        Point::Coords(x, y) => {
            args.insert("x".to_string(), json!(*x as f64));
            args.insert("y".to_string(), json!(*y as f64));
        }
    }
}

fn non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|text| !text.is_empty())
}

fn element_exists(elements: &[ElementDescriptor], token: &str) -> bool {
    elements
        .iter()
        .any(|element| element.element_token == token)
}

/// `x,y` / `x y` (non-negative integer or float) → a screen point.
fn parse_coords(raw: &str) -> Option<(i64, i64)> {
    let parts: Vec<&str> = raw
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 2 {
        return None;
    }
    let x = coordinate(parts[0])?;
    let y = coordinate(parts[1])?;
    Some((x, y))
}

fn coordinate(raw: &str) -> Option<i64> {
    if let Ok(value) = raw.parse::<i64>() {
        return (value >= 0).then_some(value);
    }
    let float = raw.parse::<f64>().ok()?;
    if !float.is_finite() || float < 0.0 {
        return None;
    }
    Some(float.round() as i64)
}

/// The driver's scroll direction (`up`/`down`), EN or TR.
///
/// Compared through [`Key`] rather than a raw string switch so the Turkish
/// all-caps spelling `AŞAĞI` folds onto `aşağı` (and not onto the ASCII
/// `asagi` transliteration only).
fn normalize_direction(raw: &str) -> Option<&'static str> {
    const UP: &[&str] = &["up", "yukarı", "yukari"];
    const DOWN: &[&str] = &["down", "aşağı", "asagi"];
    let key = Key::new(raw);
    if UP.iter().any(|name| key.same(&Key::new(name))) {
        return Some("up");
    }
    if DOWN.iter().any(|name| key.same(&Key::new(name))) {
        return Some("down");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(token: &str, role: &str, label: &str, index: u64) -> ElementDescriptor {
        ElementDescriptor {
            element_token: token.to_string(),
            role: role.to_string(),
            label: Some(label.to_string()),
            index,
            interactive: true,
            offscreen: false,
            password: false,
            hard_class: false,
        }
    }

    fn step(verb: StepVerb) -> ActStep {
        ActStep {
            verb,
            target: None,
            text: None,
            keys: None,
            direction: None,
            repeat: 1,
            wait_ms: 0,
            risk: None,
        }
    }

    #[test]
    fn parses_flat_steps_and_verb_aliases() {
        let args = json!({
            "steps": [
                { "verb": "click", "target": "Kaydet", "risk": "low" },
                { "tool": "DoubleClick", "target": "satır 2" },
                { "tool": "type_text", "target": "s1:1", "text": "merhaba" },
                { "verb": "press", "keys": "Enter" },
                { "verb": "scroll", "direction": "down", "repeat": 3 }
            ]
        });
        let steps = parse_act_steps(&args).expect("a valid batch parses");
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[0].verb, StepVerb::Click);
        assert_eq!(steps[0].target.as_deref(), Some("Kaydet"));
        assert_eq!(steps[0].risk.as_deref(), Some("low"));
        assert_eq!(steps[1].verb, StepVerb::DoubleClick);
        assert_eq!(steps[2].verb, StepVerb::TypeText);
        assert_eq!(steps[2].text.as_deref(), Some("merhaba"));
        assert_eq!(steps[3].verb, StepVerb::PressKey, "`press` aliases press_key");
        assert_eq!(steps[4].verb, StepVerb::Scroll);
        assert_eq!(steps[4].repeat, 3);
    }

    #[test]
    fn parses_the_legacy_nested_args_shape() {
        let args = json!({
            "steps": [
                { "tool": "click", "args": { "element_token": "s1:1" } },
                { "tool": "type_text", "args": { "element_token": "s1:2", "text": "12" } }
            ]
        });
        let steps = parse_act_steps(&args).expect("nested args parses");
        assert_eq!(steps[0].target.as_deref(), Some("s1:1"));
        assert_eq!(steps[1].target.as_deref(), Some("s1:2"));
        assert_eq!(steps[1].text.as_deref(), Some("12"));
    }

    #[test]
    fn clamps_repeat_and_wait_ms() {
        let args = json!({
            "steps": [
                { "verb": "scroll", "direction": "down", "repeat": 99, "wait_ms": 9000 },
                { "verb": "wait", "wait_ms": 0 }
            ]
        });
        let steps = parse_act_steps(&args).unwrap();
        assert_eq!(steps[0].repeat, MAX_REPEAT);
        assert_eq!(steps[0].wait_ms, MAX_STEP_WAIT_MS);
        assert_eq!(steps[1].repeat, 1, "default repeat");
        assert_eq!(steps[1].wait_ms, 0);
    }

    #[test]
    fn rejects_empty_too_many_and_unknown_verbs() {
        assert_eq!(parse_act_steps(&json!({})), Err(SemanticError::EmptySteps));
        assert_eq!(
            parse_act_steps(&json!({ "steps": [] })),
            Err(SemanticError::EmptySteps)
        );

        let many: Vec<Value> = (0..21).map(|_| json!({ "tool": "click" })).collect();
        assert_eq!(
            parse_act_steps(&json!({ "steps": many })),
            Err(SemanticError::TooManySteps { count: 21 })
        );

        let unknown = parse_act_steps(&json!({ "steps": [{ "verb": "force_download" }] }))
            .expect_err("an unknown verb is refused");
        let rendered = format!("{unknown}");
        assert!(rendered.contains("force_download"), "the verb is named: {rendered}");
        assert!(rendered.contains("bilinmeyen"), "the message is Turkish");
        assert!(rendered.contains("unknown_verb"), "the stable code is kept");

        let missing =
            parse_act_steps(&json!({ "steps": [{ "target": "Kaydet" }] })).unwrap_err();
        assert!(matches!(missing, SemanticError::MissingVerb { index: 0 }));
    }

    #[test]
    fn scroll_plan_carries_the_bound_window() {
        let mut scroll = step(StepVerb::Scroll);
        scroll.direction = Some("down".to_string());
        scroll.repeat = 3;

        let plan = plan_step(&scroll, None, Some((4242, 991))).expect("scroll plans");
        assert_eq!(plan.driver_tool, "scroll");
        assert_eq!(plan.args["direction"], json!("down"));
        assert_eq!(plan.args["repeat"], json!(3));
        assert_eq!(plan.args["pid"], json!(4242), "the Phase-0 scroll gap");
        assert_eq!(plan.args["window_id"], json!(991));
        assert!(plan.args.get("risk").is_none(), "risk never reaches the driver");

        let turkish = plan_step(
            &{
                let mut step = step(StepVerb::Scroll);
                step.direction = Some("AŞAĞI".to_string());
                step
            },
            None,
            None,
        )
        .unwrap();
        assert_eq!(turkish.args["direction"], json!("down"));
    }

    #[test]
    fn scroll_without_a_direction_is_refused() {
        let err = plan_step(&step(StepVerb::Scroll), None, None).unwrap_err();
        assert!(matches!(err, SemanticError::InvalidDirection { .. }));
        let mut sideways = step(StepVerb::Scroll);
        sideways.direction = Some("left".to_string());
        assert!(matches!(
            plan_step(&sideways, None, None).unwrap_err(),
            SemanticError::InvalidDirection { .. }
        ));
    }

    #[test]
    fn a_step_that_needs_a_target_is_refused_without_one() {
        let click = {
            let mut click = step(StepVerb::Click);
            click.target = Some("Kaydet".to_string());
            click
        };
        let err = plan_step(&click, None, Some((4242, 991))).unwrap_err();
        assert!(matches!(err, SemanticError::TargetRequired { .. }));
        assert!(format!("{err}").contains("target_required"));

        let typed = {
            let mut typed = step(StepVerb::TypeText);
            typed.text = Some("merhaba".to_string());
            typed
        };
        let err = plan_step(&typed, None, Some((4242, 991))).unwrap_err();
        assert!(matches!(err, SemanticError::TargetRequired { .. }));

        // Focus needs a bound window rather than an element token.
        assert!(matches!(
            plan_step(&step(StepVerb::Focus), None, None).unwrap_err(),
            SemanticError::TargetRequired { .. }
        ));
        let focused = plan_step(&step(StepVerb::Focus), None, Some((4242, 991))).unwrap();
        assert_eq!(focused.driver_tool, "bring_to_front");
        assert_eq!(focused.args["window_id"], json!(991));
    }

    #[test]
    fn click_uses_the_resolved_token_or_coordinates_only() {
        let click = step(StepVerb::Click);
        let by_token = plan_step(&click, Some("s1:7"), Some((4242, 991))).unwrap();
        assert_eq!(by_token.driver_tool, "click");
        assert_eq!(by_token.args["element_token"], json!("s1:7"));
        assert_eq!(by_token.args["pid"], json!(4242));

        let mut by_coords = step(StepVerb::RightClick);
        by_coords.target = Some("650, 560".to_string());
        let plan = plan_step(&by_coords, None, None).unwrap();
        assert_eq!(plan.driver_tool, "right_click");
        assert_eq!(plan.args["x"], json!(650.0));
        assert_eq!(plan.args["y"], json!(560.0));
        assert!(plan.args.get("pid").is_none(), "no window was bound");
    }

    #[test]
    fn type_text_set_value_and_keys_build_the_driver_arguments() {
        let typed = {
            let mut typed = step(StepVerb::TypeText);
            typed.text = Some("merhaba".to_string());
            typed
        };
        let plan = plan_step(&typed, Some("s1:3"), Some((7, 11))).unwrap();
        assert_eq!(plan.driver_tool, "type_text");
        assert_eq!(plan.args["text"], json!("merhaba"));
        assert_eq!(plan.args["element_token"], json!("s1:3"));
        assert_eq!(plan.args["window_id"], json!(11));

        let valued = {
            let mut valued = step(StepVerb::SetValue);
            valued.text = Some("42".to_string());
            valued
        };
        let plan = plan_step(&valued, Some("s1:4"), None).unwrap();
        assert_eq!(plan.driver_tool, "set_value");
        assert_eq!(plan.args["value"], json!("42"));

        let pressed = {
            let mut pressed = step(StepVerb::PressKey);
            pressed.keys = Some("Enter".to_string());
            pressed
        };
        let plan = plan_step(&pressed, None, Some((7, 11))).unwrap();
        assert_eq!(plan.args["key"], json!("Enter"));
        assert_eq!(plan.args["pid"], json!(7));

        let hotkey = {
            let mut hotkey = step(StepVerb::Hotkey);
            hotkey.keys = Some("Ctrl+S".to_string());
            hotkey
        };
        assert_eq!(plan_step(&hotkey, None, None).unwrap().args["keys"], json!("Ctrl+S"));

        let missing = plan_step(&step(StepVerb::PressKey), None, None).unwrap_err();
        assert!(matches!(missing, SemanticError::MissingKeys { .. }));

        let missing_text = plan_step(&step(StepVerb::TypeText), Some("s1:3"), None).unwrap_err();
        assert!(matches!(missing_text, SemanticError::MissingText { .. }));
    }

    #[test]
    fn drag_menu_wait_and_launch_plans() {
        let mut drag = step(StepVerb::Drag);
        drag.text = Some("700 400".to_string());
        let plan = plan_step(&drag, Some("s1:9"), Some((7, 11))).unwrap();
        assert_eq!(plan.driver_tool, "drag");
        assert_eq!(plan.args["from"]["element_token"], json!("s1:9"));
        assert_eq!(plan.args["to"]["x"], json!(700.0));
        assert_eq!(plan.args["to"]["y"], json!(400.0));

        let mut no_destination = step(StepVerb::Drag);
        no_destination.text = None;
        let err = plan_step(&no_destination, Some("s1:9"), None).unwrap_err();
        assert!(matches!(err, SemanticError::MissingCoords { .. }));

        let mut menu = step(StepVerb::InvokeMenu);
        menu.text = Some("File > Save".to_string());
        let plan = plan_step(&menu, Some("s1:10"), Some((7, 11))).unwrap();
        assert_eq!(plan.driver_tool, "invoke_menu");
        assert_eq!(plan.args["menu_path"], json!("File > Save"));

        let mut wait = step(StepVerb::Wait);
        wait.wait_ms = 350;
        let plan = plan_step(&wait, None, Some((7, 11))).unwrap();
        assert_eq!(plan.args["ms"], json!(350));
        assert_eq!(
            plan.args["pid"],
            json!(7),
            "the bound window is injected for every verb but `launch_app`"
        );

        let mut launch = step(StepVerb::LaunchApp);
        launch.target = Some("notepad.exe".to_string());
        let plan = plan_step(&launch, None, Some((7, 11))).unwrap();
        assert_eq!(plan.driver_tool, "launch_app");
        assert_eq!(plan.args["app"], json!("notepad.exe"));
        assert!(
            plan.args.get("window_id").is_none(),
            "a launch must not bind the old window"
        );
        assert!(matches!(
            plan_step(&step(StepVerb::LaunchApp), None, None).unwrap_err(),
            SemanticError::TargetRequired { .. }
        ));
    }

    #[test]
    fn predicates_hold_over_the_last_read() {
        let elements = [
            element("s1:1", "Button", "Kaydet", 1),
            element("s1:2", "Edit", "Ad", 2),
        ];
        assert!(predicate_holds(
            &PredicateKind::ElementPresent {
                token: "s1:1".to_string()
            },
            &elements,
            None
        ));
        assert!(!predicate_holds(
            &PredicateKind::ElementPresent {
                token: "s2:1".to_string()
            },
            &elements,
            None
        ));
        assert!(predicate_holds(
            &PredicateKind::ElementAbsent {
                token: "s2:1".to_string()
            },
            &elements,
            None
        ));
        assert!(!predicate_holds(
            &PredicateKind::ElementAbsent {
                token: "s1:2".to_string()
            },
            &elements,
            None
        ));
        assert!(predicate_holds(
            &PredicateKind::FocusChanged {
                pid: 4242,
                window_id: 991
            },
            &elements,
            Some((4242, 991))
        ));
        assert!(!predicate_holds(
            &PredicateKind::FocusChanged {
                pid: 4242,
                window_id: 992
            },
            &elements,
            Some((4242, 991))
        ));
        // Values are not observable through `ElementDescriptor`: fail closed.
        assert!(!predicate_holds(
            &PredicateKind::ValueChanged {
                token: "s1:2".to_string(),
                value: "Ahmet".to_string()
            },
            &elements,
            None
        ));
    }

    #[test]
    fn unverified_token_repeat_is_refused() {
        let mut click = step(StepVerb::Click);
        click.target = Some("s1:5".to_string());
        let mut type_step = step(StepVerb::TypeText);
        type_step.target = Some("s1:6".to_string());
        type_step.text = Some("x".to_string());
        let steps = vec![click, type_step];

        let unverified: HashSet<String> = ["s1:5".to_string()].into_iter().collect();
        assert_eq!(
            unverified_repeat_denial(&steps, &unverified).as_deref(),
            Some("unverified_token_repeat_refused")
        );

        let other: HashSet<String> = ["s1:7".to_string()].into_iter().collect();
        assert_eq!(unverified_repeat_denial(&steps, &other), None);
        assert_eq!(unverified_repeat_denial(&steps, &HashSet::new()), None);

        // Normalized target match (whitespace + Turkish-safe case) cannot bypass denial.
        let mut turkish_target = step(StepVerb::Click);
        turkish_target.target = Some("  İptal  ".to_string());
        let norm_unverified: HashSet<String> = ["iptal".to_string()].into_iter().collect();
        assert_eq!(
            unverified_repeat_denial(&[turkish_target], &norm_unverified).as_deref(),
            Some("unverified_token_repeat_refused")
        );

        // Natural-language target resolved to an unverified token is also refused.
        let mut nl_click = step(StepVerb::Click);
        nl_click.target = Some("Kaydet".to_string());
        let nl_steps = vec![nl_click];
        assert_eq!(
            unverified_repeat_denial_with_resolved(&nl_steps, &[Some("s1:5")], &unverified)
                .as_deref(),
            Some("unverified_token_repeat_refused")
        );
        let elements = [element("s1:5", "Button", "Kaydet", 1)];
        assert_eq!(
            unverified_repeat_denial_with_elements(&nl_steps, &elements, &unverified).as_deref(),
            Some("unverified_token_repeat_refused")
        );
        assert_eq!(
            unverified_repeat_denial_with_elements(&nl_steps, &elements, &other),
            None
        );
    }

    #[test]
    fn coordinate_parsing_accepts_floats_and_rejects_garbage() {
        assert_eq!(parse_coords("650,560"), Some((650, 560)));
        assert_eq!(parse_coords(" 650.4  560.6 "), Some((650, 561)));
        assert_eq!(parse_coords("-5,10"), None);
        assert_eq!(parse_coords("650"), None);
        assert_eq!(parse_coords("Kaydet"), None);
    }
}
