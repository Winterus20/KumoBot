//! Settings screen (Phase 3 slice, plan 11 D16; web parity:
//! SettingsView + botsSettings sections, rune-docs/08 lines 108-113):
//! appearance rows (theme, mobile preview switch, compaction visibility),
//! Daemon connection profile (base URL, health, event cursor), MCP server
//! list (status badges, expandable rows), and the Vault key section
//! (name input, masked secret with show/hide, save state, saved list).
//! Data flows through state UiCommand/ClientEvent against kumo-client
//! (get_health, list_mcp_servers, list_vault_keys, set_vault_key,
//! delete_vault_key, set_base_url); appearance prefs are session-local
//! except avatar motion, which persists natively (state/core.rs).

use kumo_proto::{ArchivedBotSummary, McpServerStatus, McpServerSummary, VaultKeyEntry};
use rune::{col, el, icon, row, text, El, MotionIntent, ScrollSpec};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextInput};

use crate::icons;
use crate::mot;
use crate::state::{AppState, RailTab, ThemePref, UiCommand};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

mod archive;
mod mcp;
mod vault;

use archive::archive_section;
use mcp::mcp_section;
use vault::vault_section;

/// Reading measure shared with the chat column (760px, chat.rs).
const CONTENT_WIDTH: f32 = crate::chat::READING_MEASURE;

fn card(key: &str, theme: &UiTheme) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(14.0)
        .padding(16.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
}

fn section_header(title: &str, desc: &str, theme: &UiTheme) -> El {
    col()
        .gap(2.0)
        .child(
            text(title.to_string())
                .font(ts::TITLE)
                .color(theme.text),
        )
        .child(
            text(desc.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        )
}

fn field_label(label: &str, theme: &UiTheme) -> El {
    text(label.to_string())
        .font(ts::LABEL)
        .color(theme.text_secondary)
}

fn field_shell(key: &str, theme: &UiTheme, input: El) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .h(hit::SM)
        .px(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
        .center_y()
        .child(input)
}

fn switch_row(
    key: &str,
    label: &str,
    desc: &str,
    checked: bool,
    kit: &Kit,
    theme: &UiTheme,
    on_toggle: fn(&mut AppState),
) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(label.to_string()).font(ts::LABEL).color(theme.text))
                .child(
                    text(desc.to_string())
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        )
        .child(
            Switch::new(checked)
                .label(label.to_string())
                .hide_label()
                .on_toggle(on_toggle)
                .build(kit),
        )
}

fn theme_icon(pref: ThemePref) -> &'static rune::Icon {
    match pref {
        ThemePref::System => &icons::MONITOR,
        ThemePref::Light => &icons::SUN,
        ThemePref::Dark => &icons::MOON,
    }
}

fn theme_segment(s: &AppState, theme: &UiTheme) -> El {
    let (bot_fill, bot_ink) = s.selected_bot_profile().map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let seg = |pref: ThemePref| {
        let active = s.theme_pref == pref;
        let fill = if active { bot_fill } else { with_alpha(theme.text, 0.0) };
        let ink = if active { bot_ink } else { theme.text_secondary };
        el()
            .key(format!("theme-{}", pref.label()))
            .role("button")
            .label(format!("Tema: {}", pref.label()))
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .h(28.0)
            .px(10.0)
            .radius(radius::CARD)
            .fill(fill)
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .center()
            .on_press(move |st: &mut AppState| st.theme_pref = pref)
            .child(row().gap(6.0).center_y().child(icon(theme_icon(pref), 14.0).color(ink)).child(text(pref.label()).font(ts::LABEL).color(ink)))
    };
    row()
        .key("theme-segment")
        .role("group")
        .label(format!("Tema: {}", s.theme_pref.label()))
        .gap(2.0)
        .padding(4.0)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .child(seg(ThemePref::System))
        .child(seg(ThemePref::Light))
        .child(seg(ThemePref::Dark))
}

fn appearance_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    card("settings-appearance", theme)
        .child(section_header(
            "Görünüm",
            "Tema ve görünürlük tercihleri bu oturumda uygulanır.",
            theme,
        ))
        .child(
            row()
                .key("settings-theme-row")
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Tema").font(ts::LABEL).color(theme.text))
                        .child(
                            text("Sistem tercihi açık/koyu görünümü izler.")
                                .font(ts::LABEL)
                                .color(theme.text_secondary)
                                .wrap(),
                        ),
                )
                .child(theme_segment(s, theme)),
        )
        .child(switch_row(
            "settings-mobile-preview",
            "Mobil öngörünüm",
            "Mobil önizleme çerçevesini açar (geliştirme aracı).",
            s.mobile_preview,
            kit,
            theme,
            |st: &mut AppState| st.mobile_preview = !st.mobile_preview,
        ))
        .child(switch_row(
            "settings-compaction",
            "Compaction görünürlüğü",
            "Sohbette compaction özet satırlarını gösterir.",
            s.show_compaction,
            kit,
            theme,
            |st: &mut AppState| st.show_compaction = !st.show_compaction,
        ))
        .child(switch_row(
            "settings-avatar-motion",
            "Avatar hareketi",
            "Kapalıyken avatarlar her yerde durağan görünür.",
            s.avatar_motion_enabled,
            kit,
            theme,
            |st: &mut AppState| st.toggle_avatar_motion(),
        ))
}

fn kv_row(key: &str, value: String, value_color: rune::Color, theme: &UiTheme) -> El {
    row()
        .key(format!("daemon-kv-{key}"))
        .w_full()
        .gap(12.0)
        .child(
            el()
                .w(150.0)
                .child(text(key.to_string()).font(ts::LABEL).color(theme.text_secondary)),
        )
        // The value box takes the new words' width on `mot::travel()` (zeta 1.0, no
        // bounce) instead of the inherited root spring: "Bağlantı koptu, yeniden
        // deneniyor…" → "Bağlanıyor…" is 210.6 → 72.3 pt, and on the bouncy root it
        // passed its rest by 1.5 pt (gate: `overshoot settings-daemon/daemon-kv-Bağlantı`).
        // No interpolation is possible for a value the worker reports, so the swap
        // itself is a declared cut rather than a crossfade the gate would flag
        // (`text-swap`).
        .child(
            // Truncate (not wrap): the cursor-dir value is one long path
            // token; min_w(0)+truncate bounds it to the row at 412pt
            // instead of taking its 268pt intrinsic width past the edge.
            text(value)
                .font(ts::MONO)
                .color(value_color)
                .min_w(0.0)
                .truncate()
                .motion(mot::travel())
                .motion_intent(MotionIntent::CUT),
        )
}

fn daemon_section(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool) -> El {
    let health_text = if s.daemon_loading && s.daemon_health.is_none() {
        "Sorgulanıyor…".to_string()
    } else if let Some(h) = &s.daemon_health {
        format!(
            "{} · v{} · uptime {} sn · {} bot · {} eklenti",
            h.status, h.version, h.uptime_secs, h.active_bots, h.active_plugins
        )
    } else if let Some(e) = &s.daemon_health_error {
        e.clone()
    } else {
        "Henüz sorgulanmadı.".to_string()
    };
    let health_color = if s.daemon_health.is_none() && s.daemon_health_error.is_some() {
        theme.danger
    } else {
        theme.text
    };
    let mut out = card("settings-daemon", theme)
        .child(section_header(
            "Daemon bağlantısı",
            "Base URL, sağlık durumu ve event cursor konumu.",
            theme,
        ))
        .child(
            col()
                .key("daemon-url-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Base URL", theme))
                .child(field_shell(
                    "daemon-url-shell",
                    theme,
                    TextInput::new(&s.daemon_base_url_edit)
                        .width(None)
                        .plain()
                        .placeholder("http://127.0.0.1:8787")
                        .label("Base URL")
                        // The model accessor is what makes this field focusable at all:
                        // Rune focuses a text field only when its owner model is known
                        // (locally_focusable, crates/rune/src/runtime/input/focus/query.rs:191
                        // checks input.access.is_some()). Without it the field reports
                        // focusable: false and no tap or programmatic focus can reach it.
                        .on_edit(|st: &mut AppState| &mut st.daemon_base_url_edit)
                        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.apply_daemon_base_url()
                        })
                        .build(kit)
                        .key("daemon-url-input"),
                )),
        );
    if let Some(e) = &s.daemon_error {
        out = out.child(
            text(e.clone())
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    let apply_once = Button::new("Uygula ve yeniden bağlan")
        .variant(ButtonVariant::Submit)
        .on_press(|st: &mut AppState| st.apply_daemon_base_url())
        .build(kit);
    let refresh = Button::new("Yenile")
        .variant(ButtonVariant::Ghost)
        .on_press(|st: &mut AppState| {
            st.daemon_loading = true;
            st.send_command(UiCommand::LoadDaemonStatus);
        })
        .build(kit);
    let reset_cursor = Button::new("Cursor'ı sıfırla")
        .variant(ButtonVariant::Ghost)
        .on_press(|st: &mut AppState| {
            st.send_command(UiCommand::ResetDaemonCursor);
        })
        .build(kit);
    // Narrow: the three intrinsic buttons (~377pt) overflow the card inner
    // width at 412pt, so they stack; wide keeps the row. Same key either way.
    let apply_buttons = if narrow {
        col()
            .key("daemon-apply-row")
            .gap(8.0)
            .child(apply_once)
            .child(refresh)
            .child(reset_cursor)
    } else {
        row()
            .key("daemon-apply-row")
            .gap(8.0)
            .child(apply_once)
            .child(refresh)
            .child(reset_cursor)
    };
    out = out
        .child(apply_buttons)
        .child(kv_row(
            "Aktif base URL",
            s.daemon_base_url.clone(),
            theme.text,
            theme,
        ))
        .child(kv_row(
            "Bağlantı",
            s.connection.label().to_string(),
            theme.text,
            theme,
        ))
        .child(kv_row("Sağlık", health_text, health_color, theme))
        .child(kv_row(
            "Event cursor",
            format!("{} · {}", s.daemon_cursor, crate::cursor_dir().display()),
            theme.text,
            theme,
        ));
    out
}




/// Providers live inside Settings (no rail tab): this card pushes the
/// full providers screen (its own loading/login flows and poll gate key
/// off RailTab::Providers); the providers header carries the way back.
fn providers_section(kit: &Kit, theme: &UiTheme) -> El {
    card("settings-providers", theme)
        .child(section_header(
            "Sağlayıcılar",
            "Model sağlayıcıları, kurulum ve girişler. Bağlı her sağlayıcının modelleri sohbet model menüsünde seçilebilir.",
            theme,
        ))
        .child(
            Button::new("Sağlayıcıları yönet")
                .variant(ButtonVariant::Submit)
                .on_press(|st: &mut AppState| st.tab = RailTab::Providers)
                .build(kit)
                .key("settings-open-providers"),
        )
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool) -> El {
    let header = col()
        .key("settings-header")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(2.0)
        .fill(theme.card)
        .child(text("Ayarlar").font(ts::DOC).color(theme.text))
        .child(
            text("Görünüm, sağlayıcılar, daemon bağlantısı, MCP sunucuları, Vault anahtarları ve arşiv.")
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
    col()
        .key("settings")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.surface)
        .child(header)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .key("settings-center")
                        .w_full()
                        .center()
                        .child(
                            col()
                                .key("settings-content")
                                // min(760, available): at 412pt the fixed 760
                                // width overflowed the pane; w_full+max_w clamps
                                // to the real main width and stays 760 wide.
                                .w_full()
                                .max_w(CONTENT_WIDTH)
                                .px(20.0)
                                .py(16.0)
                                .gap(20.0)
                                .child(appearance_section(s, kit, theme))
                                .child(providers_section(kit, theme))
                                .child(daemon_section(s, kit, theme, narrow))
                                .child(mcp_section(s, kit, theme))
                                .child(vault_section(s, kit, theme))
                                .child(archive_section(s, kit, theme)),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Runtime};

    fn settings_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        let (win_w, _win_h) = cx.window_size();
        render(s, &kit, &theme, win_w < 600.0)
    }

    fn providers_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        crate::providers::render(s, &kit, &theme)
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

    fn click(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn settings_card_pushes_providers_screen() {
        let mut rt = Runtime::new(AppState::new(), settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let btn = centre(&find(&rt, "settings-open-providers"));
        click(&mut rt, btn);
        assert_eq!(rt.state.tab, RailTab::Providers, "providers open from inside Settings");
    }

    #[test]
    fn providers_back_button_returns_to_settings() {
        let mut s = AppState::new();
        s.tab = RailTab::Providers;
        let mut rt = Runtime::new(s, providers_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let back = centre(&find(&rt, "providers-back"));
        click(&mut rt, back);
        assert_eq!(rt.state.tab, RailTab::Settings, "back returns to Settings");
    }
}

