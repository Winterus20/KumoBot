//! Bot list sidebar (280px, design/spec.md section 3.2): search, new chat,
//! bot rows with live avatar slot, thread rows, Tools section, and the
//! clear-chat confirmation card (destructive actions always ask first).

use kumo_proto::BotProfile;
use rune::{canvas, col, el, icon, row, text, El, SystemMaterial, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::avatar::definition::AvatarMood;
use crate::avatar::live::LiveAvatar;
use crate::avatar::motion::{AvatarState, Pose};
use crate::icons;
use crate::mot;
use crate::state::{AppState, RailTab, UiCommand};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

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

fn bot_row(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let selected = s.selected_bot.as_deref() == Some(bot.id.as_str());
    let fill = if selected {
        theme.selected_fill
    } else {
        with_alpha(theme.text, 0.0)
    };
    let pending = s.pending_approval_count(Some(&bot.id));
    let busy = s.is_bot_busy(&bot.id);
    let mut preview = s.last_preview(&bot.id);
    if busy && !preview.is_empty() {
        preview = format!("{preview} · çalışıyor");
    }
    if preview.is_empty() && busy {
        preview = "çalışıyor…".to_string();
    }
    let mut right = col().gap(4.0);
    let time = s.last_time_label(&bot.id);
    if !time.is_empty() {
        right = right.child(text(time).font(ts::CAPTION).color(theme.text_faint));
    }
    if pending > 0 {
        right = right.child(
            el()
                .key(format!("bot-approval-badge-{}", bot.id))
                .size(20.0, 20.0)
                .radius(radius::ROW)
                .fill(theme.danger)
                .center()
                // The badge appears and disappears with the approval queue:
                // Rune's default presence fade is SETTLE itself, so naming the
                // pair keeps the entrance and makes the exit 32 % shorter
                // (measured: opacity 0.81 / 0.06 at +0.10 s / +0.20 s, gone by
                // 1.2 s; the unnamed default was 0.86 / 0.16).
                .transition(Transition::opacity().springs(mot::pair(mot::settle())))
                .child(
                    text(format!("{pending}"))
                        .font(ts::CAPTION)
                        .color(theme.card),
                ),
        );
    }
    row()
        .key(format!("bot-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .focusable(true)
        .w_full()
        .h(hit::LG)
        .px(8.0)
        .gap(10.0)
        .radius(radius::ROW)
        .fill(fill)
        .focus_ring(FOCUS_RING_WIDTH, -FOCUS_RING_OFFSET, theme.focus_ring)
        // Rows mount and unmount with the bot list (first load, filter, delete):
        // a short settle pair fades them instead of popping them in one frame.
        .transition(Transition::opacity().springs(mot::pair(mot::settle())))
        // Pointer feedback (docs/14-motion-plan.md slice 2): theme.hover_fill
        // on the hover token, so the row tints in and out instead of showing
        // nothing under the pointer.
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        // The trailing chevron below reveals with this group (and with
        // keyboard focus on the row), so no AppState hover field is needed.
        .hover_group()
        .center_y()
        .on_press({
            let id = bot.id.clone();
            move |st: &mut AppState| {
                st.select_bot(&id);
                // Choosing a bot dismisses the narrow drawer (no-op wide).
                st.bot_drawer_open = false;
            }
        })
        .child(avatar_slot_pose(bot, s, theme, 32.0))
        .child(
            col()
                .grow(1.0)
                // Taffy's automatic min-width (the truncated texts' own
                // min-content) would hold this column at its widest line and
                // push the time/approval column past the row fill onto the
                // canvas; the explicit zero restores the shrink so the name
                // and preview ellipsize inside the row instead.
                .min_w(0.0)
                .gap(2.0)
                .child(text(bot.name.clone()).font(ts::TITLE).color(theme.text).truncate())
                .child(
                    text(preview)
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .truncate(),
                ),
        )
        .child(right)
        // Trailing disclosure chevron: invisible at rest, it fades in on the
        // row hover token while the row is hovered or keyboard-focused
        // (group_opacity/group_motion on the hover_group above); the down
        // glyph turns to point right, into the chat. It always reserves its
        // 14pt box, so the reveal never reflows the time/badge column.
        .child(
            icon(&icons::CHEVRON_DOWN, 14.0)
                .color(theme.text_faint)
                .icon_rotation(-std::f32::consts::FRAC_PI_2)
                .group_opacity(0.0, 1.0)
                .group_motion(mot::hover(), mot::hover()),
        )
}

fn clear_confirm(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let bot_id = s.clear_confirm_bot.clone().unwrap_or_default();
    let name = s
        .bots
        .iter()
        .find(|b| b.id == bot_id)
        .map(|b| b.name.clone())
        .unwrap_or_default();
    col()
        .key("clear-confirm")
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(radius::CARD)
        .fill(theme.raised)
        .border(1.0, theme.border)
        .shadow(6.0, 20.0, theme.shadow_color())
        .child(text("Konuşmayı temizle").font(ts::TITLE).color(theme.text))
        .child(
            text(format!("{name} konuşması arşivlenecek. Emin misiniz?"))
                .font(ts::BODY)
                .color(theme.text_secondary)
                .wrap(),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Vazgeç")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.clear_confirm_bot = None)
                        .build(kit),
                )
                .child(
                    Button::new("Konuşmayı temizle")
                        .variant(ButtonVariant::Danger)
                        .on_press({
                            let id = bot_id.clone();
                            move |st: &mut AppState| {
                                st.clear_chat(&id);
                                st.clear_confirm_bot = None;
                            }
                        })
                        .build(kit),
                ),
        )
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let q = s.search_query.trim().to_lowercase();
    let filtered: Vec<&BotProfile> = s
        .bots
        .iter()
        .filter(|b| {
            q.is_empty()
                || b.name.to_lowercase().contains(&q)
                || s.last_preview(&b.id).to_lowercase().contains(&q)
        })
        .collect();

    // Width lock (pin cb9bbfa): see rail.rs — as a row child with auto
    // flex-basis, Taffy takes the basis from the definite .w(280) and
    // min_w/max_w clamp the final size to exactly 280; shrink_by(0.0)
    // keeps flex-shrink 0 (a positive factor would lower an automatic
    // min-width, place.rs). The growing chat column (grow = flex:
    // 1 1 0 upstream) therefore receives only the leftover space and
    // can never squeeze this sidebar. clip_x() keeps any wide row
    // content from painting outside the 280 box.
    let mut out = col()
        .key("botlist")
        .w(280.0)
        .min_w(280.0)
        .max_w(280.0)
        .shrink_by(0.0)
        .h_full()
        .px(12.0)
        .py(12.0)
        .gap(10.0)
        // Same chrome step as the rail; the seam between them is the rail's
        // `border_strong` hairline.
        .fill(theme.canvas)
        .system_material(SystemMaterial::Sidebar)
        .clip_x()
        .child(
            row()
                .key("bot-search-row")
                .w_full()
                .h(hit::SM)
                .px(10.0)
                // On the near-black chrome the search field is the one control
                // that has to read as a field: it takes the surface step.
                .radius(radius::ROW)
                .fill(theme.surface)
                .border(1.0, theme.border)
                .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
                .center_y()
                .gap(8.0)
                .child(icon(&icons::MAGNIFYING_GLASS, 16.0).color(theme.text_faint))
                .child(
                    TextInput::new(&s.search_edit)
                        .width(None)
                        .placeholder("Bot ara…")
                        .label("Bot ara")
                        // Task-11: the model accessor is what makes the editor
                        // focusable at all (Rune takes focus on a text field only
                        // with `input.access.is_some()`, focus/query.rs:191);
                        // without it the field is `focusable: false` in `--tree`.
                        .on_edit(|st: &mut AppState| &mut st.search_edit)
                        .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.search_query = st.search_edit.text.clone();
                        })
                        .build(kit)
                        .key("bot-search-input")
                        // The field box's own automatic min-width (its content
                        // min-content) blocks shrinking, and rune leaves
                        // flex-shrink 0 by default, so the row's icon plus this
                        // 100 %-wide field overflow the 280 sidebar past its
                        // padding (measured to the clip edge at x=419 in the
                        // 1920x1020 screenshot); explicit min 0 plus shrink
                        // settles the field to the space the row has left.
                        .min_w(0.0)
                        .shrink(),
                ),
        )
        .child(
            row()
                .key("bot-list-header")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("Botlar").font(ts::MICRO).color(theme.text_secondary))
                .child(el().grow(1.0))
                .child(
                    Button::new("Botları yenile")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| {
                            st.send_command(UiCommand::LoadBots);
                        })
                        .build(kit)
                        .key("bot-list-refresh"),
                ),
        );

    if filtered.is_empty() {
        out = out
            .child(
                text("Sonuç bulunamadı")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            )
            .child(
                Button::new("Aramayı temizle")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.search_edit.text.clear();
                        st.search_edit.anchor = 0;
                        st.search_edit.focus = 0;
                        st.search_query.clear();
                    })
                    .build(kit),
            );
    } else {
        for bot in filtered {
            out = out.child(bot_row(bot, s, theme));
        }
    }

    let selected_id = s.selected_bot.clone();
    if let Some(sel) = &selected_id {

        if s.clear_confirm_bot.as_deref() == Some(sel.as_str()) {
            out = out.child(clear_confirm(s, kit, theme));
        } else {
            out = out.child(
                Button::new("Konuşmayı temizle…")
                    .variant(ButtonVariant::Ghost)
                    .on_press({
                        let id = sel.clone();
                        move |st: &mut AppState| st.clear_confirm_bot = Some(id.clone())
                    })
                    .build(kit),
            );
        }
    }

    out.child(text("Araçlar").font(ts::MICRO).color(theme.text_secondary))
        .child(
            Button::new("Eklentiler")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| st.tab = RailTab::Plugins)
                .build(kit),
        )
        .child(el().grow(1.0))
}

/// Narrow-mode bot drawer: full-window scrim (tap closes) + left panel of
/// width min(320, win_w-48) reusing the inline list render content.
/// Opened from the header bot pill in narrow mode only; a bot selection
/// inside closes it (bot_row on_press). Wide layouts keep the inline list.
pub fn drawer_overlay(s: &AppState, kit: &Kit, theme: &UiTheme, win_w: f32, win_h: f32) -> El {
    let drawer_w = (win_w - 48.0).clamp(0.0, 320.0);
    col()
        .key("bot-drawer-overlay")
        .absolute(0.0, 0.0)
        .w(win_w)
        .h(win_h)
        .child(
            el()
                .key("bot-drawer-scrim")
                .absolute(0.0, 0.0)
                .size(win_w, win_h)
                .fill(rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.45 })
                .on_press(|st: &mut AppState| st.bot_drawer_open = false),
        )
        .child(
            col()
                .key("bot-drawer-panel")
                .absolute(0.0, 0.0)
                .w(drawer_w)
                .h_full()
                // A floating layer (level 4): it covers the shell, so it takes
                // the lighter overlay tone, an edge hairline and a shadow.
                .fill(theme.overlay)
                .border_sides([0.0, 1.0, 0.0, 0.0], theme.border)
                .shadow(8.0, 32.0, theme.shadow_color())
                .child(
                    row()
                        .key("bot-drawer-header")
                        .w_full()
                        .px(12.0)
                        .py(8.0)
                        .gap(8.0)
                        .center_y()
                        .child(text("Botlar").font(ts::MICRO).color(theme.text_secondary))
                        .child(el().grow(1.0))
                        .child(
                            el()
                                .key("bot-drawer-close")
                                .role("button")
                                .label("Bot listesini kapat")
                                .help("Bot listesini kapat")
                                .focusable(true)
                                .size(hit::MD, hit::MD)
                                .radius(radius::ROW)
                                .center()
                                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                                .on_press(|st: &mut AppState| st.bot_drawer_open = false)
                                .child(icon(&icons::CIRCLE_X, 20.0).color(theme.text_secondary)),
                        ),
                )
                .child(
                    col()
                        .key("bot-drawer-body")
                        .grow(1.0)
                        .min_h(0.0)
                        .child(render(s, kit, theme)),
                ),
        )
}