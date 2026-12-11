use super::*;

/// The side-slot panel (tabs Bot/İş) at `width` points. `main_width` is the
/// whole chat pane the panel shares: the resize grip clamps drags against it.
/// The narrow drawer reuses the same content at its own fixed width and gets no
/// grip (a drawer that can be dragged wider is not a drawer).
pub(super) fn right_panel(s: &AppState, kit: &Kit, theme: &UiTheme, width: f32, drawer: bool, main_width: f32) -> El {
    // Approved design: two tabs -- Bot (selected bot's autosave form,
    // bot_panel) and İş (the activity feed that used to be tab 0). The
    // Dosyalar/Tarayıcı placeholders are gone. Tab 0 is the default.
    let tabs = ["Bot", "İş"];
    let (ident_fill, ident_ink) = s.selected_bot_profile().map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let mut tab_row = row().key("right-panel-tabs").w_full().gap(4.0);
    for (i, name) in tabs.iter().enumerate() {
        let selected = s.right_panel_tab == i;
        let fill = if selected { ident_fill } else { with_alpha(theme.text, 0.0) };
        let ink = if selected { ident_ink } else { theme.text_secondary };
        tab_row = tab_row.child(
            el()
                .key(format!("rptab-{i}"))
                .role("button")
                .label(name.to_string())
                .focusable(true)
                .h(30.0)
                .px(10.0)
                .radius(radius::CARD)
                .fill(fill)
                .center()
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .on_press(move |st: &mut AppState| st.right_panel_tab = i)
                .child(text(*name).font(ts::LABEL).color(ink)),
        );
    }
    if drawer {
        // The narrow drawer has no header toggle behind it, so it carries
        // its own close control at the end of the tab row (scrim tap
        // closes it too, like the bot-list drawer).
        tab_row = tab_row
            .child(el().grow(1.0))
            .child(
                el()
                    .key("right-panel-drawer-close")
                    .role("button")
                    .label("Paneli kapat")
                    .help("Paneli kapat")
                    .focusable(true)
                    .size(hit::MD, hit::MD)
                    .radius(radius::CARD)
                    .center()
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .on_press(|st: &mut AppState| st.right_panel_open = false)
                    .child(icon(&icons::CIRCLE_X, 18.0).color(theme.text_secondary)),
            );
    }

    let mut bodywrap = col()
        .key("right-panel-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0);
    if s.right_panel_tab == 0 {
        bodywrap = bodywrap.child(bot_panel::render(s, kit, theme));
    } else {
        // İş tab: the selected bot's tool activity feed (unchanged).
        let mut body = col().key("panel-work-body").w_full().gap(8.0);
        let bot_id = s.selected_bot.clone().unwrap_or_default();
        let mut any = false;
        for m in s.messages.iter().filter(|m| m.bot_id == bot_id) {
            for t in &m.tools {
                any = true;
                let mark = if t.is_error { "!" } else if t.done { "✓" } else { "…" };
                let mark_color = if t.is_error { theme.danger } else if t.done { theme.success } else { theme.accent };
                body = body.child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text(mark).font(ts::LABEL).color(mark_color))
                        .child(
                            el().grow(1.0).min_w(0.0).child(
                                text(format!("{} {}", t.name, t.target))
                                    .font(ts::MONO)
                                    .color(theme.text_secondary)
                                    .truncate(),
                            ),
                        ),
                );
            }
        }
        if !any {
            body = body.child(
                text("Henüz aktivite yok.")
                    .font(ts::LABEL)
                    .color(theme.text_faint),
            );
        }
        bodywrap = bodywrap.child(body);
    }

    let mut panel = col()
        .key("right-panel")
        .w(width)
        .h_full()
        .gap(10.0)
        .padding(14.0)
        // A floating layer: the overlay step of the ramp, an edge hairline and a
        // shadow, so it reads as lifted off the sheet it covers.
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
        .shadow(-8.0, 28.0, theme.shadow_color())
        .child(tab_row)
        .child(bodywrap);
    if !drawer {
        // Last child, so the grip's hover layer paints above the panel surface.
        panel = panel.child(panel_resize_handle(s, theme, main_width));
    }
    panel
}

/// Left-edge grip that resizes the side-slot panel: drag left to widen it,
/// right to narrow it, double click to return to the default width. It is
/// positioned inside the panel over its 14 pt padding strip, so it costs the
/// content no width while still sitting exactly on the edge a splitter belongs
/// on (and travels with the panel while the panel opens).
///
/// `on_step` gives it the kit's slider keyboard (Left/Right by one step, Page
/// Up/Down by ten, Home/End at the limits) so the width is reachable without a
/// pointer; `role separator` names it to a screen reader, which is what ARIA
/// calls a splitter.
fn panel_resize_handle(s: &AppState, theme: &UiTheme, main_width: f32) -> El {
    let width = panel_width(s, main_width);
    el()
        .key("right-panel-resize")
        .role("separator")
        .label(format!("Panel genişliği {width:.0} pt"))
        .help("Sürükle: genişliği ayarla · Çift tıkla: varsayılan")
        // Inside the panel's padding box, stretched top to bottom: no layout
        // space taken, full-height target.
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(PANEL_GRIP_W)
        .cursor(Cursor::ResizeEw)
        // Held, it shows the accent so the drag has a visible state; at rest it
        // is invisible (the panel's own hairline marks the edge) and the hover
        // layer below is the affordance.
        .fill(if s.panel_resizing {
            with_alpha(theme.accent, 0.55)
        } else {
            with_alpha(theme.text, 0.0)
        })
        .hover(theme.hover_fill)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::none())
        .on_drag(move |st: &mut AppState, d: &mut Drag, _tx: &mut Tx| match d.phase {
            // `d.data` is the gesture's own scratch: remember the width the
            // pointer went down on, and read every move against it. `dx` is
            // window travel since the press, so it stays correct even though
            // the grip itself moves as the panel grows.
            Phase::Down => {
                d.data = panel_width(st, main_width);
                st.panel_resizing = true;
            }
            Phase::Move => {
                st.right_panel_width = clamp_panel_width(d.data - d.dx, main_width);
            }
            Phase::Up => st.panel_resizing = false,
        })
        .on_double_press(|st: &mut AppState, _tx: &mut Tx| {
            st.right_panel_width = RIGHT_PANEL_WIDTH;
        })
        .on_step(move |st: &mut AppState, steps: i32, _tx: &mut Tx| {
            let next = st.right_panel_width + steps as f32 * PANEL_STEP_W;
            st.right_panel_width = clamp_panel_width(next, main_width);
        })
        .on_step_limit(move |st: &mut AppState, to_max: bool, _tx: &mut Tx| {
            let target = if to_max { PANEL_MAX_W } else { PANEL_MIN_W };
            st.right_panel_width = clamp_panel_width(target, main_width);
        })
}

/// Narrow-mode right-panel drawer: full-window scrim (tap closes) plus a
/// right-anchored panel of width min(380, win_w-48) reusing the side-slot
/// panel content. Rendered from the lib.rs root (like the bot-list
/// drawer) so it covers the whole window, rail included; the wide layout
/// keeps the inline side slot instead.
pub fn right_panel_drawer(s: &AppState, kit: &Kit, theme: &UiTheme, win_w: f32, win_h: f32) -> El {
    let drawer_w = (win_w - 48.0).clamp(0.0, 380.0);
    // The scrim covers only the strip the panel does NOT cover: a
    // full-window scrim underneath the panel let taps on the panel's
    // non-interactive areas (labels, padding, gaps) fall through to
    // the scrim's close handler and dismiss the drawer mid-use.
    let scrim_w = (win_w - drawer_w).max(0.0);
    col()
        .key("right-panel-drawer-overlay")
        .absolute(0.0, 0.0)
        .w(win_w)
        .h(win_h)
        .child(
            el()
                .key("right-panel-drawer-scrim")
                .absolute(0.0, 0.0)
                .size(scrim_w, win_h)
                .fill(rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.45 })
                .on_press(|st: &mut AppState| st.right_panel_open = false),
        )
        .child(
            el()
                .key("right-panel-drawer-anchor")
                .absolute((win_w - drawer_w).max(0.0), 0.0)
                .w(drawer_w)
                .h_full()
                // Swallow presses that land on the anchor but on no
                // interactive child, so they can never reach a layer
                // beneath the panel even if the geometry changes.
                .on_press(|_st: &mut AppState| {})
                .child(right_panel(s, kit, theme, drawer_w, true, win_w)),
        )
}
