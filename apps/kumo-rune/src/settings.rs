//! Settings screen (Phase 3 slice, plan 11 D16; web parity:
//! SettingsView + botsSettings sections, rune-docs/08 lines 108-113):
//! a left-nav split (Görünüm / Kısayollar / Sağlayıcılar / Bot /
//! Bilgisayar / Bağlantı / MCP / Vault / İzinler / Arşiv); each section
//! shows in the right pane — Bot and Bilgisayar embed the per-bot
//! sections the right panel's Bot tab used to carry (bot_panel's
//! provider / advanced / computer sections), Sağlayıcılar embeds the
//! providers body (providers::content) instead of jumping to a full
//! screen, so `settings_content` stays
//! the one scroll owner and no card wraps the providers body. Plus a
//! search box that filters section/row labels and jumps to the hit's
//! section. Each pane section stays its own card fn (providers
//! aside); render picks one pane by
//! `AppState::settings_section`. Narrow windows
//! (<600pt) collapse the nav behind the header "Bölümler" toggle
//! (the DESIGN §6 drawer pattern, inline above the pane).
//! Data flows through state UiCommand/ClientEvent against kumo-client
//! (get_health, list_mcp_servers, list_vault_keys, set_vault_key,
//! delete_vault_key, set_base_url); theme, base URL, panel widths,
//! the approval-mode choice, avatar motion and the RunePrefs
//! behaviour switches persist natively to cursor_dir/rune-prefs.json
//! (state/core.rs; wasm keeps them in-session).

use kumo_proto::{ArchivedBotSummary, McpServerStatus, McpServerSummary, VaultKeyEntry};
use rune::{col, el, icon, row, text, El, MotionIntent, ScrollSpec};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextInput};

use crate::icons;
use crate::mot;
use crate::state::{fold_tr, AppState, SettingsSection, ThemePref, UiCommand};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

mod archive;
mod bot;
mod mcp;
mod tool_policies;
mod vault;

use archive::archive_section;
use bot::{bot_pane, computer_pane};
use mcp::mcp_section;
use tool_policies::tool_policies_section;
use vault::vault_section;

/// Reading measure shared with the chat column (760px, chat.rs).
const CONTENT_WIDTH: f32 = crate::chat::READING_MEASURE;

fn card(key: &str, theme: &UiTheme) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(14.0)
        .padding(18.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
}

/// Small inset icon tile heading a card section (DESIGN §6 card language:
/// raised card + hairline; the tile stays on the recessed step so section
/// icons read as quiet markers, not accent surfaces). Decorative beside
/// the visible title text, so it carries no accessible name of its own.
fn section_icon_tile(ic: &'static rune::Icon, theme: &UiTheme) -> El {
    el().w(hit::SM)
        .h(hit::SM)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .center()
        .child(icon(ic, 16.0).color(theme.text_secondary))
}

/// Card header with a leading icon tile (the one header every
/// section uses since Wave-2A folded the plain header away).
fn section_header_with_icon(
    ic: &'static rune::Icon,
    title: &str,
    desc: &str,
    theme: &UiTheme,
) -> El {
    row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(section_icon_tile(ic, theme))
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(title.to_string()).font(ts::TITLE).color(theme.text))
                .child(
                    text(desc.to_string())
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        )
}

/// Hairline rule between a card's header block and its body rows.
fn card_divider(key: &str, theme: &UiTheme) -> El {
    el().key(key.to_string()).w_full().h(1.0).fill(theme.border)
}

/// Subtle hairline rule between rows inside a card section.
fn row_divider(key: &str, theme: &UiTheme) -> El {
    el().key(key.to_string())
        .w_full()
        .h(1.0)
        .fill(theme.separator)
}

/// Recessed empty/loading note inside a list card (same inset + ROW +
/// hairline shell as the list rows it stands in for).
fn empty_note(key: &str, msg: &str, theme: &UiTheme) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .padding(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            text(msg.to_string())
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
        .py(2.0)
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
    let (bot_fill, bot_ink) = s
        .selected_bot_profile()
        .map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let seg = |pref: ThemePref| {
        let active = s.theme_pref == pref;
        let ink = if active {
            bot_ink
        } else {
            theme.text_secondary
        };
        let mut item = el()
            .key(format!("theme-{}", pref.label()))
            .role("button")
            .label(format!("Tema: {}", pref.label()))
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .h(28.0)
            .px(10.0)
            .radius(radius::CARD)
            .fill(with_alpha(theme.text, 0.0))
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .press_scale(0.96)
            .token_press_motion(mot::press(), mot::press())
            .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
            .center()
            .on_press(move |st: &mut AppState| st.set_theme_pref(pref));
        if active {
            item = item.child(
                el().key("theme-segment-pill")
                    .matched("theme-segment-pill")
                    .matched_in_place()
                    .matched_motion(mot::chip())
                    .pin(Some(-10.0), Some(0.0), Some(-10.0), Some(0.0))
                    .radius(radius::CARD)
                    .fill(bot_fill),
            );
        }
        item.child(
            row()
                .key(format!("theme-label-{}", pref.label()))
                .gap(6.0)
                .center_y()
                .child(icon(theme_icon(pref), 14.0).color(ink))
                .child(text(pref.label()).font(ts::LABEL).color(ink)),
        )
    };
    row()
        .key("theme-segment")
        .role("group")
        .label(format!("Tema: {}", s.theme_pref.label()))
        .gap(2.0)
        .padding(4.0)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(seg(ThemePref::System))
        .child(seg(ThemePref::Light))
        .child(seg(ThemePref::Dark))
}

/// Appearance card: theme segment, avatar motion, and the Wave-2A
/// RunePrefs behaviour switches (each setter persists to
/// rune-prefs.json; Wave-2B binds the timeline/tick/composer
/// readers). The dead "Mobil öngörünüm" / "Compaction görünürlüğü"
/// switches and their state fields were removed in Wave-2A (grep:
/// no consumer outside the old definition/init).
fn appearance_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    card("settings-appearance", theme)
        .child(section_header_with_icon(
            &icons::APPEARANCE,
            "Görünüm",
            "Tema ve davranış tercihleri bu cihazda saklanır.",
            theme,
        ))
        .child(card_divider("settings-appearance-header-divider", theme))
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
        .child(card_divider("settings-appearance-divider", theme))
        .child(switch_row(
            "settings-avatar-motion",
            "Avatar hareketi",
            "Kapalıyken avatarlar her yerde durağan görünür.",
            s.avatar_motion_enabled,
            kit,
            theme,
            |st: &mut AppState| st.toggle_avatar_motion(),
        ))
        .child(card_divider("settings-behaviour-divider", theme))
        .child(
            col()
                .key("settings-behaviour-list")
                .w_full()
                .gap(10.0)
                .child(switch_row(
                    "settings-pref-thinking",
                    "Düşünme blokları varsayılan açık",
                    "Yeni düşünme blokları açık başlar; elle kapatılan blok kapalı kalır.",
                    s.rune_prefs.default_open_thinking,
                    kit,
                    theme,
                    |st: &mut AppState| {
                        let next = !st.rune_prefs.default_open_thinking;
                        st.set_default_open_thinking(next);
                    },
                ))
                .child(row_divider("settings-pref-thinking-divider", theme))
                .child(switch_row(
                    "settings-pref-approval",
                    "Onay detayı varsayılan açık",
                    "Yeni onay kartlarının detayı açık başlar.",
                    s.rune_prefs.default_open_approval,
                    kit,
                    theme,
                    |st: &mut AppState| {
                        let next = !st.rune_prefs.default_open_approval;
                        st.set_default_open_approval(next);
                    },
                ))
                .child(row_divider("settings-pref-approval-divider", theme))
                .child(switch_row(
                    "settings-pref-avatar-gaze",
                    "Avatar bakış takibi",
                    "İmleç avatarın üstündeyken bakışı izler; sol panel satırlarında ve önizlemede.",
                    s.rune_prefs.avatar_gaze_enabled,
                    kit,
                    theme,
                    |st: &mut AppState| {
                        let next = !st.rune_prefs.avatar_gaze_enabled;
                        st.set_avatar_gaze_enabled(next);
                    },
                ))
                .child(row_divider("settings-pref-avatar-gaze-divider", theme))
                .child(switch_row(
                    "settings-pref-stick-bottom",
                    "Sohbeta yapışık kaydırma (stick-bottom)",
                    "Yeni iletiler gelince sohbet dibe yapışık kalır; yukarı kaydırınca bırakır.",
                    s.rune_prefs.chat_stick_bottom,
                    kit,
                    theme,
                    |st: &mut AppState| {
                        let next = !st.rune_prefs.chat_stick_bottom;
                        st.set_chat_stick_bottom(next);
                    },
                ))
                .child(row_divider("settings-pref-stick-bottom-divider", theme))
                .child(switch_row(
                    "settings-pref-send-shortcut",
                    "Gönder: Ctrl+Enter",
                    "Açıkken Ctrl+Enter gönderir ve Enter satır atlar; kapalıyken Enter gönderir.",
                    s.rune_prefs.send_shortcut_ctrl_enter,
                    kit,
                    theme,
                    |st: &mut AppState| {
                        let next = !st.rune_prefs.send_shortcut_ctrl_enter;
                        st.set_send_shortcut_ctrl_enter(next);
                    },
                )),
        )
}

fn kv_row(key: &str, value: String, value_color: rune::Color, theme: &UiTheme) -> El {
    row()
        .key(format!("daemon-kv-{key}"))
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            el().w(150.0).child(
                text(key.to_string())
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            ),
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

/// Apply the edited base URL and, on success, persist it to
/// rune-prefs.json (the poll safety net also catches the worker's
/// DaemonBaseUrlApplied echo in state/events.rs).
fn apply_base_url(st: &mut AppState) {
    st.apply_daemon_base_url();
    if st.daemon_error.is_none() {
        let url = st.daemon_base_url_edit.text.trim().to_string();
        if !url.is_empty() {
            st.daemon_base_url = url;
            st.persist_rune_prefs();
        }
    }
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
        .child(section_header_with_icon(
            &icons::SERVER,
            "Daemon bağlantısı",
            "Base URL, sağlık durumu ve event cursor konumu.",
            theme,
        ))
        .child(card_divider("settings-daemon-header-divider", theme))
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
                        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| apply_base_url(st))
                        .build(kit)
                        .key("daemon-url-input"),
                )),
        );
    if let Some(e) = &s.daemon_error {
        out = out.child(text(e.clone()).font(ts::LABEL).color(theme.danger).wrap());
    }
    let apply_once = Button::new("Uygula ve yeniden bağlan")
        .variant(ButtonVariant::Submit)
        .on_press(|st: &mut AppState| apply_base_url(st))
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
    let status_group = col()
        .key("daemon-status-group")
        .w_full()
        .gap(6.0)
        .child(field_label("Durum", theme))
        .child(
            col()
                .key("daemon-status-list")
                .w_full()
                .padding(10.0)
                .gap(8.0)
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.border)
                .child(kv_row(
                    "Aktif base URL",
                    s.daemon_base_url.clone(),
                    theme.text,
                    theme,
                ))
                .child(row_divider("daemon-kv-divider-0", theme))
                .child(kv_row(
                    "Bağlantı",
                    s.connection.label().to_string(),
                    theme.text,
                    theme,
                ))
                .child(row_divider("daemon-kv-divider-1", theme))
                .child(kv_row("Sağlık", health_text, health_color, theme))
                .child(row_divider("daemon-kv-divider-2", theme))
                .child(kv_row(
                    "Event cursor",
                    format!("{} · {}", s.daemon_cursor, crate::cursor_dir().display()),
                    theme.text,
                    theme,
                )),
        );
    out = out
        .child(apply_buttons)
        .child(card_divider("settings-daemon-divider", theme))
        .child(status_group);
    out
}

/// Read-only shortcut catalogue. There is no pure shortcut-list builder
/// in state/palette.rs: the only palette-side source is the informational
/// row's hint string ("Ctrl+K · Ctrl+1-9 · Alt+Yukarı/Aşağı · Ctrl+/"),
/// whose tokens `shortcut_rows` expands (the Alt compound becomes two
/// rows). The static mirror below is the fallback for when a stale
/// palette filter hides that row from `palette_items()`; the inline
/// tests pin the mirror against the live palette hint so the two cannot
/// drift silently. No rebinding exists or is promised — the card says so.
const SHORTCUT_ROWS_FALLBACK: [(&str, &str); 5] = [
    ("Ctrl+K", "Komut paletini aç/kapat"),
    ("Ctrl+/", "Kısayolları aç"),
    ("Ctrl+1-9", "İlk dokuz bottan birine git"),
    ("Alt+Yukarı", "Önceki bota git"),
    ("Alt+Aşağı", "Sonraki bota git"),
];

fn shortcut_rows(s: &AppState) -> Vec<(&'static str, &'static str)> {
    let items = s.palette_items();
    let hint = items
        .iter()
        .map(|item| item.hint.as_str())
        .find(|hint| hint.contains("Alt+Yukarı/Aşağı"))
        .unwrap_or("");
    let mut rows: Vec<(&'static str, &'static str)> = Vec::new();
    for token in hint.split(" · ") {
        match token {
            "Ctrl+K" => rows.push(("Ctrl+K", "Komut paletini aç/kapat")),
            "Ctrl+/" => rows.push(("Ctrl+/", "Kısayolları aç")),
            "Ctrl+1-9" => rows.push(("Ctrl+1-9", "İlk dokuz bottan birine git")),
            "Alt+Yukarı/Aşağı" => {
                rows.push(("Alt+Yukarı", "Önceki bota git"));
                rows.push(("Alt+Aşağı", "Sonraki bota git"));
            }
            _ => {}
        }
    }
    if rows.is_empty() {
        SHORTCUT_ROWS_FALLBACK.to_vec()
    } else {
        rows
    }
}

/// One shortcut row: keycap chip (same recessed chip as the model-menu
/// keyboard hints in chat.rs) + the action it triggers. Read-only: the
/// chip is a label, not a button, and takes no press handler.
fn shortcut_row(chord: &str, action: &str, idx: usize, theme: &UiTheme) -> El {
    row()
        .key(format!("settings-shortcut-{idx}"))
        .w_full()
        .py(2.0)
        .gap(10.0)
        .center_y()
        .child(
            el().key(format!("settings-shortcut-key-{idx}"))
                .h(18.0)
                .px(6.0)
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.border)
                .center()
                .shrink_by(0.0)
                .child(
                    text(chord.to_string())
                        .font(ts::MICRO)
                        .color(theme.text_secondary),
                ),
        )
        .child(
            col().grow(1.0).min_w(0.0).child(
                text(action.to_string())
                    .font(ts::LABEL)
                    .color(theme.text)
                    .wrap(),
            ),
        )
}

/// Keyboard shortcuts card (read-only mirror of the palette list).
fn shortcuts_section(s: &AppState, theme: &UiTheme) -> El {
    let mut list = col().key("settings-shortcuts-list").w_full().gap(8.0);
    for (idx, (chord, action)) in shortcut_rows(s).iter().enumerate() {
        if idx > 0 {
            list = list.child(row_divider(
                &format!("settings-shortcut-divider-{idx}"),
                theme,
            ));
        }
        list = list.child(shortcut_row(chord, action, idx, theme));
    }
    card("settings-shortcuts", theme)
        .child(section_header_with_icon(
            &icons::BULLET_LIST,
            "Klavye kısayolları",
            "Komut paletinde de listelenen kısayollar. Kısayollar sabittir; yeniden bağlama yoktur.",
            theme,
        ))
        .child(card_divider("settings-shortcuts-divider", theme))
        .child(list)
}

/// Sağlayıcılar pane: the providers body embedded in the Settings
/// pane (no `card()` wrapper — the body carries its own cards, so a
/// card here would nest one card inside another). The shared section
/// header (the MCP pattern: grow column around
/// `section_header_with_icon`) carries the tile, title and status
/// summary; the Yenile ghost sits beside it on the same row.
/// `settings_content` owns the measure and the one scroll.
fn providers_section(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool) -> El {
    let summary = crate::providers::status_summary(s);
    col()
        .key("settings-providers")
        .w_full()
        .gap(14.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(section_header_with_icon(
                    &icons::PROVIDERS,
                    "Sağlayıcılar",
                    &summary,
                    theme,
                )))
                .child(
                    Button::new("Yenile")
                        .variant(ButtonVariant::Ghost)
                        .disabled(s.providers_loading)
                        .on_press(|st: &mut AppState| st.refresh_providers())
                        .build(kit)
                        .key("settings-providers-refresh")
                        .shrink_by(0.0),
                ),
        )
        .child(card_divider("settings-providers-header-divider", theme))
        .child(crate::providers::content(s, kit, theme, narrow))
}

/// Nav icon per section (existing card icons, one per pane).
fn settings_section_icon(section: SettingsSection) -> &'static rune::Icon {
    match section {
        SettingsSection::Appearance => &icons::APPEARANCE,
        SettingsSection::Shortcuts => &icons::BULLET_LIST,
        SettingsSection::Providers => &icons::PROVIDERS,
        SettingsSection::Bot => &icons::CUBE,
        SettingsSection::Computer => &icons::MONITOR,
        SettingsSection::Connection => &icons::SERVER,
        SettingsSection::Mcp => &icons::PLUGINS,
        SettingsSection::Vault => &icons::APPROVALS,
        SettingsSection::Permissions => &icons::APPROVALS,
        SettingsSection::Archive => &icons::CHAT,
    }
}

/// One left-nav row: icon + label, selected state by fill + ink
/// (never colour alone). Pressing selects the section through the
/// one gate (`open_settings_section`); in narrow mode the press also
/// closes the drawer list.
fn settings_nav_item(section: SettingsSection, s: &AppState, theme: &UiTheme) -> El {
    let active = s.settings_section == section;
    let ink = if active {
        theme.text
    } else {
        theme.text_secondary
    };
    let mut item = el()
        .key(format!("settings-nav-{}", section.key()))
        .role("button")
        .label(section.label().to_string())
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .w_full()
        .h(hit::MD)
        .px(10.0)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .press_scale(0.98)
        .token_press_motion(mot::press(), mot::press())
        .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
        .on_press(move |st: &mut AppState| {
            st.open_settings_section(section);
            st.settings_nav_open = false;
        });
    if active {
        item = item.child(
            el().key("settings-nav-pill")
                .matched("settings-nav-pill")
                .matched_in_place()
                .matched_motion(mot::row())
                .pin(Some(-10.0), Some(0.0), Some(-10.0), Some(0.0))
                .radius(radius::ROW)
                .fill(theme.selected_fill)
                .border(1.0, theme.border),
        );
    }
    item.child(
        row()
            .key(format!("settings-nav-row-{}", section.key()))
            .w_full()
            .h_full()
            .gap(10.0)
            .center_y()
            .child(icon(settings_section_icon(section), 16.0).color(ink))
            .child(
                col()
                    .grow(1.0)
                    .child(text(section.label()).font(ts::LABEL).color(ink)),
            )
            .child(if active {
                icon(&icons::CHECK, 14.0).color(theme.accent)
            } else {
                el().size(14.0, 14.0)
            }),
    )
}

/// The section list (wide side column and narrow drawer share it).
fn settings_nav_list(s: &AppState, theme: &UiTheme) -> El {
    let mut out = col()
        .key("settings-nav-list")
        .w_full()
        .gap(4.0)
        .child(text("Bölümler").font(ts::MICRO).color(theme.text_faint));
    for section in SettingsSection::ALL {
        out = out.child(settings_nav_item(section, s, theme));
    }
    out
}

/// Searchable settings rows: (section, label) pairs matched against
/// the query with the Turkish fold. Section titles are rows of their
/// own so a title search lands on exactly one hit per section.
fn settings_search_catalog() -> Vec<(SettingsSection, &'static str)> {
    use SettingsSection::*;
    vec![
        (Appearance, "Görünüm"),
        (Appearance, "Tema"),
        (Appearance, "Avatar hareketi"),
        (Appearance, "Düşünme blokları varsayılan açık"),
        (Appearance, "Onay detayı varsayılan açık"),
        (Appearance, "Avatar bakış takibi"),
        (Appearance, "Sohbeta yapışık kaydırma (stick-bottom)"),
        (Appearance, "Gönder: Ctrl+Enter"),
        (Shortcuts, "Kısayollar"),
        (Shortcuts, "Klavye kısayolları"),
        (Shortcuts, "Komut paleti"),
        (Shortcuts, "Önceki bota git"),
        (Shortcuts, "Sonraki bota git"),
        (Providers, "Sağlayıcılar"),
        (Providers, "Model sağlayıcıları"),
        (Providers, "API anahtarı"),
        (Providers, "CLI kur"),
        (Providers, "CLI güncelle"),
        (Providers, "Giriş yap"),
        (Providers, "Sağlayıcıyı kaldır"),
        (Bot, "Bot"),
        (Bot, "Sağlayıcı"),
        (Bot, "Model"),
        (Bot, "Gelişmiş"),
        (Bot, "Base URL"),
        (Bot, "Delegasyon derinliği"),
        (Computer, "Bilgisayar"),
        (Computer, "Bilgisayar kullanımı"),
        (Computer, "Uçuş"),
        (Computer, "İzin"),
        (Computer, "Denetim kaydı"),
        (Connection, "Bağlantı"),
        (Connection, "Daemon bağlantısı"),
        (Connection, "Base URL"),
        (Connection, "Event cursor"),
        (Mcp, "MCP"),
        (Mcp, "MCP sunucuları"),
        (Vault, "Vault"),
        (Vault, "Vault anahtarları"),
        (Vault, "Anahtar adı"),
        (Vault, "Gizli değer"),
        (Permissions, "İzinler"),
        (Permissions, "Kalıcı izinler"),
        (Permissions, "Geri al"),
        (Archive, "Arşiv"),
        (Archive, "Arşivlenmiş botlar"),
    ]
}

/// Hits for a query: label substring after `fold_tr` on both sides.
/// An empty query has no hits (the results block stays hidden).
fn settings_search_hits(query: &str) -> Vec<(SettingsSection, &'static str)> {
    let q = fold_tr(query.trim());
    if q.is_empty() {
        return Vec::new();
    }
    settings_search_catalog()
        .into_iter()
        .filter(|(_, label)| fold_tr(label).contains(&q))
        .collect()
}

/// Settings search box + live results. A hit press jumps to its
/// section through the one gate (`open_settings_section`) and clears
/// the query; the list is tiny, so filtering is instant with no
/// debounce.
fn settings_search_block(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col()
        .key("settings-search-wrap")
        .w_full()
        .px(24.0)
        .py(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.border)
        .child(
            col()
                .key("settings-search")
                .w_full()
                .gap(6.0)
                .child(field_shell(
                    "settings-search-shell",
                    theme,
                    TextInput::new(&s.settings_search_edit)
                        .width(None)
                        .plain()
                        .leading_icon(&icons::MAGNIFYING_GLASS)
                        .placeholder("Ayar ara…")
                        .label("Ayar ara")
                        .on_edit(|st: &mut AppState| &mut st.settings_search_edit)
                        .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.settings_search_query = st.settings_search_edit.text.clone();
                        })
                        .build(kit)
                        .key("settings-search-input"),
                )),
        );
    if !s.settings_search_query.trim().is_empty() {
        let hits = settings_search_hits(&s.settings_search_query);
        let mut results = col()
            .key("settings-search-results")
            .w_full()
            .pt(6.0)
            .gap(4.0);
        if hits.is_empty() {
            results = results.child(empty_note("settings-search-empty", "Sonuç yok.", theme));
        }
        for (idx, (section, label)) in hits.iter().enumerate() {
            let section = *section;
            results =
                results.child(
                    el().key(format!("settings-search-hit-{idx}"))
                        .role("button")
                        .label(label.to_string())
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .w_full()
                        .h(hit::SM)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(theme.inset)
                        .border(1.0, theme.border)
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .on_press(move |st: &mut AppState| {
                            st.open_settings_section(section);
                            st.settings_nav_open = false;
                            st.settings_search_edit = Default::default();
                            st.settings_search_query.clear();
                        })
                        .child(
                            row()
                                .w_full()
                                .gap(10.0)
                                .center_y()
                                .child(col().grow(1.0).child(
                                    text(label.to_string()).font(ts::LABEL).color(theme.text),
                                ))
                                .child(
                                    text(section.label())
                                        .font(ts::CAPTION)
                                        .color(theme.text_faint),
                                ),
                        ),
                );
        }
        out = out.child(results);
    }
    out
}

/// The selected section's pane (the Wave-1 card fns, one per pane;
/// Sağlayıcılar embeds the providers body without a card wrapper).
fn settings_pane(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool) -> El {
    match s.settings_section {
        SettingsSection::Appearance => appearance_section(s, kit, theme),
        SettingsSection::Shortcuts => shortcuts_section(s, theme),
        SettingsSection::Providers => providers_section(s, kit, theme, narrow),
        SettingsSection::Bot => bot_pane(s, kit, theme),
        SettingsSection::Computer => computer_pane(s, kit, theme),
        SettingsSection::Connection => daemon_section(s, kit, theme, narrow),
        SettingsSection::Mcp => mcp_section(s, kit, theme),
        SettingsSection::Vault => vault_section(s, kit, theme),
        SettingsSection::Permissions => tool_policies_section(s, kit, theme),
        SettingsSection::Archive => archive_section(s, kit, theme),
    }
}

/// Scrolling content pane for the selected section (centered 760
/// measure, as before the split).
fn settings_content(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool) -> El {
    col()
        .key("settings-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col().key("settings-center").w_full().center().child(
                col()
                    .key("settings-content")
                    // min(760, available): at 412pt the fixed 760
                    // width overflowed the pane; w_full+max_w clamps
                    // to the real main width and stays 760 wide.
                    .w_full()
                    .max_w(CONTENT_WIDTH)
                    .px(20.0)
                    .py(16.0)
                    .child(settings_pane(s, kit, theme, narrow)),
            ),
        )
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool) -> El {
    let mut header = row()
        .key("settings-header")
        .w_full()
        .px(24.0)
        .py(20.0)
        .gap(12.0)
        .fill(theme.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
        .center_y()
        .child(section_icon_tile(&icons::SETTINGS, theme))
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text("Ayarlar").font(ts::DOC).color(theme.text))
                .child(
                    text("Görünüm, kısayollar, sağlayıcılar, bot, bilgisayar, bağlantı, MCP, vault, izinler ve arşiv.")
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        );
    if narrow {
        // Narrow drawer toggle (DESIGN §6): the section list opens
        // above the pane instead of the wide side column.
        header = header.child(
            Button::new("Bölümler")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| {
                    st.settings_nav_open = !st.settings_nav_open;
                })
                .build(kit)
                .key("settings-nav-toggle"),
        );
    }
    let body = if narrow {
        let mut col_body = col()
            .key("settings-body-narrow")
            .w_full()
            .grow(1.0)
            .min_h(0.0);
        if s.settings_nav_open {
            col_body = col_body.child(
                col()
                    .key("settings-nav-drawer")
                    .w_full()
                    .px(12.0)
                    .py(12.0)
                    .fill(theme.surface)
                    .border_sides([0.0, 0.0, 1.0, 0.0], theme.border)
                    .child(settings_nav_list(s, theme)),
            );
        }
        col_body.child(settings_content(s, kit, theme, narrow))
    } else {
        row()
            .key("settings-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .key("settings-nav")
                    .w(200.0)
                    .h_full()
                    .px(12.0)
                    .py(12.0)
                    .fill(theme.surface)
                    .border_sides([0.0, 1.0, 0.0, 0.0], theme.border)
                    .child(settings_nav_list(s, theme)),
            )
            .child(settings_content(s, kit, theme, narrow))
    };
    col()
        .key("settings")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.surface)
        .child(header)
        .child(settings_search_block(s, kit, theme))
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{RailTab, UiCommand};
    use rune::{Cx, ElementInfo, Env, Runtime};

    fn settings_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        let (win_w, _win_h) = cx.window_size();
        render(s, &kit, &theme, win_w < 600.0)
    }

    fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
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

    /// Minimal ready API-key catalog entry — the same fixture shape
    /// as the providers.rs test helper (`entry`), which is private
    /// to that module, so it is spelled out once here and shared by
    /// the pane tests below.
    fn demo_provider_entry() -> kumo_proto::ProviderCatalogEntry {
        use kumo_proto::{
            ProviderAuthKind, ProviderInstallState, ProviderKind, ProviderSetupStep,
        };
        kumo_proto::ProviderCatalogEntry {
            setup_step: ProviderSetupStep::Ready,
            device_sign_in_available: false,
            id: "demo".to_string(),
            label: "Demo".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available: true,
            status_detail: None,
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::NotRequired,
        }
    }

    #[test]
    fn nav_providers_opens_pane_inside_settings() {
        let mut s = AppState::new();
        s.tab = RailTab::Settings;
        // Seeded catalog: the pane must render the loaded body (rail +
        // detail), not the loading skeleton an unseeded state shows.
        s.providers = vec![demo_provider_entry()];
        s.providers_loaded = true;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "settings-nav-saglayicilar"),
            "nav lists Sağlayıcılar"
        );
        assert!(
            !has_key(&rt, "settings-open-providers"),
            "no intermediate providers card button"
        );
        assert!(
            !has_key(&rt, "settings-providers"),
            "providers pane not shown before the nav press"
        );
        let item = centre(&find(&rt, "settings-nav-saglayicilar"));
        click(&mut rt, item);
        assert_eq!(
            rt.state.tab,
            RailTab::Settings,
            "nav press stays on the Settings tab"
        );
        assert_eq!(
            rt.state.settings_section,
            SettingsSection::Providers,
            "nav press selects the Providers pane"
        );
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            has_key(&rt, "settings-providers"),
            "providers pane renders inside Settings"
        );
        assert!(
            has_key(&rt, "providers-content"),
            "providers body renders inside the pane"
        );
        assert!(
            has_key(&rt, "providers-body"),
            "loaded catalog renders the rail+detail body, not the skeleton"
        );
        assert!(
            has_key(&rt, "settings-nav-pill"),
            "providers nav row shows the active pill"
        );
        assert!(
            !has_key(&rt, "providers-back"),
            "no full-screen back button inside the pane"
        );
    }

    #[test]
    fn settings_search_hit_opens_providers_pane() {
        let mut s = AppState::new();
        s.tab = RailTab::Settings;
        s.settings_search_query = "Sağlayıcılar".to_string();
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let hit = centre(&find(&rt, "settings-search-hit-0"));
        click(&mut rt, hit);
        assert_eq!(
            rt.state.tab,
            RailTab::Settings,
            "search hit stays on the Settings tab"
        );
        assert_eq!(
            rt.state.settings_section,
            SettingsSection::Providers,
            "search hit selects the Providers pane"
        );
        assert!(
            rt.state.settings_search_query.is_empty(),
            "hit press clears the query"
        );
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            has_key(&rt, "settings-providers"),
            "providers pane renders after the search hit"
        );
        assert!(
            has_key(&rt, "providers-content"),
            "providers body renders inside the pane"
        );
        assert!(
            !has_key(&rt, "providers-back"),
            "no full-screen back button inside the pane"
        );
    }

    #[test]
    fn nav_item_switches_pane() {
        let mut rt = Runtime::new(
            AppState::new(),
            settings_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "settings-appearance"),
            "default pane is Görünüm"
        );
        let item = centre(&find(&rt, "settings-nav-vault"));
        click(&mut rt, item);
        assert_eq!(rt.state.settings_section, SettingsSection::Vault);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            has_key(&rt, "settings-vault"),
            "vault pane renders after nav press"
        );
        assert!(!has_key(&rt, "settings-appearance"), "previous pane leaves");
    }

    #[test]
    fn settings_search_hits_match_labels_tr() {
        let hits = settings_search_hits("tema");
        assert!(
            hits.iter()
                .any(|(sec, _)| *sec == SettingsSection::Appearance),
            "tema -> Görünüm"
        );
        let hits = settings_search_hits("VAULT");
        assert!(
            hits.iter().any(|(sec, _)| *sec == SettingsSection::Vault),
            "vault -> Vault"
        );
        let hits = settings_search_hits("GÖRÜNÜM");
        assert!(
            hits.iter()
                .any(|(sec, _)| *sec == SettingsSection::Appearance),
            "Turkish fold finds Görünüm"
        );
        assert!(
            settings_search_hits("").is_empty(),
            "empty query hides results"
        );
        assert!(settings_search_hits("zzz").is_empty(), "no label matches");
        // The two panes that took over the right panel's moved sections
        // are searchable under their own words.
        let hits = settings_search_hits("bilgisayar");
        assert!(
            hits.iter().any(|(sec, _)| *sec == SettingsSection::Computer),
            "bilgisayar -> Bilgisayar"
        );
        let hits = settings_search_hits("uçuş");
        assert!(
            hits.iter().any(|(sec, _)| *sec == SettingsSection::Computer),
            "uçuş -> Bilgisayar"
        );
        let hits = settings_search_hits("gelişmiş");
        assert!(
            hits.iter().any(|(sec, _)| *sec == SettingsSection::Bot),
            "gelişmiş -> Bot"
        );
        let hits = settings_search_hits("model");
        assert!(
            hits.iter().any(|(sec, _)| *sec == SettingsSection::Bot),
            "model -> Bot"
        );
    }

    #[test]
    fn appearance_pane_lists_rune_pref_switches() {
        let mut rt = Runtime::new(
            AppState::new(),
            settings_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        for key in [
            "settings-avatar-motion",
            "settings-pref-thinking",
            "settings-pref-approval",
            "settings-pref-avatar-gaze",
            "settings-pref-stick-bottom",
            "settings-pref-send-shortcut",
        ] {
            assert!(has_key(&rt, key), "switch row {key}");
        }
        assert!(has_key(&rt, "settings-search-input"), "settings search box");
        assert!(has_key(&rt, "settings-nav-gorunum"), "nav lists Görünüm");
        assert!(has_key(&rt, "settings-nav-vault"), "nav lists Vault");
    }

    #[test]
    fn dead_appearance_switches_are_removed() {
        let mut rt = Runtime::new(
            AppState::new(),
            settings_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        assert!(
            !has_key(&rt, "settings-mobile-preview"),
            "dead mobile-preview switch"
        );
        assert!(
            !has_key(&rt, "settings-compaction"),
            "dead compaction switch"
        );
        // The live appearance controls stay.
        assert!(
            has_key(&rt, "settings-avatar-motion"),
            "avatar motion switch stays"
        );
        assert!(has_key(&rt, "settings-appearance"), "appearance card stays");
    }

    #[test]
    fn shortcuts_section_lists_palette_shortcuts() {
        // AppState is not Clone, so the palette-side pins below run on
        // their own fresh state instead of sharing this one.
        let mut s = AppState::new();
        s.settings_section = SettingsSection::Shortcuts;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "settings-shortcuts"), "shortcuts card renders");
        assert!(
            has_key(&rt, "settings-shortcut-0"),
            "first shortcut row renders"
        );

        // Source pin: every token of the palette informational hint is
        // covered by a settings row (the Alt compound expands to two).
        let s = AppState::new();
        let items = s.palette_items();
        let hint = &items[s.palette_shortcuts_index()].hint;
        let rows = shortcut_rows(&s);
        let chords: Vec<&str> = rows.iter().map(|(chord, _)| *chord).collect();
        for token in hint.split(" · ") {
            if token == "Alt+Yukarı/Aşağı" {
                assert!(
                    chords.contains(&"Alt+Yukarı"),
                    "Alt+Yukarı row for token {token}"
                );
                assert!(
                    chords.contains(&"Alt+Aşağı"),
                    "Alt+Aşağı row for token {token}"
                );
            } else {
                assert!(chords.contains(&token), "row for palette token {token}");
            }
        }

        // A stale palette filter hides the informational row from
        // palette_items(); the static mirror must still list everything.
        let mut filtered = s;
        filtered.palette_query = "zzz-no-match-xyz".to_string();
        assert_eq!(shortcut_rows(&filtered).len(), SHORTCUT_ROWS_FALLBACK.len());
    }

    #[test]
    fn open_providers_section_kicks_catalog_load() {
        let mut s = AppState::new();
        // A stale error from a previous failed load: entering the pane
        // must clear it (ensure_providers_loaded, state/catalog.rs).
        s.providers_error = Some("x".to_string());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        s.open_settings_section(SettingsSection::Providers);
        assert_eq!(s.settings_section, SettingsSection::Providers);
        assert!(
            s.providers_loading,
            "opening Sağlayıcılar starts the catalog load"
        );
        assert!(
            s.providers_error.is_none(),
            "kick clears the old error"
        );
        match rx.try_recv().expect("entering Sağlayıcılar queues the load") {
            UiCommand::LoadProviders => {}
            _ => panic!("expected LoadProviders"),
        }
        // A second entry while the load is in flight is a no-op: the
        // loaded/loading guard queues nothing twice.
        s.open_settings_section(SettingsSection::Providers);
        assert!(
            rx.try_recv().is_err(),
            "an in-flight load is not queued twice"
        );
    }

    #[test]
    fn providers_refresh_button_requeues_catalog_load() {
        let mut s = AppState::new();
        s.tab = RailTab::Settings;
        s.settings_section = SettingsSection::Providers;
        s.providers = vec![demo_provider_entry()];
        s.providers_loaded = true;
        s.providers_error = Some("x".to_string());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            has_key(&rt, "settings-providers-refresh"),
            "header refresh button renders"
        );
        let refresh = centre(&find(&rt, "settings-providers-refresh"));
        click(&mut rt, refresh);
        // refresh_providers (state/catalog.rs): flips loading, clears
        // the stale error and queues exactly one LoadProviders.
        assert!(
            rt.state.providers_loading,
            "Yenile starts a reload"
        );
        assert!(
            rt.state.providers_error.is_none(),
            "Yenile clears the old error"
        );
        match rx.try_recv().expect("Yenile queues the reload") {
            UiCommand::LoadProviders => {}
            _ => panic!("expected LoadProviders"),
        }
        // While that reload is in flight the button is disabled (and
        // refresh_providers guards anyway): a second press queues
        // nothing new.
        let refresh = centre(&find(&rt, "settings-providers-refresh"));
        click(&mut rt, refresh);
        assert!(
            rx.try_recv().is_err(),
            "Yenile press during a load queues nothing"
        );
        assert!(
            rt.state.providers_loading,
            "still loading after the disabled press"
        );
    }

    #[test]
    fn providers_pane_narrow_detail_stays_in_window() {
        let mut s = AppState::new();
        s.tab = RailTab::Settings;
        s.settings_section = SettingsSection::Providers;
        s.providers_loaded = true;
        s.providers = vec![demo_provider_entry()];
        let mut rt = Runtime::new(s, settings_view, (412.0, 800.0), Env::new(true, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            has_key(&rt, "providers-detail-wrap"),
            "narrow pane renders the provider detail"
        );
        let detail = find(&rt, "providers-detail-wrap");
        assert!(
            detail.rect[0] >= 0.0
                && detail.rect[1] >= 0.0
                && detail.rect[0] + detail.rect[2] <= 412.0
                && detail.rect[1] + detail.rect[3] <= 800.0,
            "detail rect stays inside the 412x800 window: {:?}",
            detail.rect
        );
        assert!(
            detail.rect[2] >= 240.0,
            "detail keeps a usable width at 412pt (rail stacked above): {:?}",
            detail.rect
        );
    }

    fn has_text_containing(rt: &Runtime<AppState>, needle: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(needle)))
    }

    /// Nav row for a section label, whatever ASCII key the section uses.
    fn nav_item_for(rt: &Runtime<AppState>, label: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| {
                e.role == "button"
                    && e.label.as_deref() == Some(label)
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("settings-nav-"))
            })
            .unwrap_or_else(|| panic!("no nav item for {label}"))
    }

    #[test]
    fn nav_bot_and_bilgisayar_open_their_panes() {
        let mut s = AppState::new();
        s.load_demo();
        s.tab = RailTab::Settings;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 1600.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let bot_nav = centre(&nav_item_for(&rt, "Bot"));
        click(&mut rt, bot_nav);
        assert_eq!(rt.state.settings_section, SettingsSection::Bot);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            has_key(&rt, "settings-bot-pane"),
            "Bot pane renders after nav press"
        );
        assert!(
            has_key(&rt, "bot-provider"),
            "Bot pane mounts the provider section"
        );
        assert!(
            !has_key(&rt, "settings-bot-empty"),
            "a selected bot hides the empty note"
        );

        let computer_nav = centre(&nav_item_for(&rt, "Bilgisayar"));
        click(&mut rt, computer_nav);
        assert_eq!(rt.state.settings_section, SettingsSection::Computer);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            has_key(&rt, "settings-computer-pane"),
            "Bilgisayar pane renders after nav press"
        );
        assert!(
            has_key(&rt, "bot-computer"),
            "Bilgisayar pane mounts the computer section"
        );
        assert!(!has_key(&rt, "settings-bot-pane"), "previous pane leaves");
    }

    #[test]
    fn bot_pane_mounts_provider_and_advanced_for_the_selected_bot() {
        let mut s = AppState::new();
        s.load_demo();
        s.tab = RailTab::Settings;
        s.settings_section = SettingsSection::Bot;
        s.bot_edit.provider_open = true;
        s.bot_edit.advanced_open = true;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 1600.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "settings-bot-pane"), "Bot pane card renders");
        assert!(
            has_key(&rt, "settings-bot-body"),
            "pane body stacks the embedded sections"
        );
        assert!(
            has_key(&rt, "bot-provider"),
            "Sağlayıcı section mounts in Ayarlar > Bot"
        );
        assert!(
            has_key(&rt, "bot-provider-picker"),
            "an open provider expander shows the picker"
        );
        assert!(
            has_key(&rt, "bot-advanced"),
            "Gelişmiş section mounts in Ayarlar > Bot"
        );
        assert!(
            has_key(&rt, "bot-delegation"),
            "Gelişmiş body keeps the delegation stepper"
        );
        assert!(
            !has_key(&rt, "bot-computer"),
            "Bilgisayar settings stay in their own pane"
        );
        assert!(
            has_text_containing(&rt, "Araştırmacı"),
            "the pane header names the selected bot"
        );
    }

    #[test]
    fn bot_and_bilgisayar_panes_without_a_selected_bot_show_one_quiet_line() {
        let mut s = AppState::new();
        s.tab = RailTab::Settings;
        s.settings_section = SettingsSection::Bot;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "settings-bot-pane"), "Bot pane card renders");
        assert!(
            has_key(&rt, "settings-bot-empty"),
            "no selected bot shows the quiet note"
        );
        assert!(
            has_text_containing(&rt, "Önce bir bot seç."),
            "the quiet line says what to do"
        );
        assert!(!has_key(&rt, "bot-provider"), "no sections without a bot");
        assert!(!has_key(&rt, "bot-advanced"), "no sections without a bot");

        rt.update(|s: &mut AppState, _tx| {
            s.settings_section = SettingsSection::Computer;
        });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "settings-computer-pane"),
            "Bilgisayar pane card renders"
        );
        assert!(
            has_key(&rt, "settings-computer-empty"),
            "no selected bot shows the quiet note"
        );
        assert!(
            !has_key(&rt, "bot-computer"),
            "no computer section without a bot"
        );
    }

    #[test]
    fn computer_pane_mounts_computer_section_and_first_expand_opens_privacy_sheet() {
        let mut s = AppState::new();
        s.load_demo();
        s.tab = RailTab::Settings;
        s.settings_section = SettingsSection::Computer;
        s.bot_edit.computer_open = false;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "settings-computer-pane"),
            "Bilgisayar pane card renders"
        );
        assert!(
            has_key(&rt, "bot-computer-toggle"),
            "the computer section mounts inside the pane"
        );
        assert!(
            !has_key(&rt, "bot-provider"),
            "Bot sections stay out of the Bilgisayar pane"
        );
        assert!(
            !rt.state.privacy_sheet_open,
            "the privacy sheet waits for the first expand"
        );
        assert!(rt.state.privacy_ack_pending());
        assert!(
            has_text_containing(&rt, "Araştırmacı"),
            "the pane header names the selected bot"
        );

        let toggle = centre(&find(&rt, "bot-computer-toggle"));
        click(&mut rt, toggle);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.state.bot_edit.computer_open, "the press opens the section");
        assert!(
            rt.state.privacy_sheet_open,
            "first expand still shows the privacy sheet inside Settings"
        );
        assert!(
            !rt.state.privacy_ack_pending(),
            "opening the sheet records the shown-once ack"
        );
        assert!(
            has_key(&rt, "bot-computer-mode-field"),
            "the mode picker mounts once the section is open"
        );
        assert!(
            has_key(&rt, "settings-scroll"),
            "the Settings scroll stays the one scroll owner"
        );
    }

    #[test]
    fn open_bot_section_kicks_catalog_load() {
        let mut s = AppState::new();
        // A stale error from a previous failed load: entering the pane
        // must clear it (ensure_providers_loaded, state/catalog.rs).
        s.providers_error = Some("x".to_string());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        s.open_settings_section(SettingsSection::Bot);
        assert_eq!(s.settings_section, SettingsSection::Bot);
        assert!(
            s.providers_loading,
            "opening Bot starts the catalog load for the provider picker"
        );
        assert!(s.providers_error.is_none(), "kick clears the old error");
        match rx.try_recv().expect("entering Bot queues the load") {
            UiCommand::LoadProviders => {}
            _ => panic!("expected LoadProviders"),
        }
        s.open_settings_section(SettingsSection::Bot);
        assert!(
            rx.try_recv().is_err(),
            "an in-flight load is not queued twice"
        );
    }

    #[test]
    fn open_computer_section_requests_audit_load() {
        let mut s = AppState::new();
        s.load_demo();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        s.open_settings_section(SettingsSection::Computer);
        assert_eq!(s.settings_section, SettingsSection::Computer);
        assert!(
            s.computer_audit_loading,
            "opening Bilgisayar requests the selected bot's audit list"
        );
        match rx.try_recv().expect("entering Bilgisayar queues the audit load") {
            UiCommand::LoadComputerAudit { bot_id, .. } => assert_eq!(bot_id, "bot-1"),
            _ => panic!("expected LoadComputerAudit"),
        }
    }
}
