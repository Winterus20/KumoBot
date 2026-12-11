use super::*;
use crate::{bot_create, bot_list, chat, command_palette, mot, plugins, providers, rail, sdui, settings};

fn placeholder_tab(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    col()
        .key("tab-placeholder")
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .fill(theme.canvas)
        .child(crate::empty_state::hero(
            &format!("{} ekranı", s.tab.label()),
            "Bu ekran Faz 3 diliminde açılacak.",
            theme,
            // No global reduced-motion preference exists yet; the avatar
            // path owns the only reduced flag (LiveAvatar::reduced_motion,
            // default false). Hero falls back to a plain column when set.
            false,
        ))
        .child(
            Button::new("Sohbete dön")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| st.tab = RailTab::Chat)
                .build(kit),
        )
}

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
        Transition::opacity().springs(SpringPair::new(mot::morph_in(), mot::handover())),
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
    // doc example, runtime/cx/window.rs) the 280pt bot-list lock would leave
    // the pane only 76pt at 412pt, so the row drops the list and chat gets
    // win_w-56pt. `window_size()` is read-tracked: resizing across the
    // breakpoint rebuilds this view on the next commit. Pinned rev cb9bbfa
    // ships it (see chat.rs) — the old hard-coded 1280-derived width is gone.
    let (win_w, win_h) = cx.window_size();
    let narrow = win_w < 600.0;
    let main_width = (win_w - 56.0 - if narrow { 0.0 } else { 280.0 }).max(0.0);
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
        _ => placeholder_tab(s, &kit, &theme),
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
        .motion(mot::root())
        .fill(root_fill)
        .child(rail::render(s, &theme, narrow).shrink_by(0.0));
    // Narrow: no bot-list child (280pt lock); rail stays (56pt icons only).
    if !narrow {
        root = root.child(bot_list::render(s, &kit, &theme).shrink_by(0.0));
    }
    root = root
        // The tab pane takes the room the two fixed siblings leave, and
        // `min_w(0.0)` lets it go below its content width. Every tab root
        // (plugins, providers, usage, settings, sdui, chat)
        // opens with `.w_full()`, i.e. width 100% of this row: without `grow`
        // that resolves against the whole window, so the pane runs off the
        // right edge by rail + bot list (336 pt). Measured on `plugins-screen`:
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
    if s.palette_open {
        // Slice 3+4: the card grows in on the OPEN spring from 96 % and leaves on its
        // 32 % shorter exit (`mot::pair`), instead of the default crossfade.
        // Task-8: the card hands focus back to the composer when it goes, whatever
        // closed it (Escape, Enter on an item, a row press, a second Ctrl+K) —
        // `El::focus_return` restores the keyed trigger as a modal/menu does, so
        // typing continues where the user was.
        root = root.child(
            command_palette::render(s, &kit, &theme, narrow, win_w)
                .transition(
                    Transition::scale(0.96)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::open())),
                )
                .focus_return("composer-input"),
        );
    }
    root.on_key_preview(palette_shortcut)
}

/// Ctrl+K and Escape for the command palette. Wired twice on purpose:
/// `El::on_key_preview` on the root only runs while something inside the root has
/// focus (`element_key_preview`, crates/rune/src/runtime/input/focus/keys.rs:40),
/// and a fresh window has no focused control, so `AppSpec::on_key` — which gets
/// every key while nothing has focus — handles the shortcut too. Whichever runs
/// first consumes the key, so the palette never toggles twice.
pub(super) fn palette_shortcut(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('k') {
        s.palette_open = !s.palette_open;
        if s.palette_open {
            s.header_model_menu_open = false;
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
    false
}
