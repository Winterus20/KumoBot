//! Composer pill (design/spec.md sections 3.6-3.7): FIFO queue strip,
//! multi-line draft input, Ask/Auto approval-mode segment, send/stop.
//! Enter submits (queueing while busy); Cmd/Ctrl+Enter also submits.

use rune::{col, el, icon, row, text, Edge, El, MotionIntent, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use crate::icons;
use crate::mot;
use crate::state::{AppState, DraftAttachStatus};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

fn queue_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col().key("queue-strip").gap(6.0);
    for (i, item) in s.queue.iter().enumerate() {
        out = out.child(
            row()
                .key(format!("queue-{i}"))
                .w_full()
                .h(hit::SM)
                .px(12.0)
                .gap(8.0)
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.separator)
                .center_y()
                // A queued draft rises into the strip instead of appearing above it.
                .transition(
                    Transition::offset(0.0, -6.0)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::settle())),
                )
                .child(
                    text(format!("Sırada {}", i + 1))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                )
                .child(
                    col()
                        .grow(1.0)
                        .child(
                            text(item.text.clone())
                                .font(ts::LABEL)
                                .color(theme.text)
                                .truncate(),
                        ),
                )
                .child(
                    Button::new("Düzenle")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut AppState| {
                            if i < st.queue.len() {
                                let item = st.queue.remove(i);
                                st.draft_attachments.extend(item.attachments);
                                st.draft.text = item.text;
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

pub(crate) fn human_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Draft attachment chips: one row per file with upload state, retry on
/// failure, and removal. Editing a queued draft restores its chips here.
fn attachments_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col().key("draft-attachments").gap(6.0);
    for att in &s.draft_attachments {
        let size = att.size_bytes.map(|n| format!(" · {}", human_bytes(n))).unwrap_or_default();
        let (line, failed) = match &att.status {
            DraftAttachStatus::Uploading => (format!("{} ({size}) yükleniyor…", att.filename), false),
            DraftAttachStatus::Ready => (format!("{} ({size})", att.filename), false),
            DraftAttachStatus::Failed(err) => {
                (format!("{} ({size}) yüklenemedi: {err}", att.filename), true)
            }
        };
        let mut chip = row()
            .key(format!("draft-att-{}", att.local_id))
            .h(hit::SM)
            .px(12.0)
            .gap(8.0)
            .radius(radius::ROW)
            .fill(theme.inset)
            .border(1.0, theme.separator)
            .center_y()
            .child(
                text(line)
                    .font(ts::LABEL)
                    .color(if failed { theme.warning } else { theme.text_secondary })
                    .truncate()
            );
        if failed {
            let retry_id = att.local_id.clone();
            chip = chip.child(
                Button::new("Tekrar")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |st: &mut AppState| st.retry_draft_attachment(&retry_id))
                    .build(kit),
            );
        }
        let remove_id = att.local_id.clone();
        chip = chip.child(
            Button::new("Kaldır")
                .variant(ButtonVariant::Ghost)
                .on_press(move |st: &mut AppState| st.remove_draft_attachment(&remove_id))
                .build(kit),
        );
        out = out.child(chip);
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
            .h(hit::XS)
            .px(10.0)
            .radius(radius::CARD)
            .fill(fill)
            .center()
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .on_press(move |st: &mut AppState| st.approval_mode_auto = auto)
            .child(row().gap(5.0).center_y().child(icon(if auto { &icons::ZAP } else { &icons::APPROVALS }, 13.0).color(ink)).child(text(label2).font(ts::LABEL).color(ink)))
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
        .radius(radius::SHEET)
        .fill(theme.inset)
        .border(1.0, theme.separator)
        .child(seg(false, "Ask"))
        .child(seg(true, "Auto"))
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, safe_bottom: f32) -> El {
    let busy = s
        .selected_bot_profile()
        .map(|b| s.is_bot_busy(&b.id))
        .unwrap_or(false);

    let mut out = col().key("composer-zone").w_full().gap(8.0).px(16.0).pt(12.0)
        // Safe-area bottom inset (home indicator/browser chrome): zero on desktop.
        .pb(12.0 + safe_bottom);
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
    if !s.draft_attachments.is_empty() {
        out = out.child(attachments_strip(s, kit, theme));
    }
    if let Some(note) = &s.bench_note {
        out = out.child(
            text(note.clone())
                .font(ts::CAPTION)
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
            // spec.md:119: "yazı yokken soluk ve pasiftir" — an empty draft must
            // not look pressable. The kit drops press/focus and dims the Submit
            // skin to 40% opacity (actions.rs Submit disabled_opacity) when set.
            .disabled(
                (s.draft.text.trim().is_empty() && !s.draft_has_ready_attachment())
                    || s.draft_has_pending_attachment(),
            )
            .on_press(|st: &mut AppState| st.send_or_queue_draft())
            .build(kit)
    }
    .key("composer-send")
    // Send ↔ Stop is one button in two states: the words swap in place (CUT), the fill
    // and label follow on the inherited spring. No second element, no matched flight.
    .motion_intent(MotionIntent::CUT);

    let mut bar = row()
            .key("composer")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .radius(radius::SHEET)
            .fill(theme.composer_fill)
            .border(1.0, theme.border)
            // An input well in the pane, not a floating card: the fill recesses
            // (`composer_fill` = inset) and the hairline above it is the seam, so
            // no shadow is needed here.
            .center_y()
            .child(
                el()
                    .key("composer-attach")
                    .role("button")
                    .label("Ekle")
                    .help("Ekle")
                    .focusable(true)
                    .size(hit::SM, hit::SM)
                    .radius(radius::SHEET)
                    .center()
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .on_press(|_st: &mut AppState, tx: &mut rune::Tx| {
                        let mut options = rune::FileDialogOptions::new();
                        options.title = "Dosya seç".to_string();
                        tx.pick_files(options, |st: &mut AppState, result, _tx| {
                            if let Ok(Some(handles)) = result {
                                st.attach_file_handles(&handles);
                            }
                        });
                    })
                    .child(icon(&icons::PLUS, 18.0).color(theme.text_secondary)),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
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
                            .on_input_paste(
                                |st: &mut AppState, content: &rune::ClipboardContent, _tx: &mut rune::Tx| {
                                    if !content.files().is_empty() {
                                        st.attach_paths(content.files());
                                        return true;
                                    }
                                    if let Some(image) = content.image() {
                                        let bytes = image.png().to_vec();
                                        st.attach_bytes("pano-gorseli.png", Some("image/png"), bytes);
                                        return true;
                                    }
                                    false
                                },
                            )
                            .build(kit)
                            // Task-8: where the command palette hands focus back.
                            .key("composer-input"),
                    ),
            )
            ;
    if !narrow {
        // <600pt: the Ask/Auto segment (~110pt) leaves the row so the
        // textarea keeps a usable share of the ~356pt column. Dictation is
        // not implemented yet, so no dead button is rendered for it.
        bar = bar.child(segment(s, theme));
    }
    out.child(bar.child(send))
}