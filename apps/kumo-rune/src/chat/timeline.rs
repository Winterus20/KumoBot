use super::*;
use crate::state::{MsgSegment, ToolLine};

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
                                // Per-row measure box, centered in the full-width
                                // viewport: rows keep their exact geometry, the
                                // wells beside them stay inside the scroll area.
                                row()
                                    .w_full()
                                    .center()
                                    .child(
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
        .gap(12.0)
        .center()
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP);
    if let Some(p) = s.selected_bot_profile() {
        inner = inner.child(avatar_slot(p, s, theme, 64.0));
        inner = inner.child(sentence(format!("Merhaba, ben {} — bir görev verin…", p.name)));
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

fn render_item(s: &AppState, kit: &Kit, theme: &UiTheme, item: &TimelineItem, content_w: f32) -> El {
    match item {
        TimelineItem::Day(day) => row()
            .key(format!("day-{day}"))
            .w_full()
            .center()
            .child(text(day.clone()).font(ts::CAPTION).color(theme.text_faint)),
        TimelineItem::User(i) => {
            let (fill, ink) = s.selected_bot_profile().map(crate::bot_list::bot_identity_pair)
                .unwrap_or((theme.accent, theme.accent_fg));
            user_row(&s.messages[*i], content_w, fill, ink)
        }
        TimelineItem::Assistant(i) => assistant_row(s, kit, theme, &s.messages[*i]),
        TimelineItem::Worked(i) => worked_row(s, theme, &s.messages[*i]),
        TimelineItem::Approval(i) => approval_card::render(s, kit, theme, &s.approvals[*i], content_w),
    }
}

fn user_row(m: &ChatMsg, content_w: f32, bubble_fill: rune::Color, bubble_ink: rune::Color) -> El {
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
                .color(bubble_ink)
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
    row()
        .key(format!("row-{}", m.id))
        .w_full()
        .child(el().grow(1.0).min_w(0.0))
        .child(
            col()
                .key(format!("bubble-{}", m.id))
                .min_w(0.0)
                .max_w(bubble_max)
                .px(14.0)
                .py(10.0)
                .radius(radius::CARD)
                // The user's own voice in the bot's saturated identity ground
                // (visual refresh 2026-12-11; the pair clears 4.5:1 by
                // construction in avatar::color::identity_pair). The border
                // carries the fill colour so the metric box is unchanged.
                .fill(bubble_fill)
                .border(1.0, bubble_fill)
                .child(bubble_body),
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
        // The header band takes the card's own fill, so the table rides the
        // prose instead of stamping a darker slab across the card.
        .table_header_fill(theme.raised)
        .table_header_text(theme.text_secondary)
        .table_header_weight(600.0)
        .table_cell_padding(12.0, 7.0)
}

fn assistant_row(s: &AppState, kit: &Kit, theme: &UiTheme, m: &ChatMsg) -> El {
    let mut body = col().key(format!("msg-body-{}", m.id)).grow(1.0).min_w(0.0).gap(6.0);
    // Segments render in arrival order: a thinking block (thinking text
    // with its following tool calls inside it), then text, then the next
    // thinking block. Tool calls with no preceding thinking render in
    // their own standalone block. Messages built the old way (no segments) reconstruct
    // as tools first, text last.
    let legacy: Vec<MsgSegment>;
    let segs: &[MsgSegment] = if m.segments.is_empty() && (!m.tools.is_empty() || !m.text.is_empty()) {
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
            let mut block = col()
                .key(format!("tools-{}-{start}", m.id))
                .w_full()
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(format!("Araç çağrıları · {}", tools.len()))
                        .key(format!("tools-label-{msg}-{start}", msg = m.id))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                );
            for (tool_seg, t) in &tools {
                block = block.child(tool_row(theme, &m.id, tool_idx_of[*tool_seg], t));
            }
            body = body.child(block);
        } else if let MsgSegment::Text(t) = &segs[i] {
            if !t.is_empty() {
                body = body.child(
                    col()
                        .key(format!("text-{}-{i}", m.id))
                        .w_full()
                        .min_w(0.0)
                        .radius(radius::CARD)
                        .fill(theme.raised)
                        .border(1.0, theme.separator)
                        .px(14.0)
                        .py(12.0)
                        .child(markdown_el(t, kit, theme, m.streaming)),
                );
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    // Reconcile a compat text that grew outside the segment helpers (the
    // turn-error path still appends to the text field directly): render
    // the extra suffix once at the end instead of losing it.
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
                body = body.child(
                    col()
                        .key(format!("text-{}-extra", m.id))
                        .w_full()
                        .min_w(0.0)
                        .radius(radius::CARD)
                        .fill(theme.raised)
                        .border(1.0, theme.separator)
                        .px(14.0)
                        .py(12.0)
                        .child(markdown_el(suffix, kit, theme, m.streaming)),
                );
            }
        }
    }
    if m.streaming {
        let ident_fill = s.selected_bot_profile().map(|p| crate::bot_list::bot_identity_pair(p).0)
            .unwrap_or(theme.accent);
        body = body.child(
            row()
                .gap(8.0)
                .center_y()
                .child(el().w(28.0).h(3.0).radius(radius::ROW).fill(ident_fill))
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
    let mut label = format!("{arrow} {}", if any_running { "Çalışıyor" } else { "Çalıştı" });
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
    let mut label = String::from(if any_running { "Çalışıyor" } else { "Çalıştı" });
    if tool_count > 0 {
        label.push_str(&format!(", {tool_count} araç çağrısı"));
    }
    if error_count > 0 {
        label.push_str(&format!(", {error_count} hatalı"));
    }
    label
}


/// The worked-for line: duration only. The calls themselves render in
/// place inside the assistant segments now, so this row no longer lists
/// them (that repetition was the wall of cards in the old view).
pub(super) fn worked_summary_label(secs: Option<u32>, any_running: bool) -> String {
    if any_running {
        "çalışıyor".to_string()
    } else {
        match secs {
            Some(secs) => format!("{secs} sn çalıştı"),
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
        let cleaned =
            synthetic_status_text(&t.target).or_else(|| synthetic_status_text(&t.output));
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
/// line; open it shows the reasoning text (secondary ink, wrapped) over
/// the compact tool rows. Closing the block hides its tool calls too.
/// The toggle reuses worked_open / toggle_worked with a "msg:seg" key,
/// the same mechanism the old group header used.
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
}

fn thinking_block(b: ThinkingBlock<'_>) -> El {
    let (s, theme, m, seg_idx, think_text, tools, tool_idx_of, is_last) = (
        b.s, b.theme, b.m, b.seg_idx, b.think_text, b.tools, b.tool_idx_of, b.is_last,
    );
    let key = format!("{}:{}", m.id, seg_idx);
    let open = s.worked_open.contains(&key);
    let any_running = tools.iter().any(|(_, t)| !t.done) || (m.streaming && is_last);
    let error_count = tools.iter().filter(|(_, t)| t.is_error).count();
    let mut out = col()
        .key(format!("thinking-block-{msg_id}-{seg_idx}", msg_id = m.id))
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(
            row()
                .key(format!("thinking-{msg_id}-{seg_idx}", msg_id = m.id))
                .role("button")
                .label(thinking_accessible(tools.len(), any_running, error_count))
                .focusable(true)
                .gap(8.0)
                .h(hit::SM)
                .px(6.0)
                .center_y()
                .radius(radius::ROW)
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .on_press({
                    let key = key.clone();
                    move |st: &mut AppState| st.toggle_worked(&key)
                })
                .child(
                    text(thinking_label(tools.len(), any_running, error_count, open))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    if open {
        let mut inner = col()
            .key(format!("thinking-body-{msg_id}-{seg_idx}", msg_id = m.id))
            .grow(1.0)
            .min_w(0.0)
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
                .child(el().w(14.0))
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
        .child(text(status).font(ts::LABEL).color(status_ink))
        .child(
            text(display_name)
                .font(ts::MONO)
                .color(theme.text),
        );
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
fn worked_row(_s: &AppState, theme: &UiTheme, m: &ChatMsg) -> El {
    let any_running = m.tools.iter().any(|t| !t.done);
    col()
        .key(format!("worked-{}", m.id))
        .w_full()
        .min_w(0.0)
        .child(
            text(worked_summary_label(m.worked_secs, any_running))
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        )
}
