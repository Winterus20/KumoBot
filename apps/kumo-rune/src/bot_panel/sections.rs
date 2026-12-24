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
        .placeholder("")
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
        .child(section_header("Sistem promptu", None, theme))
        .child(area.build(kit).key("bot-input-system_prompt"));
    if let Some(err) = error_line(s, field, theme) {
        out = out.child(err);
    }
    out
}

/// Header summary of the **closed** Eklentiler expander: how many of the
/// loaded plugins this bot has on, or "yok" while the list is empty. While
/// the expander is open the body states that fact once, so the header
/// drops its summary (COPY R2: one fact, one place).
fn plugins_summary(s: &AppState) -> String {
    if s.plugins.is_empty() {
        return "yok".to_string();
    }
    let active = s
        .plugins
        .iter()
        .filter(|p| s.bot_edit.enabled_plugins.contains(&p.id))
        .count();
    format!("{active} aktif")
}

pub(super) fn plugins_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let open = s.bot_edit.plugins_open;
    let mut out = col()
        .key("bot-plugins")
        .w_full()
        .gap(12.0)
        .child(expander_header(
            "bot-plugins-toggle",
            "Eklentiler",
            (!open).then(|| plugins_summary(s)),
            open,
            theme,
            |st: &mut AppState| {
                st.bot_edit.plugins_open = !st.bot_edit.plugins_open;
            },
        ));
    if let Some(err) = error_line(s, "plugins", theme) {
        out = out.child(err);
    }
    if !open {
        return out;
    }
    if s.plugins.is_empty() {
        out = out.child(
            text(if s.plugins_loading {
                "Yükleniyor…"
            } else {
                "Eklenti yok."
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
        .child(section_header("Delegasyon derinliği", None, theme))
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

pub(super) fn danger_section(s: &AppState, kit: &Kit, theme: &UiTheme, profile: &BotProfile) -> El {
    let mut out = col().key("bot-danger").w_full().gap(10.0);
    if let Some(err) = error_line(s, "delete", theme) {
        out = out.child(err);
    }
    let inflight = s.bot_delete_inflight;
    let delete_label = if inflight { "Siliniyor…" } else { "Botu sil" };
    if profile.is_primary {
        // The server refuses primary deletion (409); the row stays
        // visible but passive, with its reason on the same single line.
        return out.child(
            row()
                .key("bot-danger-row")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new(delete_label)
                        .variant(ButtonVariant::Danger)
                        .disabled(true)
                        .build(kit)
                        .key("bot-delete-button"),
                )
                .child(
                    text("Birincil bot silinemez.")
                        .key("bot-delete-primary-note")
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .truncate(),
                ),
        );
    }
    if !s.bot_edit.delete_confirm {
        return out.child(
            row()
                .key("bot-danger-row")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new(delete_label)
                        .variant(ButtonVariant::Danger)
                        .disabled(inflight)
                        .on_press(|st: &mut AppState| {
                            st.bot_edit.delete_confirm = true;
                            st.bot_edit.delete_complete = false;
                        })
                        .build(kit)
                        .key("bot-delete-button"),
                ),
        );
    }
    // Inline two-stage confirm. The one-sentence scope follows the armed
    // mode and the delete handler behind it
    // (kumo-server handlers::bots::delete_bot -> kumo-bots manager ->
    // kumo-store): Archive only stamps the bot deleted and archives its
    // messages, so the history stays; Complete deletes the bot row, all
    // of its messages and its memories, and the handler removes the
    // attachment files with it. "Evet, sil" fires the armed mode;
    // "Tamamen sil" (only before it is armed) arms Complete, exactly as
    // the old two-press Tamamen sil did.
    let complete_armed = s.bot_edit.delete_complete;
    let scope = if complete_armed {
        "Bu bot geçmişi, anıları ve ekleriyle kalıcı olarak silinir."
    } else {
        "Bu bot arşivlenir; geçmişi korunur."
    };
    let mut buttons = row()
        .key("bot-delete-confirm")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            Button::new("Vazgeç")
                .variant(ButtonVariant::Ghost)
                .disabled(inflight)
                .on_press(|st: &mut AppState| {
                    st.bot_edit.delete_confirm = false;
                    st.bot_edit.delete_complete = false;
                })
                .build(kit)
                .key("bot-delete-cancel"),
        )
        .child(
            Button::new("Evet, sil")
                .variant(ButtonVariant::Danger)
                .disabled(inflight)
                .on_press(move |st: &mut AppState| {
                    let mode = if complete_armed {
                        BotDeleteMode::Complete
                    } else {
                        BotDeleteMode::Archive
                    };
                    st.bot_edit.delete_confirm = false;
                    st.bot_edit.delete_complete = false;
                    st.request_bot_delete(mode);
                })
                .build(kit)
                .key("bot-delete-yes"),
        );
    if !complete_armed {
        buttons = buttons.child(
            Button::new("Tamamen sil")
                .variant(ButtonVariant::Ghost)
                .disabled(inflight)
                .on_press(|st: &mut AppState| {
                    st.bot_edit.delete_complete = true;
                })
                .build(kit)
                .key("bot-delete-complete-arm"),
        );
    }
    out.child(
        col()
            .key("bot-delete-confirm-card")
            .w_full()
            .gap(10.0)
            .px(12.0)
            .py(10.0)
            .radius(radius::CARD)
            .fill(theme.card)
            .border(1.0, theme.danger)
            .child(
                text(scope)
                    .key("bot-delete-scope")
                    .font(ts::LABEL)
                    .color(theme.danger)
                    .wrap(),
            )
            .child(buttons),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Runtime};

    use crate::state::UiCommand;

    fn bot_panel_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        crate::bot_panel::render(s, &kit, &theme)
    }

    fn panel_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        s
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

    #[test]
    fn plugins_summary_counts_enabled_or_says_yok() {
        let mut s = panel_state();
        assert_eq!(plugins_summary(&s), "0 aktif", "demo bot has none on");
        s.bot_edit
            .enabled_plugins
            .push("sample-status-panel".to_string());
        assert_eq!(plugins_summary(&s), "1 aktif");
        s.plugins.clear();
        assert_eq!(plugins_summary(&s), "yok", "an empty list reads yok");
    }

    fn provider_only_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        let bot_id = s.selected_bot.clone().unwrap_or_default();
        col()
            .w_full()
            .child(crate::bot_panel::provider_section(s, &kit, &theme, &bot_id))
    }

    #[test]
    fn slim_bot_tab_keeps_profile_prompt_plugins_and_delete_only() {
        // Stale open flags from a previous session do not resurrect the
        // moved sections: the Bot tab renders only its own four blocks.
        let mut s = panel_state();
        s.bot_edit.provider_open = true;
        s.bot_edit.advanced_open = true;
        s.bot_edit.computer_open = true;
        let mut rt = Runtime::new(s, bot_panel_view, (1280.0, 1600.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        for key in [
            "bot-profile",
            "bot-input-name",
            "bot-role-row",
            "bot-primary",
            "bot-system-prompt",
            "bot-plugins",
            "bot-danger-row",
        ] {
            assert!(has_key(&rt, key), "kept control {key} stays in the Bot tab");
        }
        // Moved to Settings: Sağlayıcı and Gelişmiş (Ayarlar > Bot),
        // Bilgisayar (Ayarlar > Bilgisayar).
        for key in [
            "bot-provider",
            "bot-provider-toggle",
            "bot-provider-picker",
            "bot-advanced",
            "bot-advanced-toggle",
            "bot-delegation",
            "bot-computer",
            "bot-computer-toggle",
            "bot-computer-mode-field",
        ] {
            assert!(!has_key(&rt, key), "{key} belongs to Settings now");
        }
        // Görünüm is no longer a bot-form section at all.
        assert!(!has_key(&rt, "bot-appearance"));
        assert!(!has_key(&rt, "appearance-section"));
        // The primary bot's danger row is passive with its reason inline.
        assert_eq!(
            find(&rt, "bot-delete-primary-note").text.as_deref(),
            Some("Birincil bot silinemez.")
        );
    }

    #[test]
    fn plugins_expander_keeps_its_summary_and_opens_on_press() {
        let mut rt = Runtime::new(
            panel_state(),
            bot_panel_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        // The summary stays glanceable while the body is closed.
        assert_eq!(
            find(&rt, "bot-plugins-toggle-summary").text.as_deref(),
            Some("0 aktif")
        );
        let toggle = centre(&find(&rt, "bot-plugins-toggle"));
        click(&mut rt, toggle);
        assert!(rt.state.bot_edit.plugins_open, "the press opens Eklentiler");
    }

    #[test]
    fn provider_section_mounts_on_its_own_for_the_settings_pane() {
        // Ayarlar > Bot embeds this exact section: closed by default, the
        // summary stays on the header and opening shows the picker.
        let mut s = panel_state();
        s.bot_edit.provider_open = false;
        let mut rt = Runtime::new(s, provider_only_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "bot-provider-toggle-summary").text.as_deref(),
            Some("OpenAI · demo-model")
        );
        assert!(!has_key(&rt, "bot-provider-picker"), "provider body closed");

        rt.state.bot_edit.provider_open = true;
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "bot-provider-picker"),
            "open expander shows the picker"
        );
    }

    #[test]
    fn delete_confirm_card_fires_archive_and_complete_keeps_its_arm_press() {
        // Archive is the default second stage: "Evet, sil" fires it.
        let mut s = panel_state();
        s.select_bot("bot-2");
        s.bot_edit.delete_confirm = true;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        // Tall window: the click must land on the button, not below the
        // scroll viewport of the long form column.
        let mut rt = Runtime::new(s, bot_panel_view, (1280.0, 1600.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-delete-confirm-card"));
        assert_eq!(
            find(&rt, "bot-delete-scope").text.as_deref(),
            Some("Bu bot arşivlenir; geçmişi korunur.")
        );
        let yes = centre(&find(&rt, "bot-delete-yes"));
        click(&mut rt, yes);
        match rx.try_recv().expect("Evet, sil sends a delete command") {
            UiCommand::DeleteBot { bot_id, mode } => {
                assert_eq!(bot_id, "bot-2");
                assert_eq!(mode, BotDeleteMode::Archive);
            }
            _ => panic!("expected DeleteBot"),
        }
        assert!(rt.state.bot_delete_inflight);

        // Arming Complete first switches the scope sentence, and the same
        // "Evet, sil" press then fires the permanent delete.
        let mut s = panel_state();
        s.select_bot("bot-2");
        s.bot_edit.delete_confirm = true;
        s.bot_edit.delete_complete = true;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, bot_panel_view, (1280.0, 1600.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "bot-delete-scope").text.as_deref(),
            Some(
                "Bu bot geçmişi, anıları ve ekleriyle kalıcı olarak silinir."
            )
        );
        assert!(
            !has_key(&rt, "bot-delete-complete-arm"),
            "an armed complete delete offers no second arm"
        );
        let yes = centre(&find(&rt, "bot-delete-yes"));
        click(&mut rt, yes);
        match rx.try_recv().expect("armed Evet, sil sends a delete command") {
            UiCommand::DeleteBot { mode, .. } => {
                assert_eq!(mode, BotDeleteMode::Complete);
            }
            _ => panic!("expected DeleteBot"),
        }
    }
}
