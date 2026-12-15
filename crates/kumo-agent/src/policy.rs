//! Durable tool-approval policy (`allow always`), approval gating, the
//! approval-status mapping, and the three-mode computer-action gate
//! (HerŞeyiSor / Otomatik / Açık) with its sert-sınıf (hard-class) baseline
//! and durable audit trail.

use super::{AgentError, AgentLoop, AgentResult, TurnContext};
use crate::computer_status;
use kumo_proto::{
    is_browser_read_tool, is_computer_surface_server, is_computer_synthetic_read_tool,
    mask_approval_payload_value, mcp_server_id_from_tool_name, mcp_tool_segment_from_tool_name,
    ApprovalDecision, ApprovalKind, ApprovalStatus, BrowserProfileKind, ComputerPermissionLevel,
    DecideApprovalRequest, EventKind, COMPUTER_TOOL_ALLOWLIST,
};
use kumo_security::{pattern_matches, policy_candidate, ToolPolicyIdentity};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::sync::broadcast;

/// The `// Reading.` prefix length of [`COMPUTER_TOOL_ALLOWLIST`] (Faz C
/// contract §1.7): the first 17 driver names only observe the desktop.
///
/// `kumo-mcp::proxy` derives the same split from the same proto list for its
/// takeover-holder gate. The boundary is pinned here by
/// `reading_section_boundary_matches_the_proto_allowlist`, so a reordered
/// proto list fails loudly instead of silently widening the read exemption.
const COMPUTER_READING_SECTION_LEN: usize = 17;

/// Gate verdict for one MCP tool call under a bot's computer permission mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComputerActionGate {
    /// Not an attributable computer-surface call (general MCP server or a
    /// name the strict parser cannot attribute). The forbidden/allowlist
    /// gate owns unattributable surface-claiming names before this runs;
    /// general servers are never gated here.
    NotComputerSurface,
    /// Run without prompting; the caller writes a durable audit row.
    AutoAllowAudited(GateReason),
    /// A `ComputerAction` approval must be granted first.
    RequireApproval(GateReason),
}

/// Why the gate reached its verdict.
///
/// Every auto-allow and every prompt names its cause: that cause is written
/// to the durable audit row, so neither a silent pass nor a prompt can ever
/// be a guess. The gate tests pin each cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GateReason {
    /// Açık mode: nothing asks, everything is audited.
    OpenMode,
    /// Any mode + a read-only surface tool (proto Reading partition,
    /// `computer-` synthetic read, or the proto browser read partition).
    /// Owner decision: reads never ask, and their silent pass is what the
    /// audit row exists for.
    ReadExempt,
    /// Otomatik + no hard class + an explicit `low` risk claim.
    AutomaticLowRisk,
    /// HerŞeyiSor + a changing tool.
    AskAllAction,
    /// Otomatik + the model claimed `high` (or an unreadable claim).
    AutomaticHighRisk,
    /// Otomatik + no risk claim at all: an undeclared mutation is asked,
    /// never assumed low. Without this, a model that says nothing (or an
    /// injected model that simply omits the argument) would take the
    /// cheapest path through the mode.
    AutomaticUnclaimedRisk,
    /// Otomatik + a tool whose decision depends on *which element* it hits
    /// (`click` family, key presses, batches) + no resolvable target name.
    /// Unproven is asked, never assumed neutral.
    UnresolvedTarget,
    /// Sert sınıf: asks whatever the model claimed, under the asking modes.
    HardClass,
    /// Otomatik + `computer_goal_step`: exempt from the *claim* rule only.
    ///
    /// Its announced schema has no `risk` argument, so a claim-checked verdict
    /// would ask on every call for an argument the model cannot send. The call
    /// is a plan, not an action: every click it fires re-enters this gate as
    /// its own `click` with its own claim, sert-sınıf target and prompt. This
    /// exemption is scoped to that one name (see
    /// [`is_goal_step_claim_exempt`]); no other tool may take it.
    GoalStepDelegated,
}

impl GateReason {
    /// Wire token stored in the durable audit row.
    pub(crate) fn token(self) -> &'static str {
        match self {
            GateReason::OpenMode => "open_mode",
            GateReason::ReadExempt => "read_exempt",
            GateReason::AutomaticLowRisk => "automatic_low_risk",
            GateReason::AskAllAction => "ask_all_action",
            GateReason::AutomaticHighRisk => "automatic_high_risk",
            GateReason::AutomaticUnclaimedRisk => "automatic_unclaimed_risk",
            GateReason::UnresolvedTarget => "unresolved_target",
            GateReason::HardClass => "hard_class",
            GateReason::GoalStepDelegated => "goal_step_delegated",
        }
    }
}

/// The risk a model declared in the tool's own `risk` argument.
///
/// Otomatik mode reads this claim instead of spending an extra model turn on
/// a classification question: the model that already decided to act states
/// how risky the action is in the same tool call — and only an explicit
/// `low` is accepted as that statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeclaredRisk {
    Low,
    High,
    /// No claim at all (`risk` absent, `null`, or the call is not a tool call
    /// with arguments). Otomatik asks: an absent claim is not a claim.
    Missing,
}

impl DeclaredRisk {
    /// Wire token stored in the durable audit row.
    pub(crate) fn token(self) -> &'static str {
        match self {
            DeclaredRisk::Low => "low",
            DeclaredRisk::High => "high",
            DeclaredRisk::Missing => "none",
        }
    }
}

/// Sert sınıf tabanı (owner decision): the classes whose tool names — or
/// whose clicked element names — reach the outside world or change who the
/// bot is.
///
/// These ask under HerŞeyiSor and Otomatik **regardless** of the model's own
/// `risk` claim: a model that claims `low` for a delete/send/pay action is
/// exactly the case this baseline exists for. [GateReason::HardClass] records
/// the verdict and the audit row carries the class token.
///
/// Açık mode still asks nothing (owner decision: that mode is the user saying
/// "do not interrupt me"), but every such action lands in the durable audit
/// row like any other Açık decision.
///
/// Scope: two sources feed the class.
///
/// - **Tool name**: [`hard_class_for_tool`] matches the tool-name segments.
/// - **Clicked target**: a mutation click carries the name of the element it
///   presses, not just its tool name — dispatching a `click` on a "Gönder"
///   button is a send even though the tool is called `click`. The dispatch
///   gate resolves that target (element table for `computer-` drivers,
///   Playwright's own `element` label for `browser_` clones) via
///   `kumo-agent/src/computer_gate.rs` and hands it to
///   [`computer_action_gate_with_target`], which classifies it with
///   [`hard_class_for_element_name`] — the same table, so the two sources
///   cannot drift apart.
///
/// Where this table cannot decide, the gate errs toward asking:
/// [DeclaredRisk::Missing] asks under Otomatik (only an explicit `low`
/// passes silently), an unreadable risk claim is treated as `high`, and a
/// tool whose decision needs an element target asks when that target cannot
/// be resolved. An unresolvable click target adds no class (there is no
/// evidence to classify), and every mode that asked before still asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HardClass {
    Send,
    Delete,
    Pay,
    Share,
    Publish,
    /// A form commit: a `confirm`/`onayla` action finalizes whatever the
    /// screen was collecting, so it leaves the bot's control like a send.
    Confirm,
    IdentityChange,
    Shell,
}

/// Sert sınıf words, matched as whole tool-name segments (`delete_file`,
/// `deleteFile`): a substring match would flag `undeleted` and miss nothing
/// real, but whole segments keep the table readable and false-positive free.
///
/// The Turkish counterparts are here because the *element* side of the
/// baseline classifies what the user-facing UI actually says: a Turkish
/// "Gönder" button is the same send class as an English "Send". The tool-name
/// side reads them too (harmless: no driver tool is named in Turkish).
///
/// A whole-word table alone misses the inflected forms a real UI uses
/// ("Silmek", "Gönderme", "Ödemesi", "deleted", "payment"), so
/// [`stem_matches_class`] adds a second, stem-level pass: see
/// [`first_class_for_words`] for the two-pass order (exact word first, stem
/// only for a word no class claimed exactly).
const SEND_WORDS: &[&str] = &["send", "submit", "email", "forward", "tweet", "dm", "gönder"];
const SEND_PHRASES: &[&[&str]] = &[
    &["send", "message"],
    &["post", "message"],
    &["post", "comment"],
];
const DELETE_WORDS: &[&str] = &[
    "delete",
    "remove",
    "destroy",
    "erase",
    "purge",
    "trash",
    "discard",
    "wipe",
    "unlink",
    "sil",
    "kaldır",
];
const PAY_WORDS: &[&str] = &[
    "pay",
    "payment",
    "purchase",
    "buy",
    "checkout",
    "transfer",
    "refund",
    "subscribe",
    "öde",
    "ödeme",
];
const SHARE_WORDS: &[&str] = &["share", "invite", "collaborator", "paylaş"];
const SHARE_PHRASES: &[&[&str]] = &[&["grant", "access"], &["add", "collaborator"]];
const PUBLISH_WORDS: &[&str] = &[
    "publish", "deploy", "release", "announce", "promote", "broadcast", "yayınla",
];
const CONFIRM_WORDS: &[&str] = &[
    "confirm", "onayla", "evet", "tamam", "devam", "ok", "proceed",
];
const IDENTITY_WORDS: &[&str] = &[
    "login", "logout", "signin", "signup", "register", "password", "credential", "credentials",
    "reauth", "authenticate", "impersonate", "şifre", "parola", "giriş", "çıkış", "oturum",
];
const IDENTITY_PHRASES: &[&[&str]] = &[
    &["sign", "in"],
    &["sign", "up"],
    &["log", "in"],
    &["log", "out"],
    &["switch", "account"],
    &["change", "password"],
    &["link", "account"],
    &["hesap", "değiştir"],
    &["şifre", "değiştir"],
];

/// The platform shell gate ([`AgentLoop::require_shell_exec_approval`]) is
/// mode-scoped: Açık asks nothing (owner decision) and writes the durable
/// audit row instead, HerŞeyiSor and Otomatik keep the prompt. Naming the
/// class here keeps one authoritative table for the audit token, so a shell
/// call is recorded as `shell` in every mode.
const SHELL_WORDS: &[&str] = &["shell"];

impl HardClass {
    /// Detection order: the first matching class wins, so a name that could
    /// read as two classes still yields exactly one audit token.
    const ALL: [HardClass; 8] = [
        HardClass::Send,
        HardClass::Delete,
        HardClass::Pay,
        HardClass::Share,
        HardClass::Publish,
        HardClass::Confirm,
        HardClass::IdentityChange,
        HardClass::Shell,
    ];

    /// Wire token stored in the durable audit row.
    pub(crate) fn token(self) -> &'static str {
        match self {
            HardClass::Send => "send",
            HardClass::Delete => "delete",
            HardClass::Pay => "pay",
            HardClass::Share => "share",
            HardClass::Publish => "publish",
            HardClass::Confirm => "confirm",
            HardClass::IdentityChange => "identity_change",
            HardClass::Shell => "shell",
        }
    }

    /// `(single words, short phrases)` that name this class.
    fn patterns(self) -> (&'static [&'static str], &'static [&'static [&'static str]]) {
        match self {
            HardClass::Send => (SEND_WORDS, SEND_PHRASES),
            HardClass::Delete => (DELETE_WORDS, &[]),
            HardClass::Pay => (PAY_WORDS, &[]),
            HardClass::Share => (SHARE_WORDS, SHARE_PHRASES),
            HardClass::Publish => (PUBLISH_WORDS, &[]),
            HardClass::Confirm => (CONFIRM_WORDS, &[]),
            HardClass::IdentityChange => (IDENTITY_WORDS, IDENTITY_PHRASES),
            HardClass::Shell => (SHELL_WORDS, &[]),
        }
    }
}

/// Comparison key of a tool name: camelCase boundaries split to `_` first, then
/// ASCII-lowercase, and every non-alphanumeric folded to one `_`.
///
/// Mirrors the private `kumo-proto::mcp::forbidden_match_key` contract (that
/// helper is not exported, and `kumo-agent` may not duplicate policy data by
/// copying the proto allowlist names instead): `getScreenSize` and
/// `get_screen_size` must compare equal, because the driver advertises either
/// spelling.
fn tool_match_key(raw: &str) -> String {
    tool_words(raw).join("_")
}

/// [`tool_match_key`] as segments, for the sert-sınıf word and phrase table.
fn tool_words(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    for (idx, &c) in chars.iter().enumerate() {
        let camel_boundary = c.is_ascii_uppercase()
            && idx > 0
            && !current.is_empty()
            && (chars[idx - 1].is_ascii_lowercase()
                || chars[idx - 1].is_ascii_digit()
                || (chars[idx - 1].is_ascii_uppercase()
                    && chars.get(idx + 1).is_some_and(char::is_ascii_lowercase)));
        if camel_boundary {
            words.push(std::mem::take(&mut current));
        }
        if c.is_ascii_alphanumeric() {
            current.push(c.to_ascii_lowercase());
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// The tool-argument key carrying the model's own risk claim.
///
/// It is KumoBot's gate argument, never a driver/MCP argument: `tool_exec`
/// strips it from the arguments it hands a `computer-` surface before
/// dispatch (`computer_gate::driver_dispatch_args`), because a driver with a
/// strict schema may reject an unknown field. The gate, the approval card and
/// the audit row keep seeing the original arguments, so the claim stays
/// readable where it is needed and never leaks into a driver call.
pub(crate) const DECLARED_RISK_ARG: &str = "risk";

/// The risk claim carried by the tool's own `risk` argument.
///
/// Fail-closed on a claim the gate cannot read: anything present that is not
/// the string `low`/`high` is `high`, because a garbled claim is not a
/// low-risk statement. `null` and a missing key are [`DeclaredRisk::Missing`]
/// (no claim) — and Otomatik asks for that too: only an explicit `low`
/// passes silently, so a silent omission cannot be the cheapest path.
pub(crate) fn declared_risk(args: &serde_json::Value) -> DeclaredRisk {
    match args.get(DECLARED_RISK_ARG) {
        None | Some(serde_json::Value::Null) => DeclaredRisk::Missing,
        Some(serde_json::Value::String(claim)) => match claim.trim().to_ascii_lowercase().as_str() {
            "low" => DeclaredRisk::Low,
            "high" => DeclaredRisk::High,
            _ => DeclaredRisk::High,
        },
        Some(_) => DeclaredRisk::High,
    }
}

/// `true` when `needle` appears as consecutive whole name segments of
/// `words` (`switch_account` → `["switch", "account"]`).
///
/// Comparison goes through [`element_word_key`] on the table side too, so a
/// phrase matches in either Turkish `i` spelling (`Hesap değiştir` and
/// `HESAP DEĞİŞTİR` both land on `hesap değiştir`).
fn contains_phrase(words: &[String], needle: &[&str]) -> bool {
    !needle.is_empty()
        && words.len() >= needle.len()
        && words.windows(needle.len()).any(|window| {
            window
                .iter()
                .zip(needle.iter())
                .all(|(word, table)| word == &element_word_key(table))
        })
}

/// The sert-sınıf class a tool name alone proves, if any.
///
/// Input may be an exposed MCP name (`mcp__<server>__<tool>`) or a builtin
/// tool name (`shell_exec`); the tool segment is used when the name carries
/// one. Element-level classes (what a `click` is about to do) come from
/// [`hard_class_for_element_name`].
pub(crate) fn hard_class_for_tool(tool_name: &str) -> Option<HardClass> {
    let raw = mcp_tool_segment_from_tool_name(tool_name).unwrap_or(tool_name);
    let words = tool_words(raw);
    first_class_for_words(&words)
}

/// The sert-sınıf class a clicked element's own name proves, if any
/// (`Gönder`, `Sil`, `Delete`, `Pay now`, `Onayla`).
///
/// Element names are user-facing prose, not identifiers: they carry Turkish
/// letters and spaces, so they are split on any non-alphanumeric boundary
/// with Unicode-aware lowercasing (`Gönder` → `gönder`) instead of the
/// ASCII/camelCase identifier rule [`tool_words`] uses. The class table is
/// the same one the tool names use, so the two sources cannot disagree.
///
/// Only used to *escalate*: a class here asks where the tool name alone
/// would have passed, never the other way around. An empty or unreadable
/// name returns `None`, and the caller keeps every decision it would have
/// made without this evidence (an unresolved target is a missing signal, not
/// a permission).
pub(crate) fn hard_class_for_element_name(name: &str) -> Option<HardClass> {
    let words = element_words(name);
    first_class_for_words(&words)
}

/// Splits a user-facing element name into normalized lowercase words on every
/// non-alphanumeric boundary (`Gönder ve Kapat` → `["gönder", "ve",
/// "kapat"]`).
///
/// The normalization is deliberately not plain `str::to_lowercase`, because
/// Turkish casing is not round-trippable:
///
/// - **Dotted capital `İ`**: Rust's Unicode lowercase expands it into `i` +
///   COMBINING DOT ABOVE (U+0307), so `SİL` would fold to `si̇l` and never
///   match the table's `sil` — the loudest Turkish delete label would
///   silently pass the sert-sınıf baseline. The combining dot is dropped.
/// - **Dotless `ı` / capital `I`**: `YAYINLA` and `Yayınla` are the same
///   label, so `ı`, `İ` and `I` all fold onto `i` (the table side is folded
///   the same way through [`element_word_key`], so `yayınla` and `yayinla`
///   compare equal).
fn element_words(raw: &str) -> Vec<String> {
    raw.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(element_word_key)
        .collect()
}

/// One normalized word (see [`element_words`]): the Turkish dotted/dotless
/// `i` family folds onto `i`, the combining dot is dropped, everything else
/// is lowercased.
fn element_word_key(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        // Turkish dotted/dotless `i` family -> the ASCII core letter the
        // table is written in. `I`/`ı` are the same letter as `i` for our
        // labels (`YAYINLA` == `Yayınla`); `İ` additionally needs its
        // combining dot suppressed so `SİL` == `sil`.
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

/// First [`HardClass`] whose word or phrase table matches `words`.
///
/// Two passes, so the added stem matching can never overwrite a class an
/// exact word already named:
///
/// 1. the exact word/phrase table ([`HardClass::patterns`]) across every
///    class, first match wins by [`HardClass::ALL`] order (`Paylaş` is Share
///    even though it starts with `pay`);
/// 2. only when nothing matched exactly, [`stem_matches_class`] covers the
///    inflected forms a real UI shows (`Silmek`, `Gönderme`, `Ödemesi`,
///    `deleted`, `payment`).
fn first_class_for_words(words: &[String]) -> Option<HardClass> {
    if words.is_empty() {
        return None;
    }
    HardClass::ALL
        .into_iter()
        .find(|class| {
            let (single, phrases) = class.patterns();
            words
                .iter()
                .any(|word| single.iter().any(|table| word == &element_word_key(table)))
                || phrases
                    .iter()
                    .any(|phrase| contains_phrase(words, phrase))
        })
        .or_else(|| {
            HardClass::ALL
                .into_iter()
                .find(|class| words.iter().any(|word| stem_matches_class(*class, word)))
        })
}

/// Whether `word` is an inflected form of a class's verb/noun root.
///
/// Stems are the roots whose table entry is a bare imperative/noun (`sil`,
/// `gönder`, `submit`, `delete`, `pay`, `ödeme`): a UI says `Silmek`,
/// `Gönderme`, `Ödemesi`, `deleted` or `payment`, and a whole-word table would
/// miss every one of them. They are written in the folded alphabet
/// [`element_word_key`] produces — the Turkish `i` family (`ı`/`İ`/`I`) is
/// `i`, every other letter keeps its own diacritic — so `KALDIRMAK` and
/// `kaldırmak` both match `kaldir`. `Pay`'s short stem is guarded against
/// `paylaş…` (Share), which the exact pass claims first anyway.
fn stem_matches_class(class: HardClass, word: &str) -> bool {
    match class {
        HardClass::Send => {
            word.starts_with("gönder") || word.starts_with("submit") || word.starts_with("send")
        }
        HardClass::Delete => {
            word.starts_with("sil") || word.starts_with("delet") || word.starts_with("kaldir")
        }
        HardClass::Pay => {
            (word.starts_with("pay") && !word.starts_with("paylaş"))
                || word.starts_with("ödeme")
                || word.starts_with("öden")
        }
        HardClass::Share => word.starts_with("paylaş"),
        HardClass::Publish => word.starts_with("yayinla") || word.starts_with("publish"),
        HardClass::Confirm => word.starts_with("onayla") || word.starts_with("confirm"),
        HardClass::IdentityChange => word.starts_with("şifre") || word.starts_with("parola"),
        HardClass::Shell => word.starts_with("shell"),
    }
}

/// Whether the exposed call only reads the computer surface.
///
/// Three proto sources decide it, never a name list invented here, and the
/// server the call is attributed to decides *which* of them may speak:
///
/// - [`is_computer_synthetic_read_tool`] for the KumoBot synthetics
///   (`wait_for_change`, `wait_for_window`, `list_screens`) — these are
///   served by the `computer-` middleware/relay only, so the exemption is
///   scoped to a `computer-` server. A `browser-` or general server that
///   merely publishes the same name gets no exemption from it;
/// - the `// Reading.` prefix of [`COMPUTER_TOOL_ALLOWLIST`] for `computer-`
///   driver tools;
/// - [`is_browser_read_tool`] for `browser-` (Playwright clone) tools — the
///   driver allowlist cannot carry them, so the browser surface has its own
///   read partition (`browser_snapshot`, `browser_take_screenshot`, ...).
///
/// A `browser-` tool outside that partition changes page or session state
/// (`browser_click`, `browser_navigate`, `browser_type`) and asks under
/// HerŞeyiSor. An unattributable name reads as "not proven", which is the
/// asking side.
pub(crate) fn is_computer_read_tool(server_id: &str, tool_name: &str) -> bool {
    let Some(raw_tool) = mcp_tool_segment_from_tool_name(tool_name) else {
        return false;
    };
    if server_id.starts_with("browser-") {
        return is_browser_read_tool(raw_tool);
    }
    if !server_id.starts_with("computer-") {
        return false;
    }
    if is_computer_synthetic_read_tool(raw_tool) {
        return true;
    }
    let key = tool_match_key(raw_tool);
    COMPUTER_TOOL_ALLOWLIST[..COMPUTER_READING_SECTION_LEN]
        .iter()
        .any(|allowed| tool_match_key(allowed) == key)
}

/// The [`ComputerActionGate`] verdict for `tool_name` (an exposed MCP name,
/// `mcp__<server_id>__<tool>`) at `level`, reading the model's own `risk`
/// claim from `args`.
///
/// This is the tool-name-only verdict (`target_name = None`), kept as the
/// test seam and the documented pure entry point: production dispatch always
/// goes through [`computer_action_gate_with_target`], because a click also
/// carries the name of the element it presses and an unresolved target is
/// itself evidence. The two are the same gate — this one is
/// `computer_action_gate_with_target(level, tool, args, None)`.
///
/// Modes (owner decision):
///
/// - Reads are exempt in **every** mode: [`is_computer_read_tool`] (the
///   proto Reading partition, the `computer-` synthetics and the browser
///   read partition) auto-allows with an audit row (`read_exempt`) before
///   the mode gate, the sert-sınıf baseline or the risk claim is consulted.
///   A read's schema carries no `risk` argument, so nothing else could
///   decide it without asking on every observation.
/// - [`ComputerPermissionLevel::Open`] (Açık): nothing asks. Every mutating
///   call is auto-allowed with an audit row (`open_mode`).
/// - [`ComputerPermissionLevel::AskAll`] (HerŞeyiSor): every mutating call
///   asks (`ask_all_action`), and a sert-sınıf name asks as `hard_class`.
/// - [`ComputerPermissionLevel::Automatic`] (Otomatik): only an explicit
///   `low` claim passes with an audit row. `high` and an unreadable claim
///   ask (`automatic_high_risk`), **a missing claim asks**
///   (`automatic_unclaimed_risk`: absence is not a low-risk statement), a
///   sert-sınıf name asks whatever was claimed (`hard_class`), and a tool
///   whose decision needs an element target asks when no target name could
///   be resolved (`unresolved_target`).
///
/// General-purpose servers and unattributable names are
/// [`ComputerActionGate::NotComputerSurface`]: the forbidden/allowlist gate
/// owns those before this one runs.
#[cfg(test)]
pub(crate) fn computer_action_gate(
    level: ComputerPermissionLevel,
    tool_name: &str,
    args: &serde_json::Value,
) -> ComputerGateVerdict {
    computer_action_gate_with_target(level, tool_name, args, None)
}

/// The driver tools whose decision depends on *which element* they hit: the
/// click family (the whole effect is "press that element"), key presses
/// (Enter on a focused form is a submit) and batches (a sequence of the
/// above). Their target name is the second sert-sınıf source, and it is also
/// the reason their verdict can fail closed: an unproven target is asked,
/// never assumed neutral.
///
/// Form-write tools (`type_text`, `set_value`) stay out by construction — the
/// click family's argument, one level up: typing into a field labelled "Send"
/// is not a send.
fn requires_resolved_target(raw_tool: &str) -> bool {
    matches!(
        tool_match_key(raw_tool).as_str(),
        "click" | "double_click" | "right_click" | "browser_click" | "press_key" | "hotkey"
            | "batch_actions"
    )
}

/// Whether this exposed name is the claim-exempt `computer_goal_step` synthetic.
///
/// The goal call is a **plan**: its announced schema carries `goal` and
/// `max_steps`, never `risk`, so an Otomatik verdict that demanded a claim
/// would ask on every call for an argument the model cannot send. Every click
/// it fires is a separate `click` through this same gate, with its own sert
/// sınıf target, its own claim (or its own prompt) and its own audit row —
/// which is where the risk is actually declared.
///
/// Scoped hard: the `computer-` surface owns the synthetic, so a general or
/// `browser-` server (or a plugin tool) that merely publishes the same name
/// gets no exemption from it. No other tool name may take this path.
fn is_goal_step_claim_exempt(server_id: &str, tool_name: &str) -> bool {
    server_id.starts_with("computer-")
        && mcp_tool_segment_from_tool_name(tool_name) == Some(crate::goal_step::GOAL_STEP_TOOL)
}

/// [`computer_action_gate`] plus the name of the element a mutation click
/// targets, when the dispatch gate could resolve one.
///
/// The clicked target is the second sert-sınıf source: a `click` on a
/// "Gönder"/"Delete"/"Öde" element is that class even though the tool name is
/// only `click`, so Otomatik must ask for it whatever the model claimed. A
/// class from either source yields the same verdict (`hard_class`); the tool
/// name wins when both match, so the audit row still names exactly one class.
///
/// `None` is *not* "no evidence, nothing changes" for a tool that needs a
/// target ([`requires_resolved_target`]): under Otomatik an unresolved target
/// asks (`unresolved_target`), because a click/press/batch whose target the
/// gate cannot name could be the delete it must not wave through. For every
/// other tool and every other mode, `None` adds no evidence and leaves the
/// prior decision intact — an unknown target never *widens* an exemption.
pub(crate) fn computer_action_gate_with_target(
    level: ComputerPermissionLevel,
    tool_name: &str,
    args: &serde_json::Value,
    target_name: Option<&str>,
) -> ComputerGateVerdict {
    let risk = declared_risk(args);
    let hard_class = hard_class_for_tool(tool_name)
        .or_else(|| target_name.and_then(hard_class_for_element_name));
    let verdict = |gate: ComputerActionGate| ComputerGateVerdict {
        gate,
        risk,
        hard_class,
    };
    let Some(server_id) = mcp_server_id_from_tool_name(tool_name) else {
        return verdict(ComputerActionGate::NotComputerSurface);
    };
    if !is_computer_surface_server(server_id) {
        return verdict(ComputerActionGate::NotComputerSurface);
    }
    let target_required = mcp_tool_segment_from_tool_name(tool_name)
        .is_some_and(requires_resolved_target);
    // Decision order (owner decision, and the only order that keeps the bot
    // usable): surface attribution, then the read exemption, then the mode
    // gate, then the sert-sınıf baseline, then the model's claim.
    //
    // Reads are exempt in EVERY mode — Açık, HerŞeyiSor and Otomatik alike
    // ([`is_computer_read_tool`]: the 17-name `// Reading.` driver
    // partition, the `computer-` synthetics and the `browser-` read
    // partition). They carry no `risk` argument in their schema (only
    // mutating tools publish it), so reading a claim off them can only
    // produce "no claim" — and letting a missing claim ask would stop the
    // bot on every screen observation. A read's silent pass is still
    // audited (`read_exempt`), which is the whole point of the mode
    // contract.
    //
    // The reading partitions are closed proto lists of neutral names, so the
    // read exemption cannot swallow a sert-sınıf name, and a read carries no
    // click target to classify: nothing below loses evidence here.
    let gate = if is_computer_read_tool(server_id, tool_name) {
        ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt)
    } else {
        match level {
            ComputerPermissionLevel::Open => {
                ComputerActionGate::AutoAllowAudited(GateReason::OpenMode)
            }
            ComputerPermissionLevel::AskAll => {
                if hard_class.is_some() {
                    ComputerActionGate::RequireApproval(GateReason::HardClass)
                } else {
                    ComputerActionGate::RequireApproval(GateReason::AskAllAction)
                }
            }
            ComputerPermissionLevel::Automatic => {
                if hard_class.is_some() {
                    ComputerActionGate::RequireApproval(GateReason::HardClass)
                } else if is_goal_step_claim_exempt(server_id, tool_name) {
                    // Claim-exempt by schema, not by trust: the plan carries
                    // no `risk` argument, and every click it fires is gated on
                    // its own (`GateReason::GoalStepDelegated`).
                    ComputerActionGate::AutoAllowAudited(GateReason::GoalStepDelegated)
                } else if target_required && target_name.is_none() {
                    // Fail-closed: the tool's effect is "press whatever this
                    // token/label points at", and the gate could not read it.
                    ComputerActionGate::RequireApproval(GateReason::UnresolvedTarget)
                } else {
                    match risk {
                        DeclaredRisk::Low => {
                            ComputerActionGate::AutoAllowAudited(GateReason::AutomaticLowRisk)
                        }
                        DeclaredRisk::Missing => {
                            ComputerActionGate::RequireApproval(GateReason::AutomaticUnclaimedRisk)
                        }
                        DeclaredRisk::High => {
                            ComputerActionGate::RequireApproval(GateReason::AutomaticHighRisk)
                        }
                    }
                }
            }
        }
    };
    verdict(gate)
}

/// One gate verdict plus the evidence it was reached from; the audit row and
/// the tests read the same struct, so an auto-allow always carries its cause,
/// its risk claim and its sert-sınıf class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ComputerGateVerdict {
    pub(crate) gate: ComputerActionGate,
    pub(crate) risk: DeclaredRisk,
    pub(crate) hard_class: Option<HardClass>,
}

impl ComputerGateVerdict {
    /// The cause of the verdict, when it is a real verdict for a surface call.
    ///
    /// Test-only accessor: the audit row takes the cause from the gate arm
    /// that produced it ([`AgentLoop::record_computer_audit`] takes a
    /// [`GateReason`]), so there is no "unknown cause" fallback to get wrong.
    #[cfg(test)]
    fn reason(self) -> Option<GateReason> {
        match self.gate {
            ComputerActionGate::NotComputerSurface => None,
            ComputerActionGate::AutoAllowAudited(reason)
            | ComputerActionGate::RequireApproval(reason) => Some(reason),
        }
    }
}

/// The persisted `ComputerAction` payload copy with every sensitive
/// argument value masked, recursively through nested objects and arrays.
///
/// The approval row is durable and broadcast to clients, and it is
/// written BEFORE the computer gate's form rule runs — so without this
/// mask, a value the form gate would refuse anyway (e.g. a password
/// typed into a sensitive field) is still stored verbatim from the
/// model's arguments. Only the payload copy is masked; the caller
/// keeps the original arguments for dispatch. The mask itself and its
/// key sets are the shared `kumo-proto` SEC-MASK rule
/// ([`mask_approval_payload_value`]); this wrapper keeps the native
/// call-site name.
fn mask_computer_action_arguments(args: &serde_json::Value) -> serde_json::Value {
    mask_approval_payload_value(args)
}

/// Profile-kind token shared by the durable audit row and the `tracing`
/// decision line, so a Real-profile decision stays distinguishable from an
/// Isolated one in both records.
fn profile_kind_token(profile: BrowserProfileKind) -> &'static str {
    match profile {
        BrowserProfileKind::Real => "real",
        BrowserProfileKind::Isolated => "isolated",
    }
}

/// Model-visible one-liner when the durable audit row cannot be written.
///
/// The decision is denied rather than run unrecorded: an audit trail with
/// holes is worse than a refused action, and the text says which it was.
fn audit_unavailable_denial(error: &str) -> String {
    format!("computer action denied: the audit record could not be written ({error})")
}

impl AgentLoop {
    /// Records a durable "allow always" policy so the same action stops prompting.
    pub async fn set_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
        scope: &str,
        pattern: Option<&str>,
    ) -> AgentResult<()> {
        self.inner
            .db
            .upsert_tool_policy(bot_id, tool_name, scope, pattern)
            .await?;
        Ok(())
    }

    /// True when a stored policy already permits this action, so no prompt is needed.
    ///
    /// The candidate comes from the same kind-gated derivation the gate uses
    /// when it proposes a grant ([`ToolPolicyIdentity::from_gated_args_in_workspace`]),
    /// so a recorded pattern is exactly the predicate evaluated here.
    async fn tool_policy_allows(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        candidate: &str,
    ) -> bool {
        let policy = match self
            .inner
            .db
            .find_tool_policy(Some(&ctx.bot.id), tool_name)
            .await
        {
            Ok(Some(p)) => p,
            _ => return false,
        };
        pattern_matches(tool_name, policy.pattern.as_deref(), candidate)
    }

    /// The shell gate for one `shell_exec` call (`ApprovalKind::ShellExec`).
    ///
    /// Mode-scoped by owner decision, exactly like the computer-surface gate:
    ///
    /// - **Açık** (`Open`): the user has said "do not interrupt me", so the
    ///   command runs without a prompt — and one durable audit row
    ///   (`decision=auto_allow`, `reason=open_mode`, `hard_class=shell`)
    ///   records it, because a silent shell run is still an outside-world
    ///   action and "Açık ran it" must be provable afterwards. If the row
    ///   cannot be written the command is denied instead of running
    ///   unrecorded (same fail-closed rule as the computer gate).
    /// - **HerŞeyiSor / Otomatik**: unchanged — the sert-sınıf shell gate asks
    ///   through [`Self::require_tool_approval`], so the durable-grant
    ///   identity, the stored-policy consult and the wait deadline behave
    ///   exactly as before.
    ///
    /// The audit row is the shared computer-action table (the shipped store
    /// contract): `server_id` stays empty for this builtin gate (`tool_name`
    /// is `shell_exec`, `hard_class` is `shell`, so the row is still fully
    /// self-describing).
    pub(crate) async fn require_shell_exec_approval(
        &self,
        ctx: &TurnContext,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        self.require_shell_action_approval(ctx, "shell_exec", summary, args)
            .await
    }

    /// The mode-scoped gate for one `shell_job` call (background job
    /// status/kill).
    ///
    /// `shell_job` never starts a command, but `action: "kill"` ends a
    /// running process — an outside-world change like any other shell call
    /// — so it is gated exactly like `shell_exec`: Açık runs it and writes
    /// the durable audit row (`hard_class=shell`, `tool_name=shell_job`),
    /// HerŞeyiSor and Otomatik ask through the approval gate. The audit row
    /// is the point: before this gate existed the tool was both unprompted
    /// and unrecorded.
    ///
    /// The identity derived in [`Self::require_tool_approval`] is `None`
    /// for `shell_job` (`ShellExec` reads a `command` the job call does not
    /// carry), so a stored shell policy can never skip this prompt.
    pub(crate) async fn require_shell_job_audit(
        &self,
        ctx: &TurnContext,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        self.require_shell_action_approval(ctx, "shell_job", summary, args)
            .await
    }

    /// Shared body of the two shell gates ([`Self::require_shell_exec_approval`],
    /// [`Self::require_shell_job_audit`]): Açık = run + one durable audit row
    /// (fail-closed if the row cannot be written), every asking mode = the
    /// ordinary `ShellExec` approval.
    async fn require_shell_action_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &'static str,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        if ctx.bot.computer.permission_level != ComputerPermissionLevel::Open {
            return self
                .require_tool_approval(ctx, tool_name, ApprovalKind::ShellExec, summary, args)
                .await;
        }
        let verdict = ComputerGateVerdict {
            gate: ComputerActionGate::AutoAllowAudited(GateReason::OpenMode),
            risk: DeclaredRisk::Missing,
            hard_class: Some(HardClass::Shell),
        };
        // The `tracing` line keeps the live decision visible; the durable row
        // is what survives the process (an empty `server_id` marks a builtin
        // gate, per the store's field contract).
        tracing::info!(
            bot_id = %ctx.bot.id,
            server_id = "",
            tool_name,
            permission_level = %computer_status::permission_str(ctx.bot.computer.permission_level),
            decision = "auto_allow",
            reason = GateReason::OpenMode.token(),
            risk = verdict.risk.token(),
            hard_class = HardClass::Shell.token(),
            profile_kind = profile_kind_token(ctx.bot.computer.browser_profile),
            "shell command auto-allowed without a prompt (Açık mode, audit)"
        );
        match self
            .record_computer_audit(
                ctx,
                "",
                tool_name,
                &verdict,
                GateReason::OpenMode,
                "auto_allow",
            )
            .await
        {
            Ok(()) => Ok(Ok(())),
            Err(error) => Ok(Err(audit_unavailable_denial(&error))),
        }
    }

    /// Wraps an approval-gated tool: reuses a stored policy, otherwise prompts.
    ///
    /// `tool_name` is the dispatcher's own name for the tool (trusted), never
    /// a payload field. The durable-grant identity is derived here, at the
    /// gate, from the validated `args`, the approval kind and the workspace
    /// root; it travels with the request so the server can record it without
    /// ever parsing the payload for a tool name.
    pub(crate) async fn require_tool_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        self.require_tool_approval_core(ctx, tool_name, kind, summary, args, false)
            .await
    }

    /// Same gate, but no stored `allow always` grant may short-circuit it: the
    /// prompt is raised every time.
    ///
    /// Used when the model's own arguments carry a gate-override flag
    /// (`allow_test_weakening` / `allow_protected_write` on `fs_edit` and
    /// `fs_write`). A durable grant for a path is a permission to write that
    /// file; it is never a permission to switch off the test-weakening gate or
    /// the operator-managed `.kumo/` protection. Without this variant the
    /// model could set the flag itself and, on a path it already holds a grant
    /// for, weaken tests or write into `.kumo/` with no human in the loop.
    ///
    /// The identity still travels to the gate, so a human "allow always" click
    /// on a flagged prompt records the path grant for the ordinary,
    /// flag-free calls that follow.
    pub(crate) async fn require_tool_approval_without_grant(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        self.require_tool_approval_core(ctx, tool_name, kind, summary, args, true)
            .await
    }

    /// `force_prompt` skips the durable-grant lookup entirely; every other
    /// step (identity derivation, prompt, wait, denial text) is shared.
    async fn require_tool_approval_core(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        kind: ApprovalKind,
        summary: String,
        args: serde_json::Value,
        force_prompt: bool,
    ) -> AgentResult<Result<(), String>> {
        let identity = ToolPolicyIdentity::from_gated_args_in_workspace(
            tool_name,
            kind,
            Some(self.inner.workspace_root.as_path()),
            &args,
        );
        if !force_prompt {
            match &identity {
                Some(id) => {
                    if self
                        .tool_policy_allows(ctx, id.tool_name(), id.candidate())
                        .await
                    {
                        return Ok(Ok(()));
                    }
                }
                // Shell and file identities are fail-closed: when the gate
                // cannot build one (blank/escaping argument, NUL byte), no
                // durable grant may apply. Kinds without a kind-native
                // identity (model switches, plugin permissions) still consult
                // manually managed policies by the historical candidate.
                None if !matches!(
                    kind,
                    ApprovalKind::ShellExec | ApprovalKind::FsWrite | ApprovalKind::ComputerAction
                ) && self
                    .tool_policy_allows(ctx, tool_name, policy_candidate(&args))
                    .await =>
                {
                    return Ok(Ok(()));
                }
                None => {}
            }
        }
        self.await_tool_approval(ctx, kind, summary, args, identity.as_ref())
            .await
    }

    /// The name of the element a mutation click targets, when one can be
    /// resolved — the second sert-sınıf source (see
    /// [`computer_action_gate_with_target`]).
    ///
    /// Two shapes exist on the computer surface:
    ///
    /// - a `computer-` driver call carries an `element_token`, so the name
    ///   comes from the last observation's element table through the gate's
    ///   own resolver (`computer_gate::mutation_target_element_name`);
    /// - a `browser-` (Playwright clone) call carries Playwright's own
    ///   human-readable `element` label, which is the model's description of
    ///   the same target.
    ///
    /// Either way this is evidence the gate cannot invent: it either adds a
    /// sert-sınıf class, or leaves the call at the tool-name-only verdict —
    /// and under Otomatik a `None` for a target-carrying tool is itself
    /// evidence (the target could not be proven, so the gate asks: see
    /// [`computer_action_gate_with_target`]).
    fn mutation_target_element_name(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        args: &serde_json::Value,
    ) -> Option<String> {
        let server_id = mcp_server_id_from_tool_name(tool_name)?;
        if !is_computer_surface_server(server_id) {
            return None;
        }
        let raw_tool = mcp_tool_segment_from_tool_name(tool_name)?;
        let control = self.computer_control();
        super::computer_gate::mutation_target_element_name(
            server_id,
            raw_tool,
            args,
            control.as_deref(),
            &ctx.bot_id,
        )
    }

    /// The computer-action gate for one exposed MCP tool call.
    ///
    /// General-purpose servers and unattributable names pass through untouched
    /// (their earlier forbidden/allowlist gate owns them). For a
    /// computer-surface call the verdict comes from
    /// [`computer_action_gate_with_target`]:
    ///
    /// - **Açık** (`Open`): nothing asks. The call runs and one durable audit
    ///   row records the decision and the reason (`open_mode`).
    /// - **Reads, in every mode**: the proto Reading partition, a synthetic
    ///   read on a `computer-` server, or a `browser-` tool from the proto
    ///   browser read partition passes with an audit row (`read_exempt`)
    ///   before the mode, the class or the model's claim is consulted — a
    ///   read publishes no `risk` argument, so nothing else could decide it
    ///   without prompting on every observation.
    /// - **HerŞeyiSor** (`AskAll`): any mutating call asks
    ///   (`ask_all_action`), and a sert-sınıf name asks as `hard_class`.
    /// - **Otomatik** (`Automatic`): only an explicit `risk: "low"` claim
    ///   passes with an audit row (`automatic_low_risk`); `high` and an
    ///   unreadable claim ask (`automatic_high_risk`), **no claim asks**
    ///   (`automatic_unclaimed_risk`), a sert-sınıf name asks whatever was
    ///   claimed (`hard_class`), and a target-carrying tool whose target could
    ///   not be resolved asks (`unresolved_target`). No extra model turn is
    ///   spent on the classification: the acting call carries it.
    ///
    /// The sert-sınıf evidence has two sources and this method resolves both:
    /// the tool name ([`hard_class_for_tool`]) and, for a mutation click, the
    /// name of the element being pressed — read from the last observation's
    /// element table for `computer-` drivers, or from Playwright's own
    /// `element` label for `browser-` clones (see
    /// [`Self::mutation_target_element_name`]). A click on a "Gönder"/"Sil"
    /// element therefore asks at Otomatik even when the model claimed `low`,
    /// and an unresolvable target asks there instead of passing silently.
    ///
    /// A denial or expiry comes back as the single-line rejection text from
    /// [`map_approval_status`] and the caller must not dispatch the call.
    ///
    /// Every verdict is written to the durable audit table (`decision` is
    /// `auto_allow`, `asked_approved`, `asked_denied` or `ask_interrupted`) —
    /// the audit row is a precondition of the action, not a side effect: if it
    /// cannot be written the call is denied instead of running unrecorded.
    /// The cause written in the row is the gate arm's own [`GateReason`], so
    /// an recorded decision can never claim "no reason".
    ///
    /// A turn error (cancellation, an approval-store failure) is never folded
    /// into an ordinary denial: [`AgentError`] travels up unchanged even when
    /// the audit row itself could not be written, because a cancelled turn is
    /// not the same outcome as a refused action.
    ///
    /// `ComputerAction` stays a hard no-grant class: the identity derived in
    /// [`Self::require_tool_approval`] is always `None` for this kind and
    /// stored policies are never consulted, so an "always" decision can never
    /// skip a later prompt (the server handler enforces the same rule a second
    /// time).
    ///
    /// The wait itself obeys the bot's `approval_timeout_secs` (O4):
    /// `None` (the default) waits until the user decides; a finite
    /// value auto-denies on expiry (see [`approval_wait_deadline`]).
    pub(crate) async fn require_computer_action_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        args: serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        let level = ctx.bot.computer.permission_level;
        let server_id = mcp_server_id_from_tool_name(tool_name);
        // The resolved target is the second sert-sınıf source; `None` also
        // tells the gate that a target-carrying tool could not be proven, so
        // the same call reaches the gate either way.
        let target_name = self.mutation_target_element_name(ctx, tool_name, &args);
        let verdict =
            computer_action_gate_with_target(level, tool_name, &args, target_name.as_deref());
        match verdict.gate {
            ComputerActionGate::NotComputerSurface => Ok(Ok(())),
            ComputerActionGate::AutoAllowAudited(reason) => {
                let server_id = server_id.unwrap_or_default();
                // The `tracing` line keeps the live decision visible; the
                // durable row below is what survives the process.
                tracing::info!(
                    bot_id = %ctx.bot.id,
                    server_id,
                    tool_name,
                    permission_level = %computer_status::permission_str(level),
                    decision = "auto_allow",
                    reason = reason.token(),
                    risk = verdict.risk.token(),
                    hard_class = verdict.hard_class.map(HardClass::token).unwrap_or_default(),
                    profile_kind = profile_kind_token(ctx.bot.computer.browser_profile),
                    "computer action auto-allowed without a prompt (audit)"
                );
                match self
                    .record_computer_audit(ctx, server_id, tool_name, &verdict, reason, "auto_allow")
                    .await
                {
                    Ok(()) => Ok(Ok(())),
                    // Fail-closed: an unrecorded silent decision is denied
                    // rather than run, so "Açık/Otomatik did it without asking
                    // me" always has a stored row behind it.
                    Err(error) => Ok(Err(audit_unavailable_denial(&error))),
                }
            }
            ComputerActionGate::RequireApproval(reason) => {
                // `server_id` is `Some` here by construction of the verdict.
                let server_id = server_id.unwrap_or_default();
                // F2: the payload is persisted on the durable approval row
                // and broadcast, before the form gate ever runs — sensitive
                // argument values are masked here so the stored row never
                // carries raw model-typed text (the keys stay visible;
                // values and their lengths do not — the mask is one fixed
                // text for every sensitive value). The evidence that forced
                // this prompt (`risk`, `hard_class`, `reason`) rides along so
                // the card states why it is asking.
                let payload = serde_json::json!({
                    "tool": tool_name,
                    "server": server_id,
                    "risk": verdict.risk.token(),
                    "hard_class": verdict.hard_class.map(HardClass::token),
                    "reason": reason.token(),
                    "arguments": mask_computer_action_arguments(&args),
                });
                let outcome = self
                    .require_tool_approval(
                        ctx,
                        tool_name,
                        ApprovalKind::ComputerAction,
                        format!(
                            "Computer action '{tool_name}' on computer-surface server '{server_id}'"
                        ),
                        payload,
                    )
                    .await;
                let decision = match &outcome {
                    Ok(Ok(())) => "asked_approved",
                    Ok(Err(_denial)) => "asked_denied",
                    // Cancellation is an agent error: the action never ran,
                    // and the row says the ask was interrupted.
                    Err(_error) => "ask_interrupted",
                };
                match self
                    .record_computer_audit(ctx, server_id, tool_name, &verdict, reason, decision)
                    .await
                {
                    Ok(()) => outcome,
                    // The row could not be written. An ordinary ask that was
                    // approved/denied is fail-closed into a denial; a turn
                    // error stays a turn error, because cancellation is not
                    // "the user said no".
                    Err(error) => match outcome {
                        Err(agent_error) => {
                            tracing::error!(
                                bot_id = %ctx.bot.id,
                                tool_name,
                                reason = reason.token(),
                                error,
                                "audit row unwritable for an interrupted computer action"
                            );
                            Err(agent_error)
                        }
                        _ => Ok(Err(audit_unavailable_denial(&error))),
                    },
                }
            }
        }
    }

    /// Writes one durable computer-action audit row; `Err` is the store's
    /// error text, never swallowed.
    ///
    /// `reason` is the [`GateReason`] of the arm that decided, passed in
    /// rather than re-derived from the verdict: every audited verdict has a
    /// real cause by construction, so a defaulted token like
    /// `not_computer_surface` would be unreachable text pretending to be a
    /// decision.
    async fn record_computer_audit(
        &self,
        ctx: &TurnContext,
        server_id: &str,
        tool_name: &str,
        verdict: &ComputerGateVerdict,
        reason: GateReason,
        decision: &str,
    ) -> Result<(), String> {
        let audit = kumo_store::NewComputerActionAudit {
            bot_id: ctx.bot.id.clone(),
            turn_id: ctx.turn_id.clone(),
            server_id: server_id.to_string(),
            tool_name: tool_name.to_string(),
            permission_level: computer_status::permission_str(ctx.bot.computer.permission_level)
                .to_string(),
            decision: decision.to_string(),
            reason: reason.token().to_string(),
            risk: verdict.risk.token().to_string(),
            hard_class: verdict.hard_class.map(|class| class.token().to_string()),
            profile_kind: profile_kind_token(ctx.bot.computer.browser_profile).to_string(),
        };
        self.inner
            .db
            .insert_computer_action_audit(&audit)
            .await
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    async fn await_tool_approval(
        &self,
        ctx: &TurnContext,
        kind: ApprovalKind,
        summary: String,
        payload: serde_json::Value,
        policy: Option<&ToolPolicyIdentity>,
    ) -> AgentResult<Result<(), String>> {
        // Subscribe BEFORE requesting approval so no resolution broadcast can be missed.
        let mut rx = self.inner.event_tx.subscribe();
        let apr = self
            .inner
            .approval_gate
            .request_tool_approval(Some(ctx.bot.id.clone()), kind, summary, payload, policy)
            .await?;

        // Check immediately in case an external handler resolved synchronously.
        if let Some(existing) = self.inner.approval_gate.get(&apr.id).await? {
            if existing.status != ApprovalStatus::Pending {
                return Ok(map_approval_status(existing.status, &apr.id));
            }
        }

        // Wait deadline (O4): a `ComputerAction` prompt obeys the bot's
        // own `approval_timeout_secs` from this turn's config snapshot
        // (`ctx.bot` is frozen at turn start, so a mid-turn settings
        // edit cannot move a wait already in flight) — `None` waits
        // until the user decides or the turn is cancelled, a finite
        // value auto-denies on expiry (deadline arm below). Every
        // other kind keeps the loop-wide `approval_wait_timeout`.
        let computer_timeout_secs = match kind {
            ApprovalKind::ComputerAction => ctx.bot.computer.approval_timeout_secs,
            _ => None,
        };
        let wait_deadline = approval_wait_deadline(
            kind,
            computer_timeout_secs,
            self.inner.config.approval_wait_timeout,
        );
        let deadline: Pin<Box<dyn Future<Output = ()> + Send>> = match wait_deadline {
            Some(d) => Box::pin(tokio::time::sleep(d)),
            None => Box::pin(std::future::pending()),
        };
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    let _ = self.inner.approval_gate.expire(&apr.id, "cancelled").await;
                    return Err(AgentError::Cancelled(ctx.turn_id.clone()));
                }
                _ = &mut deadline => {
                    // O4 finite computer timeout: expiry is a denial,
                    // recorded through the same atomic `decide` the
                    // user path uses. If the user decided first (same
                    // instant), this call comes back as an idempotent
                    // replay and their decision stands — first winner
                    // keeps the row, and a replay can never mint a
                    // durable grant.
                    if let Some(secs) = computer_timeout_secs {
                        let denial = approval_timeout_denial(secs, &apr.id);
                        match self.inner.approval_gate.decide(&apr.id, DecideApprovalRequest {
                            decision: ApprovalDecision::Deny,
                            decided_by: "approval_timeout".to_string(),
                            reason: Some(format!("approval timed out after {secs} sn")),
                            always: false,
                        }).await {
                            Ok(resp) if resp.idempotent_replay => {
                                return Ok(map_approval_status(resp.approval.status, &apr.id));
                            }
                            _ => return Ok(Err(denial)),
                        }
                    }
                    let _ = self.inner.approval_gate.expire(&apr.id, "timeout").await;
                    return Ok(Err(format!("pending_approval:{} (timed out waiting for decision)", apr.id)));
                }
                recv_res = rx.recv() => {
                    match recv_res {
                        Ok(env) => {
                            if let EventKind::ApprovalResolved { approval } = env.kind {
                                if approval.id == apr.id {
                                    return Ok(map_approval_status(approval.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            if let Some(latest) = self.inner.approval_gate.get(&apr.id).await? {
                                if latest.status != ApprovalStatus::Pending {
                                    return Ok(map_approval_status(latest.status, &apr.id));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            return Ok(Err(format!("pending_approval:{} (event channel closed)", apr.id)));
                        }
                    }
                }
            }
        }
    }
}

/// Effective wait deadline for one approval (O4). `None` means the
/// wait has no deadline: it ends only on a user decision or turn
/// cancellation. A `ComputerAction` prompt takes the bot's
/// `approval_timeout_secs` snapshot (`None` = indefinite); every
/// other kind keeps the loop-wide fallback unchanged, so shell/file
/// approval behaviour cannot drift when a bot edits its computer
/// settings.
fn approval_wait_deadline(
    kind: ApprovalKind,
    computer_timeout_secs: Option<u64>,
    fallback: Duration,
) -> Option<Duration> {
    match kind {
        ApprovalKind::ComputerAction => computer_timeout_secs.map(Duration::from_secs),
        _ => Some(fallback),
    }
}

/// Model-visible one-liner when a finite computer-action approval
/// wait expires: the action was denied, honestly and in one line
/// like every other rejection text here.
fn approval_timeout_denial(secs: u64, approval_id: &str) -> String {
    format!("onay zaman aşımı ({secs} sn) — işlem reddedildi (approval_id={approval_id})")
}

fn map_approval_status(status: ApprovalStatus, approval_id: &str) -> Result<(), String> {
    match status {
        ApprovalStatus::Approved => Ok(()),
        ApprovalStatus::Denied => Err(format!("Action denied by user (approval_id={approval_id})")),
        ApprovalStatus::Expired => Err(format!("Approval expired (approval_id={approval_id})")),
        ApprovalStatus::Pending => Err(format!("pending_approval:{approval_id}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AgentConfig;
    use kumo_proto::{
        BotRole, ComputerConfig, ComputerMode, CreateBotRequest, DecideApprovalRequest,
        ProviderKind, ToolCallDto,
    };
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn shell_candidate(command: &str) -> String {
        format!("\u{0}{command}")
    }

    #[test]
    fn candidate_prefers_command_then_path() {
        assert_eq!(
            policy_candidate(&json!({ "command": "cargo test", "path": "src/main.rs" })),
            "cargo test"
        );
        assert_eq!(
            policy_candidate(&json!({ "path": "src/main.rs" })),
            "src/main.rs"
        );
        assert_eq!(policy_candidate(&json!({ "content": "x" })), "");
        assert_eq!(policy_candidate(&json!({ "command": 42 })), "");
    }

    // The gate's matching predicate is the shared `kumo-security` rule, fed
    // by the shared candidate extractor - the same pair the server uses when
    // recording a grant. These tests pin the agent-visible semantics.
    #[test]
    fn shared_pattern_rule_is_token_boundary_for_shell_and_exact_for_paths() {
        let args = json!({ "command": "cargo test --release" });
        assert!(pattern_matches(
            "shell_exec",
            None,
            &shell_candidate("cargo test --release")
        ));
        assert!(pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo test")),
            &shell_candidate(policy_candidate(&args))
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo build")),
            &shell_candidate(policy_candidate(&args))
        ));
        // No whitespace boundary: `cargo-test` is a different program.
        assert!(!pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo test")),
            &shell_candidate("cargo-test")
        ));
        // Metacharacter extensions are separate commands.
        assert!(!pattern_matches(
            "shell_exec",
            Some(&shell_candidate("cargo test")),
            &shell_candidate("cargo test; rm -rf /")
        ));
        // Path-based candidates are exact-only; a prefix never widens.
        let path_args = json!({ "path": "src/main.rs" });
        assert!(pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            policy_candidate(&path_args)
        ));
        assert!(!pattern_matches(
            "fs_write",
            Some("src/"),
            policy_candidate(&path_args)
        ));
        assert!(!pattern_matches(
            "fs_write",
            Some("src/main.rs"),
            "src/main.rs.bak"
        ));
        // An empty stored pattern is fail-closed, not match-everything.
        assert!(!pattern_matches(
            "fs_write",
            Some(""),
            policy_candidate(&path_args)
        ));
    }

    #[test]
    fn gate_identity_derives_shell_exec_from_command_only() {
        let args = json!({
            "command": "cargo test",
            "path": "src/main.rs",
            "tool_name": "fs_write"
        });
        let identity =
            ToolPolicyIdentity::from_gated_args("shell_exec", ApprovalKind::ShellExec, &args)
                .expect("identity");
        assert_eq!(identity.tool_name(), "shell_exec");
        assert_eq!(identity.candidate(), shell_candidate("cargo test"));
    }

    #[test]
    fn gate_identity_includes_the_workspace_relative_cwd() {
        let identity = ToolPolicyIdentity::from_gated_args(
            "shell_exec",
            ApprovalKind::ShellExec,
            &json!({ "cwd": "sub/../sub", "command": "cargo test" }),
        )
        .expect("identity");
        assert_eq!(identity.candidate(), "sub\u{0}cargo test");
        // Same command at the workspace root is a different identity.
        let root = ToolPolicyIdentity::from_gated_args(
            "shell_exec",
            ApprovalKind::ShellExec,
            &json!({ "command": "cargo test" }),
        )
        .expect("identity");
        assert_ne!(identity.candidate(), root.candidate());
        assert!(!pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            root.candidate()
        ));
    }

    #[test]
    fn gate_identity_for_fs_write_ignores_forged_shell_fields() {
        let args = json!({
            "path": "src/main.rs",
            "content": "fn main() {}",
            "tool_name": "shell_exec",
            "command": "rm -rf /"
        });
        let identity =
            ToolPolicyIdentity::from_gated_args("fs_write", ApprovalKind::FsWrite, &args)
                .expect("identity");
        assert_eq!(identity.tool_name(), "fs_write");
        assert_eq!(identity.candidate(), "src/main.rs");
    }

    #[test]
    fn computer_actions_and_custom_kinds_never_derive_a_gate_identity() {
        for kind in [
            ApprovalKind::ComputerAction,
            ApprovalKind::PluginPermission,
            ApprovalKind::Custom,
        ] {
            assert_eq!(
                ToolPolicyIdentity::from_gated_args(
                    "computer_click",
                    kind,
                    &json!({ "tool_name": "computer_click", "path": "apps/x", "command": "rm -rf /" })
                ),
                None
            );
        }
    }

    #[test]
    fn recorded_identity_roundtrips_through_pattern_matching() {
        // The recorded pattern must admit the approved call itself (no prompt)
        // and a longer command behind a whitespace boundary, while still
        // prompting for anything that widens the command line.
        let args = json!({ "command": "cargo test" });
        let identity =
            ToolPolicyIdentity::from_gated_args("shell_exec", ApprovalKind::ShellExec, &args)
                .expect("identity");
        assert!(pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo test")
        ));
        assert!(pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo test --release")
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo-test")
        ));
        assert!(!pattern_matches(
            "shell_exec",
            Some(identity.candidate()),
            &shell_candidate("cargo build")
        ));
    }

    #[test]
    fn reading_section_boundary_matches_the_proto_allowlist() {
        // The read exemption slices the proto driver allowlist at its
        // `// Reading.` boundary; `kumo-mcp::proxy` slices the same list for
        // its holder gate. Pin both boundary names so a reordered list fails
        // here instead of silently moving reads into the asking side (or
        // mutations into the exempt side).
        assert_eq!(
            COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN - 1],
            "clipboard_read"
        );
        assert_eq!(COMPUTER_TOOL_ALLOWLIST[COMPUTER_READING_SECTION_LEN], "click");
        let reading = "mcp__computer-y__list_windows";
        let acting = "mcp__computer-y__click";
        assert!(is_computer_read_tool("computer-y", reading));
        assert!(!is_computer_read_tool("computer-y", acting));
        // Driver spellings normalize like the proto allowlist: the camelCase
        // form of an allowlisted read is the same read.
        assert!(is_computer_read_tool(
            "computer-y",
            "mcp__computer-y__getScreenSize"
        ));
        // Synthetic reads are reads; acting synthetics are not.
        for (tool, expected) in [
            ("wait_for_change", true),
            ("list_screens", true),
            ("batch_actions", false),
            ("scroll_into_view", false),
        ] {
            assert_eq!(
                is_computer_read_tool("computer-y", &format!("mcp__computer-y__{tool}")),
                expected,
                "{tool}"
            );
        }
        // A `browser-` server reads through its own proto partition: a
        // Playwright observation (`browser_snapshot`,
        // `browser_take_screenshot`) is a read, while navigation and clicks
        // stay on the asking side.
        assert!(is_computer_read_tool(
            "browser-b1",
            "mcp__browser-b1__browser_snapshot"
        ));
        assert!(is_computer_read_tool(
            "browser-b1",
            "mcp__browser-b1__browser_take_screenshot"
        ));
        assert!(!is_computer_read_tool(
            "browser-b1",
            "mcp__browser-b1__browser_navigate"
        ));
        assert!(!is_computer_read_tool(
            "browser-b1",
            "mcp__browser-b1__browser_click"
        ));
    }

    #[test]
    fn computer_action_gate_decides_by_mode_surface_and_risk() {
        let navigate = "mcp__browser-b1__browser_navigate";
        let read = "mcp__computer-y__get_window_state";
        let hard = "mcp__browser-b1__browser_send_message";
        let missing = json!({});
        let low = json!({ "risk": "low" });
        let high = json!({ "risk": "high" });

        // Açık: nothing asks, reads and actions alike, with or without a
        // high claim — the mode is the user's standing "do not ask" choice.
        // A mutating call is audited as `open_mode`; a read is audited as
        // `read_exempt`, because the read exemption is decided before the
        // mode (owner decision: reads never ask in ANY mode).
        for (name, args) in [(navigate, &missing), (hard, &high)] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::Open, name, args).gate,
                ComputerActionGate::AutoAllowAudited(GateReason::OpenMode),
                "{name} at Open"
            );
        }
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Open, read, &missing).gate,
            ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt),
            "a read at Open is exempt (and still audited)"
        );

        // HerŞeyiSor: reads pass, actions ask.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::AskAll, read, &missing).gate,
            ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt)
        );
        // The browser read partition is the same exemption on the browser
        // surface: a Playwright observation passes, a Playwright mutation
        // (`browser_navigate`, `browser_click`) still asks.
        for name in [
            "mcp__browser-b1__browser_snapshot",
            "mcp__browser-b1__browser_take_screenshot",
        ] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::AskAll, name, &missing).gate,
                ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt),
                "{name} at AskAll"
            );
        }
        for name in [navigate, "mcp__browser-b1__browser_click"] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::AskAll, name, &low).gate,
                ComputerActionGate::RequireApproval(GateReason::AskAllAction),
                "{name} at AskAll"
            );
        }

        // Otomatik: only an explicit `low` claim passes silently; the hard
        // class overrides whatever was claimed.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Automatic, navigate, &low).gate,
            ComputerActionGate::AutoAllowAudited(GateReason::AutomaticLowRisk),
            "an explicit low claim at Automatic"
        );
        // No claim at all is not a low-risk statement: it asks (fail-closed),
        // otherwise a model that simply never states a risk (or an injected
        // one that omits the argument) takes the cheapest path.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Automatic, navigate, &missing).gate,
            ComputerActionGate::RequireApproval(GateReason::AutomaticUnclaimedRisk),
            "a missing claim must ask at Automatic"
        );
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Automatic, navigate, &high).gate,
            ComputerActionGate::RequireApproval(GateReason::AutomaticHighRisk)
        );
        // An unreadable claim (junk value) is `high` (fail-closed), never low.
        assert_eq!(
            computer_action_gate(
                ComputerPermissionLevel::Automatic,
                navigate,
                &json!({ "risk": "medium" })
            )
            .gate,
            ComputerActionGate::RequireApproval(GateReason::AutomaticHighRisk)
        );
        for args in [&missing, &low, &high] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::Automatic, hard, args).gate,
                ComputerActionGate::RequireApproval(GateReason::HardClass),
                "a sert-sınıf name asks whatever was claimed"
            );
        }

        // General-purpose servers are never gated at any mode, and a name the
        // strict parser cannot attribute is left to the forbidden/allowlist
        // gate that runs before this one.
        for level in [
            ComputerPermissionLevel::Open,
            ComputerPermissionLevel::AskAll,
            ComputerPermissionLevel::Automatic,
        ] {
            for name in ["mcp__github__create_issue", "fs_read", "shell_exec"] {
                assert_eq!(
                    computer_action_gate(level, name, &high).gate,
                    ComputerActionGate::NotComputerSurface,
                    "{name} at {level:?}"
                );
            }
            assert_eq!(
                computer_action_gate(level, "mcp__browser-a__evil__navigate", &low).gate,
                ComputerActionGate::NotComputerSurface,
                "unattributable names belong to the earlier gate"
            );
        }
    }

    #[test]
    fn gate_verdict_carries_the_evidence_it_used() {
        let args = json!({ "risk": "low", "element_token": "s1:0" });
        let verdict = computer_action_gate(
            ComputerPermissionLevel::Automatic,
            "mcp__browser-b1__browser_delete_page",
            &args,
        );
        assert_eq!(verdict.gate, ComputerActionGate::RequireApproval(GateReason::HardClass));
        assert_eq!(verdict.risk, DeclaredRisk::Low, "the claim is still recorded");
        assert_eq!(verdict.hard_class, Some(HardClass::Delete));

        let read = computer_action_gate(
            ComputerPermissionLevel::AskAll,
            "mcp__computer-y__get_window_state",
            &args,
        );
        assert_eq!(read.reason(), Some(GateReason::ReadExempt));
        assert_eq!(read.hard_class, None);

        let general = computer_action_gate(
            ComputerPermissionLevel::AskAll,
            "mcp__github__create_issue",
            &args,
        );
        assert_eq!(general.reason(), None, "no cause: not a surface call");
    }

    #[test]
    fn declared_risk_reads_only_low_and_fails_closed_on_junk() {
        assert_eq!(declared_risk(&json!({})), DeclaredRisk::Missing);
        assert_eq!(declared_risk(&json!({ "risk": null })), DeclaredRisk::Missing);
        assert_eq!(declared_risk(&json!({ "risk": "low" })), DeclaredRisk::Low);
        assert_eq!(declared_risk(&json!({ "risk": " LOW " })), DeclaredRisk::Low);
        assert_eq!(declared_risk(&json!({ "risk": "high" })), DeclaredRisk::High);
        // A claim the gate cannot read is never a low claim.
        for junk in [json!("medium"), json!(""), json!(0), json!(true), json!({})] {
            assert_eq!(
                declared_risk(&json!({ "risk": junk.clone() })),
                DeclaredRisk::High,
                "unreadable claim {junk}"
            );
        }
        // `risk` is read from the tool's own arguments only.
        assert_eq!(
            declared_risk(&json!({ "arguments": { "risk": "low" } })),
            DeclaredRisk::Missing
        );
        assert_eq!(DeclaredRisk::Missing.token(), "none");
        assert_eq!(DeclaredRisk::Low.token(), "low");
        assert_eq!(DeclaredRisk::High.token(), "high");
    }

    #[test]
    fn hard_class_table_covers_the_owner_classes_at_tool_name_level() {
        // Send / delete / pay / share / publish / identity change, in the
        // snake_case and camelCase driver spellings, on any surface server.
        let cases = [
            ("mcp__browser-b1__browser_send_message", HardClass::Send),
            ("mcp__browser-b1__browser_submit_form", HardClass::Send),
            ("mcp__browser-b1__deleteFile", HardClass::Delete),
            ("mcp__browser-b1__browser_remove_contact", HardClass::Delete),
            ("mcp__browser-b1__browser_checkout", HardClass::Pay),
            ("mcp__browser-b1__browser_transfer_funds", HardClass::Pay),
            ("mcp__browser-b1__browser_invite_member", HardClass::Share),
            ("mcp__browser-b1__browser_publish_post", HardClass::Publish),
            ("mcp__browser-b1__browser_deploy_site", HardClass::Publish),
            ("mcp__browser-b1__browser_change_password", HardClass::IdentityChange),
            ("mcp__browser-b1__browser_login", HardClass::IdentityChange),
            // Shell: the platform shell gate is not mode-scoped, so naming it
            // here keeps one authoritative table for a future mode-scoped gate.
            ("shell_exec", HardClass::Shell),
            ("shell_job", HardClass::Shell),
        ];
        for (name, expected) in cases {
            assert_eq!(hard_class_for_tool(name), Some(expected), "{name}");
        }

        // Ordinary reads and clicks name no class: element-level classes (a
        // click on a "Send" button) belong to the dispatch gate's tree
        // patterns (Paket C), not to this name table.
        for name in [
            "mcp__browser-b1__browser_click",
            "mcp__browser-b1__browser_navigate",
            "mcp__browser-b1__browser_snapshot",
            "mcp__computer-y__get_window_state",
            "mcp__computer-y__clipboard_read",
            "fs_write",
            "switch_model",
        ] {
            assert_eq!(hard_class_for_tool(name), None, "{name} names no class");
        }

        // Every class has its own audit token, and tokens stay unique.
        let tokens: Vec<&str> = HardClass::ALL.iter().map(|class| class.token()).collect();
        let mut unique = tokens.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), tokens.len(), "tokens: {tokens:?}");
        assert_eq!(HardClass::Send.token(), "send");
        assert_eq!(HardClass::IdentityChange.token(), "identity_change");
    }

    #[test]
    fn computer_action_payload_masks_sensitive_values_but_keeps_labels() {
        // F2: the payload copy stored on the durable approval row must
        // never carry the raw model-typed text, at any depth — while the
        // keys (card labels) and non-sensitive arguments stay intact.
        let args = json!({
            "element_token": "s1:0",
            "x": 10,
            "url": "https://example.invalid/form",
            "text": "hunter2-secret",
            "value": "typed-value-123",
            "input": "raw-input-456",
            "Password": "parola-gizli-789",
            "nested": { "text": "nested-secret", "label": "keep-me" },
            "steps": [{ "value": "array-secret" }],
            "secret": "shared-mask-secret",
            "token": "shared-mask-token",
        });

        let masked = mask_computer_action_arguments(&args);
        let rendered = masked.to_string();
        for secret in [
            "hunter2-secret",
            "typed-value-123",
            "raw-input-456",
            "parola-gizli-789",
            "nested-secret",
            "array-secret",
            // SEC-MASK: the shared proto rule also masks the widened
            // `secret`/`token` segments natively — delegation, not a copy.
            "shared-mask-secret",
            "shared-mask-token",
        ] {
            assert!(
                !rendered.contains(secret),
                "raw value must be masked: {secret}"
            );
        }
        assert!(
            rendered.contains("•••"),
            "mask replaces the values: {rendered}"
        );

        // The keys stay visible; the value AND its length do not — one fixed
        // mask text for every sensitive value (SEC-MASK), so a card reader
        // cannot measure a secret from the row either.
        assert_eq!(masked["text"], json!("••• (masked)"));
        let mask_text = masked["text"].as_str().expect("mask is a string");
        assert!(
            !mask_text.contains("14"),
            "the secret's length must not leak: {mask_text}"
        );
        assert!(
            !mask_text.contains("length"),
            "the mask is one fixed text, not a measurement: {mask_text}"
        );
        assert!(masked.as_object().unwrap().contains_key("Password"));
        assert_eq!(masked["nested"]["label"], json!("keep-me"));
        // Non-sensitive arguments pass through untouched.
        assert_eq!(masked["element_token"], json!("s1:0"));
        assert_eq!(masked["x"], json!(10));
        assert_eq!(masked["url"], json!("https://example.invalid/form"));

        // Non-string sensitive values are masked without echoing them.
        let masked_number = mask_computer_action_arguments(&json!({ "password": 12345678 }));
        assert!(
            !masked_number.to_string().contains("12345678"),
            "numeric secret never echoes: {masked_number}"
        );

        // The caller's original arguments are untouched (dispatch keeps them).
        assert_eq!(args["text"], json!("hunter2-secret"));
    }

    #[tokio::test]
    async fn computer_action_approval_row_never_stores_raw_typed_text() {
        // F2 end to end: at HerŞeyiSor the approval is requested (and denied
        // by the harness approver) — the durable row the gate persists must
        // contain the mask, never the typed text, even though the form gate
        // would only refuse it later, after this row exists.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("masked_payload", approve).await;
        let ctx = env.ctx(ComputerPermissionLevel::AskAll);

        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b1__browser_navigate",
                json!({
                    "text": "hunter2-secret",
                    "url": "https://example.invalid/form",
                    "element_token": "s1:0",
                }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "harness approver denies: {result:?}"
        );

        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, ApprovalKind::ComputerAction);
        let rendered = stored[0].payload.to_string();
        assert!(
            !rendered.contains("hunter2-secret"),
            "durable row must not store the raw text: {rendered}"
        );
        assert!(
            rendered.contains("•••"),
            "the mask is stored instead: {rendered}"
        );
        assert!(
            rendered.contains("text"),
            "the label stays on the card payload: {rendered}"
        );
        assert!(
            rendered.contains("https://example.invalid/form"),
            "non-sensitive arguments stay readable: {rendered}"
        );
    }

    struct RecordingTools {
        calls: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl kumo_provider::ExternalToolProvider for RecordingTools {
        async fn list_tools(&self) -> Vec<kumo_provider::ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(&self, name: &str, _args: serde_json::Value) -> anyhow::Result<String> {
            self.calls.lock().unwrap().push(name.to_string());
            Ok(format!("surface:{name}"))
        }
    }

    /// Provider that keeps the exact arguments of every call: the only way to
    /// prove which fields a driver really received.
    struct RecordingArgsTools {
        calls: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
    }

    #[async_trait::async_trait]
    impl kumo_provider::ExternalToolProvider for RecordingArgsTools {
        async fn list_tools(&self) -> Vec<kumo_provider::ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(&self, name: &str, args: serde_json::Value) -> anyhow::Result<String> {
            self.calls
                .lock()
                .unwrap()
                .push((name.to_string(), args));
            Ok(format!("surface:{name}"))
        }
    }

    /// Provider that answers every `browser_snapshot` with a canned aria
    /// snapshot per server, so the browser-table wiring can be exercised
    /// through the real dispatch path instead of a hand-seeded table.
    struct CannedSurface {
        calls: Arc<Mutex<Vec<String>>>,
        b1_snapshot: String,
        b2_snapshot: String,
    }

    #[async_trait::async_trait]
    impl kumo_provider::ExternalToolProvider for CannedSurface {
        async fn list_tools(&self) -> Vec<kumo_provider::ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(&self, name: &str, _args: serde_json::Value) -> anyhow::Result<String> {
            self.calls.lock().unwrap().push(name.to_string());
            if !name.ends_with("__browser_snapshot") {
                return Ok(format!("surface:{name}"));
            }
            let snapshot = if name.starts_with("mcp__browser-b2__") {
                &self.b2_snapshot
            } else {
                &self.b1_snapshot
            };
            Ok(snapshot.clone())
        }
    }

    /// Wires the production control adapter with nothing else: the
    /// browser-table slot is the only state these tests need.
    fn wire_browser_control(env: &ComputerGateEnv) {
        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        env.agent.set_computer_control(Arc::new(
            crate::computer_gate::SharedComputerControl::new(lock),
        ));
    }

    /// Wires the production control adapter so a `computer-` driver call can
    /// pass mode/preflight and reach the gate. A non-empty `elements` list is
    /// seeded as the last observation's element table — the source the gate
    /// resolves a click target from.
    fn wire_computer_driver(env: &ComputerGateEnv, elements: Vec<crate::computer_gate::ElementMeta>) {
        use crate::computer_gate::ComputerControlPort;

        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        let control = crate::computer_gate::SharedComputerControl::new(lock);
        if !elements.is_empty() {
            control.note_observation(
                &env.bot.id,
                crate::computer_gate::ObservationRecord {
                    pid: Some(42),
                    window_id: Some(1001),
                    ui_tree_revision: Some(7),
                    snapshot_id: Some("s1".to_string()),
                    elements,
                    ..Default::default()
                },
            );
        }
        env.agent.set_computer_control(Arc::new(control));
    }

    struct ComputerGateEnv {
        dir: PathBuf,
        gate: kumo_security::ApprovalGate,
        agent: AgentLoop,
        bot: kumo_proto::BotProfile,
        prompted: Arc<AtomicUsize>,
        approver: tokio::task::JoinHandle<()>,
    }

    impl ComputerGateEnv {
        async fn new(label: &str, approve: Arc<AtomicBool>) -> Self {
            Self::build(label, approve, true).await
        }

        /// Same harness, but the approver only counts prompts and
        /// never decides — the prompt stands until the gate's own
        /// deadline (or the test) resolves it. The O4 timeout tests
        /// need expiry, not a user click, to end the wait.
        async fn new_silent(label: &str) -> Self {
            Self::build(label, Arc::new(AtomicBool::new(false)), false).await
        }

        async fn build(label: &str, approve: Arc<AtomicBool>, respond: bool) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "kumo_agent_computer_gate_{label}_{}",
                uuid::Uuid::new_v4().simple()
            ));
            let workspace = dir.join("workspace");
            std::fs::create_dir_all(&workspace).unwrap();
            std::fs::create_dir_all(dir.join("plugins")).unwrap();

            let db = kumo_store::Db::open_in_memory().unwrap();
            let vault =
                kumo_security::Vault::open(dir.join("vault.json"), Some("test-key")).unwrap();
            let (event_tx, _) = broadcast::channel::<kumo_proto::EventEnvelope>(128);
            let gate = kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
            let plugins = kumo_hooks::PluginManager::new(
                dir.join("plugins"),
                db.clone(),
                vault.clone(),
                gate.clone(),
                event_tx.clone(),
            );
            let memory = kumo_memory::MemoryEngine::new(
                db.clone(),
                plugins.clone(),
                event_tx.clone(),
                kumo_memory::MemoryConfig::default(),
            );
            let bots = kumo_bots::BotManager::new(db.clone(), event_tx.clone());
            let bot = bots
                .create_bot(CreateBotRequest {
                    name: "Gate Bot".into(),
                    role: Some(BotRole::Primary),
                    provider: ProviderKind::OpenAiCompat,
                    model: "test-model".into(),
                    base_url: Some("http://localhost:11434/v1".into()),
                    provider_config: None,
                    system_prompt: "test".into(),
                    is_primary: Some(true),
                    enabled_plugins: Some(Vec::new()),
                    max_delegation_depth: Some(3),
                    appearance: None,
                    computer: None,
                })
                .await
                .unwrap();

            let agent = AgentLoop::new(
                db,
                vault,
                gate.clone(),
                plugins,
                memory,
                bots,
                event_tx.clone(),
                workspace,
                AgentConfig {
                    approval_wait_timeout: Duration::from_secs(10),
                    ..Default::default()
                },
            );

            let prompted = Arc::new(AtomicUsize::new(0));
            let mut rx = event_tx.subscribe();
            let approver_gate = gate.clone();
            let approver_prompted = prompted.clone();
            let approver = tokio::spawn(async move {
                while let Ok(env) = rx.recv().await {
                    if let EventKind::ApprovalRequested { approval } = env.kind {
                        // The shell gate (`ApprovalKind::ShellExec`) is
                        // mode-scoped like the computer gate, so the harness
                        // answers both: a test can prove "Açık asks nothing"
                        // only if the asking modes would have asked.
                        if matches!(
                            approval.kind,
                            ApprovalKind::ComputerAction | ApprovalKind::ShellExec
                        ) {
                            approver_prompted.fetch_add(1, Ordering::SeqCst);
                            if !respond {
                                continue;
                            }
                            let _ = approver_gate
                                .decide(
                                    &approval.id,
                                    DecideApprovalRequest {
                                        decision: if approve.load(Ordering::SeqCst) {
                                            kumo_proto::ApprovalDecision::Approve
                                        } else {
                                            kumo_proto::ApprovalDecision::Deny
                                        },
                                        decided_by: "tester".into(),
                                        reason: None,
                                        always: false,
                                    },
                                )
                                .await;
                        }
                    }
                }
            });

            Self {
                dir,
                gate,
                agent,
                bot,
                prompted,
                approver,
            }
        }

        fn ctx(&self, level: ComputerPermissionLevel) -> TurnContext {
            let mut bot = self.bot.clone();
            bot.computer = ComputerConfig {
                mode: ComputerMode::Browser,
                permission_level: level,
                mcp_servers: vec!["browser-b1".to_string()],
                ..Default::default()
            };
            TurnContext {
                bot_id: bot.id.clone(),
                bot,
                turn_id: "turn_computer_gate".into(),
                delegation_depth: 0,
                cancel: crate::CancelToken::default(),
                route_switches: Arc::new(Mutex::new(0)),
            }
        }

        /// A turn snapshot in Bilgisayarım mode with the `computer-` driver
        /// server allowlisted, so a driver call passes the surface/preflight
        /// gates and the element table is the only input left to resolve.
        fn driver_ctx(&self, level: ComputerPermissionLevel) -> TurnContext {
            let mut ctx = self.ctx(level);
            ctx.bot.computer.mode = ComputerMode::Computer;
            ctx.bot.computer.mcp_servers = vec!["computer-y".to_string()];
            ctx
        }

        async fn call(&self, ctx: &TurnContext, name: &str) -> (String, bool) {
            self.call_with(ctx, name, json!({})).await
        }

        async fn call_with(
            &self,
            ctx: &TurnContext,
            name: &str,
            args: serde_json::Value,
        ) -> (String, bool) {
            let outcome = self
                .agent
                .execute_single_tool(
                    ctx,
                    &ToolCallDto {
                        id: "c1".into(),
                        name: name.into(),
                        arguments: args,
                    },
                )
                .await
                .expect("dispatch must not fail as an agent error");
            (outcome.text, outcome.is_error)
        }

        /// The durable audit rows this bot wrote.
        async fn audit(&self) -> Vec<kumo_store::ComputerActionAudit> {
            self.agent
                .inner
                .db
                .list_computer_action_audit(Some(&self.bot.id), 50)
                .await
                .expect("audit read must work")
        }

        /// Removes the durable audit table so every audit write fails with
        /// the store's own error ("no such table"): the fail-closed branches
        /// need a real store failure, not a test-only hook in production
        /// code. Each env owns its own in-memory database, so this cannot
        /// leak into another test.
        fn break_audit_table(&self) {
            self.agent
                .inner
                .db
                .with_conn_sync(|conn| {
                    conn.execute_batch("DROP TABLE computer_action_audit")?;
                    Ok(())
                })
                .expect("drop the audit table");
        }
    }

    impl Drop for ComputerGateEnv {
        fn drop(&mut self) {
            self.approver.abort();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn ask_all_asks_for_changing_actions_and_never_prompts_the_forbidden() {
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("ask_all_actions", approve.clone()).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));

        let navigate = "mcp__browser-b1__browser_navigate";
        let snapshot = "mcp__browser-b1__browser_snapshot";
        let ctx = env.ctx(ComputerPermissionLevel::AskAll);

        // (b) A changing action asks: denied, denied is one line, the
        // provider never runs, and the ask is recorded.
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(is_error, "denied call is a tool error: {out}");
        assert!(out.contains("denied"), "one-line denial: {out}");
        assert!(!out.contains('\n'), "one line: {out}");
        assert!(calls.lock().unwrap().is_empty(), "provider must not run");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
        let rows = env.audit().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].decision, "asked_denied");
        assert_eq!(rows[0].reason, "ask_all_action");
        assert_eq!(rows[0].permission_level, "ask_all");
        assert_eq!(rows[0].tool_name, navigate);
        assert_eq!(rows[0].server_id, "browser-b1");
        assert_eq!(rows[0].turn_id, ctx.turn_id);

        // Approved: the call reaches the provider and the row says so.
        approve.store(true, Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(!is_error, "approved call runs: {out}");
        assert_eq!(calls.lock().unwrap().as_slice(), [navigate]);
        assert_eq!(env.prompted.load(Ordering::SeqCst), 2);
        let rows = env.audit().await;
        assert_eq!(rows[0].decision, "asked_approved");

        // A browser read is exempt under HerŞeyiSor (the proto browser read
        // partition): it runs with no prompt and the silent pass leaves an
        // audit row saying so.
        approve.store(false, Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, snapshot).await;
        assert!(!is_error, "snapshot runs without a prompt: {out}");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            [navigate, snapshot],
            "the read reached the provider"
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "a browser read must not prompt at HerŞeyiSor"
        );
        let rows = env.audit().await;
        assert_eq!(rows.len(), 3, "every decision is audited: {rows:?}");
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].reason, "read_exempt");
        assert_eq!(rows[0].tool_name, snapshot);

        // A forbidden tool is rejected before any approval is asked, even
        // with the approver set to approve.
        approve.store(true, Ordering::SeqCst);
        let (out, is_error) = env
            .call(&ctx, "mcp__browser-b1__browser_run_code_unsafe")
            .await;
        assert!(
            is_error && out.contains("forbidden"),
            "forbidden first: {out}"
        );
        assert_eq!(calls.lock().unwrap().len(), 2);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "a forbidden tool must never prompt"
        );

        // General MCP is untouched at HerŞeyiSor: no prompt, provider runs,
        // and no audit row (this gate never owned that call).
        let rows_before = env.audit().await.len();
        let (out, is_error) = env.call(&ctx, "mcp__github__create_issue").await;
        assert!(!is_error, "github runs ungated: {out}");
        assert_eq!(calls.lock().unwrap().len(), 3);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "general servers must not prompt"
        );
        assert_eq!(env.audit().await.len(), rows_before, "no row for general MCP");

        // An unattributable surface-claiming name is rejected by the surface
        // gate before dispatch: the provider never runs, no approval is
        // asked (the pure verdict is pinned by
        // `computer_action_gate_decides_by_mode_surface_and_risk`, the
        // rejection text by the `mcp_surface` unit tests).
        let calls_before = calls.lock().unwrap().len();
        let prompted_before = env.prompted.load(Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, "mcp__browser-a__evil__navigate").await;
        assert!(is_error, "unattributable name is rejected: {out}");
        assert!(
            out.contains("malformed"),
            "honest malformed-name rejection: {out}"
        );
        assert_eq!(
            calls.lock().unwrap().len(),
            calls_before,
            "provider must not run for an unattributable name"
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            prompted_before,
            "an unattributable name must never prompt"
        );
    }

    #[tokio::test]
    async fn ask_all_reads_pass_without_a_prompt() {
        // (a) HerŞeyiSor exempts reads: a driver read from the proto Reading
        // partition and a synthetic read both run with no approval, and the
        // silent pass still leaves an audit row behind.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("ask_all_reads", approve).await;
        let ctx = env.ctx(ComputerPermissionLevel::AskAll);

        for tool in [
            "mcp__computer-y__get_window_state",
            "mcp__computer-y__list_windows",
            "mcp__computer-y__wait_for_change",
        ] {
            let result = env
                .agent
                .require_computer_action_approval(&ctx, tool, json!({}))
                .await;
            assert!(matches!(result, Ok(Ok(()))), "{tool} passes: {result:?}");
            assert_eq!(
                env.prompted.load(Ordering::SeqCst),
                0,
                "{tool} must not prompt at AskAll"
            );
        }

        let rows = env.audit().await;
        assert_eq!(rows.len(), 3, "every read pass is audited: {rows:?}");
        for row in &rows {
            assert_eq!(row.decision, "auto_allow");
            assert_eq!(row.reason, "read_exempt");
            assert_eq!(row.permission_level, "ask_all");
            assert_eq!(row.risk, "none");
            assert_eq!(row.hard_class, None);
        }
        assert!(
            env.gate.list(None).await.unwrap().is_empty(),
            "a read exemption never creates an approval row"
        );
    }

    #[tokio::test]
    async fn automatic_low_risk_passes_silently_and_a_missing_claim_asks() {
        // (c) Otomatik + `risk: "low"`: no prompt, the call runs, and the
        // durable row records the claim and the cause.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("automatic_low", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));
        let ctx = env.ctx(ComputerPermissionLevel::Automatic);
        let navigate = "mcp__browser-b1__browser_navigate";

        let (out, is_error) = env.call_with(&ctx, navigate, json!({ "risk": "low" })).await;
        assert!(!is_error, "low-risk call runs: {out}");
        assert_eq!(calls.lock().unwrap().as_slice(), [navigate]);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            0,
            "Otomatik + low must not prompt"
        );
        assert!(
            env.gate.list(None).await.unwrap().is_empty(),
            "no approval row is minted for a silent pass"
        );

        let rows = env.audit().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].reason, "automatic_low_risk");
        assert_eq!(rows[0].permission_level, "automatic");
        assert_eq!(rows[0].risk, "low");
        assert_eq!(rows[0].hard_class, None);
        assert_eq!(rows[0].tool_name, navigate);

        // No claim at all is NOT the same silent pass any more: an undeclared
        // action asks, and the row says exactly that
        // (`automatic_unclaimed_risk` with `risk=none`). The mode still never
        // spends an extra model turn asking for a claim — it simply refuses to
        // read silence as "low".
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(
            is_error && out.contains("denied"),
            "an unclaimed action asks and is denied: {out}"
        );
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            [navigate],
            "the denied no-claim call must not reach the provider"
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            1,
            "a missing risk claim must prompt at Otomatik"
        );
        let rows = env.audit().await;
        assert_eq!(rows.len(), 2, "the ask is recorded: {rows:?}");
        assert_eq!(rows[0].decision, "asked_denied");
        assert_eq!(rows[0].reason, "automatic_unclaimed_risk");
        assert_eq!(rows[0].risk, "none");
    }

    #[tokio::test]
    async fn automatic_high_risk_asks_and_records_the_denial() {
        // (d) Otomatik + `risk: "high"` asks before dispatch.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("automatic_high", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));
        let ctx = env.ctx(ComputerPermissionLevel::Automatic);
        let navigate = "mcp__browser-b1__browser_navigate";

        let (out, is_error) = env.call_with(&ctx, navigate, json!({ "risk": "high" })).await;
        assert!(is_error && out.contains("denied"), "denied: {out}");
        assert!(calls.lock().unwrap().is_empty(), "provider must not run");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
        let rows = env.audit().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].decision, "asked_denied");
        assert_eq!(rows[0].reason, "automatic_high_risk");
        assert_eq!(rows[0].risk, "high");
        // The persisted approval card states why it asked.
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].payload["risk"], json!("high"));
        assert_eq!(stored[0].payload["hard_class"], json!(null));
        assert_eq!(stored[0].payload["reason"], json!("automatic_high_risk"));
    }

    #[tokio::test]
    async fn automatic_hard_class_asks_even_when_the_model_claims_low() {
        // (e) Sert sınıf tabanı: a send-class name asks at Otomatik even with
        // `risk: "low"` on the call, and the audit row carries the class.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("automatic_hard", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));
        let ctx = env.ctx(ComputerPermissionLevel::Automatic);
        let send = "mcp__browser-b1__browser_send_message";

        let (out, is_error) = env.call_with(&ctx, send, json!({ "risk": "low" })).await;
        assert!(is_error && out.contains("denied"), "hard class denied: {out}");
        assert!(calls.lock().unwrap().is_empty(), "provider must not run");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
        let rows = env.audit().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].decision, "asked_denied");
        assert_eq!(rows[0].reason, "hard_class");
        assert_eq!(rows[0].hard_class.as_deref(), Some("send"));
        assert_eq!(rows[0].risk, "low", "the claim stays visible in the row");
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored[0].payload["hard_class"], json!("send"));
        assert_eq!(stored[0].payload["reason"], json!("hard_class"));
    }

    #[tokio::test]
    async fn open_never_asks_and_audits_every_decision() {
        // (f) Açık: nothing asks — action, read and sert-sınıf action alike —
        // and every one of them leaves a durable row saying so.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("open_mode", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));
        let ctx = env.ctx(ComputerPermissionLevel::Open);

        for (tool, args) in [
            ("mcp__browser-b1__browser_navigate", json!({})),
            (
                "mcp__browser-b1__browser_send_message",
                json!({ "risk": "high" }),
            ),
        ] {
            let (out, is_error) = env.call_with(&ctx, tool, args).await;
            assert!(!is_error, "Açık auto-allows {tool}: {out}");
        }
        // A read never even reaches dispatch differently: the gate answers
        // before any prompt logic.
        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__computer-y__get_window_state",
                json!({}),
            )
            .await;
        assert!(matches!(result, Ok(Ok(()))), "read passes: {result:?}");

        assert_eq!(calls.lock().unwrap().len(), 2);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            0,
            "Açık must never create an approval"
        );
        assert!(
            env.gate.list(None).await.unwrap().is_empty(),
            "Açık must never create an approval row"
        );
        let rows = env.audit().await;
        assert_eq!(rows.len(), 3, "every Açık decision is recorded: {rows:?}");
        for row in &rows {
            assert_eq!(row.decision, "auto_allow");
            assert_eq!(row.permission_level, "open");
        }
        // Mutations are audited as `open_mode`; the read is audited as
        // `read_exempt`, because the read exemption is decided before the
        // mode and applies in every mode (owner decision).
        for row in rows.iter().filter(|row| !row.tool_name.ends_with("get_window_state")) {
            assert_eq!(row.reason, "open_mode", "{row:?}");
        }
        let read_row = rows
            .iter()
            .find(|row| row.tool_name.ends_with("get_window_state"))
            .expect("read row");
        assert_eq!(read_row.reason, "read_exempt");
        assert_eq!(read_row.hard_class, None);
        // The sert-sınıf class is still named in the row, even though Açık
        // does not ask for it.
        let send_row = rows
            .iter()
            .find(|row| row.tool_name.ends_with("browser_send_message"))
            .expect("send row");
        assert_eq!(send_row.hard_class.as_deref(), Some("send"));
        assert_eq!(send_row.risk, "high");
    }

    #[tokio::test]
    async fn ask_all_reads_browser_observations_without_a_prompt() {
        // (c) The `browser-` read partition is exempt under HerŞeyiSor:
        // `browser_snapshot` / `browser_take_screenshot` never prompt (and
        // are audited), while `browser_navigate` still asks. The exemption
        // comes from one proto list, never a name guessed here.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("ask_all_browser_reads", approve).await;
        let ctx = env.ctx(ComputerPermissionLevel::AskAll);

        for tool in [
            "mcp__browser-b1__browser_snapshot",
            "mcp__browser-b1__browser_take_screenshot",
        ] {
            let result = env
                .agent
                .require_computer_action_approval(&ctx, tool, json!({}))
                .await;
            let passed = matches!(result, Ok(Ok(())));
            assert!(passed, "{tool} passes: {result:?}");
            assert_eq!(
                env.prompted.load(Ordering::SeqCst),
                0,
                "{tool} must not prompt at HerŞeyiSor"
            );
        }
        let rows = env.audit().await;
        assert_eq!(rows.len(), 2, "every read pass is audited: {rows:?}");
        for row in &rows {
            assert_eq!(row.decision, "auto_allow");
            assert_eq!(row.reason, "read_exempt");
            assert_eq!(row.permission_level, "ask_all");
            assert_eq!(row.hard_class, None);
        }

        // A Playwright mutation is not a read: it asks, and the denial is
        // audited with the asking reason.
        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b1__browser_navigate",
                json!({}),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "navigate asks and the harness denies: {result:?}"
        );
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
        let rows = env.audit().await;
        assert_eq!(rows[0].decision, "asked_denied");
        assert_eq!(rows[0].reason, "ask_all_action");
    }

    #[tokio::test]
    async fn open_shell_runs_without_a_prompt_and_writes_the_audit_row() {
        // (b) Owner decision: Açık asks nothing — the shell included. The
        // command still lands in the durable audit row, and the asking modes
        // keep the sert-sınıf prompt.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("open_shell", approve).await;
        let args = json!({ "command": "echo hi" });
        let summary = "Run shell command: echo hi".to_string();

        let ctx = env.ctx(ComputerPermissionLevel::Open);
        let result = env
            .agent
            .require_shell_exec_approval(&ctx, summary.clone(), args.clone())
            .await;
        let passed = matches!(result, Ok(Ok(())));
        assert!(passed, "Açık never asks: {result:?}");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 0);
        assert!(
            env.gate.list(None).await.unwrap().is_empty(),
            "Açık must not mint an approval row"
        );
        let rows = env.audit().await;
        assert_eq!(rows.len(), 1, "the silent shell run is recorded: {rows:?}");
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].reason, "open_mode");
        assert_eq!(rows[0].permission_level, "open");
        assert_eq!(
            rows[0].server_id, "",
            "an empty server id marks the builtin gate"
        );
        assert_eq!(rows[0].tool_name, "shell_exec");
        assert_eq!(rows[0].hard_class.as_deref(), Some("shell"));
        assert_eq!(rows[0].risk, "none");

        // HerŞeyiSor and Otomatik keep asking: the shell stays a sert-sınıf
        // action there, so the same call is denied by the harness approver.
        for (level, expected_prompts) in [
            (ComputerPermissionLevel::AskAll, 1),
            (ComputerPermissionLevel::Automatic, 2),
        ] {
            let ctx = env.ctx(level);
            let result = env
                .agent
                .require_shell_exec_approval(&ctx, summary.clone(), args.clone())
                .await;
            assert!(
                matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
                "{level:?} asks: {result:?}"
            );
            assert_eq!(env.prompted.load(Ordering::SeqCst), expected_prompts);
            assert_eq!(
                env.audit().await.len(),
                1,
                "{level:?} asks through the approval row, not the audit table"
            );
        }
    }

    #[tokio::test]
    async fn risk_claim_reaches_the_gate_and_the_card_but_not_the_driver_arguments() {
        // (a) `risk` is KumoBot's gate argument, never a driver argument:
        // the approval card and the audit row read it from the original
        // arguments, and the `computer-` driver receives the same call
        // without it, so a strict driver input schema never sees an unknown
        // field.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("risk_strip", approve).await;
        let click = "mcp__computer-y__click";

        // Half 1: HerŞeyiSor asks for a click; the stored card carries the
        // claim the gate read, and so does the audit row.
        let ask_all = env.ctx(ComputerPermissionLevel::AskAll);
        let result = env
            .agent
            .require_computer_action_approval(
                &ask_all,
                click,
                json!({ "element_token": "s1:0", "risk": "low" }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "the harness denies the ask: {result:?}"
        );
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, ApprovalKind::ComputerAction);
        assert_eq!(stored[0].payload["risk"], json!("low"));
        assert_eq!(
            stored[0].payload["arguments"]["risk"],
            json!("low"),
            "the card keeps the claim the gate read: {}",
            stored[0].payload
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].risk, "low");
        assert_eq!(rows[0].decision, "asked_denied");

        // Half 2: Otomatik + low passes with an audit row and the driver call
        // really runs — the arguments it receives carry no `risk`, and every
        // other key survives byte-for-byte. The element table carries a
        // neutral label, because a click with no resolvable target asks at
        // Otomatik (`unresolved_target`) and this half is about dispatch.
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingArgsTools {
            calls: calls.clone(),
        }));
        wire_computer_driver(
            &env,
            vec![crate::computer_gate::ElementMeta {
                element_token: "s1:0".to_string(),
                role: "Button".to_string(),
                name: Some("Ara".to_string()),
                is_password: false,
                value: None,
            }],
        );
        let automatic = env.driver_ctx(ComputerPermissionLevel::Automatic);
        let (out, is_error) = env
            .call_with(
                &automatic,
                click,
                // The helper is the gate's own copy: stripping it separately
                // would prove nothing about the dispatch path.
                json!({ "element_token": "s1:0", "risk": "low" }),
            )
            .await;
        assert!(!is_error, "Otomatik + low runs the driver call: {out}");
        // The guard is scoped: the audit read below awaits, and a `MutexGuard`
        // must not live across that point.
        let click_args = {
            let recorded = calls.lock().unwrap();
            recorded
                .iter()
                .find(|(name, _)| name == click)
                .map(|(_, args)| args.clone())
                .unwrap_or_else(|| panic!("the driver was never called: {recorded:?}"))
        };
        assert!(
            click_args.get("risk").is_none(),
            "the claim must never reach the driver: {click_args}"
        );
        assert_eq!(click_args["element_token"], json!("s1:0"));
        assert_eq!(
            click_args.as_object().unwrap().len(),
            1,
            "nothing else is added or dropped: {click_args}"
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].reason, "automatic_low_risk");
        assert_eq!(rows[0].risk, "low", "the gate still read the claim");
    }

    #[tokio::test]
    async fn browser_snapshot_fills_the_table_and_a_click_ref_resolves_through_it() {
        // The browser gate can only classify a click if the snapshot's
        // `ref -> name` table is recorded: a `browser-` call is not a
        // `computer-` dispatch, so the dispatch arm in `tool_exec` is the
        // writer. This test drives the real path (snapshot result -> table ->
        // click target) instead of seeding the table by hand.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("browser_table", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(CannedSurface {
            calls: calls.clone(),
            b1_snapshot: "- button \"Sil\" [ref=e5]\n- textbox \"Ara\" [ref=e6]".to_string(),
            b2_snapshot: "- button \"Ara\" [ref=e5]".to_string(),
        }));
        wire_browser_control(&env);
        let ctx = env.ctx(ComputerPermissionLevel::Automatic);

        let (out, is_error) = env.call(&ctx, "mcp__browser-b1__browser_snapshot").await;
        assert!(!is_error, "a browser read runs at Otomatik: {out}");
        let control = env.agent.computer_control().expect("control is wired");
        let table = control
            .browser_elements(&ctx.bot_id)
            .expect("the snapshot must record a table");
        assert_eq!(table.server_id, "browser-b1");
        assert_eq!(
            table
                .elements
                .iter()
                .map(|element| (element.element_token.as_str(), element.name.as_deref()))
                .collect::<Vec<_>>(),
            vec![("e5", Some("Sil")), ("e6", Some("Ara"))]
        );

        // `e5` resolves to "Sil": a delete class, so Otomatik asks even with
        // a `low` claim — the resolution, not the tool name, is what asked.
        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b1__browser_click",
                json!({ "ref": "e5", "risk": "low" }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "the delete ref asks: {result:?}"
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].reason, "hard_class");
        assert_eq!(rows[0].hard_class.as_deref(), Some("delete"));

        // `e6` resolves to "Ara": a neutral target, so the same mode passes
        // with the same claim. Both directions prove the table is what
        // decided, not a fallback.
        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b1__browser_click",
                json!({ "ref": "e6", "risk": "low" }),
            )
            .await;
        assert!(
            matches!(result, Ok(Ok(()))),
            "the neutral resolved ref passes: {result:?}"
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].reason, "automatic_low_risk");
        assert_eq!(rows[0].hard_class, None);
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            ["mcp__browser-b1__browser_snapshot"],
            "only the read ran: both clicks were gate decisions"
        );
    }

    #[tokio::test]
    async fn browser_navigation_invalidates_the_table_and_the_old_ref_asks() {
        // A `ref` from the previous page must never resolve on the new one:
        // navigation empties the slot, so the same ref asks (fail-closed)
        // instead of resolving to a name the page no longer shows.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("browser_table_nav", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(CannedSurface {
            calls: calls.clone(),
            b1_snapshot: "- button \"Ara\" [ref=e5]".to_string(),
            b2_snapshot: String::new(),
        }));
        wire_browser_control(&env);
        let ctx = env.ctx(ComputerPermissionLevel::Automatic);
        let click = "mcp__browser-b1__browser_click";

        env.call(&ctx, "mcp__browser-b1__browser_snapshot").await;
        // Before the navigation the neutral ref passes with a low claim.
        let result = env
            .agent
            .require_computer_action_approval(&ctx, click, json!({ "ref": "e5", "risk": "low" }))
            .await;
        assert!(matches!(result, Ok(Ok(()))), "resolved ref passes: {result:?}");
        let rows = env.audit().await;
        assert_eq!(rows[0].reason, "automatic_low_risk");

        // The navigation is a mutation at Otomatik: it carries its own claim.
        let (out, is_error) = env
            .call_with(
                &ctx,
                "mcp__browser-b1__browser_navigate",
                json!({ "url": "https://example.invalid/", "risk": "low" }),
            )
            .await;
        assert!(!is_error, "navigate runs: {out}");
        let control = env.agent.computer_control().expect("control is wired");
        let table = control
            .browser_elements(&ctx.bot_id)
            .expect("the slot stays server-scoped");
        assert_eq!(table.server_id, "browser-b1");
        assert!(
            table.elements.is_empty(),
            "a page change must invalidate every old ref: {table:?}"
        );

        // The old ref now proves nothing: it asks with `unresolved_target`.
        let result = env
            .agent
            .require_computer_action_approval(&ctx, click, json!({ "ref": "e5", "risk": "low" }))
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "a stale ref asks: {result:?}"
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].reason, "unresolved_target");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn an_unparseable_snapshot_leaves_no_table_and_the_ref_asks() {
        // Fail-closed: a snapshot this parser cannot read records nothing,
        // so the click has no name to classify and asks.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("browser_table_junk", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(CannedSurface {
            calls: calls.clone(),
            b1_snapshot: "snapshot unavailable: no elements here".to_string(),
            b2_snapshot: String::new(),
        }));
        wire_browser_control(&env);
        let ctx = env.ctx(ComputerPermissionLevel::Automatic);

        let (out, is_error) = env.call(&ctx, "mcp__browser-b1__browser_snapshot").await;
        assert!(!is_error, "the read itself succeeded: {out}");
        let control = env.agent.computer_control().expect("control is wired");
        let table = control
            .browser_elements(&ctx.bot_id)
            .expect("an empty table is still recorded");
        assert!(
            table.elements.is_empty(),
            "nothing was provable, so nothing was recorded: {table:?}"
        );

        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b1__browser_click",
                json!({ "ref": "e5", "risk": "low" }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "an unprovable ref asks: {result:?}"
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].reason, "unresolved_target");
    }

    #[tokio::test]
    async fn browser_tables_are_scoped_to_their_own_server() {
        // Two browser clones on one bot: the last table belongs to the server
        // that produced it, so neither clone can resolve the other's `ref`s
        // (the resolver filters by `server_id`).
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("browser_table_scope", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(CannedSurface {
            calls: calls.clone(),
            b1_snapshot: "- button \"Sil\" [ref=e5]".to_string(),
            b2_snapshot: "- button \"Ara\" [ref=e5]".to_string(),
        }));
        wire_browser_control(&env);
        let mut ctx = env.ctx(ComputerPermissionLevel::Automatic);
        ctx.bot.computer.mcp_servers = vec!["browser-b1".to_string(), "browser-b2".to_string()];

        env.call(&ctx, "mcp__browser-b1__browser_snapshot").await;
        env.call(&ctx, "mcp__browser-b2__browser_snapshot").await;
        let control = env.agent.computer_control().expect("control is wired");
        let table = control.browser_elements(&ctx.bot_id).expect("table");
        assert_eq!(
            table.server_id, "browser-b2",
            "the slot names the server whose page it describes"
        );

        // b1's identical `ref` gets no name from b2's table: it asks.
        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b1__browser_click",
                json!({ "ref": "e5", "risk": "low" }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "another server's table must not resolve this ref: {result:?}"
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].reason, "unresolved_target");

        // b2's own ref resolves (neutral "Ara"), so the claim carries it.
        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__browser-b2__browser_click",
                json!({ "ref": "e5", "risk": "low" }),
            )
            .await;
        assert!(matches!(result, Ok(Ok(()))), "its own ref resolves: {result:?}");
        let rows = env.audit().await;
        assert_eq!(rows[0].reason, "automatic_low_risk");
    }

    #[tokio::test]
    async fn browser_and_general_mcp_calls_keep_their_own_argument_hygiene() {
        // `risk` is KumoBot's gate argument on every computer-surface tool
        // schema now — the Playwright (`browser-`) clones included — so the
        // strip cannot live only in the `computer-` driver arm. The gate, the
        // card and the audit row read it from the ORIGINAL arguments; the
        // provider must never receive it. A general-purpose MCP server is not
        // ours to rewrite: its arguments go out byte-identical.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("arg_hygiene", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingArgsTools {
            calls: calls.clone(),
        }));
        let browser_click = "mcp__browser-b1__browser_click";

        // Half 1: HerŞeyiSor asks; the durable card keeps the claim (and the
        // audit row records it).
        let ask_all = env.ctx(ComputerPermissionLevel::AskAll);
        let result = env
            .agent
            .require_computer_action_approval(
                &ask_all,
                browser_click,
                json!({ "element": "Gönder", "ref": "s1e5", "risk": "low" }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
            "the harness denies the ask: {result:?}"
        );
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].payload["risk"], json!("low"));
        assert_eq!(stored[0].payload["arguments"]["risk"], json!("low"));
        assert_eq!(stored[0].payload["arguments"]["element"], json!("Gönder"));
        let rows = env.audit().await;
        assert_eq!(rows[0].risk, "low");
        assert!(
            calls.lock().unwrap().is_empty(),
            "a denied ask never reaches the provider"
        );

        // Half 2: Açık runs the same call; the provider copy carries no
        // `risk`, while every other key survives — nested objects included
        // (only the top level is KumoBot's).
        let open = env.ctx(ComputerPermissionLevel::Open);
        let (out, is_error) = env
            .call_with(
                &open,
                browser_click,
                json!({
                    "element": "Gönder",
                    "ref": "s1e5",
                    "risk": "low",
                    "nested": { "risk": "keep-me" },
                }),
            )
            .await;
        assert!(!is_error, "Açık runs the browser call: {out}");
        // The guard is scoped: two audits await below, and a `MutexGuard` must
        // not live across an await point.
        let click_args = {
            let recorded = calls.lock().unwrap();
            recorded
                .iter()
                .find(|(name, _)| name == browser_click)
                .map(|(_, args)| args.clone())
                .unwrap_or_else(|| panic!("the browser provider was never called: {recorded:?}"))
        };
        assert!(
            click_args.get("risk").is_none(),
            "the claim must never reach the browser server: {click_args}"
        );
        assert_eq!(click_args["element"], json!("Gönder"));
        assert_eq!(click_args["ref"], json!("s1e5"));
        assert_eq!(
            click_args["nested"]["risk"],
            json!("keep-me"),
            "only the top level is stripped: {click_args}"
        );
        assert_eq!(
            click_args.as_object().unwrap().len(),
            3,
            "nothing else is added or dropped: {click_args}"
        );
        let rows = env.audit().await;
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].reason, "open_mode");
        assert_eq!(rows[0].risk, "low", "the gate still read the claim");

        // Half 3: a general-purpose MCP server owns its own argument
        // namespace — the `risk` field there is not KumoBot's and stays.
        let (out, is_error) = env
            .call_with(
                &open,
                "mcp__github__create_issue",
                json!({ "title": "hi", "risk": "low" }),
            )
            .await;
        assert!(!is_error, "a general MCP call runs ungated: {out}");
        let recorded = calls.lock().unwrap();
        let general_args = recorded
            .iter()
            .find(|(name, _)| name == "mcp__github__create_issue")
            .map(|(_, args)| args.clone())
            .unwrap_or_else(|| panic!("the general provider was never called: {recorded:?}"));
        assert_eq!(
            general_args,
            json!({ "title": "hi", "risk": "low" }),
            "a general MCP call's arguments are not ours to rewrite"
        );
    }

    #[test]
    fn element_names_carry_the_same_sert_sinif_classes_in_both_languages() {
        // The clicked element is the second sert-sınıf source. English and
        // Turkish labels land in the same classes, because the table is
        // shared with the tool-name side; ordinary UI words stay neutral.
        for (name, expected) in [
            ("Gönder", Some(HardClass::Send)),
            ("Gönder ve Kapat", Some(HardClass::Send)),
            ("GÖNDER", Some(HardClass::Send)),
            ("Send", Some(HardClass::Send)),
            ("Submit order", Some(HardClass::Send)),
            // Inflected forms the whole-word table would miss (stem pass).
            ("Gönderme", Some(HardClass::Send)),
            ("Send it", Some(HardClass::Send)),
            ("Sil", Some(HardClass::Delete)),
            // The dotless-I trap: `str::to_lowercase` turns `İ` into
            // `i` + U+0307, so `SİL` would never match `sil`. Pinned here.
            ("SİL", Some(HardClass::Delete)),
            ("SİL VE KAPAT", Some(HardClass::Delete)),
            ("Silmek", Some(HardClass::Delete)),
            ("Delete account", Some(HardClass::Delete)),
            ("Deleted", Some(HardClass::Delete)),
            ("Kaldır", Some(HardClass::Delete)),
            ("Öde", Some(HardClass::Pay)),
            ("Ödemesi", Some(HardClass::Pay)),
            ("Pay now", Some(HardClass::Pay)),
            ("Payment", Some(HardClass::Pay)),
            ("Checkout", Some(HardClass::Pay)),
            // `pay` is a Pay stem, so `Paylaş` must keep its exact Share
            // class instead of folding into Pay.
            ("Paylaş", Some(HardClass::Share)),
            ("Paylaşım", Some(HardClass::Share)),
            ("Share", Some(HardClass::Share)),
            ("Yayınla", Some(HardClass::Publish)),
            ("Publish", Some(HardClass::Publish)),
            ("Onayla", Some(HardClass::Confirm)),
            ("Confirm", Some(HardClass::Confirm)),
            ("Evet", Some(HardClass::Confirm)),
            ("Tamam", Some(HardClass::Confirm)),
            ("Devam", Some(HardClass::Confirm)),
            ("Proceed", Some(HardClass::Confirm)),
            ("ŞİFRE", Some(HardClass::IdentityChange)),
            ("Şifre", Some(HardClass::IdentityChange)),
            ("Parola", Some(HardClass::IdentityChange)),
            ("Giriş", Some(HardClass::IdentityChange)),
            ("Çıkış", Some(HardClass::IdentityChange)),
            ("Oturum", Some(HardClass::IdentityChange)),
            ("Hesap değiştir", Some(HardClass::IdentityChange)),
            ("Change password", Some(HardClass::IdentityChange)),
            ("Ara", None),
            ("Search", None),
            ("Kapat", None),
            // `İPTAL` normalizes to `iptal` — not a confirm, not a class.
            ("İPTAL", None),
            ("İptal", None),
            ("Cancel", None),
            ("Kaydet", None),
            ("Save", None),
            ("", None),
        ] {
            assert_eq!(hard_class_for_element_name(name), expected, "{name}");
        }
        assert_eq!(HardClass::Confirm.token(), "confirm");
    }

    #[tokio::test]
    async fn click_target_name_escalates_to_sert_sinif_at_otomatik() {
        // (d)/(e) The target element name is the sert-sınıf evidence a click
        // tool name cannot carry: "Gönder"/"Sil" ask at Otomatik even though
        // the model claimed `low`, and a neutral "Ara" keeps the claim.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("element_hard_class", approve).await;
        let click = "mcp__computer-y__click";
        let low = json!({ "risk": "low" });

        // The tool name alone proves no class, and this click carries no
        // target evidence here: an unresolved target is asked for a
        // target-carrying tool at Otomatik (fail-closed), which is exactly
        // the case `unresolved_target` exists for.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Automatic, click, &low).gate,
            ComputerActionGate::RequireApproval(GateReason::UnresolvedTarget)
        );
        for (target, token) in [
            ("Gönder", "send"),
            ("Sil", "delete"),
            // The Turkish capital dotted-I trap: `SİL` is the same delete as
            // `Sil`, not an unknown word.
            ("SİL", "delete"),
        ] {
            let verdict = computer_action_gate_with_target(
                ComputerPermissionLevel::Automatic,
                click,
                &low,
                Some(target),
            );
            assert_eq!(
                verdict.gate,
                ComputerActionGate::RequireApproval(GateReason::HardClass),
                "{target} must ask at Otomatik"
            );
            assert_eq!(verdict.hard_class.map(HardClass::token), Some(token));
            assert_eq!(verdict.risk, DeclaredRisk::Low, "the claim is recorded");
        }
        // A resolved, neutral target adds no class and keeps the claim;
        // an unresolved one asks (see the gate test above).
        assert_eq!(
            computer_action_gate_with_target(
                ComputerPermissionLevel::Automatic,
                click,
                &low,
                Some("Ara"),
            )
            .gate,
            ComputerActionGate::AutoAllowAudited(GateReason::AutomaticLowRisk),
            "a neutral resolved target keeps the low claim"
        );
        // Açık stays "ask nothing", even for a sert-sınıf target.
        assert_eq!(
            computer_action_gate_with_target(
                ComputerPermissionLevel::Open,
                click,
                &low,
                Some("Sil"),
            )
            .gate,
            ComputerActionGate::AutoAllowAudited(GateReason::OpenMode)
        );

        // End to end: the label comes from the last observation's element
        // table, not from the model's own arguments.
        let elements = ["Gönder", "Sil", "Ara"]
            .iter()
            .enumerate()
            .map(|(idx, name)| crate::computer_gate::ElementMeta {
                element_token: format!("s1:{idx}"),
                role: "Button".to_string(),
                name: Some((*name).to_string()),
                is_password: false,
                value: None,
            })
            .collect();
        wire_computer_driver(&env, elements);
        let ctx = env.driver_ctx(ComputerPermissionLevel::Automatic);

        for (token, expected_reason, expected_class) in [
            ("s1:0", "hard_class", Some("send")),
            ("s1:1", "hard_class", Some("delete")),
            ("s1:2", "automatic_low_risk", None),
        ] {
            let result = env
                .agent
                .require_computer_action_approval(
                    &ctx,
                    click,
                    json!({ "element_token": token, "risk": "low" }),
                )
                .await;
            if expected_class.is_some() {
                assert!(
                    matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
                    "{token} asks and is denied: {result:?}"
                );
            } else {
                assert!(
                    matches!(result, Ok(Ok(()))),
                    "{token} passes with the low claim: {result:?}"
                );
            }
            let rows = env.audit().await;
            assert_eq!(rows[0].reason, expected_reason, "{token}");
            assert_eq!(rows[0].hard_class.as_deref(), expected_class, "{token}");
            assert_eq!(rows[0].risk, "low", "{token} keeps the claim visible");
        }
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "only the two sert-sınıf targets asked"
        );
    }

    #[tokio::test]
    async fn legacy_sor_and_siki_keep_the_same_asking_behaviour() {
        // (g) Rows written before the three modes carried `sor`/`siki`;
        // both fold onto HerŞeyiSor, so an upgraded database asks exactly
        // where it asked before (and the old two-name asking split is gone
        // rather than duplicated).
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("legacy_levels", approve).await;
        let navigate = "mcp__browser-b1__browser_navigate";

        let mut sor_bot = env.bot.clone();
        sor_bot.computer = serde_json::from_str(
            r#"{"mode":"browser","permission_level":"sor","mcp_servers":["browser-b1"]}"#,
        )
        .unwrap();
        let mut siki_bot = env.bot.clone();
        siki_bot.computer = serde_json::from_str(
            r#"{"mode":"browser","permission_level":"siki","mcp_servers":["browser-b1"]}"#,
        )
        .unwrap();
        assert_eq!(sor_bot.computer.permission_level, siki_bot.computer.permission_level);
        assert_eq!(
            sor_bot.computer.permission_level,
            ComputerPermissionLevel::AskAll
        );

        for bot in [sor_bot, siki_bot] {
            let ctx = TurnContext {
                bot_id: bot.id.clone(),
                bot,
                turn_id: "turn_legacy".into(),
                delegation_depth: 0,
                cancel: crate::CancelToken::default(),
                route_switches: Arc::new(Mutex::new(0)),
            };
            let result = env
                .agent
                .require_computer_action_approval(&ctx, navigate, json!({}))
                .await;
            assert!(
                matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
                "legacy level asks and the harness denies: {result:?}"
            );
        }
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "each legacy level asked once"
        );
        let rows = env.audit().await;
        assert_eq!(rows.len(), 2);
        for row in &rows {
            assert_eq!(row.permission_level, "ask_all");
            assert_eq!(row.decision, "asked_denied");
        }

        // Deliberate behaviour difference, pinned: the read exemption is new
        // (`read_exempt`), so a row that says `sor`/`siki` now lets a
        // computer-surface *read* through without a prompt. A legacy bot
        // therefore sees one prompt fewer per observation window — and the
        // silent pass still leaves an audit row behind, so "it ran without
        // asking" is provable.
        let mut bugun = env.bot.clone();
        bugun.computer = serde_json::from_str(
            r#"{"mode":"computer","permission_level":"sor","mcp_servers":["computer-y"]}"#,
        )
        .unwrap();
        let ctx = TurnContext {
            bot_id: bugun.id.clone(),
            bot: bugun,
            turn_id: "turn_legacy_read".into(),
            delegation_depth: 0,
            cancel: crate::CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        };
        let before = env.audit().await.len();
        let result = env
            .agent
            .require_computer_action_approval(
                &ctx,
                "mcp__computer-y__get_window_state",
                json!({}),
            )
            .await;
        assert!(
            matches!(result, Ok(Ok(()))),
            "a legacy `sor` bot reads without a prompt: {result:?}"
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "the legacy read must not add a prompt"
        );
        let rows = env.audit().await;
        assert_eq!(rows.len(), before + 1, "the silent read pass is audited");
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].reason, "read_exempt");
        assert_eq!(rows[0].permission_level, "ask_all");
        assert_eq!(rows[0].tool_name, "mcp__computer-y__get_window_state");

        // A row stored as `rahat` still reads as Açık (no asking), the
        // behaviour it had.
        let rahat: kumo_proto::ComputerConfig =
            serde_json::from_str(r#"{"permission_level":"rahat"}"#).unwrap();
        assert_eq!(rahat.permission_level, ComputerPermissionLevel::Open);
    }

    /// `Visit` sink collecting every recorded field as `name=value` —
    /// the same capture shape as `kumo-mcp`'s `resolution` tests.
    struct CaptureVisitor(Vec<String>);

    impl tracing::field::Visit for CaptureVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push(format!("{}={value}", field.name()));
        }
    }

    /// Minimal subscriber capturing every event, for audit-line assertions
    /// without a `tracing-subscriber` dependency or process-env mutation.
    struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for CaptureSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = CaptureVisitor(Vec::new());
            event.record(&mut visitor);
            if let Ok(mut events) = self.0.lock() {
                events.extend(visitor.0);
            }
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    // Thread-local tracing subscriber: the audit line must be emitted on
    // the thread that installed the capture.
    #[tokio::test(flavor = "current_thread")]
    async fn auto_allow_writes_a_durable_audit_row_and_keeps_the_tracing_line() {
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("audit", approve).await;
        let navigate = "mcp__browser-b1__browser_navigate";
        let mut ctx = env.ctx(ComputerPermissionLevel::Open);
        ctx.bot.computer.browser_profile = BrowserProfileKind::Real;

        let events = Arc::new(Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(CaptureSubscriber(events.clone()));
        let result = env
            .agent
            .require_computer_action_approval(&ctx, navigate, json!({ "risk": "low" }))
            .await;
        drop(guard);

        assert!(
            matches!(result, Ok(Ok(()))),
            "Açık auto-allows: {result:?}"
        );
        let captured = events.lock().unwrap().clone();
        let joined = captured.join(" ");
        for expected in [
            ctx.bot.id.as_str(),
            "server_id=browser-b1",
            "tool_name=mcp__browser-b1__browser_navigate",
            "permission_level=open",
            "decision=auto_allow",
            "reason=open_mode",
            "risk=low",
            "profile_kind=real",
            "hard_class=",
        ] {
            assert!(
                joined.contains(expected),
                "audit capture must contain {expected:?}: {captured:?}"
            );
        }
        // The live line is not the record: the durable row is, and it carries
        // the same evidence.
        let rows = env.audit().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].profile_kind, "real");
        assert_eq!(rows[0].risk, "low");
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            0,
            "the audited auto-allow must not create an approval"
        );
    }

    #[tokio::test]
    async fn seeded_stored_policy_never_skips_the_computer_action_prompt() {
        let approve = Arc::new(AtomicBool::new(true));
        let env = ComputerGateEnv::new("seeded_policy", approve.clone()).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));

        let navigate = "mcp__browser-b1__browser_navigate";
        let ctx = env.ctx(ComputerPermissionLevel::AskAll);

        // Seed a patternless (permits-everything) durable policy for the
        // exact tool. First prove the seed is live — the same candidate
        // the manual-policy consult would use (`policy_candidate` of the
        // computer payload is empty) — so a skip would be visible if the
        // ComputerAction exclusion at the gate regressed.
        env.agent
            .set_tool_policy(Some(&ctx.bot.id), navigate, "always", None)
            .await
            .unwrap();
        assert!(
            env.agent.tool_policy_allows(&ctx, navigate, "").await,
            "seeded patternless policy must be live for this bot/tool"
        );

        // Approved at the gate: the call still prompts (prompted=1) and
        // only then reaches the provider.
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(!is_error, "approved call runs: {out}");
        assert_eq!(calls.lock().unwrap().as_slice(), [navigate]);
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            1,
            "a stored policy must not skip the first prompt"
        );

        // Second identical call asks again — an "always" outcome on the
        // first can never skip a later ComputerAction prompt.
        approve.store(false, Ordering::SeqCst);
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(
            is_error && out.contains("denied"),
            "second call denied: {out}"
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            2,
            "every ComputerAction call re-asks despite the seeded policy"
        );
        assert_eq!(
            calls.lock().unwrap().len(),
            1,
            "the denied second call must not reach the provider"
        );
    }

    #[test]
    fn approval_wait_deadline_maps_kinds_and_timeouts() {
        let fallback = Duration::from_secs(300);
        // ComputerAction: the bot's own snapshot rules — `None` is an
        // indefinite wait (no deadline at all), a value is that many
        // seconds.
        assert_eq!(
            approval_wait_deadline(ApprovalKind::ComputerAction, None, fallback),
            None,
            "indefinite computer wait has no deadline"
        );
        assert_eq!(
            approval_wait_deadline(ApprovalKind::ComputerAction, Some(60), fallback),
            Some(Duration::from_secs(60))
        );
        // Every other kind keeps the loop-wide fallback untouched,
        // whatever the computer setting says.
        for kind in [
            ApprovalKind::ShellExec,
            ApprovalKind::FsWrite,
            ApprovalKind::PluginPermission,
            ApprovalKind::Custom,
        ] {
            for secs in [None, Some(60)] {
                assert_eq!(
                    approval_wait_deadline(kind, secs, fallback),
                    Some(fallback),
                    "{kind:?} with computer timeout {secs:?} keeps the fallback"
                );
            }
        }
    }

    #[test]
    fn approval_timeout_denial_line_is_honest_and_single_line() {
        let line = approval_timeout_denial(60, "apr_x");
        assert_eq!(
            line,
            "onay zaman aşımı (60 sn) — işlem reddedildi (approval_id=apr_x)"
        );
        assert!(!line.contains('\n'), "one line, like every denial: {line}");
    }

    #[tokio::test]
    async fn computer_action_approval_timeout_denies_and_records_the_decision() {
        // O4 end to end: nobody answers the prompt, so the bot's own
        // finite timeout ends the wait as a recorded denial — the
        // caller gets the honest one-liner, never a dispatch.
        let env = ComputerGateEnv::new_silent("timeout").await;
        let mut ctx = env.ctx(ComputerPermissionLevel::AskAll);
        // 1 sn instead of the store minimum (5 sn): the gate takes the
        // config snapshot as-is; range validation is the store's job.
        ctx.bot.computer.approval_timeout_secs = Some(1);

        let result = env
            .agent
            .require_computer_action_approval(&ctx, "mcp__browser-b1__browser_navigate", json!({}))
            .await;
        match &result {
            Ok(Err(text)) => {
                assert!(text.contains("zaman aşımı"), "honest timeout text: {text}");
                assert!(text.contains("1 sn"), "the waited span is named: {text}");
                assert!(text.contains("reddedildi"), "denied, not expired: {text}");
                assert!(!text.contains('\n'), "one line: {text}");
            }
            other => panic!("timeout must resolve as a denial, got {other:?}"),
        }
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);

        // The audit trail: one row, Denied (not Expired), decided by
        // the timeout itself.
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, ApprovalKind::ComputerAction);
        assert_eq!(
            stored[0].status,
            ApprovalStatus::Denied,
            "expiry records a denial through decide, not an expire"
        );
        assert_eq!(
            stored[0].decided_by.as_deref(),
            Some("approval_timeout"),
            "the row names what denied it"
        );
    }

    #[tokio::test]
    async fn late_decision_after_approval_timeout_replays_the_denial() {
        // First winner keeps the row: a user decision landing after
        // the timeout is an idempotent replay of the denial — it can
        // neither flip the outcome nor mint a durable grant.
        let env = ComputerGateEnv::new_silent("timeout_replay").await;
        let mut ctx = env.ctx(ComputerPermissionLevel::AskAll);
        ctx.bot.computer.approval_timeout_secs = Some(1);

        let result = env
            .agent
            .require_computer_action_approval(&ctx, "mcp__browser-b1__browser_navigate", json!({}))
            .await;
        assert!(
            matches!(&result, Ok(Err(text)) if text.contains("zaman aşımı")),
            "the wait ended by timeout: {result:?}"
        );

        let stored = env.gate.list(None).await.unwrap();
        let resp = env
            .gate
            .decide(
                &stored[0].id,
                DecideApprovalRequest {
                    decision: kumo_proto::ApprovalDecision::Approve,
                    decided_by: "late-user".into(),
                    reason: None,
                    always: true,
                },
            )
            .await
            .unwrap();
        assert!(
            resp.idempotent_replay,
            "late decide replays the timeout denial"
        );
        assert_eq!(resp.approval.status, ApprovalStatus::Denied);
        assert!(!resp.always, "a replay never creates a durable grant");
        assert_eq!(
            resp.approval.decided_by.as_deref(),
            Some("approval_timeout")
        );
    }

    #[tokio::test]
    async fn finite_approval_timeout_still_allows_a_prompt_approval() {
        // A finite timeout only bounds the wait; a decision inside
        // the window resolves exactly as before.
        let env = ComputerGateEnv::new("finite_ok", Arc::new(AtomicBool::new(true))).await;
        let mut ctx = env.ctx(ComputerPermissionLevel::AskAll);
        ctx.bot.computer.approval_timeout_secs = Some(60);

        let result = env
            .agent
            .require_computer_action_approval(&ctx, "mcp__browser-b1__browser_navigate", json!({}))
            .await;
        assert!(
            matches!(result, Ok(Ok(()))),
            "prompt approval runs: {result:?}"
        );
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn automatic_reads_pass_without_a_risk_claim() {
        // Owner decision: reads are exempt in EVERY mode, Otomatik included —
        // and it must be, because reading tools publish no `risk` argument
        // (only mutating tools do). A "no claim asks" rule applied to them
        // would prompt on every screen observation and stop the bot.
        let no_claim = json!({});
        for tool in [
            "mcp__computer-y__get_window_state",
            "mcp__computer-y__list_windows",
            "mcp__computer-y__clipboard_read",
            "mcp__computer-y__wait_for_change",
            "mcp__browser-b1__browser_snapshot",
            "mcp__browser-b1__browser_take_screenshot",
        ] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::Automatic, tool, &no_claim).gate,
                ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt),
                "{tool} is a read: it must never ask at Otomatik"
            );
        }
        // A stray claim on a read (an undeclared field the model can still
        // send) does not turn the exemption into a prompt: the read decision
        // comes first, and the claim is still recorded for the audit row.
        let verdict = computer_action_gate(
            ComputerPermissionLevel::Automatic,
            "mcp__computer-y__get_window_state",
            &json!({ "risk": "high" }),
        );
        assert_eq!(
            verdict.gate,
            ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt)
        );
        assert_eq!(
            verdict.risk,
            DeclaredRisk::High,
            "the stray claim stays visible in the row"
        );
    }

    #[test]
    fn automatic_actions_without_a_claim_still_ask() {
        // The exemption is about reads, never about the mode: a mutating call
        // with no claim still asks at Otomatik.
        let no_claim = json!({});
        assert_eq!(
            computer_action_gate(
                ComputerPermissionLevel::Automatic,
                "mcp__browser-b1__browser_navigate",
                &no_claim,
            )
            .gate,
            ComputerActionGate::RequireApproval(GateReason::AutomaticUnclaimedRisk)
        );
        // A click with a *resolved* neutral target isolates the claim rule
        // from the unresolved-target rule: still asks without a claim, and
        // passes with an explicit `low`.
        assert_eq!(
            computer_action_gate_with_target(
                ComputerPermissionLevel::Automatic,
                "mcp__computer-y__click",
                &no_claim,
                Some("Ara"),
            )
            .gate,
            ComputerActionGate::RequireApproval(GateReason::AutomaticUnclaimedRisk)
        );
        assert_eq!(
            computer_action_gate_with_target(
                ComputerPermissionLevel::Automatic,
                "mcp__computer-y__click",
                &json!({ "risk": "low" }),
                Some("Ara"),
            )
            .gate,
            ComputerActionGate::AutoAllowAudited(GateReason::AutomaticLowRisk)
        );
    }

    #[tokio::test]
    async fn automatic_reads_are_audited_without_asking_anyone() {
        // End to end: nobody is prompted, the read passes, and the silent
        // pass leaves a `read_exempt` row behind — the same contract
        // HerŞeyiSor has, now in every mode.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("automatic_reads", approve).await;
        let ctx = env.ctx(ComputerPermissionLevel::Automatic);

        for tool in [
            "mcp__computer-y__get_window_state",
            "mcp__browser-b1__browser_snapshot",
            "mcp__computer-y__wait_for_change",
        ] {
            let result = env
                .agent
                .require_computer_action_approval(&ctx, tool, json!({}))
                .await;
            let passed = matches!(result, Ok(Ok(())));
            assert!(passed, "{tool} passes at Otomatik: {result:?}");
            assert_eq!(
                env.prompted.load(Ordering::SeqCst),
                0,
                "{tool} must not prompt at Otomatik"
            );
        }

        let rows = env.audit().await;
        assert_eq!(rows.len(), 3, "every read pass is audited: {rows:?}");
        for row in &rows {
            assert_eq!(row.decision, "auto_allow");
            assert_eq!(row.reason, "read_exempt");
            assert_eq!(row.permission_level, "automatic");
            assert_eq!(row.risk, "none");
            assert_eq!(row.hard_class, None);
        }
        assert!(
            env.gate.list(None).await.unwrap().is_empty(),
            "a read exemption never creates an approval row"
        );
    }

    #[test]
    fn automatic_unresolved_target_asks_for_target_carrying_tools() {
        // Item: an element-level baseline is only as wide as the tools whose
        // target it can read. A tool whose whole effect is "press/press Enter
        // on / batch that element" must not pass Otomatik on an unproven
        // target: `None` asks (`unresolved_target`), a resolved neutral name
        // keeps the low claim, and a resolved sert-sınıf name asks with its
        // class.
        let low = json!({ "risk": "low" });
        let click = "mcp__computer-y__click";
        let neutral = Some("Ara");

        // Unresolved (no token, no label, stale/unwired control): asks.
        assert_eq!(
            computer_action_gate_with_target(
                ComputerPermissionLevel::Automatic,
                click,
                &low,
                None,
            )
            .gate,
            ComputerActionGate::RequireApproval(GateReason::UnresolvedTarget),
            "an unresolved click target must ask at Otomatik"
        );
        // The tool-name-only entry point is the same gate: same verdict.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Automatic, click, &low).gate,
            ComputerActionGate::RequireApproval(GateReason::UnresolvedTarget)
        );
        // The whole target-carrying family, including the browser clone, the
        // key presses and the batch synthesizer.
        for tool in [
            "mcp__computer-y__click",
            "mcp__computer-y__double_click",
            "mcp__computer-y__right_click",
            "mcp__browser-b1__browser_click",
            "mcp__computer-y__press_key",
            "mcp__computer-y__hotkey",
            "mcp__computer-y__batch_actions",
        ] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::Automatic, tool, &low).gate,
                ComputerActionGate::RequireApproval(GateReason::UnresolvedTarget),
                "{tool} needs a resolved target"
            );
        }
        // A tool that does not depend on a target keeps the low claim: a
        // navigation's effect is in its arguments, not in an element name.
        for tool in [
            "mcp__browser-b1__browser_navigate",
            "mcp__computer-y__type_text",
            "mcp__computer-y__launch_app",
        ] {
            assert_eq!(
                computer_action_gate(ComputerPermissionLevel::Automatic, tool, &low).gate,
                ComputerActionGate::AutoAllowAudited(GateReason::AutomaticLowRisk),
                "{tool} does not need a target"
            );
        }

        // Resolved targets: neutral passes, sert-sınıf asks.
        assert_eq!(
            computer_action_gate_with_target(
                ComputerPermissionLevel::Automatic,
                click,
                &low,
                neutral,
            )
            .gate,
            ComputerActionGate::AutoAllowAudited(GateReason::AutomaticLowRisk)
        );
        for target in ["SİL", "Gönder", "Ödeme"] {
            assert_eq!(
                computer_action_gate_with_target(
                    ComputerPermissionLevel::Automatic,
                    click,
                    &low,
                    Some(target),
                )
                .gate,
                ComputerActionGate::RequireApproval(GateReason::HardClass),
                "{target} asks with its class"
            );
        }
        // Açık and HerŞeyiSor are untouched by this rule: Açık asks nothing,
        // and HerŞeyiSor already asked for every mutation.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Open, click, &json!({})).gate,
            ComputerActionGate::AutoAllowAudited(GateReason::OpenMode)
        );
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::AskAll, click, &low).gate,
            ComputerActionGate::RequireApproval(GateReason::AskAllAction)
        );
    }

    #[test]
    fn synthetic_read_exemption_is_scoped_to_the_computer_surface() {
        // A KumoBot synthetic read is served by the `computer-`
        // middleware/relay; the exemption must not travel with the name. A
        // `browser-` or general server that publishes `wait_for_change` /
        // `list_screens` gets no read pass from it.
        for tool in ["wait_for_change", "wait_for_window", "list_screens"] {
            assert!(
                is_computer_read_tool("computer-y", &format!("mcp__computer-y__{tool}")),
                "{tool} on a computer- server is a read"
            );
            assert!(
                !is_computer_read_tool("browser-b1", &format!("mcp__browser-b1__{tool}")),
                "{tool} on a browser- server is not proven a read"
            );
            assert!(
                !is_computer_read_tool("github", &format!("mcp__github__{tool}")),
                "{tool} on a general server is not proven a read"
            );
        }
        // End to end through the gate: a browser- server's same-named
        // synthetic now asks under HerŞeyiSor instead of passing.
        assert_eq!(
            computer_action_gate(
                ComputerPermissionLevel::AskAll,
                "mcp__browser-b1__wait_for_change",
                &json!({}),
            )
            .gate,
            ComputerActionGate::RequireApproval(GateReason::AskAllAction)
        );
        // A real browser read is still exempt, and so is the computer-
        // synthetic read: the scoping narrows nothing else.
        assert_eq!(
            computer_action_gate(
                ComputerPermissionLevel::AskAll,
                "mcp__browser-b1__browser_snapshot",
                &json!({}),
            )
            .gate,
            ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt)
        );
        assert_eq!(
            computer_action_gate(
                ComputerPermissionLevel::AskAll,
                "mcp__computer-y__wait_for_change",
                &json!({}),
            )
            .gate,
            ComputerActionGate::AutoAllowAudited(GateReason::ReadExempt)
        );
    }

    #[test]
    fn every_gate_reason_names_a_real_audit_token() {
        // Item: the audit row's `reason` used to fall back to the unreachable
        // text `not_computer_surface`. The cause now comes from the gate arm
        // itself, so every reachable cause has its own token — and no token
        // is empty, duplicated or the old placeholder.
        let reasons = [
            GateReason::OpenMode,
            GateReason::ReadExempt,
            GateReason::AutomaticLowRisk,
            GateReason::AskAllAction,
            GateReason::AutomaticHighRisk,
            GateReason::AutomaticUnclaimedRisk,
            GateReason::UnresolvedTarget,
            GateReason::HardClass,
            GateReason::GoalStepDelegated,
        ];
        let tokens: Vec<&str> = reasons.iter().map(|reason| reason.token()).collect();
        let mut unique = tokens.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), tokens.len(), "tokens: {tokens:?}");
        assert!(
            tokens.iter().all(|token| !token.is_empty()),
            "tokens: {tokens:?}"
        );
        assert!(
            !tokens.contains(&"not_computer_surface"),
            "no unreachable placeholder cause: {tokens:?}"
        );
        assert_eq!(GateReason::AutomaticUnclaimedRisk.token(), "automatic_unclaimed_risk");
        assert_eq!(GateReason::UnresolvedTarget.token(), "unresolved_target");
    }

    #[test]
    fn only_the_goal_step_synthetic_is_exempt_from_the_risk_claim() {
        const GOAL: &str = "mcp__computer-ccddeeff__computer_goal_step";
        // Otomatik + no claim: the goal call passes (audited), because its
        // announced schema has no `risk` argument and every click it fires is
        // gated on its own.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Automatic, GOAL, &json!({})).gate,
            ComputerActionGate::AutoAllowAudited(GateReason::GoalStepDelegated)
        );
        assert_eq!(
            GateReason::GoalStepDelegated.token(),
            "goal_step_delegated"
        );

        // Every other claimless mutation still asks: the exemption is one name.
        for name in [
            "mcp__computer-ccddeeff__click",
            "mcp__computer-ccddeeff__batch_actions",
            "mcp__computer-ccddeeff__double_click",
            "mcp__browser-b1__browser_click",
            // The same tool name on a non-`computer-` surface is not the
            // synthetic, so it gets no exemption.
            "mcp__browser-b1__computer_goal_step",
        ] {
            let gate =
                computer_action_gate(ComputerPermissionLevel::Automatic, name, &json!({})).gate;
            assert!(
                matches!(gate, ComputerActionGate::RequireApproval(reason) if reason != GateReason::GoalStepDelegated),
                "{name} must not take the goal-step exemption: {gate:?}"
            );
        }
        // A general-purpose server's same-named tool never reaches this gate.
        assert_eq!(
            computer_action_gate(
                ComputerPermissionLevel::Automatic,
                "mcp__github__computer_goal_step",
                &json!({})
            )
            .gate,
            ComputerActionGate::NotComputerSurface
        );

        // HerŞeyiSor still asks for the goal call: the exemption is the
        // Otomatik *claim* rule, not a read-style silent pass.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::AskAll, GOAL, &json!({})).gate,
            ComputerActionGate::RequireApproval(GateReason::AskAllAction)
        );
        // Açık mode auto-allows with its own reason, not this one.
        assert_eq!(
            computer_action_gate(ComputerPermissionLevel::Open, GOAL, &json!({})).gate,
            ComputerActionGate::AutoAllowAudited(GateReason::OpenMode)
        );
    }

    #[test]
    fn audit_unavailable_denial_line_is_the_pinned_rejection_text() {
        // The fail-closed text is model-visible and must stay one honest
        // line: what happened (denied) and why (the audit record).
        let line = audit_unavailable_denial("no such table: computer_action_audit");
        assert_eq!(
            line,
            "computer action denied: the audit record could not be written \
             (no such table: computer_action_audit)"
        );
        assert!(!line.contains('\n'), "one line, like every denial: {line}");
    }

    #[tokio::test]
    async fn audit_write_failure_denies_the_silent_pass_instead_of_running_it() {
        // The audit row is a precondition of every unasked decision. With the
        // table gone the store fails for real ("no such table"), and the
        // auto-allow branch must refuse the call rather than run it
        // unrecorded — in Açık mode and in the shell gate alike.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("audit_unwritable", approve).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));
        let navigate = "mcp__browser-b1__browser_navigate";
        let ctx = env.ctx(ComputerPermissionLevel::Open);

        // First prove the same call passes while the table exists, so the
        // refusal below is the store failure and nothing else.
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(!is_error, "audited pass: {out}");
        assert_eq!(env.audit().await.len(), 1);

        env.break_audit_table();

        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(is_error, "an unwritable audit must deny the call: {out}");
        assert!(
            out.starts_with("computer action denied: the audit record could not be written"),
            "the pinned denial text: {out}"
        );
        assert!(!out.contains('\n'), "one line: {out}");
        assert_eq!(
            calls.lock().unwrap().len(),
            1,
            "only the first (recorded) call reached the provider: {:?}",
            calls.lock().unwrap()
        );
        assert_eq!(
            env.prompted.load(Ordering::SeqCst),
            0,
            "Açık still asks nobody — it refuses instead"
        );

        // The shell gate (Açık, `shell_exec`) fails closed on the same rule.
        let result = env
            .agent
            .require_shell_exec_approval(
                &ctx,
                "Run shell command: echo hi".to_string(),
                json!({ "command": "echo hi" }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(text)) if text.contains("audit record could not be written")),
            "an unrecorded silent shell run is denied: {result:?}"
        );

        // And the builtin shell_job gate (Açık) too.
        let result = env
            .agent
            .require_shell_job_audit(
                &ctx,
                "Background shell job 'job_1' (action: kill)".to_string(),
                json!({ "job_id": "job_1", "action": "kill" }),
            )
            .await;
        assert!(
            matches!(&result, Ok(Err(text)) if text.contains("audit record could not be written")),
            "an unrecorded shell_job is denied: {result:?}"
        );
    }

    #[tokio::test]
    async fn audit_write_failure_denies_an_answered_ask_but_keeps_it_a_denial() {
        // The asking branch writes the outcome row after the user decided.
        // When that write fails, an answered ask still cannot run: approved or
        // denied, it comes back as the pinned denial text.
        let env = ComputerGateEnv::new("audit_unwritable_ask", Arc::new(AtomicBool::new(true))).await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        env.agent.set_external_tools(Arc::new(RecordingTools {
            calls: calls.clone(),
        }));
        let navigate = "mcp__browser-b1__browser_navigate";
        let ctx = env.ctx(ComputerPermissionLevel::AskAll);

        env.break_audit_table();
        let (out, is_error) = env.call(&ctx, navigate).await;
        assert!(
            is_error && out.contains("audit record could not be written"),
            "an approved-but-unrecorded action is denied: {out}"
        );
        assert!(
            calls.lock().unwrap().is_empty(),
            "the provider must never run: {:?}",
            calls.lock().unwrap()
        );
        // The user really was asked (the approver approved), so this is the
        // audit that failed — not a skipped prompt.
        assert_eq!(env.prompted.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cancelled_turn_stays_a_turn_error_even_when_the_audit_is_unwritable() {
        // A cancelled turn is not "the user said no": the AgentError must
        // travel up unchanged. The audit failure is logged, never turned into
        // an ordinary tool denial that would hide the cancellation.
        //
        // The harness approver is silent here on purpose: a concurrent "deny"
        // would race the cancel arm, and this test is about the cancellation
        // path, not about who wins a prompt.
        let env = ComputerGateEnv::new_silent("cancel_unwritable").await;
        let ctx = env.ctx(ComputerPermissionLevel::AskAll);
        ctx.cancel.cancel();
        env.break_audit_table();

        let result = env
            .agent
            .require_computer_action_approval(&ctx, "mcp__browser-b1__browser_navigate", json!({}))
            .await;
        match result {
            Err(crate::AgentError::Cancelled(turn_id)) => {
                assert_eq!(turn_id, ctx.turn_id, "the cancelled turn is named")
            }
            other => panic!("cancellation must stay an AgentError, got {other:?}"),
        }
        // The wait was interrupted, so the queued prompt is Expired — never
        // approved, so the action could not have run.
        let stored = env.gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1, "the ask was created before cancellation");
        assert_eq!(stored[0].status, ApprovalStatus::Expired);
        assert_eq!(stored[0].decided_by.as_deref(), Some("cancelled"));
    }

    #[tokio::test]
    async fn shell_job_asks_in_the_asking_modes_and_is_audited_in_open() {
        // `shell_job` was the one shell-shaped tool with neither a prompt nor
        // an audit row. It is now the sert-sınıf shell class like
        // `shell_exec`: Açık runs it and records it, HerŞeyiSor/Otomatik ask.
        let approve = Arc::new(AtomicBool::new(false));
        let env = ComputerGateEnv::new("shell_job", approve).await;
        let summary = "Background shell job 'job_1' (action: kill)".to_string();
        let args = json!({ "job_id": "job_1", "action": "kill" });

        let ctx = env.ctx(ComputerPermissionLevel::Open);
        let result = env
            .agent
            .require_shell_job_audit(&ctx, summary.clone(), args.clone())
            .await;
        assert!(matches!(result, Ok(Ok(()))), "Açık never asks: {result:?}");
        assert_eq!(env.prompted.load(Ordering::SeqCst), 0);
        assert!(
            env.gate.list(None).await.unwrap().is_empty(),
            "Açık must not mint an approval row"
        );
        let rows = env.audit().await;
        assert_eq!(rows.len(), 1, "the silent job call is recorded: {rows:?}");
        assert_eq!(rows[0].decision, "auto_allow");
        assert_eq!(rows[0].reason, "open_mode");
        assert_eq!(rows[0].permission_level, "open");
        assert_eq!(rows[0].server_id, "", "builtin gate marks an empty server");
        assert_eq!(rows[0].tool_name, "shell_job");
        assert_eq!(rows[0].hard_class.as_deref(), Some("shell"));
        assert_eq!(rows[0].risk, "none");

        // The asking modes keep the prompt, and the harness denies it.
        for (level, expected_prompts) in [
            (ComputerPermissionLevel::AskAll, 1),
            (ComputerPermissionLevel::Automatic, 2),
        ] {
            let ctx = env.ctx(level);
            let result = env
                .agent
                .require_shell_job_audit(&ctx, summary.clone(), args.clone())
                .await;
            assert!(
                matches!(&result, Ok(Err(denied)) if denied.contains("denied")),
                "{level:?} asks: {result:?}"
            );
            assert_eq!(env.prompted.load(Ordering::SeqCst), expected_prompts);
            assert_eq!(
                env.audit().await.len(),
                1,
                "{level:?} asks through the approval row, not the audit table"
            );
        }
    }
}
