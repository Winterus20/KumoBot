use super::*;

/// Vault delete-confirm dispatch. Kept outside the on_press closure so the
/// closure only borrows its capture and stays Fn (Button::on_press
/// requires Fn; moving the owned capture made it FnOnce, E0525). Cloning
/// happens here, per press (same pattern as sdui.rs dispatch_button_action).
fn confirm_vault_delete(st: &mut AppState, key_name: &str) {
    st.vault_delete_confirm = Some(key_name.to_string());
}

fn vault_delete_controls(entry: &VaultKeyEntry, s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    if s.vault_delete_confirm.as_deref() == Some(entry.key_name.as_str()) {
        let name = entry.key_name.clone();
        row()
            .key(format!("vault-delete-confirm-{}", entry.key_name))
            .gap(6.0)
            .center_y()
            .child(text("Silinsin mi?").font(ts::LABEL).color(theme.danger))
            .child(
                Button::new("Sil")
                    .variant(ButtonVariant::Danger)
                    .on_press(move |st: &mut AppState| {
                        st.send_command(UiCommand::DeleteVaultKey {
                            key_name: name.clone(),
                        });
                    })
                    .build(kit),
            )
            .child(
                Button::new("Vazgeç")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.vault_delete_confirm = None)
                    .build(kit),
            )
    } else {
        let name = entry.key_name.clone();
        Button::new("Sil")
            .variant(ButtonVariant::Ghost)
            .on_press(move |st: &mut AppState| confirm_vault_delete(st, &name))
            .build(kit)
    }
}

fn vault_row(entry: &VaultKeyEntry, s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut meta_parts: Vec<String> = Vec::new();
    if let Some(hint) = &entry.provider_hint {
        if !hint.is_empty() {
            meta_parts.push(hint.clone());
        }
    }
    if !entry.updated_at.is_empty() {
        meta_parts.push(entry.updated_at.clone());
    }
    let mut out = col()
        .key(format!("vault-{}", entry.key_name))
        .w_full()
        .gap(6.0)
        .padding(12.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("vault-head-{}", entry.key_name))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(entry.key_name.clone())
                                .font(ts::TITLE)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(
                            text(entry.masked_preview.clone())
                                .font(ts::MONO)
                                .color(theme.text_faint)
                                .truncate(),
                        ),
                )
                .child(vault_delete_controls(entry, s, kit, theme).shrink_by(0.0)),
        );
    if !meta_parts.is_empty() {
        out = out.child(
            text(meta_parts.join(" · "))
                .font(ts::MONO)
                .color(theme.text_faint)
                .wrap(),
        );
    }
    out
}

pub(super) fn vault_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let save_label = if s.vault_saving {
        "Kaydediliyor…"
    } else {
        "Kaydet"
    };
    let mut out = card("settings-vault", theme)
        .child(section_header_with_icon(
            &icons::APPROVALS,
            "Vault anahtarları",
            "Şifreli kasada saklanır; değer yalnızca ağ sınırında enjekte edilir.",
            theme,
        ))
        .child(card_divider("settings-vault-header-divider", theme))
        .child(
            col()
                .key("vault-name-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Anahtar adı", theme))
                .child(field_shell(
                    "vault-name-shell",
                    theme,
                    TextInput::new(&s.vault_name_edit)
                        .width(None)
                        .plain()
                        .placeholder("örn. openai-api-key")
                        .label("Anahtar adı")
                        .on_edit(|st: &mut AppState| &mut st.vault_name_edit)
                        .build(kit)
                        .key("vault-name-input"),
                )),
        )
        .child(
            col()
                .key("vault-secret-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Gizli değer", theme))
                .child(
                    row()
                        .key("vault-secret-row")
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            col().grow(1.0).min_w(0.0).child(field_shell(
                                "vault-secret-shell",
                                theme,
                                TextInput::new(&s.vault_secret_edit)
                                    .width(None)
                                    .plain()
                                    .placeholder("Gizli değer")
                                    .label("Gizli değer")
                                    .secure()
                                    .revealed(s.vault_secret_visible)
                                    // Focus only: the accessor hands Rune the same field the
                                    // constructor already borrows, so the masked value is
                                    // never read, logged or exposed here.
                                    .on_edit(|st: &mut AppState| &mut st.vault_secret_edit)
                                    .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                                        // The reload queues behind SetVaultKey in
                                        // the single worker loop, so the provider
                                        // catalog reads the post-save state and a
                                        // card needing this key flips to Hazır
                                        // without a manual refresh.
                                        st.save_vault_key();
                                        st.refresh_providers();
                                    })
                                    .build(kit)
                                    .key("vault-secret-input"),
                            )),
                        )
                        .child(
                            Button::new(if s.vault_secret_visible {
                                "Gizle"
                            } else {
                                "Göster"
                            })
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| {
                                st.vault_secret_visible = !st.vault_secret_visible;
                            })
                            .build(kit)
                            .shrink_by(0.0),
                        ),
                ),
        )
        .child(
            Button::new(save_label)
                .variant(ButtonVariant::Submit)
                .on_press(|st: &mut AppState| {
                    // Queued behind SetVaultKey in the worker loop: the
                    // catalog reload lands after the save, so provider
                    // cards pick up the new key immediately.
                    st.save_vault_key();
                    st.refresh_providers();
                })
                .build(kit),
        );
    if let Some(e) = &s.vault_error {
        out = out.child(text(e.clone()).font(ts::LABEL).color(theme.danger).wrap());
    }
    if let Some(note) = &s.vault_saved_note {
        out = out.child(
            text(note.clone())
                .font(ts::LABEL)
                .color(theme.success)
                .wrap(),
        );
    }
    out = out
        .child(card_divider("settings-vault-list-divider", theme))
        .child(
            row()
                .key("vault-list-header")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        text("Kayıtlı anahtarlar")
                            .font(ts::LABEL)
                            .color(theme.text_secondary),
                    ),
                )
                .child(
                    Button::new("Yenile")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| {
                            st.vault_loading = true;
                            st.send_command(UiCommand::LoadVaultKeys);
                        })
                        .build(kit)
                        .shrink_by(0.0),
                ),
        );
    if s.vault_loading && s.vault_keys.is_empty() {
        out = out.child(empty_note(
            "vault-loading-note",
            "Vault anahtarları yükleniyor…",
            theme,
        ));
    }
    if !s.vault_loading && s.vault_keys.is_empty() {
        out = out.child(empty_note(
            "vault-empty-note",
            "Henüz kayıtlı anahtar yok.",
            theme,
        ));
    }
    // Name search over the saved list (key name + provider hint, the
    // only meta the server sends — there is no bot-usage field).
    out = out.child(
        col()
            .key("vault-search-field")
            .w_full()
            .gap(6.0)
            .child(field_label("Kayıtlı anahtarlarda ara", theme))
            .child(field_shell(
                "vault-search-shell",
                theme,
                TextInput::new(&s.vault_query_edit)
                    .width(None)
                    .plain()
                    .leading_icon(&icons::MAGNIFYING_GLASS)
                    .placeholder("Anahtar ara…")
                    .label("Anahtar ara")
                    .on_edit(|st: &mut AppState| &mut st.vault_query_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.vault_query = st.vault_query_edit.text.clone();
                    })
                    .build(kit)
                    .key("vault-search-input"),
            )),
    );
    let query = fold_tr(s.vault_query.trim());
    let mut visible = 0usize;
    for entry in &s.vault_keys {
        let matches = query.is_empty()
            || fold_tr(&entry.key_name).contains(&query)
            || entry
                .provider_hint
                .as_deref()
                .is_some_and(|hint| fold_tr(hint).contains(&query));
        if matches {
            visible += 1;
            out = out.child(vault_row(entry, s, kit, theme));
        }
    }
    if !query.is_empty() && !s.vault_keys.is_empty() && visible == 0 {
        out = out.child(empty_note(
            "vault-search-empty",
            "Aramayla eşleşen anahtar yok.",
            theme,
        ));
    }
    out
}
