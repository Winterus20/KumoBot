//! In-conversation approval card (design/spec.md section 3.5): pending
//! approvals render as a card with a mono detail block and three actions;
//! decided approvals collapse to a one-line decision row.

use kumo_proto::{ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus};
use rune::{col, row, text, Curve, Easing, El, MotionIntent, Transition};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::state::{time_label, AppState};
use crate::theme::{radius, ts, UiTheme};

fn kind_title(kind: ApprovalKind, summary: &str) -> String {
    if !summary.is_empty() {
        return summary.to_string();
    }
    match kind {
        ApprovalKind::ShellExec => "Şu komut çalıştırılsın mı?".to_string(),
        ApprovalKind::FsWrite => "Bu dosya yazılsın mı?".to_string(),
        ApprovalKind::PluginPermission => "Bu eklenti izni verilsin mi?".to_string(),
        ApprovalKind::Custom => "Bu eyleme izin verilsin mi?".to_string(),
        ApprovalKind::ComputerAction => "Bu bilgisayar eylemine izin verilsin mi?".to_string(),
    }
}

fn payload_text(a: &ApprovalRequest) -> String {
    a.payload.to_string()
}

/// Max headline length in chars; longer text is cut with an ellipsis
/// (the full payload stays in the detail block below the headline).
const HEADLINE_MAX_CHARS: usize = 80;

/// Renders `text` as a single headline-safe line: ANSI escape sequences
/// and other control characters are dropped, line breaks / tabs fold to
/// single spaces. No length limit here — see `clip_headline`.
fn headline_text(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => {
                // ANSI escape: drop the whole sequence (CSI/OSC/other),
                // not just the ESC, or "[31m" would survive as text.
                match chars.next() {
                    Some('[') => {
                        for e in chars.by_ref() {
                            if ('\u{40}'..='\u{7e}').contains(&e) {
                                break;
                            }
                        }
                    }
                    Some(']') => {
                        while let Some(e) = chars.next() {
                            if e == '\u{7}' || e == '\n' {
                                break;
                            }
                            if e == '\u{1b}' {
                                let _ = chars.next();
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
            '\u{9b}' => {
                for e in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&e) {
                        break;
                    }
                }
            }
            '\n' | '\r' | '\t' => cleaned.push(' '),
            c if c.is_control() => {}
            c => cleaned.push(c),
        }
    }
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `headline_text` capped at [`HEADLINE_MAX_CHARS`] chars, cut with "…"
/// when it overflows (the ellipsis counts toward the cap).
fn clip_headline(text: &str) -> String {
    let line = headline_text(text);
    if line.chars().count() <= HEADLINE_MAX_CHARS {
        return line;
    }
    let cut: String = line.chars().take(HEADLINE_MAX_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Shell command with its args joined by single spaces. The ACP
/// terminal producer (`acp/reverse.rs`, `terminal_create`) sends
/// `command` plus an `args` array of strings and builds its own
/// summary by appending each arg after a space; mirror that here so
/// the part that actually runs is what the headline shows. A string
/// `args` is appended as-is.
fn shell_command_with_args(payload: &serde_json::Value) -> Option<String> {
    let command = payload.get("command")?.as_str()?;
    let mut out = command.to_string();
    match payload.get("args") {
        Some(serde_json::Value::String(args)) => {
            if !args.is_empty() {
                out.push(' ');
                out.push_str(args);
            }
        }
        Some(serde_json::Value::Array(items)) => {
            for item in items {
                if let Some(arg) = item.as_str() {
                    out.push(' ');
                    out.push_str(arg);
                }
            }
        }
        _ => {}
    }
    Some(out)
}

/// Action target carried by the payload, for the kinds whose producers
/// put one there. Object payloads use the verified tool-arg keys
/// ("path" / "command" — kumo-agent tool_exec reads exactly those for its
/// summaries); a bare string payload is only trusted as a shell command.
/// Anything else (plugin/custom payloads, null, unknown shapes) yields
/// `None` rather than an invented target.
fn payload_target(kind: ApprovalKind, payload: &serde_json::Value) -> Option<String> {
    // Computer approvals headline from the producer summary (the caller
    // falls back to it when this yields nothing); the payload is only
    // trusted for an explicit "target"/"summary" string put there by
    // the action producer -- never path/command keys, for which this
    // kind has no verified producer.
    if kind == ApprovalKind::ComputerAction {
        let raw = match payload {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Object(map) => map
                .get("target")
                .or_else(|| map.get("summary"))
                .and_then(|v| v.as_str())
                .map(str::to_string),
            _ => None,
        }?;
        let clipped = clip_headline(&raw);
        return if clipped.is_empty() { None } else { Some(clipped) };
    }
    // Only the two kinds with verified producer keys get a payload target;
    // for plugin/custom approvals a path-shaped payload is not evidence
    // of a file write.
    if !matches!(kind, ApprovalKind::ShellExec | ApprovalKind::FsWrite) {
        return None;
    }
    let raw = match payload {
        serde_json::Value::String(s) if kind == ApprovalKind::ShellExec => Some(s.clone()),
        serde_json::Value::Object(_) => {
            let shell = if kind == ApprovalKind::ShellExec {
                shell_command_with_args(payload)
            } else {
                None
            };
            shell.or_else(|| {
                payload
                    .get("path")
                    .or_else(|| payload.get("command"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
        }
        _ => None,
    }?;
    let clipped = clip_headline(&raw);
    if clipped.is_empty() {
        None
    } else {
        Some(clipped)
    }
}

/// `fs_edit` payloads carry a non-empty `old_string` the producer
/// requires (an empty one is rejected at execution), so its presence
/// marks an edit of existing content rather than a fresh write.
fn payload_is_fs_edit(payload: &serde_json::Value) -> bool {
    payload
        .get("old_string")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.is_empty())
}

/// Verb phrase for the card headline, built only from fields the card
/// already carries: the payload target when the producer put one there,
/// else the existing summary text, else the kind's plain infinitive.
/// No target is ever invented.
fn approval_action_phrase(
    kind: ApprovalKind,
    summary: &str,
    payload: &serde_json::Value,
) -> String {
    if let Some(target) = payload_target(kind, payload) {
        // `payload_target` only yields `Some` for ShellExec | FsWrite |
        // ComputerAction. Computer targets are action descriptions
        // themselves (the summary pattern), so they stand as the
        // phrase as-is; the else branch is FsWrite — there is
        // deliberately no PluginPermission/Custom arm here.
        return if kind == ApprovalKind::ShellExec {
            format!("{target} komutunu çalıştırmak")
        } else if kind == ApprovalKind::ComputerAction {
            target
        } else if payload_is_fs_edit(payload) {
            format!("{target} dosyasını düzenlemek")
        } else {
            format!("{target} dosyasına yazmak")
        };
    }
    let summary = headline_text(summary);
    if !summary.is_empty() {
        return summary;
    }
    match kind {
        ApprovalKind::ShellExec => "komut çalıştırmak".to_string(),
        ApprovalKind::FsWrite => "dosyaya yazmak".to_string(),
        ApprovalKind::PluginPermission => "eklenti izni almak".to_string(),
        ApprovalKind::Custom => "bu eylemi gerçekleştirmek".to_string(),
        ApprovalKind::ComputerAction => "bilgisayar eylemi gerçekleştirmek".to_string(),
    }
}

/// Card headline: "{bot} {action} istiyor" when the requesting bot is
/// known, otherwise the pre-existing kind title (no subject is invented
/// for approvals without one); either way the result is single-line
/// and capped by `clip_headline`.
fn approval_headline(
    bot_name: Option<&str>,
    kind: ApprovalKind,
    summary: &str,
    payload: &serde_json::Value,
) -> String {
    // Bot name, headline and payload target all pass the same
    // single-line clip: a multi-line or escape-carrying name/target
    // must not break the one-line card title (full text is in the
    // detail block).
    let Some(bot) = bot_name.map(headline_text).filter(|b| !b.is_empty()) else {
        return clip_headline(&kind_title(kind, summary));
    };
    clip_headline(&format!(
        "{bot} {} istiyor",
        approval_action_phrase(kind, summary, payload)
    ))
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, a: &ApprovalRequest, content_w: f32) -> El {
    // Slice 3+4: one identity for the whole life of an approval. Both states carry the
    // same `matched` id, so deciding flies the tall card into the one-line row along one
    // path instead of collapsing it in a single frame (gate: `jump` w 692.0 → 58.4 pt +
    // `text-swap`). A virtual row lays its children out at once, so a matched flight —
    // not layout animation — is what can carry the geometry here.
    let card = match a.status {
        ApprovalStatus::Pending => pending_card(s, kit, theme, a, content_w),
        ApprovalStatus::Approved => decision_row(theme, a, "İzin verildi", theme.success),
        ApprovalStatus::Denied => decision_row(theme, a, "Reddedildi", theme.danger),
        ApprovalStatus::Expired => decision_row(theme, a, "Süresi doldu", theme.text_faint),
    };
    // The timeline is a growth stack, so `animate_layout` springs this row's horizontal
    // layout: the card's 692 pt body becomes the decision row's width by travelling, and
    // the words it gains fade in while the row is in place.
    //
    // A virtual row lays its children out at once, so the *vertical* step the decision
    // lands with (14 pt card padding → 6 pt row padding, so the title rises 8 pt) cannot
    // be eased here; it is declared STEP, like the words' CUT above.
    card.animate_layout()
        .motion_intent(MotionIntent::STEP)
        // What the card held leaves quickly and in place: a 0.12 s fade rather than the
        // default 0.24 s, so the buttons and the detail block are gone before the next
        // message moves up under them (gate: `ink-overlap` over `msg-body-m3`).
        .child_exit(Transition::opacity())
        .child_exit_motion(Curve::tween(0.12, Easing::EASE_IN))
}

fn decision_row(theme: &UiTheme, a: &ApprovalRequest, label: &str, ink: rune::Color) -> El {
    let when = a
        .decided_at
        .as_deref()
        .map(time_label)
        .unwrap_or_default();
    row()
        .key(format!("approval-decided-{}", a.id))
        .w_full()
        .py(6.0)
        .gap(8.0)
        .center_y()
        // The decision words replace the card's question on the same row: a deliberate
        // in-place swap, declared CUT (no roll for a one-line verdict).
        .child(
            text(label)
                .font(ts::LABEL)
                .color(ink)
                .motion_intent(MotionIntent::CUT),
        )
        .child(text(when).font(ts::CAPTION).color(theme.text_faint))
}

/// Effective detail expansion for one pending approval: an explicit
/// user open (`approval_details_open`, toggled by "Tam metni göster")
/// always wins; otherwise the `default_open_approval` preference
/// decides. The set itself keeps its exact toggle semantics — the
/// preference only changes the default for ids never opened by hand.
fn detail_expanded(s: &AppState, approval_id: &str) -> bool {
    s.approval_details_open.contains(approval_id) || s.rune_prefs.default_open_approval
}

fn pending_card(s: &AppState, kit: &Kit, theme: &UiTheme, a: &ApprovalRequest, content_w: f32) -> El {
    let bot_name = a
        .bot_id
        .as_deref()
        .and_then(|id| s.bots.iter().find(|b| b.id == id))
        .map(|b| b.name.as_str());
    let headline = approval_headline(bot_name, a.kind, &a.summary, &a.payload);
    let full = payload_text(a);
    let expanded = detail_expanded(s, &a.id);
    let shown = if expanded {
        full.clone()
    } else {
        full.lines().take(3).collect::<Vec<_>>().join("\n")
    };
    let has_more = !expanded && full.lines().count() > 3;
    let id = a.id.clone();

    let mut detail = col()
        .key(format!("approval-detail-{}", a.id))
        .w_full()
        .padding(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .child(text(shown).font(ts::MONO).color(theme.text).wrap());
    if has_more {
        let id2 = a.id.clone();
        detail = detail.child(
            Button::new("Tam metni göster")
                .variant(ButtonVariant::Ghost)
                .on_press(move |st: &mut AppState| st.toggle_approval_details(&id2))
                .build(kit),
        );
    }

    let allow_once = Button::new("Bir kez izin ver")
        .variant(ButtonVariant::Submit)
        .on_press({
            let id = id.clone();
            move |st: &mut AppState| {
                st.decide_approval(&id, ApprovalDecision::Approve, false)
            }
        })
        .build(kit)
        .key(format!("approval-allow-once-{}", a.id));
    let allow_always = Button::new("Her zaman izin ver")
        .variant(ButtonVariant::Outline)
        .on_press({
            let id = id.clone();
            move |st: &mut AppState| {
                st.decide_approval(&id, ApprovalDecision::Approve, true)
            }
        })
        .build(kit)
        .key(format!("approval-allow-always-{}", a.id));
    let deny = Button::new("Reddet")
        .variant(ButtonVariant::Danger)
        .on_press({
            let id = id.clone();
            move |st: &mut AppState| {
                st.decide_approval(&id, ApprovalDecision::Deny, false)
            }
        })
        .build(kit)
        .key(format!("approval-deny-{}", a.id));
    // Narrow card (content <400pt, e.g. 316pt at a 412pt window): the three
    // intrinsic buttons (~344pt plus gaps) overflow the card inner width —
    // Reddet's right edge measured 428 at 412 — so they stack. Wide keeps
    // the single row. Same keyed container either way.
    let actions = if content_w < 400.0 {
        col()
            .key(format!("approval-actions-{}", a.id))
            .gap(8.0)
            .child(allow_once)
            .child(allow_always)
            .child(deny)
    } else {
        row()
            .key(format!("approval-actions-{}", a.id))
            .gap(8.0)
            .child(allow_once)
            .child(allow_always)
            .child(deny)
    };

    col()
        .key(format!("approval-{}", a.id))
        .role("group")
        .label(headline.clone())
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        // Flat like every in-conversation card: only floating layers
        // (menu, palette) cast shadows; this card sits in the reading flow.
        .child(
            text(headline)
                .font(ts::TITLE)
                .color(theme.text)
                .wrap()
                .motion_intent(MotionIntent::CUT),
        )
        .child(detail)
        .child(actions)
        .child(
            // Wrapped: without it the sentence took its unwrapped intrinsic
            // width and clipped at the card's right edge on narrow windows.
            text(
                "Onay beklerken sohbet açık kalır; bota mesaj yazmaya devam edebilirsiniz.",
            )
            .font(ts::CAPTION)
            .color(theme.text_faint)
            .wrap(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headline_shell_command_from_payload_args() {
        let payload = serde_json::json!({ "command": "cargo test" });
        assert_eq!(
            approval_headline(
                Some("Alpha"),
                ApprovalKind::ShellExec,
                "Run shell command: cargo test",
                &payload,
            ),
            "Alpha cargo test komutunu çalıştırmak istiyor"
        );
    }

    #[test]
    fn headline_shell_command_combines_args_array() {
        // ACP terminal_create: `command` plus string `args` items are
        // the full command line; non-string items are dropped.
        let payload = serde_json::json!({
            "command": "cargo",
            "args": ["test", "-p", "kumo-proto", 42, null],
        });
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::ShellExec, "Run command: cargo", &payload),
            "Alpha cargo test -p kumo-proto komutunu çalıştırmak istiyor"
        );
    }

    #[test]
    fn headline_shell_command_combines_args_string() {
        let payload = serde_json::json!({ "command": "cargo", "args": "test -p kumo-proto" });
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::ShellExec, "", &payload),
            "Alpha cargo test -p kumo-proto komutunu çalıştırmak istiyor"
        );
    }

    #[test]
    fn headline_fs_edit_with_old_string_says_edit_not_write() {
        let payload = serde_json::json!({
            "path": "src/main.rs",
            "old_string": "beta",
            "new_string": "BETA",
        });
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::FsWrite, "", &payload),
            "Alpha src/main.rs dosyasını düzenlemek istiyor"
        );
    }

    #[test]
    fn headline_shell_command_from_string_payload() {
        let payload = serde_json::Value::String("cargo test -p kumo-proto".to_string());
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::ShellExec, "", &payload),
            "Alpha cargo test -p kumo-proto komutunu çalıştırmak istiyor"
        );
    }

    #[test]
    fn headline_fs_write_from_payload_path() {
        let payload = serde_json::json!({ "path": "src/main.rs", "content": "x" });
        assert_eq!(
            approval_headline(
                Some("Alpha"),
                ApprovalKind::FsWrite,
                "Write file 'src/main.rs'",
                &payload,
            ),
            "Alpha src/main.rs dosyasına yazmak istiyor"
        );
    }

    #[test]
    fn headline_without_target_falls_back_to_summary_then_kind() {
        // No payload target: the producer's summary is the action text.
        assert_eq!(
            approval_headline(
                Some("Alpha"),
                ApprovalKind::Custom,
                "test",
                &serde_json::Value::Null,
            ),
            "Alpha test istiyor"
        );
        // Neither target nor summary: the kind infinitive, nothing invented.
        assert_eq!(
            approval_headline(
                Some("Alpha"),
                ApprovalKind::FsWrite,
                "",
                &serde_json::Value::Null,
            ),
            "Alpha dosyaya yazmak istiyor"
        );
    }

    #[test]
    fn headline_without_bot_keeps_existing_kind_title() {
        assert_eq!(
            approval_headline(
                None,
                ApprovalKind::ShellExec,
                "",
                &serde_json::Value::Null,
            ),
            "Şu komut çalıştırılsın mı?"
        );
        assert_eq!(
            approval_headline(
                Some("  "),
                ApprovalKind::FsWrite,
                "",
                &serde_json::Value::Null,
            ),
            "Bu dosya yazılsın mı?"
        );
    }

    #[test]
    fn headline_ignores_targets_on_kinds_without_verified_keys() {
        // A path-shaped payload on a Custom approval must not be dressed
        // up as a write; the summary stays the action.
        let payload = serde_json::json!({ "path": "src/main.rs" });
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::Custom, "test", &payload),
            "Alpha test istiyor"
        );
    }

    #[test]
    fn payload_target_gate_stays_closed_for_plugin_and_custom() {
        // Locks the early gate behaviour after removing the dead
        // PluginPermission | Custom arm from the action phrase: no
        // payload shape yields a target for these kinds.
        for kind in [ApprovalKind::PluginPermission, ApprovalKind::Custom] {
            for payload in [
                serde_json::json!({ "path": "src/main.rs" }),
                serde_json::json!({ "command": "cargo", "args": ["test"] }),
                serde_json::Value::String("cargo test".to_string()),
            ] {
                assert_eq!(payload_target(kind, &payload), None, "{kind:?}");
            }
        }
    }

    #[test]
    fn headline_computer_action_uses_summary_then_explicit_target() {
        // No explicit payload target: the producer summary is the
        // headline action text.
        assert_eq!(
            approval_headline(
                Some("Alpha"),
                ApprovalKind::ComputerAction,
                "Sayfada formu doldur",
                &serde_json::Value::Null,
            ),
            "Alpha Sayfada formu doldur istiyor"
        );
        // An explicit payload "target" stands as the action text.
        let payload = serde_json::json!({ "target": "https://ornek.com sayfasını aç", "path": "x" });
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::ComputerAction, "", &payload),
            "Alpha https://ornek.com sayfasını aç istiyor"
        );
        // path/command keys are not trusted for this kind.
        let payload = serde_json::json!({ "path": "src/main.rs", "command": "cargo" });
        assert_eq!(payload_target(ApprovalKind::ComputerAction, &payload), None);
        // No bot, no summary: the kind's plain title.
        assert_eq!(
            approval_headline(None, ApprovalKind::ComputerAction, "", &serde_json::Value::Null),
            "Bu bilgisayar eylemine izin verilsin mi?"
        );
    }

    #[test]
    fn headline_folds_multiline_command_to_one_line() {
        let payload = serde_json::Value::String("cargo\ntest\r\n-p\trune".to_string());
        let headline = approval_headline(Some("Alpha"), ApprovalKind::ShellExec, "", &payload);
        assert_eq!(headline, "Alpha cargo test -p rune komutunu çalıştırmak istiyor");
        assert!(
            !headline.contains('\n') && !headline.contains('\r') && !headline.contains('\t'),
            "{headline:?}"
        );
    }

    #[test]
    fn headline_clips_long_bot_name() {
        let long_bot = "b".repeat(100);
        let headline = approval_headline(
            Some(&long_bot),
            ApprovalKind::ShellExec,
            "cargo test",
            &serde_json::Value::Null,
        );
        assert!(headline.chars().count() <= HEADLINE_MAX_CHARS, "{headline:?}");
        assert!(headline.ends_with('…'), "{headline:?}");
        assert!(!headline.contains('\n'), "{headline:?}");
    }

    #[test]
    fn headline_strips_ansi_from_target() {
        let payload = serde_json::Value::String("\u{1b}[31mcargo\u{1b}[0m test".to_string());
        let headline = approval_headline(Some("Alpha"), ApprovalKind::ShellExec, "", &payload);
        assert_eq!(headline, "Alpha cargo test komutunu çalıştırmak istiyor");
        assert!(!headline.contains('\u{1b}'), "{headline:?}");
        assert!(!headline.contains("[31m"), "{headline:?}");
    }

    #[test]
    fn payload_target_clips_long_command() {
        let long_command = "x".repeat(120);
        let payload = serde_json::json!({ "command": long_command });
        let target = payload_target(ApprovalKind::ShellExec, &payload).expect("command target");
        assert!(target.chars().count() <= HEADLINE_MAX_CHARS, "{target:?}");
        assert!(target.ends_with('…'), "{target:?}");
    }

    #[test]
    fn detail_expanded_pref_default_and_explicit_open() {
        let mut s = AppState::new();
        // Preference off (default), id never opened by hand: collapsed.
        s.rune_prefs.default_open_approval = false;
        assert!(!detail_expanded(&s, "a1"));
        // The user's explicit open wins over the off preference.
        s.approval_details_open.insert("a1".to_string());
        assert!(detail_expanded(&s, "a1"));
        assert!(!detail_expanded(&s, "a2"), "other ids stay collapsed");
        // Preference on: the default opens details never toggled by hand.
        s.rune_prefs.default_open_approval = true;
        assert!(detail_expanded(&s, "a2"));
        assert!(detail_expanded(&s, "a1"), "explicit open still wins");
    }
}