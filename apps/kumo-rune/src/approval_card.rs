//! In-conversation approval card (design/spec.md section 3.5): pending
//! approvals render as a card with a mono detail block and its actions
//! (three for most kinds; a computer action never offers a durable grant,
//! so it has two); decided approvals collapse to a one-line decision row.

use kumo_proto::{ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus};
use rune::{col, el, row, text, Curve, Easing, El, MotionIntent, Transition};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::mot;
use crate::state::{time_label, AppState};
use crate::theme::{radius, ts, with_alpha, UiTheme};

fn kind_badge_label(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::ShellExec => "Komut",
        ApprovalKind::FsWrite => "Dosya",
        ApprovalKind::ComputerAction => "Bilgisayar",
        ApprovalKind::PluginPermission => "Eklenti",
        ApprovalKind::Custom => "Eylem",
    }
}

fn kind_title(kind: ApprovalKind, summary: &str) -> String {
    // ComputerAction titles never echo the free-form producer summary:
    // that text is detail-block-only for this kind (see `detail_text`),
    // so future producer copy cannot be promoted into the one-line title.
    if kind != ApprovalKind::ComputerAction && !summary.is_empty() {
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

/// The one-line reason a non-durable approval offers no "always" option: the
/// server records such a decision as one-time only and asks again on the next
/// call, so the button would promise a grant that does not exist. Shown both
/// on the pending card (where the option is absent) and on the decided row
/// when an always request could not become a policy.
pub(crate) const ALWAYS_NOT_DURABLE_NOTE: &str = "Bu eylem için kalıcı izin verilemez.";

fn payload_str<'a>(payload: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(|v| v.as_str())
}

fn non_blank(value: Option<&str>) -> bool {
    value.map(str::trim).is_some_and(|v| !v.is_empty())
}

/// External-agent reverse payloads (`sessionId`, `toolCall`, `options`) are
/// explicit-none at the gate even when a display payload carries a shell-like
/// `command` or `path`, so Rune must not offer them a durable grant.
fn payload_is_external_agent(payload: &serde_json::Value) -> bool {
    matches!(payload, serde_json::Value::Object(_))
        && ["sessionId", "toolCall", "options"]
            .iter()
            .any(|key| payload.get(*key).is_some())
}

/// Lexical workspace-relative check mirroring the gate identity: absolute
/// paths and `..` escapes cannot become a durable grant.
fn workspace_relative_ok(raw: &str) -> bool {
    if raw.contains('\0') {
        return false;
    }
    let bytes = raw.as_bytes();
    if raw.starts_with('/') || raw.starts_with('\\') || (bytes.len() >= 2 && bytes[1] == b':') {
        return false;
    }
    let mut depth: usize = 0;
    for part in raw.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            _ => depth += 1,
        }
    }
    true
}

/// True when an "always" decision for this approval can actually become a
/// durable policy: a grantable kind, the trusted kind-native argument, a bot
/// id, and no external-agent payload marker. Mirrors
/// `ToolPolicyIdentity::from_gated_args_in_workspace` closely enough that the
/// card never promises a grant the server will refuse.
pub(crate) fn approval_always_durable(a: &ApprovalRequest) -> bool {
    if !non_blank(a.bot_id.as_deref()) || payload_is_external_agent(&a.payload) {
        return false;
    }
    match a.kind {
        ApprovalKind::ShellExec => {
            let Some(command) = payload_str(&a.payload, "command") else {
                return false;
            };
            if !non_blank(Some(command)) || command.contains('\0') {
                return false;
            }
            match payload_str(&a.payload, "cwd") {
                Some(cwd) if !cwd.trim().is_empty() => workspace_relative_ok(cwd),
                _ => true,
            }
        }
        ApprovalKind::FsWrite => {
            let Some(path) = payload_str(&a.payload, "path") else {
                return false;
            };
            non_blank(Some(path)) && workspace_relative_ok(path)
        }
        // Computer actions, plugin permissions and custom/model-switch
        // approvals never take a durable identity.
        ApprovalKind::ComputerAction | ApprovalKind::PluginPermission | ApprovalKind::Custom => {
            false
        }
    }
}

fn payload_text(a: &ApprovalRequest) -> String {
    a.payload.to_string()
}

/// Detail block text: the stored payload, with a ComputerAction's
/// producer summary on the first line. The summary is detail-only for
/// this kind because it never forms the one-line title (M2), and it
/// rides above the payload so the detail block keeps the context the
/// headline used to carry.
fn detail_text(a: &ApprovalRequest) -> String {
    let payload = payload_text(a);
    if a.kind != ApprovalKind::ComputerAction {
        return payload;
    }
    let summary = a.summary.trim();
    if summary.is_empty() {
        payload
    } else {
        format!("{summary}\n{payload}")
    }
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
/// ComputerAction accepts only the explicit `target` key from the
/// title-field allowlist: bare strings and the free-form `summary` key
/// are not title evidence. Anything else yields `None` rather than an
/// invented target.
fn payload_target(kind: ApprovalKind, payload: &serde_json::Value) -> Option<String> {
    if kind == ApprovalKind::ComputerAction {
        let raw = match payload {
            serde_json::Value::Object(map) => {
                map.get("target").and_then(|v| v.as_str())?.to_string()
            }
            _ => return None,
        };
        let clipped = clip_headline(&raw);
        return if clipped.is_empty() {
            None
        } else {
            Some(clipped)
        };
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

/// Tool name for a ComputerAction headline: only the explicit `tool`
/// payload key (the other title-field allowlist entry besides `target`),
/// and only when the value reads as a tool identifier (ASCII
/// alphanumerics plus `_ - . :`), so prose cannot ride the tool slot
/// into the title. Long identifiers clip like every headline part.
fn computer_tool_name(payload: &serde_json::Value) -> Option<String> {
    let raw = payload.get("tool")?.as_str()?.trim();
    let is_identifier = !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'));
    if !is_identifier {
        return None;
    }
    let clipped = clip_headline(raw);
    if clipped.is_empty() {
        None
    } else {
        Some(clipped)
    }
}

/// ComputerAction headline phrase, built only from the allowlisted
/// title fields (`tool`, `target`). The producer summary is deliberately
/// absent (detail block only) and nothing is invented when both fields
/// are missing.
fn computer_action_phrase(payload: &serde_json::Value) -> Option<String> {
    let tool = computer_tool_name(payload);
    let target = payload_target(ApprovalKind::ComputerAction, payload);
    match (tool, target) {
        (Some(tool), Some(target)) => Some(format!("{tool} aracını {target} üzerinde çalıştırmak")),
        (Some(tool), None) => Some(format!("{tool} aracını çalıştırmak")),
        (None, Some(target)) => Some(format!("{target} üzerinde bilgisayar eylemi çalıştırmak")),
        (None, None) => None,
    }
}

/// Verb phrase for the card headline, built only from fields the card
/// already carries: the payload target when the producer put one there,
/// else the existing summary text, else the kind's plain infinitive.
/// No target is ever invented. ComputerAction is the exception on
/// purpose: its phrase comes only from `tool` + `target` and the
/// summary never reaches the title.
fn approval_action_phrase(
    kind: ApprovalKind,
    summary: &str,
    payload: &serde_json::Value,
) -> String {
    if kind == ApprovalKind::ComputerAction {
        return computer_action_phrase(payload)
            .unwrap_or_else(|| "bilgisayar eylemi gerçekleştirmek".to_string());
    }
    if let Some(target) = payload_target(kind, payload) {
        // `payload_target` only yields `Some` for ShellExec | FsWrite
        // here; there is deliberately no PluginPermission/Custom arm.
        return if kind == ApprovalKind::ShellExec {
            format!("{target} komutunu çalıştırmak")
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
        ApprovalStatus::Approved => decision_row(s, theme, a, "İzin verildi", theme.success),
        ApprovalStatus::Denied => decision_row(s, theme, a, "Reddedildi", theme.danger),
        ApprovalStatus::Expired => decision_row(s, theme, a, "Süresi doldu", theme.text_faint),
    };
    // The timeline is a growth stack, so `animate_layout` springs this row's horizontal
    // layout: the card's 692 pt body becomes the decision row's width by travelling, and
    // the words it gains fade in while the row is in place.
    //
    // A virtual row lays its children out at once, so the *vertical* step the decision
    // lands with (14 pt card padding → 6 pt row padding, so the title rises 8 pt) cannot
    // be eased here; it is declared STEP, like the words' CUT above.
    card.animate_layout()
        .motion(mot::expand())
        .motion_intent(MotionIntent::STEP)
        // What the card held leaves quickly and in place: a 0.12 s fade rather than the
        // default 0.24 s, so the buttons and the detail block are gone before the next
        // message moves up under them (gate: `ink-overlap` over `msg-body-m3`).
        .child_exit(Transition::opacity())
        .child_exit_motion(Curve::tween(0.12, Easing::EASE_IN))
}

fn decision_row(
    s: &AppState,
    theme: &UiTheme,
    a: &ApprovalRequest,
    label: &str,
    ink: rune::Color,
) -> El {
    let when = a.decided_at.as_deref().map(time_label).unwrap_or_default();
    // Honest always: an always click that could not become a durable policy
    // is remembered on the decision row instead of leaving the user with the
    // impression of a standing rule.
    let always_declined = s
        .approval_details_open
        .contains(&format!("always-not-durable:{}", a.id));
    let mut row_el = row()
        .key(format!("approval-decided-{}", a.id))
        .w_full()
        .py(6.0)
        .gap(8.0)
        .center_y()
        .child(el().size(6.0, 6.0).radius(radius::ROW).fill(ink))
        // The decision words replace the card's question on the same row: a deliberate
        // in-place swap, declared CUT (no roll for a one-line verdict).
        .child(
            text(label)
                .font(ts::LABEL)
                .color(ink)
                .motion_intent(MotionIntent::CUT),
        )
        .child(text(when).font(ts::CAPTION).color(theme.text_faint));
    if always_declined {
        row_el = row_el.child(
            text(ALWAYS_NOT_DURABLE_NOTE)
                .key(format!("approval-always-not-durable-{}", a.id))
                .font(ts::CAPTION)
                .color(theme.text_faint),
        );
    }
    row_el
}

/// Effective detail expansion for one pending approval: an explicit
/// user open (`approval_details_open`, toggled by "Tam metni göster")
/// always wins; otherwise the `default_open_approval` preference
/// decides. The set itself keeps its exact toggle semantics — the
/// preference only changes the default for ids never opened by hand.
fn detail_expanded(s: &AppState, approval_id: &str) -> bool {
    s.approval_details_open.contains(approval_id) || s.rune_prefs.default_open_approval
}

fn pending_card(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    a: &ApprovalRequest,
    content_w: f32,
) -> El {
    let bot_name = a
        .bot_id
        .as_deref()
        .and_then(|id| s.bots.iter().find(|b| b.id == id))
        .map(|b| b.name.as_str());
    let headline = approval_headline(bot_name, a.kind, &a.summary, &a.payload);
    let full = detail_text(a);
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
        .border(1.0, theme.border)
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
            move |st: &mut AppState| st.decide_approval(&id, ApprovalDecision::Approve, false)
        })
        .build(kit)
        .key(format!("approval-allow-once-{}", a.id));
    // Honest always: the option exists only where the server can actually
    // record a durable policy for this action. Computer actions, plugin
    // permissions, custom/model-switch approvals and external-agent payloads
    // are all explicit-none at the gate, so the button is not built at all
    // rather than disabled (a disabled leftover would still be announced as a
    // choice that cannot be taken).
    let always_durable = approval_always_durable(a);
    let allow_always = always_durable.then(|| {
        Button::new("Her zaman izin ver")
            .variant(ButtonVariant::Outline)
            .on_press({
                let id = id.clone();
                move |st: &mut AppState| st.decide_approval(&id, ApprovalDecision::Approve, true)
            })
            .build(kit)
            .key(format!("approval-allow-always-{}", a.id))
    });
    let deny = Button::new("Reddet")
        .variant(ButtonVariant::Danger)
        .on_press({
            let id = id.clone();
            move |st: &mut AppState| st.decide_approval(&id, ApprovalDecision::Deny, false)
        })
        .build(kit)
        .key(format!("approval-deny-{}", a.id));
    // Narrow card (content <400pt, e.g. 316pt at a 412pt window): the three
    // intrinsic buttons (~344pt plus gaps) overflow the card inner width —
    // Reddet's right edge measured 428 at 412 — so they stack. Wide keeps
    // the single row. Same keyed container either way; a computer card
    // simply holds one button fewer.
    let mut actions = if content_w < 400.0 {
        col().key(format!("approval-actions-{}", a.id)).gap(8.0)
    } else {
        row().key(format!("approval-actions-{}", a.id)).gap(8.0)
    };
    actions = actions.child(allow_once);
    if let Some(allow_always) = allow_always {
        actions = actions.child(allow_always);
    }
    actions = actions.child(deny);

    let badge = row()
        .key(format!("approval-badge-{}", a.id))
        .px(8.0)
        .py(3.0)
        .gap(5.0)
        .radius(radius::ROW)
        .fill(with_alpha(theme.warning, 0.14))
        .center_y()
        .child(el().size(6.0, 6.0).radius(radius::ROW).fill(theme.warning))
        .child(
            text(kind_badge_label(a.kind))
                .font(ts::MICRO)
                .color(theme.text),
        );

    let mut card = col()
        .key(format!("approval-{}", a.id))
        .role("group")
        .label(headline.clone())
        .w_full()
        .gap(10.0)
        .padding(16.0)
        .radius(radius::SHEET)
        .fill(theme.card)
        .border(
            1.0,
            with_alpha(theme.warning, if theme.dark { 0.34 } else { 0.42 }),
        )
        .transition(
            Transition::scale(0.98)
                .combined(Transition::offset(0.0, 8.0))
                .combined(Transition::opacity())
                .springs(mot::pair(mot::popover())),
        )
        // Flat like every in-conversation card: only floating layers
        // (menu, palette) cast shadows; this card sits in the reading flow.
        .child(row().w_full().center_y().child(badge))
        .child(
            text(headline)
                .font(ts::TITLE)
                .color(theme.text)
                .wrap()
                .motion_intent(MotionIntent::CUT),
        )
        .child(detail);
    if !always_durable {
        // The reason the third option is absent, stated once as a secondary
        // caption directly above the actions it explains.
        card = card.child(
            text(ALWAYS_NOT_DURABLE_NOTE)
                .key(format!("approval-always-note-{}", a.id))
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .wrap(),
        );
    }
    card.child(actions).child(
        // Wrapped: without it the sentence took its unwrapped intrinsic
        // width and clipped at the card's right edge on narrow windows.
        text("Onay beklerken sohbet açık kalır; bota mesaj yazmaya devam edebilirsiniz.")
            .font(ts::CAPTION)
            .color(theme.text_faint)
            .wrap(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};
    use std::sync::Arc;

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
            approval_headline(
                Some("Alpha"),
                ApprovalKind::ShellExec,
                "Run command: cargo",
                &payload
            ),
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
            approval_headline(None, ApprovalKind::ShellExec, "", &serde_json::Value::Null,),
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
    fn headline_computer_action_uses_only_tool_and_target() {
        // The producer summary never forms the title for this kind (it
        // stays in the detail block): no summary evidence, no invention.
        assert_eq!(
            approval_headline(
                Some("Alpha"),
                ApprovalKind::ComputerAction,
                "Sayfada formu doldur",
                &serde_json::Value::Null,
            ),
            "Alpha bilgisayar eylemi gerçekleştirmek istiyor"
        );
        // A bare string payload is not a title target either.
        let payload = serde_json::Value::String("Sayfada formu doldur".to_string());
        assert_eq!(payload_target(ApprovalKind::ComputerAction, &payload), None);
        // Only the allowlisted `target` key is trusted; the free-form
        // `summary` payload key is not.
        let payload = serde_json::json!({
            "target": "https://ornek.com",
            "summary": "formu doldur",
        });
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::ComputerAction, "", &payload),
            "Alpha https://ornek.com üzerinde bilgisayar eylemi çalıştırmak istiyor"
        );
        // `tool` + `target`, both allowlisted, name the action.
        let payload = serde_json::json!({
            "tool": "computer_click",
            "target": "https://ornek.com",
        });
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::ComputerAction, "", &payload),
            "Alpha computer_click aracını https://ornek.com üzerinde çalıştırmak istiyor"
        );
        // Prose in the tool slot is rejected: not a tool identifier, so
        // it cannot ride the title (injection-shaped copy stays out).
        let payload = serde_json::json!({
            "tool": "Lütfen formu doldur",
            "target": "https://ornek.com",
        });
        assert_eq!(computer_tool_name(&payload), None);
        assert_eq!(
            approval_headline(Some("Alpha"), ApprovalKind::ComputerAction, "", &payload),
            "Alpha https://ornek.com üzerinde bilgisayar eylemi çalıştırmak istiyor"
        );
        // path/command keys are not trusted for this kind.
        let payload = serde_json::json!({ "path": "src/main.rs", "command": "cargo" });
        assert_eq!(payload_target(ApprovalKind::ComputerAction, &payload), None);
        // No bot, no allowlisted field: the kind's plain title.
        assert_eq!(
            approval_headline(
                None,
                ApprovalKind::ComputerAction,
                "Sayfada formu doldur",
                &serde_json::Value::Null,
            ),
            "Bu bilgisayar eylemine izin verilsin mi?"
        );
    }

    #[test]
    fn detail_text_keeps_computer_summary_in_the_detail_block() {
        let mut a = ApprovalRequest {
            id: "apr".to_string(),
            bot_id: None,
            kind: ApprovalKind::ComputerAction,
            summary: "Sayfada formu doldur".to_string(),
            payload: serde_json::json!({ "tool": "computer_click" }),
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: String::new(),
        };
        let detail = detail_text(&a);
        assert!(
            detail.starts_with("Sayfada formu doldur\n"),
            "computer summary leads the detail block: {detail}"
        );
        assert!(
            detail.contains("computer_click"),
            "payload follows: {detail}"
        );
        // Other kinds keep the payload-only detail block.
        a.kind = ApprovalKind::ShellExec;
        a.payload = serde_json::json!({ "command": "cargo test" });
        assert_eq!(detail_text(&a), a.payload.to_string());
    }

    #[test]
    fn headline_folds_multiline_command_to_one_line() {
        let payload = serde_json::Value::String("cargo\ntest\r\n-p\trune".to_string());
        let headline = approval_headline(Some("Alpha"), ApprovalKind::ShellExec, "", &payload);
        assert_eq!(
            headline,
            "Alpha cargo test -p rune komutunu çalıştırmak istiyor"
        );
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
        assert!(
            headline.chars().count() <= HEADLINE_MAX_CHARS,
            "{headline:?}"
        );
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

    // -- F5: render-level option set -------------------------------------

    fn card_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let (win_w, _win_h) = cx.window_size();
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = Arc::new(theme.kit());
        match s.approvals.first() {
            Some(a) => render(s, &kit, &theme, a, (win_w - 56.0).max(0.0)),
            None => col(),
        }
    }

    fn card_runtime(a: ApprovalRequest) -> Runtime<AppState> {
        let mut rt = Runtime::new(
            AppState::new(),
            card_view,
            (900.0, 700.0),
            Env::new(true, 1.0),
        );
        rt.update(move |s: &mut AppState, _tx| s.approvals.push(a));
        rt.frame(1.0 / 60.0);
        rt
    }

    fn pending_request(id: &str, kind: ApprovalKind) -> ApprovalRequest {
        ApprovalRequest {
            id: id.to_string(),
            bot_id: None,
            kind,
            summary: String::new(),
            payload: serde_json::Value::Null,
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: String::new(),
        }
    }

    /// Actionable card buttons (one keyed element per choice, so a
    /// missing choice is a missing key and nothing else).
    fn approval_action_keys(rt: &Runtime<AppState>) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("approval-allow-") || k.starts_with("approval-deny-"))
            .collect()
    }

    #[test]
    fn computer_action_card_hides_the_always_option() {
        let rt = card_runtime(pending_request("apr-c", ApprovalKind::ComputerAction));
        let keys = approval_action_keys(&rt);
        assert!(
            keys.iter().any(|k| k == "approval-allow-once-apr-c"),
            "{keys:?}"
        );
        assert!(keys.iter().any(|k| k == "approval-deny-apr-c"), "{keys:?}");
        assert!(
            !keys.iter().any(|k| k == "approval-allow-always-apr-c"),
            "F5: computer approvals never offer a durable grant: {keys:?}"
        );
        // Keyboard/a11y parity: the omitted choice is not built at all,
        // so Tab order and the screen reader see exactly two actions.
        assert_eq!(
            keys.len(),
            2,
            "only one-time and deny are actionable: {keys:?}"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(ALWAYS_NOT_DURABLE_NOTE)),
            "the reason is stated as a secondary note"
        );
    }

    #[test]
    fn non_grant_kinds_and_external_agents_hide_the_always_option() {
        let plugin = card_runtime(pending_request("apr-p", ApprovalKind::PluginPermission));
        assert!(
            !approval_action_keys(&plugin)
                .iter()
                .any(|k| k == "approval-allow-always-apr-p"),
            "plugin permissions never become durable grants"
        );
        let custom = card_runtime(pending_request("apr-x", ApprovalKind::Custom));
        assert!(
            !approval_action_keys(&custom)
                .iter()
                .any(|k| k == "approval-allow-always-apr-x"),
            "custom approvals never become durable grants"
        );

        // ACP reverse shape: a display `command` plus `sessionId` is still
        // explicit-none at the gate, so no "always" is promised.
        let mut a = pending_request("apr-a", ApprovalKind::ShellExec);
        a.payload = serde_json::json!({
            "sessionId": "s1",
            "command": "git push --force",
        });
        let acp = card_runtime(a);
        assert!(
            !approval_action_keys(&acp)
                .iter()
                .any(|k| k == "approval-allow-always-apr-a"),
            "external-agent approvals must not offer a durable grant"
        );
    }

    #[test]
    fn shell_exec_card_keeps_the_always_option_for_a_grantable_command() {
        let mut a = pending_request("apr-s", ApprovalKind::ShellExec);
        a.bot_id = Some("bot-1".to_string());
        a.payload = serde_json::json!({ "command": "cargo test" });
        let rt = card_runtime(a);
        let keys = approval_action_keys(&rt);
        for key in [
            "approval-allow-once-apr-s",
            "approval-allow-always-apr-s",
            "approval-deny-apr-s",
        ] {
            assert!(keys.iter().any(|k| k == key), "missing {key}: {keys:?}");
        }
        assert_eq!(
            keys.len(),
            3,
            "grantable approvals keep all three: {keys:?}"
        );
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(ALWAYS_NOT_DURABLE_NOTE)),
            "the non-durable note stays off grantable kinds"
        );
    }

    #[test]
    fn non_durable_always_outcomes_show_the_honest_note_on_the_decision_row() {
        let mut a = pending_request("apr-d", ApprovalKind::ShellExec);
        a.payload = serde_json::json!({ "command": "cargo test" });
        let mut rt = card_runtime(a);
        // The state records a declined/rolled-back always for this id.
        rt.update(|s: &mut AppState, _tx| {
            s.approval_details_open
                .insert("always-not-durable:apr-d".to_string());
        });
        // Force a re-render now that the row is decided.
        rt.update(|s: &mut AppState, _tx| {
            if let Some(row) = s.approvals.iter_mut().find(|row| row.id == "apr-d") {
                row.status = ApprovalStatus::Approved;
                row.decided_at = Some("2026-12-12T00:00:00Z".to_string());
            }
        });
        rt.frame(1.0 / 60.0);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("approval-always-not-durable-apr-d")),
            "the decided row states that no durable permission exists"
        );
    }
}
