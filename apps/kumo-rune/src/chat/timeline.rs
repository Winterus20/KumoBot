use super::*;
use crate::state::ToolLine;

pub(super) fn timeline(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme, main_width: f32, panel_w: f32) -> El {
    if s.timeline.is_empty() {
        return empty_state(s, theme);
    }
    let kit2 = kit.clone();
    let theme2 = *theme;
    let measure_w = reading_width(main_width - panel_w);
    // Inner width the rows lay out in (the column has px(20) each side):
    // the user bubble cap and the approval-card stacking read this, so a
    // 412 pt window (356 pt main, 316 pt content) bounds every row's content.
    let content_w = (measure_w - 40.0).max(0.0);
    // ONE continuous surface, no floating sheet and no gutters:
    //
    // The chat column is the most prominent surface in the window, so the pane
    // itself (chat-main, `surface`) carries the whole area between the header and
    // the composer. The reading measure (~600 pt) is kept by the width of the
    // column inside it - alignment, not a different fill: at this width the text
    // line stays under ~83 characters and nothing draws an edge around it.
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
                .w(measure_w)
                .h_full()
                .min_h(0.0)
                // Slice 3+4: the reading measure loses 344 pt when the panel opens. Take
                // the width the column lands at in that frame so the words wrap once and
                // the whole column glides, instead of re-wrapping on every frame.
                .hold_landing_width()
                .shrink()
                .scroll(ScrollSpec::stick_bottom())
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
                            |st: &AppState, i: usize| std::borrow::Cow::Owned(st.timeline[i].key(st)),
                            move |st: &AppState, i: usize| {
                                render_item(st, &kit2, &theme2, &st.timeline[i], content_w)
                            },
                        )
                        .virtual_rows_version(s.timeline_version),
                ),
        )
}
fn empty_state(s: &AppState, theme: &UiTheme) -> El {
    // The timeline's empty state is one sentence reporting what the client knows so far.
    // Its words and the box holding them swap when the first data lands, and that change
    // comes from the worker, not from input: declared CUT (a new sentence, no roll) and
    // STEP (the box takes the new words' width in that frame, and lands at once even
    // under `--prefer reduce-motion`).
    let sentence = |t: &'static str| {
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
        .gap(12.0)
        .center()
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP);
    if let Some(p) = s.selected_bot_profile() {
        inner = inner.child(avatar_slot(p, s, theme, 64.0));
        inner = inner.child(sentence("Bu bota bir görev verin…"));
    } else if s.connection == ConnectionStatus::Connecting {
        inner = inner.child(sentence("Bağlanıyor…"));
    } else {
        inner = inner.child(sentence("Henüz bot yok."));
    }
    row()
        .key("timeline-empty")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(inner)
}

fn render_item(s: &AppState, kit: &Kit, theme: &UiTheme, item: &TimelineItem, content_w: f32) -> El {
    match item {
        TimelineItem::Day(day) => row()
            .key(format!("day-{day}"))
            .w_full()
            .center()
            .child(text(day.clone()).font(ts::CAPTION).color(theme.text_faint)),
        TimelineItem::User(i) => user_row(theme, &s.messages[*i], content_w),
        TimelineItem::Assistant(i) => assistant_row(s, kit, theme, &s.messages[*i]),
        TimelineItem::Worked(i) => worked_row(s, theme, &s.messages[*i]),
        TimelineItem::Approval(i) => approval_card::render(s, kit, theme, &s.approvals[*i], content_w),
    }
}

fn user_row(theme: &UiTheme, m: &ChatMsg, content_w: f32) -> El {
    // Bubble cap: 85% of the real content width. Without max_w/min_w(0) the
    // column took the text's unwrapped intrinsic width (450pt at 412pt
    // window, right edge 526) and `.wrap()` never engaged; the cap makes
    // the wrap see a bounded width and the text wraps inside the bubble.
    let bubble_max = (content_w * 0.85).max(0.0);
    let mut bubble_body = col().gap(4.0).min_w(0.0);
    if !m.text.is_empty() {
        bubble_body = bubble_body.child(
            text(m.text.clone())
                .font(ts::BODY)
                .color(theme.text)
                .min_w(0.0)
                .wrap(),
        );
    }
    for att in &m.attachments {
        let label = if att.size_bytes == 0 {
            att.filename.clone()
        } else {
            format!("{} · {}", att.filename, crate::composer::human_bytes(att.size_bytes))
        };
        bubble_body = bubble_body.child(
            row()
                .key(format!("att-{}", att.id))
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(icon(&crate::icons::PLUS, 12.0).color(theme.text_secondary))
                .child(
                    text(label)
                        .font(ts::CAPTION)
                        .color(theme.text_secondary)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }
    row()
        .key(format!("row-{}", m.id))
        .w_full()
        .child(el().grow(1.0).min_w(0.0))
        .child(
            col()
                .key(format!("bubble-{}", m.id))
                .min_w(0.0)
                .max_w(bubble_max)
                .px(12.0)
                .py(8.0)
                .radius(radius::CARD)
                // The user's own voice: an accent wash over the surface (measured
                // 2.4:1 against it; N3 needs 1.35). It used to be the canvas
                // itself, i.e. a black bubble on the page.
                .fill(theme.bubble_fill())
                .border(1.0, with_alpha(theme.accent, 0.35))
                .child(bubble_body),
        )
}

/// The single markdown rendering line shared by chat rows and SDUI
/// `UiBlock::Markdown` blocks (sdui.rs), so both surfaces render identically.
pub fn markdown_el(content: &str, kit: &Kit, streaming: bool) -> El {
    Markdown::new(content.to_string())
        .style(markdown_style(kit))
        .streaming(streaming)
        .selectable(true)
        .build(kit)
}

/// Markdown on the app's own scale: the kit derives its body from the kit type
/// scale but pins a 22.4 pt line, which would add a sixth line height. Body 15/20
/// and the headings on the doc/title steps keep a rendered message on the same
/// five sizes and five line heights as the rest of the window.
fn markdown_style(kit: &Kit) -> MarkdownStyle {
    MarkdownStyle::from_kit(kit)
        .body_font(ts::BODY)
        .heading_font(1, ts::DOC)
        .heading_font(2, ts::DOC)
        .heading_font(3, ts::TITLE)
        .heading_font(4, ts::TITLE)
}

fn assistant_row(s: &AppState, kit: &Kit, theme: &UiTheme, m: &ChatMsg) -> El {
    let mut body = col().key(format!("msg-body-{}", m.id)).grow(1.0).min_w(0.0).gap(6.0);
    body = body.child(markdown_el(&m.text, kit, m.streaming));
    if m.streaming {
        body = body.child(
            row()
                .gap(8.0)
                .center_y()
                .child(el().w(28.0).h(3.0).radius(radius::ROW).fill(theme.accent))
                .child(text("yazıyor…").font(ts::CAPTION).color(theme.text_faint)),
        );
    }
    if let Some(summary) = &m.summary {
        body = body.child(
            text(format!("✓ {summary}"))
                .font(ts::LABEL)
                .color(theme.success),
        );
    }
    let mut r = row()
        .key(format!("row-{}", m.id))
        .w_full()
        .gap(10.0);
    if let Some(p) = s.selected_bot_profile() {
        r = r.child(avatar_slot(p, s, theme, 28.0));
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

/// Group header words: a running group says so instead of showing a
/// finished duration, and finished groups with failures name the count
/// (the header is the only line visible while collapsed, so an error
/// must be readable there, not only inside).
pub(super) fn tool_group_label(
    secs: Option<u32>,
    tool_count: usize,
    any_running: bool,
    error_count: usize,
    open: bool,
) -> String {
    let arrow = if open { "▾" } else { "▸" };
    let mut label = if any_running {
        format!("{arrow} çalışıyor · {tool_count} araç çağrısı")
    } else {
        match secs {
            Some(secs) => format!("{arrow} {secs} sn çalıştı · {tool_count} araç çağrısı"),
            None => format!("{arrow} {tool_count} araç çağrısı"),
        }
    };
    if error_count > 0 {
        label.push_str(&format!(" · {error_count} hata"));
    }
    label
}

/// Accessible name for the group header button: the same facts as
/// tool_group_label without the arrow glyph.
pub(super) fn tool_group_accessible(
    secs: Option<u32>,
    tool_count: usize,
    any_running: bool,
    error_count: usize,
) -> String {
    let mut label = if any_running {
        format!("çalışıyor, {tool_count} araç çağrısı")
    } else {
        match secs {
            Some(secs) => format!("{secs} sn çalıştı, {tool_count} araç çağrısı"),
            None => format!("{tool_count} araç çağrısı"),
        }
    };
    if error_count > 0 {
        label.push_str(&format!(", {error_count} hatalı"));
    }
    label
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

/// One tool call inside an opened group: a single-line header (status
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
    let thought = t.name == "thought";
    let display_name = if thought { "Düşünme" } else { &t.name };
    let mut accessible = format!("{display_name}, {status}");
    if !thought && !t.target.is_empty() {
        accessible.push_str(&format!(", {}", mono_preview(&t.target)));
    }
    let mut head = row()
        .key(format!("tool-head-{msg_id}-{idx}"))
        .w_full()
        .min_w(0.0)
        .h(hit::SM)
        .center_y()
        .gap(8.0)
        .child(text(status).font(ts::LABEL).color(status_ink))
        .child(
            text(display_name.to_string())
                .font(ts::MONO)
                .color(theme.text),
        );
    if !thought && !t.target.is_empty() {
        head = head.child(
            col().grow(1.0).min_w(0.0).child(
                text(t.target.clone())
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
        .gap(4.0)
        .child(head);
    let waiting = || {
        text("Sonuç bekleniyor…")
            .key(format!("tool-waiting-{msg_id}-{idx}"))
            .font(ts::CAPTION)
            .color(theme.text_faint)
            .wrap()
    };
    if thought {
        // Folded reasoning fragments: the output IS the content here, and
        // the target is always empty, so there is no argument section.
        if !t.output.is_empty() {
            out = out.child(mono_detail_box(
                theme,
                format!("tool-result-{msg_id}-{idx}"),
                &mono_preview(&t.output),
            ));
        } else if !t.done {
            out = out.child(waiting());
        }
        return out;
    }
    if !t.target.is_empty() {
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
        out = out.child(tool_section(
            theme,
            "Sonuç",
            mono_detail_box(
                theme,
                format!("tool-result-{msg_id}-{idx}"),
                &mono_preview(&t.output),
            ),
        ));
    } else if !t.done {
        // No result yet: say so instead of leaving an empty gap. A done
        // call with empty output (historical rows drop the result) shows
        // no section — "bekleniyor" would claim a wait that is over.
        out = out.child(tool_section(theme, "Sonuç", waiting()));
    }
    out
}

/// Worked-for group row: the run's tool calls under one summary header.
/// Pattern adapted from affectUI's Tool Call Card (MIT,
/// https://www.affectui.com/components/tool-call-card) to the data this
/// timeline carries — ToolLine has no per-call duration or start time,
/// so the only timer is the group's worked_secs; and AppState offers
/// no tool retry or clipboard surface, so neither action is shown.
fn worked_row(s: &AppState, theme: &UiTheme, m: &ChatMsg) -> El {
    let open = s.worked_open.contains(&m.id);
    let any_running = m.tools.iter().any(|t| !t.done);
    let error_count = m.tools.iter().filter(|t| t.is_error).count();
    let mut out = col()
        .key(format!("worked-{}", m.id))
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(
            row()
                .role("button")
                .label(tool_group_accessible(
                    m.worked_secs,
                    m.tools.len(),
                    any_running,
                    error_count,
                ))
                .focusable(true)
                .gap(8.0)
                // A real hit target: the row used to be 16 pt of text with the
                // whole line clickable, under the 24 pt WCAG minimum.
                .h(hit::SM)
                .px(6.0)
                .center_y()
                .radius(radius::ROW)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .on_press({
                    let id = m.id.clone();
                    move |st: &mut AppState| st.toggle_worked(&id)
                })
                .child(
                    text(tool_group_label(
                        m.worked_secs,
                        m.tools.len(),
                        any_running,
                        error_count,
                        open,
                    ))
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
                ),
        );
    if open {
        for (idx, t) in m.tools.iter().enumerate() {
            out = out.child(tool_row(theme, &m.id, idx, t));
        }
    }
    out
}
