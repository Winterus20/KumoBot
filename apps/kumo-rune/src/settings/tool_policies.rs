use super::*;

use crate::state::tool_policy_key;
use kumo_proto::ToolPolicyDto;

/// Stored scope tier as the settings row spells it. The store keeps the
/// legacy `"session"` value for chat-scoped grants; unknown values are
/// shown verbatim instead of being prettified into a lie.
fn scope_label(scope: &str) -> String {
    match scope {
        "always" => "Her zaman".to_string(),
        "session" => "Bu sohbet".to_string(),
        other => other.to_string(),
    }
}

/// Date part of the stored RFC3339 stamp (the list only needs the day:
/// every grant below the header was created once, at decision time).
fn granted_day(created_at: &str) -> String {
    created_at
        .split('T')
        .next()
        .unwrap_or(created_at)
        .to_string()
}

/// What a stored pattern shows: the optional working-directory line plus the
/// visible command/path line.
///
/// `shell_exec` grants persist `<cwd>\0<command>` (the separator is a wire
/// detail of kumo-security's shell policy identity, see
/// `SHELL_POLICY_SEPARATOR`). It is never a glyph: the display splits it, so
/// the cwd renders as its own secondary line and the command stands alone.
/// The raw pattern still travels with the revoke command — the grant's
/// identity must not change when its presentation does.
fn pattern_display(pattern: Option<&str>) -> (Option<String>, String) {
    let Some(p) = pattern.filter(|p| !p.is_empty()) else {
        // A NULL pattern grants every candidate for the tool: say so
        // instead of rendering an empty cell.
        return (None, "desen yok · tüm çağrılar".to_string());
    };
    match p.split_once('\u{0}') {
        // An empty cwd token is the workspace root (and the pre-v20 shape):
        // the command alone is the whole visible identity.
        Some(("", command)) => (None, command.to_string()),
        Some((cwd, command)) => (Some(cwd.to_string()), command.to_string()),
        None => (None, p.to_string()),
    }
}

/// The pattern cell: the pinned working directory (when the grant carries
/// one) above the command/path it matches. Both lines are separator-free.
fn pattern_block(idx: usize, cwd: Option<String>, pattern: String, theme: &UiTheme) -> El {
    let mut block = col()
        .key(format!("tool-policy-pattern-{idx}"))
        .min_w(0.0)
        .gap(1.0);
    if let Some(cwd) = cwd {
        block = block.child(
            text(format!("«{cwd}»"))
                .key(format!("tool-policy-cwd-{idx}"))
                .font(ts::MICRO)
                .color(theme.text_faint)
                .truncate(),
        );
    }
    block.child(
        text(pattern)
            .key(format!("tool-policy-command-{idx}"))
            .font(ts::MONO)
            .color(theme.text_secondary)
            .truncate(),
    )
}

fn policy_row(idx: usize, policy: &ToolPolicyDto, s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let key = tool_policy_key(&policy.tool, policy.pattern.as_deref());
    let busy = s.tool_policies_revoking.as_deref() == Some(key.as_str());
    let tool = policy.tool.clone();
    let pattern = policy.pattern.clone();
    let scope = scope_label(&policy.scope);
    let day = granted_day(&policy.created_at);
    let (cwd, pattern_text) = pattern_display(policy.pattern.as_deref());
    let scope_badge = el()
        .h(20.0)
        .px(8.0)
        .radius(radius::SHEET)
        .fill(if policy.scope == "always" {
            with_alpha(theme.accent, 0.14)
        } else {
            theme.card
        })
        .border(
            1.0,
            if policy.scope == "always" {
                with_alpha(theme.accent, 0.30)
            } else {
                theme.border
            },
        )
        .center()
        .shrink_by(0.0)
        .child(text(scope).font(ts::CAPTION).color(theme.text_secondary));
    col()
        .key(format!("tool-policy-{idx}"))
        .w_full()
        .gap(6.0)
        .padding(12.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("tool-policy-head-{idx}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(policy.tool.clone())
                                .font(ts::TITLE)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(pattern_block(idx, cwd, pattern_text, theme)),
                )
                .child(
                    Button::new(if busy {
                        "Geri alınıyor…"
                    } else {
                        "Geri al"
                    })
                    .variant(ButtonVariant::Ghost)
                    .disabled(busy)
                    .on_press(move |st: &mut AppState| {
                        st.revoke_tool_policy(&tool, pattern.as_deref());
                    })
                    .build(kit)
                    .key(format!("tool-policy-revoke-{idx}"))
                    .shrink_by(0.0),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(scope_badge)
                .child(text(day).font(ts::MONO).color(theme.text_faint).truncate()),
        )
}

/// Settings > İzinler: the selected bot's durable `allow always` grants,
/// each revocable in place (no modal — DESIGN §6: a decision never locks
/// the column). Revoking one makes the next identical tool call prompt
/// again through the normal approval card.
pub(super) fn tool_policies_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let bot_label = s
        .selected_bot_profile()
        .map(|b| b.name.clone())
        .or_else(|| s.selected_bot.clone());
    let mut out = card("settings-tool-policies", theme)
        .child(section_header_with_icon(
            &icons::APPROVALS,
            "İzinler",
            "Onay kartındaki \"Her zaman izin ver\" ile kaydedilen kalıcı izinler. Geri alınan izin bir sonraki çağrıda yeniden sorulur.",
            theme,
        ))
        .child(card_divider("settings-tool-policies-divider", theme));
    out = out.child(
        row()
            .key("tool-policies-list-header")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Kalıcı izinler")
                            .font(ts::LABEL)
                            .color(theme.text_secondary),
                    )
                    .child(
                        text(match &bot_label {
                            Some(name) => format!("Bot: {}", name),
                            None => "Bot seçili değil".to_string(),
                        })
                        .font(ts::CAPTION)
                        .color(theme.text_faint)
                        .truncate(),
                    ),
            )
            .child(
                Button::new("Yenile")
                    .variant(ButtonVariant::Ghost)
                    .disabled(s.selected_bot.is_none())
                    .on_press(|st: &mut AppState| st.request_tool_policies_load(true))
                    .build(kit)
                    .key("tool-policies-reload")
                    .shrink_by(0.0),
            ),
    );
    if let Some(e) = &s.tool_policies_error {
        out = out.child(
            text(e.clone())
                .key("tool-policies-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if let Some(note) = &s.tool_policies_note {
        out = out.child(
            text(note.clone())
                .key("tool-policies-note")
                .font(ts::LABEL)
                .color(theme.success)
                .wrap(),
        );
    }
    if s.selected_bot.is_none() {
        out = out.child(empty_note(
            "tool-policies-no-bot",
            "İzinler bot bazında listelenir. Önce soldan bir bot seç.",
            theme,
        ));
    } else if s.tool_policies_loading && s.tool_policies.is_empty() {
        out = out.child(empty_note(
            "tool-policies-loading",
            "İzinler yükleniyor…",
            theme,
        ));
    } else if !s.tool_policies_loading && s.tool_policies.is_empty() {
        out = out.child(empty_note(
            "tool-policies-empty",
            "Bu bot için kalıcı izin yok. Onay kartında \"Her zaman izin ver\" seçilirse burada listelenir.",
            theme,
        ));
    } else {
        for (idx, policy) in s.tool_policies.iter().enumerate() {
            out = out.child(policy_row(idx, policy, s, kit, theme));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, ElementInfo, Env, Runtime};

    use crate::state::{AppState, ClientEvent, SettingsSection, UiCommand};
    use crate::theme::UiTheme;
    use kumo_proto::ToolPolicyDto;

    fn settings_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        let (win_w, _win_h) = cx.window_size();
        crate::settings::render(s, &kit, &theme, win_w < 600.0)
    }

    fn permissions_state() -> AppState {
        let mut s = AppState::new();
        s.settings_section = SettingsSection::Permissions;
        s.selected_bot = Some("bot_1".to_string());
        s.tool_policies_bot = Some("bot_1".to_string());
        s
    }

    fn policy(tool: &str, pattern: Option<&str>, scope: &str) -> ToolPolicyDto {
        ToolPolicyDto {
            tool: tool.to_string(),
            pattern: pattern.map(str::to_string),
            scope: scope.to_string(),
            created_at: "2026-12-12T09:30:00+00:00".to_string(),
        }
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
    fn permissions_pane_lists_grants_with_revoke_buttons() {
        let mut s = permissions_state();
        s.tool_policies = vec![
            policy("shell_exec", Some("cargo test"), "always"),
            policy("fs_write", None, "session"),
        ];
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "settings-tool-policies"),
            "İzinler card renders"
        );
        assert!(has_key(&rt, "tool-policy-0"), "first grant row");
        assert!(has_key(&rt, "tool-policy-1"), "second grant row");
        for idx in 0..2 {
            assert!(
                has_key(&rt, &format!("tool-policy-revoke-{idx}")),
                "grant {idx} carries its own Geri al button"
            );
        }
        assert!(has_key(&rt, "tool-policies-reload"), "Yenile button");
        assert!(
            !has_key(&rt, "tool-policies-empty"),
            "a full list has no empty note"
        );
        assert!(
            !has_key(&rt, "tool-policies-loading"),
            "a settled list is not loading"
        );
    }

    #[test]
    fn permissions_pane_is_honest_about_loading_empty_error_and_no_bot() {
        let mut s = permissions_state();
        s.tool_policies_loading = true;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "tool-policies-loading"),
            "loading note before rows land"
        );

        let s = permissions_state();
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "tool-policies-empty"),
            "empty state when the bot has no grants"
        );

        let mut s = permissions_state();
        s.tool_policies_error = Some("İzinler alınamadı: ağ hatası".to_string());
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "tool-policies-error"),
            "error line stays visible"
        );

        let mut s = permissions_state();
        s.selected_bot = None;
        s.tool_policies_bot = None;
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "tool-policies-no-bot"),
            "no-bot note replaces the list"
        );
        assert!(
            !has_key(&rt, "tool-policies-empty"),
            "no-bot is not the empty list"
        );
    }

    #[test]
    fn revoke_button_sends_the_original_tool_and_pattern() {
        let mut s = permissions_state();
        s.tool_policies = vec![policy("shell_exec", Some("cargo test"), "always")];
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let revoke = centre(&find(&rt, "tool-policy-revoke-0"));
        click(&mut rt, revoke);
        let sent = rx.try_recv().expect("the revoke press sends a command");
        match sent {
            UiCommand::RevokeToolPolicy {
                bot_id,
                tool,
                pattern,
            } => {
                assert_eq!(bot_id, "bot_1");
                assert_eq!(tool, "shell_exec");
                assert_eq!(pattern.as_deref(), Some("cargo test"));
            }
            _ => panic!("expected RevokeToolPolicy"),
        }
        assert!(
            rt.state.tool_policies_revoking.is_some(),
            "the pressed row is marked in flight"
        );
    }

    #[test]
    fn shell_pattern_shows_cwd_and_command_without_the_nul_separator() {
        let mut s = permissions_state();
        s.tool_policies = vec![
            policy(
                "shell_exec",
                Some("apps/kumo-rune\u{0}cargo test"),
                "always",
            ),
            // The workspace root stores an empty cwd token.
            policy("shell_exec", Some("\u{0}cargo test"), "always"),
            policy("fs_write", None, "always"),
        ];
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, settings_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        // A cwd-pinned grant reads as two lines: «cwd» above the command.
        let cwd = find(&rt, "tool-policy-cwd-0").text.expect("cwd line");
        assert_eq!(cwd, "«apps/kumo-rune»");
        let command = find(&rt, "tool-policy-command-0")
            .text
            .expect("command line");
        assert_eq!(command, "cargo test");

        // The root cwd keeps the command alone (no empty cwd line).
        assert!(
            !has_key(&rt, "tool-policy-cwd-1"),
            "no cwd line at the root"
        );
        assert_eq!(
            find(&rt, "tool-policy-command-1").text.as_deref(),
            Some("cargo test")
        );
        // A NULL pattern keeps the historical note.
        assert_eq!(
            find(&rt, "tool-policy-command-2").text.as_deref(),
            Some("desen yok · tüm çağrılar")
        );

        // The separator never reaches a rendered glyph.
        for e in rt.elements() {
            if let Some(t) = e.text {
                assert!(!t.contains('\u{0}'), "raw separator leaked: {t:?}");
            }
        }

        // Geri al still sends the stored pattern verbatim.
        let revoke = centre(&find(&rt, "tool-policy-revoke-0"));
        click(&mut rt, revoke);
        match rx.try_recv().expect("the revoke press sends a command") {
            UiCommand::RevokeToolPolicy { tool, pattern, .. } => {
                assert_eq!(tool, "shell_exec");
                assert_eq!(
                    pattern.as_deref(),
                    Some("apps/kumo-rune\u{0}cargo test"),
                    "the identity stays raw while the view stays clean"
                );
            }
            _ => panic!("expected RevokeToolPolicy"),
        }
    }

    #[test]
    fn stale_bot_payloads_and_revoke_outcomes_apply_honestly() {
        let mut s = permissions_state();
        s.tool_policies = vec![policy("shell_exec", Some("cargo test"), "always")];

        // A stale response for another bot never replaces this bot's list.
        s.apply_client_event(ClientEvent::ToolPoliciesLoaded {
            bot_id: "bot_2".to_string(),
            result: Ok(vec![policy("fs_write", None, "always")]),
        });
        assert_eq!(s.tool_policies.len(), 1, "stale bot payload is dropped");
        assert_eq!(s.tool_policies[0].tool, "shell_exec");

        // The live response replaces the list and clears loading.
        s.tool_policies_loading = true;
        s.apply_client_event(ClientEvent::ToolPoliciesLoaded {
            bot_id: "bot_1".to_string(),
            result: Ok(vec![policy("fs_write", Some("src/main.rs"), "always")]),
        });
        assert!(!s.tool_policies_loading);
        assert_eq!(s.tool_policies.len(), 1);
        assert_eq!(s.tool_policies[0].tool, "fs_write");

        // A failed revoke reports the error; a successful one clears it.
        s.apply_client_event(ClientEvent::ToolPolicyRevoked(Err("ağ hatası".to_string())));
        assert_eq!(s.tool_policies_error.as_deref(), Some("ağ hatası"));
        s.apply_client_event(ClientEvent::ToolPolicyRevoked(Ok(1)));
        assert!(s.tool_policies_error.is_none());
        assert_eq!(s.tool_policies_note.as_deref(), Some("İzin geri alındı."));

        // An "already gone" answer is not dressed up as a fresh revoke.
        s.apply_client_event(ClientEvent::ToolPolicyRevoked(Ok(0)));
        assert_eq!(
            s.tool_policies_note.as_deref(),
            Some("İzin zaten kaldırılmıştı.")
        );

        s.apply_client_event(ClientEvent::ToolPoliciesLoaded {
            bot_id: "bot_1".to_string(),
            result: Err("liste alınamadı".to_string()),
        });
        assert_eq!(s.tool_policies_error.as_deref(), Some("liste alınamadı"));
    }

    #[test]
    fn entering_the_pane_requests_the_selected_bots_grants() {
        let mut s = AppState::new();
        s.selected_bot = Some("bot_1".to_string());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        s.open_settings_section(SettingsSection::Permissions);
        assert_eq!(s.settings_section, SettingsSection::Permissions);
        match rx.try_recv().expect("entering İzinler loads the list") {
            UiCommand::LoadToolPolicies { bot_id } => assert_eq!(bot_id, "bot_1"),
            _ => panic!("expected LoadToolPolicies"),
        }
        // A second entry for the same bot does not refetch the settled list.
        s.open_settings_section(SettingsSection::Permissions);
        assert!(rx.try_recv().is_err(), "a loaded list is left in place");

        // Switching bots while the pane is open refetches for the new bot.
        s.select_bot("bot_2");
        match rx
            .try_recv()
            .expect("bot switch refetches in the İzinler pane")
        {
            UiCommand::LoadToolPolicies { bot_id } => assert_eq!(bot_id, "bot_2"),
            _ => panic!("expected LoadToolPolicies for the new bot"),
        }
        // select_bot also queues its history reload right after the policy
        // load; consume it so the next assertion sees only the Yenile push.
        assert!(
            matches!(rx.try_recv(), Ok(UiCommand::LoadBotMessages { .. })),
            "select_bot queues its message reload after the policy load"
        );

        // Yenile forces a refetch even for the already-loaded bot.
        s.request_tool_policies_load(true);
        match rx.try_recv().expect("Yenile refetches") {
            UiCommand::LoadToolPolicies { bot_id } => assert_eq!(bot_id, "bot_2"),
            _ => panic!("expected LoadToolPolicies"),
        }
    }
}
