//! Pointer-level tests for the panel grip. The width is dragged, clamped and
//! reset through the same handlers a real pointer runs, not by writing
//! `AppState` directly: Rune's `Runtime` (the harness the kit's own drag
//! tests use) turns pointer moves into frames and `elements()` hands back the
//! keyed rects the test aims at.

use super::timeline::{
    format_elapsed_secs, mono_preview, newest_streaming_is, streaming_phase_label,
    synthetic_status_text, synthetic_summary, thinking_accessible, thinking_accessible_with_last,
    thinking_default_open, thinking_label, thinking_label_with_last, timeline_scroll_spec,
    tool_display_name, tool_display_name_for, tool_status_word, worked_summary_label,
};
use super::*;
use crate::computer_card::{self, ConnectionFacts};
use crate::computer_labels::{self, button, ComputerFrameState};
use crate::state::{FailedSend, MsgSegment, ToolLine};
use kumo_proto::{ComputerSessionDto, ComputerTakeoverAction};
use rune::{Cx, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec};

/// The real chat column laid out on its own. Deliberately not the app's
/// `view`: that one writes the process-global reduced-motion note
/// (`AppState::note_reduced_motion`, lib.rs), and one test should not bend
/// another test's globals through the shell it is not testing.
fn chat_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let (win_w, _win_h) = cx.window_size();
    let narrow = win_w < 600.0;
    let main_width = (win_w
        - if narrow {
            56.0
        } else {
            crate::rail::sidebar_width(s, win_w)
        })
    .max(0.0);
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit = Arc::new(theme.kit());
    let safe = cx.safe_area();
    column(s, &kit, &theme, narrow, main_width, safe[0], safe[2])
}

fn runtime() -> Runtime<AppState> {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 800.0),
        Env::new(true, 1.0),
    );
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
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("right-panel")),
        "close hides the panel"
    );
}

#[test]
fn avatar_opens_the_appearance_popover_and_close_paths_dismiss_it() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| s.load_demo());
    tick(&mut rt);
    open_panel(&mut rt);
    assert!(!live(&rt, "right-panel-avatar-menu"), "menu starts closed");
    // The identity avatar is a button: pressing it opens the appearance
    // popover (the editor body that used to be a Bot form section).
    let avatar = centre(&find(&rt, "right-panel-avatar"));
    click(&mut rt, avatar);
    for _ in 0..30 {
        tick(&mut rt);
    }
    find(&rt, "right-panel-avatar-menu");
    assert!(rt.state.bot_edit.gorunum_open, "avatar press opens the menu");
    // Close button dismisses it.
    let close = centre(&find(&rt, "right-panel-avatar-close"));
    click(&mut rt, close);
    for _ in 0..40 {
        tick(&mut rt);
    }
    assert!(!rt.state.bot_edit.gorunum_open, "close button closes the menu");
    assert!(!live(&rt, "right-panel-avatar-menu"));
    // Reopen, then a scrim tap (panel corner, outside the card) dismisses.
    let avatar = centre(&find(&rt, "right-panel-avatar"));
    click(&mut rt, avatar);
    for _ in 0..30 {
        tick(&mut rt);
    }
    assert!(live(&rt, "right-panel-avatar-menu"), "menu reopened");
    let panel = panel_rect(&rt);
    click(&mut rt, (panel[0] + panel[2] - 4.0, panel[1] + 4.0));
    for _ in 0..40 {
        tick(&mut rt);
    }
    assert!(!rt.state.bot_edit.gorunum_open, "scrim tap closes the menu");
    assert!(!live(&rt, "right-panel-avatar-menu"));
}

#[test]
fn escape_inside_the_popover_card_closes_it() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| s.load_demo());
    tick(&mut rt);
    open_panel(&mut rt);
    let avatar = centre(&find(&rt, "right-panel-avatar"));
    click(&mut rt, avatar);
    for _ in 0..30 {
        tick(&mut rt);
    }
    find(&rt, "right-panel-avatar-menu");
    // Move focus inside the card, the way tabbing into its controls
    // lands: the card's key preview owns Escape from there. (Focus
    // resting on the avatar button is the root shortcut's case, pinned
    // in lib/root_view's Esc tests — this harness mounts no root view,
    // so the root branch cannot receive the key here.)
    rt.update(|_s: &mut AppState, tx: &mut rune::Tx| {
        tx.focus("right-panel-avatar-close", false);
    });
    tick(&mut rt);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    tick(&mut rt);
    assert!(
        !rt.state.bot_edit.gorunum_open,
        "Escape inside the card closes the popover"
    );
}

#[test]
fn bot_switch_resets_the_activity_expansion_and_closes_the_popover() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.panel_activity_expanded = true;
        s.bot_edit.gorunum_open = true;
    });
    tick(&mut rt);
    open_panel(&mut rt);
    find(&rt, "right-panel-avatar-menu");
    // Switching bots is select_bot's work (the rail, drawer and palette
    // digit all land there): the outgoing bot's expanded feed and open
    // appearance popover must not ride along to the incoming bot.
    rt.update(|s: &mut AppState, _tx| s.select_bot("bot-2"));
    for _ in 0..10 {
        tick(&mut rt);
    }
    assert!(
        !rt.state.panel_activity_expanded,
        "the expansion belongs to the outgoing bot"
    );
    assert!(
        !rt.state.bot_edit.gorunum_open,
        "the popover closes on a bot switch"
    );
    assert!(!live(&rt, "right-panel-avatar-menu"));
}

/// Live İş activity rows (the panel keys them by their chronological
/// index, so the count does not depend on scroll position).
fn live_activity_rows(rt: &Runtime<AppState>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("panel-activity-row-"))
        })
        .count()
}

#[test]
fn activity_defaults_to_the_last_six_rows_and_the_toggle_expands() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        for i in 0..8 {
            let tool = ToolLine {
                name: format!("tool{i}"),
                target: format!("hedef{i}"),
                output: String::new(),
                is_error: false,
                done: true,
            };
            s.messages
                .push(segment_msg(&format!("act{i}"), vec![], vec![tool], "mesaj"));
        }
        s.rebuild_timeline();
    });
    tick(&mut rt);
    open_panel(&mut rt);
    let work_tab = centre(&find(&rt, "rptab-1"));
    click(&mut rt, work_tab);
    for _ in 0..10 {
        tick(&mut rt);
    }
    assert_eq!(
        live_activity_rows(&rt),
        6,
        "only the last six activity rows mount by default"
    );
    find(&rt, "panel-activity-row-7");
    assert!(
        !live(&rt, "panel-activity-row-0"),
        "the oldest rows stay folded behind the toggle"
    );
    assert!(live_text(&rt, "Tümünü göster (8)"));
    // The toggle expands to the whole feed…
    let toggle = centre(&find(&rt, "panel-activity-toggle"));
    click(&mut rt, toggle);
    for _ in 0..10 {
        tick(&mut rt);
    }
    assert!(rt.state.panel_activity_expanded, "toggle expands the feed");
    assert_eq!(live_activity_rows(&rt), 8, "the full feed mounts expanded");
    assert!(live_text(&rt, "Daha az göster"));
    // …and folds back to the last six.
    let toggle = centre(&find(&rt, "panel-activity-toggle"));
    click(&mut rt, toggle);
    for _ in 0..10 {
        tick(&mut rt);
    }
    assert!(!rt.state.panel_activity_expanded, "toggle folds the feed back");
    assert_eq!(live_activity_rows(&rt), 6);
}

#[test]
fn work_tab_keeps_only_live_work_and_drops_the_old_chatter() {
    let mut rt = runtime();
    // The selected bot runs in Browser mode with a real profile: the
    // İş computer section must NOT echo those settings back as rows.
    // Only live nodes count: the Bot tab is unmounting on the way to İş,
    // and its picker labels linger as exiting nodes until their exit
    // spring lands.
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        if let Some(b) = s.bots.iter_mut().find(|b| b.id == "bot-1") {
            b.computer.mode = kumo_proto::ComputerMode::Browser;
            b.computer.permission_level = kumo_proto::ComputerPermissionLevel::AskAll;
            b.computer.browser_profile = kumo_proto::BrowserProfileKind::Real;
        }
    });
    tick(&mut rt);
    open_panel(&mut rt);
    let work_tab = centre(&find(&rt, "rptab-1"));
    click(&mut rt, work_tab);
    for _ in 0..40 {
        tick(&mut rt);
    }
    // Live work mounts; the removed conversation strip and prompt filler
    // stay gone.
    find(&rt, "panel-computer");
    assert!(
        !live(&rt, "panel-conversation"),
        "the İş tab no longer repeats the conversation preview"
    );
    assert!(
        !live(&rt, "right-panel-prompt-0"),
        "the İş tab no longer draws the Dene prompt list"
    );
    // No settings echo on the İş section: neither the labels nor their
    // dictionary values draw there any more.
    let echoed = [
        "Mod",
        computer_labels::mode_label(kumo_proto::ComputerMode::Browser),
        "İzin seviyesi",
        computer_labels::permission_label(kumo_proto::ComputerPermissionLevel::AskAll),
        "Profil",
        computer_labels::profile_label(kumo_proto::BrowserProfileKind::Real),
    ];
    for echoed in echoed {
        assert!(
            !live_text(&rt, echoed),
            "settings echo must not draw on İş: {echoed}"
        );
    }
}

/// The card on its own, with a contract-shaped session snapshot fed
/// the way the poll layer feeds it (Faz C). A plain fn (Rune's
/// `Runtime` takes a fn pointer, not a closure), so the snapshot is
/// built inside it.
fn session_card_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let session: ComputerSessionDto = serde_json::from_value(serde_json::json!({
        "bot_id": "bot-1",
        "server_id": "computer-aabbccdd",
        "state": "bot_driving",
        "mode": "computer",
        "driver": { "available": true, "identity_verified": true },
        "holder": "bot",
        "frame": {
            "source": "window", "width": 960, "height": 540,
            "mime": "image/jpeg", "bytes": 12345, "fingerprint": 9,
            "seq": 3, "captured_at": "2026-12-13T10:00:00Z", "age_ms": 120,
        },
    }))
    .expect("contract-shaped session DTO parses");
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        None,
        Some(&session),
        ComputerFrameState::Live,
        Some(120),
        None,
        computer_card::frame_height_for_panel(344.0, 960, 540),
        false,
        None,
        None,
        false,
        None,
    )
}

/// Same card, but with a hand-back flight pending: the note must name
/// the hand-back direction, never the takeover one.
fn handing_back_card_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let session: ComputerSessionDto = serde_json::from_value(serde_json::json!({
        "bot_id": "bot-1",
        "server_id": "computer-aabbccdd",
        "state": "user_driving",
        "mode": "computer",
        "driver": { "available": true, "identity_verified": true },
        "holder": "user",
        "frame": null,
    }))
    .expect("contract-shaped session DTO parses");
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        None,
        Some(&session),
        ComputerFrameState::Waiting,
        None,
        None,
        computer_card::frame_height_for_panel(344.0, 960, 540),
        false,
        Some(ComputerTakeoverAction::HandBack),
        None,
        false,
        None,
    )
}

/// The card over poll-fed state instead of hardcoded args: the frame
/// state, age and decoded picture all read live AppState, so a test
/// can age the picture between frames the way a fresh poll would.
fn poll_fed_card_view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let session: ComputerSessionDto = serde_json::from_value(serde_json::json!({
        "bot_id": "bot-1",
        "server_id": "computer-aabbccdd",
        "state": "bot_driving",
        "mode": "computer",
        "driver": { "available": true, "identity_verified": true },
        "holder": "bot",
        "frame": null,
    }))
    .expect("contract-shaped session DTO parses");
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        None,
        Some(&session),
        s.computer_frame_state("bot-1"),
        s.computer_frame_age_ms("bot-1"),
        s.computer_frames.get("bot-1"),
        computer_card::frame_height_for_panel(344.0, 960, 540),
        s.computer_frame_poll_stopped.contains("bot-1"),
        None,
        None,
        s.computer_stopping.contains("bot-1"),
        s.computer_driver_reason("bot-1"),
    )
}

/// Off session in Computer mode: shows the passive auto-start hint
/// instead of a manual Başlat button.
fn off_card_view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let session: ComputerSessionDto = serde_json::from_value(serde_json::json!({
        "bot_id": "bot-1",
        "server_id": "computer-aabbccdd",
        "state": "off",
        "mode": "computer",
        "driver": { "available": true, "identity_verified": true },
        "holder": "bot",
        "frame": null,
    }))
    .expect("contract-shaped session DTO parses");
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        None,
        Some(&session),
        ComputerFrameState::Waiting,
        None,
        None,
        computer_card::frame_height_for_panel(344.0, 960, 540),
        false,
        None,
        None,
        s.computer_stopping.contains("bot-1"),
        s.computer_driver_reason("bot-1"),
    )
}

/// Stopped session in Computer mode: draws the passive auto-start hint
/// and no manual Yeniden başlat button.
fn stopped_card_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let session: ComputerSessionDto = serde_json::from_value(serde_json::json!({
        "bot_id": "bot-1",
        "server_id": "computer-aabbccdd",
        "state": "stopped",
        "mode": "computer",
        "driver": { "available": true, "identity_verified": true },
        "holder": "bot",
        "frame": null,
    }))
    .expect("contract-shaped session DTO parses");
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        None,
        Some(&session),
        ComputerFrameState::Waiting,
        None,
        None,
        computer_card::frame_height_for_panel(344.0, 960, 540),
        false,
        None,
        None,
        false,
        None,
    )
}

/// NoDriver session in Computer mode: draws its driver reason without
/// a manual Başlat button.
fn no_driver_card_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let session: ComputerSessionDto = serde_json::from_value(serde_json::json!({
        "bot_id": "bot-1",
        "server_id": "computer-aabbccdd",
        "state": "no_driver",
        "mode": "computer",
        "driver": {
            "available": false, "reason": "missing_binary",
            "detail": "cua-driver bulunamadı"
        },
        "holder": "bot",
        "frame": null,
    }))
    .expect("contract-shaped session DTO parses");
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        None,
        Some(&session),
        ComputerFrameState::Waiting,
        None,
        None,
        computer_card::frame_height_for_panel(344.0, 960, 540),
        false,
        None,
        None,
        false,
        None,
    )
}

/// Browser-mode session whose driver verdict is unavailable: the
/// driver row must never draw in this mode.
fn browser_card_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let session: ComputerSessionDto = serde_json::from_value(serde_json::json!({
        "bot_id": "bot-1",
        "server_id": "computer-aabbccdd",
        "state": "bot_driving",
        "mode": "browser",
        "driver": { "available": false, "reason": "not_started" },
        "holder": "bot",
        "frame": null,
    }))
    .expect("contract-shaped session DTO parses");
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        None,
        Some(&session),
        ComputerFrameState::Waiting,
        None,
        None,
        computer_card::frame_height_for_panel(344.0, 960, 540),
        false,
        None,
        None,
        false,
        None,
    )
}

/// Mode on, no snapshot, and a landed action error: both lines draw
/// outside the (absent) session block.
fn missing_session_card_view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let theme = UiTheme::new(false);
    let profile = kumo_proto::BotProfile {
        id: "bot-1".to_string(),
        name: "Alpha".to_string(),
        role: kumo_proto::BotRole::Primary,
        provider: kumo_proto::ProviderKind::OpenAiCompat,
        model: "demo".to_string(),
        base_url: None,
        provider_config: None,
        system_prompt: String::new(),
        is_primary: true,
        enabled_plugins: Vec::new(),
        max_delegation_depth: 1,
        appearance: kumo_proto::BotAppearance::default(),
        computer: kumo_proto::ComputerConfig {
            mode: kumo_proto::ComputerMode::Computer,
            ..Default::default()
        },
        created_at: "2026-12-13T09:00:00Z".to_string(),
        updated_at: "2026-12-13T09:00:00Z".to_string(),
    };
    computer_card::computer_card(
        &theme,
        &ConnectionFacts {
            status: "Bağlı",
            last_sync: "12:40",
            daemon: "ok · uptime 30 sn",
        },
        Some(&profile),
        None,
        ComputerFrameState::Waiting,
        None,
        None,
        computer_card::frame_height_for_panel(344.0, 960, 540),
        false,
        None,
        Some("Sürücü bulunamadı"),
        false,
        None,
    )
}

#[test]
fn frame_height_follows_the_panel_width_and_the_capture_aspect() {
    // Default 344 pt panel: 316 pt of picture width at 16:9 (panel
    // padding only — the section is flat now, no card padding).
    let h = computer_card::frame_height_for_panel(344.0, 960, 540);
    assert!((h - 177.75).abs() < 0.01, "16:9 at panel width: {h}");
    // A portrait capture clamps instead of growing a giant box.
    assert_eq!(
        computer_card::frame_height_for_panel(344.0, 540, 960),
        260.0,
        "portrait clamps to the ceiling"
    );
    // A narrow drawer clamps at the floor.
    assert_eq!(
        computer_card::frame_height_for_panel(150.0, 960, 540),
        96.0,
        "narrow panels keep a usable strip"
    );
    // Unknown dims fall back to 16:9.
    let h = computer_card::frame_height_for_panel(344.0, 0, 0);
    assert!((h - 177.75).abs() < 0.01, "unknown dims read as 16:9: {h}");
}

#[test]
fn handing_back_flight_says_so_on_the_card() {
    let mut rt = Runtime::new(
        AppState::new(),
        handing_back_card_view,
        (600.0, 400.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    find(&rt, "panel-computer-taking-over");
    assert!(
        live_text(&rt, "Ajana geri veriliyor…"),
        "a hand-back flight is named as a hand-back"
    );
    assert!(!live_text(&rt, "Devralınıyor…"), "and never as a takeover");
}

#[test]
fn off_stopped_and_no_driver_draw_no_manual_start_or_restart() {
    for (name, view, expects_hint) in [
        (
            "Off",
            off_card_view as fn(&AppState, &mut Cx<AppState>) -> El,
            true,
        ),
        (
            "Stopped",
            stopped_card_view as fn(&AppState, &mut Cx<AppState>) -> El,
            true,
        ),
        (
            "NoDriver",
            no_driver_card_view as fn(&AppState, &mut Cx<AppState>) -> El,
            false,
        ),
    ] {
        let mut rt = Runtime::new(AppState::new(), view, (600.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            !live(&rt, "panel-computer-start"),
            "{name} must not draw panel-computer-start"
        );
        assert!(
            !live(&rt, "panel-computer-restart"),
            "{name} must not draw panel-computer-restart"
        );
        assert!(
            !live_text(&rt, button::START),
            "{name} must not draw Başlat"
        );
        assert!(
            !live_text(&rt, button::RESTART),
            "{name} must not draw Yeniden başlat"
        );
        if expects_hint {
            find(&rt, "panel-computer-auto-start-hint");
            assert!(
                live_text(&rt, computer_labels::AUTO_START_HINT),
                "{name} draws the passive auto-start hint"
            );
        } else {
            find(&rt, "panel-computer-driver");
            assert!(
                !live(&rt, "panel-computer-auto-start-hint"),
                "NoDriver draws the driver reason instead of auto-start hint"
            );
        }
    }
}

#[test]
fn browser_mode_never_draws_the_driver_row() {
    let mut rt = Runtime::new(
        AppState::new(),
        browser_card_view,
        (600.0, 400.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    find(&rt, "panel-computer-session");
    assert!(
        !live(&rt, "panel-computer-driver"),
        "no driver row in Browser"
    );
    assert!(
        !live(&rt, "panel-computer-driver-identity"),
        "no identity row in Browser"
    );
}

#[test]
fn a_missing_session_and_its_error_draw_outside_the_session_block() {
    let mut rt = Runtime::new(
        AppState::new(),
        missing_session_card_view,
        (600.0, 400.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    find(&rt, "panel-computer-session-missing");
    assert!(
        live_text(&rt, computer_labels::SESSION_INFO_UNAVAILABLE_LINE),
        "session=None with mode on says so"
    );
    find(&rt, "panel-computer-action-error");
    assert!(
        live_text(&rt, "Sürücü bulunamadı"),
        "the action error draws with no session at all"
    );
    assert!(!live(&rt, "panel-computer-session"));
}

#[test]
fn a_waiting_frame_names_its_last_204_reason_in_turkish() {
    let mut s = AppState::new();
    s.apply_computer_frame_loaded(
        "bot-1".to_string(),
        3,
        500,
        960,
        540,
        Vec::new(),
        Some("timeout".to_string()),
    );
    let mut rt = Runtime::new(s, poll_fed_card_view, (600.0, 400.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains("Zaman aşımı")) && !e.exiting),
        "the Waiting row carries the mapped 204 reason"
    );
}

#[test]
fn a_session_draws_the_state_frame_and_stop_rows() {
    let mut rt = Runtime::new(
        AppState::new(),
        session_card_view,
        (600.0, 400.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    find(&rt, "panel-computer");
    find(&rt, "panel-computer-session");
    find(&rt, "panel-computer-frame");
    assert!(
        live_text(&rt, "Bot sürüyor"),
        "the state row names the driver"
    );
    assert!(live_text(&rt, "canlı"), "a fresh frame says canlı");
    // Stop and takeover are the system-wide desktop overlay's controls
    // (`kumod computer-overlay`): the card draws status only, so no
    // panel-computer-stop / -takeover / -exit / -esc-hint button may
    // mount on it.
    assert!(!live(&rt, "panel-computer-stop"));
    assert!(!live(&rt, "panel-computer-start"));
    assert!(!live(&rt, "panel-computer-restart"));
    assert!(!live(&rt, "panel-computer-esc-hint"));
    for action in button::ALL {
        assert!(!live_text(&rt, action), "no card action button: {action}");
    }
}

#[test]
fn a_stale_decoded_picture_is_not_drawn_on_the_card() {
    // Faz C §5.2 at the render seam: a real decoded picture whose
    // server age is past the 10 sn window (state Waiting) must not
    // mount `panel-computer-frame-image` — the predicate unit test
    // alone cannot prove the card's filter runs.
    let mut s = AppState::new();
    s.apply_computer_frame_loaded(
        "bot-1".to_string(),
        7,
        11_000,
        960,
        540,
        tiny_png_bytes(),
        None,
    );
    assert!(
        s.computer_frames.contains_key("bot-1"),
        "fixture decoded a real picture"
    );
    assert_eq!(s.computer_frame_state("bot-1"), ComputerFrameState::Waiting);
    assert_eq!(s.computer_frame_age_ms("bot-1"), Some(11_000));
    let mut rt = Runtime::new(s, poll_fed_card_view, (600.0, 400.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    find(&rt, "panel-computer-frame");
    assert!(
        live_text(&rt, "İlk kare bekleniyor…"),
        "the Waiting row still draws"
    );
    assert!(
        !live(&rt, "panel-computer-frame-image"),
        "past the 10 sn window the decoded picture stays off the card"
    );
    // Positive control: the same decoded picture draws once a fresh
    // poll refreshes its age — the fixture really carries a picture.
    rt.update(|s: &mut AppState, _tx| {
        if let Some(meta) = s.computer_frame_meta.get_mut("bot-1") {
            meta.1 = 120;
        }
    });
    tick(&mut rt);
    find(&rt, "panel-computer-frame-image");
    assert!(
        live(&rt, "panel-computer-frame-image"),
        "a fresh age reopens the same picture"
    );
}

#[test]
fn work_tab_hides_the_computer_card_and_shows_one_quiet_line_when_idle() {
    let mut rt = runtime();
    // Fresh AppState: no bot, no session, no messages — the quiet idle case.
    open_panel(&mut rt);
    let work_tab = centre(&find(&rt, "rptab-1"));
    click(&mut rt, work_tab);
    for _ in 0..10 {
        tick(&mut rt);
    }
    // Nothing is live: the card leaves the tab and a single quiet line
    // replaces the old wall of text.
    assert!(!live(&rt, "panel-computer"));
    assert!(live(&rt, "panel-work-empty"));
    assert!(!live(&rt, "panel-computer-session"));
    assert!(!live(&rt, "panel-computer-frame"));
    assert!(!live_text(&rt, "İlk kare bekleniyor…"));
    for action in button::ALL {
        assert!(
            !live_text(&rt, action),
            "no action without a session: {action}"
        );
    }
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
/// The appearance editor is measured where it lives now: inside the
/// avatar popover, whose pin width follows the widened panel.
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
    // The appearance editor lives in the avatar popover now (not a Bot
    // form section): open it through the identity avatar button. Its
    // content width is the panel minus the popover's 14 pt pins on both
    // sides and the card's 10 pt padding on both sides.
    let avatar = centre(&find(&rt, "right-panel-avatar"));
    click(&mut rt, avatar);
    // Let the popover's entry spring land before measuring rects.
    for _ in 0..40 {
        tick(&mut rt);
    }
    find(&rt, "right-panel-avatar-menu");
    // The two body cards share their w_full row minus the 6 pt gap.
    let expected_card = (PANEL_MAX_W - 28.0 - 20.0 - 6.0) / 2.0;
    let card = find(&rt, "appearance-body-Otomatik");
    assert!(
        (card.rect[2] - expected_card).abs() < 1.0,
        "body card should fill half the row: {} vs {expected_card}",
        card.rect[2]
    );
    // The mood column takes the room left of the fixed 132 pt preview
    // tile (the row's 20 pt gap included), and the pill stretches with it.
    let expected_mood = PANEL_MAX_W - 28.0 - 20.0 - 132.0 - 20.0;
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
    let mut rt = Runtime::new(
        AppState::new(),
        right_drawer_view,
        (412.0, 800.0),
        Env::new(true, 1.0),
    );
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
    let mut rt = Runtime::new(
        AppState::new(),
        bot_drawer_view,
        (412.0, 800.0),
        Env::new(true, 1.0),
    );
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
    assert_eq!(thinking_label(3, false, 0, false), "▸ Çalıştı · 3 araç");
    assert_eq!(thinking_label(3, false, 0, true), "▾ Çalıştı · 3 araç");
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
    // Collapsed-header last-tool hint: running call names itself + target.
    let running_read = ToolLine {
        name: "read".to_string(),
        target: "rapor.txt".to_string(),
        output: String::new(),
        is_error: false,
        done: false,
    };
    assert_eq!(
        thinking_label_with_last(2, true, 0, false, Some(&running_read)),
        "▸ Çalışıyor · 2 araç · read rapor.txt"
    );
    assert_eq!(
        thinking_accessible_with_last(2, true, 0, Some(&running_read)),
        "Çalışıyor, 2 araç çağrısı, son iş: read rapor.txt"
    );
    assert_eq!(
        thinking_label_with_last(2, true, 0, false, None),
        "▸ Çalışıyor · 2 araç"
    );
    // Elapsed wording for the presence/streaming counters, edges
    // locked: sub-second truncates, minute/hour boundaries roll over,
    // and a negative reading clamps to zero instead of wrapping.
    assert_eq!(format_elapsed_secs(0.0), "0 sn");
    assert_eq!(format_elapsed_secs(12.0), "12 sn");
    assert_eq!(format_elapsed_secs(59.9), "59 sn");
    assert_eq!(format_elapsed_secs(60.0), "1 dk 0 sn");
    assert_eq!(format_elapsed_secs(64.0), "1 dk 4 sn");
    assert_eq!(format_elapsed_secs(3599.0), "59 dk 59 sn");
    assert_eq!(format_elapsed_secs(3600.0), "1 sa 0 dk");
    assert_eq!(format_elapsed_secs(3725.0), "1 sa 2 dk");
    assert_eq!(format_elapsed_secs(-5.0), "0 sn");
    // The finished-turn label speaks the same elapsed wording.
    assert_eq!(worked_summary_label(Some(3725), false), "1 sa 2 dk çalıştı");
    assert_eq!(worked_summary_label(Some(12), false), "12 sn çalıştı");
    // Streaming phase words: running tool > flowing text > thinking.
    assert_eq!(
        streaming_phase_label(&[MsgSegment::Text("merhaba".to_string())]),
        "Yazıyor…"
    );
    assert_eq!(
        streaming_phase_label(&[MsgSegment::Tool(running_read.clone())]),
        "read çalışıyor…"
    );
    assert_eq!(
        streaming_phase_label(&[
            MsgSegment::Text("metin".to_string()),
            MsgSegment::Tool(running_read),
        ]),
        "read çalışıyor…"
    );
    assert_eq!(
        streaming_phase_label(&[MsgSegment::Thinking("hmm".to_string())]),
        "Düşünüyor…"
    );
    assert_eq!(streaming_phase_label(&[]), "Düşünüyor…");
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
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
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
    // Same taller 1200 pt harness as `thinking_block_opens_to_rows_with_args_and_result`:
    // the assistant response card + two-row composer push `thinking-m2-0`
    // above the fold at 800 pt, so the toggle press needs the taller viewport.
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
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

    let keys: Vec<String> = rt.elements().iter().filter_map(|e| e.key.clone()).collect();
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
    assert!(
        !exists(&rt, "tool-args-syn1-0"),
        "synthetic args box rendered"
    );
    assert!(
        !exists(&rt, "tool-result-syn1-0"),
        "synthetic result box rendered"
    );
    assert!(
        !exists(&rt, "tool-waiting-syn1-0"),
        "synthetic waiting line rendered"
    );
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
    assert!(
        !exists(&rt, "tool-args-syn2-0"),
        "plain synthetic args box rendered"
    );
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

/// Same test by visible text instead of key.
fn live_text(rt: &Runtime<AppState>, body: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(body) && !e.exiting)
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
    assert!(
        label.contains("seçili"),
        "the bot's model reads as selected: {label}"
    );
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
    assert!(
        label.contains("OpenCode Free"),
        "row leads with the display name: {label}"
    );
    assert!(
        label.contains("OpenCode"),
        "a shortcut row names its provider: {label}"
    );
    assert!(
        label.contains("ücretsiz"),
        "row names the price tier: {label}"
    );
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
    assert!(
        live(&rt, "header-model-panes"),
        "the cleared panes come back"
    );
    assert!(!live(&rt, "header-model-empty"), "the empty state leaves");
}

#[test]
fn model_menu_body_cap_keeps_the_card_off_the_full_window() {
    // Tall window, tall catalog: the absolute cap wins (card chrome+58+420).
    assert_eq!(
        model_menu_body_cap(1080.0, 56.0, MENU_CHROME_H, 58.0),
        420.0
    );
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
        assert!(
            cap <= win_cap + 0.01,
            "win {win_h}: cap {cap} > win {win_cap}"
        );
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

/// Send stamps the poll-clock busy start; `TurnStarted` keeps it;
/// completion on the live envelope path feeds `worked_secs` from it
/// and clears the stamp (cancel clears it too).
#[test]
fn busy_stamp_sets_on_send_and_feeds_worked_secs_on_completion() {
    let mut s = AppState::new();
    s.load_demo();
    // Demo opens with bot-1 busy; clear it so the send goes out instead of queueing.
    s.busy_bot = None;
    s.last_poll_secs = 100.0;
    s.draft.text = "selam".to_string();
    s.send_or_queue_draft();
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), None, 100.0)),
        "send stamps anonymously until a turn binds"
    );
    assert!(s.is_bot_busy("bot-1"));

    s.last_poll_secs = 112.0;
    assert_eq!(s.busy_elapsed_secs("bot-1"), Some(12.0));
    assert_eq!(
        s.busy_elapsed_secs("bot-2"),
        None,
        "another bot never reads bot-1's clock"
    );
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-9".to_string(),
        user_message_id: String::new(),
    });
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-9".to_string()), 100.0)),
        "send stamp survives TurnStarted (turn adopted, start kept)"
    );

    s.apply_text_delta("bot-1", "turn-9", "merhaba");
    s.apply_envelope(kumo_proto::EventEnvelope {
        event_id: 9,
        bot_id: Some("bot-1".to_string()),
        kind: kumo_proto::EventKind::TurnCompleted {
            turn_id: "turn-9".to_string(),
            usage: None,
            message: kumo_proto::MessageDto {
                id: "m9".to_string(),
                bot_id: "bot-1".to_string(),
                role: kumo_proto::MessageRole::Assistant,
                content_text: "merhaba".to_string(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 0,
                is_pruned: false,
                raw_artifact_path: None,
                attachments: Vec::new(),
                created_at: "2026-12-12T10:00:00".to_string(),
            },
        },
        created_at: String::new(),
    });
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-9"))
        .expect("completed streaming message");
    assert_eq!(m.worked_secs, Some(12), "live completion feeds worked_secs");
    assert_eq!(s.busy_since, None, "completion clears the stamp");
    assert!(!s.is_bot_busy("bot-1"));

    // Cancel path clears the stamp as well.
    s.last_poll_secs = 200.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-10".to_string(),
        user_message_id: String::new(),
    });
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-10".to_string()), 200.0))
    );
    s.apply_turn_cancelled("bot-1", "turn-10");
    assert_eq!(s.busy_since, None, "cancel clears the stamp");
}

/// Phase-0 presence: busy with no streaming row shows the presence row
/// (elapsed counter only past the 5 s threshold) and the header working
/// word; once text streams the presence row gives way to the streaming
/// phase row.
#[test]
fn presence_row_shows_while_busy_without_streaming_then_streaming_phase() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        // Demo carries a streaming row for bot-1; presence only shows
        // in the phase-0 gap, so start from no messages at all.
        s.messages.clear();
        s.timeline.clear();
        s.last_poll_secs = 100.0;
        s.busy_bot = Some("bot-1".to_string());
        s.busy_since = Some(("bot-1".to_string(), None, 98.0));
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    find(&rt, "turn-presence");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Düşünüyor…")),
        "presence phase word rendered"
    );
    assert!(
        !exists(&rt, "turn-presence-elapsed"),
        "elapsed counter hidden before the 5 s threshold"
    );
    find(&rt, "header-bot-working");

    // Past the threshold the honest counter appears beside the phase.
    rt.update(|s: &mut AppState, _tx| s.last_poll_secs = 112.0);
    tick(&mut rt);
    let elapsed = find(&rt, "turn-presence-elapsed");
    assert_eq!(elapsed.text.as_deref(), Some("14 sn"));

    // First delta: presence leaves, the streaming phase row answers.
    rt.update(|s: &mut AppState, _tx| {
        s.apply_text_delta("bot-1", "turn-live", "parça");
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    assert!(
        !exists(&rt, "turn-presence"),
        "presence row must yield to the streaming row"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Yazıyor…")),
        "streaming phase word rendered"
    );
}

/// Failed send: the user bubble carries a danger error line under it
/// (problem + fix on one line) and a "Tekrar gönder" chip; clicking the
/// chip centre clears the chip state and re-binds the busy turn.
#[test]
fn failed_send_shows_error_line_and_retry_chip() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
        s.messages.push(crate::state::ChatMsg {
            id: "local-1".to_string(),
            bot_id: "bot-1".to_string(),
            role: kumo_proto::MessageRole::User,
            text: "merhaba".to_string(),
            segments: vec![MsgSegment::Text("merhaba".to_string())],
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: "2026-12-12T10:00:00".to_string(),
            send_error: Some("daemon kapalı".to_string()),
        });
        s.failed_sends.push(FailedSend {
            bot_id: "bot-1".to_string(),
            content: "merhaba".to_string(),
            attachment_ids: Vec::new(),
            error: "daemon kapalı".to_string(),
            message_id: Some("local-1".to_string()),
        });
        s.rebuild_timeline();
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    let err = find(&rt, "send-error-text-local-1");
    let err_text = err.text.as_deref().unwrap_or_default();
    assert!(
        err_text.contains("Gönderilemedi"),
        "problem word rendered: {err_text}"
    );
    assert!(
        err_text.contains("daemon kapalı"),
        "cause rendered: {err_text}"
    );
    let retry_chip = find(&rt, "send-retry-local-1");
    assert_eq!(
        retry_chip.label.as_deref(),
        Some("Tekrar gönder"),
        "fix rendered as the retry chip beside the line"
    );

    let retry = centre(&find(&rt, "send-retry-local-1"));
    click(&mut rt, retry);
    assert!(
        rt.state.failed_sends.is_empty(),
        "retry consumed the payload"
    );
    let msg = rt
        .state
        .messages
        .iter()
        .find(|m| m.id == "local-1")
        .expect("user row");
    assert_eq!(msg.send_error, None, "retry cleared the error chip state");
    assert_eq!(rt.state.busy_bot.as_deref(), Some("bot-1"));
    // The press dispatch lands after that frame's tree was built, so
    // the element list still shows the chip until a later frame
    // renders the cleared state (same settle pattern as the
    // thinking-block close above).
    for _ in 0..30 {
        tick(&mut rt);
    }
    assert!(!exists(&rt, "send-retry-local-1"), "chip gone after retry");
}

/// Orphan failed send (no live row owns it): the timeline-foot strip
/// shows the same line and its retry consumes the payload by index.
#[test]
fn orphan_failed_send_strip_shows_and_retries() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
        s.messages.push(crate::state::ChatMsg {
            id: "local-0".to_string(),
            bot_id: "bot-1".to_string(),
            role: kumo_proto::MessageRole::User,
            text: "önceki".to_string(),
            segments: vec![MsgSegment::Text("önceki".to_string())],
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: "2026-12-12T10:00:00".to_string(),
            send_error: None,
        });
        s.rebuild_timeline();
        s.failed_sends.push(FailedSend {
            bot_id: "bot-1".to_string(),
            content: "yetim mesaj".to_string(),
            attachment_ids: Vec::new(),
            error: "daemon kapalı".to_string(),
            message_id: None,
        });
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    let strip = find(&rt, "orphan-send-text-0");
    let strip_text = strip.text.as_deref().unwrap_or_default();
    assert!(
        strip_text.contains("yetim mesaj"),
        "orphan content named: {strip_text}"
    );
    assert!(
        strip_text.contains("daemon kapalı"),
        "orphan cause named: {strip_text}"
    );

    let retry = centre(&find(&rt, "orphan-send-retry-0"));
    click(&mut rt, retry);
    assert!(
        rt.state.failed_sends.is_empty(),
        "orphan retry consumed the payload"
    );
    assert_eq!(rt.state.busy_bot.as_deref(), Some("bot-1"));
}

/// Pre-first-token turn error: an assistant row is produced and its
/// danger line renders under the (empty) turn.
#[test]
fn pre_delta_turn_error_renders_assistant_error_line() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
        s.busy_since = None;
        s.busy_bot = Some("bot-1".to_string());
        s.busy_turn = Some("turn-err".to_string());
        s.apply_client_event(crate::state::ClientEvent::Envelope(Box::new(
            kumo_proto::EventEnvelope {
                event_id: 31,
                bot_id: Some("bot-1".to_string()),
                kind: kumo_proto::EventKind::TurnError {
                    turn_id: "turn-err".to_string(),
                    error: "sağlayıcı cevap vermedi".to_string(),
                },
                created_at: String::new(),
            },
        )));
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    let msg_id = rt
        .state
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-err"))
        .expect("error row minted")
        .id
        .clone();
    let err = find(&rt, &format!("turn-error-{msg_id}"));
    let err_text = err.text.as_deref().unwrap_or_default();
    assert!(
        err_text.contains("sağlayıcı cevap vermedi"),
        "cause rendered: {err_text}"
    );
    assert!(
        err_text.contains("tekrar dene"),
        "fix rendered: {err_text}"
    );
}

/// Empty completion renders the "(boş yanıt)" note as real text.
#[test]
fn empty_completion_renders_empty_response_note() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
        s.apply_turn_completed("bot-1", "turn-empty", "", None, None);
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("(boş yanıt)")),
        "empty-response note rendered"
    );
}

/// Offline presence is display-only staleness: the row says the turn
/// state is unknown and points at Stop; nothing is auto-cleared.
#[test]
fn offline_presence_says_unknown_with_stop_hint() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
        s.busy_bot = Some("bot-1".to_string());
        s.busy_since = None;
        s.connection = crate::state::ConnectionStatus::Offline;
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    find(&rt, "turn-presence-stop-hint");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Durum bilinmiyor…")),
        "offline presence label rendered"
    );
    assert_eq!(
        rt.state.busy_bot.as_deref(),
        Some("bot-1"),
        "busy triple is not silently cleared while offline"
    );
}

/// Model substitution: the resolved-model note renders on the turn
/// row (summary line) naming both the selected and the served model.
#[test]
fn model_substitution_note_renders_on_turn_row() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
        s.apply_text_delta("bot-1", "turn-m", "merhaba");
        s.apply_client_event(crate::state::ClientEvent::Envelope(Box::new(
            kumo_proto::EventEnvelope {
                event_id: 41,
                bot_id: Some("bot-1".to_string()),
                kind: kumo_proto::EventKind::TurnModelResolved {
                    turn_id: "turn-m".to_string(),
                    requested_model: "gpt-secilmis".to_string(),
                    resolved_model: "gpt-gercek".to_string(),
                },
                created_at: String::new(),
            },
        )));
        s.apply_turn_completed("bot-1", "turn-m", "merhaba", None, None);
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    let msg_id = rt
        .state
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-m"))
        .expect("turn row")
        .id
        .clone();
    let note = find(&rt, &format!("msg-summary-{msg_id}"));
    let note_text = note.text.as_deref().unwrap_or_default();
    assert!(
        note_text.contains("gpt-secilmis"),
        "selected model named: {note_text}"
    );
    assert!(
        note_text.contains("gpt-gercek"),
        "served model named: {note_text}"
    );
}

/// The trailing thinking block of the streaming newest message starts
/// open; a hand close sticks in `worked_closed` even after the turn
/// ends, and the next press reopens it for good.
#[test]
fn streaming_thinking_block_starts_open_and_user_close_sticks() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        let running = ToolLine {
            done: false,
            ..read_tool_line()
        };
        let mut m = segment_msg(
            "live1",
            vec![
                MsgSegment::Thinking("bakıyorum".to_string()),
                MsgSegment::Tool(running.clone()),
            ],
            vec![running],
            "",
        );
        m.streaming = true;
        s.messages.push(m);
        s.rebuild_timeline();
    });
    for _ in 0..60 {
        tick(&mut rt);
    }
    find(&rt, "thinking-text-live1-0");
    find(&rt, "tool-row-live1-0");

    let head = find(&rt, "thinking-live1-0");
    click(&mut rt, centre(&head));
    for _ in 0..30 {
        tick(&mut rt);
    }
    assert!(
        !exists(&rt, "thinking-text-live1-0"),
        "hand-closed streaming block must close"
    );
    let mut closed = false;
    rt.update(|s: &mut AppState, _tx| closed = s.worked_closed.contains("live1:0"));
    assert!(closed, "hand close recorded in worked_closed");

    // Turn ends: the user's close still rules (no live reopen).
    rt.update(|s: &mut AppState, _tx| {
        if let Some(m) = s.messages.iter_mut().find(|m| m.id == "live1") {
            m.streaming = false;
        }
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    assert!(
        !exists(&rt, "thinking-text-live1-0"),
        "finished block keeps the user's close"
    );

    // Explicit reopen on the finished block sticks via worked_open.
    let head = find(&rt, "thinking-live1-0");
    click(&mut rt, centre(&head));
    for _ in 0..30 {
        tick(&mut rt);
    }
    find(&rt, "thinking-text-live1-0");
}

/// Default-open tier matrix: live trailing block opens; the preference
/// opens finished messages only (never a still-streaming message's
/// earlier blocks or an older streaming-flagged row).
#[test]
fn thinking_default_open_matrix() {
    assert!(
        thinking_default_open(true, true, true, false),
        "live trailing"
    );
    assert!(
        !thinking_default_open(true, false, true, false),
        "live earlier block"
    );
    assert!(
        !thinking_default_open(true, true, false, false),
        "older streaming row"
    );
    assert!(
        thinking_default_open(false, true, true, true),
        "finished + pref"
    );
    assert!(
        thinking_default_open(false, false, false, true),
        "finished + pref, any block"
    );
    assert!(
        !thinking_default_open(false, true, true, false),
        "finished, pref off"
    );
    assert!(
        !thinking_default_open(true, false, true, true),
        "pref must not open live mid-turn blocks"
    );
}

/// With `default_open_thinking` on, a finished message's thinking block
/// starts open (no click), and a hand close still wins via
/// `worked_closed` (tri-state order unchanged).
#[test]
fn finished_thinking_block_starts_open_with_pref_and_user_close_wins() {
    let mut rt = Runtime::new(
        AppState::new(),
        chat_view,
        (1280.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(1.0 / 60.0);
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.rune_prefs.default_open_thinking = true;
        s.messages.push(segment_msg(
            "done1",
            vec![
                MsgSegment::Thinking("bitmiş düşünme".to_string()),
                MsgSegment::Tool(read_tool_line()),
                MsgSegment::Text("cevap".to_string()),
            ],
            vec![read_tool_line()],
            "cevap",
        ));
        s.rebuild_timeline();
    });
    for _ in 0..60 {
        tick(&mut rt);
    }
    // No click: the preference alone opens the finished block.
    find(&rt, "thinking-text-done1-0");
    find(&rt, "tool-row-done1-0");

    // Hand close: recorded in worked_closed and sticks over the pref.
    // Retry-aim like the segment-order test (a press landing mid-settle
    // misses); break as soon as the close is recorded so a landed press
    // is never toggled back open.
    let mut closed = false;
    for _ in 0..6 {
        if closed {
            break;
        }
        let head = find(&rt, "thinking-done1-0");
        click(&mut rt, centre(&head));
        for _ in 0..60 {
            tick(&mut rt);
        }
        rt.update(|s: &mut AppState, _tx| closed = s.worked_closed.contains("done1:0"));
    }
    assert!(closed, "hand close recorded in worked_closed");
    assert!(
        !exists(&rt, "thinking-text-done1-0"),
        "worked_closed must outrank the pref default"
    );
    assert!(!exists(&rt, "tool-row-done1-0"));
}

/// Timeline scroll spec follows the `chat_stick_bottom` preference:
/// on = stick-to-bottom, off = the plain default spec.
#[test]
fn timeline_scroll_spec_follows_stick_bottom_pref() {
    let mut s = AppState::new();
    s.rune_prefs.chat_stick_bottom = true;
    assert_eq!(timeline_scroll_spec(&s), ScrollSpec::stick_bottom());
    assert!(timeline_scroll_spec(&s).stick_bottom);

    s.rune_prefs.chat_stick_bottom = false;
    assert_eq!(timeline_scroll_spec(&s), ScrollSpec::default());
    assert!(
        !timeline_scroll_spec(&s).stick_bottom,
        "pref off must not stick"
    );
}

/// Empty timeline with a bot selected: hero bound, starter chips copied
/// from the right panel's "Dene" card and personalized by bot name;
/// pressing a chip fills the composer like the panel does.
#[test]
fn empty_timeline_shows_starter_chips_and_hero() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    find(&rt, "empty-state-hero");
    find(&rt, "empty-starters");
    let heading = find(&rt, "empty-starters-heading");
    assert_eq!(heading.text.as_deref(), Some("Araştırmacı ile ilk işin:"));
    find(&rt, "empty-prompt-0");
    find(&rt, "empty-prompt-1");
    find(&rt, "empty-prompt-2");

    let chip = find(&rt, "empty-prompt-0");
    click(&mut rt, centre(&chip));
    let mut draft = String::new();
    rt.update(|s: &mut AppState, _tx| draft = s.draft.text.clone());
    assert_eq!(draft, "Son yaptığın işi özetle");
}

/// Image attachment without a decoded thumbnail (server history shape)
/// renders the name+size fallback and no thumbnail element.
#[test]
fn image_attachment_without_thumb_falls_back_to_label() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.messages.push(ChatMsg {
            id: "u-att".to_string(),
            bot_id: "bot-1".to_string(),
            role: kumo_proto::MessageRole::User,
            text: String::new(),
            segments: Vec::new(),
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: vec![kumo_proto::AttachmentDto {
                id: "att-1".to_string(),
                bot_id: Some("bot-1".to_string()),
                message_id: None,
                filename: "pic.png".to_string(),
                rel_path: "artifacts/uploads/att-1/pic.png".to_string(),
                content_type: Some("image/png".to_string()),
                size_bytes: 2048,
                created_at: String::new(),
            }],
            created_at: "2026-12-12T10:00:00".to_string(),
            send_error: None,
        });
        s.rebuild_timeline();
    });
    for _ in 0..30 {
        tick(&mut rt);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains("pic.png"))),
        "name+size fallback rendered"
    );
    assert!(
        !exists(&rt, "att-thumb-att-1"),
        "no thumbnail element without decoded bytes"
    );
}

/// Sending a pasted/picked image decodes its thumbnail at send time,
/// keyed by the upload id the sent row carries.
#[test]
fn image_attachment_thumb_decodes_at_send() {
    let img = image::DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
        4,
        4,
        image::Rgb([200u8, 30, 30]),
    ));
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    img.write_with_encoder(encoder).expect("png encodes");

    let mut s = AppState::new();
    s.load_demo();
    s.attach_bytes("pic.png", Some("image/png"), png);
    let local_id = s.draft_attachments[0].local_id.clone();
    s.apply_upload_finished(
        &local_id,
        Ok(kumo_proto::AttachmentDto {
            id: "up-1".to_string(),
            bot_id: Some("bot-1".to_string()),
            message_id: None,
            filename: "pic.png".to_string(),
            rel_path: "artifacts/uploads/up-1/pic.png".to_string(),
            content_type: Some("image/png".to_string()),
            size_bytes: 123,
            created_at: String::new(),
        }),
    );
    // Demo opens with bot-1 busy; clear it so the send goes out instead of queueing.
    s.busy_bot = None;
    s.draft.text = "şuna bak".to_string();
    s.send_or_queue_draft();
    assert!(
        s.attachment_thumbs.contains_key("up-1"),
        "thumbnail decoded and keyed by upload id"
    );
}

fn message_dto(id: &str, bot_id: &str, text: &str) -> kumo_proto::MessageDto {
    kumo_proto::MessageDto {
        id: id.to_string(),
        bot_id: bot_id.to_string(),
        role: kumo_proto::MessageRole::Assistant,
        content_text: text.to_string(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        token_count: 0,
        is_pruned: false,
        raw_artifact_path: None,
        attachments: Vec::new(),
        created_at: "2026-12-12T10:00:00".to_string(),
    }
}

fn completed_envelope(bot_id: &str, turn_id: &str, text: &str) -> kumo_proto::EventEnvelope {
    kumo_proto::EventEnvelope {
        event_id: 42,
        bot_id: Some(bot_id.to_string()),
        kind: kumo_proto::EventKind::TurnCompleted {
            turn_id: turn_id.to_string(),
            usage: None,
            message: message_dto(&format!("m-{turn_id}"), bot_id, text),
        },
        created_at: String::new(),
    }
}

fn tiny_png_bytes() -> Vec<u8> {
    let img = image::DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
        4,
        4,
        image::Rgb([200u8, 30, 30]),
    ));
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    img.write_with_encoder(encoder).expect("png encodes");
    png
}

fn clear_demo_busy(s: &mut AppState) {
    s.busy_bot = None;
    s.busy_turn = None;
    s.busy_since = None;
}

/// Cross-bot stamp: bot B starting while bot A is busy restamps for B,
/// and A's completion never feeds worked_secs from B's clock nor
/// clears B's stamp.
#[test]
fn cross_bot_stamp_restamps_and_never_feeds_other_bot() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-a".to_string(),
        user_message_id: String::new(),
    });
    s.apply_text_delta("bot-1", "turn-a", "a");
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-a".to_string()), 100.0))
    );

    // Bot B starts its own turn while A is still busy: the stamp now
    // belongs to B and starts at B's second.
    s.last_poll_secs = 120.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-2".to_string(),
        turn_id: "turn-b".to_string(),
        user_message_id: String::new(),
    });
    assert_eq!(
        s.busy_since,
        Some(("bot-2".to_string(), Some("turn-b".to_string()), 120.0)),
        "B's stamp starts from B, not from A's send"
    );
    assert_eq!(s.busy_elapsed_secs("bot-1"), None);
    assert_eq!(s.busy_elapsed_secs("bot-2"), Some(0.0));

    // A completes against B's stamp: no worked_secs is fed, and B's
    // stamp/busy survive A's completion untouched.
    s.last_poll_secs = 150.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-a", "a"));
    let a = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-a"))
        .expect("A's streaming row");
    assert_eq!(a.worked_secs, None, "A must not inherit B's elapsed time");
    assert_eq!(
        s.busy_since,
        Some(("bot-2".to_string(), Some("turn-b".to_string()), 120.0))
    );
    assert!(s.is_bot_busy("bot-2"));

    // B completes on its own clock: 160 - 120 = 40 worked seconds.
    s.apply_text_delta("bot-2", "turn-b", "b");
    s.last_poll_secs = 160.0;
    s.apply_envelope(completed_envelope("bot-2", "turn-b", "b"));
    let b = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-b"))
        .expect("B's streaming row");
    assert_eq!(b.worked_secs, Some(40));
    assert_eq!(s.busy_since, None);
}

/// Queue drain: the promoted draft's turn starts its own clock at the
/// drain second, so its worked_secs measures only its own turn.
#[test]
fn queue_drain_restamps_for_the_next_turn() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.draft.text = "bir".to_string();
    s.send_or_queue_draft();
    s.draft.text = "iki".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.queue.len(), 1, "second draft queued behind the busy bot");

    s.last_poll_secs = 105.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-1".to_string(),
        user_message_id: String::new(),
    });
    s.apply_text_delta("bot-1", "turn-1", "x");

    s.last_poll_secs = 130.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-1", "x"));
    assert!(s.queue.is_empty(), "drain promoted the queued draft");
    assert!(s.is_bot_busy("bot-1"));
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), None, 130.0)),
        "drained turn restamps anonymously at the drain second"
    );

    s.apply_text_delta("bot-1", "turn-2", "y");
    s.last_poll_secs = 140.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-2", "y"));
    let second = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-2"))
        .expect("second turn row");
    assert_eq!(
        second.worked_secs,
        Some(10),
        "second turn measures from its own stamp, not the first send"
    );
}

/// A turn whose first envelope is a tool call (or a thought fragment)
/// binds busy + stamp exactly like the text-delta fallback, and the
/// completion feeds worked_secs from that stamp.
#[test]
fn tool_first_envelope_binds_busy_and_stamp() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 50.0;
    s.apply_tool_start("bot-1", "turn-t", "read", "dosya.txt");
    assert!(s.is_bot_busy("bot-1"));
    assert_eq!(s.busy_turn.as_deref(), Some("turn-t"));
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-t".to_string()), 50.0))
    );

    s.last_poll_secs = 58.0;
    s.apply_tool_result("bot-1", "turn-t", "read", "içerik", false);
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-t".to_string()), 50.0)),
        "tool result keeps the running stamp"
    );

    s.last_poll_secs = 62.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-t", "bitti"));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-t"))
        .expect("tool-first streaming row");
    assert_eq!(m.worked_secs, Some(12), "tool-first turn feeds worked_secs");

    // Thought fragments take the same early path (the branch returns
    // before the regular tool push) and must bind busy too.
    s.last_poll_secs = 70.0;
    s.apply_tool_start("bot-1", "turn-th", "thought", "{\"summary\":\"hmm\"}");
    assert!(s.is_bot_busy("bot-1"));
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-th".to_string()), 70.0))
    );
}

/// MessagesLoaded during a live turn: the DTO reload carries no
/// turn/streaming information, so it cannot prove the turn ended —
/// the busy triple and the stamp are preserved untouched, worked
/// keys of replaced rows are still pruned, and a later delta
/// continues the original clock (completion measures from the
/// original start, not the reload second).
#[test]
fn messages_loaded_during_live_turn_preserves_busy_and_prunes_worked_keys() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-9".to_string(),
        user_message_id: String::new(),
    });
    s.apply_text_delta("bot-1", "turn-9", "parça");
    let local_id = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-9"))
        .expect("streaming row")
        .id
        .clone();
    s.worked_open.insert(format!("{local_id}:0"));

    // Another bot's reload never touches bot-1's stamp.
    s.apply_client_event(crate::state::ClientEvent::MessagesLoaded {
        bot_id: "bot-2".to_string(),
        messages: vec![message_dto("srv-b2", "bot-2", "merhaba")],
    });
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-9".to_string()), 100.0))
    );
    assert!(s.is_bot_busy("bot-1"));

    // The stamped bot's own reload replaces its streaming row with
    // finished-looking history: busy + stamp survive the reload.
    s.worked_open.insert("srv-1:0".to_string());
    s.last_poll_secs = 120.0;
    s.apply_client_event(crate::state::ClientEvent::MessagesLoaded {
        bot_id: "bot-1".to_string(),
        messages: vec![message_dto("srv-1", "bot-1", "tamam")],
    });
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-9".to_string()), 100.0)),
        "reload during a live turn keeps the original stamp"
    );
    assert!(s.is_bot_busy("bot-1"), "reload keeps the busy bot");
    assert_eq!(
        s.busy_turn.as_deref(),
        Some("turn-9"),
        "reload keeps the busy turn"
    );
    assert!(
        !s.worked_open.contains(&format!("{local_id}:0")),
        "worked key of the replaced row pruned"
    );
    assert!(
        s.worked_open.contains("srv-1:0"),
        "worked key of the surviving row kept"
    );

    // A post-reload delta continues the original clock: completion
    // measures from the original 100 s start, not the reload second.
    s.last_poll_secs = 140.0;
    s.apply_text_delta("bot-1", "turn-9", "devam");
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-9".to_string()), 100.0)),
        "delta after reload keeps the original stamp"
    );
    s.last_poll_secs = 150.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-9", "devam"));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-9") && !m.streaming)
        .expect("completed post-reload row");
    assert_eq!(
        m.worked_secs,
        Some(50),
        "worked_secs measures from the original start across the reload"
    );
    assert_eq!(
        s.busy_since, None,
        "the real completion still clears the stamp"
    );
}

/// Cancel with no bound turn id (send stamped the bot, `TurnStarted`
/// never arrived) still counts as a match and drains the queue.
#[test]
fn cancel_without_busy_turn_clears_and_drains() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.draft.text = "bir".to_string();
    s.send_or_queue_draft();
    s.draft.text = "iki".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.busy_turn, None, "send alone binds no turn id");

    s.last_poll_secs = 115.0;
    s.apply_turn_cancelled("bot-1", "turn-x");
    assert!(s.queue.is_empty(), "cancel drains the queued draft");
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), None, 115.0)),
        "drained draft restamps anonymously at the cancel second"
    );
    assert!(s.is_bot_busy("bot-1"));
}

/// SendFailed unsticks the busy triple the send set (and retains the
/// payload for retry).
#[test]
fn send_failed_clears_busy_and_stamp() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.draft.text = "selam".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.busy_since, Some(("bot-1".to_string(), None, 100.0)));

    s.apply_client_event(crate::state::ClientEvent::SendFailed {
        bot_id: "bot-1".to_string(),
        content: "selam".to_string(),
        attachment_ids: Vec::new(),
        error: "boom".to_string(),
    });
    assert_eq!(s.busy_since, None);
    assert!(!s.is_bot_busy("bot-1"));
    assert_eq!(s.failed_sends.len(), 1);
}

/// TurnError clears the busy triple and, like completion, drains the
/// queue so the next draft is not stranded behind the failed turn.
#[test]
fn turn_error_clears_busy_and_drains_queue() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.draft.text = "bir".to_string();
    s.send_or_queue_draft();
    s.draft.text = "iki".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.queue.len(), 1);

    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-1".to_string(),
        user_message_id: String::new(),
    });
    s.apply_text_delta("bot-1", "turn-1", "x");

    s.last_poll_secs = 118.0;
    s.apply_envelope(kumo_proto::EventEnvelope {
        event_id: 7,
        bot_id: Some("bot-1".to_string()),
        kind: kumo_proto::EventKind::TurnError {
            turn_id: "turn-1".to_string(),
            error: "patladı".to_string(),
        },
        created_at: String::new(),
    });
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-1"))
        .expect("error row");
    // The error rides the `send_error` slot (rendered as the row's
    // danger line), never pasted into the streamed answer text.
    let err = m
        .send_error
        .as_deref()
        .expect("turn error recorded on the row");
    assert!(err.contains("patladı"), "problem on the error line: {err}");
    assert!(
        err.contains("tekrar dene"),
        "fix on the error line: {err}"
    );
    assert_eq!(m.text, "x", "error not pasted into the answer text");
    assert!(s.queue.is_empty(), "error drains the queued draft");
    assert_eq!(s.busy_since, Some(("bot-1".to_string(), None, 118.0)));
    assert!(s.is_bot_busy("bot-1"));
}

/// The poll helper behind the reduced-motion counter fix: the
/// displayed whole second rolls exactly at integer boundaries.
#[test]
fn busy_displayed_second_rolls_at_whole_seconds() {
    let mut s = AppState::new();
    assert_eq!(s.busy_displayed_second(), None);
    s.busy_since = Some(("bot-1".to_string(), None, 100.0));
    s.last_poll_secs = 105.0;
    assert_eq!(s.busy_displayed_second(), Some(5));
    s.last_poll_secs = 105.9;
    assert_eq!(s.busy_displayed_second(), Some(5));
    s.last_poll_secs = 106.0;
    assert_eq!(s.busy_displayed_second(), Some(6));
}

/// Empty timeline: the 28 pt presence strip is reserved while idle
/// (hero/chips never shift when presence arrives) and replaced by the
/// presence row itself while busy.
#[test]
fn empty_timeline_reserves_presence_strip() {
    let mut rt = runtime();
    rt.update(|s: &mut AppState, _tx| {
        s.load_demo();
        s.messages.clear();
        s.timeline.clear();
        s.busy_bot = None;
        s.busy_turn = None;
    });
    for _ in 0..40 {
        tick(&mut rt);
    }
    let reserve_rect = find(&rt, "turn-presence-reserve").rect;
    assert!(!exists(&rt, "turn-presence"), "no presence row while idle");

    rt.update(|s: &mut AppState, _tx| {
        s.busy_bot = Some("bot-1".to_string());
        s.busy_since = Some(("bot-1".to_string(), None, 0.0));
        s.last_poll_secs = 20.0;
    });
    for _ in 0..40 {
        tick(&mut rt);
    }
    let presence_rect = find(&rt, "turn-presence").rect;
    // The retained reserve element may linger in the harness element
    // list after the swap; the contract is geometric: the presence row
    // lands exactly on the strip the reserve held, so nothing shifts.
    assert_eq!(
        presence_rect, reserve_rect,
        "presence row takes the reserved strip exactly"
    );
}

/// Clearing a chat drops that bot's decoded thumbnails and worked
/// toggles, sparing the other bots' entries.
#[test]
fn clear_chat_prunes_thumbs_and_worked_keys() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);
    s.attach_bytes("pic.png", Some("image/png"), tiny_png_bytes());
    let local_id = s.draft_attachments[0].local_id.clone();
    s.apply_upload_finished(
        &local_id,
        Ok(kumo_proto::AttachmentDto {
            id: "up-1".to_string(),
            bot_id: Some("bot-1".to_string()),
            message_id: None,
            filename: "pic.png".to_string(),
            rel_path: "artifacts/uploads/up-1/pic.png".to_string(),
            content_type: Some("image/png".to_string()),
            size_bytes: 123,
            created_at: String::new(),
        }),
    );
    s.draft.text = "şuna bak".to_string();
    s.send_or_queue_draft();
    assert!(
        s.attachment_thumbs.contains_key("up-1"),
        "thumb decoded at send"
    );

    s.messages.push(segment_msg(
        "wmsg",
        vec![MsgSegment::Text("x".to_string())],
        Vec::new(),
        "x",
    ));
    let mut other = segment_msg(
        "b2msg",
        vec![MsgSegment::Text("y".to_string())],
        Vec::new(),
        "y",
    );
    other.bot_id = "bot-2".to_string();
    s.messages.push(other);
    s.worked_open.insert("wmsg:0".to_string());
    s.worked_closed.insert("wmsg:0".to_string());
    s.worked_open.insert("b2msg:0".to_string());

    s.clear_chat("bot-1");
    assert!(
        !s.attachment_thumbs.contains_key("up-1"),
        "cleared bot's thumbnail dropped"
    );
    assert!(
        !s.worked_open.contains("wmsg:0"),
        "cleared row's open key pruned"
    );
    assert!(
        !s.worked_closed.contains("wmsg:0"),
        "cleared row's closed key pruned"
    );
    assert!(
        s.worked_open.contains("b2msg:0"),
        "other bot's key untouched"
    );
}

/// Drag-and-drop (`attach_paths`) derives the image MIME from the
/// extension, so the dropped file's thumbnail decodes at send like a
/// picker handle's.
#[test]
fn dropped_image_path_derives_mime_and_decodes_thumb() {
    let path = std::env::temp_dir().join(format!("kumo-drop-thumb-{}-ok.png", std::process::id()));
    std::fs::write(&path, tiny_png_bytes()).expect("temp png written");

    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);
    s.attach_paths(std::slice::from_ref(&path));
    assert_eq!(
        s.draft_attachments[0].content_type.as_deref(),
        Some("image/png"),
        "extension-derived MIME rides the draft attachment"
    );
    let local_id = s.draft_attachments[0].local_id.clone();
    s.apply_upload_finished(
        &local_id,
        Ok(kumo_proto::AttachmentDto {
            id: "up-drop".to_string(),
            bot_id: Some("bot-1".to_string()),
            message_id: None,
            filename: "ok.png".to_string(),
            rel_path: "artifacts/uploads/up-drop/ok.png".to_string(),
            content_type: Some("image/png".to_string()),
            size_bytes: 123,
            created_at: String::new(),
        }),
    );
    s.draft.text = "şuna bak".to_string();
    s.send_or_queue_draft();
    let _ = std::fs::remove_file(&path);
    assert!(
        s.attachment_thumbs.contains_key("up-drop"),
        "dropped image decoded its thumbnail at send"
    );
}

/// An oversize handle is rejected by its known size before any bytes
/// are read: the valid PNG header inside a >32 MiB file never reaches
/// the decoder and no thumbnail is cached.
#[test]
fn oversize_image_handle_never_decodes_a_thumb() {
    let path = std::env::temp_dir().join(format!("kumo-drop-thumb-{}-big.png", std::process::id()));
    std::fs::write(&path, tiny_png_bytes()).expect("temp png written");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("temp png reopens");
    file.set_len(crate::avatar::photo::MAX_PICK_BYTES as u64 + 1)
        .expect("sparse extension succeeds");
    drop(file);

    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);
    s.attach_paths(std::slice::from_ref(&path));
    let local_id = s.draft_attachments[0].local_id.clone();
    s.apply_upload_finished(
        &local_id,
        Ok(kumo_proto::AttachmentDto {
            id: "up-big".to_string(),
            bot_id: Some("bot-1".to_string()),
            message_id: None,
            filename: "big.png".to_string(),
            rel_path: "artifacts/uploads/up-big/big.png".to_string(),
            content_type: Some("image/png".to_string()),
            size_bytes: 123,
            created_at: String::new(),
        }),
    );
    s.draft.text = "şuna bak".to_string();
    s.send_or_queue_draft();
    let _ = std::fs::remove_file(&path);
    assert!(
        !s.attachment_thumbs.contains_key("up-big"),
        "oversize source rejected by the pre-read size gate"
    );
}

/// A second `TurnStarted` on the same bot (the previous turn's
/// terminal was missed or raced) restamps the clock for the new
/// turn instead of inheriting the old turn's start.
#[test]
fn second_turn_started_same_bot_restamps() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-1".to_string(),
        user_message_id: String::new(),
    });
    s.apply_text_delta("bot-1", "turn-1", "x");

    s.last_poll_secs = 150.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-2".to_string(),
        user_message_id: String::new(),
    });
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-2".to_string()), 150.0)),
        "second TurnStarted on the same bot restamps"
    );
    assert_eq!(s.busy_turn.as_deref(), Some("turn-2"));

    s.apply_text_delta("bot-1", "turn-2", "y");
    s.last_poll_secs = 170.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-2", "y"));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-2"))
        .expect("second turn row");
    assert_eq!(
        m.worked_secs,
        Some(20),
        "second turn measures from its own stamp"
    );
}

/// A stale turn's delta/tool envelope never overwrites the live
/// turn's stamp or `busy_turn` (out-of-order replay after a newer
/// turn started).
#[test]
fn stale_delta_never_overwrites_live_stamp() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-a".to_string(),
        user_message_id: String::new(),
    });
    s.apply_text_delta("bot-1", "turn-a", "a");

    s.last_poll_secs = 120.0;
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-b".to_string(),
        user_message_id: String::new(),
    });

    s.last_poll_secs = 130.0;
    s.apply_text_delta("bot-1", "turn-a", "stale");
    s.apply_tool_start("bot-1", "turn-a", "read", "eski.txt");
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-b".to_string()), 120.0)),
        "stale delta/tool leaves the live stamp alone"
    );
    assert_eq!(
        s.busy_turn.as_deref(),
        Some("turn-b"),
        "stale delta must not rebind busy_turn"
    );
    assert!(s.is_bot_busy("bot-1"));
}

/// A replayed completion for an older turn while a newer turn is
/// live: it neither clears the live busy triple, nor drains the
/// queue past the live turn, nor overwrites the finished row's
/// worked_secs.
#[test]
fn stale_completion_preserves_live_turn_and_queue() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.draft.text = "bir".to_string();
    s.send_or_queue_draft();
    s.draft.text = "iki".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.queue.len(), 1);

    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-1".to_string(),
        user_message_id: String::new(),
    });
    s.apply_text_delta("bot-1", "turn-1", "x");
    s.last_poll_secs = 130.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-1", "x"));
    assert!(
        s.queue.is_empty(),
        "real completion drains to the second draft"
    );
    assert_eq!(s.busy_since, Some(("bot-1".to_string(), None, 130.0)));

    // Third draft queues behind turn-2; turn-2 starts and streams.
    s.draft.text = "üç".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.queue.len(), 1);
    s.apply_client_event(crate::state::ClientEvent::TurnStarted {
        bot_id: "bot-1".to_string(),
        turn_id: "turn-2".to_string(),
        user_message_id: String::new(),
    });
    s.last_poll_secs = 140.0;
    s.apply_text_delta("bot-1", "turn-2", "y");

    // Replayed completion for turn-1 arrives during turn-2.
    s.last_poll_secs = 160.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-1", "x"));
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-2".to_string()), 130.0)),
        "stale completion leaves the live stamp alone"
    );
    assert_eq!(s.busy_turn.as_deref(), Some("turn-2"));
    assert!(s.is_bot_busy("bot-1"));
    assert_eq!(
        s.queue.len(),
        1,
        "stale completion must not drain past the live turn"
    );

    let first = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-1"))
        .expect("first turn row");
    assert_eq!(
        first.worked_secs,
        Some(30),
        "replayed completion must not overwrite the finished row's worked_secs"
    );

    // The live turn's own completion still clears and drains.
    s.last_poll_secs = 170.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-2", "y"));
    let second = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-2") && !m.streaming)
        .expect("second turn row");
    assert_eq!(second.worked_secs, Some(40));
    assert!(
        s.queue.is_empty(),
        "live completion drains the queued draft"
    );
}

/// Cancel in the pre-start window (`busy_turn` still None): a stale
/// cancel for the previous turn must not clear a stamp already bound
/// to the new turn — but a cancel naming the stamped turn still
/// clears and drains.
#[test]
fn stale_cancel_in_new_turn_window_preserves_busy_and_stamp() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.draft.text = "bir".to_string();
    s.send_or_queue_draft();
    s.draft.text = "iki".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.queue.len(), 1);
    assert_eq!(s.busy_turn, None, "send alone binds no turn id");

    // The new turn is already bound into the stamp while busy_turn
    // is still None (the window #5 guards); an old cancel lands here.
    s.busy_since = Some(("bot-1".to_string(), Some("turn-new".to_string()), 110.0));
    s.last_poll_secs = 120.0;
    s.apply_turn_cancelled("bot-1", "turn-old");
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-new".to_string()), 110.0)),
        "stale cancel preserves the new turn's stamp"
    );
    assert!(
        s.is_bot_busy("bot-1"),
        "stale cancel preserves the busy bot"
    );
    assert_eq!(s.queue.len(), 1, "stale cancel must not drain");

    // A cancel naming the stamped turn clears and drains normally.
    s.last_poll_secs = 130.0;
    s.apply_turn_cancelled("bot-1", "turn-new");
    assert!(
        s.queue.is_empty(),
        "matching cancel drains the queued draft"
    );
    assert_eq!(s.busy_since, Some(("bot-1".to_string(), None, 130.0)));
}

/// Result-first tool envelope (start missed/reordered): binds busy +
/// stamp like the delta fallback and records a done tool line the
/// completion then measures.
#[test]
fn result_first_tool_envelope_binds_busy_and_stamp() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 50.0;
    s.apply_tool_result("bot-1", "turn-r", "read", "içerik", false);
    assert!(s.is_bot_busy("bot-1"));
    assert_eq!(s.busy_turn.as_deref(), Some("turn-r"));
    assert_eq!(
        s.busy_since,
        Some(("bot-1".to_string(), Some("turn-r".to_string()), 50.0))
    );
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-r"))
        .expect("result-first streaming row");
    assert_eq!(m.tools.len(), 1, "result recorded as its own tool line");
    assert!(m.tools[0].done, "result-first line is already done");
    assert_eq!(m.tools[0].name, "read");
    assert_eq!(m.tools[0].output, "içerik");

    s.last_poll_secs = 62.0;
    s.apply_envelope(completed_envelope("bot-1", "turn-r", "bitti"));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-r"))
        .expect("completed result-first row");
    assert_eq!(
        m.worked_secs,
        Some(12),
        "result-first turn feeds worked_secs"
    );
}

/// Stop with no bound turn (local clear branch): the queue drains
/// locally instead of stranding behind a turn no terminal envelope
/// will ever close.
#[test]
fn stop_turn_without_bound_turn_drains_queue_locally() {
    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);

    s.last_poll_secs = 100.0;
    s.draft.text = "bir".to_string();
    s.send_or_queue_draft();
    s.draft.text = "iki".to_string();
    s.send_or_queue_draft();
    assert_eq!(s.queue.len(), 1);
    assert_eq!(s.busy_turn, None);

    s.last_poll_secs = 115.0;
    s.stop_turn();
    assert!(s.queue.is_empty(), "local stop drains the queued draft");
    assert!(s.is_bot_busy("bot-1"), "drained draft is the new busy turn");
    assert_eq!(s.busy_since, Some(("bot-1".to_string(), None, 115.0)));
}

/// Gutter liveness follows the newest *streaming* row of the bot:
/// a finished row above it does not steal the live gutter.
#[test]
fn gutter_live_is_newest_streaming_row() {
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();

    let mut streaming = segment_msg("g-stream", vec![], vec![], "");
    streaming.streaming = true;
    s.messages.push(streaming);
    // A finished row lands above (newer than) the streaming row.
    s.messages
        .push(segment_msg("g-done", vec![], vec![], "bitti"));

    assert!(
        newest_streaming_is(&s, "bot-1", "g-stream"),
        "streaming row keeps the live gutter under a finished row"
    );
    assert!(
        !newest_streaming_is(&s, "bot-1", "g-done"),
        "finished row never takes the live gutter"
    );

    // A newer streaming row takes over; the older one goes still.
    let mut newer = segment_msg("g-stream2", vec![], vec![], "");
    newer.streaming = true;
    s.messages.push(newer);
    assert!(newest_streaming_is(&s, "bot-1", "g-stream2"));
    assert!(!newest_streaming_is(&s, "bot-1", "g-stream"));
    assert!(
        !newest_streaming_is(&s, "bot-2", "g-stream2"),
        "other bot never matches"
    );
}

/// Picker handles (`attach_file_handles`): a path-backed handle
/// carries no MIME of its own, so the image type is derived from
/// the name extension and the thumbnail decodes at send like the
/// drag-and-drop path.
#[test]
fn attach_file_handles_derives_mime_and_decodes_thumb() {
    let path =
        std::env::temp_dir().join(format!("kumo-handle-thumb-{}-ok.png", std::process::id()));
    std::fs::write(&path, tiny_png_bytes()).expect("temp png written");

    let mut s = AppState::new();
    s.load_demo();
    clear_demo_busy(&mut s);
    let handle = rune::FileHandle::from_path(path.clone());
    s.attach_file_handles(std::slice::from_ref(&handle));
    assert_eq!(s.draft_attachments.len(), 1);
    assert_eq!(
        s.draft_attachments[0].content_type.as_deref(),
        Some("image/png"),
        "handle MIME derived from the filename extension"
    );
    let local_id = s.draft_attachments[0].local_id.clone();
    s.apply_upload_finished(
        &local_id,
        Ok(kumo_proto::AttachmentDto {
            id: "up-handle".to_string(),
            bot_id: Some("bot-1".to_string()),
            message_id: None,
            filename: "ok.png".to_string(),
            rel_path: "artifacts/uploads/up-handle/ok.png".to_string(),
            content_type: Some("image/png".to_string()),
            size_bytes: 123,
            created_at: String::new(),
        }),
    );
    s.draft.text = "şuna bak".to_string();
    s.send_or_queue_draft();
    let _ = std::fs::remove_file(&path);
    assert!(
        s.attachment_thumbs.contains_key("up-handle"),
        "handle-sourced image decoded its thumbnail at send"
    );
}
