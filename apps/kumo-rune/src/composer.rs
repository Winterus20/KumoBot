//! Composer pill (design/spec.md sections 3.6-3.7): FIFO queue strip,
//! multi-line draft input, Ask/Auto approval-mode segment, send/stop.
//! Enter submits (queueing while busy); Cmd/Ctrl+Enter also submits.

use rune::{col, el, icon, row, text, Edge, El, MotionIntent, Side, Transition};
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
    // The active segment wears the bot's identity ground (the same pair as
    // the user bubble): composer state reads as identity, not interaction.
    let (bot_fill, bot_ink) = s.selected_bot_profile().map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let seg = |auto: bool, label2: &'static str| {
        let active = s.approval_mode_auto == auto;
        let fill = if active { bot_fill } else { with_alpha(theme.text, 0.0) };
        let ink = if active { bot_ink } else { theme.text_secondary };
        el()
            .role("button")
            .label(if auto { "Onay modu: Otomatik" } else { "Onay modu: Sor" })
            .focusable(true)
            .h(hit::XS)
            .px(10.0)
            .radius(radius::CARD)
            .fill(fill)
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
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
            if s.approval_mode_auto { "Otomatik" } else { "Sor" }
        ))
        .gap(2.0)
        .padding(4.0)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .border(1.0, theme.separator)
        .child(seg(false, "Sor"))
        .child(seg(true, "Otomatik"))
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

    // One identity for both states: Send and Stop are the same icon-only
    // button (arrow-up / filled square), so a busy flip recolours the
    // element that is already there instead of replacing it. The full
    // label rides in the tooltip and the accessible name (rail pattern);
    // hit::SM matches the attach button beside it and keeps the pill at
    // its old height.
    // spec.md:119: "yazı yokken soluk ve pasiftir" — an empty draft must
    // not look pressable: disabled drops focus and the press (guarded
    // below) and dims the button to 40% opacity, the old Submit skin's
    // disabled_opacity.
    let send_disabled = !busy
        && ((s.draft.text.trim().is_empty() && !s.draft_has_ready_attachment())
            || s.draft_has_pending_attachment());
    let (accent_fill, accent_ink) = s.selected_bot_profile().map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let (send_label, send_fill, send_ink, send_glyph) = if busy {
        ("Durdur", theme.raised, theme.danger, &icons::STOP)
    } else {
        ("Gönder", accent_fill, accent_ink, &icons::ARROW_UP)
    };
    let send = el()
        .key("composer-send")
        .role("button")
        .label(send_label)
        .help(send_label)
        .help_side(Side::Bottom)
        .focusable(!send_disabled)
        .disabled(send_disabled)
        .opacity(if send_disabled { 0.4 } else { 1.0 })
        .size(hit::SM, hit::SM)
        .radius(radius::ROW)
        .fill(send_fill)
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .center()
        // Send ↔ Stop is one button in two states: the glyph swaps in place
        // (CUT), the fill follows on the inherited spring. No second
        // element, no matched flight.
        .motion_intent(MotionIntent::CUT)
        .on_press(move |st: &mut AppState| {
            if send_disabled {
                return;
            }
            if busy {
                st.stop_turn();
            } else {
                st.send_or_queue_draft();
            }
        })
        .child(icon(send_glyph, 18.0).color(send_ink));

    let composer_placeholder = match s.selected_bot_profile() {
        Some(b) if !b.name.is_empty() => format!("{} için mesaj yazın…", b.name),
        _ => "Mesaj yazın…".to_string(),
    };
    let mut bar = row()
            .key("composer")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .radius(radius::SHEET)
            .fill(theme.composer_fill)
            .border(1.0, theme.border)
            // The pill is one step above the pane (`composer_fill` = raised)
            // and sealed by its hairline, so no shadow is needed here; the
            // recesses inside it (segment, chips) stay `inset`.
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
                    // Hover makes the attach target obvious under the
                    // pointer (send-button pattern): tint fades in on the
                    // hover token instead of the glyph sitting inert.
                    .fill(with_alpha(theme.text, 0.0))
                    .hover(theme.hover_fill)
                    .token_hover_motion(mot::hover(), mot::hover())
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
                            .placeholder(composer_placeholder)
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{ElementInfo, Env, Runtime};
    use std::sync::Arc;

    fn composer_view(s: &AppState, cx: &mut rune::Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = Arc::new(theme.kit());
        col().w_full().child(render(s, &kit, &theme, false, 0.0))
    }

    fn state_with_bot() -> AppState {
        let mut s = AppState::new();
        s.bots.push(kumo_proto::BotProfile {
            id: "bot-1".to_string(),
            name: "Alpha".to_string(),
            role: kumo_proto::BotRole::Primary,
            provider: kumo_proto::ProviderKind::OpenAiCompat,
            model: "demo-model".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: true,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            appearance: kumo_proto::BotAppearance {
                body_id: "cloud".to_string(),
                hue: None,
                custom_color: None,
                mood: None,
                image_data_url: None,
            },
            created_at: "2026-12-09T09:00:00".to_string(),
            updated_at: "2026-12-09T09:12:00".to_string(),
        });
        s.selected_bot = Some("bot-1".to_string());
        s
    }

    fn send_info(rt: &Runtime<AppState>) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("composer-send"))
            .expect("composer-send laid out")
    }

    #[test]
    fn send_is_icon_only_with_tooltip_and_disabled_while_empty() {
        let mut rt = Runtime::new(state_with_bot(), composer_view, (900.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        // Empty draft: icon-only, labelled, tooltip'd, dimmed, unfocusable.
        let send = send_info(&rt);
        assert_eq!(send.label.as_deref(), Some("Gönder"), "accessible name");
        assert_eq!(send.help.as_deref(), Some("Gönder"), "hover tooltip");
        assert!(
            (send.rect[2] - hit::SM).abs() < 0.5 && (send.rect[3] - hit::SM).abs() < 0.5,
            "square hit::SM box, no text width: {:?}",
            send.rect
        );
        assert!((send.opacity - 0.4).abs() < 0.01, "empty draft dims to 40%: {}", send.opacity);
        assert!(!send.focusable, "disabled send takes no focus");
        assert!(
            rt.elements().iter().all(|e| e.text.as_deref() != Some("Gönder")),
            "the word Gönder is not drawn anywhere"
        );

        // Draft text: same element, undimmed and focusable again. The
        // opacity change springs, so run frames until it settles.
        rt.update(|s: &mut AppState, _tx| s.draft.text = "merhaba".to_string());
        for _ in 0..120 {
            rt.frame(1.0 / 60.0);
            if send_info(&rt).opacity > 0.99 {
                break;
            }
        }
        let send = send_info(&rt);
        assert_eq!(send.label.as_deref(), Some("Gönder"));
        assert!((send.opacity - 1.0).abs() < 0.01, "ready send is full opacity: {}", send.opacity);
        assert!(send.focusable, "ready send is focusable");

        // Busy: same button identity becomes the stop square.
        rt.update(|s: &mut AppState, _tx| s.busy_bot = Some("bot-1".to_string()));
        rt.frame(1.0 / 60.0);
        let stop = send_info(&rt);
        assert_eq!(stop.label.as_deref(), Some("Durdur"), "busy flip swaps the label");
        assert_eq!(stop.help.as_deref(), Some("Durdur"), "busy flip swaps the tooltip");
        assert!((stop.opacity - 1.0).abs() < 0.01, "stop is never dimmed");
    }
}