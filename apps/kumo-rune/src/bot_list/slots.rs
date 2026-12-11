use super::*;

/// Avatar slot: calls the avatar line's still renderer
/// (crate::avatar::render::bot_avatar_el). Body/color/mood resolution uses
/// the avatar line's resolve_* helpers over BotAppearance fields.
pub fn avatar_slot(bot: &BotProfile, s: &AppState, theme: &UiTheme, size: f32) -> El {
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
    el()
        .key(format!("avatar-{}", bot.id))
        .size(size, size)
        // A squircle, not a circle: one radius token for every avatar size.
        .radius(radius::SHEET)
        .fill(theme.inset)
        .center()
        .child(
            canvas(crate::avatar::gloss::gloss_shape(size, gloss_color(rgb), (-0.08 * size, -0.08 * size)))
            .size(size, size)
            .absolute(0.0, 0.0),
        )
        .child(crate::avatar::render::bot_avatar_el(&def, size, rgb, state, mood))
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

fn slot_photo_tile(
    bot: &BotProfile,
    rgb: crate::avatar::color::Rgb,
    size: f32,
    key: String,
) -> El {
    el()
        .key(key)
        .size(size, size)
        .radius(radius::SHEET)
        .fill(crate::avatar::color::to_rune_color(rgb))
        .center()
        .child(
            text(slot_initial(bot))
                .font(ts::TITLE)
                .color(crate::avatar::color::to_rune_color(
                    crate::avatar::color::auto_eye_color(rgb),
                )),
        )
}

/// Gloss tinted from the bot body: body rgb mixed 25% toward white.
fn gloss_color(rgb: crate::avatar::color::Rgb) -> rune::Color {
    crate::avatar::color::to_rune_color(crate::avatar::color::mix(rgb, [255, 255, 255], 0.25))
}

/// Poll-ticked pose variant: renders the pose stored by
/// AppState::tick_live_avatars (state.live_poses) without stepping;
/// falls back to the still slot when no pose exists yet.
pub fn avatar_slot_pose(bot: &BotProfile, s: &AppState, theme: &UiTheme, size: f32) -> El {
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
    let Some(pose) = s.live_poses.get(&bot.id) else {
        return avatar_slot(bot, s, theme, size);
    };
    let pose = *pose;
    // Reduced motion: render the still pose (no animated marks/blink) even
    // though a live pose exists; the tick also freezes LiveAvatar poses.
    let body = if s.effective_reduced_motion() {
        let mood = crate::avatar::definition::AvatarMood::resolve(bot.appearance.mood.as_deref());
        crate::avatar::render::bot_avatar_el(&def, size, rgb, bot_avatar_state(bot, s), mood)
    } else {
        crate::avatar::render::bot_avatar_live_el(&def, size, rgb, &pose, s.last_poll_secs, false)
    };
    el()
        .key(format!("avatar-live-{}", bot.id))
        .size(size, size)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .on_pointer_move_local({
            let bot_id = bot.id.clone();
            move |s: &mut AppState, p, tx| {
                s.avatar_boxes.insert(
                    bot_id.clone(),
                    (p.window_x - p.x, p.window_y - p.y, p.w, p.h),
                );
                tx.live_only();
                tx.request_poll();
            }
        })
        .center()
        .child(
            canvas(crate::avatar::gloss::gloss_shape(size, gloss_color(rgb), (-0.08 * size, -0.08 * size)))
            .size(size, size)
            .absolute(0.0, 0.0),
        )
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
    } else if s.avatar_blocked_until.get(&bot.id).copied().unwrap_or(f64::NEG_INFINITY) > now {
        AvatarState::Blocked
    } else if s.avatar_done_until.get(&bot.id).copied().unwrap_or(f64::NEG_INFINITY) > now {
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
/// LiveAvatar::gaze_for_pointer + set_pointer_gaze.
pub fn tick_live_avatar(
    live: &mut LiveAvatar,
    bot: &BotProfile,
    s: &AppState,
    now_secs: f64,
    dt_secs: f32,
) -> Pose {
    let mood = AvatarMood::resolve(bot.appearance.mood.as_deref());
    live.transition_to(bot_avatar_state(bot, s), mood, now_secs);
    live.step(dt_secs, now_secs)
}

/// Live variant of avatar_slot: steps the avatar, then renders one frame
/// with crate::avatar::render::bot_avatar_live_el.
pub fn avatar_slot_live(
    bot: &BotProfile,
    s: &AppState,
    theme: &UiTheme,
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
    let pose = tick_live_avatar(live, bot, s, now_secs, dt_secs);
    el()
        .key(format!("avatar-live-{}", bot.id))
        .size(size, size)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .center()
        .child(crate::avatar::render::bot_avatar_live_el(
            &def, size, rgb, &pose, now_secs, live.reduced_motion,
        ))
}
