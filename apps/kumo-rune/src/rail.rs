//! Left icon rail (56px, design/spec.md section 3.1): 20pt SVG icons in
//! 40x40 buttons; the full tab label rides in the hover/focus tooltip
//! (Side::Right) and in the accessible name. Icon bodies: crate::icons
//! (docs/15-icon-rail-tooltip-plan.md). Connection dot at the bottom.

use rune::{col, el, icon, row, text, El, MotionIntent, Side, SystemMaterial, Transition};

use crate::icons;
use crate::mot;
use crate::state::{AppState, ConnectionStatus, RailTab};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

fn status_color(s: &AppState, theme: &UiTheme) -> rune::Color {
    match s.connection {
        // Live alone only says the socket is open. Green also needs a
        // successful-sync stamp; without one the dot stays warning-yellow
        // so connected-but-stale/empty does not read as healthy.
        ConnectionStatus::Live => {
            if s.last_sync_hhmm.is_some() {
                theme.success
            } else {
                theme.warning
            }
        }
        ConnectionStatus::Connecting => theme.warning,
        ConnectionStatus::Offline => theme.danger,
    }
}

/// Connection words for the dot accessible name and tooltip: the state
/// itself, the last successful sync time (Dalga 3), and the daemon
/// health snapshot when one has been loaded. Colour is never the only
/// carrier of any of this (ui-ux-pro-max: do not rely on colour alone).
fn status_help(s: &AppState) -> String {
    let mut text = s.connection.label().to_string();
    match &s.last_sync_hhmm {
        Some(hhmm) => text.push_str(&format!(" · Son senkron: {hhmm}")),
        None => text.push_str(" · Son senkron: henüz yok"),
    }
    if let Some(h) = &s.daemon_health {
        text.push_str(&format!(" · Daemon: {} · uptime {} sn", h.status, h.uptime_secs));
    } else if s.daemon_health_error.is_some() {
        text.push_str(" · Daemon: ulaşılamadı");
    }
    text
}

fn tab_icon(tab: RailTab) -> &'static rune::Icon {
    match tab {
        RailTab::Chat => &icons::CHAT,
        RailTab::Providers => &icons::PROVIDERS,
        RailTab::Usage => &icons::USAGE,
        RailTab::Approvals => &icons::APPROVALS,
        RailTab::Plugins => &icons::PLUGINS,
        RailTab::Panels => &icons::PANELS,
        RailTab::Settings => &icons::SETTINGS,
    }
}

pub fn render(s: &AppState, theme: &UiTheme, narrow: bool) -> El {
    // One touch target for every rail button, phone or desktop: hit::MD (44).
    // The 56pt rail still fits: horizontal padding is 6pt, so the content box
    // is exactly 44pt wide (56 - 2*6).
    let _ = narrow;
    let btn_size = hit::MD;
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
        .px(6.0)
        .py(12.0)
        .gap(6.0)
        // Chrome recedes: the rail takes the deepest step so the chat surface
        // (the content) is the lightest thing in the window.
        .fill(theme.canvas)
        .system_material(SystemMaterial::Sidebar)
        .clip_x()
        // A seam between two fills of the same tone needs a stronger hairline
        // than 16 % ink; at 16 % the rail and the bot list read as one slab.
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.border_strong);
    for tab in RailTab::ALL {
        let selected = s.tab == tab;
        let ink = if selected { theme.accent } else { theme.text_secondary };
        let mut btn = el()
            .key(format!("rail-{}", tab.label()))
            .role("button")
            .label(tab.label())
            .help(tab.label())
            .help_side(Side::Right)
            .focusable(true)
            // .size() is exactly set_w+set_h upstream (el/layout.rs
            // set_size); spell the buttons out as w/h plus a min/max
            // width lock so the column cross axis can neither stretch
            // nor shrink them away from 40 regardless of glyph width.
            .w(btn_size)
            .h(btn_size)
            .min_w(btn_size)
            .max_w(btn_size)
            .shrink_by(0.0)
            .radius(radius::ROW)
            // Pointer feedback (docs/14-motion-plan.md slice 2): the base
            // fill stays transparent and the pointer gets theme.hover_fill
            // on the hover token, so the tint fades in and out instead of
            // arriving from nowhere (theme.hover_fill had no call site).
            .fill(with_alpha(theme.text, 0.0))
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            // Keyboard focus is drawn, not implied: a 2pt ring 2pt outside the
            // button, in the theme's focus ink (>= 3:1 on every surface level).
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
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
                    .size(btn_size, btn_size)
                    .radius(radius::ROW)
                    .fill(theme.selected_fill),
            );
        }
        btn = btn.child(icon(tab_icon(tab), 20.0).color(ink));
        if tab == RailTab::Approvals && pending_all > 0 {
            let badge = el()
                .key("rail-approvals-badge")
                .absolute(btn_size - 14.0, 2.0)
                .size(18.0, 18.0)
                .radius(radius::ROW)
                .fill(theme.danger)
                .center()
                // Badges come and go with the approval queue: a short
                // settle pair (enter, then the 32 % shorter exit) instead
                // of a hard mount/unmount.
                .transition(Transition::opacity().springs(mot::pair(mot::settle())))
                .child(
                    text(format!("{pending_all}"))
                        .font(ts::CAPTION)
                        .color(theme.card),
                );
            btn = btn.child(badge);
        }
        out = out.child(btn);
    }
    let status_text = status_help(s);
    let dot = el()
        .key("rail-status-dot")
        .role("img")
        .label(status_text.clone())
        .help(status_text)
        .help_side(Side::Right)
        .size(8.0, 8.0)
        .radius(radius::ROW)
        .fill(status_color(s, theme));
    out.child(el().key("rail-spacer").grow(1.0))
        .child(
            col()
                .key("rail-status")
                .gap(4.0)
                .child(
                    el()
                        .w(btn_size)
                        .h(8.0)
                        .min_w(btn_size)
                        .max_w(btn_size)
                        .shrink_by(0.0)
                        .center()
                        .child(dot),
                ),
        )
        .child(row().h(4.0))
}