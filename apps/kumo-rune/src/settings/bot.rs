//! Settings > Bot and Settings > Bilgisayar: the two per-bot panes that
//! took over the Sağlayıcı, Gelişmiş and Bilgisayar sections the right
//! panel's Bot tab used to carry. Nothing is duplicated here: the panes
//! mount the same autosave sections (`crate::bot_panel::provider_section`,
//! `advanced_section`, `computer_section`) on the same `s.bot_edit` draft
//! and commit helpers, inside the shared Settings card language and the
//! one scroll owner (`settings_content`).

use super::*;

/// Settings > Bot: provider, model, connection and advanced fields (ACP,
/// delegation depth) for the selected bot.
pub(super) fn bot_pane(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let Some(profile) = s.selected_bot_profile() else {
        return card("settings-bot-pane", theme)
            .child(section_header_with_icon(
                &icons::CUBE,
                "Bot",
                "Seçili botun sağlayıcı ve gelişmiş ayarları.",
                theme,
            ))
            .child(card_divider("settings-bot-header-divider", theme))
            .child(empty_note("settings-bot-empty", "Önce bir bot seç.", theme));
    };
    let bot_id = profile.id.clone();
    let desc = format!("{} · Sağlayıcı, model ve gelişmiş alanlar", profile.name);
    card("settings-bot-pane", theme)
        .child(section_header_with_icon(
            &icons::CUBE,
            "Bot",
            &desc,
            theme,
        ))
        .child(card_divider("settings-bot-header-divider", theme))
        .child(
            col()
                .key("settings-bot-body")
                .w_full()
                .gap(12.0)
                .child(crate::bot_panel::provider_section(s, kit, theme, &bot_id))
                .child(row_divider("settings-bot-divider", theme))
                .child(crate::bot_panel::advanced_section(s, kit, theme, &bot_id)),
        )
}

/// Settings > Bilgisayar: computer-use mode, flight, permission level,
/// browser profile, CAPTCHA policy, the MCP allowlist and the audit list
/// for the selected bot. The embedded section keeps the first-expand
/// privacy sheet behavior.
pub(super) fn computer_pane(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let Some(profile) = s.selected_bot_profile() else {
        return card("settings-computer-pane", theme)
            .child(section_header_with_icon(
                &icons::MONITOR,
                "Bilgisayar kullanımı",
                "Seçili botun ekran, izin ve uçuş ayarları.",
                theme,
            ))
            .child(card_divider("settings-computer-header-divider", theme))
            .child(empty_note("settings-computer-empty", "Önce bir bot seç.", theme));
    };
    let desc = format!("{} · Ekran, izin ve uçuş ayarları", profile.name);
    card("settings-computer-pane", theme)
        .child(section_header_with_icon(
            &icons::MONITOR,
            "Bilgisayar kullanımı",
            &desc,
            theme,
        ))
        .child(card_divider("settings-computer-header-divider", theme))
        .child(crate::bot_panel::computer_section(s, kit, theme))
}
