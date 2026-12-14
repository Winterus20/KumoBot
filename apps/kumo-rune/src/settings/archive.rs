use super::*;

/// Archived-bot permanent-delete controls (vault_delete_controls pattern):
/// two-step inline confirm keyed by bot id in
/// AppState::archived_delete_confirm; the confirmed press goes through
/// request_archived_bot_delete (clears the confirm, sends the command).
fn archive_delete_controls(
    entry: &ArchivedBotSummary,
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
) -> El {
    if s.archived_delete_confirm.as_deref() == Some(entry.id.as_str()) {
        let id = entry.id.clone();
        row()
            .key(format!("archive-delete-confirm-{}", entry.id))
            .gap(6.0)
            .center_y()
            .child(
                text("Kalıcı silinsin mi?")
                    .font(ts::LABEL)
                    .color(theme.danger),
            )
            .child(
                Button::new("Kalıcı sil")
                    .variant(ButtonVariant::Danger)
                    .on_press(move |st: &mut AppState| {
                        st.request_archived_bot_delete(&id);
                    })
                    .build(kit),
            )
            .child(
                Button::new("Vazgeç")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.archived_delete_confirm = None)
                    .build(kit),
            )
    } else {
        let id = entry.id.clone();
        Button::new("Kalıcı sil")
            .variant(ButtonVariant::Ghost)
            .on_press(move |st: &mut AppState| {
                st.archived_delete_confirm = Some(id.clone());
            })
            .build(kit)
            .shrink_by(0.0)
    }
}

fn archive_row(entry: &ArchivedBotSummary, s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    col()
        .key(format!("archive-{}", entry.id))
        .w_full()
        .gap(6.0)
        .padding(12.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("archive-head-{}", entry.id))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(entry.name.clone())
                                .font(ts::TITLE)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{} · {} arşivlenmiş ileti",
                                entry.deleted_at, entry.archived_messages
                            ))
                            .font(ts::MONO)
                            .color(theme.text_faint)
                            .wrap(),
                        ),
                )
                .child(archive_delete_controls(entry, s, kit, theme).shrink_by(0.0)),
        )
}

/// Archive section (Settings tab): soft-deleted bots from
/// state.archived_bots (loaded once by ensure_settings_loaded), read-only
/// rows with a two-step permanent delete per row.
pub(super) fn archive_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = card("settings-archive", theme)
        .child(
            row()
                .key("archive-header-row")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(section_header_with_icon(
                            &icons::CHAT,
                            "Arşiv",
                            "Silinen botlar burada saklanır; kalıcı silme botu ve arşivlenmiş geçmişini siler.",
                            theme,
                        )),
                )
                .child(
                    Button::new("Yenile")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.refresh_archived_bots())
                        .build(kit)
                        .shrink_by(0.0),
                ),
        )
        .child(card_divider("settings-archive-divider", theme));
    if let Some(e) = &s.archived_error {
        out = out.child(text(e.clone()).font(ts::LABEL).color(theme.danger).wrap());
    }
    if s.archived_bots.is_empty() && s.archived_error.is_none() {
        out = out.child(empty_note("archive-empty-note", "Arşivde bot yok.", theme));
    }
    for entry in &s.archived_bots {
        out = out.child(archive_row(entry, s, kit, theme));
    }
    out
}
