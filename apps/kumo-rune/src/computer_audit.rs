//! Presentation of the durable computer-action audit rows (bot panel ->
//! Bilgisayar -> Denetim kaydı).
//!
//! A stored row is turned into the five things the user reads on one
//! decision: **when**, **which mode**, **which tool**, **what happened** and
//! **why**. The words themselves come from `computer_labels` (the one
//! dictionary); this module only decides how a raw stored token becomes that
//! text, and every function is pure so the row's wording is testable without
//! a runtime.
//!
//! Two conversion rules hold everywhere here:
//!
//! - A stamp the store minted (`RFC3339` UTC) is read as day and time; an
//!   unparseable stamp passes through unchanged rather than becoming a
//!   guessed date.
//! - A token this build does not know yet stays visible verbatim: a stored
//!   decision is a fact, and a fact is never dropped for being new.

use kumo_client::ComputerAuditEntry;

use crate::computer_labels;

/// Which tone the decision badge wears. Colour is functional here (DESIGN
/// §3): the audit exists so the user can tell at a glance whether an action
/// ran unanswered, was approved, was refused, or never settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuditDecisionTone {
    /// `auto_allow` — the bot acted and nobody was asked. The case the
    /// audit trail exists for.
    Passed,
    /// `asked_approved` — the user said yes.
    Approved,
    /// `asked_denied` — the user (or the timeout) said no.
    Denied,
    /// `ask_interrupted` — the ask never settled; the action never ran.
    Interrupted,
}

/// Tone of one stored decision token, `None` for a token this build does
/// not know (the row then keeps its neutral ink and its raw word).
pub(crate) fn decision_tone(token: &str) -> Option<AuditDecisionTone> {
    match token.trim() {
        "auto_allow" => Some(AuditDecisionTone::Passed),
        "asked_approved" => Some(AuditDecisionTone::Approved),
        "asked_denied" => Some(AuditDecisionTone::Denied),
        "ask_interrupted" => Some(AuditDecisionTone::Interrupted),
        _ => None,
    }
}

/// The stamp line of one row: `"GG.AA SS:DD"` read from the stored
/// `RFC3339` UTC string (the store mints it on insert). Anything that does
/// not carry a `YYYY-MM-DDTHH:MM` head is returned trimmed and unchanged —
/// the list then shows what was stored, never a fabricated date.
pub(crate) fn audit_stamp_label(created_at: &str) -> String {
    let raw = created_at.trim();
    let Some((date, time)) = raw.split_once('T') else {
        return raw.to_string();
    };
    let Some(day) = compact_day(date) else {
        return raw.to_string();
    };
    let Some(hhmm) = compact_time(time) else {
        return raw.to_string();
    };
    format!("{day} {hhmm}")
}

/// `YYYY-MM-DD` -> `GG.AA` (the year is dropped inside a recent decision
/// list; different years are still told apart by the day/month pair plus
/// the full stamp in the row's own tooltip-free list header).
fn compact_day(date: &str) -> Option<String> {
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    let month_number: u32 = month.parse().ok()?;
    let day_number: u32 = day.parse().ok()?;
    if !(1..=12).contains(&month_number) || !(1..=31).contains(&day_number) {
        return None;
    }
    Some(format!("{day}.{month}"))
}

/// `HH:MM[:SS…]` -> `HH:MM`, requiring a real clock time.
fn compact_time(time: &str) -> Option<String> {
    let hhmm = time.get(..5)?;
    let mut parts = hhmm.split(':');
    let hour = parts.next()?;
    let minute = parts.next()?;
    if parts.next().is_some() || hour.len() != 2 || minute.len() != 2 {
        return None;
    }
    if hour.parse::<u32>().ok()? > 23 || minute.parse::<u32>().ok()? > 59 {
        return None;
    }
    Some(hhmm.to_string())
}

/// The tool name as the user recognizes it: an exposed MCP name
/// (`mcp__<server_id>__<tool>`) drops its wrapper, and known semantic
/// computer tools map through `computer_labels::semantic_tool_label`.
/// Anything else — a builtin name, an id with an unexpected shape —
/// stays verbatim as stored.
pub(crate) fn audit_tool_label(tool_name: &str) -> String {
    let trimmed = tool_name.trim();
    let bare = if let Some(rest) = trimmed.strip_prefix("mcp__") {
        if let Some((server_id, tool)) = rest.rsplit_once("__") {
            let tool = tool.trim();
            if !server_id.trim().is_empty() && !tool.is_empty() {
                tool
            } else {
                trimmed
            }
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    computer_labels::semantic_tool_label(bare)
}

/// Why the gate decided, in one line: the reason, plus the sert-sınıf class
/// when the tool name carried one. A `hard_class` reason already names the
/// class, so that pair reads as one phrase (`"Sert sınıf: gönder"`) instead
/// of saying it twice.
pub(crate) fn audit_why_label(reason: &str, hard_class: Option<&str>) -> String {
    let reason_label = computer_labels::audit_reason_label(reason);
    let Some(class) = hard_class.map(str::trim).filter(|c| !c.is_empty()) else {
        return reason_label;
    };
    let class_label = computer_labels::audit_hard_class_label(class);
    if reason.trim() == "hard_class" {
        format!("{reason_label}: {class_label}")
    } else {
        format!("{reason_label} · sert sınıf: {class_label}")
    }
}

/// One row's four text fields, already in words (the decision badge
/// renders `entry.decision` directly via `audit_decision_label`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuditRowText {
    pub stamp: String,
    pub mode: String,
    pub tool: String,
    pub why: String,
}

/// Turns one stored row into the four text fields the row renders.
pub(crate) fn row_text(entry: &ComputerAuditEntry) -> AuditRowText {
    AuditRowText {
        stamp: audit_stamp_label(&entry.created_at),
        mode: computer_labels::audit_mode_label(&entry.permission_level),
        tool: audit_tool_label(&entry.tool_name),
        why: audit_why_label(&entry.reason, entry.hard_class.as_deref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        permission_level: &str,
        tool_name: &str,
        decision: &str,
        reason: &str,
        hard_class: Option<&str>,
    ) -> ComputerAuditEntry {
        ComputerAuditEntry {
            id: "aud_1".to_string(),
            bot_id: "bot_1".to_string(),
            turn_id: "turn_1".to_string(),
            server_id: "browser-b1".to_string(),
            tool_name: tool_name.to_string(),
            permission_level: permission_level.to_string(),
            decision: decision.to_string(),
            reason: reason.to_string(),
            risk: "low".to_string(),
            gate_kind: String::new(),
            hard_class: hard_class.map(str::to_string),
            profile_kind: "isolated".to_string(),
            created_at: "2026-12-13T14:05:09.123456+00:00".to_string(),
        }
    }

    #[test]
    fn the_stamp_reads_the_stored_utc_timestamp_as_day_and_time() {
        assert_eq!(
            audit_stamp_label("2026-12-13T14:05:09.123456+00:00"),
            "13.12 14:05",
            "day.month and clock time, no invented timezone shift"
        );
        assert_eq!(audit_stamp_label("2026-12-13T14:05:09Z"), "13.12 14:05");
        assert_eq!(
            audit_stamp_label("  2026-01-02T07:00:00+03:00  "),
            "02.01 07:00"
        );
        // Midnight is a real time, not a missing one.
        assert_eq!(audit_stamp_label("2026-12-13T00:00:00Z"), "13.12 00:00");
    }

    #[test]
    fn an_unparseable_stamp_passes_through_instead_of_being_guessed() {
        for raw in [
            "",
            "not-a-date",
            "2026-12-13",
            "2026-13-13T14:05:00Z",
            "2026-12-32T14:05:00Z",
            "2026-12-13T25:05:00Z",
            "2026-12-13T14:75:00Z",
        ] {
            assert_eq!(
                audit_stamp_label(raw),
                raw.trim(),
                "stored stamp {raw:?} is shown as stored"
            );
        }
    }

    #[test]
    fn the_tool_line_drops_the_mcp_wrapper_and_keeps_other_names() {
        assert_eq!(
            audit_tool_label("mcp__browser-b1__browser_click"),
            "browser_click"
        );
        assert_eq!(
            audit_tool_label("mcp__computer-c2__screenshot_desktop"),
            "screenshot_desktop"
        );
        // Server ids may themselves carry the separator: the last segment
        // is the tool, the earlier ones are the server.
        assert_eq!(
            audit_tool_label("mcp__browser--b1__browser_click"),
            "browser_click"
        );
        // Builtin and malformed names stay exactly as stored.
        assert_eq!(audit_tool_label("shell_exec"), "shell_exec");
        assert_eq!(audit_tool_label("mcp__only-server"), "mcp__only-server");
        assert_eq!(audit_tool_label("mcp____"), "mcp____");
    }

    #[test]
    fn semantic_tools_map_to_turkish_labels_with_or_without_mcp_wrapper() {
        for (raw, expected) in [
            ("computer_act", "Ekran eylemi"),
            ("mcp__computer-c2__computer_act", "Ekran eylemi"),
            ("computer_find", "Ekranda bul"),
            ("mcp__computer-c2__computer_find", "Ekranda bul"),
            ("computer_check", "Durum kontrolü"),
            ("mcp__computer-c2__computer_check", "Durum kontrolü"),
            ("computer_say", "Kullanıcıya anlat"),
            ("mcp__computer-c2__computer_say", "Kullanıcıya anlat"),
        ] {
            assert_eq!(
                audit_tool_label(raw),
                expected,
                "{raw} maps to the Turkish dictionary label"
            );
        }
    }

    #[test]
    fn the_why_line_carries_the_reason_and_the_hard_class() {
        assert_eq!(
            audit_why_label("automatic_low_risk", None),
            "Otomatik · düşük risk"
        );
        assert_eq!(
            audit_why_label("hard_class", Some("send")),
            "Sert sınıf: gönder",
            "the reason already names the class: one phrase, not two"
        );
        assert_eq!(audit_why_label("open_mode", Some("delete")), "Açık mod · sert sınıf: sil");
        // An empty or blank class is not a class.
        assert_eq!(audit_why_label("ask_all_action", None), "Değiştiren eylem");
        assert_eq!(
            audit_why_label("ask_all_action", Some("   ")),
            "Değiştiren eylem"
        );
        // An unknown reason stays visible with its class beside it.
        assert_eq!(
            audit_why_label("future_reason", Some("pay")),
            "future_reason · sert sınıf: öde"
        );
    }

    #[test]
    fn one_row_reads_as_time_mode_tool_decision_and_why() {
        let row = row_text(&entry(
            "automatic",
            "mcp__browser-b1__browser_click",
            "asked_denied",
            "hard_class",
            Some("send"),
        ));
        assert_eq!(
            row,
            AuditRowText {
                stamp: "13.12 14:05".to_string(),
                mode: "Otomatik".to_string(),
                tool: "browser_click".to_string(),
                why: "Sert sınıf: gönder".to_string(),
            }
        );

        // Açık mode's unanswered pass is the case the list exists for, and
        // the mode word travels with it.
        let passed = row_text(&entry(
            "open",
            "mcp__computer-c2__screenshot_desktop",
            "auto_allow",
            "open_mode",
            None,
        ));
        assert_eq!(passed.mode, "Açık");
        assert_eq!(passed.why, "Açık mod");
        assert_eq!(passed.tool, "screenshot_desktop");
    }

    #[test]
    fn decision_tone_separates_passed_from_asked_and_keeps_unknowns_neutral() {
        assert_eq!(
            decision_tone("auto_allow"),
            Some(AuditDecisionTone::Passed)
        );
        assert_eq!(
            decision_tone("asked_approved"),
            Some(AuditDecisionTone::Approved)
        );
        assert_eq!(decision_tone("asked_denied"), Some(AuditDecisionTone::Denied));
        assert_eq!(
            decision_tone("ask_interrupted"),
            Some(AuditDecisionTone::Interrupted)
        );
        assert_eq!(
            decision_tone(" asked_approved "),
            Some(AuditDecisionTone::Approved),
            "a stored token's whitespace is not a different decision"
        );
        assert_eq!(decision_tone("auto_deny"), None);
        assert_eq!(decision_tone(""), None);
        // The four tones are distinct: a pass never reads as an approval.
        assert_ne!(
            AuditDecisionTone::Passed,
            AuditDecisionTone::Approved,
            "an unanswered action is not an approved one"
        );
    }
}
