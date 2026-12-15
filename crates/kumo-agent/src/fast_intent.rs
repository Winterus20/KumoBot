//! Deterministic instant commands: one exact user utterance, one tool call,
//! no model turn.
//!
//! # What this layer is
//!
//! The "instant commands" idea (Freefall) reduced to what is safe to drive
//! here: the **user's own turn text** is matched against a closed grammar
//! ([`parse_fast_intent`]) and, when the whole utterance is one of those
//! commands, a single synthetic tool call runs through
//! `execute_single_tool_with_goal` — the same approval gate, sert-sınıf
//! baseline, fresh-read rule, audit row and `<untrusted_content>` wrapping a
//! model-issued call takes. This module reimplements none of that.
//!
//! The turn then closes on a line derived from the action's own outcome: no
//! provider round-trip is paid for, which is the entire point of the layer.
//!
//! # Grammar
//!
//! | family | accepted shapes | tool |
//! |---|---|---|
//! | scroll | `scroll up/down [N]`, `yukarı/aşağı kaydır [N]` | `scroll` |
//! | repeat | `again`, `tekrar`, `tekrarla` | the last `scroll` |
//! | click | `click <ad>`, `<ad>'a tıkla`, `<ad> düğmesine/butonuna tıkla` | `click` (`element_token`) |
//! | press | `press <tuş>`, `<tuş> tuşuna bas` | `press_key` / `hotkey` |
//!
//! `click` is the one family that needs evidence this parser cannot supply
//! on its own: the element table of the last full read
//! ([`ObservationRecord`]). It is therefore resolved in
//! [`AgentLoop::fast_step`], never in the parser, and only when the match is
//! **exactly one** element — by name, against a fresh observation — and that
//! element is neither sert-sınıf (`Gönder`, `Delete`, `Ödeme`) nor a
//! sensitive form target. Every other case is [`FastStep::Idle`] and the
//! turn belongs to the model, exactly as before this layer existed.
//!
//! `press` needs no target: the key table is closed (Enter/Tab/Escape/…,
//! `ctrl+t` chords), so `press qwertyuiop` is not a command at all. A
//! form-committing key (`Enter`) is classified by the gate against the
//! focused element and the `confirm` marker, so the sert-sınıf baseline
//! still sees it.
//!
//! # Invariants
//!
//! - **User text only.** The parser is fed the initial text of a *top-level*
//!   turn. Model output is never turned into an action (the "parse the
//!   planner's prose" path is a documented non-goal), and the hook is gated
//!   on `delegation_depth == 0` because a delegated sub-turn's "user" text is
//!   model-authored.
//! - **Exact match or nothing.** The whole utterance must be the command:
//!   `"scroll down 2"` matches, `"bunu scroll down yap"` and
//!   `"scroll nasıl çalışıyor?"` do not. Anything that does not match falls
//!   through to the main model, which is today's behaviour.
//! - **No risk claim.** The synthetic call carries no `risk` argument, so the
//!   bot's permission level decides exactly as it does for the model: `Açık`
//!   auto-allows with an audit row, `HerŞeyiSor` asks, and an unclaimed action
//!   under `Otomatik` asks too. This layer cannot lower a sert sınıf.
//! - **No coordinates, no prose.** `click` resolves an element *name* to the
//!   single driver token of the last read; it never invents a token, a point
//!   or an argument. `press` builds its key from a closed table. The user's
//!   words are never copied into an argument.
//! - **Fail to the model.** No computer surface, no driver, no control lock,
//!   no previous scroll for `again`, a stale observation, no name match, two
//!   elements sharing the name, a sert-sınıf or sensitive target, an
//!   unknown key: [`FastStep::Idle`] and the loop asks the main model as
//!   usual.
//! - **Flag off is structural.** With `AgentConfig::fast_intent == false` the
//!   loop never parses the text at all, and [`AgentLoop::fast_step`] refuses
//!   on its own as well.
//! - **No screen text, no user text in logs.** The one log line carries the
//!   intent kind and, for a skipped command, a closed reason code only.
//! - **Prompt cache untouched.** The pair a model step would leave behind is
//!   appended to the message tail (assistant `tool_calls` row plus its tool
//!   result); the system-prompt prefix is never rebuilt.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kumo_proto::{
    format_mcp_tool_name, BotProfile, ComputerMode, EventKind, MessageRole, ToolCallDto,
};
use kumo_store::NewMessage;
use serde_json::json;

use crate::computer_gate::{classify_form_target, ElementMeta, ObservationRecord, Sensitivity};
use crate::policy::hard_class_for_element_name;
use crate::{AgentLoop, AgentResult, TurnContext};

/// Counting prefix for this layer's synthetic tool-call ids, the counterpart of
/// the decision layer's `decision_`: it is how a fast command is told apart in
/// the timeline, in the stored history and in the gate's audit row.
pub(crate) const FAST_CALL_PREFIX: &str = "fast_";

/// The driver tools this layer drives. Every one of them is a closed argument
/// set this module builds itself: `scroll` (direction + bounded count),
/// `click` (one resolved `element_token`), `press_key` (one table key) and
/// `hotkey` (a table chord).
const SCROLL_TOOL: &str = "scroll";
const CLICK_TOOL: &str = "click";
const PRESS_KEY_TOOL: &str = "press_key";
const HOTKEY_TOOL: &str = "hotkey";

/// Most repetitions one command may ask for. The middleware accepts 1-20;
/// this slice stops at 10 because a typo ("scroll down 40") must not become
/// forty dispatches.
const MAX_REPEATS: u8 = 10;

/// Longest utterance the parser looks at. A command is a few words; a pasted
/// paragraph is not one, and refusing it early keeps the match honest.
const MAX_INTENT_CHARS: usize = 48;

/// Longest element name a `click` command may carry. Six words is enough for
/// a real label ("Yeni proje oluştur") and short enough that a sentence cannot
/// pass as one.
const MAX_TARGET_WORDS: usize = 6;

/// Most parts one `press` chord may carry (`ctrl+shift+t` is three).
const MAX_CHORD_PARTS: usize = 3;

/// How long a remembered scroll stays available to `again`.
///
/// The slot holds a direction and a count, never a target: the gate's own
/// fresh-read rule and takeover handling are what decide whether the repeat
/// may actually run on the current picture.
const RECALL_TTL: Duration = Duration::from_secs(120);

/// One deterministic command, already parsed.
///
/// Every variant maps to a closed argument set this module builds itself —
/// the user's words are never copied into an argument. `Click` carries the
/// folded target *name* only, which [`AgentLoop::fast_step`] resolves against
/// the last observation; the parser alone can never decide what gets clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FastIntent {
    /// `scroll up/down [N]`, `aşağı/yukarı kaydır [N]`.
    Scroll { up: bool, repeats: u8 },
    /// `again` / `tekrar`: repeat the last scroll this bot ran.
    Again,
    /// `click <ad>` / `<ad>'a tıkla`, where `target` is the folded name.
    Click { target: String },
    /// `press <tuş>` / `<tuş> tuşuna bas`.
    Press { keys: FastKeys },
}

impl FastIntent {
    /// The label used in the one diagnostic line. Never the user's text.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Scroll { .. } => "scroll",
            Self::Again => "again",
            Self::Click { .. } => "click",
            Self::Press { .. } => "press",
        }
    }
}

/// The key argument of a `press` command, already resolved to driver names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FastKeys {
    /// One key for `press_key` (`{ "key": "Enter" }`).
    Single(String),
    /// A chord for `hotkey` (`{ "keys": ["ctrl", "t"] }`), modifier first.
    Chord(Vec<String>),
}

impl FastKeys {
    /// The label the reply line shows (`Enter`, `Ctrl+T`). Built from the
    /// closed table, never from the utterance.
    fn label(&self) -> String {
        match self {
            Self::Single(key) => key.clone(),
            Self::Chord(keys) => keys
                .iter()
                .map(|key| display_key(key))
                .collect::<Vec<_>>()
                .join("+"),
        }
    }
}

/// Display form of one table key: modifiers capitalize, a single character
/// uppercases (`t` → `T`), a named key keeps its driver spelling.
fn display_key(key: &str) -> String {
    match key {
        "ctrl" => "Ctrl".to_string(),
        "shift" => "Shift".to_string(),
        "alt" => "Alt".to_string(),
        "win" => "Win".to_string(),
        other if other.chars().count() == 1 => other.to_ascii_uppercase(),
        other => other.to_string(),
    }
}

/// Words that turn a string into a question or a request *about* the
/// command rather than the command itself. Folded forms (see [`normalize`]).
/// A question mark alone already refuses; this catches the same thing without
/// one ("scroll down nasil").
const QUESTION_WORDS: &[&str] = &[
    "nasil", "neden", "nicin", "niye", "how", "why", "what", "mi", "mu",
];

/// The repeat units a count may carry after it.
const REPEAT_UNITS: &[&str] = &["kez", "kere", "defa", "times", "time"];

/// The Turkish dative particles `<ad>'a tıkla` may carry (folded: the
/// apostrophe becomes a separator, so `Apply'a tıkla` tokenizes as
/// `apply / a / tikla`).
const CLICK_PARTICLES: &[&str] = &["a", "e", "ya", "ye", "na", "ne"];

/// Words that make a click utterance a *request about* the command rather
/// than the command itself ("click lütfen Apply"), folded.
///
/// The scroll family refuses the same shape structurally: its first or
/// second token is fixed, so an extra `lütfen` never fits. A click's target
/// is open-ended, so this closed list closes that hole — the target is a
/// name, never a sentence.
const CLICK_MARKERS: &[&str] = &["lutfen", "please", "bana", "hemen"];

/// The container nouns a Turkish click command may put between the name and
/// `tıkla` (folded stems): `Kaydet düğmesine tıkla` means the control
/// labelled `Kaydet`, so the noun is dropped and only the label remains.
///
/// Closed on purpose: a word this table does not name is part of the target
/// name, not a container. Only stems that do not soften (`seçenek` →
/// `seçeneğine` would not strip) are listed.
const CLICK_CONTAINER_STEMS: &[&str] = &[
    "dugme", "buton", "tus", "sekme", "link", "alan", "kutu", "ikon", "satir",
];

/// The dative endings a container noun may carry after it (folded):
/// `dugme`+`ye`, `buton`+`a`, `tus`+`a`.
const CLICK_DATIVE_ENDINGS: &[&str] = &["ye", "ya", "ne", "na", "e", "a"];

/// The single keys `press <tuş>` may name: folded alias → driver key.
///
/// Closed on purpose. A key this table does not name (`qwertyuiop`) is not a
/// command, and a bare letter is deliberately **not** here: `press q` would
/// type into whatever holds focus, which is a text write this layer has no
/// evidence to classify. A letter is only accepted as the last part of a
/// chord (`ctrl+t`), where the user named an explicit shortcut.
const SINGLE_KEYS: &[(&str, &str)] = &[
    ("enter", "Enter"),
    ("return", "Enter"),
    ("tab", "Tab"),
    ("esc", "Escape"),
    ("escape", "Escape"),
    ("space", "Space"),
    ("spacebar", "Space"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("del", "Delete"),
    ("insert", "Insert"),
    ("ins", "Insert"),
    ("up", "ArrowUp"),
    ("arrowup", "ArrowUp"),
    ("down", "ArrowDown"),
    ("arrowdown", "ArrowDown"),
    ("left", "ArrowLeft"),
    ("arrowleft", "ArrowLeft"),
    ("right", "ArrowRight"),
    ("arrowright", "ArrowRight"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "PageUp"),
    ("pgup", "PageUp"),
    ("page up", "PageUp"),
    ("pagedown", "PageDown"),
    ("pgdn", "PageDown"),
    ("page down", "PageDown"),
];

/// The function keys `press fN` may name (`F1` … `F12`).
const FUNCTION_KEYS: [&str; 12] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
];

/// Parses one turn's user text into a fast intent, or `None`.
///
/// The rules, in order:
///
/// 1. **Bounds.** Blank or longer than [`MAX_INTENT_CHARS`] is not a command.
/// 2. **Question/`?` refusal.** Anything carrying `?`, or a question word
///    (nasıl/neden/niçin/how/why/what/mi/mu), is a question about the
///    command, not the command.
/// 3. **Whole-utterance match.** After folding case, collapsing whitespace and
///    dropping trailing punctuation, the *entire* token list must be one of
///    the fixed forms. A command embedded in a sentence (`"bunu scroll down
///    yap"`, `"scroll down ve özetle"`) has extra tokens and does not match.
/// 4. **Count / name / key.** Scrolls carry `1..=MAX_REPEATS`; clicks carry a
///    name of at most [`MAX_TARGET_WORDS`] words; presses carry a key or a
///    chord from the closed tables above. Anything else refuses (the model
///    keeps the turn).
///
/// This function is pure: a `Click` here says only *which name* to look up
/// next. Whether that name resolves to one clickable element is decided against
/// the last observation in [`AgentLoop::fast_step`].
pub(crate) fn parse_fast_intent(text: &str) -> Option<FastIntent> {
    let raw = text.trim();
    if raw.is_empty() || raw.chars().count() > MAX_INTENT_CHARS {
        return None;
    }
    if raw.contains('?') {
        return None;
    }
    let normalized = normalize(raw);
    let tokens: Vec<&str> = normalized.split(' ').filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() || tokens.iter().any(|token| QUESTION_WORDS.contains(token)) {
        return None;
    }

    match tokens.as_slice() {
        ["again"] | ["tekrar"] | ["tekrarla"] => Some(FastIntent::Again),
        _ => parse_scroll(&tokens)
            .or_else(|| parse_click(&tokens))
            .or_else(|| parse_press(&tokens)),
    }
}

/// `scroll <dir> [rest]` or `<dir> kaydir [rest]`.
fn parse_scroll(tokens: &[&str]) -> Option<FastIntent> {
    let (up, rest): (bool, &[&str]) = match tokens {
        ["scroll", direction, rest @ ..] => (direction_of(direction)?, rest),
        [direction, "kaydir", rest @ ..] => (direction_of(direction)?, rest),
        _ => return None,
    };
    let repeats = parse_repeats(rest)?;
    Some(FastIntent::Scroll { up, repeats })
}

/// The direction words this grammar accepts, folded.
fn direction_of(token: &str) -> Option<bool> {
    match token {
        "down" | "asagi" => Some(false),
        "up" | "yukari" => Some(true),
        _ => None,
    }
}

/// The repeat count that may follow a direction, or `None`.
///
/// Accepted shapes: nothing (one step), `N`, `N <unit>`, `xN`, `x N`.
fn parse_repeats(rest: &[&str]) -> Option<u8> {
    match rest {
        [] => Some(1),
        [count] => count_of(count),
        [count, unit] => {
            if REPEAT_UNITS.contains(unit) {
                count_of(count)
            } else if *count == "x" {
                // "scroll down x 2"
                count_of(unit)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// One count token: `3` or `x3`, clamped to the accepted range by refusal
/// rather than by truncation.
fn count_of(token: &str) -> Option<u8> {
    let digits = token.strip_prefix('x').unwrap_or(token);
    let value: u8 = digits.parse().ok()?;
    (1..=MAX_REPEATS).contains(&value).then_some(value)
}

/// `click <ad>`, `<ad> (a|e|ya|ye…) tikla` or `<ad> düğmesine/butonuna tikla`.
///
/// The target is the *folded* name, joined back into one string: resolution
/// compares it against the observation's element names under the same folding,
/// so `Apply`, `apply` and `A.P.P.L.Y` (as the driver spelled it) are one name.
///
/// The dative shapes exist because resolution compares the name for
/// **equality**: the particle (`'a`, `'e`) and the container noun
/// (`düğmesine`, `butonuna`) are grammar, not label, so they are dropped and
/// `Kaydet` is what the element table is asked about.
fn parse_click(tokens: &[&str]) -> Option<FastIntent> {
    let target: &[&str] = match tokens {
        ["click", rest @ ..] if !rest.is_empty() => rest,
        [rest @ .., particle, "tikla"] if !rest.is_empty() && CLICK_PARTICLES.contains(particle) => {
            rest
        }
        [rest @ .., container, "tikla"] if !rest.is_empty() && is_container_noun(container) => rest,
        _ => return None,
    };
    if target.len() > MAX_TARGET_WORDS
        || target
            .first()
            .is_some_and(|word| CLICK_MARKERS.contains(word))
    {
        return None;
    }
    let joined = target.join(" ");
    if joined.is_empty() || joined.chars().count() > MAX_INTENT_CHARS {
        return None;
    }
    Some(FastIntent::Click { target: joined })
}

/// Whether one folded word is a dative-marked container noun (`dugmesine`,
/// `butonuna`, `tusa`) rather than part of the element's own name.
///
/// The endings are the third-person possessive (`-si`/`-i`/`-su`/`-u`, which
/// folding collapses to `si`/`i`/`su`/`u`) plus one dative ending, or the
/// dative ending alone (`butona`, `tusa`).
fn is_container_noun(word: &str) -> bool {
    const POSSESSIVES: &[&str] = &["si", "su", "i", "u", ""];
    CLICK_CONTAINER_STEMS.iter().any(|stem| {
        let Some(rest) = word.strip_prefix(*stem) else {
            return false;
        };
        POSSESSIVES.iter().any(|possessive| {
            rest.strip_prefix(*possessive)
                .is_some_and(|tail| CLICK_DATIVE_ENDINGS.contains(&tail))
        })
    })
}

/// `press <tuş>` or `<tuş> tusuna bas`.
fn parse_press(tokens: &[&str]) -> Option<FastIntent> {
    let key_tokens: &[&str] = match tokens {
        ["press", rest @ ..] if !rest.is_empty() => rest,
        [rest @ .., "tusuna", "bas"] if !rest.is_empty() => rest,
        _ => return None,
    };
    let keys = parse_keys(key_tokens)?;
    Some(FastIntent::Press { keys })
}

/// One key or one chord out of the closed tables.
///
/// The key tokens are joined and split on `+`, which accepts `ctrl+t`,
/// `Ctrl + T` (folding turns the spaces into separators, the `+` stays) and a
/// list form the fold produced (`ctrl / + / t`).
fn parse_keys(tokens: &[&str]) -> Option<FastKeys> {
    let joined = tokens.join(" ");
    let parts: Vec<&str> = joined
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() || parts.len() > MAX_CHORD_PARTS {
        return None;
    }
    if parts.len() == 1 {
        return single_key(parts[0]).map(|key| FastKeys::Single(key.to_string()));
    }
    let (last, modifiers) = parts.split_last()?;
    let mut keys = Vec::with_capacity(parts.len());
    for modifier in modifiers {
        keys.push(modifier_key(modifier)?.to_string());
    }
    keys.push(chord_key(last)?);
    Some(FastKeys::Chord(keys))
}

/// A named key from the table (`Enter`, `PageUp`, `F7`).
fn single_key(raw: &str) -> Option<&'static str> {
    if let Some((_, key)) = SINGLE_KEYS.iter().find(|(alias, _)| *alias == raw) {
        return Some(*key);
    }
    let index: usize = raw.strip_prefix('f')?.parse().ok()?;
    FUNCTION_KEYS.get(index.checked_sub(1)?).copied()
}

/// One chord modifier. The table is the Windows set the driver accepts.
fn modifier_key(raw: &str) -> Option<&'static str> {
    match raw {
        "ctrl" | "control" => Some("ctrl"),
        "shift" => Some("shift"),
        "alt" => Some("alt"),
        "win" | "meta" | "cmd" | "super" => Some("win"),
        _ => None,
    }
}

/// The last part of a chord: one alphanumeric character, or a named key.
fn chord_key(raw: &str) -> Option<String> {
    let mut chars = raw.chars();
    if let (Some(character), None) = (chars.next(), chars.next()) {
        if character.is_ascii_alphanumeric() {
            return Some(raw.to_ascii_lowercase());
        }
    }
    single_key(raw).map(str::to_string)
}

/// Case, Turkish-diacritic and whitespace folding for the fixed comparison.
///
/// Folding (rather than lower-casing alone) is what makes `"KAYDIR"` match
/// `"kaydır"`: `'I'` lower-cases to `'i'` while `'ı'` is a different letter, so
/// an uppercase Turkish utterance would otherwise never match. The compared
/// set is a dozen fixed words, so folding cannot create ambiguity that matters.
///
/// The same folding is what `click` compares element names with (see
/// [`parse_click`]): a driver that spells a label `API-KEY:` and a user who
/// types `api key` land on the same key.
fn normalize(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for ch in text.to_lowercase().chars() {
        match ch {
            // `'İ'` lower-cases to `i` plus a combining dot.
            '\u{0307}' => {}
            'ı' => folded.push('i'),
            'ş' => folded.push('s'),
            'ğ' => folded.push('g'),
            'ü' => folded.push('u'),
            'ö' => folded.push('o'),
            'ç' => folded.push('c'),
            'â' => folded.push('a'),
            'î' => folded.push('i'),
            'û' => folded.push('u'),
            '-' | '_' | '!' | '.' | ',' | ';' | ':' | '\'' | '"' | '?' => folded.push(' '),
            other => folded.push(other),
        }
    }
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One scroll this layer ran, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LastScroll {
    pub(crate) up: bool,
    pub(crate) repeats: u8,
    at: Instant,
}

/// The per-bot memory behind `again`.
///
/// In-memory only and per bot: never persisted, never a process-wide static.
/// The entry is one direction plus one count, replaced on every successful
/// scroll, and dropped once [`RECALL_TTL`] has passed or the bot scrolled
/// nothing. A repeat is therefore never about a *stale target*: the gate's
/// fresh-read and takeover rules decide that on the live picture.
pub(crate) struct FastSlot {
    entries: Mutex<HashMap<String, LastScroll>>,
}

impl FastSlot {
    pub(crate) fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Records the scroll just executed for `bot_id`, refreshing its age.
    fn remember(&self, bot_id: &str, scroll: LastScroll) {
        let mut entries = self.lock();
        entries.insert(bot_id.to_string(), scroll);
    }

    /// The scroll `again` may repeat, if one is recent enough.
    fn recall(&self, bot_id: &str) -> Option<LastScroll> {
        let mut entries = self.lock();
        let last = entries.get(bot_id)?;
        if last.at.elapsed() > RECALL_TTL {
            entries.remove(bot_id);
            return None;
        }
        Some(*last)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, LastScroll>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// What one command actually did: the reply line and the `again` slot read it,
/// never the user's words alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FastAction {
    Scroll(LastScroll),
    /// The element the click pressed, as the read spells it (bounded).
    Click { label: String },
    /// The key or chord the press sent, from the closed table.
    Press { label: String },
}

impl FastAction {
    /// The label used in the one diagnostic line.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Scroll(_) => "scroll",
            Self::Click { .. } => "click",
            Self::Press { .. } => "press",
        }
    }
}

/// What one [`AgentLoop::fast_step`] left behind.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FastStep {
    /// The command ran through the tool path and was persisted; the turn
    /// closes on [`fast_reply_text`] with no model call.
    Acted {
        tool_call: ToolCallDto,
        action: FastAction,
        is_error: bool,
        /// The tool's own result text, kept for the refusal line only.
        text: String,
    },
    /// Nothing ran; the loop asks the main model as usual.
    Idle,
}

/// Why a `click` name did not become a command. Closed codes only: they reach
/// the diagnostic line and are never screen text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClickRefusal {
    /// No element in the last read carries that name.
    NoMatch,
    /// More than one does: which one to press is the model's question.
    Ambiguous,
    /// A sensitive form target (password field or a credential-shaped name).
    Sensitive,
    /// A sert-sınıf name (`Gönder`, `Delete`, `Ödeme`).
    HardClass,
    /// The token is stale or belongs to an invalidated snapshot.
    StaleToken,
}

impl ClickRefusal {
    fn as_str(self) -> &'static str {
        match self {
            Self::NoMatch => "no_match",
            Self::Ambiguous => "ambiguous",
            Self::Sensitive => "sensitive",
            Self::HardClass => "hard_class",
            Self::StaleToken => "stale_token",
        }
    }
}

/// The one element a click command may press, or the reason it may not.
///
/// Rules, in order — each one is a refusal, never a guess:
///
/// 1. the name is compared under [`normalize`]; no match is [`ClickRefusal::NoMatch`];
/// 2. **exactly one** match, otherwise [`ClickRefusal::Ambiguous`] (two buttons
///    called "Apply" are two different outcomes and the model can tell them
///    apart from the tree);
/// 3. not a sensitive form target ([`click_sensitive`]);
/// 4. not a sert-sınıf name ([`hard_class_for_element_name`]);
/// 5. the token still belongs to the current, non-invalidated snapshot
///    ([`token_is_current`]).
fn resolve_click<'a>(
    observation: &'a ObservationRecord,
    target: &str,
) -> Result<&'a ElementMeta, ClickRefusal> {
    let key = normalize(target);
    if key.is_empty() {
        return Err(ClickRefusal::NoMatch);
    }
    let mut matches = observation.elements.iter().filter(|element| {
        element
            .name
            .as_deref()
            .map(normalize)
            .is_some_and(|name| !name.is_empty() && name == key)
    });
    let Some(meta) = matches.next() else {
        return Err(ClickRefusal::NoMatch);
    };
    if matches.next().is_some() {
        return Err(ClickRefusal::Ambiguous);
    }
    if click_sensitive(meta) {
        return Err(ClickRefusal::Sensitive);
    }
    let label = element_label(meta).to_string();
    if hard_class_for_element_name(&label).is_some() {
        return Err(ClickRefusal::HardClass);
    }
    if !token_is_current(observation, &meta.element_token) {
        return Err(ClickRefusal::StaleToken);
    }
    Ok(meta)
}

/// Whether one element is off limits as a **click** target.
///
/// The gate's write classifier ([`classify_form_target`]) is applied in full to
/// the write family (`Edit`, `Text`, `Document`, …, the roles a driver attaches
/// `is_password` to): there the fail-closed password flag is exactly the signal
/// that matters. Every other row keeps the gate's *name* rule with the flag
/// cleared — the driver only carries `is_password` on `Edit` rows, so a
/// button/tab/menu row reads as "unknown flag" and the full classifier would
/// mark every one of them sensitive. That is measured behaviour, not a
/// preference: the decision layer's candidate set was empty for exactly this
/// reason on a live read (37 elements, 37 sensitive, 0 candidates, 2026-12-15).
/// A click types nothing, and the gate re-checks the element it is about to
/// press before the driver sees it.
fn click_sensitive(element: &ElementMeta) -> bool {
    if is_write_family_role(&element.role) {
        return classify_form_target(element) == Sensitivity::Sensitive;
    }
    name_is_sensitive(element.name.as_deref())
}

/// Text-write role family, the roles that carry `is_password`.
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

/// Whether a label alone makes the element sensitive, through the gate's own
/// pattern list (never a second copy of it): the password flag is cleared
/// because this asks about the name only.
fn name_is_sensitive(name: Option<&str>) -> bool {
    let probe = ElementMeta {
        element_token: String::new(),
        role: String::new(),
        name: name.map(str::to_string),
        is_password: false,
        value: None,
    };
    classify_form_target(&probe) == Sensitivity::Sensitive
}

/// Whether a token still belongs to the current, non-invalidated snapshot.
///
/// Mirrors the gate's private `resolve_element_meta` rule (that helper lives in
/// `computer_gate.rs`, outside this module's boundary): a stale or invalidated
/// snapshot prefix never resolves, even when an identical token string sits in
/// the element list.
fn token_is_current(observation: &ObservationRecord, token: &str) -> bool {
    let Some((snapshot, _)) = token.rsplit_once(':') else {
        // A token without `:` carries no snapshot to check; its exact match
        // against the current element list is the gate.
        return true;
    };
    if observation
        .invalidated_snapshot_ids
        .iter()
        .any(|invalidated| invalidated == snapshot)
    {
        return false;
    }
    observation
        .snapshot_id
        .as_deref()
        .is_none_or(|current| current == snapshot)
}

/// The element's own label, flattened to one bounded line for the reply.
fn element_label(element: &ElementMeta) -> &str {
    element.name.as_deref().map(str::trim).unwrap_or_default()
}

/// The `computer-` server this bot drives, when it drives one.
///
/// Taken from the bot's own `computer.mcp_servers` allowlist so a synthetic
/// call can never address a server the bot was not given. Mirrors the
/// decision layer's own rule (`decision_drive::decision_server`, private
/// there): same two modes, same `computer-` prefix.
fn fast_server(bot: &BotProfile) -> Option<String> {
    if !matches!(bot.computer.mode, ComputerMode::Computer | ComputerMode::Vm) {
        return None;
    }
    bot.computer
        .mcp_servers
        .iter()
        .map(|server| server.trim())
        .find(|server| server.starts_with("computer-"))
        .map(str::to_string)
}

impl AgentLoop {
    /// One deterministic command for this turn.
    ///
    /// [`FastStep::Acted`] means the synthetic call really ran through the
    /// tool path — approval gate, sert-sınıf baseline, audit row and the
    /// gate's single post-read included — and its result is persisted as an
    /// ordinary tool result. [`FastStep::Idle`] means "this layer cannot or
    /// will not act here" and costs nothing.
    ///
    /// `Err` is the tool path's own fatal error (cancellation, a store
    /// failure) and belongs to the loop, exactly as it does elsewhere.
    pub(crate) async fn fast_step(
        &self,
        ctx: &TurnContext,
        intent: &FastIntent,
    ) -> AgentResult<FastStep> {
        if !self.inner.config.fast_intent {
            return Ok(FastStep::Idle);
        }
        let Some(server) = fast_server(&ctx.bot) else {
            return Ok(FastStep::Idle);
        };
        let Some(control) = self.computer_control() else {
            return Ok(FastStep::Idle);
        };
        if self
            .inner
            .external_tools
            .read()
            .map(|guard| guard.is_none())
            .unwrap_or(true)
        {
            return Ok(FastStep::Idle);
        }

        let (tool_call, action) = match intent {
            FastIntent::Scroll { up, repeats } => {
                let scroll = LastScroll {
                    up: *up,
                    repeats: *repeats,
                    at: Instant::now(),
                };
                (scroll_call(&server, scroll), FastAction::Scroll(scroll))
            }
            FastIntent::Again => {
                let Some(scroll) = self.inner.fast_slot.recall(&ctx.bot_id) else {
                    tracing::debug!(
                        bot_id = %ctx.bot_id,
                        turn_id = %ctx.turn_id,
                        kind = "again",
                        reason = "no_previous_scroll",
                        "fast intent skipped"
                    );
                    return Ok(FastStep::Idle);
                };
                (scroll_call(&server, scroll), FastAction::Scroll(scroll))
            }
            FastIntent::Click { target } => {
                // A click needs the last full read: the gate's fresh-read rule
                // refuses a mutation on a picture the bot has not seen since the
                // user handed control back, and there is no token without a
                // read. Both are "not a command", not a refusal to report.
                if control.needs_fresh_read(&ctx.bot_id) {
                    self.skip_fast(ctx, intent, "stale_read");
                    return Ok(FastStep::Idle);
                }
                let Some(observation) = control.observation(&ctx.bot_id) else {
                    self.skip_fast(ctx, intent, "no_observation");
                    return Ok(FastStep::Idle);
                };
                let meta = match resolve_click(&observation, target) {
                    Ok(meta) => meta,
                    Err(refusal) => {
                        self.skip_fast(ctx, intent, refusal.as_str());
                        return Ok(FastStep::Idle);
                    }
                };
                let label = element_label(meta);
                let tool_call = ToolCallDto {
                    id: format!("{FAST_CALL_PREFIX}click_{}", uuid::Uuid::new_v4().simple()),
                    name: format_mcp_tool_name(&server, CLICK_TOOL),
                    // The one argument is the driver's own token from that read;
                    // no coordinate, no `risk` claim, no user text.
                    arguments: json!({ "element_token": meta.element_token }),
                };
                (
                    tool_call,
                    FastAction::Click {
                        label: one_line(label, MAX_INTENT_CHARS),
                    },
                )
            }
            FastIntent::Press { keys } => {
                let tool_call = press_call(&server, keys);
                (
                    tool_call,
                    FastAction::Press {
                        label: keys.label(),
                    },
                )
            }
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

        // The assistant row and the tool row commit together, exactly like a
        // model-issued call: the history stays structurally valid for the next
        // request (strict providers reject a `tool_calls` row without its
        // results).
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

        // A refused scroll (a denied approval, a takeover, a driver error) is
        // not something `again` should repeat: the slot keeps the previous
        // successful one, or nothing. Clicks and keys never touch the slot.
        //
        // A repeat re-stores the *same* record, original timestamp included:
        // the window stays anchored to the real scroll, so a chain of `again`
        // cannot keep a forgotten intent alive forever.
        if let (false, FastAction::Scroll(scroll)) = (is_error, &action) {
            self.inner.fast_slot.remember(&ctx.bot_id, *scroll);
        }

        // Kind, outcome and (for scrolls) direction/count only: no user text,
        // no screen text.
        tracing::debug!(
            bot_id = %ctx.bot_id,
            turn_id = %ctx.turn_id,
            kind = intent.kind(),
            action = action.kind(),
            is_error,
            "fast intent executed"
        );

        Ok(FastStep::Acted {
            tool_call,
            action,
            is_error,
            text: outcome.text,
        })
    }

    /// One diagnostic line for a command this layer declined to run: the kind
    /// and a closed reason code only.
    fn skip_fast(&self, ctx: &TurnContext, intent: &FastIntent, reason: &str) {
        tracing::debug!(
            bot_id = %ctx.bot_id,
            turn_id = %ctx.turn_id,
            kind = intent.kind(),
            reason,
            "fast intent skipped"
        );
    }
}

/// The synthetic `scroll` call for one recorded direction and count.
fn scroll_call(server: &str, scroll: LastScroll) -> ToolCallDto {
    // The argument set is built here, never copied from the utterance:
    // `direction` is one of two literals and `repeat` is a bounded count.
    ToolCallDto {
        id: format!("{FAST_CALL_PREFIX}scroll_{}", uuid::Uuid::new_v4().simple()),
        name: format_mcp_tool_name(server, SCROLL_TOOL),
        arguments: json!({
            "direction": if scroll.up { "up" } else { "down" },
            "repeat": scroll.repeats,
        }),
    }
}

/// The synthetic key call: `press_key` for one key, `hotkey` for a chord.
///
/// The argument names are the driver's own (`key` / `keys`), the same ones the
/// gate's key classifier reads, so an Enter-like key still reaches the sert-sınıf
/// baseline as the form commit it is.
fn press_call(server: &str, keys: &FastKeys) -> ToolCallDto {
    match keys {
        FastKeys::Single(key) => ToolCallDto {
            id: format!("{FAST_CALL_PREFIX}press_{}", uuid::Uuid::new_v4().simple()),
            name: format_mcp_tool_name(server, PRESS_KEY_TOOL),
            arguments: json!({ "key": key }),
        },
        FastKeys::Chord(chord) => ToolCallDto {
            id: format!("{FAST_CALL_PREFIX}press_{}", uuid::Uuid::new_v4().simple()),
            name: format_mcp_tool_name(server, HOTKEY_TOOL),
            arguments: json!({ "keys": chord }),
        },
    }
}

/// The one-line answer a fast turn closes on, derived from the action's own
/// outcome and never invented.
///
/// A refusal keeps the gate's own reason (flattened and capped) so the user
/// sees *why* nothing happened; a success states exactly what ran — the
/// direction and count of a scroll, the label of the element a click pressed,
/// the key or chord a press sent.
pub(crate) fn fast_reply_text(
    intent: &FastIntent,
    action: &FastAction,
    is_error: bool,
    detail: &str,
) -> String {
    match action {
        FastAction::Scroll(scroll) => {
            let direction = if scroll.up { "up" } else { "down" };
            let repeats = scroll.repeats;
            if is_error {
                return format!(
                    "Scroll {direction} ×{repeats} was not executed: {}",
                    flatten_reason(detail, 200)
                );
            }
            match intent {
                FastIntent::Again => format!("Scrolled {direction} ×{repeats} again."),
                _ => format!("Scrolled {direction} ×{repeats}."),
            }
        }
        FastAction::Click { label } => {
            if is_error {
                format!(
                    "Click \"{label}\" was not executed: {}",
                    flatten_reason(detail, 200)
                )
            } else {
                format!("Clicked \"{label}\".")
            }
        }
        FastAction::Press { label } => {
            if is_error {
                format!(
                    "Press {label} was not executed: {}",
                    flatten_reason(detail, 200)
                )
            } else {
                format!("Pressed {label}.")
            }
        }
    }
}

/// One bounded single-line excerpt, or the empty string for blank input.
fn one_line(text: &str, cap: usize) -> String {
    let flat: String = text
        .chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .take(cap)
        .collect();
    flat.trim().to_string()
}

/// The same excerpt with a stated fallback, for refusal reasons.
fn flatten_reason(text: &str, cap: usize) -> String {
    let flat = one_line(text, cap);
    if flat.is_empty() {
        "no reason given".to_string()
    } else {
        flat
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer_gate::ComputerControlPort;
    use crate::turn_loop::tests::LoopEnv;
    use crate::AgentConfig;
    use kumo_proto::{
        ApprovalDecision, ApprovalKind, ComputerConfig, ComputerPermissionLevel,
        DecideApprovalRequest,
    };
    use kumo_provider::{
        ChatToolDef, ExternalToolProvider, MockProvider, MockTurn, ToolCallPayload,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    // ---- the grammar itself, with no harness ----------------------------

    /// (grammar) Every accepted shape and every refused shape, in one table.
    #[test]
    fn exact_commands_match_and_everything_else_refuses() {
        let down = Some(FastIntent::Scroll {
            up: false,
            repeats: 1,
        });
        let down_two = Some(FastIntent::Scroll {
            up: false,
            repeats: 2,
        });
        let up_three = Some(FastIntent::Scroll {
            up: true,
            repeats: 3,
        });
        assert_eq!(parse_fast_intent("scroll down"), down);
        assert_eq!(parse_fast_intent("  Scroll  DOWN.  "), down);
        assert_eq!(parse_fast_intent("scroll down 2"), down_two);
        assert_eq!(parse_fast_intent("scroll down x2"), down_two);
        assert_eq!(parse_fast_intent("scroll down 2 kez"), down_two);
        assert_eq!(parse_fast_intent("scroll up 3"), up_three);
        assert_eq!(parse_fast_intent("aşağı kaydır"), down);
        assert_eq!(parse_fast_intent("AŞAĞI KAYDIR 2"), down_two);
        assert_eq!(parse_fast_intent("yukarı kaydır 3 kez"), up_three);
        assert_eq!(parse_fast_intent("again"), Some(FastIntent::Again));
        assert_eq!(parse_fast_intent("Tekrar"), Some(FastIntent::Again));

        // Questions and requests *about* the command.
        for refused in [
            "",
            "   ",
            "scroll nasıl çalışıyor?",
            "scroll down nasil",
            "scroll down?",
            "how does scroll down work",
            "neden scroll down",
            "bunu scroll down yap",
            "scroll down ve sayfayı özetle",
            "lütfen scroll down",
            "scroll",
            "scroll down 0",
            "scroll down 40",
            "scroll down 2 kez sonra özetle",
            "tekrar et",
            "aşağı kaydır ve özetle",
        ] {
            assert_eq!(parse_fast_intent(refused), None, "must refuse: {refused:?}");
        }
    }

    /// (grammar) `click` and `press` accept exactly their own shapes.
    #[test]
    fn click_and_press_accept_only_their_own_shapes() {
        assert_eq!(
            parse_fast_intent("click Apply"),
            Some(FastIntent::Click {
                target: "apply".into()
            })
        );
        assert_eq!(
            parse_fast_intent("CLICK  Yeni Proje. "),
            Some(FastIntent::Click {
                target: "yeni proje".into()
            })
        );
        assert_eq!(
            parse_fast_intent("Apply'a tıkla"),
            Some(FastIntent::Click {
                target: "apply".into()
            })
        );
        assert_eq!(
            parse_fast_intent("Gönder'e tıkla"),
            Some(FastIntent::Click {
                target: "gonder".into()
            })
        );
        assert_eq!(
            parse_fast_intent("Kaydet düğmesine tıkla"),
            Some(FastIntent::Click {
                target: "kaydet".into()
            }),
            "the container noun is grammar, not label: the name is `Kaydet`"
        );
        assert_eq!(
            parse_fast_intent("İptal butonuna tıkla"),
            Some(FastIntent::Click {
                target: "iptal".into()
            })
        );
        assert_eq!(
            parse_fast_intent("Ayarlar sekmesine tıkla"),
            Some(FastIntent::Click {
                target: "ayarlar".into()
            })
        );
        assert_eq!(
            parse_fast_intent("düğmesine tıkla"),
            None,
            "a container noun alone names nothing to press"
        );
        assert_eq!(
            parse_fast_intent("Kaydet düğmesi tıkla"),
            None,
            "an unmarked container noun is not a dative command"
        );

        assert_eq!(
            parse_fast_intent("press enter"),
            Some(FastIntent::Press {
                keys: FastKeys::Single("Enter".into())
            })
        );
        assert_eq!(
            parse_fast_intent("press ctrl+t"),
            Some(FastIntent::Press {
                keys: FastKeys::Chord(vec!["ctrl".into(), "t".into()])
            })
        );
        assert_eq!(
            parse_fast_intent("CTRL + Shift + T tuşuna bas"),
            Some(FastIntent::Press {
                keys: FastKeys::Chord(vec!["ctrl".into(), "shift".into(), "t".into()])
            })
        );
        assert_eq!(
            parse_fast_intent("Enter'a bas"),
            None,
            "the dative particle form is only wired for tikla"
        );
        assert_eq!(
            parse_fast_intent("ilk sayfaya git"),
            None,
            "not a command shape"
        );

        for refused in [
            "click",
            "click?",
            "click nasıl çalışıyor",
            "click lütfen Apply",
            "click a b c d e f g",
            "tıkla",
            "press",
            "press qwertyuiop",
            "press q",
            "press ctrl+",
            "press ctrl+shift+alt+t",
            "press ctrl+ctrl",
            "press enter ve özetle",
            "press nasil",
        ] {
            assert_eq!(parse_fast_intent(refused), None, "must refuse: {refused:?}");
        }
    }

    /// (grammar) The key table is closed: aliases map to driver names, chords
    /// take modifiers first, and a bare letter is only a chord's last part.
    #[test]
    fn the_key_table_is_closed_and_a_bare_letter_needs_a_chord() {
        assert_eq!(single_key("enter"), Some("Enter"));
        assert_eq!(single_key("return"), Some("Enter"));
        assert_eq!(single_key("page up"), Some("PageUp"));
        assert_eq!(single_key("f12"), Some("F12"));
        assert_eq!(single_key("f13"), None);
        assert_eq!(single_key("qwertyuiop"), None);
        assert_eq!(single_key("a"), None);

        assert_eq!(modifier_key("ctrl"), Some("ctrl"));
        assert_eq!(modifier_key("control"), Some("ctrl"));
        assert_eq!(modifier_key("win"), Some("win"));
        assert_eq!(modifier_key("enter"), None);

        assert_eq!(chord_key("t"), Some("t".to_string()));
        assert_eq!(chord_key("7"), Some("7".to_string()));
        assert_eq!(chord_key("enter"), Some("Enter".to_string()));
        assert_eq!(chord_key("ctrl"), None, "a chord needs a real final key");

        assert_eq!(parse_keys(&["ctrl+t"]).map(|k| k.label()), Some("Ctrl+T".to_string()));
        assert_eq!(parse_keys(&["enter"]).map(|k| k.label()), Some("Enter".to_string()));
        assert_eq!(parse_keys(&["ctrl", "+", "enter"]).map(|k| k.label()), Some("Ctrl+Enter".to_string()));
        assert_eq!(parse_keys(&["qwertyuiop"]), None);
    }

    #[test]
    fn the_count_is_bounded_by_refusal_not_truncation() {
        assert_eq!(parse_repeats(&[]), Some(1));
        assert_eq!(parse_repeats(&["10"]), Some(10));
        assert_eq!(parse_repeats(&["11"]), None);
        assert_eq!(parse_repeats(&["x"]), None);
        assert_eq!(parse_repeats(&["2", "kez"]), Some(2));
        assert_eq!(parse_repeats(&["2", "sayfa"]), None);
    }

    // ---- the turn, end to end -------------------------------------------

    /// The computer-side driver double: records every call and answers
    /// `scroll`, the action tools and the gate's reads with a success payload.
    ///
    /// The read payload describes one window throughout — `Apply`, `Cancel`
    /// and a static label under snapshot `s1` — so the gate's single post-read
    /// after an action leaves the element table the next command resolves
    /// against unchanged. A double whose post-read forgot the buttons would
    /// make a second click resolve against a window that no longer has them.
    #[derive(Default)]
    struct Surface {
        calls: Mutex<Vec<(String, serde_json::Value)>>,
    }

    impl Surface {
        fn calls(&self) -> Vec<(String, serde_json::Value)> {
            self.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        fn calls_named(&self, suffix: &str) -> Vec<serde_json::Value> {
            self.calls()
                .into_iter()
                .filter(|(name, _)| name.ends_with(suffix))
                .map(|(_, args)| args)
                .collect()
        }

        fn scrolls(&self) -> Vec<serde_json::Value> {
            self.calls_named("__scroll")
        }

        fn clicks(&self) -> Vec<serde_json::Value> {
            self.calls_named("__click")
        }

        fn key_calls(&self) -> Vec<(String, serde_json::Value)> {
            self.calls()
                .into_iter()
                .filter(|(name, _)| name.ends_with("__press_key") || name.ends_with("__hotkey"))
                .collect()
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
            let text = if name.ends_with("__scroll") {
                "scroll completed 1/1 repetition(s) (delivery=background)."
            } else if name.ends_with("__click") {
                "click completed."
            } else if name.ends_with("__press_key") || name.ends_with("__hotkey") {
                "key sent."
            } else {
                "window tree"
            };
            Ok(ToolCallPayload {
                text: text.to_string(),
                is_error: false,
                images: Vec::new(),
                structured: Some(json!({
                    "pid": 100,
                    "window_id": 42,
                    "ui_tree_revision": 7,
                    "snapshot_id": "s1",
                    "elements": [
                        serde_json::json!({
                            "element_token": "s1:0",
                            "role": "Button",
                            "name": "Apply",
                            "is_password": false,
                        }),
                        serde_json::json!({
                            "element_token": "s1:1",
                            "role": "Button",
                            "name": "Cancel",
                            "is_password": false,
                        }),
                        serde_json::json!({
                            "element_token": "s1:2",
                            "role": "StaticText",
                            "name": "Release notes",
                            "is_password": false,
                        }),
                    ],
                })),
            })
        }
    }

    /// One element of a seeded observation. `is_password: false` is the
    /// driver's explicit "not a password field" (a silent read would be
    /// fail-closed and classify sensitive).
    fn element(token: &str, role: &str, name: &str) -> ElementMeta {
        ElementMeta {
            element_token: token.to_string(),
            role: role.to_string(),
            name: Some(name.to_string()),
            is_password: false,
            value: None,
        }
    }

    /// The same element with the driver's password verdict set.
    fn password_element(token: &str, role: &str, name: &str) -> ElementMeta {
        ElementMeta {
            is_password: true,
            ..element(token, role, name)
        }
    }

    /// A window observation the gate and this layer both read.
    fn observation_with(elements: Vec<ElementMeta>) -> ObservationRecord {
        ObservationRecord {
            pid: Some(100),
            window_id: Some(42),
            ui_tree_revision: Some(7),
            snapshot_id: Some("s1".to_string()),
            elements,
            facts: Vec::new(),
            last_interaction: None,
            invalidated_snapshot_ids: Vec::new(),
            fingerprint: None,
            desktop: false,
            content_only: false,
            compact: false,
        }
    }

    /// A bot wired to a computer surface, with a driver double and no seeded
    /// observation (the scroll/press shape needs none).
    async fn env_for(
        label: &str,
        config: AgentConfig,
        level: ComputerPermissionLevel,
    ) -> (LoopEnv, Arc<Surface>) {
        let (env, surface, _lock) = env_for_elements(label, config, level, Vec::new()).await;
        (env, surface)
    }

    /// The same, with a seeded element table and the shared lock handed back so
    /// a test can flip the fresh-read flag.
    async fn env_for_elements(
        label: &str,
        config: AgentConfig,
        level: ComputerPermissionLevel,
        elements: Vec<ElementMeta>,
    ) -> (
        LoopEnv,
        Arc<Surface>,
        Arc<kumo_security::computer_control::ComputerControl>,
    ) {
        let env = LoopEnv::new(label, config).await;
        env.set_computer(ComputerConfig {
            mode: ComputerMode::Computer,
            permission_level: level,
            mcp_servers: vec!["computer-ccddeeff".to_string()],
            ..Default::default()
        })
        .await;
        let surface = Arc::new(Surface::default());
        env.agent.set_external_tools(surface.clone());
        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        if !elements.is_empty() {
            let control = crate::computer_gate::SharedComputerControl::new(lock.clone());
            ComputerControlPort::note_observation(
                &control,
                &env.bot_id,
                observation_with(elements),
            );
            env.agent.set_computer_control(Arc::new(control));
        } else {
            env.agent.set_computer_control(Arc::new(
                crate::computer_gate::SharedComputerControl::new(lock.clone()),
            ));
        }
        (env, surface, lock)
    }

    /// Answers every computer-action prompt with `approve`, counting prompts.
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

    /// The last assistant row's text: what the user is answered with.
    async fn last_assistant_text(env: &LoopEnv) -> String {
        env.agent
            .inner
            .db
            .list_messages(&env.bot_id)
            .await
            .expect("message read")
            .into_iter()
            .rev()
            .find(|message| message.role == MessageRole::Assistant)
            .map(|message| message.content_text)
            .unwrap_or_default()
    }

    /// (a) One exact command, one scroll call, no provider round-trip.
    #[tokio::test]
    async fn scroll_down_runs_one_scroll_call_and_no_model_turn() {
        let (env, surface) = env_for(
            "fast_scroll",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        env.agent
            .run_turn(&env.bot_id, "scroll down 2")
            .await
            .expect("the fast turn completes");

        let scrolls = surface.scrolls();
        assert_eq!(scrolls.len(), 1, "exactly one synthetic scroll: {scrolls:?}");
        assert_eq!(
            scrolls[0],
            json!({ "direction": "down", "repeat": 2 }),
            "the count travels as the middleware's `repeat`, in one call"
        );
        assert!(
            mock.recorded_requests().is_empty(),
            "not one model call: {}",
            mock.recorded_requests().len()
        );
        assert_eq!(
            last_assistant_text(&env).await,
            "Scrolled down ×2.",
            "the answer is derived from the action"
        );

        // The pair the next request reads: assistant `tool_calls` + result.
        let messages = env
            .agent
            .inner
            .db
            .list_messages(&env.bot_id)
            .await
            .expect("message read");
        let tool_row = messages
            .iter()
            .find(|message| message.role == MessageRole::Tool)
            .expect("a tool row was persisted");
        assert!(
            tool_row
                .tool_call_id
                .as_deref()
                .is_some_and(|id| id.starts_with(FAST_CALL_PREFIX)),
            "the row carries this layer's call id: {tool_row:?}"
        );
        let declared = messages
            .iter()
            .find(|message| !message.tool_calls.is_empty())
            .expect("the call is declared on an assistant row");
        assert!(declared.tool_calls[0].name.ends_with("__scroll"));
    }

    /// (b) `click <ad>`: one click on the single element that carries the
    /// name, with the driver's own token, and no provider round-trip.
    #[tokio::test]
    async fn click_runs_one_click_call_with_the_resolved_token_and_no_model_turn() {
        let (env, surface, _lock) = env_for_elements(
            "fast_click",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
            vec![
                element("s1:0", "Button", "Apply"),
                element("s1:1", "Button", "Cancel"),
                element("s1:2", "StaticText", "Release notes"),
            ],
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        env.agent
            .run_turn(&env.bot_id, "click Apply")
            .await
            .expect("the fast turn completes");

        let clicks = surface.clicks();
        assert_eq!(clicks.len(), 1, "exactly one synthetic click: {clicks:?}");
        assert_eq!(
            clicks[0],
            json!({ "element_token": "s1:0" }),
            "the resolved token is the only argument, and it is the driver's own"
        );
        assert!(
            clicks[0].get("x").is_none() && clicks[0].get("y").is_none(),
            "no coordinate ever rides along"
        );
        assert!(
            clicks[0].get("risk").is_none(),
            "no risk claim: the gate decides exactly as it does for the model"
        );
        assert!(
            mock.recorded_requests().is_empty(),
            "not one model call: {}",
            mock.recorded_requests().len()
        );
        assert_eq!(last_assistant_text(&env).await, "Clicked \"Apply\".");

        let messages = env
            .agent
            .inner
            .db
            .list_messages(&env.bot_id)
            .await
            .expect("message read");
        let declared = messages
            .iter()
            .find(|message| !message.tool_calls.is_empty())
            .expect("the call is declared on an assistant row");
        assert!(declared.tool_calls[0].name.ends_with("__click"));
        let tool_row = messages
            .iter()
            .find(|message| message.role == MessageRole::Tool)
            .expect("a tool row was persisted");
        assert!(
            tool_row
                .tool_call_id
                .as_deref()
                .is_some_and(|id| id.starts_with(FAST_CALL_PREFIX)),
            "the row carries this layer's call id: {tool_row:?}"
        );

        // The Turkish shape resolves the same element.
        env.agent
            .run_turn(&env.bot_id, "Cancel'e tıkla")
            .await
            .expect("the Turkish shape is a command too");
        assert_eq!(
            surface.clicks()[1],
            json!({ "element_token": "s1:1" }),
            "the dative form addresses the same table"
        );
        assert!(mock.recorded_requests().is_empty());
    }

    /// (c) A name two elements share is not a command: which button to press
    /// is the model's question, not this layer's guess.
    #[tokio::test]
    async fn a_name_shared_by_two_elements_is_not_a_command() {
        let (env, surface, _lock) = env_for_elements(
            "fast_click_ambiguous",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
            vec![
                element("s1:0", "Button", "Apply"),
                element("s1:4", "Button", "Apply"),
            ],
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        env.agent
            .run_turn(&env.bot_id, "click Apply")
            .await
            .expect("the model owns the turn");

        assert!(
            surface.clicks().is_empty(),
            "two matches, no click: {:?}",
            surface.clicks()
        );
        assert_eq!(
            mock.recorded_requests().len(),
            1,
            "the model was asked which one"
        );
    }

    /// (d) Sert-sınıf and sensitive targets are never a command, whatever the
    /// user (or a driver-induced typo) says.
    #[tokio::test]
    async fn a_send_or_a_password_field_is_never_a_command() {
        let (env, surface, _lock) = env_for_elements(
            "fast_click_guarded",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
            vec![
                element("s1:0", "Button", "Gönder"),
                element("s1:1", "Button", "Delete"),
                element("s1:2", "Button", "Ödeme"),
                password_element("s1:3", "Edit", "Şifre"),
                element("s1:5", "Button", "Apply"),
            ],
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
        ]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        for text in [
            "click Gönder",
            "click Delete",
            "click Ödeme",
            "click Şifre",
        ] {
            env.agent
                .run_turn(&env.bot_id, text)
                .await
                .expect("the model owns a guarded turn");
        }

        assert!(
            surface.clicks().is_empty(),
            "not one guarded click reached the driver: {:?}",
            surface.clicks()
        );
        assert_eq!(
            mock.recorded_requests().len(),
            4,
            "each guarded name was the model's turn"
        );

        // The same table still answers an ordinary, name-unique control: the
        // guard is per target, not a switch.
        env.agent
            .run_turn(&env.bot_id, "click Apply")
            .await
            .expect("an ordinary control is still a command");
        assert_eq!(surface.clicks(), vec![json!({ "element_token": "s1:5" })]);
    }

    /// (e) `press enter` is `press_key`, `press ctrl+t` is `hotkey`, and neither
    /// costs a model call.
    #[tokio::test]
    async fn press_runs_a_key_or_a_hotkey_and_no_model_turn() {
        let (env, surface) = env_for(
            "fast_press",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        env.agent
            .run_turn(&env.bot_id, "press enter")
            .await
            .expect("the fast turn completes");
        assert_eq!(
            surface.key_calls(),
            vec![
                ("mcp__computer-ccddeeff__press_key".to_string(), json!({ "key": "Enter" }))
            ]
        );
        assert_eq!(last_assistant_text(&env).await, "Pressed Enter.");

        env.agent
            .run_turn(&env.bot_id, "press ctrl+t")
            .await
            .expect("the chord turn completes");
        assert_eq!(
            surface.key_calls()[1],
            (
                "mcp__computer-ccddeeff__hotkey".to_string(),
                json!({ "keys": ["ctrl", "t"] })
            ),
            "a chord is one hotkey call with the table names"
        );
        assert_eq!(last_assistant_text(&env).await, "Pressed Ctrl+T.");
        assert!(
            mock.recorded_requests().is_empty(),
            "not one model call: {}",
            mock.recorded_requests().len()
        );
    }

    /// (f) An unknown key, an unmatched name and plain prose all belong to the
    /// model, exactly as before this layer existed.
    #[tokio::test]
    async fn an_unknown_key_or_free_text_belongs_to_the_model() {
        let (env, surface, _lock) = env_for_elements(
            "fast_negatives_p1",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
            vec![element("s1:0", "Button", "Apply")],
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
        ]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        for text in [
            "press qwertyuiop",
            "click",
            "click şunu bir yapalım",
            "merhaba, bana yardım et",
        ] {
            env.agent
                .run_turn(&env.bot_id, text)
                .await
                .expect("the model owns the turn");
        }

        assert!(
            surface.key_calls().is_empty(),
            "no key call for an unknown key: {:?}",
            surface.key_calls()
        );
        assert!(
            surface.clicks().is_empty(),
            "no click for an unmatched or partial name: {:?}",
            surface.clicks()
        );
        assert_eq!(
            mock.recorded_requests().len(),
            4,
            "each text was the model's turn"
        );
    }

    /// (g) Flag off: the parser is never consulted, the turn is as before.
    #[tokio::test]
    async fn the_flag_off_keeps_todays_behaviour() {
        let (env, surface, _lock) = env_for_elements(
            "fast_flag_off",
            AgentConfig {
                fast_intent: false,
                ..Default::default()
            },
            ComputerPermissionLevel::Open,
            vec![element("s1:0", "Button", "Apply")],
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        for text in ["scroll down 2", "click Apply", "press enter"] {
            env.agent
                .run_turn(&env.bot_id, text)
                .await
                .expect("the model answers");
        }

        assert!(
            surface.calls().is_empty(),
            "flag off: not one driver call"
        );
        assert_eq!(
            mock.recorded_requests().len(),
            3,
            "the model answered every command text, exactly as before"
        );

        // And the step itself refuses on its own, so a direct caller cannot
        // route around the flag.
        let ctx = TurnContext {
            bot_id: env.bot_id.clone(),
            bot: env
                .agent
                .inner
                .db
                .get_bot(&env.bot_id)
                .await
                .expect("bot read")
                .expect("bot exists"),
            turn_id: "turn_fast_flag_off".into(),
            delegation_depth: 0,
            cancel: crate::CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        };
        for intent in [
            FastIntent::Scroll {
                up: false,
                repeats: 1,
            },
            FastIntent::Click {
                target: "apply".into(),
            },
            FastIntent::Press {
                keys: FastKeys::Single("Enter".into()),
            },
        ] {
            let step = env
                .agent
                .fast_step(&ctx, &intent)
                .await
                .expect("a flag-off step is idle, not an error");
            assert_eq!(step, FastStep::Idle);
        }
        assert!(surface.calls().is_empty());
    }

    /// The gate's fresh-read rule reaches this layer too: after the user hands
    /// control back, the last read is not evidence enough to press anything.
    #[tokio::test]
    async fn a_sent_back_control_makes_a_click_ask_the_model() {
        let (env, surface, lock) = env_for_elements(
            "fast_click_stale",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
            vec![element("s1:0", "Button", "Apply")],
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        assert!(
            !lock.needs_fresh_read(&env.bot_id),
            "a successful read clears the flag"
        );
        // Only a real `User -> Bot` transition arms the rule. The lock starts
        // bot-held, so a bare hand-back is a no-op (`applied == false`) and
        // sets nothing: the user has to take control first.
        assert!(
            lock.take(&env.bot_id, "r1").applied,
            "the user takes control"
        );
        assert_eq!(
            lock.holder(&env.bot_id),
            kumo_proto::ComputerControlHolder::User,
            "the user holds it"
        );
        let back = lock.hand_back(&env.bot_id, "r2");
        assert!(back.applied, "hand-back really moves control");
        assert!(lock.needs_fresh_read(&env.bot_id), "hand-back sets it");

        env.agent
            .run_turn(&env.bot_id, "click Apply")
            .await
            .expect("the model owns the turn");

        assert!(
            surface.clicks().is_empty(),
            "a stale picture is not a command: {:?}",
            surface.clicks()
        );
        assert_eq!(mock.recorded_requests().len(), 1);

        // A press carries no target, so the gate's own refusal path handles it
        // rather than the parser: the command runs and reports the refusal.
        env.agent
            .run_turn(&env.bot_id, "press enter")
            .await
            .expect("the press turn closes on the gate's answer");
        assert!(
            last_assistant_text(&env)
                .await
                .starts_with("Press Enter was not executed:"),
            "the refusal is the answer: {}",
            last_assistant_text(&env).await
        );
        assert_eq!(
            mock.recorded_requests().len(),
            1,
            "no extra model call for the refused press"
        );
    }

    /// (b-P0) `again` repeats the last scroll; with none it acts on nothing.
    #[tokio::test]
    async fn again_repeats_the_last_scroll_and_asks_the_model_when_there_is_none() {
        let (env, surface) = env_for(
            "fast_again",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
        ]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        env.agent
            .run_turn(&env.bot_id, "scroll down 2")
            .await
            .expect("first fast turn");
        assert_eq!(surface.scrolls().len(), 1);

        env.agent
            .run_turn(&env.bot_id, "again")
            .await
            .expect("the repeat turn");
        assert_eq!(
            surface.scrolls().len(),
            2,
            "again runs one more scroll: {:?}",
            surface.scrolls()
        );
        assert_eq!(
            surface.scrolls()[1],
            surface.scrolls()[0],
            "the same direction and count are repeated"
        );
        assert_eq!(last_assistant_text(&env).await, "Scrolled down ×2 again.");
        assert!(
            mock.recorded_requests().is_empty(),
            "still no model call on either turn"
        );

        // A click is not a scroll: `again` must not repeat a press.
        let (clicked, clicked_surface, _lock) = env_for_elements(
            "fast_again_after_click",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
            vec![element("s1:0", "Button", "Apply")],
        )
        .await;
        let clicked_mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        clicked.agent.register_provider(&clicked.bot_id, clicked_mock.clone());
        clicked
            .agent
            .run_turn(&clicked.bot_id, "click Apply")
            .await
            .expect("the click turn");
        assert_eq!(clicked_surface.clicks().len(), 1);
        clicked
            .agent
            .run_turn(&clicked.bot_id, "again")
            .await
            .expect("the turn falls through to the model");
        assert_eq!(
            clicked_surface.clicks().len(),
            1,
            "again repeats a scroll, never a click"
        );
        assert_eq!(
            clicked_mock.recorded_requests().len(),
            1,
            "the model owns the repeat with nothing to repeat"
        );

        // A bot that never scrolled: `again` has nothing to repeat, so the
        // turn belongs to the model and the second queued answer is used.
        let (fresh, fresh_surface) = env_for(
            "fast_again_empty",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
        )
        .await;
        let fresh_mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        fresh.agent.register_provider(&fresh.bot_id, fresh_mock.clone());
        fresh
            .agent
            .run_turn(&fresh.bot_id, "again")
            .await
            .expect("the turn falls through to the model");
        assert!(fresh_surface.scrolls().is_empty(), "nothing to repeat");
        assert_eq!(
            fresh_mock.recorded_requests().len(),
            1,
            "the model owns the turn, exactly as before this layer existed"
        );
    }

    /// (c-P0) Text that is not the whole command never reaches the driver.
    #[tokio::test]
    async fn text_about_the_command_or_around_it_is_not_a_command() {
        let (env, surface) = env_for(
            "fast_negatives",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
        )
        .await;
        let mock = Arc::new(MockProvider::from_turns([
            MockTurn::text("model answer"),
            MockTurn::text("model answer"),
        ]));
        env.agent.register_provider(&env.bot_id, mock.clone());

        for text in ["scroll nasıl çalışıyor?", "bunu scroll down yap"] {
            env.agent
                .run_turn(&env.bot_id, text)
                .await
                .expect("the model answers");
        }
        assert!(
            surface.scrolls().is_empty(),
            "not one scroll for a question or a sentence: {:?}",
            surface.scrolls()
        );
        assert_eq!(
            mock.recorded_requests().len(),
            2,
            "each of the two texts was the model's turn"
        );
    }

    /// (e-P0) The gate is on the path: HerŞeyiSor asks, Açık audits silently.
    #[tokio::test]
    async fn the_approval_gate_is_not_bypassed() {
        let (asking, asking_surface) = env_for(
            "fast_ask_all",
            AgentConfig::default(),
            ComputerPermissionLevel::AskAll,
        )
        .await;
        let prompted = Arc::new(AtomicUsize::new(0));
        script_approver(&asking, prompted.clone(), true);
        let mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        asking.agent.register_provider(&asking.bot_id, mock.clone());
        asking
            .agent
            .run_turn(&asking.bot_id, "scroll down")
            .await
            .expect("the approved fast turn completes");
        assert_eq!(
            prompted.load(Ordering::SeqCst),
            1,
            "HerŞeyiSor asked the user before the scroll"
        );
        assert_eq!(asking_surface.scrolls().len(), 1, "then it ran");
        assert!(mock.recorded_requests().is_empty());

        // A click is gated the same way: the approval card comes first.
        let (asking_click, asking_click_surface, _lock) = env_for_elements(
            "fast_ask_all_click",
            AgentConfig::default(),
            ComputerPermissionLevel::AskAll,
            vec![element("s1:0", "Button", "Apply")],
        )
        .await;
        let click_prompted = Arc::new(AtomicUsize::new(0));
        script_approver(&asking_click, click_prompted.clone(), true);
        let click_mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        asking_click
            .agent
            .register_provider(&asking_click.bot_id, click_mock.clone());
        asking_click
            .agent
            .run_turn(&asking_click.bot_id, "click Apply")
            .await
            .expect("the approved click turn completes");
        assert_eq!(
            click_prompted.load(Ordering::SeqCst),
            1,
            "HerŞeyiSor asked before the click"
        );
        assert_eq!(asking_click_surface.clicks().len(), 1, "then it ran");
        assert!(click_mock.recorded_requests().is_empty());

        // A denied command is terminal and never reaches the driver.
        let (denied, denied_surface) = env_for(
            "fast_denied",
            AgentConfig::default(),
            ComputerPermissionLevel::AskAll,
        )
        .await;
        let denied_prompted = Arc::new(AtomicUsize::new(0));
        script_approver(&denied, denied_prompted.clone(), false);
        let denied_mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        denied.agent.register_provider(&denied.bot_id, denied_mock.clone());
        denied
            .agent
            .run_turn(&denied.bot_id, "scroll down")
            .await
            .expect("a denial is an answer, not a turn error");
        assert_eq!(denied_prompted.load(Ordering::SeqCst), 1, "the user was asked");
        assert!(
            denied_surface.scrolls().is_empty(),
            "the driver never saw the denied scroll"
        );
        assert!(
            last_assistant_text(&denied)
                .await
                .starts_with("Scroll down ×1 was not executed:"),
            "the refusal is the answer: {}",
            last_assistant_text(&denied).await
        );
        assert!(denied_mock.recorded_requests().is_empty());

        // Açık asks nothing and still writes the gate's own audit row.
        let (open, open_surface) = env_for(
            "fast_open_mode",
            AgentConfig::default(),
            ComputerPermissionLevel::Open,
        )
        .await;
        let open_prompted = Arc::new(AtomicUsize::new(0));
        script_approver(&open, open_prompted.clone(), true);
        let open_mock = Arc::new(MockProvider::from_turns([MockTurn::text("model answer")]));
        open.agent.register_provider(&open.bot_id, open_mock.clone());
        open.agent
            .run_turn(&open.bot_id, "scroll up 3")
            .await
            .expect("the open-mode turn completes");
        assert_eq!(open_prompted.load(Ordering::SeqCst), 0, "Açık asks nothing");
        assert_eq!(open_surface.scrolls().len(), 1);
        let rows = open
            .agent
            .inner
            .db
            .list_computer_action_audit(Some(&open.bot_id), 50)
            .await
            .expect("audit read");
        assert!(
            rows.iter().any(|row| row.tool_name.ends_with("__scroll")
                && row.reason == "open_mode"),
            "the silent pass is still audited: {rows:?}"
        );
        assert!(open_mock.recorded_requests().is_empty());
    }

    /// The slot is per bot and age-limited; a scroll older than the TTL is not
    /// repeated.
    #[test]
    fn the_slot_recalls_only_a_fresh_scroll_for_the_same_bot() {
        let slot = FastSlot::new();
        let fresh = LastScroll {
            up: true,
            repeats: 4,
            at: Instant::now(),
        };
        slot.remember("bot-a", fresh);
        assert_eq!(slot.recall("bot-a"), Some(fresh));
        assert_eq!(slot.recall("bot-b"), None, "another bot has its own slot");

        let stale = LastScroll {
            up: false,
            repeats: 1,
            at: Instant::now() - (RECALL_TTL + Duration::from_secs(1)),
        };
        slot.remember("bot-c", stale);
        assert_eq!(slot.recall("bot-c"), None, "an old scroll is not repeated");
    }
}
