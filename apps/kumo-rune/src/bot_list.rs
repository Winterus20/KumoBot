//! Bot list sidebar (280px, design/spec.md section 3.2): search, new chat,
//! bot rows with live avatar slot, thread rows, Tools section, and the
//! clear-chat confirmation card (destructive actions always ask first).

use kumo_proto::BotProfile;
use rune::{col, el, icon, row, text, Edge, El, Side, SystemMaterial, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::avatar::live::LiveAvatar;
use crate::avatar::motion::{AvatarState, Pose};
use crate::icons;
use crate::mot;
use crate::state::{AppState, BotContextMenu, RailTab, UiCommand};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

mod slots;

#[allow(unused_imports)]
pub use slots::avatar_slot_live;
pub use slots::{
    avatar_slot, avatar_slot_pose, bot_accent_or, bot_avatar_state, bot_identity_pair,
    tick_live_avatar,
};

/// Busy presence dot (design tokens: avatar-working-dot): 8pt success
/// dot pinned at the avatar's bottom-right corner, breathing while
/// the bot works; static while avatar motion is off.
pub fn working_dot(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let alpha = if s.avatar_motion_off() {
        0.8
    } else {
        (0.62 + 0.28 * (s.last_poll_secs * 2.856).sin()) as f32
    };
    el().key(format!("bot-working-dot-{}", bot.id))
        .pin(None, None, Some(3.0), Some(3.0))
        .size(8.0, 8.0)
        .radius(radius::ROW)
        .fill(with_alpha(theme.success, alpha.clamp(0.35, 0.95)))
        .border(1.5, theme.surface)
}

fn bot_row(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let selected = s.selected_bot.as_deref() == Some(bot.id.as_str());
    let (ident, _ink) = slots::bot_identity_pair(bot);
    let fill = if selected {
        with_alpha(ident, 0.12)
    } else {
        with_alpha(theme.text, 0.0)
    };
    let pending = s.pending_approval_count(Some(&bot.id));
    let busy = s.is_bot_busy(&bot.id);
    let avatar_cell: El = if busy {
        el().key(format!("avatar-wrap-{}", bot.id))
            .size(52.0, 52.0)
            .child(avatar_slot_pose(bot, s, theme, 52.0))
            .child(working_dot(bot, s, theme))
    } else {
        avatar_slot_pose(bot, s, theme, 52.0)
    };
    // Two-line row (visual refresh 2026-12-11, supersedes the name-only
    // call): name over the last-message preview + time, so the list reads
    // as conversations instead of a settings table. While busy the preview
    // becomes the working word; the avatar dot keeps its own signal.
    let mut right = col().gap(4.0);
    if pending > 0 {
        right = right.child(
            el().key(format!("bot-approval-badge-{}", bot.id))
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
    // Taffy's automatic min-width (the truncated texts' own min-content)
    // would hold this column at its widest line and push the approval badge
    // past the row fill onto the canvas; the explicit zero restores the
    // shrink so the texts ellipsize inside the row instead.
    let mut name_col = col().grow(1.0).min_w(0.0).gap(3.0).child(
        text(bot.name.clone())
            .font(ts::TITLE)
            .color(theme.text)
            .truncate(),
    );
    let preview = if busy {
        "Çalışıyor…".to_string()
    } else {
        s.cached_preview(&bot.id)
    };
    if !preview.is_empty() {
        let time_label = if busy {
            String::new()
        } else {
            s.cached_time_label(&bot.id)
        };
        let mut prow = row().gap(6.0).center_y().child(
            el().grow(1.0).min_w(0.0).child(
                text(preview)
                    .font(ts::CAPTION)
                    .color(if busy {
                        theme.accent
                    } else {
                        theme.text_secondary
                    })
                    .truncate(),
            ),
        );
        if !time_label.is_empty() {
            prow = prow.child(text(time_label).font(ts::CAPTION).color(theme.text_faint));
        }
        name_col = name_col.child(prow);
    }
    let mut r = row()
        .key(format!("bot-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .focusable(true)
        .w_full()
        .h(hit::XL)
        .px(12.0)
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
        .press_scale(0.985)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        // The trailing chevron below reveals with this group (and with
        // keyboard focus on the row), so no AppState hover field is needed.
        .hover_group()
        .center_y()
        .on_press({
            let id = bot.id.clone();
            move |st: &mut AppState| {
                st.select_bot(&id);
                // The drawer/row is the bot entry: picking lands on that
                // bot's chat (and dismisses the narrow drawer).
                st.tab = RailTab::Chat;
                st.bot_drawer_open = false;
            }
        })
        // Right-click opens the row's context menu at the press point
        // (window points); the overlay itself is rendered from the root
        // view. Primary press/selection above is unchanged.
        .on_secondary_press({
            let id = bot.id.clone();
            move |st: &mut AppState, p, tx| {
                st.bot_context_menu = Some(BotContextMenu {
                    bot_id: id.clone(),
                    x: p.x,
                    y: p.y,
                });
                tx.focus_when_shown("bot-context-menu-clear", false);
            }
        });
    if selected {
        r = r.child(
            el().key(format!("bot-active-bar-{}", bot.id))
                .pin(Some(0.0), Some(12.0), None, Some(12.0))
                .w(3.0)
                .radius(radius::ROW)
                .fill(ident),
        );
    }
    r.child(avatar_cell)
        .child(name_col)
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
        .gap(10.0)
        .padding(16.0)
        .radius(radius::CARD)
        .fill(theme.overlay)
        .border(1.0, theme.border)
        .shadow(0.0, 16.0, theme.shadow_color())
        .child(text("Konuşmayı temizle").font(ts::TITLE).color(theme.text))
        .child(
            text(format!(
                "{name} konuşması arşivlenecek; botun hafızası korunur. Emin misiniz?"
            ))
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(el().grow(1.0))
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

/// Wide-layout clear-confirm host: since the 2026-12-11 rail merge the
/// 280pt bot list renders only as the narrow drawer, so the confirm card
/// the context menu (and palette) starts needs a wide home. It floats as
/// a card by the rail (80pt) + 12pt margin, bottom-anchored above the
/// composer zone; narrow layouts keep the in-list card (drawer render).
pub fn clear_confirm_overlay(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    win_w: f32,
    win_h: f32,
) -> El {
    let y = (win_h - 196.0).max(64.0);
    // Rail width + 12pt margin (80 collapsed -> x=92, follows the drag).
    let x = crate::rail::sidebar_width(s, win_w) + 12.0;
    col()
        .key("clear-confirm-overlay")
        .absolute(x, y)
        .w(320.0)
        .transition(
            Transition::scale(0.96)
                .combined(Transition::offset(0.0, -4.0))
                .combined(Transition::opacity())
                .springs(mot::pair(mot::popover())),
        )
        .child(clear_confirm(s, kit, theme))
}

/// Bot-row context menu overlay (header model-menu pattern: full-window
/// scrim + Popover card anchored at the press point, clamped inside the
/// window). One item — "Konuşmayı temizle" in danger ink, as text —
/// starts the existing clear-confirm card for the row's bot. Rendered
/// from the root view in both layouts, so it floats over the narrow
/// drawer too; a scrim press or Escape closes it.
pub fn context_menu_overlay(s: &AppState, theme: &UiTheme, win_w: f32, win_h: f32) -> El {
    const CARD_W: f32 = 200.0;
    // padding 6+6 + hit::SM item + 1pt borders.
    const CARD_H: f32 = 46.0;
    let Some(menu) = &s.bot_context_menu else {
        return el().key("bot-context-menu-overlay").h(0.0);
    };
    let x = menu.x.clamp(8.0, (win_w - CARD_W - 8.0).max(8.0));
    let y = menu.y.clamp(8.0, (win_h - CARD_H - 8.0).max(8.0));
    let bot_id = menu.bot_id.clone();
    col()
        .key("bot-context-menu-overlay")
        .absolute(0.0, 0.0)
        .w(win_w)
        .h(win_h)
        .child(
            el().key("bot-context-menu-scrim")
                .absolute(0.0, 0.0)
                .size(win_w, win_h)
                .fill(rune::Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.12,
                })
                .on_press(|st: &mut AppState| st.bot_context_menu = None),
        )
        .child(
            col()
                .key("bot-context-menu")
                .role("dialog")
                .label("Bot bağlam menüsü")
                .absolute(x, y)
                .w(CARD_W)
                .padding(6.0)
                .radius(radius::CARD)
                .fill(theme.overlay)
                .system_material(SystemMaterial::Popover)
                .shadow(0.0, 16.0, theme.shadow_color())
                .border(1.0, theme.border)
                .transition(
                    Transition::scale(0.96)
                        .combined(Transition::offset(0.0, -4.0))
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::popover())),
                )
                .focus_return(format!("bot-{bot_id}"))
                .on_press(|_st: &mut AppState| {})
                .child(
                    el().key("bot-context-menu-clear")
                        .role("button")
                        .label("Konuşmayı temizle")
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .w_full()
                        .h(hit::SM)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(with_alpha(theme.text, 0.0))
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .center_y()
                        .on_press({
                            let id = bot_id.clone();
                            move |st: &mut AppState| {
                                st.clear_confirm_bot = Some(id.clone());
                                st.bot_context_menu = None;
                            }
                        })
                        .child(
                            text("Konuşmayı temizle")
                                .font(ts::LABEL)
                                .color(theme.danger)
                                .truncate(),
                        ),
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
                || s.cached_preview(&b.id).to_lowercase().contains(&q)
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
                // px 2: the plain field brings its own 8pt inner padding
                // (icon lands ~10pt from the edge, one box total).
                .px(2.0)
                // On the near-black chrome the search field is the one control
                // that has to read as a field: it takes the surface step.
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.border)
                .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
                .center_y()
                .gap(8.0)
                .child(
                    TextInput::new(&s.search_edit)
                        .width(None)
                        // Plain field inside the row box: no nested input
                        // box (user pick — one surface, icon built in).
                        .plain()
                        .leading_icon(&icons::MAGNIFYING_GLASS)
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
                // Icon-only header actions (rail pattern): the full label
                // rides in the hover/focus tooltip and the accessible
                // name. hit::SM keeps the header row at its old height —
                // MD would grow the row by 12pt (theme hit::SM is the
                // tight-row icon-button step).
                .child(
                    el().key("bot-list-create")
                        .role("button")
                        .label("Yeni Bot")
                        .help("Yeni Bot")
                        .help_side(Side::Bottom)
                        .focusable(true)
                        .size(hit::SM, hit::SM)
                        .radius(radius::ROW)
                        .fill(with_alpha(theme.text, 0.0))
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .center()
                        .on_press(|st: &mut AppState| st.open_bot_create())
                        .child(icon(&icons::PLUS, 16.0).color(theme.text_secondary)),
                )
                .child(
                    el().key("bot-list-refresh")
                        .role("button")
                        .label("Botları yenile")
                        .help("Botları yenile")
                        .help_side(Side::Bottom)
                        .focusable(true)
                        .size(hit::SM, hit::SM)
                        .radius(radius::ROW)
                        .fill(with_alpha(theme.text, 0.0))
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .center()
                        .on_press(|st: &mut AppState| {
                            st.send_command(UiCommand::LoadBots);
                        })
                        .child(icon(&icons::REFRESH, 16.0).color(theme.text_secondary)),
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

    // Clear-confirm card: follows the bot named by clear_confirm_bot —
    // selected or not — because the row context menu (and the palette)
    // can target any bot. The old panel-wide "Konuşmayı temizle…"
    // button is gone; the row's right-click menu is the entry here.
    if s.clear_confirm_bot.is_some() {
        out = out.child(clear_confirm(s, kit, theme));
    }

    out.child(el().w_full().h(1.0).fill(theme.separator))
        .child(text("Araçlar").font(ts::MICRO).color(theme.text_secondary))
        .child(
            Button::new("Eklentiler")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| st.tab = RailTab::Plugins)
                .build(kit)
                .w_full(),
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
            el().key("bot-drawer-scrim")
                .absolute(drawer_w, 0.0)
                .size(scrim_w, win_h)
                .fill(rune::Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.45,
                })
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
                .shadow(4.0, 20.0, theme.shadow_color())
                .transition(
                    Transition::move_edge(Edge::Leading)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::panel())),
                )
                .on_press(|_st: &mut AppState| {})
                .child(
                    row()
                        .key("bot-drawer-header")
                        .w_full()
                        .px(14.0)
                        .py(10.0)
                        .gap(8.0)
                        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
                        .center_y()
                        .child(text("Botlar").font(ts::MICRO).color(theme.text_secondary))
                        .child(el().grow(1.0))
                        .child(
                            el().key("bot-drawer-close")
                                .role("button")
                                .label("Bot listesini kapat")
                                .help("Bot listesini kapat")
                                .focusable(true)
                                .size(hit::MD, hit::MD)
                                .radius(radius::ROW)
                                .fill(with_alpha(theme.text, 0.0))
                                .hover(theme.hover_fill)
                                .token_hover_motion(mot::hover(), mot::hover())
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
mod icon_menu_tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
    use std::sync::Arc;

    fn test_bot(id: &str, name: &str) -> BotProfile {
        BotProfile {
            id: id.to_string(),
            name: name.to_string(),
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
            computer: Default::default(),
            created_at: "2026-12-09T09:00:00".to_string(),
            updated_at: "2026-12-09T09:12:00".to_string(),
        }
    }

    fn two_bots() -> AppState {
        let mut s = AppState::new();
        s.bots.push(test_bot("bot-1", "Alpha"));
        s.bots.push(test_bot("bot-2", "Beta"));
        s.selected_bot = Some("bot-1".to_string());
        s
    }

    /// The list plus the root-rendered context-menu overlay, composed the
    /// way the root view composes them (overlay only while open).
    fn list_and_menu_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = Arc::new(theme.kit());
        let (win_w, win_h) = cx.window_size();
        let mut root = row()
            .key("test-root")
            .w_full()
            .h_full()
            .child(render(s, &kit, &theme));
        if s.bot_context_menu.is_some() {
            root = root.child(context_menu_overlay(s, &theme, win_w, win_h));
        }
        root.on_key_preview(crate::root_view::palette_shortcut)
    }

    /// Narrow drawer plus overlay, as the root view composes them.
    fn drawer_and_menu_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = Arc::new(theme.kit());
        let (win_w, win_h) = cx.window_size();
        let mut root = drawer_overlay(s, &kit, &theme, win_w, win_h);
        if s.bot_context_menu.is_some() {
            root = root.child(context_menu_overlay(s, &theme, win_w, win_h));
        }
        root
    }

    fn find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key}"))
    }

    fn key_present(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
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

    fn right_click(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
        rt.pointer_move(x, y);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        tick(rt);
    }

    #[test]
    fn header_icon_buttons_carry_label_tooltip_and_square_hit_box() {
        let mut rt = Runtime::new(
            two_bots(),
            list_and_menu_view,
            (600.0, 800.0),
            Env::new(true, 1.0),
        );
        tick(&mut rt);
        for (key, label) in [
            ("bot-list-create", "Yeni Bot"),
            ("bot-list-refresh", "Botları yenile"),
        ] {
            let btn = find(&rt, key);
            assert_eq!(btn.label.as_deref(), Some(label), "{key} accessible label");
            assert_eq!(btn.help.as_deref(), Some(label), "{key} tooltip (help)");
            assert!(
                (btn.rect[2] - hit::SM).abs() < 0.5 && (btn.rect[3] - hit::SM).abs() < 0.5,
                "{key} is a square hit::SM icon box: {:?}",
                btn.rect
            );
            // Icon-only: no element anywhere still draws the words.
            assert!(
                rt.elements()
                    .iter()
                    .all(|e| e.text.as_deref() != Some(label)),
                "{key} must not render visible text {label:?}"
            );
        }
        // The press still runs the action behind the icon.
        let create = find(&rt, "bot-list-create");
        click(&mut rt, centre(&create));
        assert!(
            rt.state.bot_create.open,
            "create icon opens the bot creator"
        );
    }

    #[test]
    fn right_click_opens_row_menu_and_pick_starts_confirm_for_that_bot() {
        let mut rt = Runtime::new(
            two_bots(),
            list_and_menu_view,
            (600.0, 800.0),
            Env::new(true, 1.0),
        );
        tick(&mut rt);
        assert!(
            !key_present(&rt, "bot-context-menu-clear"),
            "menu closed at start"
        );
        assert!(
            !key_present(&rt, "clear-confirm"),
            "no confirm card at start"
        );

        let row2 = find(&rt, "bot-bot-2");
        right_click(&mut rt, centre(&row2));
        for _ in 0..30 {
            tick(&mut rt);
        }
        let menu = rt
            .state
            .bot_context_menu
            .clone()
            .expect("right-click opens the context menu");
        assert_eq!(menu.bot_id, "bot-2", "menu targets the pressed row");
        assert_eq!(
            rt.state.selected_bot.as_deref(),
            Some("bot-1"),
            "secondary press must not change the primary selection"
        );
        let item = find(&rt, "bot-context-menu-clear");
        assert_eq!(item.label.as_deref(), Some("Konuşmayı temizle"));
        let card = find(&rt, "bot-context-menu");
        assert!(
            card.rect[0] >= 0.0
                && card.rect[1] >= 0.0
                && card.rect[0] + card.rect[2] <= 600.0
                && card.rect[1] + card.rect[3] <= 800.0,
            "menu card stays inside the window: {:?}",
            card.rect
        );

        click(&mut rt, centre(&item));
        assert_eq!(
            rt.state.clear_confirm_bot.as_deref(),
            Some("bot-2"),
            "picking the item starts clear-confirm for the row's bot"
        );
        assert!(
            rt.state.bot_context_menu.is_none(),
            "menu closes after picking"
        );
        assert!(
            key_present(&rt, "clear-confirm"),
            "confirm card renders for the targeted (unselected) bot"
        );
    }

    #[test]
    fn scrim_click_closes_menu_and_global_clear_button_is_gone() {
        let mut rt = Runtime::new(
            two_bots(),
            list_and_menu_view,
            (600.0, 800.0),
            Env::new(true, 1.0),
        );
        tick(&mut rt);
        // The old panel-wide "Konuşmayı temizle…" button must not render
        // in any form (kit buttons carried it as their accessible label).
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.label.as_deref() != Some("Konuşmayı temizle…")),
            "global clear button label must be gone"
        );
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.text.as_deref() != Some("Konuşmayı temizle…")),
            "global clear button text must be gone"
        );

        let row1 = find(&rt, "bot-bot-1");
        right_click(&mut rt, centre(&row1));
        for _ in 0..30 {
            tick(&mut rt);
        }
        assert!(
            rt.state.bot_context_menu.is_some(),
            "menu open after right-click"
        );

        // Far corner: only the menu scrim lives there.
        click(&mut rt, (590.0, 790.0));
        assert!(
            rt.state.bot_context_menu.is_none(),
            "scrim press closes the menu"
        );
        assert!(
            rt.state.clear_confirm_bot.is_none(),
            "scrim press starts no confirm"
        );
        // The card leaves on its exit spring; run it out before checking
        // the item is gone from the tree.
        for _ in 0..120 {
            tick(&mut rt);
        }
        assert!(
            !key_present(&rt, "bot-context-menu-clear"),
            "menu item unmounted"
        );
    }

    #[test]
    fn escape_closes_context_menu() {
        let mut rt = Runtime::new(
            two_bots(),
            list_and_menu_view,
            (600.0, 800.0),
            Env::new(true, 1.0),
        );
        tick(&mut rt);
        let row1 = find(&rt, "bot-bot-1");
        right_click(&mut rt, centre(&row1));
        for _ in 0..60 {
            tick(&mut rt);
        }
        assert!(
            rt.state.bot_context_menu.is_some(),
            "menu open after right-click"
        );
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        tick(&mut rt);
        assert!(
            rt.state.bot_context_menu.is_none(),
            "Escape closes the menu"
        );
        assert!(
            rt.state.clear_confirm_bot.is_none(),
            "Escape starts no confirm"
        );
    }

    #[test]
    fn right_click_in_narrow_drawer_opens_menu() {
        let mut rt = Runtime::new(
            two_bots(),
            drawer_and_menu_view,
            (412.0, 800.0),
            Env::new(true, 1.0),
        );
        tick(&mut rt);
        rt.update(|s: &mut AppState, _tx| s.bot_drawer_open = true);
        for _ in 0..30 {
            tick(&mut rt);
        }
        let row2 = find(&rt, "bot-bot-2");
        right_click(&mut rt, centre(&row2));
        for _ in 0..30 {
            tick(&mut rt);
        }
        let menu = rt
            .state
            .bot_context_menu
            .clone()
            .expect("right-click inside the drawer opens the menu");
        assert_eq!(menu.bot_id, "bot-2");
        let item = find(&rt, "bot-context-menu-clear");
        assert_eq!(item.label.as_deref(), Some("Konuşmayı temizle"));
    }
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
            computer: Default::default(),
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
        assert!(
            pose.gaze_x > 0.15,
            "hovered idle bot gazes right: {}",
            pose.gaze_x
        );
    }

    #[test]
    fn working_bot_shows_pulse_dot() {
        let mut s = AppState::new();
        s.bots.push(test_bot());
        s.busy_bot = Some("bot-1".to_string());
        let mut rt = Runtime::new(s, list_view, (280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("bot-working-dot-bot-1")),
            "busy bot shows working dot"
        );
    }
}
