//! Composer pill (design/spec.md sections 3.6-3.7): FIFO queue strip,
//! multi-line draft input, Ask/Auto approval-mode segment, send/stop.
//! Enter submits (queueing while busy); Cmd/Ctrl+Enter also submits.

use rune::tok::type_;
use rune::{col, el, row, text, Edge, El, MotionIntent, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use crate::mot;
use crate::state::AppState;
use crate::theme::{with_alpha, UiTheme};

fn queue_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col().key("queue-strip").gap(6.0);
    for (i, item) in s.queue.iter().enumerate() {
        out = out.child(
            row()
                .key(format!("queue-{i}"))
                .w_full()
                .h(36.0)
                .px(12.0)
                .gap(8.0)
                .radius(8.0)
                .fill(theme.inset)
                .center_y()
                // A queued draft rises into the strip instead of appearing above it.
                .transition(
                    Transition::offset(0.0, -6.0)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::settle())),
                )
                .child(
                    text(format!("Sırada {}", i + 1))
                        .font(type_::MONO_CAPTION)
                        .color(theme.text_secondary),
                )
                .child(
                    col()
                        .grow(1.0)
                        .child(
                            text(item.clone())
                                .font(type_::LABEL)
                                .color(theme.text)
                                .truncate(),
                        ),
                )
                .child(
                    Button::new("Düzenle")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut AppState| {
                            if i < st.queue.len() {
                                let text = st.queue.remove(i);
                                st.draft.text = text;
                                let end = st.draft.text.len();
                                st.draft.anchor = end;
                                st.draft.focus = end;
                            }
                        })
                        .build(kit),
                )
                .child(
                    Button::new("İptal")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut AppState| {
                            if i < st.queue.len() {
                                st.queue.remove(i);
                            }
                        })
                        .build(kit),
                ),
        );
    }
    out
}

fn segment(s: &AppState, theme: &UiTheme) -> El {
    let seg = |auto: bool, label2: &'static str| {
        let active = s.approval_mode_auto == auto;
        let fill = if active { theme.accent } else { with_alpha(theme.text, 0.0) };
        let ink = if active { theme.accent_fg } else { theme.text_secondary };
        el()
            .role("button")
            .label(if auto { "Onay modu: Auto" } else { "Onay modu: Ask" })
            .focusable(true)
            .h(28.0)
            .px(10.0)
            .radius(14.0)
            .fill(fill)
            .center()
            .on_press(move |st: &mut AppState| st.approval_mode_auto = auto)
            .child(text(label2).font(type_::LABEL).color(ink))
    };
    row()
        .key("approval-mode-segment")
        .role("group")
        .label(format!(
            "Onay modu: {}",
            if s.approval_mode_auto { "Auto" } else { "Ask" }
        ))
        .gap(2.0)
        .padding(4.0)
        .radius(18.0)
        .fill(theme.inset)
        .child(seg(false, "Ask"))
        .child(seg(true, "Auto"))
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let busy = s
        .selected_bot_profile()
        .map(|b| s.is_bot_busy(&b.id))
        .unwrap_or(false);

    let mut out = col().key("composer-zone").w_full().gap(8.0).px(16.0).py(12.0);
    if !s.queue.is_empty() {
        // Slice 3+4: the queue strip opens from its top edge (it is 0 → 36 pt per row)
        // instead of growing by a whole row in one frame.
        out = out.child(
            queue_strip(s, kit, theme).transition(
                Transition::reveal(Edge::Top)
                    .combined(Transition::opacity())
                    .springs(mot::pair(mot::settle())),
            ),
        );
    }
    if let Some(note) = &s.bench_note {
        out = out.child(
            text(note.clone())
                .font(type_::MONO_CAPTION)
                .color(theme.text_faint),
        );
    }

    // One identity for both states: Send and Stop are the same button, so a busy
    // flip recolours the element that is already there instead of replacing it.
    let send = if busy {
        Button::new("Durdur")
            .variant(ButtonVariant::Danger)
            .on_press(|st: &mut AppState| st.stop_turn())
            .build(kit)
    } else {
        Button::new("Gönder")
            .variant(ButtonVariant::Submit)
            .on_press(|st: &mut AppState| st.send_or_queue_draft())
            .build(kit)
    }
    .key("composer-send")
    // Send ↔ Stop is one button in two states: the words swap in place (CUT), the fill
    // and label follow on the inherited spring. No second element, no matched flight.
    .motion_intent(MotionIntent::CUT);

    out.child(
        row()
            .key("composer")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .radius(18.0)
            .fill(theme.composer_fill)
            .border(1.0, theme.border)
            .center_y()
            .child(
                el()
                    .key("composer-attach")
                    .role("button")
                    .label("Ekle")
                    .focusable(true)
                    .size(36.0, 36.0)
                    .radius(18.0)
                    .center()
                    .on_press(|_st: &mut AppState| {
                        // Attach (file drop / picker) arrives with the client slice.
                    })
                    .child(text("+").font(type_::TITLE).color(theme.text_secondary)),
            )
            .child(
                col()
                    .grow(1.0)
                    .child(
                        TextArea::new(&s.draft)
                            .plain()
                            .auto_grow(1, 6)
                            .width(None)
                            .placeholder("Mesaja yazın…")
                            .label("Mesaj")
                            // Task-8: the model accessor makes the draft field focusable
                            // (Rune focuses a text field only when `input.access` exists)
                            // and is where the palette hands focus back to on close.
                            .on_edit(|st: &mut AppState| &mut st.draft)
                            .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                                st.send_or_queue_draft()
                            })
                            .build(kit)
                            // Task-8: where the command palette hands focus back.
                            .key("composer-input"),
                    ),
            )
            .child(segment(s, theme))
            .child(
                el()
                    .key("composer-dictate")
                    .role("button")
                    .label("Dikte")
                    .focusable(true)
                    .h(36.0)
                    .px(10.0)
                    .radius(18.0)
                    .center()
                    .on_press(|_st: &mut AppState| {
                        // Dictation arrives in a later slice.
                    })
                    .child(text("Dikte").font(type_::LABEL).color(theme.text_secondary)),
            )
            .child(send),
    )
}
