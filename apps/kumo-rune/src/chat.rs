//! Chat column (design/spec.md sections 3.3-3.6, 3.9): single-line header,
//! connection strip, virtualized timeline (virtual_rows + stick-bottom
//! scroll), worked-for rows, streaming markdown rows, and the conditional
//! right-panel slot.

use std::sync::Arc;

use rune::tok::type_;
use rune::{
    col, el, row, text, Edge, El, GrowthSpec, MotionIntent, ScrollSpec, SpringPair,
    SystemMaterial, Transition,
};
use rune_kit::{Button, ButtonVariant, Divider, Kit, Markdown};

use crate::approval_card;
use crate::bot_list::avatar_slot;
use crate::composer;
use crate::mot;
use crate::state::{AppState, ChatMsg, ConnectionStatus, TimelineItem};
use crate::theme::{body_style, mono_style, with_alpha, UiTheme};

/// Reading measure (design/spec.md section 2): chat body at most 760px, centered.
pub const READING_MEASURE: f32 = 760.0;
/// Chat column width derived from the AppSpec window (1280, main.rs) minus
/// rail (56) and bot list (280). A runtime window-width API is unverified
/// in the pinned Rune rev, so the measure is clamped to this derived width.
pub const CHAT_COLUMN_WIDTH: f32 = 1280.0 - 56.0 - 280.0;
const RIGHT_PANEL_WIDTH: f32 = 344.0;

fn reading_width(right_panel_open: bool) -> f32 {
    let available = CHAT_COLUMN_WIDTH - if right_panel_open { RIGHT_PANEL_WIDTH } else { 0.0 };
    READING_MEASURE.min(available.max(0.0))
}


pub fn column(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme) -> El {
    let mut main = col()
        .key("chat-main")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.canvas)
        .child(header(s, kit, theme));
    if s.connection != ConnectionStatus::Live {
        main = main.child(status_strip(s, kit, theme));
    }
    main = main
        .child(timeline(s, kit, theme))
        .child(composer::render(s, kit, theme));
    // Slice 3+4: the panel used to be appended at its full 344 pt in one frame and the
    // timeline reflowed instantly (gate: `jerk`/`jump` on the timeline in the panel
    // scenario). `animate_layout` springs this row's horizontal layout, so the timeline
    // and the panel travel instead of landing.
    let mut root = row()
        .key("chat-column")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .animate_layout()
        .child(main);
    if s.right_panel_open {
        root = root.child(
            // `mot::panel()` (0.34 s, no bounce) rather than the OPEN spring: a 344 pt
            // panel on a bouncy spring overshoots its rest by 13.7 pt (gate:
            // `overshoot` on `right-panel`).
            right_panel(s, kit, theme).transition(
                Transition::move_edge(Edge::Trailing)
                    .combined(Transition::opacity())
                    .springs(SpringPair::new(mot::panel(), mot::panel())),
            ),
        );
    }
    root
}

fn header(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let profile = s.selected_bot_profile();
    let bot_name = profile.map(|b| b.name.clone()).unwrap_or_default();
    let model = profile.map(|b| b.model.clone()).unwrap_or_default();

    let mut pill = row()
        .key("header-bot-pill")
        .role("button")
        .label(if bot_name.is_empty() { "Bot seç".to_string() } else { bot_name.clone() })
        .focusable(true)
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .radius(16.0)
        .fill(theme.inset)
        .center_y()
        .on_press(|_st: &mut AppState| {});
    if let Some(p) = profile {
        pill = pill.child(avatar_slot(p, s, theme, 28.0));
    }
    pill = pill
        .child(text(bot_name).font(type_::TITLE).color(theme.text).truncate())
        .child(text("⌄").font(type_::LABEL).color(theme.text_secondary));

    let mut threads = row().key("header-threads").gap(4.0);
    for (i, name) in s.threads.iter().enumerate() {
        let selected = s.selected_thread == i;
        let fill = if selected { theme.selected_fill } else { with_alpha(theme.text, 0.0) };
        let ink = if selected { theme.accent } else { theme.text_secondary };
        threads = threads.child(
            el()
                .key(format!("header-thread-{i}"))
                .role("button")
                .label(name.clone())
                .focusable(true)
                .h(32.0)
                .px(10.0)
                .radius(16.0)
                .fill(fill)
                .center()
                .on_press(move |st: &mut AppState| st.selected_thread = i)
                .child(text(name.clone()).font(type_::LABEL).color(ink)),
        );
    }

    col()
        .key("chat-header")
        .w_full()
        .child(
            row()
                .w_full()
                .h(48.0)
                .px(16.0)
                .gap(8.0)
                .center_y()
                .fill(theme.card)
                .child(pill)
                .child(threads)
                .child(el().grow(1.0))
                .child(
                    el()
                        .key("header-model-pill")
                        .h(32.0)
                        .px(10.0)
                        .radius(16.0)
                        .fill(theme.inset)
                        .center()
                        .child(
                            text(model)
                                .font(type_::LABEL)
                                .color(theme.text_secondary)
                                .truncate(),
                        ),
                )
                .child(
                    Button::new(if s.right_panel_open { "Paneli kapat" } else { "Paneli aç" })
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.right_panel_open = !st.right_panel_open)
                        .build(kit)
                        .key("panel-toggle")
                        // The button's word is the panel's state: it swaps in place
                        // (CUT), the fill around it springs.
                        .motion_intent(MotionIntent::CUT),
                ),
        )
        .child(Divider::horizontal().build(kit))
}

fn status_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let (fill, ink) = match s.connection {
        ConnectionStatus::Connecting => {
            (with_alpha(theme.warning, 0.14), theme.warning)
        }
        ConnectionStatus::Offline => (with_alpha(theme.danger, 0.14), theme.danger),
        ConnectionStatus::Live => return el().key("status-strip").h(0.0),
    };
    let mut out = row()
        .key("status-strip")
        .role("status")
        .label(s.connection.label())
        .w_full()
        .h(30.0)
        .px(16.0)
        .gap(8.0)
        .fill(fill)
        .center_y()
        .child(
            el()
                .size(8.0, 8.0)
                .radius(4.0)
                .fill(ink),
        )
        // The status words are the state itself: they swap in place (CUT — no roll or
        // crossfade for a word that reports a connection) and the box takes the new
        // words' width (STEP) on the strip's spring. Neither is motion this strip could
        // ease; declaring them keeps the gate on the strip's own presence instead.
        .child(
            text(s.connection.label())
                .key("status-label")
                .font(type_::LABEL)
                .color(theme.text)
                // Its box takes the new words' width on `mot::travel()`: a label that
                // overshoots its rest by a point reads as a jitter (gate:
                // `overshoot status-strip/status-label` w 70.9 → 205.2 by 1.4 pt).
                .motion(mot::travel())
                .motion_intent(MotionIntent::CUT | MotionIntent::STEP),
        );
    if s.connection == ConnectionStatus::Offline {
        out = out.child(
            Button::new("Yeniden bağlan")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| {
                    st.connection = ConnectionStatus::Connecting;
                    st.send_command(crate::state::UiCommand::Reconnect);
                })
                .build(kit)
                .key("status-reconnect")
                // It mounts and unmounts with the strip: fade it with the strip instead
                // of popping a 120×24 button in at full opacity (gate: `pop-in`).
                .transition(Transition::opacity()),
        );
    }
    // Slice 3+4: the strip is 0 → 30 pt of layout. It opens from its top edge on the
    // settle pair; the commit is data-driven, so poll_app asks Rune to animate it
    // (main.rs) — otherwise Rune lands the whole thing in one frame.
    out.transition(
        Transition::reveal(Edge::Top)
            .combined(Transition::opacity())
            .springs(mot::pair(mot::settle())),
    )
}


fn timeline(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme) -> El {
    if s.timeline.is_empty() {
        return empty_state(s, theme);
    }
    let kit2 = kit.clone();
    let theme2 = *theme;
    row()
        .key("timeline-wrap")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(
            col()
                .key("timeline-list")
                .w(reading_width(s.right_panel_open))
                .h_full()
                // Slice 3+4: the reading measure loses 344 pt when the panel opens. Take
                // the width the column lands at in that frame so the words wrap once and
                // the whole column glides, instead of re-wrapping on every frame.
                .hold_landing_width()
                .growth(GrowthSpec::default())
                .px(20.0)
                .py(12.0)
                .gap(14.0)
                .virtual_rows(
                    s.timeline.len(),
                    88.0,
                    |st: &AppState, i: usize| std::borrow::Cow::Owned(st.timeline[i].key(st)),
                    move |st: &AppState, i: usize| render_item(st, &kit2, &theme2, &st.timeline[i]),
                )
                .virtual_rows_version(s.timeline_version)
                .scroll(ScrollSpec::stick_bottom())
                .shrink()
                .min_h(0.0),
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
            .font(body_style())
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

fn render_item(s: &AppState, kit: &Kit, theme: &UiTheme, item: &TimelineItem) -> El {
    match item {
        TimelineItem::Day(day) => row()
            .key(format!("day-{day}"))
            .w_full()
            .center()
            .child(text(day.clone()).font(type_::MONO_CAPTION).color(theme.text_faint)),
        TimelineItem::User(i) => user_row(theme, &s.messages[*i]),
        TimelineItem::Assistant(i) => assistant_row(s, kit, theme, &s.messages[*i]),
        TimelineItem::Worked(i) => worked_row(s, theme, &s.messages[*i]),
        TimelineItem::Approval(i) => approval_card::render(s, kit, theme, &s.approvals[*i]),
    }
}

fn user_row(theme: &UiTheme, m: &ChatMsg) -> El {
    row()
        .key(format!("row-{}", m.id))
        .w_full()
        .child(el().grow(1.0))
        .child(
            col()
                .key(format!("bubble-{}", m.id))
                .px(12.0)
                .py(8.0)
                .radius(12.0)
                .fill(theme.inset)
                .child(
                    text(m.text.clone())
                        .font(body_style())
                        .color(theme.text)
                        .wrap(),
                ),
        )
}

/// The single markdown rendering line shared by chat rows and SDUI
/// `UiBlock::Markdown` blocks (sdui.rs), so both surfaces render identically.
pub fn markdown_el(content: &str, kit: &Kit, streaming: bool) -> El {
    Markdown::new(content.to_string())
        .streaming(streaming)
        .selectable(true)
        .build(kit)
}

fn assistant_row(s: &AppState, kit: &Kit, theme: &UiTheme, m: &ChatMsg) -> El {
    let mut body = col().key(format!("msg-body-{}", m.id)).grow(1.0).gap(6.0);
    body = body.child(markdown_el(&m.text, kit, m.streaming));
    if m.streaming {
        body = body.child(
            row()
                .gap(8.0)
                .center_y()
                .child(el().w(28.0).h(3.0).radius(2.0).fill(theme.accent))
                .child(text("yazıyor…").font(type_::MONO_CAPTION).color(theme.text_faint)),
        );
    }
    if let Some(summary) = &m.summary {
        body = body.child(
            text(format!("✓ {summary}"))
                .font(type_::LABEL)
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

fn worked_row(s: &AppState, theme: &UiTheme, m: &ChatMsg) -> El {
    let open = s.worked_open.contains(&m.id);
    let secs = m.worked_secs.unwrap_or(0);
    let arrow = if open { "▾" } else { "▸" };
    let mut out = col()
        .key(format!("worked-{}", m.id))
        .w_full()
        .gap(6.0)
        .child(
            row()
                .role("button")
                .label(format!("{secs} sn çalıştı, {} araç çağrısı", m.tools.len()))
                .focusable(true)
                .gap(8.0)
                .on_press({
                    let id = m.id.clone();
                    move |st: &mut AppState| st.toggle_worked(&id)
                })
                .child(
                    text(format!("{arrow} {secs} sn çalıştı · {} araç çağrısı", m.tools.len()))
                        .font(type_::MONO_CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    if open {
        for t in &m.tools {
            let status = if t.is_error { "hata" } else if t.done { "tamam" } else { "çalışıyor" };
            let ink = if t.is_error { theme.danger } else { theme.text };
            let mut col2 = col()
                .gap(4.0)
                .child(
                    text(format!("{} {} · {}", t.name, t.target, status))
                        .font(mono_style())
                        .color(ink)
                        .truncate(),
                );
            if !t.output.is_empty() {
                let shown: String = t.output.chars().take(400).collect();
                let suffix = if t.output.chars().count() > 400 { "…" } else { "" };
                col2 = col2.child(
                    col()
                        .w_full()
                        .padding(8.0)
                        .radius(6.0)
                        .fill(theme.inset)
                        .child(
                            text(format!("{shown}{suffix}"))
                                .font(mono_style())
                                .color(theme.text_secondary)
                                .wrap(),
                        ),
                );
            }
            out = out.child(col2);
        }
    }
    out
}

fn right_panel(s: &AppState, _kit: &Kit, theme: &UiTheme) -> El {
    let tabs = ["İş", "Dosyalar", "Tarayıcı"];
    let mut tab_row = row().key("right-panel-tabs").gap(4.0);
    for (i, name) in tabs.iter().enumerate() {
        let selected = s.right_panel_tab == i;
        let fill = if selected { theme.selected_fill } else { with_alpha(theme.text, 0.0) };
        let ink = if selected { theme.accent } else { theme.text_secondary };
        tab_row = tab_row.child(
            el()
                .key(format!("rptab-{i}"))
                .role("button")
                .label(name.to_string())
                .focusable(true)
                .h(30.0)
                .px(10.0)
                .radius(15.0)
                .fill(fill)
                .center()
                .on_press(move |st: &mut AppState| st.right_panel_tab = i)
                .child(text(*name).font(type_::LABEL).color(ink)),
        );
    }

    let mut body = col().key("right-panel-body").gap(8.0);
    if s.right_panel_tab == 0 {
        let bot_id = s.selected_bot.clone().unwrap_or_default();
        let mut any = false;
        for m in s.messages.iter().filter(|m| m.bot_id == bot_id) {
            for t in &m.tools {
                any = true;
                let mark = if t.is_error { "!" } else if t.done { "✓" } else { "…" };
                body = body.child(
                    text(format!("{mark} {} {}", t.name, t.target))
                        .font(mono_style())
                        .color(theme.text_secondary)
                        .truncate(),
                );
            }
        }
        if !any {
            body = body.child(
                text("Henüz aktivite yok.")
                    .font(type_::LABEL)
                    .color(theme.text_faint),
            );
        }
    } else {
        body = body.child(
            text("Bu sekme sonraki dilimde.")
                .font(type_::LABEL)
                .color(theme.text_faint),
        );
    }

    col()
        .key("right-panel")
        .w(344.0)
        .h_full()
        .gap(10.0)
        .padding(14.0)
        .fill(with_alpha(theme.card, 0.92))
        .system_material(SystemMaterial::Popover)
        .border(1.0, theme.border)
        .child(tab_row)
        .child(body)
        .child(el().grow(1.0))
        .child(
            text("Kullanım: Faz 3")
                .font(type_::MONO_CAPTION)
                .color(theme.text_faint),
        )
}
