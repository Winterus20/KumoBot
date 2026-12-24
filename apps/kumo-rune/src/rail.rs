//! Left rail — ONE narrow column (wide layout, 2026-12-11 merge of the
//! old 56pt tab rail + 280pt bot list, Grok/MausBot pattern), resizable
//! by dragging its right edge (2026-12-11 expansion): collapsed it is the
//! 80pt avatar rail — utility icons (search palette, new bot, refresh) on
//! top, the bot stack as avatar buttons in the middle, section tabs below,
//! Settings and the connection dot at the foot. Dragged wider it switches
//! to the expanded layout of the Grok/MausBot screenshots: header icons +
//! full-width bot search, the selected bot as a big centered card, the
//! other bots as name+preview rows, section tabs in a row, Settings and
//! the status dot along the bottom. Full labels ride in the hover/focus
//! tooltip (Side::Right) and the accessible name; the selected bot's
//! name, preview and time live in its button tooltip, and the chat
//! header pill always names the selection.
//! Narrow (<600pt): the old 56pt tab-only rail; bots live in the drawer.
//! Icon bodies: crate::icons (docs/15-icon-rail-tooltip-plan.md).

use kumo_proto::BotProfile;
use rune::{
    col, el, icon, row, text, Cursor, Drag, El, MotionIntent, Phase, ScrollSpec, Side,
    SystemMaterial, Transition, Tx,
};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::bot_list;
use crate::icons;
use crate::mot;
use crate::state::{AppState, BotContextMenu, ConnectionStatus, RailTab};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

/// Narrow rail width (tab icons only; bots in the drawer overlay).
pub const RAIL_W_NARROW: f32 = 56.0;
/// Collapsed sidebar width (the avatar rail) and the drag floor. The
/// collapsed-rail band research (56-72pt icon rails) plus the 52pt bot
/// avatar kap lands here; root_view subtracts exactly the live width.
pub const SIDEBAR_MIN_W: f32 = 80.0;
/// Drag ceiling for the expanded layout (chat keeps >=360pt).
pub const SIDEBAR_MAX_W: f32 = 480.0;
/// The layout/snap threshold: below it the rail shows the collapsed avatar
/// layout at SIDEBAR_MIN_W (live and on release, not only on release);
/// at/above it the rail rests at the exact dragged width.
pub const SIDEBAR_EXPAND_AT: f32 = 260.0;
/// Backwards-compatible name for the collapsed width.
pub const RAIL_W_WIDE: f32 = SIDEBAR_MIN_W;

/// Resize target width (hit area). The visible drag indicator is the thin
/// accent line below, not the whole target.
const SIDEBAR_GRIP_W: f32 = 8.0;
/// Drawn width of that indicator while the grip is held.
const SIDEBAR_GRIP_LINE_W: f32 = 2.0;
const SIDEBAR_STEP_W: f32 = 8.0;
const BOT_BTN: f32 = 60.0;
/// Selected-bot wash in every left-rail layout: a soft identity tint
/// paired with the left-edge active indicator pill.
const BOT_SELECTED_WASH: f32 = 0.12;
const BOT_AVATAR: f32 = 52.0;
const ICON_W_WIDE: f32 = 60.0;
const ROW_AVATAR: f32 = 44.0;
const CARD_AVATAR: f32 = 88.0;

/// Live sidebar width clamped to the drag limits and to the room the
/// chat column keeps (360pt, the right-panel minimum): a 700pt window
/// caps the rail at 340pt so the chat never starves.
///
/// The band between SIDEBAR_MIN_W and SIDEBAR_EXPAND_AT has no layout of
/// its own (expanded needs 260pt, collapsed is the 80pt avatar rail), so
/// the width is snapped on every frame, not only on release: a drag below
/// the threshold keeps the rail collapsed at SIDEBAR_MIN_W instead of
/// stretching the icon rail across an empty gutter. The stored width still
/// tracks the pointer through the band, so dragging back past the
/// threshold reopens at the exact pointer width.
pub fn sidebar_width(s: &AppState, win_w: f32) -> f32 {
    snap_sidebar_width(s.sidebar_width, win_w)
}

pub fn clamp_sidebar_width(w: f32, win_w: f32) -> f32 {
    let room = (win_w - 360.0).clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
    let base = if w.is_finite() { w } else { SIDEBAR_MIN_W };
    base.clamp(SIDEBAR_MIN_W, room)
}

/// Snap a requested width into a resting width (live frame, released drag
/// or keyboard step): below the threshold the rail collapses fully;
/// at/above it the exact dragged width sticks — no minimum-width jump.
pub fn snap_sidebar_width(w: f32, win_w: f32) -> f32 {
    let w = clamp_sidebar_width(w, win_w);
    if w < SIDEBAR_EXPAND_AT {
        SIDEBAR_MIN_W
    } else {
        w
    }
}

fn status_color(s: &AppState, theme: &UiTheme) -> rune::Color {
    match s.connection {
        // Live alone only says the socket is open. Green also needs a
        // successful-sync stamp; without one the dot stays warning-yellow
        // so connected-but-stale/empty does not read as healthy.
        ConnectionStatus::Live => {
            if s.last_sync_hhmm.is_some() {
                theme.success
            } else {
                theme.warning
            }
        }
        ConnectionStatus::Connecting => theme.warning,
        ConnectionStatus::Offline => theme.danger,
    }
}

/// Connection words for the dot accessible name and tooltip: the state
/// itself, the last successful sync time (Dalga 3), and the daemon
/// health snapshot when one has been loaded. Colour is never the only
/// carrier of any of this (ui-ux-pro-max: do not rely on colour alone).
fn status_help(s: &AppState) -> String {
    let mut text = s.connection.label().to_string();
    match &s.last_sync_hhmm {
        Some(hhmm) => text.push_str(&format!(" · Son senkron: {hhmm}")),
        None => text.push_str(" · Son senkron: henüz yok"),
    }
    if let Some(h) = &s.daemon_health {
        text.push_str(&format!(
            " · Daemon: {} · uptime {} sn",
            h.status, h.uptime_secs
        ));
    } else if s.daemon_health_error.is_some() {
        text.push_str(" · Daemon: ulaşılamadı");
    }
    text
}

fn tab_icon(tab: RailTab) -> &'static rune::Icon {
    match tab {
        RailTab::Chat => &icons::CHAT,
        RailTab::Usage => &icons::USAGE,
        RailTab::Plugins => &icons::PLUGINS,
        RailTab::Panels => &icons::PANELS,
        RailTab::Settings => &icons::SETTINGS,
    }
}

/// Rail shell: width lock (pin cb9bbfa) — .w() sets style width and as a
/// row child its flex-basis is auto, so Taffy resolves basis from that
/// definite width and clamps by min_w/max_w; shrink_by(0.0) keeps
/// flex-shrink at 0. clip_x() keeps any wide child from painting over
/// the chat pane; the right border_sides hairline marks the seam.
fn shell(width: f32, px: f32, theme: &UiTheme) -> El {
    col()
        .key("rail")
        .w(width)
        .min_w(width)
        .max_w(width)
        .shrink_by(0.0)
        .h_full()
        .px(px)
        .py(14.0)
        .gap(8.0)
        // Chrome recedes: the rail takes the deepest step so the chat surface
        // (the content) is the lightest thing in the window.
        .fill(theme.canvas)
        .system_material(SystemMaterial::Sidebar)
        .clip_x()
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.border)
}

fn divider(theme: &UiTheme) -> El {
    el().w_full()
        .center()
        .child(el().w(28.0).h(1.0).fill(theme.separator))
}

fn expanded_divider(theme: &UiTheme) -> El {
    el().w_full().h(1.0).fill(theme.separator)
}

/// One rail icon button (utility row): square hit box, 20pt glyph, full
/// label in the Side::Right tooltip + accessible name. The caller adds
/// .on_press(...).
fn icon_btn(
    key: &str,
    label: &str,
    help: &str,
    ic: &'static rune::Icon,
    theme: &UiTheme,
    w: f32,
    h: f32,
) -> El {
    el().key(key.to_string())
        .role("button")
        .label(label.to_string())
        .help(help.to_string())
        .help_side(Side::Right)
        .focusable(true)
        .w(w)
        .h(h)
        .min_w(w)
        .max_w(w)
        .shrink_by(0.0)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .hover_scale(1.05)
        .press_scale(0.94)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .center()
        .child(icon(ic, 20.0).color(theme.text_secondary))
}

/// Section tab button. Selected tab wears ONE selection pill for the
/// whole rail: it leaves this button and mounts in the newly selected
/// one in the same commit, and Rune flies it along one path on mot::row()
/// (El::matched). The pill wears the selected bot's identity ground
/// solid, icon in the pair ink — across every screen.
fn tab_button(
    tab: RailTab,
    s: &AppState,
    theme: &UiTheme,
    w: f32,
    h: f32,
    ident_fill: rune::Color,
    ident_ink: rune::Color,
) -> El {
    let selected = s.tab == tab;
    let ink = if selected {
        ident_ink
    } else {
        theme.text_secondary
    };
    let mut btn = el()
        .key(format!("rail-{}", tab.label()))
        .role("button")
        .label(tab.label())
        .help(tab.label())
        .help_side(Side::Right)
        .focusable(true)
        .w(w)
        .h(h)
        .min_w(w)
        .max_w(w)
        .shrink_by(0.0)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .hover_scale(1.05)
        .press_scale(0.94)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
        .center()
        .on_press(move |st: &mut AppState| st.tab = tab);
    if selected {
        btn = btn.child(
            el().key("rail-selection")
                .matched("rail-selection")
                .matched_in_place()
                .matched_motion(mot::row())
                .absolute(0.0, 0.0)
                .size(w, h)
                .radius(radius::ROW)
                .fill(ident_fill),
        );
    }
    btn.child(icon(tab_icon(tab), 20.0).color(ink))
}

fn status_dot(s: &AppState, theme: &UiTheme) -> El {
    let status_text = status_help(s);
    el().key("rail-status-dot")
        .role("img")
        .label(status_text.clone())
        .help(status_text)
        .help_side(Side::Right)
        .size(8.0, 8.0)
        .radius(radius::ROW)
        .fill(status_color(s, theme))
}

fn status_block(s: &AppState, theme: &UiTheme) -> El {
    el().key("rail-status")
        .w_full()
        .h(8.0)
        .center()
        .child(status_dot(s, theme))
}

/// Tooltip words for a bot entry in any rail layout: name, working word
/// or last-message preview + time, pending approvals. Colour alone
/// never carries the state (the dot/label here say it in words too).
fn bot_help(bot: &BotProfile, s: &AppState) -> String {
    let mut help = bot.name.clone();
    if s.is_bot_busy(&bot.id) {
        help.push_str(" · Çalışıyor…");
    } else {
        let preview = s.cached_preview(&bot.id);
        if !preview.is_empty() {
            help.push_str(&format!(" · {preview}"));
            let time_label = s.cached_time_label(&bot.id);
            if !time_label.is_empty() {
                help.push_str(&format!(" · {time_label}"));
            }
        }
    }
    let pending = s.pending_approval_count(Some(&bot.id));
    if pending > 0 {
        help.push_str(&format!(" · {pending} onay bekliyor"));
    }
    help
}

fn approval_badge(bot: &BotProfile, pending: usize, theme: &UiTheme) -> El {
    el().key(format!("bot-approval-badge-{}", bot.id))
        .pin(None, Some(-4.0), Some(-4.0), None)
        .size(18.0, 18.0)
        .radius(radius::ROW)
        .fill(theme.danger)
        .center()
        .transition(Transition::opacity().springs(mot::pair(mot::settle())))
        .child(
            text(format!("{pending}"))
                .font(ts::CAPTION)
                .color(theme.card),
        )
}

/// Avatar wrap with the live corner signals: busy dot bottom-right,
/// main bot's crown disc top-right (in place of the approval badge),
/// approval badge top-right on other bots
/// (pin order is left, top, right, bottom).
fn avatar_wrap(bot: &BotProfile, s: &AppState, theme: &UiTheme, size: f32) -> El {
    let mut wrap = el()
        .key(format!("avatar-wrap-{}", bot.id))
        .size(size, size)
        .child(bot_list::avatar_slot_pose(bot, s, theme, size));
    if s.is_bot_busy(&bot.id) {
        wrap = wrap.child(bot_list::working_dot(bot, s, theme));
    }
    let pending = s.pending_approval_count(Some(&bot.id));
    // The crown replaces the approval badge on the main bot (user pick):
    // its pending count still rides in the tooltip words.
    if pending > 0 && !bot.is_primary {
        wrap = wrap.child(approval_badge(bot, pending, theme));
    }
    if bot.is_primary {
        // Main-bot crown (user pick, Grok-style corner badge): identity
        // disc at the avatar's top-right, pair-ink crown glyph.
        let (ident, ink) = bot_list::bot_identity_pair(bot);
        wrap = wrap.child(
            el().key(format!("bot-primary-crown-{}", bot.id))
                .pin(None, Some(-4.0), Some(-4.0), None)
                .size(20.0, 20.0)
                .radius(radius::ROW)
                .fill(ident)
                .border(1.5, theme.surface)
                .center()
                .child(icon(&icons::CROWN, 12.0).color(ink)),
        );
    }
    wrap
}

fn bot_press(id: String) -> impl Fn(&mut AppState) {
    move |st: &mut AppState| {
        st.select_bot(&id);
        st.tab = RailTab::Chat;
        // Choosing a bot dismisses the narrow drawer (no-op wide).
        st.bot_drawer_open = false;
    }
}

fn bot_secondary(id: String) -> impl Fn(&mut AppState, rune::PointerPress, &mut Tx) {
    move |st: &mut AppState, p, tx| {
        st.bot_context_menu = Some(BotContextMenu {
            bot_id: id.clone(),
            x: p.x,
            y: p.y,
        });
        tx.focus_when_shown("bot-context-menu-clear", false);
    }
}

/// Collapsed-layout bot button: the avatar stack entry (Grok/MausBot bot
/// rail). Same key/label/press semantics as the old bot-list row
/// (bot-{id}): press selects the bot AND lands on the chat tab (the
/// avatar IS the chat entry now); secondary press opens the same
/// row context menu.
fn bot_button(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let selected = s.selected_bot.as_deref() == Some(bot.id.as_str());
    let (ident, _ink) = bot_list::bot_identity_pair(bot);
    let mut btn = el()
        .key(format!("bot-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .help(bot_help(bot, s))
        .help_side(Side::Right)
        .focusable(true)
        .w(BOT_BTN)
        .h(BOT_BTN)
        .min_w(BOT_BTN)
        .max_w(BOT_BTN)
        .shrink_by(0.0)
        .radius(radius::CARD)
        .fill(if selected {
            with_alpha(ident, BOT_SELECTED_WASH)
        } else {
            with_alpha(theme.text, 0.0)
        })
        .focus_ring(FOCUS_RING_WIDTH, -FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::opacity().springs(mot::pair(mot::settle())))
        .hover(theme.hover_fill)
        .hover_scale(1.05)
        .press_scale(0.94)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .center()
        .on_press(bot_press(bot.id.clone()))
        .on_secondary_press(bot_secondary(bot.id.clone()));
    if selected {
        btn = btn.child(
            el().key("bot-active-bar")
                .matched("bot-active-bar")
                .matched_in_place()
                .matched_motion(mot::row())
                .pin(Some(0.0), Some(14.0), None, Some(14.0))
                .w(3.0)
                .radius(radius::ROW)
                .fill(ident),
        );
    }
    btn.child(avatar_wrap(bot, s, theme, BOT_AVATAR))
}

/// Right-edge resize grip (wide layouts only; the narrow rail is fixed,
/// like the right-panel drawer gets no grip). Mirrors the right panel's
/// grip: drag to resize, double-press back to collapsed, on_step gives
/// the kit slider keyboard (arrows by one step — crossing the layout
/// switch jumps modes — Home/End at the limits), role separator names it
/// to a screen reader. Last child, so its hover layer paints above the
/// rail surface; released drags snap (snap_sidebar_width).
fn resize_handle(s: &AppState, theme: &UiTheme, win_w: f32) -> El {
    let width = sidebar_width(s, win_w);
    el().key("rail-resize")
        .role("separator")
        .label(format!("Sol panel genişliği {width:.0} pt"))
        .help("Sürükle: genişliği ayarla · Çift tıkla: daralt")
        // Inside the rail's right padding strip, stretched top to bottom:
        // no layout space taken, full-height target on the edge.
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(SIDEBAR_GRIP_W)
        .cursor(Cursor::ResizeEw)
        // The 8pt box is only the hit target. Held, the edge shows a thin
        // accent line on the rail's seam — painting the whole target
        // turned the splitter into a thick grey slab next to the chat.
        .fill(with_alpha(theme.text, 0.0))
        .border_sides(
            [0.0, SIDEBAR_GRIP_LINE_W, 0.0, 0.0],
            if s.sidebar_resizing {
                with_alpha(theme.accent, 0.55)
            } else {
                with_alpha(theme.text, 0.0)
            },
        )
        .hover(theme.hover_fill)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::none())
        .on_drag(
            move |st: &mut AppState, d: &mut Drag, _tx: &mut Tx| match d.phase {
                Phase::Down => {
                    d.data = sidebar_width(st, win_w);
                    st.sidebar_resizing = true;
                }
                Phase::Move => {
                    st.sidebar_width = clamp_sidebar_width(d.data + d.dx, win_w);
                }
                Phase::Up => {
                    st.sidebar_width = snap_sidebar_width(st.sidebar_width, win_w);
                    st.sidebar_resizing = false;
                }
            },
        )
        .on_double_press(|st: &mut AppState, _tx: &mut Tx| {
            st.sidebar_width = SIDEBAR_MIN_W;
        })
        .on_step(move |st: &mut AppState, steps: i32, _tx: &mut Tx| {
            let cur = sidebar_width(st, win_w);
            let next = if steps > 0 && cur < SIDEBAR_EXPAND_AT {
                SIDEBAR_EXPAND_AT
            } else if steps < 0 && cur <= SIDEBAR_EXPAND_AT + SIDEBAR_STEP_W {
                SIDEBAR_MIN_W
            } else {
                cur + steps as f32 * SIDEBAR_STEP_W
            };
            st.sidebar_width = snap_sidebar_width(next, win_w);
        })
        .on_step_limit(move |st: &mut AppState, to_max: bool, _tx: &mut Tx| {
            st.sidebar_width = if to_max {
                clamp_sidebar_width(SIDEBAR_MAX_W, win_w)
            } else {
                SIDEBAR_MIN_W
            };
        })
}

/// Collapsed wide layout: utilities, scrolling bot avatar stack, section
/// tabs, Settings + status at the foot. Width follows the drag between
/// 80 and the expand threshold; dynamic side padding keeps the 60pt
/// content centered at every drag width.
fn render_collapsed(s: &AppState, theme: &UiTheme, width: f32, win_w: f32) -> El {
    let (ident_fill, ident_ink) = s
        .selected_bot_profile()
        .map(bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let icon_h = hit::MD;

    let mut bots = col().key("rail-bots").w_full().gap(6.0);
    if s.bots.is_empty() {
        bots = bots.child(
            el().w_full()
                .center()
                .child(text("Bot yok").font(ts::MICRO).color(theme.text_faint)),
        );
    } else {
        for bot in &s.bots {
            bots = bots.child(bot_button(bot, s, theme));
        }
    }

    let px = ((width - BOT_BTN) / 2.0).max(10.0);
    shell(width, px, theme)
        .child(
            icon_btn(
                "rail-search",
                "Ara",
                "Ara (Ctrl+K)",
                &icons::MAGNIFYING_GLASS,
                theme,
                ICON_W_WIDE,
                icon_h,
            )
            .on_press(|st: &mut AppState, tx: &mut Tx| {
                // Same open path as Ctrl+K (root_view palette_shortcut):
                // the palette input takes focus as the card mounts.
                st.palette_open = true;
                st.close_header_model_menu();
                st.bot_context_menu = None;
                st.palette_selected = 0;
                st.ensure_providers_loaded();
                tx.focus_when_shown("palette-input", false);
            }),
        )
        .child(
            icon_btn(
                "bot-list-create",
                "Yeni Bot",
                "Yeni Bot",
                &icons::PLUS,
                theme,
                ICON_W_WIDE,
                icon_h,
            )
            .on_press(|st: &mut AppState| st.open_bot_create()),
        )
        .child(divider(theme))
        .child(
            col()
                .key("rail-bots-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(bots),
        )
        .child(divider(theme))
        // Bottom stack (user order): Panels, Plugins, Usage, Settings —
        // Usage sits directly above Settings, Plugins above Usage. No
        // Sohbet or Sağlayıcılar tab: bots are the chat entries and
        // providers live inside Settings. The bot scroll's grow anchors
        // this stack at the foot.
        .child(tab_button(
            RailTab::Panels,
            s,
            theme,
            ICON_W_WIDE,
            icon_h,
            ident_fill,
            ident_ink,
        ))
        .child(tab_button(
            RailTab::Plugins,
            s,
            theme,
            ICON_W_WIDE,
            icon_h,
            ident_fill,
            ident_ink,
        ))
        .child(tab_button(
            RailTab::Usage,
            s,
            theme,
            ICON_W_WIDE,
            icon_h,
            ident_fill,
            ident_ink,
        ))
        .child(tab_button(
            RailTab::Settings,
            s,
            theme,
            ICON_W_WIDE,
            icon_h,
            ident_fill,
            ident_ink,
        ))
        .child(status_block(s, theme))
        .child(row().h(4.0))
        .child(resize_handle(s, theme, win_w))
}

/// Expanded-layout main-bot card (Grok/MausBot screenshots): big avatar
/// and name, usually plain on the rail surface. Only when this bot is
/// the active selection does it get the faint BOT_SELECTED_WASH tint
/// (no outline, like every other bot), so the pinned main bot never
/// looks selected while another bot is active. Same
/// bot-{id} key and press/menu semantics as every other bot entry; it
/// replaces the main bot's row (never both at once).
fn bot_card(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let (ident, _ink) = bot_list::bot_identity_pair(bot);
    let selected = s.selected_bot.as_deref() == Some(bot.id.as_str());
    let wrap = avatar_wrap(bot, s, theme, CARD_AVATAR);
    let mut card = el()
        .key(format!("bot-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .help(bot_help(bot, s))
        .help_side(Side::Right)
        .focusable(true)
        .w_full()
        .padding(14.0)
        .radius(radius::CARD)
        .fill(if selected {
            theme.selected_fill
        } else {
            theme.raised
        })
        .border(1.0, theme.border)
        .focus_ring(FOCUS_RING_WIDTH, -FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::opacity().springs(mot::pair(mot::settle())))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .center()
        .on_press(bot_press(bot.id.clone()))
        .on_secondary_press(bot_secondary(bot.id.clone()));
    if selected {
        card = card.child(
            el().key(format!("bot-active-bar-{}", bot.id))
                .pin(Some(0.0), Some(18.0), None, Some(18.0))
                .w(3.0)
                .radius(radius::ROW)
                .fill(ident),
        );
    }
    card.child(
        col()
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .child(el().w_full().center().child(wrap))
            .child(
                el().w_full().min_w(0.0).center().child(
                    text(bot.name.clone())
                        .font(ts::TITLE)
                        .color(theme.text)
                        .truncate(),
                ),
            ),
    )
}

/// Expanded-layout bot row (the pre-merge bot-list row, compacted):
/// 44pt avatar, name over preview + time, approval badge, hover chevron.
/// Visible name/preview instead of a tooltip-only entry because the
/// expanded panel is the reading layout.
fn expanded_bot_row(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let selected = s.selected_bot.as_deref() == Some(bot.id.as_str());
    let (ident, _ink) = bot_list::bot_identity_pair(bot);
    let busy = s.is_bot_busy(&bot.id);
    let pending = s.pending_approval_count(Some(&bot.id));

    let mut name_col = col().grow(1.0).min_w(0.0).gap(2.0).child(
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
        .help(bot_help(bot, s))
        .help_side(Side::Right)
        .focusable(true)
        .w_full()
        .h(60.0)
        .px(12.0)
        .gap(12.0)
        .radius(radius::ROW)
        .fill(if selected {
            with_alpha(ident, BOT_SELECTED_WASH)
        } else {
            with_alpha(theme.text, 0.0)
        })
        .focus_ring(FOCUS_RING_WIDTH, -FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::opacity().springs(mot::pair(mot::settle())))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .hover_group()
        .center_y()
        .on_press(bot_press(bot.id.clone()))
        .on_secondary_press(bot_secondary(bot.id.clone()));
    if selected {
        r = r.child(
            el().key(format!("bot-active-bar-{}", bot.id))
                .pin(Some(0.0), Some(12.0), None, Some(12.0))
                .w(3.0)
                .radius(radius::ROW)
                .fill(ident),
        );
    }
    r.child(avatar_wrap(bot, s, theme, ROW_AVATAR))
        .child(name_col)
        .child(
            el().key(format!("bot-approval-badge-{}", bot.id))
                .size(20.0, 20.0)
                .radius(radius::ROW)
                .fill(if pending > 0 {
                    theme.danger
                } else {
                    with_alpha(theme.text, 0.0)
                })
                .center()
                .transition(Transition::opacity().springs(mot::pair(mot::settle())))
                .child(
                    text(if pending > 0 {
                        format!("{pending}")
                    } else {
                        String::new()
                    })
                    .font(ts::CAPTION)
                    .color(theme.card),
                ),
        )
        .child(
            icon(&icons::CHEVRON_DOWN, 14.0)
                .color(theme.text_faint)
                .icon_rotation(-std::f32::consts::FRAC_PI_2)
                .group_opacity(0.0, 1.0)
                .group_motion(mot::hover(), mot::hover()),
        )
}

/// Expanded wide layout (at/above the 260pt threshold; a release
/// above it keeps the exact dragged width):
/// right-aligned header icons, full-width bot search (the old bot-list
/// filter: name + last preview), selected-bot card, scrolling bot rows,
/// section tab row, Settings + status at the foot.
fn render_expanded(s: &AppState, kit: &Kit, theme: &UiTheme, width: f32, win_w: f32) -> El {
    let (ident_fill, ident_ink) = s
        .selected_bot_profile()
        .map(bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));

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
    let selected_id = s.selected_bot.clone();
    // Expanded top card = always the main (primary) bot, like the starred
    // top cards in the Grok/MausBot screenshots; falls back to the
    // selected bot when no primary exists.
    let card_bot = if q.is_empty() {
        s.bots.iter().find(|b| b.is_primary).or_else(|| {
            selected_id
                .as_deref()
                .and_then(|id| s.bots.iter().find(|b| b.id == id))
        })
    } else {
        None
    };

    let mut rows = col().key("rail-bot-rows").w_full().gap(4.0);
    if s.bots.is_empty() {
        rows = rows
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
        rows = rows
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
        for bot in &filtered {
            if card_bot.map(|c| c.id == bot.id).unwrap_or(false) {
                continue;
            }
            rows = rows.child(expanded_bot_row(bot, s, theme));
        }
    }

    let mut out = shell(width, 12.0, theme)
        .child(
            row()
                .key("rail-header")
                .w_full()
                .h(hit::SM)
                .px(4.0)
                .gap(8.0)
                .center_y()
                .child(text("Botlar").font(ts::MICRO).color(theme.text_secondary))
                .child(el().grow(1.0))
                .child(
                    icon_btn(
                        "bot-list-create",
                        "Yeni Bot",
                        "Yeni Bot",
                        &icons::PLUS,
                        theme,
                        hit::SM,
                        hit::SM,
                    )
                    .on_press(|st: &mut AppState| st.open_bot_create()),
                ),
        )
        .child(
            row()
                .key("bot-search-row")
                .w_full()
                .h(hit::SM)
                // px 2: the plain field brings its own 8pt inner padding
                // (icon lands ~10pt from the edge, one box total).
                .px(2.0)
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
                        .on_edit(|st: &mut AppState| &mut st.search_edit)
                        .on_change(|st: &mut AppState, _tx: &mut Tx| {
                            st.search_query = st.search_edit.text.clone();
                        })
                        .build(kit)
                        .key("bot-search-input")
                        .min_w(0.0)
                        .shrink(),
                ),
        );
    if let Some(bot) = card_bot {
        out = out.child(bot_card(bot, s, theme));
    }
    out = out.child(
        col()
            .key("rail-bots-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(rows),
    );
    let status_text = match &s.last_sync_hhmm {
        Some(hhmm) => format!("{} · {hhmm}", s.connection.label()),
        None => s.connection.label().to_string(),
    };
    // Bottom utility row (Panels, Plugins, Usage, Settings) + status line.
    out.child(expanded_divider(theme))
        .child(
            row()
                .key("rail-utility-row")
                .w_full()
                .gap(4.0)
                .center_y()
                .child(tab_button(
                    RailTab::Panels,
                    s,
                    theme,
                    hit::MD,
                    hit::MD,
                    ident_fill,
                    ident_ink,
                ))
                .child(tab_button(
                    RailTab::Plugins,
                    s,
                    theme,
                    hit::MD,
                    hit::MD,
                    ident_fill,
                    ident_ink,
                ))
                .child(tab_button(
                    RailTab::Usage,
                    s,
                    theme,
                    hit::MD,
                    hit::MD,
                    ident_fill,
                    ident_ink,
                ))
                .child(el().grow(1.0))
                .child(tab_button(
                    RailTab::Settings,
                    s,
                    theme,
                    hit::MD,
                    hit::MD,
                    ident_fill,
                    ident_ink,
                )),
        )
        .child(
            row()
                .key("rail-status-left")
                .w_full()
                .px(6.0)
                .py(2.0)
                .gap(8.0)
                .center_y()
                .child(status_dot(s, theme))
                .child(
                    text(status_text)
                        .font(ts::CAPTION)
                        .color(theme.text_secondary)
                        .truncate(),
                ),
        )
        .child(resize_handle(s, theme, win_w))
}

/// Narrow layout: the pre-merge 56pt tab rail (bots in the drawer).
/// Buttons are hit::MD squares; horizontal padding 6pt makes the content
/// box exactly 44pt wide. No grip: a fixed drawer rail does not resize.
fn render_narrow(s: &AppState, theme: &UiTheme) -> El {
    let (ident_fill, ident_ink) = s
        .selected_bot_profile()
        .map(bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let mut out = shell(RAIL_W_NARROW, 6.0, theme);
    // No Sohbet tab in narrow either: this entry opens the bot drawer
    // (the narrow bot stack); picking a bot there lands on its chat.
    out = out.child(
        icon_btn(
            "rail-bots",
            "Botlar",
            "Botlar",
            &icons::CHAT,
            theme,
            hit::MD,
            hit::MD,
        )
        .on_press(|st: &mut AppState| st.bot_drawer_open = true),
    );
    // Same bottom order as wide: Panels under the Botlar entry, spacer,
    // then Plugins, Usage, Settings at the foot.
    out.child(tab_button(
        RailTab::Panels,
        s,
        theme,
        hit::MD,
        hit::MD,
        ident_fill,
        ident_ink,
    ))
    .child(el().key("rail-spacer").grow(1.0))
    .child(tab_button(
        RailTab::Plugins,
        s,
        theme,
        hit::MD,
        hit::MD,
        ident_fill,
        ident_ink,
    ))
    .child(tab_button(
        RailTab::Usage,
        s,
        theme,
        hit::MD,
        hit::MD,
        ident_fill,
        ident_ink,
    ))
    .child(tab_button(
        RailTab::Settings,
        s,
        theme,
        hit::MD,
        hit::MD,
        ident_fill,
        ident_ink,
    ))
    .child(status_block(s, theme))
    .child(row().h(4.0))
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, win_w: f32) -> El {
    if narrow {
        render_narrow(s, theme)
    } else {
        let width = sidebar_width(s, win_w);
        if width >= SIDEBAR_EXPAND_AT {
            render_expanded(s, kit, theme, width, win_w)
        } else {
            render_collapsed(s, theme, width, win_w)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Runtime};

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
        let mut beta = test_bot("bot-2", "Beta");
        beta.is_primary = false;
        s.bots.push(beta);
        s.selected_bot = Some("bot-1".to_string());
        s
    }

    fn rail_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        let (win_w, _win_h) = cx.window_size();
        render(s, &kit, &theme, win_w < 600.0, win_w)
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

    fn settle(rt: &mut Runtime<AppState>) {
        for _ in 0..30 {
            tick(rt);
        }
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

    #[test]
    fn width_clamps_snaps_and_keeps_chat_room() {
        assert_eq!(clamp_sidebar_width(10.0, 1280.0), SIDEBAR_MIN_W);
        assert_eq!(clamp_sidebar_width(1000.0, 1280.0), SIDEBAR_MAX_W);
        // 700pt window: chat keeps 360pt, so the rail caps at 340pt.
        assert_eq!(clamp_sidebar_width(1000.0, 700.0), 340.0);
        assert_eq!(snap_sidebar_width(100.0, 1280.0), SIDEBAR_MIN_W);
        // Below the threshold a release collapses fully...
        assert_eq!(snap_sidebar_width(200.0, 1280.0), SIDEBAR_MIN_W);
        assert_eq!(
            snap_sidebar_width(SIDEBAR_EXPAND_AT - 1.0, 1280.0),
            SIDEBAR_MIN_W
        );
        // ...at/above it the exact dragged width sticks.
        assert_eq!(
            snap_sidebar_width(SIDEBAR_EXPAND_AT, 1280.0),
            SIDEBAR_EXPAND_AT
        );
        assert_eq!(snap_sidebar_width(280.0, 1280.0), 280.0);
        assert_eq!(snap_sidebar_width(400.0, 1280.0), 400.0);
        assert_eq!(clamp_sidebar_width(f32::NAN, 1280.0), SIDEBAR_MIN_W);
        // The drawn width never sits in the 80..260 band, at rest or live.
        let mut s = AppState::new();
        s.sidebar_width = 200.0;
        assert_eq!(sidebar_width(&s, 1280.0), SIDEBAR_MIN_W);
        s.sidebar_width = SIDEBAR_EXPAND_AT;
        assert_eq!(sidebar_width(&s, 1280.0), SIDEBAR_EXPAND_AT);
        s.sidebar_width = 240.0;
        assert_eq!(sidebar_width(&s, 1280.0), SIDEBAR_MIN_W);
    }

    #[test]
    fn wide_rail_carries_bots_utilities_and_tabs() {
        let mut rt = Runtime::new(two_bots(), rail_view, (1280.0, 800.0), Env::new(true, 1.0));
        tick(&mut rt);
        for key in [
            "bot-bot-1",
            "bot-bot-2",
            "bot-list-create",
            "rail-search",
            "rail-Ayarlar",
            "rail-resize",
        ] {
            assert!(key_present(&rt, key), "wide rail mounts {key}");
        }
        assert!(
            !key_present(&rt, "rail-Sohbet"),
            "no Sohbet tab: bots are the chat entries"
        );
        assert!(
            !key_present(&rt, "bot-list-refresh"),
            "refresh button removed from the rail"
        );
        assert!(
            !key_present(&rt, "rail-Sağlayıcılar"),
            "providers is not a rail tab anymore"
        );
        assert!(
            key_present(&rt, "bot-primary-crown-bot-1"),
            "main bot wears its crown on the collapsed stack"
        );
        let crown = find(&rt, "bot-primary-crown-bot-1");
        let wrap = find(&rt, "avatar-wrap-bot-1");
        assert!(
            crown.rect[0] + crown.rect[2] / 2.0 > wrap.rect[0] + wrap.rect[2] / 2.0,
            "crown sits on the right half"
        );
        assert!(
            crown.rect[1] < wrap.rect[1],
            "crown sits above the avatar top"
        );
        assert!(
            !key_present(&rt, "bot-primary-crown-bot-2"),
            "non-primary bots wear no crown"
        );
        assert!(
            !key_present(&rt, "bot-primary-star-bot-1"),
            "left panel marker is the crown, not the star"
        );
        assert_eq!(find(&rt, "bot-bot-1").label.as_deref(), Some("Alpha"));
        assert_eq!(
            find(&rt, "bot-list-create").label.as_deref(),
            Some("Yeni Bot")
        );
        // Bot press: selects AND lands on the chat tab.
        let bot2 = centre(&find(&rt, "bot-bot-2"));
        click(&mut rt, bot2);
        assert_eq!(rt.state.selected_bot.as_deref(), Some("bot-2"));
        assert_eq!(rt.state.tab, RailTab::Chat);
        // Search press opens the command palette (bot search lives there).
        let search = centre(&find(&rt, "rail-search"));
        click(&mut rt, search);
        assert!(rt.state.palette_open, "search icon opens the palette");
    }

    #[test]
    fn dragging_the_grip_expands_the_rail_and_snaps() {
        let mut rt = Runtime::new(two_bots(), rail_view, (1280.0, 800.0), Env::new(true, 1.0));
        tick(&mut rt);
        settle(&mut rt);
        let grip = find(&rt, "rail-resize");
        let rail = find(&rt, "rail");
        assert_eq!(grip.role, "separator");
        assert!(
            (grip.rect[0] + grip.rect[2] - (rail.rect[0] + rail.rect[2])).abs() < 1.0,
            "grip hugs the rail right edge: grip {:?} rail {:?}",
            grip.rect,
            rail.rect
        );
        let (x, y) = centre(&grip);
        drag(&mut rt, (x, y), (x + 260.0, y));
        settle(&mut rt);
        // 80 + 260 = 340, above the threshold: stays at the dragged width.
        assert!(
            (rt.state.sidebar_width - 340.0).abs() < 1.0,
            "dragged width sticks: {}",
            rt.state.sidebar_width
        );
        // Expanded layout: search field, selected bot card, other bot row.
        assert!(
            key_present(&rt, "bot-search-input"),
            "expanded search field mounts"
        );
        assert!(
            key_present(&rt, "bot-bot-1"),
            "main bot card mounts at the top"
        );
        assert!(
            key_present(&rt, "bot-primary-crown-bot-1"),
            "main bot card wears its top-left crown"
        );
        assert!(
            !key_present(&rt, "bot-primary-star-bot-1"),
            "expanded card crown replaces the star"
        );
        assert!(key_present(&rt, "bot-bot-2"), "unselected bot row mounts");
        // Drag back under the threshold: the rail fully collapses on release.
        let grip = find(&rt, "rail-resize");
        let (x, y) = centre(&grip);
        drag(&mut rt, (x, y), (x - 200.0, y));
        settle(&mut rt);
        assert!(
            (rt.state.sidebar_width - SIDEBAR_MIN_W).abs() < 1.0,
            "fully collapsed: {}",
            rt.state.sidebar_width
        );
        assert!(key_present(&rt, "rail-search"), "collapsed rail is back");
        assert!(
            !key_present(&rt, "bot-search-input"),
            "expanded search field unmounted"
        );
        // Past the threshold the exact dragged width sticks (80 + 200 = 280,
        // no jump to a minimum expanded width).
        let grip = find(&rt, "rail-resize");
        let (x, y) = centre(&grip);
        drag(&mut rt, (x, y), (x + 200.0, y));
        settle(&mut rt);
        assert!(
            (rt.state.sidebar_width - 280.0).abs() < 1.0,
            "exact dragged width sticks: {}",
            rt.state.sidebar_width
        );
        assert!(
            key_present(&rt, "bot-search-input"),
            "expanded layout at 280"
        );
    }

    #[test]
    fn dragging_in_the_band_below_the_threshold_keeps_the_rail_collapsed_live() {
        let mut rt = Runtime::new(two_bots(), rail_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.state.sidebar_width = 340.0;
        tick(&mut rt);
        settle(&mut rt);
        let grip = find(&rt, "rail-resize");
        let (x, y) = centre(&grip);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        tick(&mut rt);
        // 340 - 100 = 240: inside the 80..260 band the rail must draw collapsed
        // at 80, not stretch the icon rail across the dead gutter.
        rt.pointer_move(x - 100.0, y);
        tick(&mut rt);
        assert!(
            (rt.state.sidebar_width - 240.0).abs() < 1.0,
            "stored width still tracks the pointer: {}",
            rt.state.sidebar_width
        );
        assert!(
            key_present(&rt, "rail-search"),
            "collapsed layout mounts during the drag"
        );
        assert!(
            !key_present(&rt, "bot-search-input"),
            "expanded layout unmounts during the drag"
        );
        let rail = find(&rt, "rail");
        assert!(
            (rail.rect[2] - SIDEBAR_MIN_W).abs() < 1.0,
            "rail draws at the collapsed floor while held in the band: {:?}",
            rail.rect
        );
        // 240 + 60 = 300: heading back past the threshold reopens live at the
        // pointer width, without a release.
        rt.pointer_move(x - 40.0, y);
        tick(&mut rt);
        assert!(
            key_present(&rt, "bot-search-input"),
            "expanded layout returns past the threshold"
        );
        let rail = find(&rt, "rail");
        assert!(
            (rail.rect[2] - 300.0).abs() < 1.0,
            "expanded rail follows the pointer width: {:?}",
            rail.rect
        );
        rt.pointer_up(x - 40.0, y);
        tick(&mut rt);
        assert!(
            (rt.state.sidebar_width - 300.0).abs() < 1.0,
            "released width sticks: {}",
            rt.state.sidebar_width
        );
    }

    #[test]
    fn narrow_rail_hides_bot_stack_and_grip() {
        let mut rt = Runtime::new(two_bots(), rail_view, (412.0, 800.0), Env::new(true, 1.0));
        tick(&mut rt);
        assert!(
            !key_present(&rt, "bot-bot-1"),
            "narrow rail has no bot buttons (drawer instead)"
        );
        assert!(
            !key_present(&rt, "rail-resize"),
            "narrow rail has no resize grip"
        );
        assert!(
            key_present(&rt, "rail-bots"),
            "narrow rail carries the Botlar drawer entry"
        );
        assert!(
            !key_present(&rt, "rail-Sohbet"),
            "no Sohbet tab in narrow either"
        );
        assert!(
            !key_present(&rt, "rail-Sağlayıcılar"),
            "providers is not a rail tab in narrow either"
        );
    }
}
