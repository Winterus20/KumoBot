//! Pointer-level tests for the panel grip. The width is dragged, clamped and
//! reset through the same handlers a real pointer runs, not by writing
//! `AppState` directly: Rune's `Runtime` (the harness the kit's own drag
//! tests use) turns pointer moves into frames and `elements()` hands back the
//! keyed rects the test aims at.

use super::*;
use super::timeline::{
    mono_preview, synthetic_status_text, synthetic_summary, thinking_accessible, thinking_label,
    tool_display_name, tool_display_name_for, tool_status_word, worked_summary_label,
};
use crate::state::{MsgSegment, ToolLine};
use rune::{Cx, ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

/// The real chat column laid out on its own. Deliberately not the app's
/// `view`: that one writes the process-global reduced-motion note
/// (`AppState::note_reduced_motion`, lib.rs), and one test should not bend
/// another test's globals through the shell it is not testing.
fn chat_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let (win_w, _win_h) = cx.window_size();
    let narrow = win_w < 600.0;
    let main_width = (win_w - if narrow { 56.0 } else { crate::rail::sidebar_width(s, win_w) }).max(0.0);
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
fn panel_header_identity_gear_and_close() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| s.load_demo());
    tick(&mut rt);
    open_panel(&mut rt);
    // Identity block + header buttons mount (screenshots layout).
    find(&rt, "right-panel-identity");
    find(&rt, "right-panel-bot-name");
    find(&rt, "right-panel-gear");
    // Gear jumps back to the Bot tab from the work tab.
    let work_tab = centre(&find(&rt, "rptab-1"));
    click(&mut rt, work_tab);
    assert_eq!(rt.state.right_panel_tab, 1);
    let gear = centre(&find(&rt, "right-panel-gear"));
    click(&mut rt, gear);
    assert_eq!(rt.state.right_panel_tab, 0, "gear returns to bot settings");
    // Close unmounts the panel.
    let close = centre(&find(&rt, "right-panel-close"));
    click(&mut rt, close);
    // The panel leaves on its 0.34s exit transition; let it land.
    for _ in 0..40 {
        tick(&mut rt);
    }
    assert!(
        !rt.elements().iter().any(|e| e.key.as_deref() == Some("right-panel")),
        "close hides the panel"
    );
}

#[test]
fn try_asking_prompt_fills_the_composer() {
    let mut rt = runtime();
    open_panel(&mut rt);
    let work_tab = centre(&find(&rt, "rptab-1"));
    click(&mut rt, work_tab);
    for _ in 0..5 {
        tick(&mut rt);
    }
    // Real sections mount above the activity feed.
    find(&rt, "panel-conversation");
    find(&rt, "panel-computer");
    let prompt = centre(&find(&rt, "right-panel-prompt-0"));
    click(&mut rt, prompt);
    assert_eq!(rt.state.draft.text, "Son yaptığın işi özetle", "prompt prefills the composer draft");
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
fn tool_status_thinking_and_worked_words() {
    assert_eq!(tool_status_word(true, true), "hata");
    assert_eq!(tool_status_word(false, true), "tamam");
    assert_eq!(tool_status_word(false, false), "çalışıyor");
    assert_eq!(
        thinking_label(3, false, 0, false),
        "▸ Çalıştı · 3 araç"
    );
    assert_eq!(
        thinking_label(3, false, 0, true),
        "▾ Çalıştı · 3 araç"
    );
    assert_eq!(thinking_label(0, false, 0, false), "▸ Çalıştı");
    assert_eq!(
        thinking_label(2, true, 1, false),
        "▸ Çalışıyor · 2 araç · 1 hata"
    );
    assert_eq!(thinking_accessible(3, false, 0), "Çalıştı, 3 araç çağrısı");
    assert_eq!(thinking_accessible(0, true, 0), "Çalışıyor");
    assert_eq!(worked_summary_label(Some(12), false), "12 sn çalıştı");
    assert_eq!(worked_summary_label(Some(12), true), "çalışıyor");
    assert_eq!(worked_summary_label(None, false), "çalıştı");
    assert_eq!(tool_display_name("read"), "read");
    assert_eq!(tool_display_name("call_01a2669"), "Araç çağrısı");
    assert_eq!(tool_display_name("thought"), "Düşünme");
    assert_eq!(mono_preview("kısa"), "kısa");
    let long = "a".repeat(401);
    let preview = mono_preview(&long);
    assert_eq!(preview.chars().count(), 401);
    assert!(preview.ends_with('…'));
    // Synthetic runtime placeholders clean to their summary words; real
    // payloads (plain text, ordinary JSON, a summary without a state
    // suffix) are never mistaken for them.
    assert_eq!(
        synthetic_summary("{\"summary\":\"webfetch [in_progress]\"}"),
        Some("webfetch".to_string())
    );
    assert_eq!(
        synthetic_summary("{\"summary\":\"read [pending]\"}"),
        Some("read".to_string())
    );
    assert_eq!(
        synthetic_summary("{\"summary\":\"read [completed]\"}"),
        Some("read".to_string())
    );
    assert_eq!(synthetic_summary("{\"path\":\"x\"}"), None);
    assert_eq!(synthetic_summary("cargo test"), None);
    assert_eq!(synthetic_summary("{\"summary\":\"sıradan özet\"}"), None);
    // Plain-text placeholders (the shape runtimes actually emit in the
    // output field) clean the same way; a real multi-word sentence that
    // merely ends with a bracketed state is not a placeholder.
    assert_eq!(
        synthetic_status_text("edit [pending]"),
        Some("edit".to_string())
    );
    assert_eq!(
        synthetic_status_text("call_01a266964c [completed]"),
        Some("call_01a266964c".to_string())
    );
    assert_eq!(
        synthetic_status_text("webfetch [in_progress]"),
        Some("webfetch".to_string())
    );
    assert_eq!(
        synthetic_status_text("  edit [failed]  "),
        Some("edit".to_string())
    );
    assert_eq!(synthetic_status_text("görev tamamlandı [completed]"), None);
    assert_eq!(synthetic_status_text("tamamdır."), None);
    // A call_... row is named by the cleaned real tool name when there is
    // one, and by the generic label otherwise; the id never shows.
    assert_eq!(
        tool_display_name_for(&ToolLine {
            name: "call_01a266964c".to_string(),
            target: "webfetch [pending]".to_string(),
            output: String::new(),
            is_error: false,
            done: false,
        }),
        "webfetch"
    );
    assert_eq!(
        tool_display_name_for(&ToolLine {
            name: "call_01a266964c".to_string(),
            target: String::new(),
            output: "call_01a266964c [completed]".to_string(),
            is_error: false,
            done: true,
        }),
        "Araç çağrısı"
    );
}

/// The demo turn m2 carries one finished shell call (target = the
/// command, output = its result) inside its thinking block. Collapsed,
/// the timeline shows the worked duration line and the thinking header
/// only; opening the block reveals the reasoning text and the one-line
/// tool row with its labelled argument and result sections.
#[test]
fn thinking_block_opens_to_rows_with_args_and_result() {
    // Taller window than the shared 800 pt harness: with the answer card
    // (visual refresh 2026-12-11) the expanded block plus stick-to-bottom
    // scroll can push this header above the fold, and the press-aiming
    // below needs the header on screen.
    let mut rt = Runtime::new(AppState::new(), chat_view, (1280.0, 1200.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| s.load_demo());
    for _ in 0..60 {
        tick(&mut rt);
    }
    // The worked row is only the duration line (virtual-row roots surface
    // under their strategy key, worked:m2). The demo call sits inside the
    // thinking block: while the block is closed its tool rows are hidden.
    find(&rt, "worked:m2");
    assert!(
        !exists(&rt, "tool-row-m2-0"),
        "closed thinking block must hide its tool rows"
    );
    let head = find(&rt, "thinking-m2-0");
    click(&mut rt, centre(&head));
    for _ in 0..60 {
        tick(&mut rt);
    }
    find(&rt, "thinking-text-m2-0");
    find(&rt, "tool-row-m2-0");
    find(&rt, "tool-args-m2-0");
    find(&rt, "tool-result-m2-0");
    assert!(!exists(&rt, "tool-waiting-m2-0"));
    // Closing the block again hides the tool rows once more. Let the
    // scroll settle before aiming, and re-aim from a fresh frame if the
    // press landed during a settle shift.
    for _ in 0..120 {
        tick(&mut rt);
    }
    let mut closed = false;
    for _ in 0..6 {
        if closed {
            break;
        }
        let head = find(&rt, "thinking-m2-0");
        click(&mut rt, centre(&head));
        for _ in 0..60 {
            tick(&mut rt);
        }
        rt.update(|s: &mut AppState, _tx| closed = !s.worked_open.contains("m2:0"));
    }
    assert!(closed, "thinking block did not close");
    assert!(
        !exists(&rt, "tool-row-m2-0"),
        "closed thinking block must hide its tool rows"
    );
    assert!(!exists(&rt, "thinking-text-m2-0"));
}

/// A call still running has no result: the opened thinking block shows
/// the waiting placeholder and no result box.
#[test]
fn running_tool_row_shows_waiting_placeholder() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        for seg in &mut s.messages[1].segments {
            if let MsgSegment::Tool(t) = seg {
                t.done = false;
                t.output.clear();
            }
        }
        let t = &mut s.messages[1].tools[0];
        t.done = false;
        t.output.clear();
    });
    for _ in 0..60 {
        tick(&mut rt);
    }
    // The call sits inside the thinking block: open it to see the row.
    let head = find(&rt, "thinking-m2-0");
    click(&mut rt, centre(&head));
    for _ in 0..60 {
        tick(&mut rt);
    }
    find(&rt, "tool-waiting-m2-0");
    assert!(!exists(&rt, "tool-result-m2-0"));
}

fn segment_msg(id: &str, segments: Vec<MsgSegment>, tools: Vec<ToolLine>, text: &str) -> ChatMsg {
    ChatMsg {
        id: id.to_string(),
        bot_id: "bot-1".to_string(),
        role: kumo_proto::MessageRole::Assistant,
        text: text.to_string(),
        segments,
        streaming: false,
        turn_id: Some(format!("turn-{id}")),
        tools,
        worked_secs: Some(3),
        summary: None,
        attachments: Vec::new(),
        created_at: "2026-12-09T09:12:20".to_string(),
        send_error: None,
    }
}

fn read_tool_line() -> ToolLine {
    ToolLine {
        name: "read".to_string(),
        target: "rapor.txt".to_string(),
        output: "içerik".to_string(),
        is_error: false,
        done: true,
    }
}

/// The turn must read thinking -> tool (inside the thinking block) ->
/// text -> thinking -> text, in that tree order, once both thinking
/// blocks are opened. With the blocks closed their tool rows are hidden.
#[test]
fn segment_order_renders_thinking_tool_text_thinking_text() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.messages.push(segment_msg(
            "ord1",
            vec![
                MsgSegment::Thinking("ilk düşünme".to_string()),
                MsgSegment::Tool(read_tool_line()),
                MsgSegment::Text("birinci metin".to_string()),
                MsgSegment::Thinking("ikinci düşünme".to_string()),
                MsgSegment::Text("ikinci metin".to_string()),
            ],
            vec![read_tool_line()],
            "birinci metin ikinci metin",
        ));
        s.rebuild_timeline();
    });
    for _ in 0..60 {
        tick(&mut rt);
    }
    assert!(
        !exists(&rt, "tool-row-ord1-0"),
        "tool row visible while its thinking block is closed"
    );
    let first = find(&rt, "thinking-ord1-0");
    click(&mut rt, centre(&first));
    // Let the stick-bottom scroll settle before aiming at the second
    // header: aiming mid-settle lands the press on whatever moved under
    // the point. The retry loop re-aims from a fresh frame each time.
    for _ in 0..120 {
        tick(&mut rt);
    }
    let mut opened = false;
    for _ in 0..6 {
        if opened {
            break;
        }
        let second = find(&rt, "thinking-ord1-3");
        click(&mut rt, centre(&second));
        for _ in 0..60 {
            tick(&mut rt);
        }
        rt.update(|s: &mut AppState, _tx| opened = s.worked_open.contains("ord1:3"));
    }
    assert!(opened, "second thinking block did not open");

    let keys: Vec<String> = rt
        .elements()
        .iter()
        .filter_map(|e| e.key.clone())
        .collect();
    let order = [
        "thinking-ord1-0",
        "thinking-text-ord1-0",
        "tool-row-ord1-0",
        "text-ord1-2",
        "thinking-ord1-3",
        "thinking-text-ord1-3",
        "text-ord1-4",
    ];
    let positions: Vec<usize> = order
        .iter()
        .map(|k| {
            keys.iter()
                .position(|x| x == k)
                .unwrap_or_else(|| panic!("missing key {k}"))
        })
        .collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "segment blocks out of order: {positions:?} for {order:?}"
    );
}

/// A runtime placeholder ({"summary":"read [pending]"}) is not content:
/// the opened block shows the row with its cleaned header, and neither
/// the arguments nor the result box, nor the raw JSON anywhere.
#[test]
fn synthetic_pending_placeholder_renders_no_detail_boxes() {
    let synthetic = "{\"summary\":\"read [pending]\"}";
    let pending = ToolLine {
        name: "read".to_string(),
        target: synthetic.to_string(),
        output: synthetic.to_string(),
        is_error: false,
        done: false,
    };
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.messages.push(segment_msg(
            "syn1",
            vec![
                MsgSegment::Thinking("dosyaya bakıyorum".to_string()),
                MsgSegment::Tool(pending.clone()),
            ],
            vec![pending],
            "",
        ));
        s.rebuild_timeline();
    });
    for _ in 0..60 {
        tick(&mut rt);
    }
    // The pending call sits inside the thinking block: open it to see the row.
    let head = find(&rt, "thinking-syn1-0");
    click(&mut rt, centre(&head));
    find(&rt, "tool-row-syn1-0");
    assert!(!exists(&rt, "tool-args-syn1-0"), "synthetic args box rendered");
    assert!(!exists(&rt, "tool-result-syn1-0"), "synthetic result box rendered");
    assert!(!exists(&rt, "tool-waiting-syn1-0"), "synthetic waiting line rendered");
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.text.as_deref() != Some(synthetic)),
        "raw synthetic JSON reached the tree"
    );
}

/// Plain-text placeholders in the output field ("edit [pending]") are
/// not content: no result/args box and no waiting line, while a row with
/// real output keeps its mono box. A thinking-less tool run carries its
/// calm section label.
#[test]
fn plain_synthetic_output_renders_no_boxes() {
    let edit_pending = ToolLine {
        name: "edit".to_string(),
        target: "edit [pending]".to_string(),
        output: "edit [pending]".to_string(),
        is_error: false,
        done: false,
    };
    let read_real = ToolLine {
        name: "read".to_string(),
        target: "rapor.txt".to_string(),
        output: "gerçek içerik".to_string(),
        is_error: false,
        done: true,
    };
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.messages.push(segment_msg(
            "syn2",
            vec![
                MsgSegment::Thinking("dosyayı düzenliyorum".to_string()),
                MsgSegment::Tool(edit_pending.clone()),
                MsgSegment::Tool(read_real.clone()),
            ],
            vec![edit_pending, read_real],
            "",
        ));
        s.messages.push(segment_msg(
            "plain1",
            vec![MsgSegment::Tool(read_tool_line())],
            vec![read_tool_line()],
            "",
        ));
        s.rebuild_timeline();
    });
    for _ in 0..60 {
        tick(&mut rt);
    }
    // Standalone run (no thinking): labelled, rows visible unopened.
    find(&rt, "tools-label-plain1-0");
    find(&rt, "tool-row-plain1-0");
    // Inside the thinking block: open it, then the pending edit row is
    // box-less while the real read row keeps its boxes.
    let head = find(&rt, "thinking-syn2-0");
    click(&mut rt, centre(&head));
    for _ in 0..30 {
        tick(&mut rt);
    }
    find(&rt, "tool-row-syn2-0");
    find(&rt, "tool-row-syn2-1");
    assert!(!exists(&rt, "tool-args-syn2-0"), "plain synthetic args box rendered");
    assert!(
        !exists(&rt, "tool-result-syn2-0"),
        "plain synthetic result box rendered"
    );
    assert!(
        !exists(&rt, "tool-waiting-syn2-0"),
        "plain synthetic waiting line rendered"
    );
    find(&rt, "tool-args-syn2-1");
    find(&rt, "tool-result-syn2-1");
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.text.as_deref() != Some("edit [pending]")),
        "raw plain synthetic placeholder reached the tree"
    );
}

/// The picker on its own: it mounts from the window root (root_view), not
/// from the chat column, so a chat-column harness would never lay it out.
fn model_menu_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let (win_w, win_h) = cx.window_size();
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit = Arc::new(theme.kit());
    let safe = cx.safe_area();
    model_menu_overlay(s, &kit, &theme, win_w, win_h, safe[0], win_w - 336.0)
}

fn model_menu_runtime() -> Runtime<AppState> {
    let mut s = AppState::new();
    s.load_demo();
    s.header_model_menu_open = true;
    let mut rt = Runtime::new(s, model_menu_view, (1280.0, 800.0), Env::new(true, 1.0));
    // The card enters on the open spring; let it land before measuring.
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

/// Present in the tree AND not on its way out.
fn live(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// First laid-out element whose label or text is exactly this string.
fn labelled(rt: &Runtime<AppState>, label: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some(label) || e.text.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no element labelled {label}"))
}

fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..8 {
        tick(rt);
    }
}

#[test]
fn model_menu_opens_on_bot_provider_with_current_model_selected() {
    let rt = model_menu_runtime();
    find(&rt, "header-model-menu");
    // The rail is the left column and the bot's provider is the row it opens
    // on, so the model the bot runs is on screen without scrolling.
    find(&rt, "header-rail-open_ai_compat");
    find(&rt, "header-rail-acp_opencode");
    let row = find(&rt, "header-model-open_ai_compat-demo-model");
    let label = row.label.clone().unwrap_or_default();
    assert!(
        label.starts_with("Demo Model"),
        "the pane leads with the display name: {label}"
    );
    assert!(label.contains("seçili"), "the bot's model reads as selected: {label}");
}

#[test]
fn model_menu_rail_switch_shows_that_providers_models() {
    let mut rt = model_menu_runtime();
    let rail = find(&rt, "header-rail-acp_opencode");
    click(&mut rt, centre(&rail));
    settle(&mut rt);
    find(&rt, "header-model-acp_opencode-opencode/pro");
    assert!(
        !live(&rt, "header-model-open_ai_compat-demo-model"),
        "the other provider's rows leave the pane"
    );
}

#[test]
fn model_menu_shows_cached_rows_while_refreshing() {
    let mut rt = model_menu_runtime();
    rt.update(|s: &mut AppState, _tx| {
        // Cached rows + an in-flight refresh: the list stays readable and the
        // head says why it may still change.
        s.header_rail_focus = Some("acp_opencode".to_string());
        s.provider_busy
            .insert("acp_opencode".to_string(), "Modeller yükleniyor…");
    });
    settle(&mut rt);
    find(&rt, "header-model-acp_opencode-opencode/pro");
    find(&rt, "header-pane-refreshing");
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.text.as_deref() != Some("Modeller yükleniyor…")),
        "cached rows replace the loading placeholder"
    );

    // A provider with no rows yet keeps the honest placeholder (the rail
    // lists it only while it is loading, has an error, or is the bot's own).
    rt.update(|s: &mut AppState, _tx| {
        s.header_rail_focus = Some("token_harbor".to_string());
        s.provider_busy
            .insert("token_harbor".to_string(), "Modeller yükleniyor…");
    });
    settle(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Modeller yükleniyor…")),
        "an empty cache still says it is loading"
    );
}

#[test]
fn model_menu_tab_steps_the_provider_rail() {
    let mut rt = model_menu_runtime();
    // The live menu hands the search field focus when it opens (the pill's
    // focus_when_shown); the harness mounts the card directly, so do it here.
    rt.update(|_s: &mut AppState, tx: &mut rune::Tx| {
        tx.focus("header-model-search-input", false);
    });
    tick(&mut rt);
    let before = rt
        .state
        .header_rail_selected()
        .map(|entry| entry.id)
        .unwrap_or_default();
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    settle(&mut rt);
    let after = rt
        .state
        .header_rail_selected()
        .map(|entry| entry.id)
        .unwrap_or_default();
    assert_ne!(before, after, "Tab steps the rail to the next provider");
}

#[test]
fn model_menu_pinned_pane_names_provider_and_price_tier() {
    let mut rt = model_menu_runtime();
    let rail = find(&rt, "header-rail-#pinned");
    click(&mut rt, centre(&rail));
    settle(&mut rt);
    let row = find(&rt, "header-model-pinned-acp_opencode-opencode/free");
    let label = row.label.clone().unwrap_or_default();
    assert!(label.contains("OpenCode Free"), "row leads with the display name: {label}");
    assert!(
        label.contains("OpenCode"),
        "a shortcut row names its provider: {label}"
    );
    assert!(label.contains("ücretsiz"), "row names the price tier: {label}");
}

#[test]
fn model_meta_line_speaks_tier_context_price_and_capabilities() {
    let mut s = AppState::new();
    s.provider_models.insert(
        "entry".to_string(),
        vec![kumo_proto::ProviderModelInfo {
            id: "m-1".to_string(),
            display_name: Some("Model One".to_string()),
            is_free: true,
            context_window: Some(200_000),
            price_input_micro_per_mtok: Some(1_500_000),
            price_output_micro_per_mtok: Some(6_000_000),
            supports_vision: Some(true),
            supports_tools: Some(true),
            supports_reasoning: true,
            ..Default::default()
        }],
    );
    assert_eq!(
        header_model_row_meta(&s, "entry", "m-1", None, None),
        "ücretsiz · 200k bağlam · $1.50/$6.00/MTok · görüntü · araç · düşünme"
    );
    // Outside its provider pane the provider leads the line.
    assert_eq!(
        header_model_row_meta(&s, "entry", "m-1", None, Some("OpenCode CLI")),
        "OpenCode CLI · ücretsiz · 200k bağlam · $1.50/$6.00/MTok · görüntü · araç · düşünme"
    );
    // Nothing reported, nothing invented: the row stays one line.
    assert!(header_model_row_meta(&s, "entry", "missing", None, None).is_empty());
}

#[test]
fn model_menu_empty_state_offers_the_clear_action() {
    let mut rt = model_menu_runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.header_model_query = "eşleşmeyen sorgu".to_string();
    });
    tick(&mut rt);
    find(&rt, "header-model-empty");
    assert!(
        !live(&rt, "header-model-panes"),
        "the panes leave instead of showing an empty one"
    );
    assert!(
        !live(&rt, "header-model-count"),
        "no count line may sit over zero rows"
    );
    let clear = labelled(&rt, "Aramayı temizle");
    click(&mut rt, centre(&clear));
    assert!(
        rt.state.header_model_query.is_empty(),
        "the clear action drops the query"
    );
    settle(&mut rt);
    assert!(live(&rt, "header-model-panes"), "the cleared panes come back");
    assert!(!live(&rt, "header-model-empty"), "the empty state leaves");
}

#[test]
fn model_menu_body_cap_keeps_the_card_off_the_full_window() {
    // Tall window, tall catalog: the absolute cap wins (card chrome+58+420).
    assert_eq!(model_menu_body_cap(1080.0, 56.0, MENU_CHROME_H, 58.0), 420.0);
    // Standard 800 pt window: the 66% fraction cap wins.
    let cap = model_menu_body_cap(800.0, 56.0, MENU_CHROME_H, 58.0);
    assert!(
        (MENU_CHROME_H + 58.0 + cap - 528.0).abs() < 0.01,
        "card height {cap}"
    );
    let cap = model_menu_body_cap(800.0, 56.0, MENU_CHROME_H, 0.0);
    assert!(
        (MENU_CHROME_H + cap - 528.0).abs() < 0.01,
        "card height {cap}"
    );
    // Tiny window: the 140 pt floor holds, never above the window cap.
    assert_eq!(model_menu_body_cap(480.0, 56.0, MENU_CHROME_H, 58.0), 140.0);
    for win_h in [500.0, 720.0, 900.0, 1440.0] {
        let cap = model_menu_body_cap(win_h, 56.0, MENU_CHROME_H, 58.0);
        let win_cap = (win_h - 56.0 - 12.0 - MENU_CHROME_H - 58.0).max(140.0);
        assert!(cap <= win_cap + 0.01, "win {win_h}: cap {cap} > win {win_cap}");
        assert!(
            MENU_CHROME_H + 58.0 + cap <= win_h * 0.66 + 0.01 || cap <= 140.01,
            "win {win_h}: card over fraction"
        );
    }
}

#[test]
fn model_menu_acp_pick_probes_levels_and_shows_chips_when_they_land() {
    let mut rt = model_menu_runtime();
    let rail = find(&rt, "header-rail-acp_opencode");
    click(&mut rt, centre(&rail));
    settle(&mut rt);
    let row = find(&rt, "header-model-acp_opencode-opencode/pro");
    click(&mut rt, centre(&row));
    settle(&mut rt);
    assert_eq!(rt.state.bot_edit.model, "opencode/pro");
    // ACP lists carry levels only for the probed model, so this pick stays
    // open with a loading line while the daemon probes the picked one.
    assert!(
        rt.state.header_model_menu_open,
        "an ACP pick with unknown levels keeps the menu open"
    );
    find(&rt, "header-model-effort-loading");
    // The probed list lands (the daemon enriches only the named model).
    rt.update(|s: &mut AppState, _tx| {
        s.apply_client_event(crate::state::ClientEvent::ProviderModelsLoaded {
            rail_id: "acp_opencode".to_string(),
            models: vec![kumo_proto::ProviderModelInfo {
                id: "opencode/pro".to_string(),
                supported_efforts: vec!["low".to_string(), "high".to_string()],
                default_effort: Some("low".to_string()),
                ..Default::default()
            }],
            open_models: false,
        });
    });
    settle(&mut rt);
    find(&rt, "header-model-effort");
    let high = find(&rt, "header-effort-high");
    click(&mut rt, centre(&high));
    settle(&mut rt);
    assert_eq!(rt.state.bot_edit.acp_effort, "high");
}

#[test]
fn model_menu_pick_with_levels_stays_open_for_the_level_pick() {
    let mut s = AppState::new();
    s.load_demo();
    // One plain model and one with reasoning levels on the bot's provider:
    // the levelled pick must keep the menu open with its chips below.
    s.provider_models.insert(
        "open_ai_compat".to_string(),
        vec![
            kumo_proto::ProviderModelInfo {
                id: "gpt-demo".to_string(),
                ..Default::default()
            },
            kumo_proto::ProviderModelInfo {
                id: "gpt-effort".to_string(),
                supported_efforts: vec!["low".to_string(), "high".to_string()],
                default_effort: Some("low".to_string()),
                supports_reasoning: true,
                ..Default::default()
            },
        ],
    );
    s.header_model_menu_open = true;
    let mut rt = Runtime::new(s, model_menu_view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    let row = find(&rt, "header-model-open_ai_compat-gpt-effort");
    click(&mut rt, centre(&row));
    settle(&mut rt);
    assert_eq!(rt.state.bot_edit.model, "gpt-effort");
    assert!(
        rt.state.header_model_menu_open,
        "a model with levels keeps the menu open"
    );
    find(&rt, "header-model-effort");
    let high = find(&rt, "header-effort-high");
    click(&mut rt, centre(&high));
    settle(&mut rt);
    assert_eq!(rt.state.bot_edit.acp_effort, "high");
    assert!(
        rt.state.header_model_menu_open,
        "the level pick itself keeps the menu open"
    );
}

#[test]
fn model_menu_scrim_click_closes() {
    let mut rt = model_menu_runtime();
    click(&mut rt, (24.0, 24.0));
    assert!(
        !rt.state.header_model_menu_open,
        "a tap outside the card closes the menu"
    );
}

#[test]
fn model_menu_catalog_loading_is_not_a_failure() {
    let mut s = AppState::new();
    s.load_demo();
    s.providers.clear();
    s.providers_loading = true;
    s.header_model_menu_open = true;
    let mut rt = Runtime::new(s, model_menu_view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    find(&rt, "header-model-loading");
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.text.as_deref() != Some("Sağlayıcı listesi yüklenemedi.")),
        "loading must not read as failure"
    );
}

#[test]
fn model_menu_five_levels_fit_inside_the_card() {
    let mut s = AppState::new();
    s.load_demo();
    s.provider_models.insert(
        "open_ai_compat".to_string(),
        vec![kumo_proto::ProviderModelInfo {
            id: "gpt-effort5".to_string(),
            supported_efforts: vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
                "xhigh".to_string(),
                "max".to_string(),
            ],
            default_effort: Some("low".to_string()),
            supports_reasoning: true,
            ..Default::default()
        }],
    );
    s.header_model_menu_open = true;
    let mut rt = Runtime::new(s, model_menu_view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    let row = find(&rt, "header-model-open_ai_compat-gpt-effort5");
    click(&mut rt, centre(&row));
    settle(&mut rt);
    find(&rt, "header-model-effort-row-1");
    let menu = find(&rt, "header-model-menu");
    let foot = find(&rt, "header-model-foot");
    let menu_bottom = menu.rect[1] + menu.rect[3];
    let foot_bottom = foot.rect[1] + foot.rect[3];
    assert!(
        foot_bottom <= menu_bottom + 0.5,
        "footer escaped the card: foot bottom {foot_bottom}, card bottom {menu_bottom}"
    );
}

#[test]
fn human_model_label_speaks_human() {
    assert_eq!(
        human_model_label("opencode/muse-ember-1.1-free"),
        "OpenCode · Muse Ember 1.1 Free"
    );
    assert_eq!(human_model_label("gpt-5-mini"), "GPT 5 Mini");
    assert_eq!(
        human_model_label("anthropic/claude-sonnet-4-5"),
        "Anthropic · Claude Sonnet 4 5"
    );
    assert_eq!(human_model_label(""), "");
}
