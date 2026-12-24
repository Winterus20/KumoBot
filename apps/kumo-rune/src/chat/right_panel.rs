use super::*;

/// The side-slot panel (tabs Bot/İş) at `width` points. `main_width` is the
/// whole chat pane the panel shares: the resize grip clamps drags against it.
/// The narrow drawer reuses the same content at its own fixed width and gets no
/// grip (a drawer that can be dragged wider is not a drawer).
fn panel_section_header(title: &str, theme: &UiTheme) -> El {
    text(title.to_string())
        .font(ts::LABEL)
        .color(theme.text_secondary)
}

/// Hairline between İş sections (the bot form's separator rule): the
/// body column's 14 pt gap does the spacing, this only draws the line.
fn panel_separator(theme: &UiTheme) -> El {
    el().w_full().h(1.0).fill(theme.separator)
}

pub(super) fn right_panel(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    width: f32,
    drawer: bool,
    main_width: f32,
) -> El {
    // Approved design: two tabs -- Bot (selected bot's autosave form,
    // bot_panel) and İş (the activity feed that used to be tab 0). The
    // Dosyalar/Tarayıcı placeholders are gone. Tab 0 is the default.
    let tabs = ["Bot", "İş"];
    // Segmented control on an inset track: the selected segment lifts one
    // surface step and takes the primary ink (the calm picker rule: accent
    // is spent on marks, not on whole controls).
    let mut segment = row()
        .key("right-panel-tabs")
        .grow(1.0)
        .gap(2.0)
        .padding(3.0)
        .radius(radius::CARD)
        .fill(theme.inset)
        .border(1.0, theme.separator);
    for (i, name) in tabs.iter().enumerate() {
        let selected = s.right_panel_tab == i;
        let mut tab_btn = el()
            .key(format!("rptab-{i}"))
            .role("button")
            .label(name.to_string())
            .focusable(true)
            .grow(1.0)
            .h(hit::SM)
            .radius(radius::ROW)
            .fill(with_alpha(theme.text, 0.0))
            .hover(theme.hover_fill)
            .press_scale(0.96)
            .token_hover_motion(mot::hover(), mot::hover())
            .token_press_motion(mot::press(), mot::press())
            .center()
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .on_press(move |st: &mut AppState| st.right_panel_tab = i);
        if selected {
            tab_btn = tab_btn.child(
                el().key("right-panel-tab-pill")
                    .matched("right-panel-tab-pill")
                    .matched_in_place()
                    .matched_motion(mot::chip())
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(radius::ROW)
                    .fill(theme.selected_fill),
            );
        }
        tab_btn = tab_btn.child(text(*name).font(ts::LABEL).color(if selected {
            theme.text
        } else {
            theme.text_secondary
        }));
        segment = segment.child(tab_btn);
    }
    let mut tab_row = row()
        .key("right-panel-tabbar")
        .w_full()
        .gap(4.0)
        .child(segment);
    if drawer {
        // The narrow drawer has no header toggle behind it, so it carries
        // its own close control at the end of the tab row (scrim tap
        // closes it too, like the bot-list drawer).
        tab_row = tab_row.child(
            el().key("right-panel-drawer-close")
                .role("button")
                .label("Paneli kapat")
                .help("Paneli kapat")
                .focusable(true)
                .size(hit::MD, hit::MD)
                .radius(radius::CARD)
                .fill(with_alpha(theme.text, 0.0))
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .center()
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .on_press(|st: &mut AppState| st.right_panel_open = false)
                .child(icon(&icons::CIRCLE_X, 18.0).color(theme.text_secondary)),
        );
    }

    let mut bodywrap = col().key("right-panel-body").w_full().grow(1.0).min_h(0.0);
    if s.right_panel_tab == 0 {
        bodywrap = bodywrap.child(bot_panel::render(s, kit, theme));
    } else {
        // İş tab: the live Bilgisayar card (only while computer use is on
        // or a session exists) and the compact tool activity feed. The
        // old Konuşma strip and Dene prompts are gone.
        let bot_id = s.selected_bot.clone().unwrap_or_default();
        let session = s.computer_session(&bot_id);
        let computer_visible = session.is_some()
            || s.selected_bot_profile()
                .is_some_and(|b| b.computer.mode != kumo_proto::ComputerMode::Off);
        let mut body = col().key("panel-work-body").w_full().gap(14.0);
        if computer_visible {
            let daemon_value = if let Some(h) = &s.daemon_health {
                format!("{} · uptime {} sn", h.status, h.uptime_secs)
            } else if s.daemon_health_error.is_some() {
                "ulaşılamadı".to_string()
            } else {
                "—".to_string()
            };
            // The card owns the connection block (Durum/Son senkron/Daemon)
            // and, once a session snapshot has landed, its live rows (Faz C):
            // the frame polls only while this panel is visible
            // (state/computer.rs gates it). Stored settings are not echoed
            // here — they stay editable in Ayarlar > Bilgisayar.
            let last_sync = s
                .last_sync_hhmm
                .clone()
                .unwrap_or_else(|| "henüz yok".to_string());
            let facts = crate::computer_card::ConnectionFacts {
                status: s.connection.label(),
                last_sync: &last_sync,
                daemon: &daemon_value,
            };
            let frame_state = s.computer_frame_state(&bot_id);
            let frame_age_ms = s.computer_frame_age_ms(&bot_id);
            let frame_image = s.computer_frames.get(&bot_id);
            let (src_w, src_h) = s
                .computer_frame_meta
                .get(&bot_id)
                .map(|m| (m.2, m.3))
                .unwrap_or((960, 540));
            let frame_height = crate::computer_card::frame_height_for_panel(width, src_w, src_h);
            // No live-frame overlay: the Devral pill and the stop ✕ are the
            // system-wide desktop overlay's controls, so the panel passes
            // the card its status facts only. The panel still owns the
            // frame width through `frame_height`.
            let frame_stopped = s.computer_frame_poll_stopped.contains(&bot_id);
            let pending_takeover = s.computer_pending_takeover.get(&bot_id).copied();
            let action_error = s.computer_action_error.get(&bot_id).map(String::as_str);
            let loading = s.computer_stopping.contains(&bot_id);
            let driver_reason = s.computer_driver_reason(&bot_id);
            body = body.child(
                col()
                    .key("panel-computer-section")
                    .w_full()
                    .gap(6.0)
                    .child(panel_section_header("Bilgisayar", theme))
                    .child(crate::computer_card::computer_card(
                        theme,
                        &facts,
                        s.selected_bot_profile(),
                        session,
                        frame_state,
                        frame_age_ms,
                        frame_image,
                        frame_height,
                        frame_stopped,
                        pending_takeover,
                        action_error,
                        loading,
                        driver_reason,
                    )),
            );
        }
        // Aktivite: the last 6 tool lines by default (chronology kept),
        // one toggle expands to the whole feed. A heading only exists
        // when there is something to list; when neither section has
        // anything to show the tab is one quiet line.
        let mut activity: Vec<_> = Vec::new();
        for m in s.messages.iter().filter(|m| m.bot_id == bot_id) {
            for t in &m.tools {
                activity.push(t);
            }
        }
        let total = activity.len();
        if total > 0 {
            if computer_visible {
                body = body.child(panel_separator(theme));
            }
            let mut activity_section = col()
                .key("panel-activity")
                .w_full()
                .gap(6.0)
                .child(panel_section_header("Aktivite", theme));
            let visible = if s.panel_activity_expanded {
                total
            } else {
                total.min(6)
            };
            for (idx, t) in activity.iter().enumerate().skip(total - visible) {
                let mark = if t.is_error {
                    "!"
                } else if t.done {
                    "✓"
                } else {
                    "…"
                };
                let mark_color = if t.is_error {
                    theme.danger
                } else if t.done {
                    theme.success
                } else {
                    theme.accent
                };
                // Tool targets can carry newlines (shell commands): fold
                // them to one compact line and let the row truncate.
                let target = t.target.split_whitespace().collect::<Vec<_>>().join(" ");
                let line = if target.is_empty() {
                    t.name.clone()
                } else {
                    format!("{} {}", t.name, target)
                };
                activity_section = activity_section.child(
                    row()
                        .key(format!("panel-activity-row-{idx}"))
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text(mark).font(ts::LABEL).color(mark_color))
                        .child(
                            el().grow(1.0).min_w(0.0).child(
                                text(line)
                                    .font(ts::MONO)
                                    .color(theme.text_secondary)
                                    .truncate(),
                            ),
                        ),
                );
            }
            if total > 6 {
                let toggle_label = if s.panel_activity_expanded {
                    "Daha az göster".to_string()
                } else {
                    format!("Tümünü göster ({total})")
                };
                activity_section = activity_section.child(
                    el().key("panel-activity-toggle")
                        .role("button")
                        .label(toggle_label.clone())
                        .focusable(true)
                        .h(hit::SM)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(with_alpha(theme.text, 0.0))
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .token_press_motion(mot::press(), mot::press())
                        .center_y()
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .on_press(|st: &mut AppState| {
                            st.panel_activity_expanded = !st.panel_activity_expanded;
                        })
                        .child(
                            text(toggle_label)
                                .font(ts::LABEL)
                                .color(theme.text_secondary)
                                .truncate(),
                        ),
                );
            }
            body = body.child(activity_section);
        }
        if !computer_visible && total == 0 {
            body = body.child(
                text("Henüz işlem yok.")
                    .key("panel-work-empty")
                    .font(ts::LABEL)
                    .color(theme.text_faint)
                    .wrap(),
            );
        }
        bodywrap = bodywrap.child(
            col()
                .key("panel-work-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(body),
        );
    }

    // Panel header (docked only; the drawer keeps its tab-row close):
    // gear jumps to the Bot settings tab, X closes the panel.
    let header_row = row()
        .key("right-panel-header")
        .w_full()
        .h(hit::MD)
        .center_y()
        .child(
            el().key("right-panel-gear")
                .role("button")
                .label("Bot ayarları")
                .help("Bot ayarları")
                .focusable(true)
                .size(hit::MD, hit::MD)
                .radius(radius::ROW)
                .fill(with_alpha(theme.text, 0.0))
                .hover(theme.hover_fill)
                .hover_scale(1.06)
                .press_scale(0.94)
                .token_hover_motion(mot::hover(), mot::hover())
                .token_press_motion(mot::press(), mot::press())
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .center()
                .on_press(|st: &mut AppState| st.right_panel_tab = 0)
                .child(icon(&icons::SETTINGS, 18.0).color(theme.text_secondary)),
        )
        .child(el().grow(1.0))
        .child(
            el().key("right-panel-close")
                .role("button")
                .label("Paneli kapat")
                .help("Paneli kapat")
                .focusable(true)
                .size(hit::MD, hit::MD)
                .radius(radius::ROW)
                .fill(with_alpha(theme.text, 0.0))
                .hover(theme.hover_fill)
                .hover_scale(1.06)
                .press_scale(0.94)
                .token_hover_motion(mot::hover(), mot::hover())
                .token_press_motion(mot::press(), mot::press())
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .center()
                .on_press(|st: &mut AppState| st.right_panel_open = false)
                .child(icon(&icons::CIRCLE_X, 18.0).color(theme.text_secondary)),
        );
    // Identity row: one compact line — avatar button (opens the
    // appearance popover below), bot name with the busy word beside it
    // while a turn runs, and the provider·model line under the name.
    // The working dot and the primary star ride the avatar's corners
    // exactly as on the rail card. No status pill: the busy word beside
    // the name carries that fact now.
    let identity_block = s.selected_bot_profile().map(|bot| {
        let (ident, ink) = crate::bot_list::bot_identity_pair(bot);
        let mut wrap = el()
            .key(format!("avatar-wrap-{}", bot.id))
            .size(hit::MD, hit::MD)
            .child(crate::bot_list::avatar_slot_pose(bot, s, theme, hit::MD));
        if s.is_bot_busy(&bot.id) {
            wrap = wrap.child(crate::bot_list::working_dot(bot, s, theme));
        }
        if bot.is_primary {
            wrap = wrap.child(
                el().key(format!("bot-primary-star-{}", bot.id))
                    .pin(None, None, Some(3.0), Some(3.0))
                    .size(20.0, 20.0)
                    .radius(radius::ROW)
                    .fill(ident)
                    .border(1.5, theme.surface)
                    .center()
                    .child(icon(&icons::STAR, 11.0).color(ink)),
            );
        }
        let busy_now = s.is_bot_busy(&bot.id);
        let mut name_row = row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(
                el().grow(1.0).min_w(0.0).child(
                    text(bot.name.clone())
                        .key("right-panel-bot-name")
                        .font(ts::TITLE)
                        .color(theme.text)
                        .truncate(),
                ),
            );
        if busy_now {
            name_row = name_row.child(
                text("Çalışıyor…")
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
            );
        }
        row()
            .key("right-panel-identity")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                el().key("right-panel-avatar")
                    .role("button")
                    .label("Bot görünümünü kişiselleştir")
                    .help("Bot görünümünü kişiselleştir")
                    .focusable(true)
                    .size(hit::MD, hit::MD)
                    .shrink_by(0.0)
                    .radius(radius::CARD)
                    .fill(with_alpha(theme.text, 0.0))
                    .hover(theme.hover_fill)
                    .hover_scale(1.06)
                    .press_scale(0.94)
                    .token_hover_motion(mot::hover(), mot::hover())
                    .token_press_motion(mot::press(), mot::press())
                    .center()
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .on_press(|st: &mut AppState| {
                        st.bot_edit.gorunum_open = !st.bot_edit.gorunum_open;
                    })
                    .child(wrap),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(name_row)
                    .child(
                        el().w_full().min_w(0.0).child(
                            text(format!(
                                "{} · {}",
                                crate::bot_panel::provider_kind_label(bot.provider),
                                bot.model
                            ))
                            .font(ts::MONO)
                            .color(theme.text_secondary)
                            .truncate(),
                        ),
                    ),
            )
    });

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
        .shadow(-4.0, 20.0, theme.shadow_color());
    if !drawer {
        panel = panel.child(header_row);
    }
    if let Some(identity) = identity_block {
        panel = panel.child(identity);
    }
    panel = panel.child(tab_row).child(bodywrap);
    if !drawer {
        // Last flow child, so the grip's hover layer paints above the
        // panel surface. The avatar popover below mounts after it, so
        // its scrim covers the grip while open.
        panel = panel.child(panel_resize_handle(s, theme, main_width));
    }
    // Avatar appearance popover (header model-menu pattern, panel-scoped):
    // a panel-wide scrim that closes on tap plus a Popover card pinned
    // under the identity row — panel padding on both sides, from just
    // below the identity row to the panel's bottom padding, so its
    // height follows the window and the appearance body scrolls inside.
    // Escape closes it through the card's key preview while focus is
    // inside the card (the root shortcut owns Escape otherwise).
    if s.bot_edit.gorunum_open && s.selected_bot_profile().is_some() {
        // Panel top padding + (docked only: header row + gap) + identity
        // row + gap: the card starts one gap under the identity row in
        // both layouts (drawer: 14+44+10 = 68, docked: 122).
        let popover_top =
            14.0 + if drawer { 0.0 } else { hit::MD + 10.0 } + hit::MD + 10.0;
        panel = panel
            .child(
                el().key("right-panel-avatar-scrim")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(rune::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.12,
                    })
                    .on_press(|st: &mut AppState| st.bot_edit.gorunum_open = false),
            )
            .child(
                col()
                    .key("right-panel-avatar-menu")
                    .role("dialog")
                    .label("Görünüm")
                    .pin(Some(14.0), Some(popover_top), Some(14.0), Some(14.0))
                    .padding(10.0)
                    .gap(8.0)
                    .radius(radius::CARD)
                    .fill(theme.overlay)
                    .system_material(SystemMaterial::Popover)
                    .shadow(0.0, 16.0, theme.shadow_color())
                    .border(1.0, theme.border)
                    .transition(
                        Transition::scale(0.96)
                            .combined(Transition::offset(0.0, -6.0))
                            .combined(Transition::opacity())
                            .springs(mot::pair(mot::popover())),
                    )
                    .focus_return("right-panel-avatar")
                    .on_key_preview(
                        |st: &mut AppState, ev: &rune::KeyEvent, _tx: &mut rune::Tx| -> bool {
                            if ev.key == rune::Key::Escape {
                                st.bot_edit.gorunum_open = false;
                                true
                            } else {
                                false
                            }
                        },
                    )
                    // Swallow presses on the card body so they never fall
                    // through to the scrim (context-menu pattern).
                    .on_press(|_st: &mut AppState| {})
                    .child(
                        row()
                            .key("right-panel-avatar-head")
                            .w_full()
                            .gap(8.0)
                            .center_y()
                            .child(text("Görünüm").font(ts::TITLE).color(theme.text))
                            .child(el().grow(1.0))
                            .child(
                                el().key("right-panel-avatar-close")
                                    .role("button")
                                    .label("Görünümü kapat")
                                    .help("Görünümü kapat")
                                    .focusable(true)
                                    .size(hit::SM, hit::SM)
                                    .shrink_by(0.0)
                                    .radius(radius::ROW)
                                    .fill(with_alpha(theme.text, 0.0))
                                    .hover(theme.hover_fill)
                                    .hover_scale(1.06)
                                    .press_scale(0.94)
                                    .token_hover_motion(mot::hover(), mot::hover())
                                    .token_press_motion(mot::press(), mot::press())
                                    .center()
                                    .focus_ring(
                                        FOCUS_RING_WIDTH,
                                        FOCUS_RING_OFFSET,
                                        theme.focus_ring,
                                    )
                                    .on_press(|st: &mut AppState| {
                                        st.bot_edit.gorunum_open = false;
                                    })
                                    .child(icon(&icons::CIRCLE_X, 18.0).color(theme.text_secondary)),
                            ),
                    )
                    .child(
                        col()
                            .key("right-panel-avatar-scroll")
                            .w_full()
                            .grow(1.0)
                            .min_h(0.0)
                            .shrink()
                            .scroll(ScrollSpec::default())
                            .child(crate::gorunum_editoru::render_section(s, kit, theme)),
                    ),
            );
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
    el().key("right-panel-resize")
        .role("separator")
        .label(format!("Panel genişliği {width:.0} pt"))
        .help("Sürükle: genişliği ayarla · Çift tıkla: varsayılan")
        // Inside the panel's padding box, stretched top to bottom: no layout
        // space taken, full-height target.
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(PANEL_GRIP_W)
        .cursor(Cursor::ResizeEw)
        // The 8pt box is only the hit target. Held, the panel's left seam
        // shows a thin accent line so the drag has a visible state; at rest it
        // is invisible (the panel's own hairline marks the edge) and the hover
        // layer below is the affordance (rail grip uses the same line).
        .fill(with_alpha(theme.text, 0.0))
        .border_sides(
            [0.0, 0.0, 0.0, PANEL_GRIP_LINE_W],
            if s.panel_resizing {
                with_alpha(theme.accent, 0.55)
            } else {
                with_alpha(theme.text, 0.0)
            },
        )
        .hover(theme.hover_fill)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::none())
        .on_drag(
            move |st: &mut AppState, d: &mut Drag, _tx: &mut Tx| match d.phase {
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
            },
        )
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
            el().key("right-panel-drawer-scrim")
                .absolute(0.0, 0.0)
                .size(scrim_w, win_h)
                .fill(rune::Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.45,
                })
                .on_press(|st: &mut AppState| st.right_panel_open = false),
        )
        .child(
            el().key("right-panel-drawer-anchor")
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Runtime};

    fn panel_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        right_panel(s, &kit, &theme, 344.0, false, 1280.0)
    }

    fn demo_on_work_tab() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        s.right_panel_open = true;
        s.right_panel_tab = 1;
        s
    }

    fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
    }

    fn find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key}"))
    }

    fn texts(rt: &Runtime<AppState>) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect()
    }

    #[test]
    fn work_tab_drops_conversation_and_prompts_and_keeps_live_card_and_activity() {
        let s = demo_on_work_tab();
        let mut rt = Runtime::new(s, panel_view, (1280.0, 900.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        // Removed strips: the Konuşma preview and the Dene prompt list.
        assert!(!has_key(&rt, "panel-conversation"), "Konuşma strip is gone");
        for i in 0..3 {
            assert!(
                !has_key(&rt, &format!("right-panel-prompt-{i}")),
                "Dene prompt row {i} is gone"
            );
        }
        let all_text = texts(&rt);
        assert!(
            !all_text.iter().any(|t| t.as_str() == "Konuşma"),
            "no Konuşma heading with an empty body"
        );
        assert!(
            !all_text.iter().any(|t| t.as_str() == "Dene"),
            "no Dene heading with an empty body"
        );
        // The demo bot has computer use on (Computer is the default mode):
        // the live card stays and the compact activity list follows it.
        assert!(has_key(&rt, "panel-computer-section"));
        assert!(has_key(&rt, "panel-computer"));
        assert!(has_key(&rt, "panel-activity"));
        assert!(has_key(&rt, "panel-activity-row-0"));
        assert!(!has_key(&rt, "panel-work-empty"));
    }

    #[test]
    fn work_tab_hides_the_card_when_computer_use_is_off_and_says_quietly_when_empty() {
        let mut s = demo_on_work_tab();
        if let Some(b) = s.bots.iter_mut().find(|b| b.id == "bot-1") {
            b.computer.mode = kumo_proto::ComputerMode::Off;
        }
        s.messages.clear();
        let mut rt = Runtime::new(s, panel_view, (1280.0, 900.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            !has_key(&rt, "panel-computer"),
            "no empty Bilgisayar card when the mode is Off and no session exists"
        );
        assert!(!has_key(&rt, "panel-computer-section"));
        assert!(
            !has_key(&rt, "panel-activity"),
            "no Aktivite heading with an empty feed"
        );
        assert!(has_key(&rt, "panel-work-empty"), "one quiet line instead");
        let all_text = texts(&rt);
        assert!(
            all_text.iter().any(|t| t.as_str() == "Henüz işlem yok."),
            "the quiet line names the empty state"
        );
        assert!(
            !all_text.iter().any(|t| t.as_str() == "Henüz aktivite yok."),
            "the old empty heading line is gone"
        );
    }

    #[test]
    fn work_tab_keeps_a_session_card_even_when_the_profile_mode_is_off() {
        let mut s = demo_on_work_tab();
        if let Some(b) = s.bots.iter_mut().find(|b| b.id == "bot-1") {
            b.computer.mode = kumo_proto::ComputerMode::Off;
        }
        s.messages.clear();
        let session: kumo_proto::ComputerSessionDto = serde_json::from_value(serde_json::json!({
            "bot_id": "bot-1",
            "server_id": "computer-aabbccdd",
            "state": "ready",
            "mode": "off",
            "driver": { "available": true, "identity_verified": true },
            "holder": "bot",
            "frame": null,
        }))
        .expect("contract-shaped session DTO parses");
        s.apply_computer_session(session);
        let mut rt = Runtime::new(s, panel_view, (1280.0, 900.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "panel-computer"),
            "an existing session keeps the live card"
        );
        assert!(
            has_key(&rt, "panel-computer-session"),
            "the live session row renders"
        );
        assert!(
            !has_key(&rt, "panel-activity"),
            "no Aktivite heading with an empty feed"
        );
        assert!(
            !has_key(&rt, "panel-work-empty"),
            "a visible card is not an empty tab"
        );
        find(&rt, "panel-computer-session");
    }
}
