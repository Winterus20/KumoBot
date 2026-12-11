//! Bot list sidebar (280px, design/spec.md section 3.2): search, new chat,
//! bot rows with live avatar slot, thread rows, Tools section, and the
//! clear-chat confirmation card (destructive actions always ask first).

use kumo_proto::BotProfile;
use rune::{col, el, icon, row, text, El, SystemMaterial, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::avatar::definition::AvatarMood;
use crate::avatar::live::LiveAvatar;
use crate::avatar::motion::{AvatarState, Pose};
use crate::icons;
use crate::mot;
use crate::state::{AppState, RailTab, UiCommand};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

mod slots;

pub use slots::{avatar_slot, avatar_slot_pose, bot_avatar_state, tick_live_avatar};
#[allow(unused_imports)]
pub use slots::avatar_slot_live;


/// Busy presence dot (design tokens: avatar-working-dot): 8pt success
/// dot pinned at the avatar's bottom-right corner, breathing while
/// the bot works; static under reduced motion.
fn working_dot(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let alpha = if s.effective_reduced_motion() {
        0.8
    } else {
        (0.62 + 0.28 * (s.last_poll_secs * 2.856).sin()) as f32
    };
    el()
        .key(format!("bot-working-dot-{}", bot.id))
        .pin(None, None, Some(3.0), Some(3.0))
        .size(8.0, 8.0)
        .radius(4.0)
        .fill(with_alpha(theme.success, alpha.clamp(0.35, 0.95)))
        .border(1.5, theme.surface)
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
    let avatar_cell: El = if busy {
        el()
            .key(format!("avatar-wrap-{}", bot.id))
            .size(52.0, 52.0)
            .child(avatar_slot_pose(bot, s, theme, 52.0))
            .child(working_dot(bot, s, theme))
    } else {
        avatar_slot_pose(bot, s, theme, 52.0)
    };
    // Single-line row (user call 2026-12-11): name only — no last-message
    // preview, no clock. Busy state rides the avatar's own animation.
    let mut right = col().gap(4.0);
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
        .h(hit::XL)
        .px(10.0)
        .gap(12.0)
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
        .child(avatar_cell)
        .child(
            col()
                .grow(1.0)
                // Taffy's automatic min-width (the truncated texts' own
                // min-content) would hold this column at its widest line and
                // push the approval badge past the row fill onto the
                // canvas; the explicit zero restores the shrink so the name
                // ellipsizes inside the row instead.
                .min_w(0.0)
                .child(text(bot.name.clone()).font(ts::TITLE).color(theme.text).truncate()),
        )
        .child(right)
        // Trailing disclosure chevron: invisible at rest, it fades in on the
        // row hover token while the row is hovered or keyboard-focused
        // (group_opacity/group_motion on the hover_group above); the down
        // glyph turns to point right, into the chat. It always reserves its
        // 14pt box, so the reveal never reflows the badge column.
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
                    Button::new("Yeni Bot")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| {
                            st.open_bot_create();
                        })
                        .build(kit)
                        .key("bot-list-create"),
                )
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

    if filtered.is_empty() && s.bots.is_empty() {
        out = out
            .child(
                text("Henüz bot yok")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            )
            .child(
                Button::new("İlk botu oluştur")
                    .variant(ButtonVariant::Submit)
                    .on_press(|st: &mut AppState| {
                        st.open_bot_create();
                    })
                    .build(kit)
                    .key("bot-list-create-empty"),
            );
    } else if filtered.is_empty() {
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
    // Scrim only outside the panel's footprint (see the right-panel
    // drawer): a full-window scrim under the panel closed the drawer
    // on taps anywhere in its non-interactive areas.
    let scrim_w = (win_w - drawer_w).max(0.0);
    col()
        .key("bot-drawer-overlay")
        .absolute(0.0, 0.0)
        .w(win_w)
        .h(win_h)
        .child(
            el()
                .key("bot-drawer-scrim")
                .absolute(drawer_w, 0.0)
                .size(scrim_w, win_h)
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
                .on_press(|_st: &mut AppState| {})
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

#[cfg(test)]
mod avatar_hover_tests {
    use super::*;
    use rune::{Cx, Env, Runtime};
    use std::sync::Arc;

    fn list_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = Arc::new(theme.kit());
        render(s, &kit, &theme)
    }

    fn test_bot() -> BotProfile {
        BotProfile {
            id: "bot-1".to_string(),
            name: "Alpha".to_string(),
            role: kumo_proto::BotRole::Primary,
            provider: kumo_proto::ProviderKind::OpenAiCompat,
            model: "demo-model".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: true,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            appearance: kumo_proto::BotAppearance {
                body_id: "cloud".to_string(),
                hue: None,
                custom_color: None,
                mood: None,
                image_data_url: None,
            },
            created_at: "2026-12-09T09:00:00".to_string(),
            updated_at: "2026-12-09T09:12:00".to_string(),
        }
    }

    /// Pointer-level regression (user-verified miss): hovering an idle,
    /// unselected bot's slot must feed box+hover through the real handler
    /// (the still fallback slot used to drop the handler entirely), and
    /// the hovered bot must then follow the pointer on tick.
    #[test]
    fn hover_over_slot_wakes_idle_bot_and_gaze_follows() {
        let mut s = AppState::new();
        s.bots.push(test_bot());
        let mut rt = Runtime::new(s, list_view, (280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let rect = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("avatar-live-bot-1"))
            .expect("avatar slot laid out")
            .rect;
        let (cx, cy) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_move(cx, cy);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.avatar_hover_bot.as_deref(),
            Some("bot-1"),
            "slot handler set hover"
        );
        let box_ = rt.state.avatar_boxes["bot-1"];
        assert!(
            (box_.2 - 52.0).abs() < 1.0 && (box_.3 - 52.0).abs() < 1.0,
            "slot box {box_:?}"
        );
        // Pointer slides right inside the 2x reach. The harness Runtime
        // carries no poll hook, so ticks are driven manually (Rune's own
        // poll scheduling is core-tested); the window pointer feed is
        // set here because this slim view has no root handler.
        rt.state.pointer_window = Some((cx + 24.0, cy));
        for i in 0..=20 {
            rt.state.tick_live_avatars(40.0 + f64::from(i) * 0.05);
        }
        let pose = rt.state.live_poses["bot-1"];
        assert!(pose.gaze_x > 0.15, "hovered idle bot gazes right: {}", pose.gaze_x);
    }

    #[test]
    fn working_bot_shows_pulse_dot() {
        let mut s = AppState::new();
        s.bots.push(test_bot());
        s.busy_bot = Some("bot-1".to_string());
        let mut rt = Runtime::new(s, list_view, (280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.elements().iter().any(|e| e.key.as_deref() == Some("bot-working-dot-bot-1")),
            "busy bot shows working dot"
        );
    }
}

