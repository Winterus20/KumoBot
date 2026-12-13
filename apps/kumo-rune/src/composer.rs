//! Composer pill (design/spec.md sections 3.6-3.7): FIFO queue strip,
//! multi-line draft input, Ask/Auto approval-mode segment, send/stop.
//! Enter submits (queueing while busy); Cmd/Ctrl+Enter also submits.
//! With the Ctrl+Enter-send preference on, plain Enter inserts a newline
//! instead (vendor `TextArea::return_inserts_newline`).

use rune::{col, el, icon, row, text, Edge, El, MotionIntent, Side, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use crate::icons;
use crate::mot;
use crate::state::{AppState, DraftAttachStatus, LastTurnUsage};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

fn queue_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col().key("queue-strip").w_full().gap(6.0);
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
                .border(1.0, theme.border)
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
                    col().grow(1.0).min_w(0.0).child(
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

/// Per-turn usage source for the token chip.
///
/// `input` is the UNCACHED input bucket, not total prompt tokens (the
/// provider layer splits payloads exactly once); the full bucket
/// semantics - cache axes as `Option`, estimated counts - are
/// documented on `LastTurnUsage` in state/types.rs, the single
/// definition feeding both the per-bot state map and this chip.
///
/// The selected bot's last reported turn, stored by the
/// TurnCompleted arm (`AppState::last_turn_usage`, fed from
/// `TurnCompleted.usage`). `None` while the bot has no reported turn
/// yet: the chip then stays hidden and the composer layout is
/// unchanged, instead of showing cumulative telemetry as if it were
/// the last turn.
fn last_turn_usage(s: &AppState) -> Option<LastTurnUsage> {
    s.selected_bot
        .as_deref()
        .and_then(|bot_id| s.last_turn_usage.get(bot_id).copied())
}

/// Turkish thousands grouping for chip numbers (128400 -> "128.400"),
/// mirroring the usage screen's `fmt_int`.
fn fmt_tokens(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

/// (short chip text, hover detail) for a last-turn usage summary.
/// Cache read and write are separate axes; the accounting layer reports
/// them as measured counts (zero when the runtime exposed no cache axis),
/// so an `Option` `None` is only a defensive case and renders as "—".
/// Locally-estimated counts are marked with a "~" prefix in both texts.
fn token_chip_texts(u: &LastTurnUsage) -> (String, String) {
    let mark_num = |v: u64| {
        let text = fmt_tokens(v);
        if u.estimated {
            format!("~{text}")
        } else {
            text
        }
    };
    let mark_cache = |axis: Option<u64>| match axis {
        Some(v) => mark_num(v),
        None => "—".to_string(),
    };
    let mark_cache_detail = |axis: Option<u64>| match axis {
        Some(v) => mark_num(v),
        None => "— (bilinmiyor)".to_string(),
    };
    let short = format!(
        "{} giriş · {} önbellek okuma · {} önbellek yazma · {} çıkış",
        mark_num(u.input),
        mark_cache(u.cache_read),
        mark_cache(u.cache_write),
        mark_num(u.output)
    );
    let estimated = if u.estimated { " (tahmini)" } else { "" };
    let detail = format!(
        "Son bildirilen tur: {} giriş · {} önbellek okuma · {} önbellek yazma · {} çıkış tokenı{estimated}",
        mark_num(u.input),
        mark_cache_detail(u.cache_read),
        mark_cache_detail(u.cache_write),
        mark_num(u.output),
    );
    (short, detail)
}

/// Compact last-turn token chip, in the draft-attachment chip skin
/// (inset fill, hairline, ROW radius). Hidden entirely while there is no
/// per-turn data, so the composer layout is unchanged in that case.
fn token_chip(s: &AppState, theme: &UiTheme) -> Option<El> {
    let usage = last_turn_usage(s)?;
    let (short, detail) = token_chip_texts(&usage);
    Some(
        row()
            .key("composer-token-chip")
            .label(short.clone())
            .help(detail)
            .w_full()
            .h(hit::SM)
            .px(12.0)
            .gap(8.0)
            .radius(radius::ROW)
            .fill(theme.inset)
            .border(1.0, theme.border)
            .center_y()
            .transition(
                Transition::offset(0.0, -6.0)
                    .combined(Transition::opacity())
                    .springs(mot::pair(mot::settle())),
            )
            // Non-interactive display: tooltip only, no hover glow (hover would imply pressable).
            .child(
                col().grow(1.0).min_w(0.0).child(
                    text(short)
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .truncate(),
                ),
            ),
    )
}

/// Draft attachment chips: one row per file with upload state, retry on
/// failure, and removal. Editing a queued draft restores its chips here.
fn attachments_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col().key("draft-attachments").w_full().gap(6.0);
    for att in &s.draft_attachments {
        let size = att
            .size_bytes
            .map(|n| format!(" · {}", human_bytes(n)))
            .unwrap_or_default();
        let (line, failed) = match &att.status {
            DraftAttachStatus::Uploading => {
                (format!("{} ({size}) yükleniyor…", att.filename), false)
            }
            DraftAttachStatus::Ready => (format!("{} ({size})", att.filename), false),
            DraftAttachStatus::Failed(err) => (
                format!("{} ({size}) yüklenemedi: {err}", att.filename),
                true,
            ),
        };
        let mut chip = row()
            .key(format!("draft-att-{}", att.local_id))
            .w_full()
            .h(hit::SM)
            .px(12.0)
            .gap(8.0)
            .radius(radius::ROW)
            .fill(theme.inset)
            .border(1.0, theme.border)
            .center_y()
            .transition(
                Transition::offset(0.0, -6.0)
                    .combined(Transition::opacity())
                    .springs(mot::pair(mot::settle())),
            )
            .child(
                col().grow(1.0).min_w(0.0).child(
                    text(line)
                        .font(ts::LABEL)
                        .color(if failed {
                            theme.warning
                        } else {
                            theme.text_secondary
                        })
                        .truncate(),
                ),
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
    let (bot_fill, bot_ink) = s
        .selected_bot_profile()
        .map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let seg = |auto: bool, label2: &'static str| {
        let active = s.approval_mode_auto == auto;
        let ink = if active {
            bot_ink
        } else {
            theme.text_secondary
        };
        let mut btn = el()
            .key(if auto {
                "approval-seg-auto"
            } else {
                "approval-seg-ask"
            })
            .role("button")
            .label(if auto {
                "Onay modu: Otomatik"
            } else {
                "Onay modu: Sor"
            })
            .focusable(true)
            .h(hit::XS)
            .px(10.0)
            .radius(radius::CARD)
            .fill(with_alpha(theme.text, 0.0))
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .press_scale(0.96)
            .token_press_motion(mot::press(), mot::press())
            .center()
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .on_press(move |st: &mut AppState| st.approval_mode_auto = auto);
        if active {
            btn = btn.child(
                el().key("approval-mode-pill")
                    .matched("approval-mode-pill")
                    .matched_in_place()
                    .matched_motion(mot::chip())
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(radius::CARD)
                    .fill(bot_fill),
            );
        }
        btn.child(
            row()
                .key(if auto {
                    "approval-seg-auto-label"
                } else {
                    "approval-seg-ask-label"
                })
                .gap(5.0)
                .center_y()
                .child(icon(if auto { &icons::ZAP } else { &icons::APPROVALS }, 13.0).color(ink))
                .child(text(label2).font(ts::LABEL).color(ink)),
        )
    };
    row()
        .key("approval-mode-segment")
        .role("group")
        .label(format!(
            "Onay modu: {}",
            if s.approval_mode_auto {
                "Otomatik"
            } else {
                "Sor"
            }
        ))
        .gap(2.0)
        .padding(2.0)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(seg(false, "Sor"))
        .child(seg(true, "Otomatik"))
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, safe_bottom: f32) -> El {
    let busy = s
        .selected_bot_profile()
        .map(|b| s.is_bot_busy(&b.id))
        .unwrap_or(false);

    let mut inner = col()
        .w_full()
        .max_w(crate::chat::READING_MEASURE)
        .gap(8.0)
        .animate_layout()
        .motion(mot::expand());
    if !s.queue.is_empty() {
        // Slice 3+4: the queue strip opens from its top edge (it is 0 → 36 pt per row)
        // instead of growing by a whole row in one frame.
        inner = inner.child(
            queue_strip(s, kit, theme).transition(
                Transition::reveal(Edge::Top)
                    .combined(Transition::opacity())
                    .springs(mot::pair(mot::settle())),
            ),
        );
    }
    if !s.draft_attachments.is_empty() {
        inner = inner.child(attachments_strip(s, kit, theme));
    }
    if let Some(note) = &s.bench_note {
        inner = inner.child(text(note.clone()).font(ts::CAPTION).color(theme.text_faint));
    }
    // Last-turn token chip: present only when per-turn usage exists in
    // state (see `last_turn_usage`); absent data leaves layout untouched.
    if let Some(chip) = token_chip(s, theme) {
        inner = inner.child(chip);
    }

    // One identity for both states: Send and Stop are the same icon-only
    // button (arrow-up / filled square), so a busy flip recolours the
    // element that is already there instead of replacing it. The full
    // label rides in the tooltip and the accessible name (rail pattern);
    // hit::SM matches the attach button beside it.
    // spec.md:119: "yazı yokken soluk ve pasiftir" — an empty draft must
    // not look pressable: disabled drops focus and the press (guarded
    // below) and dims the button to 40% opacity, the old Submit skin's
    // disabled_opacity.
    let send_disabled = !busy
        && ((s.draft.text.trim().is_empty() && !s.draft_has_ready_attachment())
            || s.draft_has_pending_attachment());
    let (accent_fill, accent_ink) = s
        .selected_bot_profile()
        .map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let (send_label, send_fill, send_ink, send_glyph) = if busy {
        (
            "Durdur",
            with_alpha(theme.danger, 0.14),
            theme.danger,
            &icons::STOP,
        )
    } else {
        ("Gönder", accent_fill, accent_ink, &icons::ARROW_UP)
    };
    let mut send = el()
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
        .border(
            1.0,
            if busy {
                with_alpha(theme.danger, 0.30)
            } else {
                with_alpha(theme.text, 0.0)
            },
        )
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .center()
        // Send ↔ Stop is one button in two states: the glyph swaps in place
        // (CUT), the fill follows on the inherited spring. No second
        // element, no matched flight.
        .motion_intent(MotionIntent::CUT);
    if !send_disabled {
        send = send
            .hover_scale(1.06)
            .press_scale(0.92)
            .hover_brightness(1.08)
            .token_press_motion(mot::press(), mot::press());
    }
    let send = send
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
    let attach = el()
        .key("composer-attach")
        .role("button")
        .label("Ekle")
        .help("Ekle")
        .focusable(true)
        .size(hit::SM, hit::SM)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.separator)
        .hover(theme.hover_fill)
        .hover_scale(1.06)
        .press_scale(0.93)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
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
        .child(icon(&icons::PLUS, 18.0).color(theme.text_secondary));

    let input_row = col().w_full().min_w(0.0).px(2.0).child(
        TextArea::new(&s.draft)
            .plain()
            .auto_grow(1, 6)
            .width(None)
            .placeholder(composer_placeholder)
            .label("Mesaj")
            // Ctrl+Enter-send preference: plain Return inserts a newline and
            // primary-modifier+Return submits (vendor TextArea semantics);
            // off (the default) keeps Enter-to-send exactly as before.
            .return_inserts_newline(s.rune_prefs.send_shortcut_ctrl_enter)
            // Task-8: the model accessor makes the draft field focusable
            // (Rune focuses a text field only when `input.access` exists)
            // and is where the palette hands focus back to on close.
            .on_edit(|st: &mut AppState| &mut st.draft)
            .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| st.send_or_queue_draft())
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
    );

    let mut toolbar = row().w_full().gap(8.0).center_y().child(attach);
    if !narrow {
        // <600pt: the Ask/Auto segment (~110pt) leaves the row so the
        // textarea keeps a usable share of the ~356pt column.
        toolbar = toolbar.child(segment(s, theme));
    }
    toolbar = toolbar.child(el().grow(1.0));
    if !narrow {
        let hint = if s.rune_prefs.send_shortcut_ctrl_enter {
            "Ctrl+Enter ile gönder"
        } else {
            "Enter ile gönder"
        };
        toolbar = toolbar.child(text(hint).font(ts::CAPTION).color(theme.text_faint));
    }
    toolbar = toolbar.child(send);

    let pill = col()
        .key("composer")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .radius(radius::SHEET)
        .fill(theme.composer_fill)
        .border(1.0, theme.border)
        .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
        .shadow(0.0, 4.0, theme.shadow_color())
        .child(input_row)
        .child(toolbar);

    col()
        .key("composer-zone")
        .w_full()
        .px(20.0)
        .pt(8.0)
        // Safe-area bottom inset (home indicator/browser chrome): zero on desktop.
        .pb(16.0 + safe_bottom)
        .center()
        .child(inner.child(pill))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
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
            computer: Default::default(),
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
        let mut rt = Runtime::new(
            state_with_bot(),
            composer_view,
            (900.0, 400.0),
            Env::new(true, 1.0),
        );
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
        assert!(
            (send.opacity - 0.4).abs() < 0.01,
            "empty draft dims to 40%: {}",
            send.opacity
        );
        assert!(!send.focusable, "disabled send takes no focus");
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.text.as_deref() != Some("Gönder")),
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
        assert!(
            (send.opacity - 1.0).abs() < 0.01,
            "ready send is full opacity: {}",
            send.opacity
        );
        assert!(send.focusable, "ready send is focusable");

        // Busy: same button identity becomes the stop square.
        rt.update(|s: &mut AppState, _tx| s.busy_bot = Some("bot-1".to_string()));
        rt.frame(1.0 / 60.0);
        let stop = send_info(&rt);
        assert_eq!(
            stop.label.as_deref(),
            Some("Durdur"),
            "busy flip swaps the label"
        );
        assert_eq!(
            stop.help.as_deref(),
            Some("Durdur"),
            "busy flip swaps the tooltip"
        );
        assert!((stop.opacity - 1.0).abs() < 0.01, "stop is never dimmed");
    }

    #[test]
    fn token_chip_unknown_cache_reads_as_dash_not_zero() {
        let usage = LastTurnUsage {
            input: 12_400,
            cache_read: None,
            cache_write: None,
            estimated: false,
            output: 3_210,
        };
        let (short, detail) = token_chip_texts(&usage);
        assert_eq!(
            short,
            "12.400 giriş · — önbellek okuma · — önbellek yazma · 3.210 çıkış"
        );
        assert!(detail.contains("— (bilinmiyor)"), "detail: {detail}");
        assert!(
            !short.contains("0 önbellek"),
            "unknown cache is never 0: {short}"
        );
    }

    #[test]
    fn token_chip_known_cache_shows_its_number() {
        let usage = LastTurnUsage {
            input: 900,
            cache_read: Some(128_400),
            cache_write: Some(2_500),
            estimated: false,
            output: 0,
        };
        let (short, detail) = token_chip_texts(&usage);
        assert_eq!(
            short,
            "900 giriş · 128.400 önbellek okuma · 2.500 önbellek yazma · 0 çıkış"
        );
        assert!(!detail.contains('—'), "known cache needs no dash: {detail}");
        assert!(
            !detail.contains("tahmini"),
            "reported counts carry no estimate mark: {detail}"
        );
    }

    #[test]
    fn token_chip_zero_cache_is_a_number_and_axes_are_independent() {
        // Some(0) is a reported zero, distinct from unknown (None).
        let usage = LastTurnUsage {
            input: 10,
            cache_read: Some(0),
            cache_write: None,
            estimated: true,
            output: 5,
        };
        let (short, detail) = token_chip_texts(&usage);
        assert_eq!(
            short,
            "~10 giriş · ~0 önbellek okuma · — önbellek yazma · ~5 çıkış"
        );
        assert!(detail.contains("~0 önbellek okuma"), "detail: {detail}");
        assert!(detail.contains("— (bilinmiyor)"), "detail: {detail}");
        assert!(
            detail.ends_with("(tahmini)"),
            "estimated counts are marked: {detail}"
        );
    }

    #[test]
    fn fmt_tokens_grouping_edges() {
        assert_eq!(fmt_tokens(0), "0");
        assert_eq!(fmt_tokens(999), "999");
        assert_eq!(fmt_tokens(1000), "1.000");
        assert_eq!(fmt_tokens(999_999), "999.999");
        assert_eq!(fmt_tokens(1_000_000), "1.000.000");
        assert_eq!(fmt_tokens(u64::MAX), "18.446.744.073.709.551.615");
    }

    #[test]
    fn token_chip_hidden_while_state_has_no_per_turn_usage() {
        // No reported turn for this bot yet, so the chip must not
        // render at all — and the pill layout stays intact.
        let s = state_with_bot();
        assert!(last_turn_usage(&s).is_none());
        let mut rt = Runtime::new(s, composer_view, (900.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.key.as_deref() != Some("composer-token-chip")),
            "no token chip element without per-turn data"
        );
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.text.as_deref().is_none_or(|t| !t.contains("önbellek"))),
            "no fabricated token figures drawn"
        );
        let _ = send_info(&rt);
    }

    #[test]
    fn token_chip_visible_once_last_turn_usage_is_stored() {
        // The TurnCompleted arm stores the reported usage per bot
        // (state/events.rs); from then on the chip renders that bot's
        // last turn above the pill.
        let mut s = state_with_bot();
        s.last_turn_usage.insert(
            "bot-1".to_string(),
            LastTurnUsage {
                input: 12_400,
                cache_read: Some(128_400),
                cache_write: None,
                estimated: true,
                output: 3_210,
            },
        );
        assert_eq!(
            last_turn_usage(&s),
            Some(LastTurnUsage {
                input: 12_400,
                cache_read: Some(128_400),
                cache_write: None,
                estimated: true,
                output: 3_210,
            }),
            "the selected bot's stored usage is the chip source"
        );
        let mut rt = Runtime::new(s, composer_view, (900.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let chip = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("composer-token-chip"))
            .expect("token chip laid out once usage exists");
        assert_eq!(
            chip.label.as_deref(),
            Some("~12.400 giriş · ~128.400 önbellek okuma · — önbellek yazma · ~3.210 çıkış")
        );
        assert!(
            chip.help
                .as_deref()
                .is_some_and(|h| h.ends_with("(tahmini)")),
            "estimated counts keep their mark in the detail: {:?}",
            chip.help
        );
        let _ = send_info(&rt);
    }

    /// Focused composer runtime with a draft caret at the end, ready for
    /// key events (the vendor TextArea tests drive the same way).
    fn composer_key_rt(ctrl_enter_pref: bool) -> Runtime<AppState> {
        let mut s = state_with_bot();
        s.rune_prefs.send_shortcut_ctrl_enter = ctrl_enter_pref;
        s.draft.text = "merhaba".to_string();
        let end = s.draft.text.chars().count();
        s.draft.anchor = end;
        s.draft.focus = end;
        s.draft.focused = true;
        let mut rt = Runtime::new(s, composer_view, (900.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        rt
    }

    fn sent_user_texts(rt: &Runtime<AppState>) -> Vec<String> {
        rt.state
            .messages
            .iter()
            .filter(|m| m.role == kumo_proto::MessageRole::User)
            .map(|m| m.text.clone())
            .collect()
    }

    #[test]
    fn enter_sends_when_ctrl_enter_pref_off() {
        // Default mode (pref off): plain Enter submits exactly as before.
        let mut rt = composer_key_rt(false);
        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(sent_user_texts(&rt), ["merhaba"], "Enter submits the draft");
        assert!(rt.state.draft.text.is_empty(), "draft clears on send");
        assert_eq!(rt.state.busy_bot.as_deref(), Some("bot-1"));
    }

    #[test]
    fn enter_newlines_and_primary_enter_sends_when_ctrl_enter_pref_on() {
        let mut rt = composer_key_rt(true);
        // Plain Enter now inserts a newline and submits nothing.
        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.draft.text, "merhaba\n",
            "plain Enter inserts a newline"
        );
        assert!(sent_user_texts(&rt).is_empty(), "plain Enter must not send");
        assert!(rt.state.busy_bot.is_none());

        // Primary modifier + Enter (Ctrl on Windows/Linux, per the vendor
        // Mods contract) submits through the same on_submit path.
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods {
                cmd: true,
                ctrl: true,
                ..Mods::default()
            },
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            sent_user_texts(&rt),
            ["merhaba"],
            "primary+Enter submits (trimmed)"
        );
        assert!(rt.state.draft.text.is_empty(), "draft clears on send");
        assert_eq!(rt.state.busy_bot.as_deref(), Some("bot-1"));
    }
}
