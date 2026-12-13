use super::*;

/// Chat-surface avatar slot (header pill, message gutter, empty state,
/// presence row): renders the poll-ticked live pose
/// (`AppState::live_poses`, produced by `tick_live_avatars` for the
/// selected/busy bot) only when the caller asks for a live slot
/// (`live`) and avatar motion is on; every other caller gets the still
/// frame in the same box. The timeline gutter passes live only for the
/// newest streaming row — finished messages render still so a whole
/// transcript never breathes in peripheral vision — while the header
/// pill, the presence row and the empty-state hero stay live.
/// Deliberately NO pointer handler: these surfaces animate from the
/// tick (Thinking/Working poses) but never gaze at the pointer;
/// hover-gaze stays on the left-panel rows via `avatar_slot_pose`
/// only. Body/color/mood resolution uses the avatar line's resolve_*
/// helpers over BotAppearance fields. No plate fill: the body floats
/// on the surface behind it (the dark inset squircle was removed at
/// user request, Grok/MausBot style); photo/initial tiles keep theirs.
pub fn avatar_slot(bot: &BotProfile, s: &AppState, _theme: &UiTheme, size: f32, live: bool) -> El {
    let body_id = if bot.appearance.body_id.is_empty() {
        None
    } else {
        Some(bot.appearance.body_id.as_str())
    };
    let def = crate::avatar::definition::resolve_body(body_id);
    let hue = bot.appearance.hue.map(|h| h as f32);
    let rgb = crate::avatar::definition::resolve_body_color_ex(
        bot.appearance.custom_color.as_deref(),
        hue,
        &def.id,
        &bot.id,
    );
    if slot_has_photo(bot) {
        if let Some(img) = s.photo_image(&bot.id) {
            return el()
                .key(format!("avatar-{}", bot.id))
                .size(size, size)
                .radius(radius::SHEET)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fill);
        }
        return slot_photo_tile(bot, rgb, size, format!("avatar-{}", bot.id));
    }
    let mood = crate::avatar::definition::AvatarMood::resolve(bot.appearance.mood.as_deref());
    let state = bot_avatar_state(bot, s);
    // Live pose only on live slots and only when motion is on: the
    // caller keeps finished rows still even while a pose is ticked for
    // the bot. Reduced motion stops here too: `avatar_motion_off` is
    // the combined OS + user-preference flag.
    let body = match s.live_poses.get(&bot.id) {
        Some(pose) if live && !s.avatar_motion_off() => crate::avatar::render::bot_avatar_live_el(
            &def,
            size,
            rgb,
            pose,
            s.last_poll_secs,
            false,
        ),
        _ => crate::avatar::render::bot_avatar_el(&def, size, rgb, state, mood),
    };
    el().key(format!("avatar-{}", bot.id))
        .size(size, size)
        // A squircle, not a circle: one radius token for every avatar size.
        .radius(radius::SHEET)
        .center()
        .child(body)
}

/// The bot's identity colours as a readable (fill, ink) pair over its
/// resolved body colour — the same resolution the avatar slot paints, so the
/// bubble, send button and selected row wear the bot's own colour.
pub fn bot_identity_pair(bot: &BotProfile) -> (rune::Color, rune::Color) {
    let body_id = if bot.appearance.body_id.is_empty() {
        None
    } else {
        Some(bot.appearance.body_id.as_str())
    };
    let def = crate::avatar::definition::resolve_body(body_id);
    let rgb = crate::avatar::definition::resolve_body_color_ex(
        bot.appearance.custom_color.as_deref(),
        bot.appearance.hue.map(|h| h as f32),
        &def.id,
        &bot.id,
    );
    crate::avatar::color::identity_pair(rgb)
}

/// The selected bot's identity ground (darkened pair fill), falling back to
/// the global accent when no bot is selected — for tinted selection washes
/// on non-bot surfaces (command palette pill).
pub fn bot_accent_or(s: &AppState, theme: &UiTheme) -> rune::Color {
    s.selected_bot_profile()
        .map(|b| bot_identity_pair(b).0)
        .unwrap_or(theme.accent)
}

/// Interim photo stand-in (WP-F replaces it with the decoded image): a bot
/// with a stored data URL shows its initial on the body color instead of
/// the generated body.
fn slot_has_photo(bot: &BotProfile) -> bool {
    bot.appearance
        .image_data_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty())
}

fn slot_initial(bot: &BotProfile) -> String {
    bot.name
        .chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_string())
}

fn slot_photo_tile(bot: &BotProfile, rgb: crate::avatar::color::Rgb, size: f32, key: String) -> El {
    el().key(key)
        .size(size, size)
        .radius(radius::SHEET)
        .fill(crate::avatar::color::to_rune_color(
            crate::avatar::color::matte(rgb),
        ))
        .center()
        .child(
            text(slot_initial(bot))
                .font(ts::TITLE)
                .color(crate::avatar::color::to_rune_color(
                    crate::avatar::color::auto_eye_color(crate::avatar::color::matte(rgb)),
                )),
        )
}

/// Poll-ticked pose variant: renders the pose stored by
/// AppState::tick_live_avatars (state.live_poses) without stepping;
/// falls back to the still slot when no pose exists yet.
pub fn avatar_slot_pose(bot: &BotProfile, s: &AppState, _theme: &UiTheme, size: f32) -> El {
    let body_id = if bot.appearance.body_id.is_empty() {
        None
    } else {
        Some(bot.appearance.body_id.as_str())
    };
    let def = crate::avatar::definition::resolve_body(body_id);
    let hue = bot.appearance.hue.map(|h| h as f32);
    let rgb = crate::avatar::definition::resolve_body_color_ex(
        bot.appearance.custom_color.as_deref(),
        hue,
        &def.id,
        &bot.id,
    );
    if slot_has_photo(bot) {
        if let Some(img) = s.photo_image(&bot.id) {
            return el()
                .key(format!("avatar-live-{}", bot.id))
                .size(size, size)
                .radius(radius::SHEET)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fill);
        }
        return slot_photo_tile(bot, rgb, size, format!("avatar-live-{}", bot.id));
    }
    // No live pose yet (idle, unselected bot) or avatar motion off: render
    // the still frame in this same slot el so the pointer handler below
    // still reports hover+box — falling back to avatar_slot drops the
    // handler, and an idle bot could then never wake on hover.
    let body = match s.live_poses.get(&bot.id) {
        Some(pose) if !s.avatar_motion_off() => crate::avatar::render::bot_avatar_live_el(
            &def,
            size,
            rgb,
            pose,
            s.last_poll_secs,
            false,
        ),
        _ => {
            let mood =
                crate::avatar::definition::AvatarMood::resolve(bot.appearance.mood.as_deref());
            crate::avatar::render::bot_avatar_el(&def, size, rgb, bot_avatar_state(bot, s), mood)
        }
    };
    el().key(format!("avatar-live-{}", bot.id))
        .size(size, size)
        .radius(radius::SHEET)
        .on_pointer_move_local({
            let bot_id = bot.id.clone();
            move |s: &mut AppState, p, tx| {
                s.avatar_boxes.insert(
                    bot_id.clone(),
                    (p.window_x - p.x, p.window_y - p.y, p.w, p.h),
                );
                s.avatar_hover_bot = Some(bot_id.clone());
                tx.live_only();
                tx.request_poll();
            }
        })
        .center()
        .child(body)
}

/// State shown for a bot row, from live AppState facts. Priority:
/// Waiting (pending approval) > Blocked (denied pulse) > Done (busy->idle
/// pulse) > busy (Thinking until its first streaming text, then Working)
/// > Idle. `now` is the poll clock (s.last_poll_secs).
pub fn bot_avatar_state(bot: &BotProfile, s: &AppState) -> AvatarState {
    let now = s.last_poll_secs;
    if s.pending_approval_count(Some(&bot.id)) > 0 {
        AvatarState::Waiting
    } else if s
        .avatar_blocked_until
        .get(&bot.id)
        .copied()
        .unwrap_or(f64::NEG_INFINITY)
        > now
    {
        AvatarState::Blocked
    } else if s
        .avatar_done_until
        .get(&bot.id)
        .copied()
        .unwrap_or(f64::NEG_INFINITY)
        > now
    {
        AvatarState::Done
    } else if s.is_bot_busy(&bot.id) {
        if s.messages.iter().any(|m| m.bot_id == bot.id && m.streaming) {
            AvatarState::Working
        } else {
            AvatarState::Thinking
        }
    } else {
        AvatarState::Idle
    }
}

/// One live-avatar poll step for a bot: eases state/mood on the
/// mot::row spring track (LiveAvatar::transition_to), advances
/// cursor-follow easing and returns this frame's pose. Called by
/// AppState::tick_live_avatars (poll), which first maps the stored window
/// pointer + this bot's avatar slot box (reported by the slot's
/// on_pointer_move_local handler in avatar_slot_pose) through
/// LiveAvatar::gaze_for_pointer + set_pointer_gaze. State and mood arrive
/// precomputed so the poll path needs no BotProfile borrow (or clone) held
/// across its map mutations.
pub fn tick_live_avatar(
    live: &mut LiveAvatar,
    state: AvatarState,
    mood: crate::avatar::definition::AvatarMood,
    now_secs: f64,
    dt_secs: f32,
) -> Pose {
    live.transition_to(state, mood, now_secs);
    live.step(dt_secs, now_secs)
}

/// Live variant of avatar_slot: steps the avatar, then renders one frame
/// with crate::avatar::render::bot_avatar_live_el.
pub fn avatar_slot_live(
    bot: &BotProfile,
    s: &AppState,
    _theme: &UiTheme,
    size: f32,
    live: &mut LiveAvatar,
    now_secs: f64,
    dt_secs: f32,
) -> El {
    let body_id = if bot.appearance.body_id.is_empty() {
        None
    } else {
        Some(bot.appearance.body_id.as_str())
    };
    let def = crate::avatar::definition::resolve_body(body_id);
    let hue = bot.appearance.hue.map(|h| h as f32);
    let rgb = crate::avatar::definition::resolve_body_color_ex(
        bot.appearance.custom_color.as_deref(),
        hue,
        &def.id,
        &bot.id,
    );
    let mood = crate::avatar::definition::AvatarMood::resolve(bot.appearance.mood.as_deref());
    let pose = tick_live_avatar(live, bot_avatar_state(bot, s), mood, now_secs, dt_secs);
    el().key(format!("avatar-live-{}", bot.id))
        .size(size, size)
        .radius(radius::SHEET)
        .center()
        .child(crate::avatar::render::bot_avatar_live_el(
            &def,
            size,
            rgb,
            &pose,
            now_secs,
            live.reduced_motion,
        ))
}
