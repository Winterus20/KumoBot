//! Bilgisayar section > Karar modeli: the opt-in decision layer
//! (`ComputerConfig.decision`). A nested one-level expander (the Gelişmiş
//! pattern) whose closed header carries state, model and threshold.
//! Opening it asks the Vault list, because the block's key state is the
//! server's list and never a local guess; while it is closed nothing is
//! asked and nothing warns. The API key is write-only: it is masked, saved
//! through the Vault endpoint, and shown back only as the server's masked
//! preview once the list confirms it exists. Every pick commits through
//! the same whole-config draft path as everything in the section; the
//! approval gate and the hard-class floor this section sets are never
//! touched by it.

use super::*;

use crate::computer_labels;
use crate::state::DecisionKeyState;
use rune::Color;
use rune_kit::Slider;

/// One tinted status line of the decision block (success / warning /
/// danger ink, never colour alone: the words carry the meaning).
fn decision_state_line(key: &str, body: String, ink: Color) -> El {
    text(body)
        .key(key.to_string())
        .font(ts::LABEL)
        .color(ink)
        .wrap()
}

pub(super) fn decision_block(s: &AppState, kit: &Kit, theme: &UiTheme) -> Vec<El> {
    let decision = s.decision_config_draft();
    let key_state = s.decision_key_state();
    let open = s.bot_edit.decision_open;
    let summary = computer_labels::decision_summary(
        decision.enabled,
        &decision.model,
        decision.threshold_pct,
        matches!(key_state, DecisionKeyState::Missing),
    );
    let mut out = col()
        .key("bot-computer-decision")
        .w_full()
        .gap(10.0)
        .child(expander_header(
            "bot-computer-decision-toggle",
            computer_labels::DECISION_TITLE,
            Some(summary),
            open,
            theme,
            |st: &mut AppState| st.toggle_decision_block(),
        ));
    if !open {
        // Closed: no key request, no warning, no extra line. The summary
        // above already says whether the layer is on.
        return vec![out];
    }
    out = out.child(note_line(
        "bot-computer-decision-scope",
        computer_labels::DECISION_SCOPE_NOTE,
        theme,
    ));

    // Master switch. The description states what off means, so both
    // sides of the toggle are a known quantity.
    let enabled = decision.enabled;
    out = out.child(switch_row(
        "bot-computer-decision-enabled",
        computer_labels::DECISION_SWITCH_LABEL,
        computer_labels::DECISION_SWITCH_DESC,
        SwitchRowState {
            checked: enabled,
            disabled: false,
        },
        kit,
        theme,
        move |st: &mut AppState| st.set_decision_enabled(!enabled),
    ));

    // Model id: a text draft that commits on Enter/blur (no debounce —
    // the section commits immediately elsewhere and a half-typed id must
    // never reach the server).
    let model_invalid = s.bot_edit.decision_error.as_deref()
        == Some(computer_labels::DECISION_MODEL_EMPTY);
    out = out.child(
        col()
            .key("bot-computer-decision-model")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_MODEL_FIELD, theme))
            .child(field_shell(
                "bot-computer-decision-model-shell",
                theme,
                TextInput::new(&s.bot_edit.decision_model_edit)
                    .width(None)
                    .plain()
                    .placeholder(computer_labels::DECISION_MODEL_PLACEHOLDER)
                    .label(computer_labels::DECISION_MODEL_FIELD)
                    .invalid(model_invalid)
                    .on_edit(|st: &mut AppState| &mut st.bot_edit.decision_model_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| st.decision_model_typed())
                    .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| st.commit_decision_model())
                    .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| st.commit_decision_model())
                    .build(kit)
                    .key("bot-computer-decision-model-input"),
            )),
    );

    // Confidence gate: the kit slider over the stored whole-percent band
    // (50–99, the proto's own clamp). Only the released value commits, so
    // a drag does not queue one update per frame.
    let pct = decision.threshold_pct;
    out = out.child(
        col()
            .key("bot-computer-decision-threshold-field")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_THRESHOLD_FIELD, theme))
            .child(
                row()
                    .key("bot-computer-decision-threshold-row")
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(
                        Slider::new("bot-computer-decision-threshold-slider", f32::from(pct))
                            .range(50.0..=99.0)
                            .step(1.0)
                            .keyboard_step(1.0)
                            .label(computer_labels::DECISION_THRESHOLD_FIELD)
                            .hide_label()
                            .value_text(computer_labels::decision_threshold_value_text(pct))
                            .fill()
                            .on_change(|st: &mut AppState, value: f32, done: bool| {
                                if done {
                                    st.set_decision_threshold_from_slider(value);
                                }
                            })
                            .build(kit),
                    )
                    .child(
                        text(computer_labels::decision_threshold_value_text(pct))
                            .key("bot-computer-decision-threshold-value")
                            .font(ts::LABEL)
                            .color(theme.text),
                    ),
            )
            .child(
                text(computer_labels::DECISION_THRESHOLD_NOTE.to_string())
                    .key("bot-computer-decision-threshold-note")
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            ),
    );

    // Vault key name the API key is stored under: the same draft/commit
    // rule as the model id.
    let key_name_invalid = s.bot_edit.decision_error.as_deref()
        == Some(computer_labels::DECISION_KEY_NAME_EMPTY);
    out = out.child(
        col()
            .key("bot-computer-decision-key-name")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_KEY_NAME_FIELD, theme))
            .child(field_shell(
                "bot-computer-decision-key-name-shell",
                theme,
                TextInput::new(&s.bot_edit.decision_vault_key_edit)
                    .width(None)
                    .plain()
                    .placeholder(computer_labels::DECISION_KEY_NAME_PLACEHOLDER)
                    .label(computer_labels::DECISION_KEY_NAME_FIELD)
                    .invalid(key_name_invalid)
                    .on_edit(|st: &mut AppState| &mut st.bot_edit.decision_vault_key_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.decision_vault_key_typed()
                    })
                    .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.commit_decision_vault_key()
                    })
                    .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.commit_decision_vault_key()
                    })
                    .build(kit)
                    .key("bot-computer-decision-key-name-input"),
            )),
    );

    // API key: masked, write-only. Enter and Kaydet both save it into the
    // Vault under the name above; the value is never rendered back.
    let saving = s.bot_edit.decision_key_saving;
    let key_empty_invalid =
        s.bot_edit.decision_error.as_deref() == Some(computer_labels::DECISION_KEY_EMPTY);
    out = out.child(
        col()
            .key("bot-computer-decision-key")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_API_KEY_FIELD, theme))
            .child(
                row()
                    .key("bot-computer-decision-key-row")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        col().grow(1.0).min_w(0.0).child(field_shell(
                            "bot-computer-decision-key-shell",
                            theme,
                            TextInput::new(&s.bot_edit.decision_api_key_edit)
                                .width(None)
                                .plain()
                                .placeholder(computer_labels::DECISION_API_KEY_PLACEHOLDER)
                                .label(computer_labels::DECISION_API_KEY_FIELD)
                                .invalid(key_empty_invalid)
                                .secure()
                                // Masked always: the block has no reveal
                                // control, so a pasted key is never drawn
                                // in the clear on this surface.
                                .revealed(false)
                                .on_edit(|st: &mut AppState| &mut st.bot_edit.decision_api_key_edit)
                                .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                                    st.save_decision_api_key()
                                })
                                .build(kit)
                                .key("bot-computer-decision-key-input"),
                        )),
                    )
                    .child(
                        Button::new(if saving {
                            computer_labels::DECISION_SAVING
                        } else {
                            computer_labels::DECISION_SAVE
                        })
                        .variant(ButtonVariant::Submit)
                        .disabled(saving)
                        .on_press(|st: &mut AppState| st.save_decision_api_key())
                        .build(kit)
                        .key("bot-computer-decision-key-save")
                        .shrink_by(0.0),
                    ),
            )
            .child(note_line(
                "bot-computer-decision-key-storage",
                computer_labels::DECISION_KEY_STORAGE_NOTE,
                theme,
            )),
    );

    // Where the key stands, said in words (colour never carries it alone).
    match key_state {
        DecisionKeyState::Saving => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-saving",
                computer_labels::DECISION_SAVING.to_string(),
                theme.text_secondary,
            ));
        }
        DecisionKeyState::Loading => {
            out = out.child(note_line(
                "bot-computer-decision-key-loading",
                computer_labels::DECISION_KEY_LOADING_LINE,
                theme,
            ));
        }
        DecisionKeyState::Saved { masked } => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-saved",
                computer_labels::decision_key_saved_line(&masked),
                theme.success,
            ));
        }
        // The only warning the block draws, and only while the switch
        // promises something: an enabled layer with no key cannot run.
        DecisionKeyState::Missing if enabled => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-missing",
                computer_labels::DECISION_KEY_MISSING_LINE.to_string(),
                theme.warning,
            ));
        }
        // Nothing is claimed before the list answers (Unknown) or while
        // the switch is off (Missing on a block nobody turned on).
        DecisionKeyState::Missing | DecisionKeyState::Unknown => {}
        DecisionKeyState::Failed { message } => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-failed",
                computer_labels::decision_key_failed_line(&message),
                theme.danger,
            ));
        }
    }

    if let Some(err) = &s.bot_edit.decision_error {
        out = out.child(decision_state_line(
            "bot-computer-decision-error",
            err.clone(),
            theme.danger,
        ));
    }

    vec![out]
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;

    use crate::state::{ClientEvent, UiCommand};
    use kumo_proto::VaultKeyEntry;
    use rune::{Cx, Env, Runtime};

    /// The decision block alone, at the top of the window: the Bot tab is
    /// a long settings column, so an interaction test renders its own
    /// block instead of hit-testing controls that sit below the viewport.
    fn decision_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = theme_for(s, cx);
        let kit = std::sync::Arc::new(theme.kit());
        let mut blocks = decision_block(s, &kit, &theme);
        col().w_full().child(blocks.remove(0))
    }

    fn with_vault_key(s: &mut AppState, masked: &str) {
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(vec![VaultKeyEntry {
            key_name: kumo_proto::ComputerDecisionConfig::default().vault_key,
            provider_hint: None,
            masked_preview: masked.to_string(),
            updated_at: "2026-12-15T09:00:00Z".to_string(),
        }])));
    }

    #[test]
    fn the_decision_block_is_a_summary_while_closed_and_its_fields_while_open() {
        // Closed: one glanceable line, and nothing else — no key request,
        // no warning, no fields.
        let s = panel_state();
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "bot-computer-decision-toggle-summary")
                .text
                .as_deref(),
            Some("Kapalı · gemini-decision-1 · eşik %85"),
            "the closed header states the state, the model and the threshold"
        );
        assert!(!has_key(&rt, "bot-computer-decision-scope"));
        assert!(!has_key(&rt, "bot-computer-decision-enabled"));
        assert!(!has_key(&rt, "bot-computer-decision-key-input"));

        // Open: the switch, the model id, the confidence gate and the
        // write-only key field, each seeded from the proto defaults.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-decision-scope"));
        assert!(has_key(&rt, "bot-computer-decision-enabled"));
        assert!(has_key(&rt, "bot-computer-decision-model-input"));
        assert!(has_key(&rt, "bot-computer-decision-threshold-slider"));
        assert_eq!(
            find(&rt, "bot-computer-decision-threshold-value")
                .text
                .as_deref(),
            Some("%85"),
            "the current threshold is a number beside the slider, not a guess"
        );
        assert!(has_key(&rt, "bot-computer-decision-key-name-input"));
        assert!(has_key(&rt, "bot-computer-decision-key-input"));
        // The gate's track takes the row (the kit slider fills inside a
        // row); a collapsed track would read as a missing control.
        let track = find(&rt, "bot-computer-decision-threshold-slider");
        assert!(
            track.rect[2] >= 120.0,
            "the threshold slider keeps a draggable track width: {}",
            track.rect[2]
        );
        assert!(
            track.rect[0] + track.rect[2]
                <= find(&rt, "bot-computer-decision-threshold-value").rect[0] + 1.0,
            "the value sits to the right of the track, not on top of it"
        );
        assert_eq!(
            find(&rt, "bot-computer-decision-key-save").label.as_deref(),
            Some(computer_labels::DECISION_SAVE),
            "the save button keeps its accessible name"
        );
        // The section's other settings are not touched by the opt-in.
        assert_eq!(
            rt.state.computer_config_draft().permission_level,
            kumo_proto::ComputerPermissionLevel::Open,
            "the decision block never edits the approval gate"
        );
    }

    #[test]
    fn the_decision_expander_press_opens_it_and_asks_the_vault_list_once() {
        let mut s = panel_state();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let header = centre(&find(&rt, "bot-computer-decision-toggle"));
        click(&mut rt, header);
        assert!(rt.state.bot_edit.decision_open, "the press opens the block");
        match rx.try_recv().expect("opening asks the list") {
            UiCommand::LoadVaultKeys => {}
            _ => panic!("expected LoadVaultKeys"),
        }
        assert!(rt.state.vault_loading, "the list request is in flight");
    }

    #[test]
    fn the_missing_key_warning_is_drawn_only_while_the_switch_promises_it() {
        // Enabled with an answered empty list: the honest warning says the
        // layer cannot run.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(true);
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(Vec::new())));
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-decision-key-missing"));
        assert_eq!(
            find(&rt, "bot-computer-decision-key-missing")
                .text
                .as_deref(),
            Some(computer_labels::DECISION_KEY_MISSING_LINE)
        );
        assert!(
            !has_key(&rt, "bot-computer-decision-key-saved"),
            "a missing key never wears the saved line"
        );

        // Off: the same fact is not a warning — nothing nags a block the
        // user has not turned on.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(false);
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(Vec::new())));
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(!has_key(&rt, "bot-computer-decision-key-missing"));

        // Saved: the server's mask, and no warning.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(true);
        with_vault_key(&mut s, "AIza••••7c1f");
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-decision-key-saved"));
        assert_eq!(
            find(&rt, "bot-computer-decision-key-saved")
                .text
                .as_deref(),
            Some("Kayıtlı: AIza••••7c1f"),
            "the block shows the masked preview the server reported"
        );
        assert!(!has_key(&rt, "bot-computer-decision-key-missing"));
    }

    #[test]
    fn the_api_key_is_never_drawn_and_kaydet_hands_it_to_the_vault() {
        const SECRET: &str = "AIzaSyD-secret-value-9f1";
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(true);
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(Vec::new())));
        s.bot_edit.decision_api_key_edit.replace_text(SECRET);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        // Masked through and through: no rendered text carries the value,
        // and the secure field reports no text at all.
        let leaked: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .filter(|t| t.contains(SECRET))
            .collect();
        assert!(leaked.is_empty(), "the value is never drawn: {leaked:?}");
        assert!(
            find(&rt, "bot-computer-decision-key-input").text.is_none(),
            "a secure field exposes no text"
        );

        // Kaydet: the value travels to the Vault command and nowhere else.
        let save = centre(&find(&rt, "bot-computer-decision-key-save"));
        click(&mut rt, save);
        match rx.try_recv().expect("the press asks the vault") {
            UiCommand::SetVaultKey {
                key_name,
                secret_value,
            } => {
                assert_eq!(
                    key_name,
                    kumo_proto::ComputerDecisionConfig::default().vault_key
                );
                assert_eq!(secret_value, SECRET);
            }
            _ => panic!("expected SetVaultKey"),
        }
        assert!(rt.state.bot_edit.decision_key_saving);
        assert_eq!(
            find(&rt, "bot-computer-decision-key-save").label.as_deref(),
            Some(computer_labels::DECISION_SAVING),
            "the button says it is saving instead of inviting a second save"
        );
        // The profile never sees the value: only the key name is stored.
        assert_eq!(
            rt.state.decision_config_draft().vault_key,
            kumo_proto::ComputerDecisionConfig::default().vault_key
        );
        assert!(!rt
            .state
            .computer_config_draft()
            .decision
            .expect("materialised by the switch")
            .model
            .contains(SECRET));
    }
}
