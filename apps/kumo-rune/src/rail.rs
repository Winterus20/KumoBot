//! Left rail — ONE narrow column (wide layout, 2026-12-11 merge of the
//! old 56pt tab rail + 280pt bot list, Grok/MausBot pattern): utility icons
//! (search palette, new bot, refresh) on top, the bot stack as avatar
//! buttons in the middle (selected bot wears an identity wash, busy bots
//! breathe a working dot, pending approvals badge the corner), section
//! tabs below, Settings and the connection dot anchored at the bottom.
//! Full labels ride in the hover/focus tooltip (Side::Right) and the
//! accessible name; the selected bot's name + preview + time live in its
//! button tooltip, and the chat header pill always names the selection.
//! Narrow (<600pt): the old 56pt tab-only rail; bots live in the drawer.
//! Icon bodies: crate::icons (docs/15-icon-rail-tooltip-plan.md).

use kumo_proto::BotProfile;
use rune::{col, el, icon, row, text, El, MotionIntent, ScrollSpec, Side, SystemMaterial, Transition};

use crate::bot_list;
use crate::icons;
use crate::mot;
use crate::state::{AppState, BotContextMenu, ConnectionStatus, RailTab, UiCommand};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

/// Wide rail width: 60pt content (bot buttons) + 2x10pt padding. The
/// collapsed-rail band research (56-72pt icon rails) plus the 52pt bot
/// avatar kap lands here; root_view subtracts exactly this.
pub const RAIL_W_WIDE: f32 = 80.0;
/// Narrow rail width (tab icons only; bots in the drawer overlay).
pub const RAIL_W_NARROW: f32 = 56.0;

const BOT_BTN: f32 = 60.0;
const BOT_AVATAR: f32 = 52.0;
const ICON_W_WIDE: f32 = 60.0;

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
        text.push_str(&format!(" · Daemon: {} · uptime {} sn", h.status, h.uptime_secs));
    } else if s.daemon_health_error.is_some() {
        text.push_str(" · Daemon: ulaşılamadı");
    }
    text
}

fn tab_icon(tab: RailTab) -> &'static rune::Icon {
    match tab {
        RailTab::Chat => &icons::CHAT,
        RailTab::Providers => &icons::PROVIDERS,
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
        .py(12.0)
        .gap(6.0)
        // Chrome recedes: the rail takes the deepest step so the chat surface
        // (the content) is the lightest thing in the window.
        .fill(theme.canvas)
        .system_material(SystemMaterial::Sidebar)
        .clip_x()
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.border_strong)
}

fn divider(theme: &UiTheme) -> El {
    el()
        .w_full()
        .center()
        .child(el().w(28.0).h(1.0).fill(theme.border))
}

/// One rail icon button (utility row): square hit box, 20pt glyph, full
/// label in the Side::Right tooltip + accessible name. The caller adds
/// .on_press(...).
fn icon_btn(key: &str, label: &str, help: &str, ic: &'static rune::Icon, theme: &UiTheme, w: f32, h: f32) -> El {
    el()
        .key(key.to_string())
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
        .token_hover_motion(mot::hover(), mot::hover())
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
    let ink = if selected { ident_ink } else { theme.text_secondary };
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
        .token_hover_motion(mot::hover(), mot::hover())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
        .center()
        .on_press(move |st: &mut AppState| st.tab = tab);
    if selected {
        btn = btn.child(
            el()
                .key("rail-selection")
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

fn status_block(s: &AppState, theme: &UiTheme) -> El {
    let status_text = status_help(s);
    let dot = el()
        .key("rail-status-dot")
        .role("img")
        .label(status_text.clone())
        .help(status_text)
        .help_side(Side::Right)
        .size(8.0, 8.0)
        .radius(radius::ROW)
        .fill(status_color(s, theme));
    el()
        .key("rail-status")
        .w_full()
        .h(8.0)
        .center()
        .child(dot)
}

/// Wide-layout bot button: the avatar stack entry (Grok/MausBot bot
/// rail). Same key/label/press semantics as the old bot-list row
/// (bot-{id}): press selects the bot AND lands on the chat tab (the
/// avatar IS the chat entry now); secondary press opens the same
/// row context menu. Tooltip carries name + state + preview + time.
fn bot_button(bot: &BotProfile, s: &AppState, theme: &UiTheme) -> El {
    let selected = s.selected_bot.as_deref() == Some(bot.id.as_str());
    let (ident, _ink) = bot_list::bot_identity_pair(bot);
    let busy = s.is_bot_busy(&bot.id);
    let pending = s.pending_approval_count(Some(&bot.id));

    let mut help = bot.name.clone();
    if busy {
        help.push_str(" · Çalışıyor…");
    } else {
        let preview = s.last_preview(&bot.id);
        if !preview.is_empty() {
            help.push_str(&format!(" · {preview}"));
            let time_label = s.last_time_label(&bot.id);
            if !time_label.is_empty() {
                help.push_str(&format!(" · {time_label}"));
            }
        }
    }
    if pending > 0 {
        help.push_str(&format!(" · {pending} onay bekliyor"));
    }

    let mut wrap = el()
        .key(format!("avatar-wrap-{}", bot.id))
        .size(BOT_AVATAR, BOT_AVATAR)
        .child(bot_list::avatar_slot_pose(bot, s, theme, BOT_AVATAR));
    if busy {
        wrap = wrap.child(bot_list::working_dot(bot, s, theme));
    }
    if pending > 0 {
        wrap = wrap.child(
            el()
                .key(format!("bot-approval-badge-{}", bot.id))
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
                ),
        );
    }

    let mut btn = el()
        .key(format!("bot-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .help(help)
        .help_side(Side::Right)
        .focusable(true)
        .w(BOT_BTN)
        .h(BOT_BTN)
        .min_w(BOT_BTN)
        .max_w(BOT_BTN)
        .shrink_by(0.0)
        .radius(radius::CARD)
        .fill(if selected {
            with_alpha(ident, 0.18)
        } else {
            with_alpha(theme.text, 0.0)
        })
        .focus_ring(FOCUS_RING_WIDTH, -FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::opacity().springs(mot::pair(mot::settle())))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .center()
        .on_press({
            let id = bot.id.clone();
            move |st: &mut AppState| {
                st.select_bot(&id);
                st.tab = RailTab::Chat;
                // Choosing a bot dismisses the narrow drawer (no-op wide).
                st.bot_drawer_open = false;
            }
        })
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
        })
        .child(wrap);
    if selected {
        btn = btn.border(1.0, with_alpha(ident, 0.45));
    }
    btn
}

/// Wide layout: ONE 80pt rail — utilities, bot stack, sections,
/// Settings and status at the foot. The bot stack scrolls in a
/// grow/min_h(0) viewport (the timeline pattern), so sections
/// stay anchored however many bots exist.
fn render_wide(s: &AppState, theme: &UiTheme) -> El {
    let (ident_fill, ident_ink) = s.selected_bot_profile().map(bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let icon_h = hit::MD;

    let mut bots = col().key("rail-bots").w_full().gap(6.0);
    if s.bots.is_empty() {
        bots = bots.child(
            el()
                .w_full()
                .center()
                .child(text("Bot yok").font(ts::MICRO).color(theme.text_faint)),
        );
    } else {
        for bot in &s.bots {
            bots = bots.child(bot_button(bot, s, theme));
        }
    }

    let mut out = shell(RAIL_W_WIDE, 10.0, theme)
        .child(
            icon_btn("rail-search", "Ara", "Ara (Ctrl+K)", &icons::MAGNIFYING_GLASS, theme, ICON_W_WIDE, icon_h)
                .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                    // Same open path as Ctrl+K (root_view palette_shortcut):
                    // the palette input takes focus as the card mounts.
                    st.palette_open = true;
                    st.header_model_menu_open = false;
                    st.bot_context_menu = None;
                    st.palette_selected = 0;
                    st.ensure_providers_loaded();
                    tx.focus_when_shown("palette-input", false);
                }),
        )
        .child(
            icon_btn("bot-list-create", "Yeni Bot", "Yeni Bot", &icons::PLUS, theme, ICON_W_WIDE, icon_h)
                .on_press(|st: &mut AppState| st.open_bot_create()),
        )
        .child(
            icon_btn("bot-list-refresh", "Botları yenile", "Botları yenile", &icons::REFRESH, theme, ICON_W_WIDE, icon_h)
                .on_press(|st: &mut AppState| {
                    st.send_command(UiCommand::LoadBots);
                }),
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
        .child(divider(theme));
    for tab in [RailTab::Chat, RailTab::Providers, RailTab::Usage, RailTab::Plugins, RailTab::Panels] {
        out = out.child(tab_button(tab, s, theme, ICON_W_WIDE, icon_h, ident_fill, ident_ink));
    }
    out.child(el().key("rail-spacer").grow(1.0))
        .child(tab_button(RailTab::Settings, s, theme, ICON_W_WIDE, icon_h, ident_fill, ident_ink))
        .child(status_block(s, theme))
        .child(row().h(4.0))
}

/// Narrow layout: the pre-merge 56pt tab rail (bots in the drawer).
/// Buttons are hit::MD squares; horizontal padding 6pt makes the content
/// box exactly 44pt wide.
fn render_narrow(s: &AppState, theme: &UiTheme) -> El {
    let (ident_fill, ident_ink) = s.selected_bot_profile().map(bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let mut out = shell(RAIL_W_NARROW, 6.0, theme);
    for tab in RailTab::ALL {
        out = out.child(tab_button(tab, s, theme, hit::MD, hit::MD, ident_fill, ident_ink));
    }
    out.child(el().key("rail-spacer").grow(1.0))
        .child(status_block(s, theme))
        .child(row().h(4.0))
}

pub fn render(s: &AppState, theme: &UiTheme, narrow: bool) -> El {
    if narrow {
        render_narrow(s, theme)
    } else {
        render_wide(s, theme)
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

    fn rail_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let (win_w, _win_h) = cx.window_size();
        render(s, &theme, win_w < 600.0)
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

    #[test]
    fn wide_rail_carries_bots_utilities_and_tabs() {
        let mut rt = Runtime::new(two_bots(), rail_view, (1280.0, 800.0), Env::new(true, 1.0));
        tick(&mut rt);
        for key in ["bot-bot-1", "bot-bot-2", "bot-list-create", "bot-list-refresh", "rail-search", "rail-Sohbet", "rail-Ayarlar"] {
            assert!(key_present(&rt, key), "wide rail mounts {key}");
        }
        assert_eq!(find(&rt, "bot-bot-1").label.as_deref(), Some("Alpha"));
        assert_eq!(find(&rt, "bot-list-create").label.as_deref(), Some("Yeni Bot"));
        assert_eq!(find(&rt, "bot-list-refresh").label.as_deref(), Some("Botları yenile"));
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
    fn narrow_rail_hides_bot_stack() {
        let mut rt = Runtime::new(two_bots(), rail_view, (412.0, 800.0), Env::new(true, 1.0));
        tick(&mut rt);
        assert!(!key_present(&rt, "bot-bot-1"), "narrow rail has no bot buttons (drawer instead)");
        assert!(key_present(&rt, "rail-Sohbet"), "narrow rail keeps the tab buttons");
    }
}
