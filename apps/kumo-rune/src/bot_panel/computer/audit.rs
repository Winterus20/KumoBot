//! Bilgisayar section > Denetim kaydı: the selected bot's newest durable
//! computer-action decisions. The list is evidence, so it is honest about
//! every state it can be in: loading, empty, failed, bounded by
//! [`COMPUTER_AUDIT_LIMIT`] (and it says when it is bounded). Every field
//! is the stored one — the list never re-derives a verdict.

use super::*;
use crate::{computer_audit, computer_labels, state::COMPUTER_AUDIT_LIMIT};
use kumo_client::ComputerAuditEntry;

use crate::theme::with_alpha;

/// The decision badge of one audit row: a tinted pill whose word says what
/// happened (colour alone never carries it — DESIGN §3/§10). A decision
/// token this build does not know keeps neutral ink and its raw word.
fn audit_decision_badge(entry: &ComputerAuditEntry, theme: &UiTheme) -> El {
    use computer_audit::AuditDecisionTone;

    let (ink, fill, border) = match computer_audit::decision_tone(&entry.decision) {
        Some(AuditDecisionTone::Passed) => (
            theme.accent,
            with_alpha(theme.accent, 0.14),
            with_alpha(theme.accent, 0.30),
        ),
        Some(AuditDecisionTone::Approved) => (
            theme.success,
            with_alpha(theme.success, 0.14),
            with_alpha(theme.success, 0.30),
        ),
        Some(AuditDecisionTone::Denied) => (
            theme.danger,
            with_alpha(theme.danger, 0.14),
            with_alpha(theme.danger, 0.30),
        ),
        Some(AuditDecisionTone::Interrupted) => (
            theme.warning,
            with_alpha(theme.warning, 0.14),
            with_alpha(theme.warning, 0.30),
        ),
        None => (theme.text_secondary, theme.card, theme.border),
    };
    el().h(20.0)
        .px(8.0)
        .radius(radius::SHEET)
        .fill(fill)
        .border(1.0, border)
        .center()
        .shrink_by(0.0)
        .child(
            text(computer_labels::audit_decision_label(&entry.decision))
                .font(ts::CAPTION)
                .color(ink),
        )
}

/// One stored decision: when and under which mode on the first line, the
/// tool and why it was allowed/asked on the second. Every field is the
/// stored one — the list never re-derives a verdict.
fn audit_row(idx: usize, entry: &ComputerAuditEntry, theme: &UiTheme) -> El {
    let text_parts = computer_audit::row_text(entry);
    col()
        .key(format!("bot-computer-audit-{idx}"))
        .w_full()
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("bot-computer-audit-head-{idx}"))
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text(text_parts.stamp)
                        .key(format!("bot-computer-audit-stamp-{idx}"))
                        .font(ts::MONO)
                        .color(theme.text_faint),
                )
                .child(
                    text(text_parts.mode)
                        .key(format!("bot-computer-audit-mode-{idx}"))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                )
                .child(audit_decision_badge(entry, theme)),
        )
        .child(
            col()
                .key(format!("bot-computer-audit-body-{idx}"))
                .w_full()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(text_parts.tool)
                        .key(format!("bot-computer-audit-tool-{idx}"))
                        .font(ts::MONO)
                        .color(theme.text)
                        .truncate(),
                )
                .child(
                    text(text_parts.why)
                        .key(format!("bot-computer-audit-why-{idx}"))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        )
}

pub(super) fn audit_block(s: &AppState, kit: &Kit, theme: &UiTheme) -> Vec<El> {
    let mut out = col()
        .key("bot-computer-audit")
        .w_full()
        .gap(6.0)
        .child(field_label(computer_labels::AUDIT_TITLE, theme))
        .child(note_line(
            "bot-computer-audit-scope",
            computer_labels::AUDIT_SCOPE_NOTE,
            theme,
        ));
    let mut head = row()
        .key("bot-computer-audit-head")
        .w_full()
        .gap(8.0)
        .center_y();
    if !s.computer_audit.is_empty() {
        head = head.child(
            col().grow(1.0).min_w(0.0).child(
                text(format!("Son {} karar", s.computer_audit.len()))
                    .key("bot-computer-audit-count")
                    .font(ts::CAPTION)
                    .color(theme.text_faint)
                    .truncate(),
            ),
        );
    } else {
        head = head.child(col().grow(1.0));
    }
    head = head.child(
        Button::new("Yenile")
            .variant(ButtonVariant::Ghost)
            .disabled(s.selected_bot.is_none())
            .on_press(|st: &mut AppState| st.request_computer_audit_load(true))
            .build(kit)
            .key("bot-computer-audit-reload")
            .shrink_by(0.0),
    );
    out = out.child(head);
    if let Some(err) = &s.computer_audit_error {
        out = out.child(
            text(err.clone())
                .key("bot-computer-audit-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if s.selected_bot.is_none() {
        out = out.child(note_line(
            "bot-computer-audit-no-bot",
            "Denetim kaydı bot bazındadır. Önce soldan bir bot seç.",
            theme,
        ));
    } else if s.computer_audit_loading && s.computer_audit.is_empty() {
        out = out.child(note_line(
            "bot-computer-audit-loading",
            computer_labels::AUDIT_LOADING_LINE,
            theme,
        ));
    } else if s.computer_audit.is_empty() {
        out = out.child(note_line(
            "bot-computer-audit-empty",
            computer_labels::AUDIT_EMPTY_LINE,
            theme,
        ));
    } else {
        for (idx, entry) in s.computer_audit.iter().enumerate() {
            out = out.child(audit_row(idx, entry, theme));
        }
        if s.computer_audit.len() >= COMPUTER_AUDIT_LIMIT as usize {
            out = out.child(note_line(
                "bot-computer-audit-limited",
                &computer_labels::AUDIT_LIMITED_LINE.replace(
                    "{count}",
                    &s.computer_audit.len().to_string(),
                ),
                theme,
            ));
        }
    }
    vec![out]
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;

    use crate::state::{ClientEvent, UiCommand};
    use rune::{Cx, Env, Runtime};

    /// The audit block alone at the top of the window: the Bilgisayar
    /// section is a long settings column, so an interaction test renders
    /// its own block instead of hit-testing a control that sits below the
    /// scroll viewport.
    fn audit_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = theme_for(s, cx);
        let kit = std::sync::Arc::new(theme.kit());
        let mut blocks = audit_block(s, &kit, &theme);
        col().w_full().child(blocks.remove(0))
    }

    fn audit_entry(
        id: &str,
        decision: &str,
        reason: &str,
        hard: Option<&str>,
    ) -> ComputerAuditEntry {
        ComputerAuditEntry {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            turn_id: "turn_1".to_string(),
            server_id: "browser-b1".to_string(),
            tool_name: "mcp__browser-b1__browser_click".to_string(),
            permission_level: "automatic".to_string(),
            decision: decision.to_string(),
            reason: reason.to_string(),
            risk: "low".to_string(),
            gate_kind: String::new(),
            hard_class: hard.map(str::to_string),
            profile_kind: "isolated".to_string(),
            created_at: "2026-12-13T14:05:09.123456+00:00".to_string(),
        }
    }

    #[test]
    fn audit_rows_render_time_mode_tool_decision_and_why() {
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        s.computer_audit = vec![
            audit_entry("aud_1", "asked_denied", "hard_class", Some("send")),
            audit_entry("aud_2", "auto_allow", "open_mode", None),
        ];
        s.computer_audit_bot = Some("bot-1".to_string());
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(has_key(&rt, "bot-computer-audit"), "the list block renders");
        assert!(has_key(&rt, "bot-computer-audit-0"), "first decision row");
        assert!(has_key(&rt, "bot-computer-audit-1"), "second decision row");
        assert!(
            !has_key(&rt, "bot-computer-audit-empty"),
            "a filled list has no empty note"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-stamp-0").text.as_deref(),
            Some("13.12 14:05"),
            "the stamp is the stored UTC stamp, read as day and time"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-mode-0").text.as_deref(),
            Some("Otomatik")
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-tool-0").text.as_deref(),
            Some("browser_click"),
            "the wire wrapper is not shown to the user"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-why-0").text.as_deref(),
            Some("Sert sınıf: gönder")
        );
        assert_eq!(
            computer_labels::audit_decision_label("asked_denied"),
            "Reddedildi"
        );
        assert_eq!(
            computer_audit::decision_tone("asked_denied"),
            Some(computer_audit::AuditDecisionTone::Denied),
            "a refused action wears the danger tone"
        );
        assert!(
            !has_key(&rt, "bot-computer-audit-limited"),
            "two rows are not a truncated list"
        );
    }

    #[test]
    fn audit_pane_is_honest_about_loading_empty_error_and_no_bot() {
        // Loading: the first answer has not landed yet.
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        s.computer_audit_loading = true;
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-loading"));
        assert!(!has_key(&rt, "bot-computer-audit-empty"));

        // Empty: the honest line points at what fills it.
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-empty"));
        assert_eq!(
            find(&rt, "bot-computer-audit-empty").text.as_deref(),
            Some(computer_labels::AUDIT_EMPTY_LINE)
        );

        // Error: the line stays visible, and the list keeps what it had.
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        s.computer_audit = vec![audit_entry("aud_1", "auto_allow", "open_mode", None)];
        s.computer_audit_bot = Some("bot-1".to_string());
        s.computer_audit_error = Some("liste alınamadı".to_string());
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-error"));
        assert!(has_key(&rt, "bot-computer-audit-0"), "the old rows stay");

        // No bot: the list explains why it is empty instead of faking a
        // history for a bot nobody selected. (The panel itself would show
        // the "select a bot" note instead of any section, so this renders
        // the block on its own.)
        let mut s = AppState::new();
        s.selected_bot = None;
        let mut rt = Runtime::new(s, audit_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-no-bot"));
        assert!(!has_key(&rt, "bot-computer-audit-empty"));
    }

    #[test]
    fn audit_list_says_when_it_is_bounded_and_its_reload_asks_the_contract_rows() {
        let mut s = panel_state();
        s.computer_audit = (0..COMPUTER_AUDIT_LIMIT)
            .map(|i| audit_entry(&format!("aud_{i}"), "auto_allow", "open_mode", None))
            .collect();
        s.computer_audit_bot = Some("bot-1".to_string());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, audit_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "bot-computer-audit-limited"),
            "a list at its budget says it was bounded"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-count").text.as_deref(),
            Some(format!("Son {COMPUTER_AUDIT_LIMIT} karar").as_str())
        );

        // Yenile goes through the one request seam, with the panel's
        // reading budget and the selected bot.
        let reload = centre(&find(&rt, "bot-computer-audit-reload"));
        click(&mut rt, reload);
        match rx.try_recv().expect("the reload press sends a command") {
            UiCommand::LoadComputerAudit { bot_id, limit } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(limit, COMPUTER_AUDIT_LIMIT);
            }
            _ => panic!("expected LoadComputerAudit"),
        }
        assert!(rt.state.computer_audit_loading, "the list is marked in flight");
    }

    #[test]
    fn a_landed_audit_answer_replaces_the_list_and_drops_a_stale_bot() {
        let mut s = panel_state();
        s.computer_audit_bot = Some("bot-1".to_string());
        s.computer_audit_loading = true;

        // A stale answer for another bot never replaces this bot's list.
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-2".to_string(),
            result: Ok(vec![audit_entry("aud_x", "auto_allow", "open_mode", None)]),
        });
        assert!(
            s.computer_audit.is_empty(),
            "a stale bot's rows are dropped whole"
        );
        assert!(s.computer_audit_loading, "and do not clear the flight");

        // The live answer lands, clears the flight and keeps the tokens.
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-1".to_string(),
            result: Ok(vec![audit_entry(
                "aud_1",
                "ask_interrupted",
                "ask_all_action",
                None,
            )]),
        });
        assert!(!s.computer_audit_loading);
        assert_eq!(s.computer_audit.len(), 1);
        assert_eq!(s.computer_audit[0].decision, "ask_interrupted");

        // A failure keeps the rows it had and shows why it could not refresh.
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-1".to_string(),
            result: Err("liste alınamadı".to_string()),
        });
        assert_eq!(s.computer_audit.len(), 1, "the old rows stay");
        assert_eq!(s.computer_audit_error.as_deref(), Some("liste alınamadı"));
    }

    #[test]
    fn long_why_text_does_not_crush_the_tool_column_at_drawer_width() {
        let mut s = panel_state();
        let mut entry = audit_entry(
            "aud_long",
            "asked_approved",
            "hard_class",
            Some("identity_change"),
        );
        entry.tool_name = "long_computer_tool_identifier_v2".to_string();
        s.computer_audit = vec![entry];
        s.computer_audit_bot = Some("bot-1".to_string());
        // Narrow drawer width (412pt): two-line body gives `tool` the full
        // row width and places `why` below it without horizontal crowding.
        let mut rt = Runtime::new(s, audit_view, (412.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        let tool = find(&rt, "bot-computer-audit-tool-0");
        let why = find(&rt, "bot-computer-audit-why-0");
        assert!(
            tool.rect[2] > 180.0,
            "tool keeps its width instead of being crushed ({})",
            tool.rect[2]
        );
        assert!(
            why.rect[1] > tool.rect[1],
            "why sits cleanly on the line below tool"
        );
    }
}
