//! The four semantic tools (`computer_act`, `computer_find`, `computer_check`,
//! `computer_say`): intent-level execution over the driver's typed verbs.
//!
//! Each tool owns one contract:
//!
//! - `computer_act` runs 1..=20 typed steps in order, resolves every target
//!   through the engine resolver, refuses to reuse a token whose last action
//!   was Unverified, settles adaptively after every mutation, stops at the
//!   first failure and ends with ONE consolidated observation.
//! - `computer_find` reads the window once, builds descriptors over the fresh
//!   tree and answers with either a token + rect (unique) or ≤24 scored
//!   candidates (ambiguous) — never a guess.
//! - `computer_check` answers a yes/no question only when the question names
//!   an exact `role=` + `label=` pair; otherwise `answer: null` with
//!   `needs_decider: true`. Always a bounded digest, never the tree.
//! - `computer_say` narrates through the overlay caption sink and mutates
//!   nothing.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use kumo_computer::flight::{step_class, StepClass};
use kumo_computer::resolve::{resolve, ElementDescriptor, ResolveOutcome};
use kumo_computer::semantic::{parse_act_steps, plan_step, unverified_repeat_denial, ActStep, StepVerb};
use kumo_computer::settle::{settle_class, settle_plan, wait_for_settle};

use super::actions::{
    check_form_write_safety, execute_bring_to_front, execute_scroll,
    invoke_with_foreground_recovery,
};
use super::settle_probe::WindowChangeProbe;
use super::visibility::{check_click_offscreen, execute_get_window_state};
use super::{
    caption_for_publish, is_error_result, is_sensitive_form_element, publish_caption,
    read_desktop_state, result_text_joined, take_caption, tool_error_payload, CachedElement,
    CachedSnapshot, ComputerMiddlewareState, RawDriverInvoker, SemanticRoute,
    SENSITIVE_NAME_PATTERNS,
};

/// The resolver's candidate ceiling, pinned here as the find contract
/// (`≤24 scored candidates when ambiguous`).
const FIND_MAX_CANDIDATES: usize = 24;

/// Roles that accept an action. Deliberately a conservative allowlist: an
/// unknown role reads as non-interactive, so `computer_find` can only ever
/// *narrow* the resolver's candidate set, never widen it.
const INTERACTIVE_ROLES: &[&str] = &[
    "button",
    "checkbox",
    "combobox",
    "edit",
    "hyperlink",
    "link",
    "listitem",
    "menuitem",
    "radiobutton",
    "slider",
    "spinner",
    "splitbutton",
    "tab",
    "tabitem",
    "textbox",
    "toolbarbutton",
    "treeitem",
];

/// Hard-class words: a **conservative superset** of the sert-sınıf table
/// `kumo-agent::policy` gates on (`crates/kumo-agent/src/policy.rs`, read-only
/// source), so `computer_find` never offers a candidate the gate would
/// classify as send/delete/pay/share/publish/confirm/identity/shell. Extra
/// entries are allowed (narrowing only): a false positive costs one candidate,
/// a false negative would offer a dangerous target.
const HARD_CLASS_WORDS: &[&str] = &[
    // send
    "send", "submit", "email", "forward", "tweet", "dm", "gönder", "gonder", "gönderme",
    "gonderme", "göndermek", // delete
    "delete", "deleted", "remove", "removal", "destroy", "erase", "purge", "trash", "discard",
    "wipe", "unlink", "sil", "silmek", "kaldır", "kaldir", "kaldirmak", "kaldırma", // pay
    "pay", "payment", "purchase", "buy", "checkout", "transfer", "refund", "subscribe", "öde",
    "ödeme", "odeme", "öden", "oden", "ödemesi", "odemesi", // share
    "share", "invite", "collaborator", "paylaş", "paylas", "paylasmak", "paylaşmak",
    // publish
    "publish", "deploy", "release", "announce", "promote", "broadcast", "yayınla", "yayinla",
    "yayınlamak", "yayinlamak", // confirm
    "confirm", "onayla", "onaylama", "evet", "tamam", "devam", "ok", "proceed",
    // identity
    "login", "logout", "signin", "signup", "register", "password", "credential", "credentials",
    "reauth", "authenticate", "impersonate", "şifre", "sifre", "parola", "giriş", "giris",
    "çıkış", "cikis", "oturum",
    // shell
    "shell",
];

/// Short phrases the sert-sınıf table matches (whole consecutive words).
const HARD_CLASS_PHRASES: &[&[&str]] = &[
    &["send", "message"],
    &["post", "message"],
    &["post", "comment"],
    &["grant", "access"],
    &["add", "collaborator"],
    &["sign", "in"],
    &["sign", "up"],
    &["log", "in"],
    &["log", "out"],
    &["switch", "account"],
    &["change", "password"],
    &["link", "account"],
    &["hesap", "değiştir"],
    &["sifre", "degistir"],
    &["şifre", "değiştir"],
];

/// Inflected stems (the table's bare roots plus a few conservative extras):
/// a UI says "Silmek", "Gönderme", "Ödemesi", "payment" rather than the root.
const HARD_CLASS_STEMS: &[&str] = &[
    "send", "submit", "gönder", "gonder", "sil", "delet", "kaldir", "kaldır", "pay", "ödeme",
    "odeme", "öden", "oden", "paylaş", "paylas", "yayinla", "yayınla", "publish", "onayla",
    "confirm", "şifre", "sifre", "parola", "shell", "remove", "erase", "trash",
];

/// Normalized role key: lowercase, quotes trimmed, `_`/`-` folded away.
fn role_key(role: &str) -> String {
    role.trim()
        .trim_matches('"')
        .to_ascii_lowercase()
        .replace(['_', '-'], "")
}

/// One folded word for the hard-class table: the Turkish dotted/dotless `i`
/// family folds onto `i` (so `SİL` == `sil`), the combining dot is dropped,
/// everything else is lowercased — the same folding `kumo-agent::policy`
/// uses, so the two tables compare equal.
fn fold_word(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        let c = match c {
            'İ' | 'I' | 'ı' => 'i',
            _ => c,
        };
        for lowered in c.to_lowercase() {
            if lowered != '\u{0307}' {
                out.push(lowered);
            }
        }
    }
    out
}

/// Split a user-facing name into folded words on every non-alphanumeric
/// boundary.
fn folded_words(raw: &str) -> Vec<String> {
    raw.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(fold_word)
        .collect()
}

/// Whether a role/label pair reads as a sert-sınıf (hard-class) action.
fn hard_class_like(role: &str, label: Option<&str>) -> bool {
    let mut text = String::with_capacity(role.len() + label.map_or(0, str::len) + 1);
    text.push_str(role);
    if let Some(label) = label {
        text.push(' ');
        text.push_str(label);
    }
    let words = folded_words(&text);
    if words.is_empty() {
        return false;
    }
    if words.iter().any(|word| {
        HARD_CLASS_WORDS
            .iter()
            .any(|table| word == &fold_word(table))
    }) {
        return true;
    }
    if HARD_CLASS_PHRASES.iter().any(|phrase| {
        words.len() >= phrase.len()
            && words.windows(phrase.len()).any(|window| {
                window
                    .iter()
                    .zip(phrase.iter())
                    .all(|(word, table)| word == &fold_word(table))
            })
    }) {
        return true;
    }
    words.iter().any(|word| {
        HARD_CLASS_STEMS.iter().any(|stem| {
            let stem = fold_word(stem);
            word.starts_with(&stem) && !(stem == "pay" && word.starts_with("payla"))
        })
    })
}

/// Whether the role accepts an action (see [`INTERACTIVE_ROLES`]).
fn role_is_interactive(role: &str) -> bool {
    let key = role_key(role);
    INTERACTIVE_ROLES.contains(&key.as_str())
}

/// One cached element as the resolver's descriptor.
fn descriptor_for(elem: &CachedElement) -> ElementDescriptor {
    ElementDescriptor {
        element_token: elem.element_token.clone(),
        role: elem.role.clone(),
        label: elem.label.clone(),
        index: elem.element_index.unwrap_or(0),
        interactive: role_is_interactive(&elem.role),
        offscreen: elem.offscreen.is_some(),
        // Fail-closed: the middleware treats an unknown `is_password` as
        // sensitive, so an unclassified field is never offered as a target.
        password: is_sensitive_form_element(elem),
        hard_class: hard_class_like(&elem.role, elem.label.as_deref()),
    }
}

/// Every element of a cached snapshot as descriptors, in the snapshot's own
/// element-token order (a `HashMap`, so the read order itself is gone; the
/// resolver's score is the ordering axis).
fn descriptors_of(snapshot: &CachedSnapshot) -> Vec<ElementDescriptor> {
    snapshot.elements.values().map(descriptor_for).collect()
}

/// The window the call targets: delegate to
/// [`ComputerMiddlewareState::semantic_window`] so the executors and the
/// manager's browser routing share one rule.
fn window_hint(state: &ComputerMiddlewareState, args: &Value) -> Option<(u32, i64)> {
    state.semantic_window(args)
}

/// Extract a usable `(pid, window_id)` from a driver `list_windows` payload.
///
/// Prefers an explicitly focused/active/foreground window when present, skips
/// KumoBot's own overlay windows, and parses either direct JSON objects or
/// MCP `content[0].text` JSON strings.
fn pick_window_from_list_payload(payload: &Value) -> Option<(u32, i64)> {
    let sc = payload.get("structuredContent");
    let windows = sc
        .and_then(|s| {
            s.get("windows")
                .or_else(|| s.get("state").and_then(|st| st.get("windows")))
                .and_then(Value::as_array)
        })
        .or_else(|| {
            payload
                .get("windows")
                .or_else(|| payload.get("state").and_then(|st| st.get("windows")))
                .and_then(Value::as_array)
        })
        .or_else(|| payload.as_array());

    let parsed_text = if windows.is_none() {
        payload
            .get("content")
            .and_then(Value::as_array)
            .and_then(|blocks| {
                blocks.iter().find_map(|block| {
                    block
                        .get("text")
                        .and_then(Value::as_str)
                        .and_then(|t| serde_json::from_str::<Value>(t).ok())
                })
            })
    } else {
        None
    };

    let windows = windows.or_else(|| {
        parsed_text.as_ref().and_then(|root| {
            root.get("windows")
                .or_else(|| root.get("state").and_then(|st| st.get("windows")))
                .and_then(Value::as_array)
                .or_else(|| root.as_array())
        })
    })?;

    let mut fallback: Option<(u32, i64)> = None;
    for win in windows {
        let Some(obj) = win.as_object() else {
            continue;
        };
        if obj.get("is_minimized").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let pid = obj
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let window_id = obj
            .get("window_id")
            .or_else(|| obj.get("windowId"))
            .or_else(|| obj.get("hwnd"))
            .or_else(|| obj.get("id"))
            .and_then(Value::as_i64);
        let (Some(pid), Some(window_id)) = (pid, window_id) else {
            continue;
        };
        if pid == 0 || window_id == 0 {
            continue;
        }
        let focused = obj
            .get("is_focused")
            .or_else(|| obj.get("focused"))
            .or_else(|| obj.get("is_active"))
            .or_else(|| obj.get("is_foreground"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if focused {
            return Some((pid, window_id));
        }
        if fallback.is_none() {
            fallback = Some((pid, window_id));
        }
    }
    fallback
}

/// Resolve the target window from explicit args or the last read, and if
/// neither is known yet (the model surface hides `list_windows`), auto-discover
/// the foreground/first usable window from the driver once.
async fn resolve_or_discover_window(
    state: &ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: &Value,
) -> Option<(u32, i64)> {
    if let Some(target) = window_hint(state, args) {
        return Some(target);
    }
    let mut payload = invoker.invoke_raw("list_windows", json!({})).await.ok()?;
    if is_error_result(&payload) {
        return None;
    }
    crate::computer_middleware::filter_list_windows_result(&mut payload);
    pick_window_from_list_payload(&payload)
}

/// The single fresh read these tools take: `content_only` (browser chrome
/// skipped) and `compact` (decorative rows dropped) so the digest/tree stays
/// bounded, and no screenshot (a text tool never pays for a frame).
fn fresh_read_args(args: &Value, pid: u32, window_id: i64) -> Value {
    let content_only = args
        .get("content_only")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut out = json!({
        "pid": pid,
        "window_id": window_id,
        "content_only": content_only,
        "compact": true,
        "include_screenshot": false,
    });
    if let Some(session) = args.get("session").cloned() {
        out["session"] = session;
    }
    out
}

/// `"650,560"`-style coordinate target (the planner accepts those without a
/// token, so the resolver must not treat them as prose).
fn is_coordinate_target(raw: &str) -> bool {
    let parts: Vec<&str> = raw
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    parts.len() == 2 && parts.iter().all(|part| part.parse::<f64>().is_ok())
}

/// `<snapshot_id>:<index>` — the driver's own element-token shape. A token of
/// this shape that the cache does not hold is stale, never a prose target.
fn is_desktop_token(raw: &str) -> bool {
    raw.rsplit_once(':')
        .is_some_and(|(snapshot, index)| !snapshot.is_empty() && index.parse::<u64>().is_ok())
}

/// Per-step captions read from the caller's own `steps` array (nested `args`
/// tolerated), capped like every other caption.
fn step_captions(args: &Value, count: usize) -> Vec<Option<String>> {
    let steps = args.get("steps").and_then(Value::as_array);
    (0..count)
        .map(|index| {
            let raw = steps
                .and_then(|steps| steps.get(index))
                .and_then(|step| {
                    step.get("caption")
                        .or_else(|| step.get("args").and_then(|args| args.get("caption")))
                })
                .and_then(Value::as_str);
            raw.and_then(caption_for_publish)
        })
        .collect()
}

/// The browser tool + arguments for one step, or `None` when the step has no
/// browser counterpart (it then stays on the desktop path with a note).
///
/// Only steps that name their target in prose are mappable: a desktop
/// `element_token` (`<snapshot>:<index>`) means nothing to Playwright, and
/// sending it as an element description would be a guess. Playwright's own
/// refs / human descriptions are exactly the prose case.
fn browser_step_call(step: &ActStep) -> Option<(&'static str, Value)> {
    let target = step
        .target
        .as_deref()
        .map(str::trim)
        .filter(|target| !target.is_empty())
        .filter(|target| !is_desktop_token(target) && !is_coordinate_target(target));
    match step.verb {
        StepVerb::Click => Some(("browser_click", json!({ "element": target? }))),
        StepVerb::DoubleClick => Some((
            "browser_click",
            json!({ "element": target?, "doubleClick": true }),
        )),
        StepVerb::TypeText => Some((
            "browser_type",
            json!({ "element": target?, "text": step.text.as_deref()? }),
        )),
        StepVerb::PressKey => Some((
            "browser_press_key",
            json!({ "key": step.keys.as_deref()? }),
        )),
        _ => None,
    }
}

/// Fail-closed guard for a browser-delivered write whose *prose* target reads
/// sensitive or sert-sınıf: the desktop tree's element classification cannot
/// vet a Playwright element description, so the text itself is screened with
/// the same word tables ([`SENSITIVE_NAME_PATTERNS`] and
/// [`hard_class_like`]).
fn browser_sensitive_refusal(step: &ActStep) -> Option<String> {
    if !matches!(step.verb, StepVerb::TypeText | StepVerb::SetValue) {
        return None;
    }
    let target = step.target.as_deref().map(str::trim).unwrap_or_default();
    let lowered = target.to_lowercase();
    let sensitive_label = SENSITIVE_NAME_PATTERNS
        .iter()
        .any(|pattern| lowered.contains(pattern));
    if sensitive_label || hard_class_like("", Some(target)) {
        return Some(format!(
            "`{}` hedefi '{target}' hassas/sert-sınıf okunuyor (parola/gönder/sil/öde/paylaş); tarayıcı üzerinden yazılmadı",
            step.verb.as_str()
        ));
    }
    None
}

/// A browser `computer_find`: prefer Playwright's own finder, then its
/// snapshot when the finder refuses the query, and only then give up (the
/// caller falls back to the desktop read with the reason in its text).
async fn browser_find(
    invoker: &mut dyn RawDriverInvoker,
    server_id: &str,
    target: &str,
) -> Result<Value, String> {
    match invoker
        .invoke_browser(server_id, "browser_find", json!({ "query": target }))
        .await
    {
        Ok(result) if !is_error_result(&result) => Ok(result),
        Ok(result) => {
            let find_error = result_text_joined(&result);
            match invoker
                .invoke_browser(server_id, "browser_snapshot", json!({}))
                .await
            {
                Ok(snapshot) if !is_error_result(&snapshot) => Ok(snapshot),
                Ok(snapshot) => Err(format!(
                    "browser_find: {find_error}; browser_snapshot: {}",
                    result_text_joined(&snapshot)
                )),
                Err(err) => Err(format!("browser_find: {find_error}; browser_snapshot: {err}")),
            }
        }
        Err(err) => Err(err),
    }
}

/// A browser-shaped `computer_find` result: the browser's own answer plus a
/// note that says which surface produced it.
fn browser_find_result(mut result: Value, server_id: &str) -> Value {
    super::prepend_text_note(
        &mut result,
        &format!(
            "computer_find: tarayıcı yolu — {server_id} üzerinden okundu (masaüstü UIA ağacı okunmadı)."
        ),
    );
    if !result
        .get("structuredContent")
        .is_some_and(Value::is_object)
    {
        result["structuredContent"] = json!({});
    }
    if let Some(sc) = result
        .get_mut("structuredContent")
        .and_then(Value::as_object_mut)
    {
        sc.insert("surface".to_string(), json!("browser"));
        sc.insert("browser_server".to_string(), json!(server_id));
    }
    result
}

/// `computer_act`: the typed-step batch.
pub(super) async fn execute_computer_act(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
    route: Option<&SemanticRoute>,
) -> Result<Value, String> {
    let planned_steps = match parse_act_steps(&args) {
        Ok(steps) => steps,
        Err(err) => {
            return Ok(tool_error_payload(
                format!("computer_act: {err}"),
                Some(json!({
                    "status": "refused",
                    "error_code": "invalid_steps",
                    "detail": err.to_string(),
                })),
            ));
        }
    };
    let planned = planned_steps.len();
    let window = window_hint(state, &args);
    let captions = step_captions(&args, planned);
    let intent = args
        .get("intent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|intent| !intent.is_empty())
        .map(str::to_string);

    let mut executed = 0usize;
    let mut reports: Vec<Value> = Vec::with_capacity(planned);
    let mut notes: Vec<String> = Vec::new();
    let mut routed: Vec<Value> = Vec::new();
    let mut failure: Option<String> = None;
    let mut stopped_at: Option<usize> = None;

    for (index, step) in planned_steps.iter().enumerate() {
        let step_no = index + 1;

        // 1. Takeover before every mutating step, whichever surface will
        //    deliver it.
        let mutating = step_class(step.verb.as_str()) != StepClass::Read;
        if mutating {
            if let Some(refusal) = invoker.check_takeover(step.verb.as_str()) {
                failure = Some(format!("adım {step_no}: {refusal}"));
                stopped_at = Some(step_no);
                reports.push(json!({
                    "step": step_no,
                    "verb": step.verb.as_str(),
                    "ok": false,
                    "error_code": "takeover",
                    "error": refusal,
                }));
                break;
            }
        }

        // 2. Browser priority. A mappable step (prose target, supported verb)
        //    is delivered by the bot's `browser-` server; a browser failure
        //    falls THROUGH to the desktop path with a note, so the step is
        //    never silently dropped.
        let mut narrated = false;
        if let Some(SemanticRoute::Browser { server_id }) = route {
            match browser_step_call(step) {
                Some((browser_tool, browser_args)) => {
                    // Fail-closed on the prose target itself: the desktop
                    // tree's own classification cannot vet a Playwright
                    // element description, so a write whose target *reads*
                    // sensitive/sert-sınıf is refused instead of forwarded.
                    if let Some(text) = browser_sensitive_refusal(step) {
                        failure = Some(format!("adım {step_no}: {text}"));
                        stopped_at = Some(step_no);
                        reports.push(json!({
                            "step": step_no,
                            "verb": step.verb.as_str(),
                            "tool": browser_tool,
                            "ok": false,
                            "error_code": "sensitive_field_refused",
                            "error": text,
                        }));
                        break;
                    }
                    publish_caption(invoker, captions.get(index).and_then(Option::as_deref));
                    narrated = true;
                    match invoker
                        .invoke_browser(server_id, browser_tool, browser_args)
                        .await
                    {
                        Ok(result) if !is_error_result(&result) => {
                            executed += 1;
                            routed.push(json!({
                                "step": step_no,
                                "server": server_id,
                                "tool": browser_tool,
                            }));
                            reports.push(json!({
                                "step": step_no,
                                "verb": step.verb.as_str(),
                                "tool": browser_tool,
                                "surface": "browser",
                                "ok": true,
                                "text": result_text_joined(&result),
                            }));
                            continue;
                        }
                        Ok(result) => notes.push(format!(
                            "adım {step_no}: tarayıcı yolu ({server_id}/{browser_tool}) hata verdi ({}); masaüstü yoluna düşüldü.",
                            result_text_joined(&result)
                        )),
                        Err(err) => notes.push(format!(
                            "adım {step_no}: tarayıcı yolu ({server_id}/{browser_tool}) çağrılamadı ({err}); masaüstü yoluna düşüldü."
                        )),
                    }
                }
                None => notes.push(format!(
                    "adım {step_no}: `{}` tarayıcı yüzeyinde eşlenmiyor; masaüstü yolu kullanıldı.",
                    step.verb.as_str()
                )),
            }
        }

        // 3. Desktop path: the target is a token the cache still holds,
        //    otherwise the resolver over the freshest cached snapshot. An
        //    ambiguous target stops the batch HERE and nothing further runs.
        let mut resolved: Option<String> = None;
        if let Some(target) = step.target.as_deref() {
            let target = target.trim();
            if !target.is_empty() {
                if state.element_for_token(target).is_some() {
                    resolved = Some(target.to_string());
                } else if is_desktop_token(target) {
                    failure = Some(format!(
                        "adım {step_no}: element_token '{target}' son okumada yok; önce `computer_find` çağır"
                    ));
                    stopped_at = Some(step_no);
                    reports.push(json!({
                        "step": step_no,
                        "verb": step.verb.as_str(),
                        "ok": false,
                        "error_code": "element_token_unknown",
                        "error": failure,
                    }));
                    break;
                } else if !is_coordinate_target(target) {
                    let descriptors = state
                        .freshest_snapshot()
                        .map(descriptors_of)
                        .unwrap_or_default();
                    let outcome = resolve(target, &descriptors, FIND_MAX_CANDIDATES);
                    if !outcome.unique {
                        failure = Some(format!(
                            "adım {step_no}: hedef '{}' belirsiz — {} aday; hiçbir sonraki adım yürütülmedi",
                            target,
                            outcome.candidates.len()
                        ));
                        stopped_at = Some(step_no);
                        reports.push(json!({
                            "step": step_no,
                            "verb": step.verb.as_str(),
                            "ok": false,
                            "error_code": "target_ambiguous",
                            "candidates": candidates_json(state, &outcome),
                        }));
                        break;
                    }
                    resolved = outcome
                        .candidates
                        .first()
                        .map(|candidate| candidate.element_token.clone());
                }
            }
        }

        // 4. No blind repeat: a token whose last action was Unverified (the
        //    settle saw no tree change) is refused on reuse.
        if let Some(token) = resolved.as_deref() {
            let engine_code = unverified_repeat_denial(
                std::slice::from_ref(step),
                state.unverified_tokens(),
            );
            if state.is_unverified_token(token) || engine_code.is_some() {
                let code = engine_code
                    .unwrap_or_else(|| "unverified_token_repeat_refused".to_string());
                failure = Some(format!(
                    "adım {step_no}: '{token}' tokenının son eylemi doğrulanmadı (ağaç revizyonu değişmedi); kör tekrar reddedildi ({code})"
                ));
                stopped_at = Some(step_no);
                reports.push(json!({
                    "step": step_no,
                    "verb": step.verb.as_str(),
                    "ok": false,
                    "error_code": code,
                    "element_token": token,
                }));
                break;
            }
        }

        // 5. The driver plan: exact arguments, always the bound window.
        let plan = match plan_step(step, resolved.as_deref(), window) {
            Ok(plan) => plan,
            Err(err) => {
                failure = Some(format!("adım {step_no}: {err}"));
                stopped_at = Some(step_no);
                reports.push(json!({
                    "step": step_no,
                    "verb": step.verb.as_str(),
                    "ok": false,
                    "error_code": "plan_refused",
                    "error": err.to_string(),
                }));
                break;
            }
        };

        // 6. The same guards a single action takes, before anything fires.
        let mut refused: Option<Value> = None;
        if matches!(plan.driver_tool, "type_text" | "set_value") {
            refused = check_form_write_safety(state, plan.driver_tool, &plan.args);
        }
        if refused.is_none() && matches!(plan.driver_tool, "click" | "double_click" | "right_click") {
            refused = check_click_offscreen(state, plan.driver_tool, &plan.args);
        }
        if let Some(refused) = refused {
            let text = result_text_joined(&refused);
            failure = Some(format!("adım {step_no}: {text}"));
            stopped_at = Some(step_no);
            reports.push(json!({
                "step": step_no,
                "verb": step.verb.as_str(),
                "tool": plan.driver_tool,
                "ok": false,
                "error_code": "step_refused",
                "error": text,
            }));
            break;
        }

        // 7. Caption right before the actual delivery (a browser delivery
        //    already narrated this step): a refused step never narrated.
        if !narrated {
            publish_caption(invoker, captions.get(index).and_then(Option::as_deref));
        }

        // 8. The desktop delivery, through the existing recovery helpers.
        let result = match plan.driver_tool {
            "bring_to_front" => execute_bring_to_front(state, invoker, plan.args.clone()).await?,
            "scroll" => execute_scroll(state, invoker, plan.args.clone()).await?,
            _ => {
                invoke_with_foreground_recovery(state, invoker, plan.driver_tool, plan.args.clone())
                    .await?
            }
        };
        executed += 1;
        let failed = is_error_result(&result);
        let text = result_text_joined(&result);

        // 9. Adaptive settle after every mutation, then the Unverified rule.
        let mut settle_changes: Option<u32> = None;
        if !failed && mutating {
            if let Some((pid, window_id)) = window {
                let loading_hint = step.wait_ms > 0;
                let settle = settle_plan(settle_class(step.verb.as_str(), loading_hint));
                if settle.cap_ms > 0 {
                    let changes: u32;
                    let refusal: Option<String>;
                    {
                        let mut probe = WindowChangeProbe::new(state, invoker, pid, window_id);
                        let report = wait_for_settle(&mut probe, &settle).await;
                        changes = report.changes;
                        refusal = probe.refusal.take();
                        let polls = probe.polls;
                        drop(probe);
                        state.note_light_polls(polls);
                    }
                    settle_changes = Some(changes);
                    if let Some(refusal) = refusal {
                        failure = Some(format!("adım {step_no}: {refusal}"));
                        stopped_at = Some(step_no);
                        reports.push(json!({
                            "step": step_no,
                            "verb": step.verb.as_str(),
                            "tool": plan.driver_tool,
                            "ok": true,
                            "changes": changes,
                            "error_code": "takeover",
                            "error": refusal,
                        }));
                        break;
                    }
                    // Only a real element token can be marked Unverified: a
                    // coordinate pair is not a reusable target, so it must not
                    // pollute the token set.
                    let token = resolved.as_deref().or_else(|| {
                        step.target
                            .as_deref()
                            .map(str::trim)
                            .filter(|target| is_desktop_token(target))
                    });
                    if let Some(token) = token {
                        if changes > 0 {
                            state.clear_unverified_token(token);
                        } else {
                            state.mark_unverified_token(token);
                        }
                    }
                }
            }
        }

        reports.push(json!({
            "step": step_no,
            "verb": step.verb.as_str(),
            "tool": plan.driver_tool,
            "surface": "desktop",
            "element_token": resolved,
            "ok": !failed,
            "changes": settle_changes,
            "text": text,
        }));
        if failed {
            failure = Some(format!("adım {step_no}: {text}"));
            stopped_at = Some(step_no);
            break;
        }
    }

    // End the narration so the last step caption does not linger.
    invoker.note_caption("");

    // ONE consolidated re-read: the window's compact content tree, or the
    // desktop listing when the batch is desktop-scoped (no bound window).
    let mut observation: Option<Value> = None;
    let mut observation_text = String::new();
    if executed > 0 && invoker.check_takeover("get_window_state").is_none() {
        if let Some((pid, window_id)) = window {
            let mut read_args = json!({
                "pid": pid,
                "window_id": window_id,
                "content_only": true,
                "compact": true,
                "include_screenshot": false,
            });
            if let Some(session) = args.get("session").cloned() {
                read_args["session"] = session;
            }
            let read =
                execute_get_window_state(state, invoker, read_args, strip_injected_elements).await?;
            if !is_error_result(&read) {
                observation_text = result_text_joined(&read);
                observation = read.get("structuredContent").cloned();
            }
        } else if let Ok(read) = read_desktop_state(state, invoker, json!({})).await {
            if !is_error_result(&read) {
                observation_text = result_text_joined(&read);
                observation = read.get("structuredContent").cloned();
            }
        }
    }

    let mut summary = format!(
        "computer_act: {executed}/{planned} adım yürütüldü{}.",
        match stopped_at {
            Some(step) => format!(
                " — {step}. adımda durdu: {}",
                failure.as_deref().unwrap_or("hata")
            ),
            None if failure.is_some() => format!(
                " — hata: {}",
                failure.as_deref().unwrap_or_default()
            ),
            None => String::new(),
        }
    );
    for note in &notes {
        summary.push('\n');
        summary.push_str(note);
    }
    if !observation_text.is_empty() {
        summary.push_str("\n\n[gözlem]\n");
        summary.push_str(&observation_text);
    }

    let mut structured = json!({
        "executed": executed,
        "planned": planned,
        "routes": routed,
        "results": reports,
    });
    if let Some(intent) = intent {
        structured["intent"] = json!(intent);
    }
    if let Some(step) = stopped_at {
        structured["stopped_at_step"] = json!(step);
    }
    if let Some(reason) = failure {
        structured["failure"] = json!(reason);
    }
    let unverified: Vec<&String> = state.unverified_tokens().iter().collect();
    if !unverified.is_empty() {
        structured["unverified_tokens"] = json!(unverified);
    }
    if let Some(observation) = observation {
        if let Some(revision) = observation.get("ui_tree_revision").cloned() {
            structured["ui_tree_revision"] = revision;
        }
        structured["observation"] = observation;
        // The gate's post-read is this observation: no second walk.
        structured["observed"] = json!(true);
    }

    Ok(json!({
        "content": [{ "type": "text", "text": summary }],
        "structuredContent": structured,
        "isError": stopped_at.is_some(),
    }))
}

/// The candidate rows of a `computer_act`/`computer_find` ambiguity answer.
fn candidates_json(state: &ComputerMiddlewareState, outcome: &ResolveOutcome) -> Value {
    let rows: Vec<Value> = outcome
        .candidates
        .iter()
        .map(|candidate| {
            let element = state
                .element_for_token(&candidate.element_token)
                .map(|(_, element)| element);
            json!({
                "element_token": candidate.element_token,
                "score": candidate.score,
                "is_margin": candidate.is_margin,
                "role": element.map(|e| e.role.clone()),
                "label": element.and_then(|e| e.label.clone()),
                "rect": element.and_then(|e| e.frame).map(|frame| frame.to_json()),
                "offscreen": element.is_some_and(|e| e.offscreen.is_some()),
            })
        })
        .collect();
    json!(rows)
}

/// `computer_find`: one fresh read, then either a token+rect or the candidate
/// set. Never a guess, and the sensitive-rejection count is always reported.
pub(super) async fn execute_computer_find(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
    route: Option<&SemanticRoute>,
) -> Result<Value, String> {
    let Some(target) = args
        .get("target")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|target| !target.is_empty())
        .map(str::to_string)
    else {
        return Ok(tool_error_payload(
            "computer_find: `target` gerekli (aranacak öğenin adı/tanımı)".to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "invalid_target",
                "found": false,
            })),
        ));
    };

    // Browser priority: when the window is a browser and the bot has a
    // `browser-` server, Playwright answers; a browser failure falls back to
    // the desktop read with the reason in the text (never a dropped step).
    let mut route_note: Option<String> = None;
    if let Some(SemanticRoute::Browser { server_id }) = route {
        match browser_find(invoker, server_id, &target).await {
            Ok(result) => return Ok(browser_find_result(result, server_id)),
            Err(err) => {
                route_note = Some(format!(
                    "computer_find: tarayıcı yolu ({server_id}) kullanılamadı ({err}); masaüstü okumasına düşüldü."
                ))
            }
        }
    }

    let Some((pid, window_id)) = resolve_or_discover_window(state, invoker, &args).await else {
        return Ok(tool_error_payload(
            "computer_find: hedef pencere bilinmiyor; bir pencere okuyun ya da `window`/`pid`+`window_id` verin"
                .to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "no_target_window",
                "found": false,
            })),
        ));
    };

    let read = execute_get_window_state(state, invoker, fresh_read_args(&args, pid, window_id), strip_injected_elements)
        .await?;
    if is_error_result(&read) {
        return Ok(read);
    }
    let snapshot = state
        .latest_snapshot_for_window(Some(pid), Some(window_id))
        .cloned();
    let Some(snapshot) = snapshot else {
        return Ok(tool_error_payload(
            "computer_find: taze okuma bir öğe ağacı döndürmedi; pencere kimliğini doğrulayıp yeniden deneyin"
                .to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "empty_tree",
                "found": false,
                "pid": pid,
                "window_id": window_id,
            })),
        ));
    };

    let descriptors = descriptors_of(&snapshot);
    let outcome = resolve(&target, &descriptors, FIND_MAX_CANDIDATES);
    let unique_token = if outcome.unique {
        outcome
            .candidates
            .first()
            .map(|candidate| candidate.element_token.clone())
    } else {
        None
    };
    let resolved = unique_token
        .as_deref()
        .and_then(|token| snapshot.elements.get(token));
    let target_label = target.clone();

    let mut text = match (&unique_token, resolved) {
        (Some(token), Some(element)) => format!(
            "computer_find: '{target_label}' → element_token={token} ({} {:?}, kutu={}, offscreen={})",
            element.role,
            element.label,
            element
                .frame
                .map(|frame| frame.to_json().to_string())
                .unwrap_or_else(|| "null".to_string()),
            element.offscreen.is_some(),
        ),
        _ => format!(
            "computer_find: '{target_label}' belirsiz — {} aday (en iyi skor {}, marj {:.2}); element_token üretilmedi, eşleşmeyi daraltın",
            outcome.candidates.len(),
            outcome
                .candidates
                .first()
                .map(|candidate| format!("{:.2}", candidate.score))
                .unwrap_or_else(|| "0.00".to_string()),
            outcome.top_margin,
        ),
    };

    let mut structured = json!({
        "found": unique_token.is_some(),
        "unique": outcome.unique,
        "target": target,
        "surface": "desktop",
        "element_token": unique_token,
        "role": resolved.map(|element| element.role.clone()),
        "label": resolved.and_then(|element| element.label.clone()),
        "rect": resolved.and_then(|element| element.frame).map(|frame| frame.to_json()),
        "offscreen": resolved.is_some_and(|element| element.offscreen.is_some()),
        "score": outcome.candidates.first().map(|candidate| candidate.score),
        "top_margin": outcome.top_margin,
        "candidates": if outcome.unique { json!([]) } else { candidates_json(state, &outcome) },
        "candidate_count": outcome.candidates.len(),
        "rejected_sensitive": outcome.rejected_sensitive,
        "rejected_noninteractive": outcome.rejected_noninteractive,
        "pid": pid,
        "window_id": window_id,
        "snapshot_id": snapshot.snapshot_id.clone(),
    });
    if let Some(note) = route_note.as_deref() {
        structured["route_note"] = json!(note);
    }
    text.push_str(&format!(
        "\n[find] hassas/parola elenen: {}, etkileşimsiz/ekran dışı elenen: {}",
        outcome.rejected_sensitive, outcome.rejected_noninteractive
    ));
    if let Some(note) = route_note {
        text.push('\n');
        text.push_str(&note);
    }

    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
        "isError": false,
    }))
}

/// One deterministic check selector parsed out of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CheckSelector {
    role: String,
    label: String,
    /// `true` when the question asks the element to be present, `false` when
    /// it asks about absence.
    expect_present: bool,
}

/// Absence markers: their presence in a question means "answer true when the
/// element is absent".
const ABSENCE_MARKERS: &[&str] = &["absent", "missing", "not present", "yok", "degil", "değil"];

/// Parse a deterministic check question.
///
/// The grammar is the contract the tool description states, so the answer is
/// never a guess: the question must name an **exact** selector
/// (`role=<Role>` and `label="<Label>"`/`label=<Word>`) plus an optional
/// absence marker (`yok`/`absent`/`missing`/`not present`). Anything else
/// returns `None` and the caller answers `answer: null` with
/// `needs_decider: true`.
fn parse_check_question(question: &str) -> Option<CheckSelector> {
    let role = field_after(question, &["role=", "role:"])?;
    let label = quoted_or_word_after(question, &["label=", "label:"])?;
    if role.is_empty() || label.is_empty() {
        return None;
    }
    let lowered = question.to_lowercase();
    let expect_present = !ABSENCE_MARKERS
        .iter()
        .any(|marker| lowered.contains(marker));
    Some(CheckSelector {
        role,
        label,
        expect_present,
    })
}

/// The bare word after the first matching key (`role=Button`).
fn field_after(raw: &str, keys: &[&str]) -> Option<String> {
    let lowered = raw.to_lowercase();
    let start = keys
        .iter()
        .find_map(|key| lowered.find(key).map(|position| position + key.len()))?;
    let rest = raw[start..].trim_start();
    let end = rest
        .find(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .unwrap_or(rest.len());
    let word = rest[..end].trim().trim_matches(['"', '\'']);
    (!word.is_empty()).then(|| word.to_string())
}

/// The value after a key: a quoted string when the next character is a quote
/// (so a multi-word label survives), otherwise a bare word.
fn quoted_or_word_after(raw: &str, keys: &[&str]) -> Option<String> {
    let lowered = raw.to_lowercase();
    let start = keys
        .iter()
        .find_map(|key| lowered.find(key).map(|position| position + key.len()))?;
    let rest = raw[start..].trim_start();
    let mut chars = rest.chars();
    match chars.next() {
        Some(quote @ ('"' | '\'')) => {
            let body = rest[1..].split(quote).next()?;
            let label = body.trim();
            (!label.is_empty()).then(|| label.to_string())
        }
        _ => {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == ',' || c == ';')
                .unwrap_or(rest.len());
            let word = rest[..end].trim().trim_matches(['"', '\'']);
            (!word.is_empty()).then(|| word.to_string())
        }
    }
}

/// Exact role comparison (normalized spelling: `Button` == `button`).
fn role_matches(candidate: &str, wanted: &str) -> bool {
    role_key(candidate) == role_key(wanted)
}

/// Exact label comparison, case-insensitive after trimming.
fn label_matches(candidate: Option<&str>, wanted: &str) -> bool {
    candidate.is_some_and(|label| {
        let label = label.trim();
        label == wanted.trim() || label.eq_ignore_ascii_case(wanted.trim())
    })
}

/// The bounded digest a check always returns: counts and a capped role
/// histogram — never the tree.
fn check_digest(elements: &[ElementDescriptor], snapshot: Option<&CachedSnapshot>) -> Value {
    let mut roles: BTreeMap<String, u64> = BTreeMap::new();
    let mut interactive = 0u64;
    let mut offscreen = 0u64;
    let mut sensitive = 0u64;
    for element in elements {
        if element.password || element.hard_class {
            sensitive += 1;
        }
        if element.offscreen {
            offscreen += 1;
        }
        if element.interactive {
            interactive += 1;
        }
        let key = role_key(&element.role);
        if !key.is_empty() {
            *roles.entry(key).or_insert(0) += 1;
        }
    }
    let role_rows: Vec<Value> = roles
        .iter()
        .take(8)
        .map(|(role, count)| json!({ "role": role, "count": count }))
        .collect();
    let mut digest = json!({
        "elements": elements.len(),
        "interactive": interactive,
        "offscreen": offscreen,
        "sensitive_rejected": sensitive,
        "roles": role_rows,
        "roles_truncated": roles.len() > 8,
    });
    if let Some(snapshot) = snapshot {
        digest["snapshot_id"] = json!(snapshot.snapshot_id);
    }
    digest
}

/// `computer_check`: a deterministic yes/no answer only when the question
/// names an exact selector, otherwise `answer: null` + `needs_decider: true`.
pub(super) async fn execute_computer_check(
    state: &mut ComputerMiddlewareState,
    invoker: &mut dyn RawDriverInvoker,
    args: Value,
    strip_injected_elements: bool,
) -> Result<Value, String> {
    let Some(question) = args
        .get("question")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|question| !question.is_empty())
        .map(str::to_string)
    else {
        return Ok(tool_error_payload(
            "computer_check: `question` gerekli (ekran hakkında evet/hayır sorusu)".to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "invalid_question",
                "answer": null,
                "needs_decider": false,
            })),
        ));
    };

    let Some((pid, window_id)) = resolve_or_discover_window(state, invoker, &args).await else {
        return Ok(tool_error_payload(
            "computer_check: hedef pencere bilinmiyor; bir pencere okuyun ya da `window`/`pid`+`window_id` verin"
                .to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "no_target_window",
                "answer": null,
                "needs_decider": true,
            })),
        ));
    };

    let read = execute_get_window_state(state, invoker, fresh_read_args(&args, pid, window_id), strip_injected_elements)
        .await?;
    if is_error_result(&read) {
        return Ok(read);
    }
    let snapshot = state
        .latest_snapshot_for_window(Some(pid), Some(window_id))
        .cloned();
    let descriptors = snapshot
        .as_ref()
        .map(descriptors_of)
        .unwrap_or_default();
    let selector = parse_check_question(&question);
    let answer = selector.as_ref().map(|selector| {
        let present = descriptors.iter().any(|element| {
            role_matches(&element.role, &selector.role)
                && label_matches(element.label.as_deref(), &selector.label)
        });
        if selector.expect_present {
            present
        } else {
            !present
        }
    });
    let needs_decider = answer.is_none();
    let digest = check_digest(&descriptors, snapshot.as_ref());

    let text = match (&selector, answer) {
        (Some(selector), Some(answer)) => format!(
            "computer_check: cevap={} — role={} label=\"{}\" {} ({} öğe tarandı)",
            answer,
            selector.role,
            selector.label,
            if selector.expect_present {
                "mevcut mu"
            } else {
                "yok mu"
            },
            descriptors.len()
        ),
        _ => format!(
            "computer_check: deterministik cevap yok — karar modeli gerekli (needs_decider). Soruyu `role=<Rol> label=\"<Etiket>\"` seçicisiyle yeniden sorun ({} öğe tarandı).",
            descriptors.len()
        ),
    };

    let mut structured = json!({
        "answer": answer,
        "needs_decider": needs_decider,
        "digest": digest,
        "question": question,
        "surface": "desktop",
        "pid": pid,
        "window_id": window_id,
    });
    if let Some(selector) = selector {
        structured["selector"] = json!({
            "role": selector.role,
            "label": selector.label,
            "expect_present": selector.expect_present,
        });
    }

    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
        "isError": false,
    }))
}

/// `computer_say`: overlay narration, never a driver mutation.
pub(super) fn execute_computer_say(invoker: &mut dyn RawDriverInvoker, args: &Value) -> Value {
    // `caption` is the same KumoBot-only key single-action tools take; a
    // caller that spells the narration as `caption` is understood too.
    let mut probe = args.clone();
    let caption = probe
        .get("text")
        .and_then(Value::as_str)
        .and_then(caption_for_publish)
        .or_else(|| take_caption(&mut probe));
    let Some(caption) = caption else {
        return tool_error_payload(
            "computer_say: `text` gerekli (boş olmayan bir anlatım metni)".to_string(),
            Some(json!({
                "status": "refused",
                "error_code": "invalid_text",
                "narrated": false,
            })),
        );
    };
    let target_ref = args
        .get("target_ref")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|target_ref| !target_ref.is_empty())
        .map(str::to_string);
    publish_caption(invoker, Some(&caption));

    let text = format!("computer_say: overlay üzerinde anlatıldı: \"{caption}\"");
    let mut structured = json!({
        "narrated": true,
        "caption": caption,
        "surface": "overlay",
    });
    if let Some(target_ref) = target_ref {
        structured["target_ref"] = json!(target_ref);
    }
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
        "isError": false,
    })
}
