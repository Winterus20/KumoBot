use super::*;
use crate::{
    bot_create, bot_list, chat, command_palette, mot, plugins, providers, rail, sdui, settings,
};

/// Slice 3+4 (docs/14-motion-plan.md §3): a tab pane is one visual replaced by
/// another, not two panels shown side by side. Fading both at once paints two trees
/// over each other for ~0.1 s — the gate's `ink-overlap` pairs (`chat-header` over
/// `usage-header`, 12 frames, 5 pairs in `tab-switch`). So the leaving pane fades out
/// inside this window and the arriving pane holds its whole entrance this long before
/// fading in, and the two are never painted together.
///
/// Timings: the leaving pane runs on `mot::handover()` (0.12 s, no bounce) and the
/// arriving one waits the same beat, then springs in on `mot::morph_in()`.
/// `PANE_HANDOVER_SECS` is that beat as a delay — the one number here that is a
/// duration, not a spring.
const PANE_HANDOVER_SECS: f32 = 0.12;

fn animated_pane(pane: El) -> El {
    pane.transition(
        Transition::scale(0.985)
            .combined(Transition::opacity())
            .springs(SpringPair::new(mot::morph_in(), mot::handover())),
    )
    .enter_delay(PANE_HANDOVER_SECS)
}

pub(super) fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    // OS reduced-motion: poll has no Cx and view's state is shared, so the
    // preference crosses through AppState's view-note bridge; the poll tick
    // copies it into reduced_motion_system (see state.rs).
    s.note_reduced_motion(cx.is_reduced_motion());
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit: Arc<Kit> = Arc::new(theme.kit());
    // Narrow breakpoint: under 600pt (the width in Rune's own `Cx::window_size`
    // doc example, runtime/cx/window.rs) the wide rail's bot stack would
    // leave the pane cramped at 412pt, so narrow keeps the 56pt tab rail
    // and bots move to the drawer overlay; chat gets win_w-56pt. Wide
    // layouts run ONE 80pt rail (bots + tabs, rail.rs) — the old 56+280
    // two-column chrome is gone. `window_size()` is read-tracked:
    // resizing across the breakpoint rebuilds this view on the next commit.
    let (win_w, win_h) = cx.window_size();
    let narrow = win_w < 600.0;
    let rail_w = if narrow {
        rail::RAIL_W_NARROW
    } else {
        rail::sidebar_width(s, win_w)
    };
    let main_width = (win_w - rail_w).max(0.0);
    // Safe-area insets [top,right,bottom,left] (`Cx::safe_area`, cx.rs):
    // browser/Android host insets, zero on desktop. Only top (header) and
    // bottom (composer) are consumed; left/right ride inside rail/list px.
    let safe = cx.safe_area();
    let (safe_top, safe_bottom) = (safe[0], safe[2]);
    let main_pane = match s.tab {
        RailTab::Chat => {
            if s.bot_create.open {
                bot_create::view(s, &kit, &theme)
            } else {
                chat::column(s, &kit, &theme, narrow, main_width, safe_top, safe_bottom)
            }
        }
        RailTab::Providers => providers::render(s, &kit, &theme),
        RailTab::Panels => sdui::render(s, &kit, &theme),
        RailTab::Usage => usage::render(s, &kit, &theme),
        RailTab::Plugins => plugins::render(s, &kit, &theme),
        RailTab::Settings => settings::render(s, &kit, &theme, narrow),
    };
    let main_pane = animated_pane(main_pane);
    // Show the OS Mica backdrop (main) through the root only in the light
    // theme. In the dark theme the root must stay opaque canvas (#202020):
    // a transparent root lets the light desktop/Mica backdrop wash the
    // whole window out, and the translucent sidebar fills and opaque
    // canvas panes above it cannot recover the dark surface.
    // Unactivated Mica (older Windows/headless) keeps the opaque canvas.
    let root_fill = if !theme.dark && cx.window_backdrop().is_active() {
        rune::Color::TRANSPARENT
    } else {
        theme.canvas
    };
    // Row-level freeze: shrink_by(0.0) (flex-shrink: 0) on both fixed
    // siblings. Deliberately NOT grow(0.0): upstream set_grow maps to
    // `flex: g 1 0`, i.e. basis 0 + shrink 1 — the opposite of a lock.
    // Their render roots also pin min_w=max_w=w (rail.rs/bot_list.rs).
    // Motion base (docs/14-motion-plan.md slice 1): one spring on the root,
    // inherited by the tree, so a fill/corner/shadow change eases instead of
    // cutting. Tokens live in mot.rs; no call site invents a timing.
    let mut root = row()
        .key("root")
        .w_full()
        .h_full()
        .fill(root_fill)
        .child(rail::render(s, &kit, &theme, narrow, win_w).shrink_by(0.0));
    // While the rail grip is held its width changes every frame; the root
    // layout spring would trail the pointer, so it drops for the drag and
    // returns on release (right-panel grip pattern, chat.rs).
    if !s.sidebar_resizing {
        root = root.motion(mot::root());
    }
    // Wide: the rail itself carries the bot stack (rail.rs), so no
    // separate bot-list column mounts. Narrow: no bot-list child either —
    // the 280pt list lives in the drawer overlay below (bot_drawer_open).
    root = root
        // The tab pane takes the room the two fixed siblings leave, and
        // `min_w(0.0)` lets it go below its content width. Every tab root
        // (plugins, providers, usage, settings, sdui, chat)
        // opens with `.w_full()`, i.e. width 100% of this row: without `grow`
        // that resolves against the whole window, so the pane runs off the
        // right edge by the rail width (56pt narrow / 80-480pt wide, user-dragged). Measured on `plugins-screen`:
        // box [336,0,1280,800] with `plugin-search-input` at x 1314 — outside
        // the 1280 pt window, untappable (--script: "not shown ... outside what
        // is drawn of the window").
        .child(main_pane.grow(1.0).min_w(0.0))
        // Pointer gaze feed (task-29): window-space pointer for
        // AppState::tick_live_avatars; live_only + request_poll so a move
        // costs no view commit. Cleared when the pointer leaves.
        .on_drop_file_handles(|s: &mut AppState, files, _tx| {
            s.attach_file_handles(files);
        })
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            s.pointer_window = Some((p.window_x, p.window_y));
            tx.live_only();
            tx.request_poll();
        })
        .on_hover_change(|s: &mut AppState, inside, tx| {
            if !inside {
                s.pointer_window = None;
            }
            tx.live_only();
            tx.request_poll();
        });
    if narrow && s.bot_drawer_open {
        root = root.child(bot_list::drawer_overlay(s, &kit, &theme, win_w, win_h));
    }
    // Narrow: the right panel has no side slot; the open panel renders as
    // a full-window drawer overlay (scrim tap or its close button ends it).
    if narrow && s.tab == RailTab::Chat && s.right_panel_open {
        root = root.child(chat::right_panel_drawer(s, &kit, &theme, win_w, win_h));
    }
    // Header model menu (model pill): provider-grouped picker anchored
    // under the pill. Wide Chat layouts only — the pill is hidden when
    // narrow, so its menu never mounts there.
    if s.header_model_menu_open && s.tab == RailTab::Chat && !narrow {
        root = root.child(chat::model_menu_overlay(
            s, &kit, &theme, win_w, win_h, safe_top, main_width,
        ));
    }
    // Bot-row context menu: anchored at the right-click point, clamped
    // inside the window; floats over the wide list and the narrow
    // drawer alike (scrim tap / Escape / picking the item closes it).
    if s.bot_context_menu.is_some() {
        root = root.child(bot_list::context_menu_overlay(s, &theme, win_w, win_h));
    }
    // Wide clear-confirm: the card's old home was the bot list, which now
    // renders only inside the narrow drawer. Wide layouts float it by the
    // rail so context-menu/palette entries stay visible and answerable.
    if !narrow && s.clear_confirm_bot.is_some() {
        root = root.child(bot_list::clear_confirm_overlay(
            s, &kit, &theme, win_w, win_h,
        ));
    }
    // Computer takeover toggle (Faz C §4.1): the one bottom-center
    // Devral/Ajana-geri-ver button, keyed, no modal. It floats over
    // the chat pane only while the selected bot's session is live;
    // the palette (below) still paints above it.
    if let Some(toggle) = computer_takeover_toggle(s, &theme, win_w, win_h) {
        root = root.child(toggle);
    }
    if s.palette_open {
        // Wave 2: the card drops in on `mot::popover()` from 96 % + -8 pt and leaves
        // on its 32 % shorter exit (`mot::pair`), instead of the default crossfade.
        // Task-8: the card hands focus back to the composer when it goes, whatever
        // closed it (Escape, Enter on an item, a row press, a second Ctrl+K) —
        // `El::focus_return` restores the keyed trigger as a modal/menu does, so
        // typing continues where the user was.
        root = root.child(
            command_palette::render(s, &kit, &theme, narrow, win_w)
                .transition(
                    Transition::scale(0.96)
                        .combined(Transition::offset(0.0, -8.0))
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::popover())),
                )
                .focus_return("composer-input"),
        );
    }
    root.on_key_preview(palette_shortcut)
}

/// Bottom-center overlay bar geometry (Faz C §4.1/§4.5): a 240×44
/// bar (188 pt takeover pill + 8 pt gap + 44 pt `✕` stop button)
/// centered horizontally, floating above the composer. Pure so the
/// placement is testable without a running view. On a window narrower
/// than the bar the width shrinks to the window instead of spilling
/// past the right edge: x centers the *shrunk* width, never negative.
pub(super) fn takeover_toggle_pos(win_w: f32, win_h: f32) -> (f32, f32, f32) {
    let w = 240.0_f32.min(win_w.max(0.0));
    (((win_w - w) / 2.0).max(0.0), (win_h - 84.0).max(0.0), w)
}

fn computer_action_error_banner(theme: &UiTheme, err: &str, w: f32) -> El {
    use crate::theme::{radius, ts};
    rune::el()
        .key("computer-takeover-error")
        .w(w)
        .px(10.0)
        .py(6.0)
        .radius(radius::CARD)
        .fill(theme.overlay)
        .border(1.0, theme.danger)
        .shadow(0.0, 8.0, theme.shadow_color())
        .child(
            rune::text(err.to_string())
                .font(ts::CAPTION)
                .color(theme.danger)
                .wrap(),
        )
}

/// The bottom-center floating bar (Faz C §4.1/§4.5): carries both the
/// keyed Devral/Ajana-geri-ver pill (or disabled state label while
/// starting/disconnected) and the paired `✕` stop button, present while
/// the selected bot's session is live, starting, or disconnected. When
/// the right panel's İş tab is closed, any action error (`409` or
/// network error) renders cleanly above the bar using design tokens.
fn computer_takeover_toggle(s: &AppState, theme: &UiTheme, win_w: f32, win_h: f32) -> Option<El> {
    use crate::computer_labels::button::takeover_label;
    use crate::theme::{hit, radius, ts, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};
    use rune::el;

    let bot_id = s.selected_bot.as_ref()?;
    if s.tab != RailTab::Chat {
        return None;
    }
    let panel_showing_card = s.right_panel_open && s.right_panel_tab == 1;
    // The live-frame overlay carries the same pill bottom-center of
    // the computer screen while the İş panel shows a fresh frame;
    // the window pill stands down then so exactly one Devral shows.
    if panel_showing_card
        && s.computer_frames.contains_key(bot_id)
        && !crate::computer_labels::frame_image_closed(
            s.computer_frame_state(bot_id),
            s.computer_frame_age_ms(bot_id),
        )
    {
        return None;
    }
    let bar_visible = s.computer_overlay_bar_visible(bot_id);
    let action_error = if !panel_showing_card {
        s.computer_action_error.get(bot_id).map(String::as_str)
    } else {
        None
    };
    if !bar_visible && action_error.is_none() {
        return None;
    }
    let (x, y, w) = takeover_toggle_pos(win_w, win_h);
    if !bar_visible {
        let err = action_error?;
        return Some(
            rune::col()
                .key("computer-takeover-wrap")
                .absolute(x, (y + 12.0).max(0.0))
                .w(w)
                .child(computer_action_error_banner(theme, err, w)),
        );
    }
    let session = s.computer_session(bot_id)?;
    // During Starting / Disconnected, Devral stays disabled with its
    // honest state label while the paired ✕ button remains enabled so
    // the user can cancel startup or reset a disconnected session.
    // While a takeover is in flight the pill shows the flight's own
    // direction and takes no press: a second click can never send a
    // second Take (the state seam refuses it too).
    let is_starting = session.state == kumo_proto::ComputerSessionState::Starting;
    let is_disconnected = session.state == kumo_proto::ComputerSessionState::Disconnected;
    let pending = s.computer_pending_takeover.get(bot_id).copied();
    let (label, takeover_disabled) = if is_starting || is_disconnected {
        (
            crate::computer_labels::session_state_label(session.state),
            true,
        )
    } else {
        let l = match pending {
            Some(action) => crate::computer_labels::pending_takeover_line(action),
            None => takeover_label(session.holder),
        };
        (l, pending.is_some())
    };
    let stopping = s.computer_stopping.contains(bot_id);
    let stop_w = hit::MD.min(w);
    let pill_w = (w - stop_w - 8.0).max(0.0);
    let takeover_bot_id = bot_id.clone();
    let stop_bot_id = bot_id.clone();
    let mut toggle = el()
        .key("computer-takeover-toggle")
        .w(pill_w)
        .h(hit::MD)
        .shrink_by(0.0)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .radius(radius::CARD)
        .fill(theme.overlay)
        .border(1.0, theme.separator)
        .shadow(0.0, 8.0, theme.shadow_color())
        .hover(theme.hover_fill)
        .hover_scale(1.03)
        .press_scale(0.97)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .transition(
            Transition::offset(0.0, 12.0)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::popover())),
        )
        .disabled(takeover_disabled)
        .center()
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring);
    if !takeover_disabled {
        toggle =
            toggle.on_press(move |st: &mut AppState| st.toggle_computer_takeover(&takeover_bot_id));
    }
    let pill = toggle.child(
        rune::text(label.to_string())
            .font(ts::LABEL)
            .color(theme.text),
    );
    let mut stop_btn = el()
        .key("computer-stop-toggle")
        .size(stop_w, hit::MD)
        .shrink_by(0.0)
        .role("button")
        .label("Bilgisayar oturumunu durdur")
        .help("Durdur (Esc)")
        .focusable(true)
        .radius(radius::CARD)
        .fill(theme.overlay)
        .border(1.0, theme.separator)
        .shadow(0.0, 8.0, theme.shadow_color())
        .hover(theme.hover_fill)
        .hover_scale(1.04)
        .press_scale(0.96)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .transition(
            Transition::offset(0.0, 12.0)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::popover())),
        )
        .disabled(stopping)
        .center()
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring);
    if !stopping {
        stop_btn =
            stop_btn.on_press(move |st: &mut AppState| st.stop_computer_session(&stop_bot_id));
    }
    let stop_btn = stop_btn.child(
        rune::text("✕".to_string())
            .font(ts::LABEL)
            .color(theme.text),
    );
    let wrap_y = if action_error.is_some() {
        (y - 36.0).max(0.0)
    } else {
        y
    };
    let mut col_wrap = rune::col()
        .key("computer-takeover-wrap")
        .absolute(x, wrap_y)
        .w(w)
        .gap(4.0);
    if let Some(err) = action_error {
        col_wrap = col_wrap.child(computer_action_error_banner(theme, err, w));
    }
    // The Esc hint rides under the bar too: Durdur's shortcut is only
    // discoverable where the session is actually being driven.
    Some(
        col_wrap
            .child(
                rune::row()
                    .w(w)
                    .gap(8.0)
                    .center_y()
                    .child(pill)
                    .child(stop_btn),
            )
            .child(
                el().key("computer-takeover-esc-hint").w(w).center().child(
                    rune::text(crate::computer_labels::button::STOP_ESC_HINT.to_string())
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
            ),
    )
}

/// Ctrl+K, Ctrl+/, Ctrl+1-9, Alt+Up/Down and Escape for the command
/// palette and bot switching. Wired twice on purpose:
/// `El::on_key_preview` on the root only runs while something inside the root has
/// focus (`element_key_preview`, crates/rune/src/runtime/input/focus/keys.rs:40),
/// and a fresh window has no focused control, so `AppSpec::on_key` — which gets
/// every key while nothing has focus — handles the shortcut too. Whichever runs
/// first consumes the key, so the palette never toggles twice.
pub(super) fn palette_shortcut(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('k') {
        s.palette_open = !s.palette_open;
        if s.palette_open {
            s.close_header_model_menu();
            s.bot_context_menu = None;
            s.palette_selected = 0;
            s.ensure_providers_loaded();
            // Task-8: the search field takes focus as the card mounts, so the
            // arrow keys and Enter reach `TextInput::on_key` without a click.
            // `focus_when_shown` waits through the open transition's commits
            // instead of depending on this one.
            tx.focus_when_shown("palette-input", false);
        }
        return true;
    }
    if ev.is_command('/') {
        // Shortcuts overview: open the palette on its shortcuts row (the
        // hint column then reads as the list). Same open path as Ctrl+K.
        s.close_header_model_menu();
        s.bot_context_menu = None;
        s.palette_query.clear();
        s.palette_edit.text.clear();
        s.palette_edit.anchor = 0;
        s.palette_edit.focus = 0;
        s.palette_open = true;
        s.palette_selected = s.palette_shortcuts_index();
        s.ensure_providers_loaded();
        tx.focus_when_shown("palette-input", false);
        return true;
    }
    if !s.palette_open {
        // Ctrl+1..9 -> that bot (bots vec order = bot-list order). While
        // the palette is open the digits stay text input instead.
        if let Key::Command(digit) = &ev.key {
            if let Some(id) = s.bot_id_for_digit(*digit) {
                s.select_bot(&id);
                return true;
            }
        }
        // Alt+Up/Down -> previous/next bot (wraps). The header model menu
        // keeps its own Alt chords while open (chat.rs: Alt+Left/Right
        // rail, Alt+Down effort), so those keys pass through there.
        if ev.mods.alt && !s.header_model_menu_open && matches!(ev.key, Key::Up | Key::Down) {
            if let Some(id) = s.adjacent_bot_id(ev.key == Key::Down) {
                s.select_bot(&id);
                return true;
            }
        }
    }
    if matches!(ev.key, Key::Escape) && s.bot_context_menu.is_some() {
        s.bot_context_menu = None;
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.header_model_menu_open {
        s.close_header_model_menu();
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.palette_open {
        s.palette_open = false;
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.tab == RailTab::Chat && !tx.text_focused() {
        // Durdur (Faz C §4.5): Esc stops the selected bot's computer
        // session — only here, where keys already mean "this window
        // has focus" (on_key_preview / AppSpec::on_key never fire for
        // another app's window), and only on the Chat tab (the guard
        // above): on Providers/Settings/etc. Esc keeps its own tab
        // meaning and never stops a session behind another screen.
        // Menus and the palette above keep their Esc priority; there
        // is no global shortcut.
        //
        // The text-focus guard is load-bearing (Rune dispatch,
        // crates/rune/src/runtime/input/focus/keys.rs `element_key_preview`
        // + el/focus.rs `on_key_preview`): the root preview runs
        // outermost-first for focused text fields too, *before* the
        // field's own handlers and text editing. Without the guard,
        // Esc inside the composer (or any search/settings field)
        // would stop the session instead of doing the field's job —
        // the preview consumes the key before the field ever sees it.
        if let Some(bot_id) = s.selected_bot.clone() {
            if s.computer_session_stoppable(&bot_id) {
                s.stop_computer_session(&bot_id);
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Key, KeyEvent, Runtime, Tx};

    #[test]
    fn takeover_toggle_is_bottom_center_on_a_normal_window() {
        let (x, y, w) = takeover_toggle_pos(1280.0, 800.0);
        assert_eq!(x, (1280.0 - 240.0) / 2.0, "horizontally centered");
        assert_eq!(y, 800.0 - 84.0, "bottom-anchored above the composer");
        assert_eq!(w, 240.0, "the full bar width on a normal window");
    }

    #[test]
    fn takeover_toggle_clamps_inside_tiny_windows() {
        let (x, y, w) = takeover_toggle_pos(120.0, 60.0);
        assert_eq!((x, y), (0.0, 0.0), "never negative off-window");
        assert_eq!(w, 120.0, "the bar shrinks to the window width");
        assert!(x + w <= 120.0, "no spill past the right edge");
        for win_w in [0.0, 80.0, 187.0, 188.0, 239.0, 240.0, 241.0] {
            let (x, _, w) = takeover_toggle_pos(win_w, 800.0);
            assert!(x >= 0.0 && x + w <= win_w.max(0.0), "win {win_w}: {x}+{w}");
        }
    }

    /// Contract-shaped session for the Esc tests (same JSON-through
    /// fixture as state/computer.rs, so a C2 field addition cannot
    /// break it). No bot profile is needed: the stop gate reads the
    /// session map and the selection only.
    fn dto(bot_id: &str, state: &str, holder: &str) -> kumo_proto::ComputerSessionDto {
        serde_json::from_value(serde_json::json!({
            "bot_id": bot_id,
            "server_id": "computer-aabbccdd",
            "state": state,
            "state_since": "2026-12-13T10:00:00Z",
            "mode": "computer",
            "driver": { "available": true, "identity_verified": true },
            "target": null,
            "targets": [],
            "holder": holder,
            "holder_since": null,
            "parked_calls": 0,
            "needs_fresh_read": false,
            "paused_turn_id": null,
            "frame": null,
            "liveness_age_ms": null,
            "last_action": null,
            "session_label": "kumo",
        }))
        .expect("contract-shaped session DTO parses")
    }

    fn stoppable_state() -> AppState {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        s.apply_computer_session(dto("bot-1", "bot_driving", "bot"));
        assert!(s.computer_session_stoppable("bot-1"));
        s
    }

    fn esc(s: &mut AppState) -> bool {
        let mut tx = Tx::default();
        palette_shortcut(s, &KeyEvent::from(Key::Escape), &mut tx)
    }

    #[test]
    fn esc_stops_the_session_when_no_surface_is_open() {
        let mut s = stoppable_state();
        assert!(esc(&mut s), "the stop consumes the key");
        assert!(
            s.computer_stopping.contains("bot-1"),
            "stop_computer_session fired (stopping marked)"
        );
    }

    #[test]
    fn esc_off_the_chat_tab_never_stops_the_session() {
        let mut s = stoppable_state();
        s.tab = RailTab::Providers;
        assert!(!esc(&mut s), "Esc belongs to the Providers tab there");
        assert!(
            !s.computer_stopping.contains("bot-1"),
            "no stop fired off the Chat tab"
        );
    }

    #[test]
    fn esc_closes_open_surfaces_instead_of_stopping() {
        // Context menu open: Esc closes it; the session keeps running.
        let mut s = stoppable_state();
        s.bot_context_menu = Some(crate::state::BotContextMenu {
            bot_id: "bot-1".to_string(),
            x: 10.0,
            y: 10.0,
        });
        assert!(esc(&mut s));
        assert!(s.bot_context_menu.is_none(), "the menu took the Esc");
        assert!(!s.computer_stopping.contains("bot-1"), "no stop fired");

        // Header model menu open: same priority.
        let mut s = stoppable_state();
        s.header_model_menu_open = true;
        assert!(esc(&mut s));
        assert!(!s.header_model_menu_open, "the header menu took the Esc");
        assert!(!s.computer_stopping.contains("bot-1"), "no stop fired");

        // Palette open: same priority.
        let mut s = stoppable_state();
        s.palette_open = true;
        assert!(esc(&mut s));
        assert!(!s.palette_open, "the palette took the Esc");
        assert!(!s.computer_stopping.contains("bot-1"), "no stop fired");
    }

    /// The toggle on its own: the view tree the Runtime lays out is
    /// exactly the toggle fn, so the test counts what a user gets —
    /// one keyed pill, whose press really toggles, once.
    fn toggle_only_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let (win_w, win_h) = cx.window_size();
        computer_takeover_toggle(s, &theme, win_w, win_h).unwrap_or_else(rune::el)
    }

    #[test]
    fn takeover_toggle_is_a_single_keyed_button_that_toggles_once() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut state = stoppable_state();
        state.cmd_tx = Some(tx);
        let mut rt = Runtime::new(
            state,
            toggle_only_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        let toggles: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-takeover-toggle"))
            .collect();
        assert_eq!(toggles.len(), 1, "exactly one toggle in the tree");
        assert_eq!(toggles[0].label.as_deref(), Some("Devral"));
        let rect = toggles[0].rect;
        let centre = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        let click = |rt: &mut Runtime<AppState>| {
            rt.pointer_move(centre.0, centre.1);
            rt.pointer_down(centre.0, centre.1);
            rt.pointer_up(centre.0, centre.1);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt);
        assert_eq!(
            rt.state.computer_pending_takeover.get("bot-1"),
            Some(&kumo_proto::ComputerTakeoverAction::Take),
            "the press toggled"
        );
        // In flight the pill shows the flight and refuses the press.
        let flying: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-takeover-toggle"))
            .collect();
        assert_eq!(flying.len(), 1, "still one toggle while pending");
        assert_eq!(flying[0].label.as_deref(), Some("Devralınıyor…"));
        click(&mut rt);
        let mut takeovers = 0;
        while let Ok(cmd) = rx.try_recv() {
            if matches!(cmd, crate::state::UiCommand::ComputerTakeover { .. }) {
                takeovers += 1;
            }
        }
        assert_eq!(takeovers, 1, "the pending press sent no second Take");
    }

    #[test]
    fn stop_toggle_renders_beside_takeover_and_stops_once() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut state = stoppable_state();
        state.cmd_tx = Some(tx);
        let mut rt = Runtime::new(
            state,
            toggle_only_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        let toggles: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-takeover-toggle"))
            .collect();
        let stops: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-stop-toggle"))
            .collect();
        assert_eq!(toggles.len(), 1, "takeover pill renders");
        assert_eq!(stops.len(), 1, "exactly one stop toggle in the tree");
        assert_eq!(
            stops[0].label.as_deref(),
            Some("Bilgisayar oturumunu durdur")
        );
        assert!(
            stops[0].rect[0] >= toggles[0].rect[0] + toggles[0].rect[2],
            "stop button sits beside the takeover pill"
        );
        let rect = stops[0].rect;
        let centre = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        let click = |rt: &mut Runtime<AppState>| {
            rt.pointer_move(centre.0, centre.1);
            rt.pointer_down(centre.0, centre.1);
            rt.pointer_up(centre.0, centre.1);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt);
        assert!(
            rt.state.computer_stopping.contains("bot-1"),
            "stopping marked after stop press"
        );
        let mut stops_sent = 0;
        while let Ok(cmd) = rx.try_recv() {
            if let crate::state::UiCommand::StopComputerSession { bot_id, .. } = cmd {
                assert_eq!(bot_id, "bot-1");
                stops_sent += 1;
            }
        }
        assert_eq!(stops_sent, 1, "first click sends one StopComputerSession");
        click(&mut rt);
        let mut second_stops = 0;
        while let Ok(cmd) = rx.try_recv() {
            if matches!(cmd, crate::state::UiCommand::StopComputerSession { .. }) {
                second_stops += 1;
            }
        }
        assert_eq!(
            second_stops, 0,
            "while stopping, a second click refuses to send another stop"
        );
    }

    #[test]
    fn background_loading_never_disables_stop_or_blocks_esc() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut state = stoppable_state();
        state.cmd_tx = Some(tx);
        state.computer_loading.insert("bot-1".to_string());
        let mut rt = Runtime::new(
            state,
            toggle_only_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        let stops: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-stop-toggle"))
            .collect();
        assert_eq!(stops.len(), 1);
        let rect = stops[0].rect;
        let centre = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_move(centre.0, centre.1);
        rt.pointer_down(centre.0, centre.1);
        rt.pointer_up(centre.0, centre.1);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.computer_stopping.contains("bot-1"),
            "2s GET poll loading must not disable the ✕ stop button"
        );

        let mut esc_state = stoppable_state();
        esc_state.computer_loading.insert("bot-1".to_string());
        assert!(esc(&mut esc_state), "Esc must still stop while GET loading");
        assert!(esc_state.computer_stopping.contains("bot-1"));

        let mut stops_sent = 0;
        while let Ok(cmd) = rx.try_recv() {
            if matches!(cmd, crate::state::UiCommand::StopComputerSession { .. }) {
                stops_sent += 1;
            }
        }
        assert_eq!(stops_sent, 1);
    }

    #[test]
    fn disconnected_session_shows_disabled_pill_and_enabled_stop() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut state = AppState::new();
        state.cmd_tx = Some(tx);
        state.selected_bot = Some("bot-1".to_string());
        state.apply_computer_session(dto("bot-1", "disconnected", "bot"));
        let mut rt = Runtime::new(
            state,
            toggle_only_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        let toggles: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-takeover-toggle"))
            .collect();
        let stops: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-stop-toggle"))
            .collect();
        assert_eq!(toggles.len(), 1);
        assert_eq!(toggles[0].label.as_deref(), Some("Bağlantı koptu"));
        let pill_rect = toggles[0].rect;
        let pill_centre = (
            pill_rect[0] + pill_rect[2] / 2.0,
            pill_rect[1] + pill_rect[3] / 2.0,
        );
        rt.pointer_move(pill_centre.0, pill_centre.1);
        rt.pointer_down(pill_centre.0, pill_centre.1);
        rt.pointer_up(pill_centre.0, pill_centre.1);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.computer_pending_takeover.is_empty(),
            "disconnected pill must ignore clicks"
        );

        assert_eq!(stops.len(), 1);
        let stop_rect = stops[0].rect;
        let stop_centre = (
            stop_rect[0] + stop_rect[2] / 2.0,
            stop_rect[1] + stop_rect[3] / 2.0,
        );
        rt.pointer_move(stop_centre.0, stop_centre.1);
        rt.pointer_down(stop_centre.0, stop_centre.1);
        rt.pointer_up(stop_centre.0, stop_centre.1);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.computer_stopping.contains("bot-1"),
            "disconnected stop button remains clickable"
        );
        let (mut takeovers, mut stops_sent) = (0, 0);
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                crate::state::UiCommand::ComputerTakeover { .. } => takeovers += 1,
                crate::state::UiCommand::StopComputerSession { .. } => stops_sent += 1,
                _ => {}
            }
        }
        assert_eq!(takeovers, 0);
        assert_eq!(stops_sent, 1);
    }

    #[test]
    fn action_error_renders_on_bottom_bar_only_when_right_panel_closed() {
        let mut state = stoppable_state();
        state
            .computer_action_error
            .insert("bot-1".to_string(), "Sürücü bulunamadı".to_string());
        let mut rt = Runtime::new(
            state,
            toggle_only_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        let errs: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-takeover-error"))
            .collect();
        assert_eq!(
            errs.len(),
            1,
            "error banner renders when İş panel is closed"
        );
        assert!(
            errs[0].rect[2] <= 240.0 + 0.5,
            "error banner keeps explicit bounded width"
        );

        // When İş tab is open, computer_card shows the error so the bottom bar hides its duplicate.
        let mut open_state = stoppable_state();
        open_state
            .computer_action_error
            .insert("bot-1".to_string(), "Sürücü bulunamadı".to_string());
        open_state.right_panel_open = true;
        open_state.right_panel_tab = 1;
        let mut rt_open = Runtime::new(
            open_state,
            toggle_only_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt_open.frame(1.0 / 60.0);
        let errs_open: Vec<_> = rt_open
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("computer-takeover-error") && !e.exiting)
            .collect();
        assert!(errs_open.is_empty());
    }
}
