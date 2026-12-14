use super::preview::{preview_pose, preview_seed, PREVIEW_STATE_CHIPS};
use super::*;

fn test_theme() -> UiTheme {
    UiTheme::new(false)
}

#[test]
fn gorunum_body_picker_builds() {
    // Picker inşası smoke: her hücrede 36pt thumbnail yolu panic'siz koşar.
    let s = AppState::new();
    let _picker = body_picker(&s, &test_theme());
}

#[test]
fn gorunum_preview_builds_for_preview_states() {
    let theme = test_theme();
    for value in [
        None,
        Some(AvatarState::Idle),
        Some(AvatarState::Thinking),
        Some(AvatarState::Working),
        Some(AvatarState::Waiting),
        Some(AvatarState::Blocked),
        Some(AvatarState::Done),
    ] {
        let mut s = AppState::new();
        s.appearance_preview_state = value;
        s.last_poll_secs = 12.5;
        let _tile = preview(&s, &theme);
    }
    // Reduced-motion yolu da aynı confidence ile kurulur.
    let mut s = AppState::new();
    s.appearance_preview_state = Some(AvatarState::Working);
    s.reduced_motion_system = true;
    let _tile = preview(&s, &theme);
}

#[test]
fn gorunum_preview_pose_deterministic() {
    let a = preview_pose(
        "bot-1",
        "cloud",
        AvatarState::Thinking,
        AvatarMood::Neutral,
        3.0,
        false,
        None,
    );
    let b = preview_pose(
        "bot-1",
        "cloud",
        AvatarState::Thinking,
        AvatarMood::Neutral,
        3.0,
        false,
        None,
    );
    assert_eq!(a, b);
    assert_eq!(a.dots, 1.0);
    assert_ne!(preview_seed("bot-1", "cloud"), preview_seed("bot-1", "cat"));
    assert_ne!(
        preview_seed("bot-1", "cloud"),
        preview_seed("bot-2", "cloud")
    );
}

/// Chip gaze weight is honoured: a half-weight sprung gaze (live follow
/// mid-flight) blends halfway instead of snapping to the full look.
#[test]
fn gorunum_preview_pose_honours_gaze_weight() {
    let full = preview_pose(
        "bot-1",
        "cloud",
        AvatarState::Idle,
        AvatarMood::Neutral,
        3.0,
        false,
        Some((1.0, 0.0, 1.0)),
    );
    let half = preview_pose(
        "bot-1",
        "cloud",
        AvatarState::Idle,
        AvatarMood::Neutral,
        3.0,
        false,
        Some((1.0, 0.0, 0.5)),
    );
    assert!(
        (full.gaze_x - 0.85).abs() < 1e-6,
        "full weight reaches look share: {}",
        full.gaze_x
    );
    assert!(
        half.gaze_x < full.gaze_x - 0.1,
        "half weight lags: {} vs {}",
        half.gaze_x,
        full.gaze_x
    );
}

#[test]
fn gorunum_preview_state_chips_set_field() {
    assert_eq!(PREVIEW_STATE_CHIPS.len(), 7);
    assert_eq!(PREVIEW_STATE_CHIPS[0].0, "Canlı");
    assert_eq!(PREVIEW_STATE_CHIPS[0].1, None);
    let pinned: Vec<AvatarState> = PREVIEW_STATE_CHIPS.iter().filter_map(|(_, v)| *v).collect();
    assert_eq!(pinned.len(), 6);
    for st in [
        AvatarState::Idle,
        AvatarState::Thinking,
        AvatarState::Working,
        AvatarState::Waiting,
        AvatarState::Blocked,
        AvatarState::Done,
    ] {
        assert!(pinned.contains(&st), "çip alanı {st:?} durumunu kapsamalı");
    }
    // Çip on_press yolu alanı yazar (kaydetmez); burada alan geçişi kilitlenir.
    let mut s = AppState::new();
    assert_eq!(s.appearance_preview_state, None);
    for (_, value) in PREVIEW_STATE_CHIPS {
        s.appearance_preview_state = value;
        assert_eq!(s.appearance_preview_state, value);
    }
}

#[test]
fn gorunum_shuffle_pick_stays_in_whitelist() {
    for bot in ["bot-1", "bot-2", "", "kumo-test"] {
        for secs in [0.0, 1.0, 12.34, 999.9, 1_700_000_000.0] {
            let pick = shuffle_pick(bot, secs);
            assert!(
                pick.body_id.is_empty() || APPEARANCE_BODY_IDS.contains(&pick.body_id.as_str()),
                "body whitelist dışı: {:?}",
                pick.body_id
            );
            assert!(
                pick.hue.is_none() || APPEARANCE_HUE_PRESETS.contains(&pick.hue.unwrap()),
                "hue whitelist dışı: {:?}",
                pick.hue
            );
            assert!(
                matches!(pick.mood.as_deref(), Some("neutral") | Some("happy")),
                "mood whitelist dışı: {:?}",
                pick.mood
            );
            assert_eq!(pick, shuffle_pick(bot, secs));
        }
    }
    // Geniş tohum taramasında da whitelist korunur.
    for i in 0..256 {
        let pick = shuffle_pick("bot-x", i as f64 / 7.0);
        assert!(pick.body_id.is_empty() || APPEARANCE_BODY_IDS.contains(&pick.body_id.as_str()));
        assert!(pick.hue.is_none() || APPEARANCE_HUE_PRESETS.contains(&pick.hue.unwrap()));
        assert!(matches!(
            pick.mood.as_deref(),
            Some("neutral") | Some("happy")
        ));
    }
}

fn render_section_view(s: &AppState, cx: &mut rune::Cx<AppState>) -> El {
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit = std::sync::Arc::new(theme.kit());
    render_section(s, &kit, &theme)
}

/// The section is the avatar popover body now: it keeps every picker
/// subsection but carries no outer "Görünüm" heading of its own — the
/// popover supplies the title.
#[test]
fn gorunum_section_is_popover_body_without_outer_heading() {
    use rune::{ElementInfo, Env, Runtime};

    let mut s = AppState::new();
    s.load_demo();
    let mut rt = Runtime::new(s, render_section_view, (800.0, 1200.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    let elements: Vec<ElementInfo> = rt.elements();
    for key in [
        "appearance-section",
        "appearance-body",
        "appearance-mood",
        "appearance-bodies",
        "appearance-hues",
        "appearance-image-row",
    ] {
        assert!(
            elements.iter().any(|e| e.key.as_deref() == Some(key)),
            "subsection key {key} survives in the popover body"
        );
    }
    assert!(
        !elements
            .iter()
            .any(|e| e.text.as_deref() == Some("Görünüm")),
        "no outer Görünüm heading repeats inside the popover body"
    );
}
