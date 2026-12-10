//! Left icon rail (56px, design/spec.md section 3.1): tab buttons with
//! badges, connection status dot at the bottom. Icon glyphs are short
//! monograms in this slice; accessible names carry the full tab label.

use rune::tok::type_;
use rune::{col, el, row, text, El, MotionIntent, SystemMaterial, Transition};

use crate::mot;
use crate::state::{AppState, ConnectionStatus, RailTab};
use crate::theme::{with_alpha, UiTheme};

fn status_color(s: &AppState, theme: &UiTheme) -> rune::Color {
    match s.connection {
        ConnectionStatus::Live => theme.success,
        ConnectionStatus::Connecting => theme.warning,
        ConnectionStatus::Offline => theme.danger,
    }
}

pub fn render(s: &AppState, theme: &UiTheme) -> El {
    let pending_all = s.pending_approval_count(None);
    // Width lock (pin cb9bbfa): .w() sets style width (el/layout.rs
    // set_width), and as a row child its flex-basis is auto, so Taffy
    // resolves basis from that definite width (taffy flexbox.rs
    // `flex_basis.or(main_size.filter(is_auto))`) and clamps the final
    // size by min_w/max_w. shrink_by(0.0) keeps flex-shrink at 0 without
    // lowering the explicit min_w (el/layout/place.rs: only a positive
    // factor lowers an automatic min-width). There is no public
    // flex-basis builder on El (with_style is a crate-test helper), so
    // w+min_w+max_w is the lock. clip_x() (el/visuals/paint.rs) clips
    // children to this box horizontally, so a button can never paint
    // over the bot list even if its content measures wide; the right
    // border_sides hairline takes no layout space and marks the seam
    // (rail and bot list share one sidebar fill, hiding the boundary).
    let mut out = col()
        .key("rail")
        .w(56.0)
        .min_w(56.0)
        .max_w(56.0)
        .shrink_by(0.0)
        .h_full()
        .px(8.0)
        .py(12.0)
        .gap(6.0)
        .fill(with_alpha(theme.sidebar_fill, 0.55))
        .system_material(SystemMaterial::Sidebar)
        .clip_x()
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.border);
    for tab in RailTab::ALL {
        let selected = s.tab == tab;
        let ink = if selected { theme.accent } else { theme.text_secondary };
        let mut btn = el()
            .key(format!("rail-{}", tab.label()))
            .role("button")
            .label(tab.label())
            .focusable(true)
            // .size() is exactly set_w+set_h upstream (el/layout.rs
            // set_size); spell the buttons out as w/h plus a min/max
            // width lock so the column cross axis can neither stretch
            // nor shrink them away from 40 regardless of glyph width.
            .w(40.0)
            .h(40.0)
            .min_w(40.0)
            .max_w(40.0)
            .shrink_by(0.0)
            .radius(8.0)
            // Pointer feedback (docs/14-motion-plan.md slice 2): the base
            // fill stays transparent and the pointer gets theme.hover_fill
            // on the hover token, so the tint fades in and out instead of
            // arriving from nowhere (theme.hover_fill had no call site).
            .fill(with_alpha(theme.text, 0.0))
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            // Authored motion, read by the motion gate: COMPOSITE declares the
            // selection pill and the glyph over it as one visual (the pill is
            // painted first, the label on top), OVERSHOOT the row token's
            // bounce, which passes its rest by ~1 % and settles back.
            .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
            .center()
            .on_press(move |st: &mut AppState| st.tab = tab);
        if selected {
            // ONE selection indicator for the whole rail: it leaves this
            // button and mounts in the newly selected one in the same
            // commit, and Rune flies it along one path on mot::row()
            // (El::matched, SwiftUI matchedGeometryEffect) instead of each
            // button blinking its own fill. First child + matched_in_place
            // keeps it under the glyph, which paints after it.
            btn = btn.child(
                el()
                    .key("rail-selection")
                    .matched("rail-selection")
                    .matched_in_place()
                    .matched_motion(mot::row())
                    .absolute(0.0, 0.0)
                    .size(40.0, 40.0)
                    .radius(8.0)
                    .fill(theme.selected_fill),
            );
        }
        btn = btn.child(text(tab.short()).font(type_::TITLE).color(ink));
        if tab == RailTab::Approvals && pending_all > 0 {
            let badge = el()
                .key("rail-approvals-badge")
                .absolute(26.0, 2.0)
                .size(18.0, 18.0)
                .radius(9.0)
                .fill(theme.danger)
                .center()
                // Badges come and go with the approval queue: a short
                // settle pair (enter, then the 32 % shorter exit) instead
                // of a hard mount/unmount.
                .transition(Transition::opacity().springs(mot::pair(mot::settle())))
                .child(
                    text(format!("{pending_all}"))
                        .font(type_::MONO_CAPTION)
                        .color(theme.card),
                );
            btn = btn.child(badge);
        }
        out = out.child(btn);
    }
    let dot = el()
        .key("rail-status-dot")
        .role("img")
        .label(s.connection.label())
        .size(8.0, 8.0)
        .radius(4.0)
        .fill(status_color(s, theme));
    out.child(el().key("rail-spacer").grow(1.0))
        .child(
            col()
                .key("rail-status")
                .gap(4.0)
                .child(
                    el()
                        .w(40.0)
                        .h(8.0)
                        .min_w(40.0)
                        .max_w(40.0)
                        .shrink_by(0.0)
                        .center()
                        .child(dot),
                ),
        )
        .child(row().h(4.0))
}

