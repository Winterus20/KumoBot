//! Bot list sidebar (280px, design/spec.md section 3.2): search, new chat,
//! bot rows with live avatar slot, thread rows, Tools section, and the
//! clear-chat confirmation card (destructive actions always ask first).

use kumo_proto::BotProfile;
use rune::tok::type_;
use rune::{col, el, row, text, El, SystemMaterial, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::avatar::definition::AvatarMood;
use crate::avatar::live::LiveAvatar;
use crate::avatar::motion::{AvatarState, Pose};
use crate::mot;
use crate::state::{AppState, RailTab};
use crate::theme::{body_style, with_alpha, UiTheme};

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
    let rgb = crate::avatar::definition::resolve_body_color(hue, &def.id, &bot.id);
    let mood = crate::avatar::definition::AvatarMood::resolve(bot.appearance.mood.as_deref());
    let state = bot_avatar_state(bot, s);
    el()
        .key(format!("avatar-{}", bot.id))
        .size(size, size)
        .radius(size / 2.0)
        .fill(theme.inset)
        .center()
        .child(crate::avatar::render::bot_avatar_el(&def, size, rgb, state, mood))
}

/// Poll-ticked pose variant: renders the pose stored by
/// AppState::tick_live_avatars (state.live_poses) without stepping;
/// falls back to the still slot when no pose exists yet.
pub fn avatar_slot_pose(bot: &BotProfile, s: &AppState, theme: &UiTheme, size: f32) -> El {
    let Some(pose) = s.live_poses.get(&bot.id) else {
        return avatar_slot(bot, s, theme, size);
    };
    let body_id = if bot.appearance.body_id.is_empty() {
        None
    } else {
        Some(bot.appearance.body_id.as_str())
    };
    let def = crate::avatar::definition::resolve_body(body_id);
    let hue = bot.appearance.hue.map(|h| h as f32);
    let rgb = crate::avatar::definition::resolve_body_color(hue, &def.id, &bot.id);
    el()
        .key(format!("avatar-live-{}", bot.id))
        .size(size, size)
        .radius(size / 2.0)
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
        .child(crate::avatar::render::bot_avatar_live_el(
            &def,
            size,
            rgb,
            pose,
            s.last_poll_secs,
            false,
        ))
}

/// State shown for a bot row, from live AppState facts.
fn bot_avatar_state(bot: &BotProfile, s: &AppState) -> AvatarState {
    if s.pending_approval_count(Some(&bot.id)) > 0 {
        AvatarState::Waiting
    } else if s.is_bot_busy(&bot.id) {
        AvatarState::Working
    } else {
        AvatarState::Idle
    }
}

/// One live-avatar poll step for a bot: eases state/mood (420 ms blend),
/// advances cursor-follow easing and returns this frame's pose. Called by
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
    let rgb = crate::avatar::definition::resolve_body_color(hue, &def.id, &bot.id);
    let pose = tick_live_avatar(live, bot, s, now_secs, dt_secs);
    el()
        .key(format!("avatar-live-{}", bot.id))
        .size(size, size)
        .radius(size / 2.0)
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
        right = right.child(text(time).font(type_::MONO_CAPTION).color(theme.text_faint));
    }
    if pending > 0 {
        right = right.child(
            el()
                .key(format!("bot-approval-badge-{}", bot.id))
                .size(20.0, 20.0)
                .radius(10.0)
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
                        .font(type_::MONO_CAPTION)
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
        .h(52.0)
        .px(8.0)
        .gap(10.0)
        .radius(6.0)
        .fill(fill)
        // Pointer feedback (docs/14-motion-plan.md slice 2): theme.hover_fill
        // on the hover token, so the row tints in and out instead of showing
        // nothing under the pointer.
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .center_y()
        .on_press({
            let id = bot.id.clone();
            move |st: &mut AppState| st.select_bot(&id)
        })
        .child(avatar_slot_pose(bot, s, theme, 32.0))
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(bot.name.clone()).font(type_::TITLE).color(theme.text).truncate())
                .child(
                    text(preview)
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .truncate(),
                ),
        )
        .child(right)
}

fn thread_rows(s: &AppState, theme: &UiTheme) -> El {
    let mut out = col().key("threads").gap(2.0).px(8.0);
    for (i, name) in s.threads.iter().enumerate() {
        let selected = s.selected_thread == i;
        let fill = if selected {
            theme.selected_fill
        } else {
            with_alpha(theme.text, 0.0)
        };
        let mut r = row()
            .key(format!("thread-{i}"))
            .role("button")
            .label(name.clone())
            .focusable(true)
            .w_full()
            .h(32.0)
            .px(10.0)
            .gap(8.0)
            .radius(6.0)
            .fill(fill)
            // Same hover token as the bot rows above.
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .center_y()
            .on_press(move |st: &mut AppState| st.selected_thread = i)
            .child(text(name.clone()).font(type_::LABEL).color(theme.text).truncate());
        if i == 0 {
            r = r.child(
                el()
                    .size(34.0, 18.0)
                    .radius(9.0)
                    .fill(theme.accent)
                    .center()
                    .child(
                        text("Ana")
                            .font(type_::MONO_CAPTION)
                            .color(theme.accent_fg),
                    ),
            );
        }
        out = out.child(r);
    }
    out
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
        .radius(8.0)
        .fill(theme.card)
        .border(1.0, theme.border)
        .child(text("Konuşmayı temizle").font(type_::TITLE).color(theme.text))
        .child(
            text(format!("{name} konuşması arşivlenecek. Emin misiniz?"))
                .font(body_style())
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
        .fill(with_alpha(theme.sidebar_fill, 0.55))
        .system_material(SystemMaterial::Sidebar)
        .clip_x()
        .child(
            row()
                .key("bot-search-row")
                .w_full()
                .h(36.0)
                .px(10.0)
                .radius(6.0)
                .fill(theme.card)
                .border(1.0, theme.border)
                .center_y()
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
                        .key("bot-search-input"),
                ),
        )
        .child(
            Button::new("Yeni sohbet")
                .variant(ButtonVariant::Submit)
                .on_press(|st: &mut AppState| st.new_thread())
                .build(kit),
        )
        .child(text("Botlar").font(type_::SECTION).color(theme.text_secondary));

    if filtered.is_empty() {
        out = out
            .child(
                text("Sonuç bulunamadı")
                    .font(type_::LABEL)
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
        out = out.child(thread_rows(s, theme));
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

    out.child(text("Araçlar").font(type_::SECTION).color(theme.text_secondary))
        .child(
            Button::new("Eklentiler")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| st.tab = RailTab::Plugins)
                .build(kit),
        )
        .child(el().grow(1.0))
}
