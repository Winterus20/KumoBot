use super::*;
use crate::state::{MsgSegment, ToolLine};

/// Timeline scroll following: stick-to-bottom only while the
/// `chat_stick_bottom` preference is on; off uses the plain default
/// spec (the viewport opens at the top and keeps its position).
pub(super) fn timeline_scroll_spec(s: &AppState) -> ScrollSpec {
    if s.rune_prefs.chat_stick_bottom {
        ScrollSpec::stick_bottom()
    } else {
        ScrollSpec::default()
    }
}

pub(super) fn timeline(
    s: &AppState,
    kit: &Arc<Kit>,
    theme: &UiTheme,
    main_width: f32,
    panel_w: f32,
) -> El {
    // Inner width the rows lay out in (the column has px(20) each side):
    // the user bubble cap and the approval-card stacking read this, so a
    // 412 pt window (356 pt main, 316 pt content) bounds every row's content.
    let content_w = ((reading_width(main_width - panel_w)) - 40.0).max(0.0);
    // Search focus view ("mesaja git"): while an in-chat search result is
    // focused, the pane shows only that message and its neighbours. It is
    // drawn before the empty state and the virtualized transcript, and it
    // returns early, so the full-timeline path below keeps its exact
    // virtualization/stick-bottom behaviour.
    if s.search_focus_window().is_some() {
        return search_focus_view(s, kit, theme, content_w);
    }
    if s.timeline.is_empty() {
        return empty_state(s, theme);
    }
    let kit2 = kit.clone();
    let theme2 = *theme;
    // ONE continuous surface, no floating sheet and no gutters:
    //
    // The chat column is the most prominent surface in the window, so the pane
    // itself (chat-main, `surface`) carries the whole area between the header and
    // the composer. The reading measure (760 pt) is kept by a centered
    // per-row box inside the full-width viewport - alignment, not a different
    // fill: at this width the text
    // line runs ~105 characters and nothing draws an edge around it.
    // The fill is one flat `theme.surface` - the soft vertical falloff
    // (`chat_falloff`) was removed on visual review: it darkened the lower half
    // of the pane and broke tone at the composer seam. One continuous surface is
    // the deliberate choice (the state.md "tek sürekli yüzey" call, superseding
    // K2's anti-flat-slab gradient here); the reading well keeps the dominant-
    // colour share in check instead.
    //
    // The stack is NOT the viewport: Rune wants .virtual_rows(..) and its
    // .growth(..) on a child column inside .scroll(..), so the viewport box keeps
    // the pane's height instead of taking the stack's presented height (the two
    // render warnings --settle used to print; K8 = 0 now).
    row()
        .key("timeline-wrap")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(14.0)
        .fill(theme.surface)
        .center()
        .child(
            col()
                .key("timeline-list")
                .w_full()
                .h_full()
                .min_h(0.0)
                // Slice 3+4: the reading measure loses 344 pt when the panel opens. The
                // per-row measure box below holds its landing width so the words
                // wrap once and the whole column glides, instead of re-wrapping
                // on every frame. The viewport itself is full pane width
                // (2026-12-11): wheel over the wells beside the measure
                // scrolls again, instead of landing on the inert wrap row.
                .shrink()
                .scroll(timeline_scroll_spec(s))
                // Short transcripts sit at the bottom (the newest message meets
                // the composer, as in every chat): the spacer takes the leftover
                // viewport height while the rows do not fill it and collapses to
                // 0 once they do, so `stick_bottom` scrolling is untouched.
                .child(el().key("timeline-grow").w_full().grow(1.0))
                .child(
                    col()
                        .key("timeline-rows")
                        .w_full()
                        .growth(GrowthSpec::default())
                        .px(20.0)
                        .py(12.0)
                        .gap(14.0)
                        .virtual_rows(
                            s.timeline.len(),
                            88.0,
                            |st: &AppState, i: usize| {
                                std::borrow::Cow::Owned(st.timeline[i].key(st))
                            },
                            move |st: &AppState, i: usize| {
                                // Per-row measure box, centered in the full-width
                                // viewport: rows keep their exact geometry, the
                                // wells beside them stay inside the scroll area.
                                row().w_full().center().child(
                                    el().w(content_w).hold_landing_width().child(render_item(
                                        st,
                                        &kit2,
                                        &theme2,
                                        &st.timeline[i],
                                        content_w,
                                    )),
                                )
                            },
                        )
                        .virtual_rows_version(s.timeline_version),
                )
                // Phase-0 presence slot: always laid out (28 pt reserved)
                // so the turn-start row appearing at the bottom never
                // jumps the transcript; the row itself only renders
                // while the selected bot is busy with no streaming row.
                .child(presence_slot(s, theme, content_w))
                // Orphan failed sends (no live message row owns the
                // failure, e.g. after a history reload replaced it):
                // the same danger line + retry, keyed by retained
                // payload index, so no failure is ever invisible.
                .child(orphan_send_errors(s, theme, content_w)),
        )
}

/// Label of the focus view's way back to the full transcript (one constant
/// so the button's name and its visible text cannot drift apart).
const SEARCH_FOCUS_BACK: &str = "‹ Sohbete dön";

/// Inner width under which the focus strip turns compact: four text
/// buttons need ~355 pt and the 412 pt window leaves a 316 pt well, so
/// below this the copy button drops to its icon (name + tooltip stay).
const STRIP_COMPACT_W: f32 = 420.0;

/// Thin strip button of the focus view: the same quiet button the rewind
/// notice uses (transparent fill, hover token, press feedback, focus ring,
/// accessible name on a text button). The visible text is the name, so no
/// tooltip is added (DESIGN.md icon-button standard); `compact` tightens
/// the padding for the 316 pt narrow well.
fn focus_strip_button(theme: &UiTheme, key: &str, label: &str, compact: bool) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(hit::SM)
        .px(if compact { 8.0 } else { 10.0 })
        .gap(6.0)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .press_scale(0.97)
        .token_press_motion(mot::press(), mot::press())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .center_y()
}

/// Header strip of the focus view: "‹ Sohbete dön", the previous/next
/// result steps (only when they would move) and Copy of the focused
/// message. One row, never a panel: the transcript below is the content.
///
/// Under `STRIP_COMPACT_W` (the narrow well: 412 pt window, rail 56,
/// px(20) each side) four text buttons do not fit and the copy button
/// would be clipped, so its words drop to the icon plus its accessible
/// name and tooltip (COPY.md R6); the prev/next steps keep their words
/// because no directional glyph exists in the icon set.
fn search_focus_strip(s: &AppState, theme: &UiTheme, content_w: f32) -> El {
    let hit = s.focused_search_hit().cloned();
    let copied = hit
        .as_ref()
        .is_some_and(|h| s.copied_msg.as_deref() == Some(h.id.as_str()));
    let compact = content_w < STRIP_COMPACT_W;
    let mut out = row()
        .key("search-focus-strip")
        .role("toolbar")
        .label("Arama sonucu")
        .w_full()
        .h(hit::SM)
        .gap(4.0)
        .center_y()
        .child(
            focus_strip_button(theme, "search-focus-back", SEARCH_FOCUS_BACK, compact)
                .on_press(|st: &mut AppState, tx: &mut rune::Tx| st.close_search_focus(tx))
                .child(
                    text(SEARCH_FOCUS_BACK)
                        .font(ts::LABEL)
                        .color(theme.text),
                ),
        );
    if s.search_focus_has_prev() {
        out = out.child(
            focus_strip_button(theme, "search-focus-prev", "Önceki sonuç", compact)
                .on_press(|st: &mut AppState| st.step_search_focus(false))
                .child(
                    text("Önceki sonuç")
                        .font(ts::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    }
    if s.search_focus_has_next() {
        out = out.child(
            focus_strip_button(theme, "search-focus-next", "Sonraki sonuç", compact)
                .on_press(|st: &mut AppState| st.step_search_focus(true))
                .child(
                    text("Sonraki sonuç")
                        .font(ts::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    }
    out = out.child(el().grow(1.0).min_w(0.0));
    if let Some(h) = hit.filter(|h| !h.text.is_empty()) {
        let copy_text = h.text.clone();
        let copy_id = h.id.clone();
        let copy_label = if copied { "Kopyalandı" } else { "Mesajı kopyala" };
        // The visible word ("Kopyala") is shorter than the accessible name,
        // so the tooltip/name pair is what tells a screen reader and a
        // hovering pointer the same thing; compact mode drops the word and
        // keeps both.
        let mut copy = focus_strip_button(theme, "search-focus-copy", copy_label, compact)
            .help(copy_label)
            .on_press(move |st: &mut AppState, tx: &mut Tx| {
                tx.copy(copy_text.clone());
                st.note_copied_message(&copy_id);
            })
            .child(
                icon(if copied { &icons::CHECK } else { &icons::COPY }, 14.0).color(
                    if copied {
                        theme.success
                    } else {
                        theme.text_secondary
                    },
                ),
            );
        if !compact {
            copy = copy.child(
                text(if copied { "Kopyalandı" } else { "Kopyala" })
                    .font(ts::LABEL)
                    .color(if copied {
                        theme.success
                    } else {
                        theme.text_secondary
                    }),
            );
        }
        out = out.child(copy);
    }
    out
}

/// "Mesaja git" focus view: the target row plus its
/// ±`state::search::SEARCH_FOCUS_RADIUS` timeline neighbours (day headers,
/// worked rows and approval cards included), top-aligned in a scroll
/// column that never sticks to the bottom — the pinned context must not
/// follow a live turn's growth. The target carries a frame plus a light
/// accent wash so the eye lands on it; this is a locator, not a control,
/// and the strip's button names are what the user acts on.
/// Nothing here is virtualized: the window is at most 13 items.
fn search_focus_view(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme, content_w: f32) -> El {
    let Some((start, end)) = s.search_focus_window() else {
        return empty_state(s, theme);
    };
    let target = s.search_focus_target_index();
    let accent = crate::bot_list::bot_accent_or(s, theme);
    let kit2 = kit.clone();
    let theme2 = *theme;
    let mut rows = col()
        .key("search-focus-list")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(14.0)
        .growth(GrowthSpec::default());
    for i in start..=end {
        let item = &s.timeline[i];
        let body = render_item(s, &kit2, &theme2, item, content_w);
        let cell = if target == Some(i) {
            el().key("search-focus-target")
                .w_full()
                .radius(radius::SHEET)
                .fill(with_alpha(accent, 0.10))
                .border(1.0, with_alpha(accent, 0.55))
                .padding(8.0)
                .child(body)
        } else {
            el()
                .key(format!("search-focus-row-{i}"))
                .w_full()
                .child(body)
        };
        rows = rows.child(
            row()
                .key(format!("search-focus-item-{i}"))
                .w_full()
                .center()
                .child(el().w(content_w).hold_landing_width().child(cell)),
        );
    }
    row()
        .key("search-focus-wrap")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(14.0)
        .fill(theme.surface)
        .center()
        .child(
            col()
                .key("search-focus-column")
                .w_full()
                .h_full()
                .min_h(0.0)
                .shrink()
                .child(
                    row()
                        .w_full()
                        .center()
                        .child(el().w(content_w).child(search_focus_strip(s, theme, content_w))),
                )
                .child(
                    col()
                        .key("search-focus-scroll")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .shrink()
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(rows),
                ),
        )
}

fn empty_state(s: &AppState, theme: &UiTheme) -> El {
    // The timeline's empty state is one sentence reporting what the client knows so far.
    // Its words and the box holding them swap when the first data lands, and that change
    // comes from the worker, not from input: declared CUT (a new sentence, no roll) and
    // STEP (the box takes the new words' width in that frame, and lands at once even
    // under `--prefer reduce-motion`).
    let sentence = |t: String| {
        text(t)
            .font(ts::BODY)
            .color(theme.text_secondary)
            .motion(mot::travel())
            .instant_changes()
            .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
    };
    // The centring box re-lays out with the sentence, so it carries the same marks: the
    // gate reports the width step on the box as well as on the words.
    let mut inner = col()
        .key("empty-state")
        .gap(16.0)
        .px(20.0)
        .center()
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP);
    if let Some(p) = s.selected_bot_profile() {
        inner = inner.child(avatar_slot(p, s, theme, 68.0, true));
        // The WP1 hero (bound here, its only call site) carries the
        // greeting the sentence used to; reduced motion gets the plain
        // column with no reveal layer.
        inner = inner.child(crate::empty_state::hero(
            &format!("Merhaba, ben {}", p.name),
            "Bir görev ver…",
            theme,
            s.avatar_motion_off(),
        ));
        if let Some(presence) = turn_presence(s, theme) {
            inner = inner.child(presence);
        } else {
            // Same 28 pt strip the presence row occupies: reserving it
            // while idle keeps the hero and the starter chips from
            // shifting when a busy turn's presence row arrives.
            inner = inner.child(el().key("turn-presence-reserve").w_full().h(28.0));
        }
        inner = inner.child(starter_chips(p, theme, s.avatar_motion_off()));
    } else if s.connection == ConnectionStatus::Connecting {
        inner = inner.child(sentence("Bağlanıyor…".to_string()));
    } else {
        inner = inner.child(sentence("Henüz bot yok.".to_string()));
    }
    row()
        .key("timeline-empty")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(inner)
}

/// Elapsed turn time stays hidden for the first seconds (anti-flicker:
/// fast turns never flash a counter), then rides beside the phase word.
pub(super) const BUSY_VISIBLE_AFTER_SECS: f64 = 5.0;

/// Honest elapsed label for a running turn: whole seconds under a
/// minute, "N dk S sn" past it, "N sa D dk" past the hour. No invented
/// precision — the poll clock only ever earns whole seconds here.
pub(super) fn format_elapsed_secs(secs: f64) -> String {
    let total = secs.max(0.0) as u64;
    if total < 60 {
        format!("{total} sn")
    } else if total < 3600 {
        format!("{} dk {} sn", total / 60, total % 60)
    } else {
        format!("{} sa {} dk", total / 3600, (total % 3600) / 60)
    }
}

/// Phase-0 presence row: the selected bot is busy and no assistant row
/// is streaming yet (the cold-open gap before the first token/tool
/// envelope). View-only — it never touches message lifetime: live
/// avatar + phase word + elapsed time once the turn earns it.
fn turn_presence(s: &AppState, theme: &UiTheme) -> Option<El> {
    let bot_id = s.selected_bot.as_deref()?;
    if !s.is_bot_busy(bot_id) || s.messages.iter().any(|m| m.bot_id == bot_id && m.streaming) {
        return None;
    }
    let p = s.selected_bot_profile()?;
    let elapsed = s
        .busy_elapsed_secs(bot_id)
        .filter(|e| *e >= BUSY_VISIBLE_AFTER_SECS);
    // Offline, the busy triple is stale display only: it is never
    // silently cleared here, but the presence row says the turn
    // state is unknown and points at Durdur (the composer keeps it
    // while busy) instead of claiming the bot is thinking.
    let offline = s.connection == ConnectionStatus::Offline;
    let phase = if offline {
        "Durum bilinmiyor…"
    } else {
        "Düşünüyor…"
    };
    let mut label = format!("Çalışıyor: {phase}");
    if offline {
        label.push_str(" — durdurmak için Durdur");
    }
    if let Some(e) = elapsed {
        label.push_str(&format!(" ({})", format_elapsed_secs(e)));
    }
    let mut row_el = row()
        .key("turn-presence")
        .role("status")
        .label(label)
        .w_full()
        .min_h(28.0)
        .gap(10.0)
        .center_y()
        .child(avatar_slot(p, s, theme, 28.0, true))
        .child(
            text(phase)
                .key("turn-presence-label")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    if offline {
        row_el = row_el.child(
            text("Durdurmak için Durdur")
                .key("turn-presence-stop-hint")
                .font(ts::CAPTION)
                .color(theme.danger),
        );
    }
    if let Some(e) = elapsed {
        row_el = row_el.child(
            text(format_elapsed_secs(e))
                .key("turn-presence-elapsed")
                .font(ts::CAPTION)
                .color(theme.text_faint),
        );
    }
    Some(
        row_el.transition(
            Transition::offset(0.0, 6.0)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::settle())),
        ),
    )
}

/// The presence slot at the foot of the scroll stack: same reading
/// measure as the rows, 28 pt reserved even when no turn is running so
/// the row's arrival never shifts the transcript (the reserved strip
/// is empty space at the bottom of the stick-to-bottom stack).
fn presence_slot(s: &AppState, theme: &UiTheme, content_w: f32) -> El {
    let inner = turn_presence(s, theme)
        .unwrap_or_else(|| el().key("turn-presence-reserve").w_full().h(28.0));
    row()
        .key("timeline-presence-wrap")
        .w_full()
        .px(20.0)
        .pb(12.0)
        .center()
        .child(el().w(content_w).child(inner))
}

/// Orphan failed sends for the selected bot: retained payloads whose
/// optimistic row no longer exists (a history reload replaced it, or
/// the failure arrived without a matching row). Each renders the
/// same problem-plus-fix line and retry chip as the in-row send
/// error, keyed by its `failed_sends` index for
/// `retry_failed_send_at`. Zero-height when there are none.
fn orphan_send_errors(s: &AppState, theme: &UiTheme, content_w: f32) -> El {
    let Some(bot_id) = s.selected_bot.as_deref() else {
        return el().key("orphan-send-errors").h(0.0);
    };
    let mut out = col()
        .key("orphan-send-errors")
        .w(content_w)
        .min_w(0.0)
        .gap(6.0);
    let mut any = false;
    for (idx, failed) in s.failed_sends.iter().enumerate() {
        if failed.bot_id != bot_id {
            continue;
        }
        let has_row = failed
            .message_id
            .as_ref()
            .is_some_and(|mid| s.messages.iter().any(|m| &m.id == mid));
        if has_row {
            continue;
        }
        any = true;
        let err_text = if failed.error.trim().is_empty() {
            "bağlantı kurulamadı".to_string()
        } else {
            failed.error.clone()
        };
        let preview: String = failed.content.chars().take(60).collect();
        let line = if preview.trim().is_empty() {
            format!("Gönderilemedi: {err_text}")
        } else {
            format!("“{preview}” gönderilemedi: {err_text}")
        };
        out = out.child(
            row()
                .key(format!("orphan-send-{idx}"))
                .role("status")
                .label(line.clone())
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(line)
                        .key(format!("orphan-send-text-{idx}"))
                        .font(ts::CAPTION)
                        .color(theme.danger)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    row()
                        .key(format!("orphan-send-retry-{idx}"))
                        .role("button")
                        .label("Tekrar gönder")
                        .focusable(true)
                        .h(hit::SM)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(theme.inset)
                        .border(1.0, theme.separator)
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .center_y()
                        .on_press(move |st: &mut AppState| st.retry_failed_send_at(idx))
                        .child(text("Tekrar gönder").font(ts::LABEL).color(theme.danger)),
                ),
        );
    }
    if any {
        out
    } else {
        el().key("orphan-send-errors").h(0.0)
    }
}

/// Empty-transcript starter chips: the right panel's "Dene" prompts
/// copied verbatim (same press behaviour — fill the composer and focus
/// it), headed by the selected bot's name. Only on the empty timeline
/// with a bot selected; the panel keeps its own copy. Each prompt is a
/// chip row on the composer attachment-chip surface (inset fill,
/// hairline, ROW radius - composer.rs token/attachment chips); the
/// label rides the palette-row grow/truncate wrapper so a narrow
/// window truncates instead of overflowing.
fn starter_chips(p: &kumo_proto::BotProfile, theme: &UiTheme, reduced: bool) -> El {
    let prompts = [
        "Son yaptığın işi özetle",
        "Bu projede ilgili dosyaları bul ve açıkla",
        "Şu hatayı araştır: ",
    ];
    let stagger = rune::Stagger::new(mot::STAGGER_STEP);
    let n_prompts = prompts.len();
    let mut col_el = col()
        .key("empty-starters")
        .w_full()
        .gap(8.0)
        .pt(4.0)
        .center()
        .child(
            text(format!("{} ile ilk işin:", p.name))
                .key("empty-starters-heading")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    for (i, prompt) in prompts.iter().enumerate() {
        let prompt_text = prompt.to_string();
        let mut chip = row()
            .key(format!("empty-prompt-{i}"))
            .role("button")
            .label(prompt_text.clone())
            .focusable(true)
            .w_full()
            .min_w(0.0)
            .max_w(360.0)
            .h(hit::MD)
            .px(14.0)
            .gap(10.0)
            .radius(radius::CARD)
            .fill(theme.raised)
            .border(1.0, theme.border)
            .hover_group()
            .hover(theme.hover_fill)
            .hover_border(theme.border_strong)
            .press_scale(0.985)
            .token_hover_motion(mot::hover(), mot::hover())
            .token_press_motion(mot::press(), mot::press())
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .center_y()
            .on_press(move |st: &mut AppState, tx: &mut Tx| {
                st.draft.text = prompt_text.clone();
                let n = st.draft.text.chars().count();
                st.draft.anchor = n;
                st.draft.focus = n;
                tx.focus_when_shown("composer-input", false);
            })
            .child(
                col().grow(1.0).min_w(0.0).child(
                    text(prompt.to_string())
                        .font(ts::LABEL)
                        .color(theme.text)
                        .truncate(),
                ),
            )
            .child(
                icon(&icons::CHEVRON_DOWN, 14.0)
                    .color(theme.text_faint)
                    .rotate(-std::f32::consts::FRAC_PI_2)
                    .group_scale(1.15)
                    .group_color(theme.text)
                    .group_motion(mot::hover(), mot::hover()),
            );
        if !reduced {
            chip = chip
                .transition(
                    Transition::offset(0.0, 10.0)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::open())),
                )
                .enter_delay(stagger.delay(i, n_prompts));
        }
        col_el = col_el.child(chip);
    }
    col_el
}

fn render_item(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    item: &TimelineItem,
    content_w: f32,
) -> El {
    match item {
        TimelineItem::Day(day) => row()
            .key(format!("day-{day}"))
            .w_full()
            .gap(12.0)
            .py(4.0)
            .center_y()
            .child(el().grow(1.0).h(1.0).fill(theme.separator))
            .child(
                el().px(10.0)
                    .py(3.0)
                    .radius(radius::SHEET)
                    .fill(theme.inset)
                    .border(1.0, theme.separator)
                    .child(text(day.clone()).font(ts::CAPTION).color(theme.text_faint)),
            )
            .child(el().grow(1.0).h(1.0).fill(theme.separator)),
        TimelineItem::User(i) => {
            let (fill, ink) = s
                .selected_bot_profile()
                .map(crate::bot_list::bot_identity_pair)
                .unwrap_or((theme.accent, theme.accent_fg));
            user_row(
                s,
                theme,
                &s.messages[*i],
                &s.attachment_thumbs,
                content_w,
                fill,
                ink,
            )
        }
        TimelineItem::Assistant(i) => assistant_row(s, kit, theme, &s.messages[*i]),
        TimelineItem::Worked(i) => worked_row(s, theme, &s.messages[*i]),
        TimelineItem::Approval(i) => {
            approval_card::render(s, kit, theme, &s.approvals[*i], content_w)
        }
    }
}

/// Compact icon button of a message action row: quiet secondary ink on a
/// transparent fill, hover fill + hover motion, press feedback, focus ring
/// and an accessible name (with the same words as its tooltip).
fn msg_action_icon(
    theme: &UiTheme,
    key: String,
    label: &str,
    glyph: &'static rune::Icon,
    ink: rune::Color,
) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .size(hit::SM, hit::SM)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .hover_scale(1.05)
        .press_scale(0.94)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .center()
        .child(icon(glyph, 16.0).color(ink))
}

/// Whether a user message row has a server id to rewind to. The optimistic
/// client rows minted at send time (`local-N`) name nothing on the daemon
/// until `TurnStarted` renames them to the persisted `user_message_id`;
/// rows that stay `local-N` (still in flight, or a failed send the server
/// never stored) hide the rewind button while Copy keeps working.
fn rewindable_user_message(m: &ChatMsg) -> bool {
    !m.id.is_empty() && !m.id.starts_with("local-")
}

/// Action controls of one user message, laid out right-aligned under the
/// bubble: Copy ("Mesajı kopyala", only when there is text) and Rewind
/// ("Buraya geri dön", only for rows the server persisted). While this is
/// the last copied message the copy button swaps to the check glyph on
/// success ink and a "Kopyalandı" note sits beside it (state, not colour
/// alone).
fn user_actions(s: &AppState, theme: &UiTheme, m: &ChatMsg) -> El {
    let copied = s.copied_msg.as_deref() == Some(m.id.as_str());
    let mut out = row()
        .key(format!("msg-actions-inner-{}", m.id))
        .gap(2.0)
        .center_y();
    if copied {
        out = out.child(
            text("Kopyalandı")
                .key(format!("msg-copied-note-{}", m.id))
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    }
    if !m.text.is_empty() {
        let copy_text = m.text.clone();
        let copy_id = m.id.clone();
        out = out.child(
            msg_action_icon(
                theme,
                format!("msg-copy-{}", m.id),
                if copied { "Kopyalandı" } else { "Mesajı kopyala" },
                if copied { &icons::CHECK } else { &icons::COPY },
                if copied {
                    theme.success
                } else {
                    theme.text_secondary
                },
            )
            .on_press(move |st: &mut AppState, tx: &mut Tx| {
                tx.copy(copy_text.clone());
                st.note_copied_message(&copy_id);
            }),
        );
    }
    if rewindable_user_message(m) {
        let rewind_bot = m.bot_id.clone();
        let rewind_msg = m.id.clone();
        out = out.child(
            msg_action_icon(
                theme,
                format!("msg-rewind-{}", m.id),
                "Buraya geri dön",
                &icons::REWIND,
                theme.text_secondary,
            )
            .on_press(move |st: &mut AppState, tx: &mut Tx| {
                st.open_rewind_dialog(&rewind_bot, &rewind_msg);
                // The confirmation opens with focus on its safe action, so
                // Escape/Tab/Enter work at once and focus never stays
                // stranded behind the dialog.
                tx.focus_when_shown("rewind-cancel", false);
            }),
        );
    }
    out
}

fn user_row(
    s: &AppState,
    theme: &UiTheme,
    m: &ChatMsg,
    thumbs: &std::collections::HashMap<String, rune::Image>,
    content_w: f32,
    bubble_fill: rune::Color,
    bubble_ink: rune::Color,
) -> El {
    // Bubble cap: 78% of the real content width. Without max_w/min_w(0) the
    // column took the text's unwrapped intrinsic width (450pt at 412pt
    // window, right edge 526) and `.wrap()` never engaged; the cap makes
    // the wrap see a bounded width and the text wraps inside the bubble.
    let bubble_max = (content_w * 0.78).max(0.0);
    let mut bubble_body = col().gap(4.0).min_w(0.0);
    if !m.text.is_empty() {
        bubble_body = bubble_body.child(
            text(m.text.clone())
                .font(ts::BODY)
                .color(bubble_ink)
                .min_w(0.0)
                .wrap()
                // Message text is selectable like the assistant markdown:
                // drag to select, Ctrl+C copies the selection.
                .selectable(true),
        );
    }
    for att in &m.attachments {
        // Image attachments sent this session carry a decoded thumbnail
        // (filled at send time); anything else (server history, failed
        // decode) keeps the name+size label below as the fallback.
        if att
            .content_type
            .as_deref()
            .is_some_and(|mime| mime.starts_with("image/"))
        {
            if let Some(img) = thumbs.get(&att.id) {
                bubble_body = bubble_body.child(
                    el().key(format!("att-thumb-{}", att.id))
                        .size(56.0, 56.0)
                        .radius(radius::ROW)
                        .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
                );
            }
        }
        let label = if att.size_bytes == 0 {
            att.filename.clone()
        } else {
            format!(
                "{} · {}",
                att.filename,
                crate::composer::human_bytes(att.size_bytes)
            )
        };
        bubble_body = bubble_body.child(
            row()
                .key(format!("att-{}", att.id))
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(icon(&crate::icons::PLUS, 12.0).color(with_alpha(bubble_ink, 0.8)))
                .child(
                    text(label)
                        .font(ts::CAPTION)
                        .color(with_alpha(bubble_ink, 0.8))
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }
    let bubble_row = row()
        .key(format!("row-{}", m.id))
        .w_full()
        .child(el().grow(1.0).min_w(0.0))
        .child(
            col()
                .key(format!("bubble-{}", m.id))
                .min_w(0.0)
                .max_w(bubble_max)
                .px(16.0)
                .py(10.0)
                .radius(radius::SHEET)
                // The user's own voice in the bot's saturated identity ground
                // (visual refresh 2026-12-11; the pair clears 4.5:1 by
                // construction in avatar::color::identity_pair).
                .fill(bubble_fill)
                .border(1.0, with_alpha(bubble_fill, 0.85))
                .child(bubble_body),
        )
        .transition(
            Transition::offset(0.0, 8.0)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::row())),
        );
    // Bubble + its action row: both right-aligned to the same content edge
    // (the action row keeps the bubble's own width untouched, one hairline
    // gap under it).
    let block = col()
        .key(format!("user-msg-{}", m.id))
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(bubble_row)
        .child(
            row()
                .key(format!("msg-actions-{}", m.id))
                .w_full()
                .min_w(0.0)
                .child(el().grow(1.0).min_w(0.0))
                .child(user_actions(s, theme, m)),
        );
    // Failed send (spec §6: problem and fix on one line, never a
    // red-painted bubble): a danger-semantics line under the bubble
    // plus the retry chip from the composer attachment pattern.
    let Some(err) = &m.send_error else {
        return block;
    };
    let err_text = if err.trim().is_empty() {
        "bağlantı kurulamadı".to_string()
    } else {
        err.clone()
    };
    let line = format!("Gönderilemedi: {err_text}");
    let retry_id = m.id.clone();
    col()
        .key(format!("send-failed-{id}", id = m.id))
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(block)
        .child(
            row()
                .key(format!("send-error-{}", m.id))
                .role("status")
                .label(line.clone())
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0).min_w(0.0))
                .child(
                    text(line)
                        .key(format!("send-error-text-{}", m.id))
                        .font(ts::CAPTION)
                        .color(theme.danger)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    row()
                        .key(format!("send-retry-{}", m.id))
                        .role("button")
                        .label("Tekrar gönder")
                        .focusable(true)
                        .h(hit::SM)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(theme.inset)
                        .border(1.0, theme.separator)
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .center_y()
                        .on_press(move |st: &mut AppState| st.retry_failed_send(&retry_id))
                        .child(text("Tekrar gönder").font(ts::LABEL).color(theme.danger)),
                ),
        )
}

/// The single markdown rendering line shared by chat rows and SDUI
/// `UiBlock::Markdown` blocks (sdui.rs), so both surfaces render identically.
pub fn markdown_el(content: &str, kit: &Kit, theme: &UiTheme, streaming: bool) -> El {
    Markdown::new(content.to_string())
        .style(markdown_style(kit, theme))
        .streaming(streaming)
        .selectable(true)
        .build(kit)
}

/// Markdown on the app's own scale: the kit derives its body from the kit type
/// scale but pins a 22.4 pt line, which would add a sixth line height. Body 15/20
/// and the headings on the doc/title steps keep a rendered message on the same
/// five sizes and five line heights as the rest of the window.
fn markdown_style(kit: &Kit, theme: &UiTheme) -> MarkdownStyle {
    // Tables ride the prose instead of reading as a framed pano: no outer
    // outline, no filled header band (the header fill is the chat surface
    // itself), hairline row rules only, and a little more air per cell.
    // (Visual refresh 2026-12-11: the kit defaults drew outline + band +
    // rules in one tone, which is what made a test-report table dominate
    // the first-screen impression.)
    MarkdownStyle::from_kit(kit)
        .body_font(ts::BODY)
        .heading_font(1, ts::DOC)
        .heading_font(2, ts::DOC)
        .heading_font(3, ts::TITLE)
        .heading_font(4, ts::TITLE)
        .table_outline(None)
        .table_rules(theme.separator)
        .table_header_fill(theme.raised)
        .table_header_text(theme.text_secondary)
        .table_header_weight(600.0)
        .table_cell_padding(12.0, 7.0)
}

/// Whether `msg_id` is `bot_id`'s newest still-streaming row — the
/// one row whose gutter avatar stays live. Scans from the tail for
/// the first streaming message of the bot, so a finished row above
/// it never takes the gutter (and an older streaming-flagged history
/// row loses to the newer streaming row).
pub(super) fn newest_streaming_is(s: &AppState, bot_id: &str, msg_id: &str) -> bool {
    s.messages
        .iter()
        .rev()
        .find(|x| x.bot_id == bot_id && x.streaming)
        .is_some_and(|x| x.id == msg_id)
}

#[inline(never)]
fn assistant_text_bubble(
    key: String,
    content: &str,
    kit: &Kit,
    theme: &UiTheme,
    streaming: bool,
) -> El {
    col()
        .key(key)
        .w_full()
        .min_w(0.0)
        .radius(radius::SHEET)
        .fill(theme.raised)
        .border(1.0, theme.border)
        .px(16.0)
        .py(12.0)
        .child(markdown_el(content, kit, theme, streaming))
}

/// Visible answer text of an assistant row: every `Text` segment joined in
/// arrival order, plus the trailing compat suffix when `m.text` grew outside
/// the segment helpers (the same pieces `assistant_row` renders as text
/// bubbles, including the "(boş yanıt)" note). Thinking and tool segments
/// are excluded: the copy button copies only the answer.
pub(super) fn assistant_answer_text(m: &ChatMsg) -> String {
    // Legacy rows (no segments stored) carry their answer in `m.text` alone.
    if m.segments.is_empty() {
        return m.text.clone();
    }
    let mut answer = String::new();
    let mut seg_text_len = 0usize;
    for seg in &m.segments {
        if let MsgSegment::Text(t) = seg {
            answer.push_str(t);
            seg_text_len += t.len();
        }
    }
    if m.text.len() > seg_text_len {
        if let Some(suffix) = m.text.strip_prefix(&answer) {
            answer.push_str(suffix);
        }
    }
    answer
}

fn assistant_row(s: &AppState, kit: &Kit, theme: &UiTheme, m: &ChatMsg) -> El {
    // Live-open thinking applies only to the bot's newest message: an
    // older streaming-flagged row (history shapes) never self-opens.
    let is_last_msg = s
        .messages
        .iter()
        .rev()
        .find(|x| x.bot_id == m.bot_id)
        .is_some_and(|x| x.id == m.id);
    let mut body = col()
        .key(format!("msg-body-{}", m.id))
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0);
    // Segments render in arrival order: a thinking block (thinking text
    // with its following tool calls inside it), then text, then the next
    // thinking block. Tool calls with no preceding thinking render in
    // their own standalone block. Messages built the old way (no segments) reconstruct
    // as tools first, text last.
    let legacy: Vec<MsgSegment>;
    let segs: &[MsgSegment] =
        if m.segments.is_empty() && (!m.tools.is_empty() || !m.text.is_empty()) {
            legacy = legacy_segments(m);
            &legacy
        } else {
            &m.segments
        };
    // Global tool index per segment: tool-row keys count regular calls in
    // arrival order, independent of how blocks group them.
    let mut tool_idx_of: Vec<usize> = vec![usize::MAX; segs.len()];
    let mut next_tool = 0usize;
    for (i, seg) in segs.iter().enumerate() {
        if regular_tool_of(seg).is_some() {
            tool_idx_of[i] = next_tool;
            next_tool += 1;
        }
    }
    let mut i = 0usize;
    while i < segs.len() {
        if let Some(first) = thinking_text_of(&segs[i]) {
            let start = i;
            let mut think_text = first.to_string();
            let mut tools: Vec<(usize, &ToolLine)> = Vec::new();
            i += 1;
            while i < segs.len() {
                if let Some(t) = thinking_text_of(&segs[i]) {
                    join_thinking(&mut think_text, t);
                    i += 1;
                } else if let Some(tool) = regular_tool_of(&segs[i]) {
                    tools.push((i, tool));
                    i += 1;
                } else {
                    break;
                }
            }
            body = body.child(thinking_block(ThinkingBlock {
                s,
                theme,
                m,
                seg_idx: start,
                think_text: &think_text,
                tools: &tools,
                tool_idx_of: &tool_idx_of,
                is_last: i >= segs.len(),
                is_last_msg,
            }));
        } else if let Some(tool) = regular_tool_of(&segs[i]) {
            let start = i;

            let mut tools: Vec<(usize, &ToolLine)> = vec![(i, tool)];
            i += 1;
            while i < segs.len() {
                match regular_tool_of(&segs[i]) {
                    Some(next) => {
                        tools.push((i, next));
                        i += 1;
                    }
                    None => break,
                }
            }
            let any_running = tools.iter().any(|(_, t)| !t.done);
            let tools_title = if any_running {
                format!("Çalışıyor · {} araç", tools.len())
            } else {
                format!("Araç çağrıları · {}", tools.len())
            };
            let mut block = col()
                .key(format!("tools-{}-{start}", m.id))
                .w_full()
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(tools_title.clone())
                        .key(format!("tools-label-{msg}-{start}", msg = m.id))
                        .label(tools_title)
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                );
            for (tool_seg, t) in &tools {
                block = block.child(tool_row(theme, &m.id, tool_idx_of[*tool_seg], t));
            }
            body = body.child(block);
        } else if let MsgSegment::Text(t) = &segs[i] {
            if !t.is_empty() {
                body = body.child(assistant_text_bubble(
                    format!("text-{}-{i}", m.id),
                    t,
                    kit,
                    theme,
                    m.streaming,
                ));
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    // Reconcile a compat text that grew outside the segment helpers:
    // render the extra suffix once at the end instead of losing it.
    // (Turn errors no longer grow `text` — they ride `send_error` and
    // render as their own line below.)
    let seg_text_len: usize = segs
        .iter()
        .map(|seg| match seg {
            MsgSegment::Text(t) => t.len(),
            _ => 0,
        })
        .sum();
    if m.text.len() > seg_text_len {
        let seg_text: String = segs
            .iter()
            .filter_map(|seg| match seg {
                MsgSegment::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        if let Some(suffix) = m.text.strip_prefix(&seg_text) {
            if !suffix.is_empty() {
                body = body.child(assistant_text_bubble(
                    format!("text-{}-extra", m.id),
                    suffix,
                    kit,
                    theme,
                    m.streaming,
                ));
            }
        }
    }
    if m.streaming {
        let ident_fill = s
            .selected_bot_profile()
            .map(|p| crate::bot_list::bot_identity_pair(p).0)
            .unwrap_or(theme.accent);
        // Sin-alpha pulse on the poll clock (working_dot pattern);
        // avatar motion off pins the bar at a static alpha.
        let alpha = if s.avatar_motion_off() {
            0.8
        } else {
            (0.62 + 0.28 * (s.last_poll_secs * 2.856).sin()) as f32
        };
        let mut phase_row = row()
            .key(format!("streaming-{}", m.id))
            .gap(8.0)
            .center_y()
            .child(
                el().w(28.0)
                    .h(3.0)
                    .radius(radius::ROW)
                    .fill(with_alpha(ident_fill, alpha.clamp(0.35, 0.95))),
            )
            .child(
                text(streaming_phase_label(segs))
                    .key(format!("streaming-label-{}", m.id))
                    .font(ts::CAPTION)
                    .color(theme.text_faint),
            );
        // The counter belongs to the stamp's bot only: a streaming row
        // for another bot (or while this bot is not the busy one) never
        // wears a foreign bot's elapsed time.
        let elapsed = if s.is_bot_busy(&m.bot_id) {
            s.busy_elapsed_secs(&m.bot_id)
                .filter(|e| *e >= BUSY_VISIBLE_AFTER_SECS)
        } else {
            None
        };
        if let Some(elapsed) = elapsed {
            phase_row = phase_row.child(
                text(format_elapsed_secs(elapsed))
                    .key(format!("streaming-elapsed-{}", m.id))
                    .font(ts::CAPTION)
                    .color(theme.text_faint),
            );
        }
        body = body.child(phase_row);
    }
    if let Some(summary) = &m.summary {
        body = body.child(
            text(format!("✓ {summary}"))
                .key(format!("msg-summary-{}", m.id))
                .font(ts::LABEL)
                .color(theme.success),
        );
    }
    // Turn error (assistant rows only): its own danger-semantics line
    // under the turn, problem and fix already on one line in the
    // stored text (see ChatMsg::set_turn_error). Never merged into
    // the answer text above.
    if let Some(err) = &m.send_error {
        body = body.child(
            text(err.clone())
                .key(format!("turn-error-{}", m.id))
                .font(ts::CAPTION)
                .color(theme.danger)
                .wrap(),
        );
    }
    // Copy action under a finished answer: copies ONLY the visible answer
    // text (never thinking or tool details). Hidden while streaming and when
    // the turn left no answer text at all.
    if !m.streaming {
        let answer = assistant_answer_text(m);
        if !answer.trim().is_empty() {
            let copied = s.copied_msg.as_deref() == Some(m.id.as_str());
            let mut actions = row()
                .key(format!("assistant-actions-{}", m.id))
                .gap(2.0)
                .center_y();
            if copied {
                actions = actions.child(
                    text("Kopyalandı")
                        .key(format!("assistant-copied-note-{}", m.id))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                );
            }
            let copy_id = m.id.clone();
            actions = actions.child(
                msg_action_icon(
                    theme,
                    format!("assistant-copy-{}", m.id),
                    if copied {
                        "Yanıt kopyalandı"
                    } else {
                        "Yanıtı kopyala"
                    },
                    if copied { &icons::CHECK } else { &icons::COPY },
                    if copied {
                        theme.success
                    } else {
                        theme.text_secondary
                    },
                )
                .on_press(move |st: &mut AppState, tx: &mut Tx| {
                    tx.copy(answer.clone());
                    st.note_copied_message(&copy_id);
                }),
            );
            body = body.child(actions);
        }
    }
    let mut r = row().key(format!("row-{}", m.id)).w_full().gap(10.0);
    if let Some(p) = s.selected_bot_profile() {
        // Gutter liveness is the newest *streaming* row of this bot:
        // a finished row landing above it (history shape, replay)
        // does not steal the live gutter, and finished rows render
        // the still frame so history sits quiet while the live turn
        // breathes in its own row.
        let gutter_live = newest_streaming_is(s, &m.bot_id, &m.id);
        r = r.child(avatar_slot(p, s, theme, 28.0, gutter_live));
    }
    r.child(body)
}

/// Status word for one tool call: the word carries the state, the ink
/// only reinforces it (DESIGN §10 — colour alone never carries meaning).
pub(super) fn tool_status_word(is_error: bool, done: bool) -> &'static str {
    if is_error {
        "hata"
    } else if done {
        "tamam"
    } else {
        "çalışıyor"
    }
}

/// The long-output preview these rows have always shown: the first 400
/// characters plus an ellipsis suffix when the full text is longer.
pub(super) fn mono_preview(s: &str) -> String {
    let shown: String = s.chars().take(400).collect();
    if s.chars().count() > 400 {
        format!("{shown}…")
    } else {
        shown
    }
}

/// Closed thinking-block header words: the block's tool calls sit inside
/// it, so the one visible line names the block and its call count; a
/// running block says so in words, and failures name their count (the
/// header is the only line visible while collapsed, so an error must be
/// readable there, not only inside).
pub(super) fn thinking_label(
    tool_count: usize,
    any_running: bool,
    error_count: usize,
    open: bool,
) -> String {
    let arrow = if open { "▾" } else { "▸" };
    // Verb tense carries the state (running -> running, done -> ran); the
    // count and the error tally ride after it. The block itself is the
    // collapsed trace, so the one visible line reads like a sentence.
    let mut label = format!(
        "{arrow} {}",
        if any_running {
            "Çalışıyor"
        } else {
            "Çalıştı"
        }
    );
    if tool_count > 0 {
        label.push_str(&format!(" · {tool_count} araç"));
    }
    if error_count > 0 {
        label.push_str(&format!(" · {error_count} hata"));
    }
    label
}

/// Accessible name for the thinking header button: the same facts as
/// thinking_label without the arrow glyph.
pub(super) fn thinking_accessible(
    tool_count: usize,
    any_running: bool,
    error_count: usize,
) -> String {
    let mut label = String::from(if any_running {
        "Çalışıyor"
    } else {
        "Çalıştı"
    });
    if tool_count > 0 {
        label.push_str(&format!(", {tool_count} araç çağrısı"));
    }
    if error_count > 0 {
        label.push_str(&format!(", {error_count} hatalı"));
    }
    label
}

/// One-line hint naming the block's last running (else last) tool call:
/// display name plus its cleaned target, truncated to one short tail so
/// the collapsed header answers "ne yapıyor" without opening the block.
fn last_tool_hint(t: &ToolLine) -> String {
    let name = tool_display_name_for(t);
    let target = clean_header_target(t);
    let mut hint = name;
    if !target.is_empty() {
        let total = target.chars().count();
        let shown: String = target.chars().take(32).collect();
        hint.push(' ');
        hint.push_str(&shown);
        if total > 32 {
            hint.push('…');
        }
    }
    hint
}

/// thinking_label plus the last-tool hint (visible or accessible words).
pub(super) fn thinking_label_with_last(
    tool_count: usize,
    any_running: bool,
    error_count: usize,
    open: bool,
    last: Option<&ToolLine>,
) -> String {
    let mut label = thinking_label(tool_count, any_running, error_count, open);
    if let Some(t) = last {
        label.push_str(&format!(" · {}", last_tool_hint(t)));
    }
    label
}

/// thinking_accessible plus the same last-tool hint.
pub(super) fn thinking_accessible_with_last(
    tool_count: usize,
    any_running: bool,
    error_count: usize,
    last: Option<&ToolLine>,
) -> String {
    let mut label = thinking_accessible(tool_count, any_running, error_count);
    if let Some(t) = last {
        label.push_str(&format!(", son iş: {}", last_tool_hint(t)));
    }
    label
}

/// Default-open tier of the thinking tri-state (the value
/// `worked_block_open` falls back to): the trailing block of the
/// streaming newest message opens live; with the
/// `default_open_thinking` preference on, blocks of finished messages
/// open by default too. A still-streaming message gains nothing from
/// the preference — its trailing block already opens above and its
/// earlier blocks keep the old closed default until the turn ends.
/// Explicit user sets outrank this tier entirely (closed > open >
/// default), so a hand-made close sticks with the preference on.
pub(super) fn thinking_default_open(
    streaming: bool,
    is_last: bool,
    is_last_msg: bool,
    pref_open: bool,
) -> bool {
    (streaming && is_last && is_last_msg) || (!streaming && pref_open)
}

/// Phase word for the streaming row: an unfinished tool names itself,
/// flowing text reads as writing, anything else is thinking. A running
/// tool outranks trailing text (the tool is still the live activity).
pub(super) fn streaming_phase_label(segs: &[MsgSegment]) -> String {
    if let Some(t) = segs.iter().rev().find_map(|seg| match seg {
        MsgSegment::Tool(t) if t.name != "thought" && !t.done => Some(t),
        _ => None,
    }) {
        return format!("{} çalışıyor…", tool_display_name_for(t));
    }
    if let Some(MsgSegment::Text(t)) = segs.last() {
        if !t.trim().is_empty() {
            return "Yazıyor…".to_string();
        }
    }
    "Düşünüyor…".to_string()
}

/// The worked-for line: duration only. The calls themselves render in
/// place inside the assistant segments now, so this row no longer lists
/// them (that repetition was the wall of cards in the old view).
pub(super) fn worked_summary_label(secs: Option<u32>, any_running: bool) -> String {
    if any_running {
        "çalışıyor".to_string()
    } else {
        match secs {
            // Same elapsed wording as the live counters: a finished
            // hour-long turn reads "1 sa 2 dk çalıştı", not "3725 sn".
            Some(secs) => format!("{} çalıştı", format_elapsed_secs(secs as f64)),
            None => "çalıştı".to_string(),
        }
    }
}

/// Synthetic placeholder text emitted by some runtimes in place of real
/// arguments/output, in two shapes: the JSON form
/// {"summary":"<tool> [pending]"} and the plain-text form
/// "<tool> [pending]" (also the call-id form "call_01x [completed]").
/// Returns the cleaned head (state suffix stripped) for both. The plain
/// form only matches when the head is a single token, so a real
/// multi-word sentence ending in a bracketed state is never mistaken
/// for a placeholder. Real payloads return None.
pub(super) fn synthetic_status_text(s: &str) -> Option<String> {
    let trimmed = s.trim();
    // JSON form.
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        let summary = value.get("summary")?.as_str()?;
        for state in ["pending", "in_progress", "completed", "failed"] {
            let suffix = format!(" [{state}]");
            if let Some(clean) = summary.strip_suffix(&suffix) {
                return Some(clean.trim().to_string());
            }
        }
        return None;
    }
    // Plain-text form: "<single-token> [state]".
    for state in ["pending", "in_progress", "completed", "failed"] {
        let suffix = format!(" [{state}]");
        if let Some(head) = trimmed.strip_suffix(&suffix) {
            let head = head.trim();
            if !head.is_empty() && !head.chars().any(char::is_whitespace) {
                return Some(head.to_string());
            }
            return None;
        }
    }
    None
}

/// Compatibility name for synthetic_status_text (earlier callers/tests).
pub(super) fn synthetic_summary(s: &str) -> Option<String> {
    synthetic_status_text(s)
}

/// Header name for one call: thoughts read as thinking, and a raw
/// "call_..." id (some runtimes name the call, not the tool) reads as a
/// generic label instead of an opaque identifier.
pub(super) fn tool_display_name(name: &str) -> String {
    if name == "thought" {
        "Düşünme".to_string()
    } else if name.starts_with("call_") {
        "Araç çağrısı".to_string()
    } else {
        name.to_string()
    }
}

/// Header name for an actual call row: a "call_..." id never shows. When
/// the cleaned synthetic head (from the target, else the output) is a
/// real tool name, the row is named by it ("webfetch [pending]" shows as
/// webfetch); otherwise the generic label stands.
pub(super) fn tool_display_name_for(t: &ToolLine) -> String {
    if t.name.starts_with("call_") {
        let cleaned = synthetic_status_text(&t.target).or_else(|| synthetic_status_text(&t.output));
        if let Some(head) = cleaned {
            if !head.is_empty() && !head.starts_with("call_") {
                return head;
            }
        }
    }
    tool_display_name(&t.name)
}

/// The target words shown in a tool-row header: a synthetic target (JSON
/// or plain form) is cleaned and dropped when it only repeats the shown
/// tool name, so raw "[pending]" text never reaches the header; real
/// arguments keep the raw text the header always truncated.
fn clean_header_target(t: &ToolLine) -> String {
    if t.name == "thought" {
        return String::new();
    }
    match synthetic_status_text(&t.target) {
        Some(clean) => {
            if clean.is_empty() || clean == t.name || clean == tool_display_name_for(t) {
                String::new()
            } else {
                clean
            }
        }
        None => t.target.clone(),
    }
}

/// Thinking text carried by a segment: a Thinking segment, or a legacy
/// thought Tool segment (its output is the reasoning text).
fn thinking_text_of(seg: &MsgSegment) -> Option<&str> {
    match seg {
        MsgSegment::Thinking(text) => Some(text.as_str()),
        MsgSegment::Tool(t) if t.name == "thought" => Some(t.output.as_str()),
        _ => None,
    }
}

/// The tool line of a regular (non-thought) Tool segment.
fn regular_tool_of(seg: &MsgSegment) -> Option<&ToolLine> {
    match seg {
        MsgSegment::Tool(t) if t.name != "thought" => Some(t),
        _ => None,
    }
}

/// Joins a folded thinking fragment with one separating space.
fn join_thinking(cur: &mut String, frag: &str) {
    if !cur.is_empty() && !cur.ends_with(' ') && !frag.starts_with(' ') {
        cur.push(' ');
    }
    cur.push_str(frag);
}

/// Reconstructs segments for a message built the old way (text/tools
/// only): tools in order (thoughts as Thinking), text last.
fn legacy_segments(m: &ChatMsg) -> Vec<MsgSegment> {
    let mut out: Vec<MsgSegment> = Vec::new();
    for t in &m.tools {
        if t.name == "thought" {
            out.push(MsgSegment::Thinking(t.output.clone()));
        } else {
            out.push(MsgSegment::Tool(t.clone()));
        }
    }
    if !m.text.is_empty() {
        out.push(MsgSegment::Text(m.text.clone()));
    }
    out
}

/// One thinking block: the Thinking segment plus the tool calls that
/// follow it, indented inside. Collapsed it is the single summary header
/// line (naming the last tool); open it shows the reasoning text
/// (secondary ink, wrapped) over the compact tool rows. Closing the
/// block hides its tool calls too. The toggle keys on "msg:seg" through
/// the worked_open/worked_closed tri-state: a streaming newest message
/// opens its trailing block live, a hand close sticks, and after the
/// turn the user's explicit choice rules again.
/// One thinking block's render inputs, bundled so the helper stays under
/// clippy's argument limit without an allow (the segment data plus the two
/// row-context values the body needs).
struct ThinkingBlock<'a> {
    s: &'a AppState,
    theme: &'a UiTheme,
    m: &'a ChatMsg,
    seg_idx: usize,
    think_text: &'a str,
    tools: &'a [(usize, &'a ToolLine)],
    tool_idx_of: &'a [usize],
    is_last: bool,
    is_last_msg: bool,
}

fn thinking_block(b: ThinkingBlock<'_>) -> El {
    let (s, theme, m, seg_idx, think_text, tools, tool_idx_of, is_last, is_last_msg) = (
        b.s,
        b.theme,
        b.m,
        b.seg_idx,
        b.think_text,
        b.tools,
        b.tool_idx_of,
        b.is_last,
        b.is_last_msg,
    );
    let key = format!("{}:{}", m.id, seg_idx);
    // Default-open tier (see `thinking_default_open`): live trailing
    // block, or any block of a finished message under the preference.
    // The tri-state in AppState keeps a hand-made close (or open)
    // sticky over this default either way.
    let live_open = thinking_default_open(
        m.streaming,
        is_last,
        is_last_msg,
        s.rune_prefs.default_open_thinking,
    );
    let open = s.worked_block_open(&key, live_open);
    let any_running = tools.iter().any(|(_, t)| !t.done) || (m.streaming && is_last);
    let error_count = tools.iter().filter(|(_, t)| t.is_error).count();
    let last_tool = tools
        .iter()
        .rev()
        .find(|(_, t)| !t.done)
        .map(|(_, t)| *t)
        .or_else(|| tools.last().map(|(_, t)| *t));
    let mut out = col()
        .key(format!("thinking-block-{msg_id}-{seg_idx}", msg_id = m.id))
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .animate_layout()
        .motion(mot::expand())
        .child(
            row()
                .key(format!("thinking-{msg_id}-{seg_idx}", msg_id = m.id))
                .role("button")
                .label(thinking_accessible_with_last(
                    tools.len(),
                    any_running,
                    error_count,
                    last_tool,
                ))
                .focusable(true)
                .gap(8.0)
                .h(hit::SM)
                .px(6.0)
                .center_y()
                .radius(radius::ROW)
                .fill(if open {
                    theme.inset
                } else {
                    with_alpha(theme.text, 0.0)
                })
                .hover(theme.hover_fill)
                .press_scale(0.985)
                .token_hover_motion(mot::hover(), mot::hover())
                .token_press_motion(mot::press(), mot::press())
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .on_press({
                    let key = key.clone();
                    move |st: &mut AppState| st.toggle_thinking_block(&key, live_open)
                })
                .child(
                    text(thinking_label_with_last(
                        tools.len(),
                        any_running,
                        error_count,
                        open,
                        last_tool,
                    ))
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
                ),
        );
    if open {
        let mut inner = col()
            .key(format!("thinking-body-{msg_id}-{seg_idx}", msg_id = m.id))
            .grow(1.0)
            .min_w(0.0)
            .pl(12.0)
            .border_sides([0.0, 0.0, 0.0, 2.0], theme.border)
            .gap(4.0);
        if !think_text.is_empty() {
            inner = inner.child(
                text(think_text.to_string())
                    .key(format!("thinking-text-{msg_id}-{seg_idx}", msg_id = m.id))
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
        for (tool_seg, t) in tools {
            inner = inner.child(tool_row(theme, &m.id, tool_idx_of[*tool_seg], t));
        }
        out = out.child(
            row()
                .key(format!("thinking-indent-{msg_id}-{seg_idx}", msg_id = m.id))
                .w_full()
                .min_w(0.0)
                .pl(6.0)
                .transition(
                    Transition::reveal(Edge::Top)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::expand())),
                )
                .child(inner),
        );
    }
    out
}

/// One labelled detail section (arguments / result) at the mono inset
/// pattern the timeline already used for raw tool output.
fn tool_section(theme: &UiTheme, label: &str, child: El) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .child(text(label).font(ts::CAPTION).color(theme.text_secondary))
        .child(child)
}

/// The mono detail box: inset fill, hairline, wrapped mono text.
fn mono_detail_box(theme: &UiTheme, key: String, content: &str) -> El {
    col()
        .key(key)
        .w_full()
        .padding(8.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.separator)
        .child(
            text(content.to_string())
                .font(ts::MONO)
                .color(theme.text_secondary)
                .wrap(),
        )
}

/// One tool call inside its thinking block (or a standalone block): a
/// single-line header (status
/// word + name + truncated target) over its detail sections. The header
/// keeps the fixed hit::SM height the group header uses, so a status
/// swap (çalışıyor to tamam) changes words inside the same box height
/// instead of re-laying-out the row.
fn tool_row(theme: &UiTheme, msg_id: &str, idx: usize, t: &ToolLine) -> El {
    let status = tool_status_word(t.is_error, t.done);
    let status_ink = if t.is_error {
        theme.danger
    } else if t.done {
        theme.success
    } else {
        theme.accent
    };
    let display_name = tool_display_name_for(t);
    let clean_target = clean_header_target(t);
    let mut accessible = format!("{display_name}, {status}");
    if !clean_target.is_empty() {
        accessible.push_str(&format!(", {}", mono_preview(&clean_target)));
    }
    let mut head = row()
        .key(format!("tool-head-{msg_id}-{idx}"))
        .w_full()
        .min_w(0.0)
        .h(hit::SM)
        .center_y()
        .gap(8.0)
        .child(el().size(6.0, 6.0).radius(radius::ROW).fill(status_ink))
        .child(text(status).font(ts::LABEL).color(status_ink))
        .child(text(display_name).font(ts::MONO).color(theme.text));
    if !clean_target.is_empty() {
        head = head.child(
            col().grow(1.0).min_w(0.0).child(
                text(clean_target)
                    .font(ts::MONO)
                    .color(theme.text_secondary)
                    .truncate(),
            ),
        );
    }
    let mut out = col()
        .key(format!("tool-row-{msg_id}-{idx}"))
        .role("group")
        .label(accessible)
        .w_full()
        .min_w(0.0)
        .px(10.0)
        .py(8.0)
        .radius(radius::ROW)
        .fill(theme.raised)
        .border(1.0, theme.separator)
        .gap(4.0)
        .child(head);
    let waiting = || {
        text("Sonuç bekleniyor…")
            .key(format!("tool-waiting-{msg_id}-{idx}"))
            .font(ts::CAPTION)
            .color(theme.text_faint)
            .wrap()
    };
    if t.name == "thought" {
        // Legacy guard: segments normally carry thinking as Thinking text;
        // a thought arriving as a Tool segment renders its output as plain
        // secondary text, never as a mono box.
        if !t.output.is_empty() && synthetic_status_text(&t.output).is_none() {
            out = out.child(
                text(t.output.clone())
                    .key(format!("tool-result-{msg_id}-{idx}"))
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        } else if !t.done && synthetic_status_text(&t.output).is_none() {
            out = out.child(waiting());
        }
        return out;
    }
    // Synthetic placeholder payloads (JSON {"summary":"<tool> [pending]"}
    // or plain "<tool> [pending]") render no detail boxes at all: the
    // header status word carries the state and the cleaned head already
    // shows in the header. Real arguments/output keep the mono boxes.
    if !t.target.is_empty() && synthetic_status_text(&t.target).is_none() {
        out = out.child(tool_section(
            theme,
            "Argümanlar",
            mono_detail_box(
                theme,
                format!("tool-args-{msg_id}-{idx}"),
                &mono_preview(&t.target),
            ),
        ));
    }
    if !t.output.is_empty() {
        if synthetic_status_text(&t.output).is_none() {
            out = out.child(tool_section(
                theme,
                "Sonuç",
                mono_detail_box(
                    theme,
                    format!("tool-result-{msg_id}-{idx}"),
                    &mono_preview(&t.output),
                ),
            ));
        }
    } else if !t.done {
        // No result yet: say so instead of leaving an empty gap. A done
        // call with empty output (historical rows drop the result) shows
        // no section — "bekleniyor" would claim a wait that is over.
        out = out.child(tool_section(theme, "Sonuç", waiting()));
    }
    out
}

/// Worked-for line: the duration of the turn and nothing else. The tool
/// calls render in place, inside the thinking blocks of the assistant
/// segments below, so this row no longer repeats them as a separate
/// group (that repetition put every call of the turn under one wall of
/// boxes, detached from the thinking and text it happened between).
fn worked_row(s: &AppState, theme: &UiTheme, m: &ChatMsg) -> El {
    let any_running = m.tools.iter().any(|t| !t.done);
    let has_avatar = s.selected_bot_profile().is_some();
    let mut row_el = row()
        .key(format!("worked-{}", m.id))
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y();
    if has_avatar {
        row_el = row_el.pl(38.0);
    }
    if any_running {
        row_el = row_el.child(el().size(6.0, 6.0).radius(radius::ROW).fill(theme.accent));
    } else {
        row_el = row_el.child(icon(&icons::CHECK, 12.0).color(theme.text_faint));
    }
    row_el.child(
        text(worked_summary_label(m.worked_secs, any_running))
            .font(ts::CAPTION)
            .color(theme.text_secondary),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ChatMsg, TimelineItem};
    use kumo_proto::MessageRole;
    use rune::{Cx, ElementInfo, Env, Runtime};

    /// The real timeline (rows + action rows) laid out in a fixed-size
    /// column, the chat/tests.rs chat_view harness pattern.
    fn timeline_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        let (win_w, win_h) = cx.window_size();
        col()
            .w(win_w)
            .h(win_h)
            .fill(theme.surface)
            .child(timeline(s, &kit, &theme, win_w, 0.0))
    }

    fn find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key}"))
    }

    fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
    }

    fn centre(e: &ElementInfo) -> (f32, f32) {
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = centre(&find(rt, key));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    /// Runs past the surface transitions so an element that left keeps no
    /// listing of its own (`has_key` reads every listed element, exiting
    /// ones included).
    fn settle(rt: &mut Runtime<AppState>) {
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn user_msg(id: &str, text: &str) -> ChatMsg {
        ChatMsg {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            role: MessageRole::User,
            text: text.to_string(),
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: "2026-12-24T09:00:00".to_string(),
            send_error: None,
            segments: Vec::new(),
        }
    }

    fn assistant_msg(
        id: &str,
        text: &str,
        segments: Vec<MsgSegment>,
        streaming: bool,
    ) -> ChatMsg {
        ChatMsg {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            role: MessageRole::Assistant,
            text: text.to_string(),
            streaming,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: "2026-12-24T09:00:01".to_string(),
            send_error: None,
            segments,
        }
    }

    fn sample_state() -> AppState {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        s.messages.push(user_msg("u1", "Merhaba bot"));
        s.messages.push(assistant_msg(
            "a1",
            "görünen cevap",
            vec![
                MsgSegment::Thinking("gizli düşünce".to_string()),
                MsgSegment::Text("görünen cevap".to_string()),
            ],
            false,
        ));
        s.timeline = vec![TimelineItem::User(0), TimelineItem::Assistant(1)];
        s
    }

    #[test]
    fn finished_rows_expose_copy_and_rewind_actions() {
        let mut rt = Runtime::new(
            sample_state(),
            timeline_view,
            (900.0, 700.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);

        let copy = find(&rt, "msg-copy-u1");
        assert_eq!(copy.role, "button");
        assert_eq!(copy.label.as_deref(), Some("Mesajı kopyala"));
        let rewind = find(&rt, "msg-rewind-u1");
        assert_eq!(rewind.role, "button");
        assert_eq!(rewind.label.as_deref(), Some("Buraya geri dön"));
        // The actions sit under the user bubble, aligned with its right edge.
        let bubble = find(&rt, "bubble-u1");
        assert!(
            rewind.rect[1] >= bubble.rect[1] + bubble.rect[3] - 0.5,
            "action row renders under the bubble"
        );
        assert!(
            rewind.rect[0] + rewind.rect[2] <= bubble.rect[0] + bubble.rect[2] + 1.0,
            "action row stays inside the bubble's right edge"
        );
        let assistant_copy = find(&rt, "assistant-copy-a1");
        assert_eq!(assistant_copy.role, "button");
        assert_eq!(assistant_copy.label.as_deref(), Some("Yanıtı kopyala"));
    }

    #[test]
    fn streaming_and_answerless_rows_hide_the_copy_button() {
        let mut s = sample_state();
        s.messages.push(assistant_msg(
            "a2",
            "yazıyor",
            vec![MsgSegment::Text("yazıyor".to_string())],
            true,
        ));
        s.messages.push(assistant_msg(
            "a3",
            "",
            vec![MsgSegment::Thinking("sadece düşünce".to_string())],
            false,
        ));
        s.messages.push(user_msg("u2", ""));
        s.timeline = vec![
            TimelineItem::User(0),
            TimelineItem::Assistant(1),
            TimelineItem::Assistant(2),
            TimelineItem::Assistant(3),
            TimelineItem::User(4),
        ];
        let mut rt = Runtime::new(s, timeline_view, (900.0, 900.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(
            !has_key(&rt, "assistant-copy-a2"),
            "hidden while the answer is still streaming"
        );
        assert!(
            !has_key(&rt, "assistant-copy-a3"),
            "hidden when the turn left no answer text"
        );
        assert!(
            !has_key(&rt, "msg-copy-u2"),
            "no copy button on an empty user message"
        );
        // Rewind stays available, and earlier finished rows keep their copy.
        find(&rt, "msg-rewind-u2");
        find(&rt, "assistant-copy-a1");
    }

    #[test]
    fn local_and_failed_rows_hide_rewind_but_keep_copy() {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        // An optimistic row still in flight and a failed send the server
        // never persisted both keep their client-side `local-N` id.
        s.messages.push(user_msg("local-1", "az önce gönderildi"));
        let mut failed = user_msg("local-2", "gönderilemedi");
        failed.send_error = Some("bağlantı kurulamadı".to_string());
        s.messages.push(failed);
        s.timeline = vec![TimelineItem::User(0), TimelineItem::User(1)];
        let mut rt = Runtime::new(s, timeline_view, (900.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(
            has_key(&rt, "msg-copy-local-1"),
            "copy works for an optimistic row"
        );
        assert!(
            !has_key(&rt, "msg-rewind-local-1"),
            "an unpersisted row has nothing to rewind to yet"
        );
        assert!(
            has_key(&rt, "msg-copy-local-2"),
            "copy works for a failed send"
        );
        assert!(
            !has_key(&rt, "msg-rewind-local-2"),
            "a failed send is not on the server"
        );
        find(&rt, "send-retry-local-2");

        // Copy still copies the optimistic row's text.
        click(&mut rt, "msg-copy-local-1");
        assert_eq!(
            rt.take_copy_request().as_deref(),
            Some("az önce gönderildi")
        );

        // Once TurnStarted renames the row to the server id, rewind appears
        // against that id; the failed row stays local without rewind.
        rt.update(|st: &mut AppState, _tx: &mut Tx| {
            st.apply_client_event(crate::state::ClientEvent::TurnStarted {
                bot_id: "bot-1".to_string(),
                turn_id: "turn-1".to_string(),
                user_message_id: "msg-real".to_string(),
            });
        });
        rt.frame(1.0 / 60.0);
        assert!(!has_key(&rt, "msg-rewind-local-1"));
        find(&rt, "msg-copy-msg-real");
        let rewind = find(&rt, "msg-rewind-msg-real");
        assert_eq!(rewind.label.as_deref(), Some("Buraya geri dön"));
        assert!(!has_key(&rt, "msg-rewind-local-2"));
    }

    #[test]
    fn assistant_copy_copies_only_the_visible_answer_and_shows_the_check_state() {
        let mut rt = Runtime::new(
            sample_state(),
            timeline_view,
            (900.0, 700.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        click(&mut rt, "assistant-copy-a1");

        assert_eq!(
            rt.take_copy_request().as_deref(),
            Some("görünen cevap"),
            "thinking text never rides along"
        );
        assert_eq!(rt.state.copied_msg.as_deref(), Some("a1"));
        find(&rt, "assistant-copied-note-a1");
        assert_eq!(
            find(&rt, "assistant-copy-a1").label.as_deref(),
            Some("Yanıt kopyalandı")
        );
        // The user message's own copy button stays in its idle state.
        assert_eq!(
            find(&rt, "msg-copy-u1").label.as_deref(),
            Some("Mesajı kopyala")
        );
    }

    #[test]
    fn user_copy_feedback_and_rewind_press_opens_the_dialog() {
        let mut rt = Runtime::new(
            sample_state(),
            timeline_view,
            (900.0, 700.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        click(&mut rt, "msg-copy-u1");
        assert_eq!(rt.take_copy_request().as_deref(), Some("Merhaba bot"));
        assert_eq!(rt.state.copied_msg.as_deref(), Some("u1"));
        find(&rt, "msg-copied-note-u1");
        assert_eq!(
            find(&rt, "msg-copy-u1").label.as_deref(),
            Some("Kopyalandı")
        );

        click(&mut rt, "msg-rewind-u1");
        let dialog = rt
            .state
            .rewind_dialog
            .as_ref()
            .expect("rewind press opens the dialog");
        assert_eq!(dialog.bot_id, "bot-1");
        assert_eq!(dialog.message_id, "u1");
        assert!(!dialog.in_flight);
        assert!(dialog.error.is_none());
    }

    #[test]
    fn assistant_answer_text_joins_text_segments_and_the_compat_suffix() {
        let multi = assistant_msg(
            "m1",
            "parça 1parça 2 ARTIK",
            vec![
                MsgSegment::Thinking("düşünce".to_string()),
                MsgSegment::Text("parça 1".to_string()),
                MsgSegment::Tool(ToolLine {
                    name: "shell_exec".to_string(),
                    target: "ls".to_string(),
                    output: "ok".to_string(),
                    is_error: false,
                    done: true,
                }),
                MsgSegment::Text("parça 2".to_string()),
            ],
            false,
        );
        assert_eq!(assistant_answer_text(&multi), "parça 1parça 2 ARTIK");

        let legacy = assistant_msg("m2", "eski biçim cevabı", Vec::new(), false);
        assert_eq!(assistant_answer_text(&legacy), "eski biçim cevabı");

        let thinking_only = assistant_msg(
            "m3",
            "",
            vec![MsgSegment::Thinking("yalnız düşünce".to_string())],
            false,
        );
        assert_eq!(assistant_answer_text(&thinking_only), "");
    }

    /// Transcript of 21 rows long enough to need a window: three fired
    /// search hits (m4, m10, m16), the focus on the middle one unless the
    /// caller moves it.
    fn focus_state(focus: usize) -> AppState {
        use crate::state::{SearchHit, SearchStatus};
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        for i in 0..21 {
            let role = if i % 2 == 0 {
                MessageRole::User
            } else {
                MessageRole::Assistant
            };
            s.messages.push(ChatMsg {
                id: format!("m{i}"),
                bot_id: "bot-1".to_string(),
                role,
                text: format!("metin {i}"),
                streaming: false,
                turn_id: None,
                tools: Vec::new(),
                worked_secs: None,
                summary: None,
                attachments: Vec::new(),
                created_at: format!("2026-12-24T09:{:02}:00", i),
                send_error: None,
                segments: Vec::new(),
            });
        }
        s.rebuild_timeline();
        s.chat_search.hits = ["m4", "m10", "m16"]
            .iter()
            .map(|id| SearchHit {
                id: (*id).to_string(),
                role: MessageRole::User,
                snippet: format!("metin {id}"),
                text: format!("metin {id}"),
                created_at: "2026-12-24T09:00:00".to_string(),
            })
            .collect();
        s.chat_search.status = SearchStatus::Done(3);
        s.chat_search.focus = Some(focus);
        s
    }

    #[test]
    fn focus_view_draws_the_target_inside_its_six_item_window() {
        let s = focus_state(1);
        let (start, end) = s.search_focus_window().expect("window");
        let target = s.search_focus_target_index().expect("target");
        // The window is exactly the target's ±6 items, so it holds the day
        // header and the neighbours the full transcript shows.
        assert_eq!(target - start, crate::state::search::SEARCH_FOCUS_RADIUS);
        assert_eq!(end - target, crate::state::search::SEARCH_FOCUS_RADIUS);

        let mut rt = Runtime::new(s, timeline_view, (900.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(has_key(&rt, "search-focus-wrap"));
        assert!(has_key(&rt, "search-focus-list"));
        assert!(has_key(&rt, "search-focus-strip"));
        assert!(has_key(&rt, "search-focus-back"));
        assert!(has_key(&rt, "search-focus-target"));
        assert!(has_key(&rt, "search-focus-copy"));
        // Both neighbours exist: the middle of three hits.
        assert!(has_key(&rt, "search-focus-prev"));
        assert!(has_key(&rt, "search-focus-next"));
        for i in start..=end {
            assert!(
                has_key(&rt, &format!("search-focus-item-{i}")),
                "item {i} of the window"
            );
        }
        assert!(
            !has_key(&rt, &format!("search-focus-item-{}", start.saturating_sub(1))),
            "nothing above the window mounts"
        );
        assert!(
            !has_key(&rt, &format!("search-focus-item-{}", end + 1)),
            "nothing below the window mounts"
        );
        // The full virtualized transcript is not part of this view.
        assert!(!has_key(&rt, "timeline-rows"));
        assert!(!has_key(&rt, "timeline-wrap"));

        // The row is drawn (the frame wraps the target message row).
        let frame = find(&rt, "search-focus-target");
        assert!(frame.rect[2] > 0.0 && frame.rect[3] > 0.0);

        // "Önceki/Sonraki sonuç" retargets the view in place.
        click(&mut rt, "search-focus-next");
        settle(&mut rt);
        assert_eq!(rt.state.chat_search.focus, Some(2));
        assert!(rt.state.focused_search_hit().is_some_and(|h| h.id == "m16"));
        assert!(!has_key(&rt, "search-focus-next"), "last hit has no next");
        assert_eq!(rt.state.chat_search.hits.len(), 3);
        assert!(has_key(&rt, "search-focus-target"));

        click(&mut rt, "search-focus-prev");
        settle(&mut rt);
        assert_eq!(rt.state.chat_search.focus, Some(1));
        assert!(rt.state.focused_search_hit().is_some_and(|h| h.id == "m10"));

        // "‹ Sohbete dön" returns the whole transcript (still virtualized).
        click(&mut rt, "search-focus-back");
        settle(&mut rt);
        assert!(rt.state.chat_search.focus.is_none());
        assert!(!has_key(&rt, "search-focus-target"));
        assert!(has_key(&rt, "timeline-rows"));
        assert!(has_key(&rt, "timeline-wrap"));
    }

    #[test]
    fn focus_on_the_first_and_last_hit_hides_the_edge_steps() {
        let mut rt = Runtime::new(focus_state(0), timeline_view, (900.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(!has_key(&rt, "search-focus-prev"), "first hit has no previous");
        assert!(has_key(&rt, "search-focus-next"));

        let mut rt = Runtime::new(focus_state(2), timeline_view, (900.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "search-focus-prev"));
        assert!(!has_key(&rt, "search-focus-next"), "last hit has no next");
    }

    #[test]
    fn focus_strip_fits_a_narrow_window() {
        // 412 pt: rail 56 + px(20) each side leaves a 316 pt content well,
        // the tightest case the strip must survive without clipping.
        let mut rt = Runtime::new(focus_state(1), timeline_view, (412.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        for key in [
            "search-focus-back",
            "search-focus-prev",
            "search-focus-next",
            "search-focus-copy",
        ] {
            let e = find(&rt, key);
            assert!(
                e.rect[0] + e.rect[2] <= 412.0,
                "{key} stays inside the window: rect {:?}",
                e.rect
            );
            assert!(e.rect[2] > 0.0, "{key} is drawn");
        }
    }

    #[test]
    fn focus_view_copy_notes_the_copied_message() {
        let mut rt = Runtime::new(focus_state(1), timeline_view, (900.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "search-focus-copy").label.as_deref(),
            Some("Mesajı kopyala")
        );
        click(&mut rt, "search-focus-copy");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.copied_msg.as_deref(), Some("m10"));
        assert_eq!(
            find(&rt, "search-focus-copy").label.as_deref(),
            Some("Kopyalandı")
        );
    }
}
