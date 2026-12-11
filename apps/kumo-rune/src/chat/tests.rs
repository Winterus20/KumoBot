//! Pointer-level tests for the panel grip. The width is dragged, clamped and
//! reset through the same handlers a real pointer runs, not by writing
//! `AppState` directly: Rune's `Runtime` (the harness the kit's own drag
//! tests use) turns pointer moves into frames and `elements()` hands back the
//! keyed rects the test aims at.

use super::*;
use super::timeline::{mono_preview, tool_group_accessible, tool_group_label, tool_status_word};
use rune::{Cx, ElementInfo, Env, Runtime};

/// The real chat column laid out on its own. Deliberately not the app's
/// `view`: that one writes the process-global reduced-motion note
/// (`AppState::note_reduced_motion`, lib.rs), and one test should not bend
/// another test's globals through the shell it is not testing.
fn chat_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let (win_w, _win_h) = cx.window_size();
    let narrow = win_w < 600.0;
    let main_width = (win_w - 56.0 - if narrow { 0.0 } else { 280.0 }).max(0.0);
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit = Arc::new(theme.kit());
    let safe = cx.safe_area();
    column(s, &kit, &theme, narrow, main_width, safe[0], safe[2])
}

fn runtime() -> Runtime<AppState> {
    let mut rt = Runtime::new(AppState::new(), chat_view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt
}

fn find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element with key {key}"))
}

fn centre(e: &ElementInfo) -> (f32, f32) {
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

fn tick(rt: &mut Runtime<AppState>) {
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(rt);
}

/// Six intermediate moves, so every Move lands on its own frame as it does live.
fn drag(rt: &mut Runtime<AppState>, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    tick(rt);
    for k in 1..=6 {
        let f = k as f32 / 6.0;
        rt.pointer_move(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
        tick(rt);
    }
    rt.pointer_up(x1, y1);
    tick(rt);
}

/// Open the side-slot panel through the header toggle and let its 0.34 s
/// spring land, so the grip sits where a user would grab it.
fn open_panel(rt: &mut Runtime<AppState>) {
    let toggle = find(rt, "panel-toggle");
    click(rt, centre(&toggle));
    for _ in 0..30 {
        tick(rt);
    }
    find(rt, "right-panel");
}

fn panel_rect(rt: &Runtime<AppState>) -> [f32; 4] {
    find(rt, "right-panel").rect
}

fn grip_centre(rt: &Runtime<AppState>) -> (f32, f32) {
    centre(&find(rt, "right-panel-resize"))
}

fn state_width(rt: &mut Runtime<AppState>) -> f32 {
    let mut width = 0.0;
    rt.update(|s: &mut AppState, _tx| width = s.right_panel_width);
    width
}

#[test]
fn panel_width_clamps_to_the_limits_and_the_chat_minimum() {
    assert_eq!(clamp_panel_width(RIGHT_PANEL_WIDTH, 1280.0), 344.0);
    assert_eq!(clamp_panel_width(10.0, 1280.0), PANEL_MIN_W);
    assert_eq!(clamp_panel_width(900.0, 1280.0), PANEL_MAX_W);
    // 800 pt of pane: 440 pt left over once the chat keeps its 360 pt.
    assert_eq!(clamp_panel_width(900.0, 800.0), 440.0);
    // A pane too narrow for anything else still yields the panel's minimum.
    assert_eq!(clamp_panel_width(900.0, 500.0), PANEL_MIN_W);
    assert_eq!(clamp_panel_width(f32::NAN, 1280.0), RIGHT_PANEL_WIDTH);
}

#[test]
fn the_grip_sits_on_the_panel_edge_at_the_full_height() {
    let mut rt = runtime();
    open_panel(&mut rt);
    let panel = panel_rect(&rt);
    let grip = find(&rt, "right-panel-resize");
    assert_eq!(grip.rect[0], panel[0], "grip hugs the panel's left edge");
    assert_eq!(grip.rect[1], panel[1], "grip starts at the panel's top");
    assert_eq!(grip.rect[2], PANEL_GRIP_W, "grip keeps its 8 pt width");
    assert_eq!(grip.rect[3], panel[3], "grip runs the panel's full height");
    assert_eq!(grip.role, "separator");
    assert!(grip.focusable, "the width is reachable from the keyboard");
}

#[test]
fn dragging_the_grip_widens_the_panel() {
    let mut rt = runtime();
    open_panel(&mut rt);
    assert!((panel_rect(&rt)[2] - RIGHT_PANEL_WIDTH).abs() < 0.5);
    let chat_before = find(&rt, "chat-main").rect[2];
    let (x, y) = grip_centre(&rt);
    drag(&mut rt, (x, y), (x - 100.0, y));
    assert_eq!(state_width(&mut rt), RIGHT_PANEL_WIDTH + 100.0);
    // The panel itself took the width in the same frame (no spring lag:
    // `animate_layout` is off while the grip is held).
    assert!((panel_rect(&rt)[2] - (RIGHT_PANEL_WIDTH + 100.0)).abs() < 0.5);
    // And the chat column gave up exactly that much: it is the flex sibling.
    let chat_after = find(&rt, "chat-main").rect[2];
    assert!(
        (chat_before - chat_after - 100.0).abs() < 1.0,
        "chat column should shrink by the 100 pt the panel took: {chat_before} -> {chat_after}"
    );
}

#[test]
fn dragging_past_the_limits_stops_at_them() {
    let mut rt = runtime();
    open_panel(&mut rt);
    let (x, y) = grip_centre(&rt);
    // Far to the right: narrower than the panel may get.
    drag(&mut rt, (x, y), (x + 400.0, y));
    assert_eq!(state_width(&mut rt), PANEL_MIN_W);
    // Far to the left: wider than it may get (560 pt, not the room's 584).
    let (x, y) = grip_centre(&rt);
    drag(&mut rt, (x, y), (x - 900.0, y));
    assert_eq!(state_width(&mut rt), PANEL_MAX_W);
    assert!((panel_rect(&rt)[2] - PANEL_MAX_W).abs() < 0.5);
}

/// Sections inside the panel were measured for the 344 pt panel; a
/// widened one must hand the extra width to them, not leave it empty.
#[test]
fn wide_panel_sections_fill_the_extra_width() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.right_panel_open = true;
        s.right_panel_width = PANEL_MAX_W;
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    let panel = panel_rect(&rt);
    assert!((panel[2] - PANEL_MAX_W).abs() < 0.5);
    // Content width after the panel's 14 pt padding; the two body cards
    // share their w_full row minus the 6 pt gap.
    let expected_card = (PANEL_MAX_W - 28.0 - 6.0) / 2.0;
    let card = find(&rt, "appearance-body-Otomatik");
    assert!(
        (card.rect[2] - expected_card).abs() < 1.0,
        "body card should fill half the row: {} vs {expected_card}",
        card.rect[2]
    );
    // The mood column takes the room left of the fixed 132 pt preview
    // tile (the row's 20 pt gap included), and the pill stretches with it.
    let expected_mood = PANEL_MAX_W - 28.0 - 132.0 - 20.0;
    let mood = find(&rt, "appearance-mood");
    assert!(
        (mood.rect[2] - expected_mood).abs() < 1.0,
        "mood pill should fill the row: {} vs {expected_mood}",
        mood.rect[2]
    );
}

#[test]
fn double_click_restores_the_default_width() {
    let mut rt = runtime();
    open_panel(&mut rt);
    let (x, y) = grip_centre(&rt);
    drag(&mut rt, (x, y), (x - 80.0, y));
    assert_eq!(state_width(&mut rt), RIGHT_PANEL_WIDTH + 80.0);
    // Two presses in the same frame at the same point are one double click.
    let (x, y) = grip_centre(&rt);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(&mut rt);
    assert_eq!(state_width(&mut rt), RIGHT_PANEL_WIDTH);
}

/// Narrow right-panel drawer on its own (412 pt phone width): the
/// drawer fn is the unit under test, so no root-view globals bend.
fn right_drawer_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let (win_w, win_h) = cx.window_size();
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit = Arc::new(theme.kit());
    right_panel_drawer(s, &kit, &theme, win_w, win_h)
}

fn bot_drawer_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let (win_w, win_h) = cx.window_size();
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit = Arc::new(theme.kit());
    crate::bot_list::drawer_overlay(s, &kit, &theme, win_w, win_h)
}

#[test]
fn narrow_right_drawer_panel_tap_keeps_open_scrim_tap_closes() {
    let mut rt = Runtime::new(AppState::new(), right_drawer_view, (412.0, 800.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.right_panel_open = true;
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    let panel = find(&rt, "right-panel");
    // Inside the panel's own padding: no interactive child lives
    // there, so the tap used to fall through to the full-window
    // scrim and dismiss the drawer mid-use.
    click(&mut rt, (panel.rect[0] + 3.0, panel.rect[1] + 3.0));
    let mut open = false;
    rt.update(|s: &mut AppState, _tx| open = s.right_panel_open);
    assert!(open, "tap inside the panel must not close it");

    // The uncovered strip on the left is the scrim: tap closes.
    click(&mut rt, (16.0, 400.0));
    rt.update(|s: &mut AppState, _tx| open = s.right_panel_open);
    assert!(!open, "tap on the scrim strip closes the drawer");
}

#[test]
fn narrow_bot_drawer_panel_tap_keeps_open_scrim_tap_closes() {
    let mut rt = Runtime::new(AppState::new(), bot_drawer_view, (412.0, 800.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.bot_drawer_open = true;
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    let panel = find(&rt, "bot-drawer-panel");
    click(&mut rt, (panel.rect[0] + 3.0, panel.rect[1] + 3.0));
    let mut open = false;
    rt.update(|s: &mut AppState, _tx| open = s.bot_drawer_open);
    assert!(open, "tap inside the panel must not close it");

    click(&mut rt, (412.0 - 16.0, 400.0));
    rt.update(|s: &mut AppState, _tx| open = s.bot_drawer_open);
    assert!(!open, "tap on the scrim strip closes the drawer");
}

fn exists(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn tool_status_and_group_words() {
    assert_eq!(tool_status_word(true, true), "hata");
    assert_eq!(tool_status_word(false, true), "tamam");
    assert_eq!(tool_status_word(false, false), "çalışıyor");
    assert_eq!(
        tool_group_label(Some(12), 3, false, 0, false),
        "▸ 12 sn çalıştı · 3 araç çağrısı"
    );
    assert_eq!(
        tool_group_label(Some(12), 3, false, 0, true),
        "▾ 12 sn çalıştı · 3 araç çağrısı"
    );
    assert_eq!(
        tool_group_label(None, 2, true, 0, false),
        "▸ çalışıyor · 2 araç çağrısı"
    );
    assert_eq!(
        tool_group_label(Some(9), 2, false, 1, false),
        "▸ 9 sn çalıştı · 2 araç çağrısı · 1 hata"
    );
    assert_eq!(
        tool_group_accessible(Some(12), 3, false, 0),
        "12 sn çalıştı, 3 araç çağrısı"
    );
    assert_eq!(mono_preview("kısa"), "kısa");
    let long = "a".repeat(401);
    let preview = mono_preview(&long);
    assert_eq!(preview.chars().count(), 401);
    assert!(preview.ends_with('…'));
}

/// The demo turn m2 carries one finished shell call (target = the
/// command, output = its result). Collapsed, the timeline shows only
/// the group header; opening it reveals the one-line row with the
/// labelled argument and result sections.
#[test]
fn tool_group_opens_to_rows_with_args_and_result() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| s.load_demo());
    for _ in 0..60 {
        tick(&mut rt);
    }
    // Virtual-row roots surface under their strategy key (worked:m2),
    // not under the row element's own key.
    let head = find(&rt, "worked:m2");
    assert!(!exists(&rt, "tool-row-m2-0"), "group starts collapsed");
    click(&mut rt, centre(&head));
    find(&rt, "tool-row-m2-0");
    find(&rt, "tool-args-m2-0");
    find(&rt, "tool-result-m2-0");
    assert!(!exists(&rt, "tool-waiting-m2-0"));
}

/// A call still running has no result: the opened row shows the
/// waiting placeholder and no result box.
#[test]
fn running_tool_row_shows_waiting_placeholder() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        let t = &mut s.messages[1].tools[0];
        t.done = false;
        t.output.clear();
    });
    for _ in 0..60 {
        tick(&mut rt);
    }
    // Virtual-row roots surface under their strategy key (worked:m2),
    // not under the row element's own key.
    let head = find(&rt, "worked:m2");
    click(&mut rt, centre(&head));
    find(&rt, "tool-waiting-m2-0");
    assert!(!exists(&rt, "tool-result-m2-0"));
}
