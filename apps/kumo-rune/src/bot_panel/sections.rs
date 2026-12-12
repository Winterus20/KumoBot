use super::*;

pub(super) fn system_prompt_section(s: &AppState, kit: &Kit, theme: &UiTheme, bot_id: &str) -> El {
    let field = "system_prompt";
    let key = edit_key(bot_id, field);
    let mut area = match s.form_edits.get(&key) {
        Some(edit) => {
            let k = key.clone();
            TextArea::new(edit).on_edit_opt(move |st: &mut AppState| st.form_edits.get_mut(&k))
        }
        None => TextArea::new(&TextEdit::new(s.bot_edit.system_prompt.clone())),
    };
    let change_key = key.clone();
    area = area
        .width(None)
        .rows(4)
        .auto_grow(4, 10)
        .label("Sistem promptu")
        .placeholder("Bu bot için sistem promptu…")
        .return_inserts_newline(true)
        .invalid(s.bot_edit.field_errors.contains_key(field))
        .on_change(move |st: &mut AppState, _tx: &mut rune::Tx| {
            let v = st
                .form_edits
                .get(&change_key)
                .map(|e| e.text.clone())
                .unwrap_or_default();
            st.bot_edit_text(field, v);
        })
        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| st.bot_edit_commit(field))
        .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| st.bot_edit_commit(field));
    let mut out = col()
        .key("bot-system-prompt")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Sistem promptu",
            "Botun kalıcı talimatı. Yazma durunca veya alandan çıkınca kaydedilir.",
            theme,
        ))
        .child(area.build(kit).key("bot-input-system_prompt"));
    if let Some(err) = error_line(s, field, theme) {
        out = out.child(err);
    }
    out
}

pub(super) fn plugins_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col()
        .key("bot-plugins")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Eklentiler",
            "Kurulu eklentiler bot başına açılıp kapatılır; değişiklik anında kaydedilir.",
            theme,
        ));
    if let Some(err) = error_line(s, "plugins", theme) {
        out = out.child(err);
    }
    if s.plugins.is_empty() {
        out = out.child(
            text(if s.plugins_loading {
                "Eklenti listesi yükleniyor…"
            } else {
                "Kurulu eklenti yok."
            })
            .font(ts::LABEL)
            .color(theme.text_secondary),
        );
    }
    for plugin in &s.plugins {
        let enabled = s.bot_edit.enabled_plugins.contains(&plugin.id);
        let pid = plugin.id.clone();
        out = out.child(switch_row(
            &format!("bot-plugin-{}", plugin.id),
            &plugin.name,
            &plugin.id,
            SwitchRowState {
                checked: enabled,
                disabled: false,
            },
            kit,
            theme,
            move |st: &mut AppState| {
                if enabled {
                    st.bot_edit.enabled_plugins.retain(|p| p != &pid);
                } else if !st.bot_edit.enabled_plugins.contains(&pid) {
                    st.bot_edit.enabled_plugins.push(pid.clone());
                }
                st.bot_edit_commit("plugins");
            },
        ));
    }
    if s.plugins.is_empty() {
        out = out.child(
            Button::new("Yenile")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| st.refresh_plugins())
                .build(kit),
        );
    }
    out
}

pub(super) fn delegation_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let depth = s.bot_edit.max_delegation_depth;
    let mut out = col()
        .key("bot-delegation")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Delegasyon derinliği",
            "Bu bot alt botlara kaç seviye delege edebilir (0–8).",
            theme,
        ))
        .child(
            row()
                .key("bot-delegation-stepper")
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    Button::new("−")
                        .variant(ButtonVariant::Ghost)
                        .disabled(depth == 0)
                        .on_press(|st: &mut AppState| {
                            let next = st.bot_edit.max_delegation_depth.saturating_sub(1).min(8);
                            st.bot_edit.max_delegation_depth = next;
                            st.bot_edit_commit("delegation");
                        })
                        .build(kit),
                )
                .child(
                    el().key("bot-delegation-value")
                        .grow(1.0)
                        .center()
                        .child(text(format!("{depth}")).font(ts::TITLE).color(theme.text)),
                )
                .child(
                    Button::new("+")
                        .variant(ButtonVariant::Ghost)
                        .disabled(depth >= 8)
                        .on_press(|st: &mut AppState| {
                            let next = (st.bot_edit.max_delegation_depth + 1).min(8);
                            st.bot_edit.max_delegation_depth = next;
                            st.bot_edit_commit("delegation");
                        })
                        .build(kit),
                ),
        );
    if let Some(err) = error_line(s, "delegation", theme) {
        out = out.child(err);
    }
    out
}

pub(super) fn appearance_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    col()
        .key("bot-appearance")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Görünüm",
            "Avatar, renk ve fotoğraf; seçimler anında kaydedilir.",
            theme,
        ))
        .child(gorunum_editoru::render_section(s, kit, theme))
}

pub(super) fn danger_section(s: &AppState, kit: &Kit, theme: &UiTheme, profile: &BotProfile) -> El {
    let mut out = col()
        .key("bot-danger")
        .w_full()
        .gap(10.0)
        .child(text("Tehlikeli bölge").font(ts::TITLE).color(theme.danger))
        .child(
            text("Bu bölüm geri alınamaz işlemler içerir; onay adımları sizi durdurur.")
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        );
    if let Some(err) = error_line(s, "delete", theme) {
        out = out.child(err);
    }
    let inflight = s.bot_delete_inflight;
    if profile.is_primary {
        // The server refuses primary deletion (409); keep the affordance
        // visible but disabled with its reason, instead of hiding it.
        out = out
            .child(
                text("Birincil bot silinemez.")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            )
            .child(
                Button::new(if inflight { "Siliniyor…" } else { "Sil botu" })
                    .variant(ButtonVariant::Danger)
                    .disabled(true)
                    .build(kit),
            );
        return out;
    }
    if !s.bot_edit.delete_confirm {
        out = out.child(
            Button::new(if inflight { "Siliniyor…" } else { "Sil botu" })
                .variant(ButtonVariant::Danger)
                .disabled(inflight)
                .on_press(|st: &mut AppState| {
                    st.bot_edit.delete_confirm = true;
                    st.bot_edit.delete_complete = false;
                })
                .build(kit),
        );
        return out;
    }
    // Two-step confirm. The explanation follows the armed mode:
    // arşiv (default) keeps history archived; Tamamen sil arms the
    // complete mode first (delete_complete), a second press fires it.
    let complete_armed = s.bot_edit.delete_complete;
    out = out.child(
        text(if complete_armed {
            "Bu bot ve geçmişi kalıcı silinecek."
        } else {
            "Bu botun geçmişi arşivlenecek."
        })
        .font(ts::LABEL)
        .color(theme.danger)
        .wrap(),
    );
    let complete_btn = if complete_armed {
        Button::new("Tamamen sil")
            .variant(ButtonVariant::Danger)
            .disabled(inflight)
            .on_press(|st: &mut AppState| {
                st.bot_edit.delete_confirm = false;
                st.bot_edit.delete_complete = false;
                st.request_bot_delete(BotDeleteMode::Complete);
            })
            .build(kit)
    } else {
        Button::new("Tamamen sil")
            .variant(ButtonVariant::Danger)
            .disabled(inflight)
            .on_press(|st: &mut AppState| {
                st.bot_edit.delete_complete = true;
            })
            .build(kit)
    };
    out.child(
        row()
            .key("bot-delete-confirm")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                Button::new("Arşivleyerek sil")
                    .variant(ButtonVariant::Submit)
                    .disabled(inflight)
                    .on_press(|st: &mut AppState| {
                        st.bot_edit.delete_confirm = false;
                        st.bot_edit.delete_complete = false;
                        st.request_bot_delete(BotDeleteMode::Archive);
                    })
                    .build(kit),
            )
            .child(complete_btn)
            .child(
                Button::new("Vazgeç")
                    .variant(ButtonVariant::Ghost)
                    .disabled(inflight)
                    .on_press(|st: &mut AppState| {
                        st.bot_edit.delete_confirm = false;
                        st.bot_edit.delete_complete = false;
                    })
                    .build(kit),
            ),
    )
}
