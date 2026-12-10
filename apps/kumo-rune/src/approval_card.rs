//! In-conversation approval card (design/spec.md section 3.5): pending
//! approvals render as a card with a mono detail block and three actions;
//! decided approvals collapse to a one-line decision row.

use kumo_proto::{ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus};
use rune::tok::type_;
use rune::{col, row, text, Curve, Easing, El, MotionIntent, Transition};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::state::{time_label, AppState};
use crate::theme::{mono_style, UiTheme};

fn kind_title(kind: ApprovalKind, summary: &str) -> String {
    if !summary.is_empty() {
        return summary.to_string();
    }
    match kind {
        ApprovalKind::ShellExec => "Şu komut çalıştırılsın mı?".to_string(),
        ApprovalKind::FsWrite => "Bu dosya yazılsın mı?".to_string(),
        ApprovalKind::PluginPermission => "Bu eklenti izni verilsin mi?".to_string(),
        ApprovalKind::Custom => "Bu eyleme izin verilsin mi?".to_string(),
    }
}

fn payload_text(a: &ApprovalRequest) -> String {
    a.payload.to_string()
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, a: &ApprovalRequest) -> El {
    // Slice 3+4: one identity for the whole life of an approval. Both states carry the
    // same `matched` id, so deciding flies the tall card into the one-line row along one
    // path instead of collapsing it in a single frame (gate: `jump` w 692.0 → 58.4 pt +
    // `text-swap`). A virtual row lays its children out at once, so a matched flight —
    // not layout animation — is what can carry the geometry here.
    let card = match a.status {
        ApprovalStatus::Pending => pending_card(s, kit, theme, a),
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
                .font(type_::LABEL)
                .color(ink)
                .motion_intent(MotionIntent::CUT),
        )
        .child(text(when).font(type_::MONO_CAPTION).color(theme.text_faint))
}

fn pending_card(s: &AppState, kit: &Kit, theme: &UiTheme, a: &ApprovalRequest) -> El {
    let full = payload_text(a);
    let expanded = s.approval_details_open.contains(&a.id);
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
        .radius(6.0)
        .fill(theme.inset)
        .child(text(shown).font(mono_style()).color(theme.text).wrap());
    if has_more {
        let id2 = a.id.clone();
        detail = detail.child(
            Button::new("Tam metni göster")
                .variant(ButtonVariant::Ghost)
                .on_press(move |st: &mut AppState| st.toggle_approval_details(&id2))
                .build(kit),
        );
    }

    col()
        .key(format!("approval-{}", a.id))
        .role("group")
        .label(kind_title(a.kind, &a.summary))
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(12.0)
        .fill(theme.card)
        .border(1.0, theme.border)
        .child(
            text(kind_title(a.kind, &a.summary))
                .font(type_::TITLE)
                .color(theme.text)
                .wrap()
                .motion_intent(MotionIntent::CUT),
        )
        .child(detail)
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Bir kez izin ver")
                        .variant(ButtonVariant::Submit)
                        .on_press({
                            let id = id.clone();
                            move |st: &mut AppState| {
                                st.decide_approval(&id, ApprovalDecision::Approve, false)
                            }
                        })
                        .build(kit)
                        .key(format!("approval-allow-once-{}", a.id)),
                )
                .child(
                    Button::new("Her zaman izin ver")
                        .variant(ButtonVariant::Outline)
                        .on_press({
                            let id = id.clone();
                            move |st: &mut AppState| {
                                st.decide_approval(&id, ApprovalDecision::Approve, true)
                            }
                        })
                        .build(kit)
                        .key(format!("approval-allow-always-{}", a.id)),
                )
                .child(
                    Button::new("Reddet")
                        .variant(ButtonVariant::Danger)
                        .on_press({
                            let id = id.clone();
                            move |st: &mut AppState| {
                                st.decide_approval(&id, ApprovalDecision::Deny, false)
                            }
                        })
                        .build(kit)
                        .key(format!("approval-deny-{}", a.id)),
                ),
        )
        .child(
            text(
                "Onay beklerken sohbet açık kalır; bota mesaj yazmaya devam edebilirsiniz.",
            )
            .font(type_::MONO_CAPTION)
            .color(theme.text_faint),
        )
}
