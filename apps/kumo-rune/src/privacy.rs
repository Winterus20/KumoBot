//! Gizlilik (privacy / egress) sheet: one overlay that says what the
//! selected bot's computer can send out, read straight from the stored
//! config through [`crate::computer_labels::egress_rows`].
//!
//! Single source: [`egress_summary`] builds the proto
//! [`ComputerEgressSummary`] the sheet renders verbatim and the header pill
//! counts (`Ekran → <n> hedef`). Nothing here invents a destination — every
//! row is one of the config's own axes, and the proto's own
//! [`ComputerEgressSummary::summary_line`] states the whole in one
//! deterministic line (no clock, no network).
//!
//! The sheet is not a modal that locks the conversation: it floats over
//! the window like every other overlay, a scrim tap or Kapat ends it, and
//! the header pill is the permanent way back in. It is *shown once* per
//! [`SHEET_VERSION`] on the first open of the Bilgisayar section; the ack
//! rides `RunePrefs::privacy_ack_version` in rune-prefs.json (a device
//! fact, not a wire type).

use kumo_proto::{ComputerEgressRow, ComputerEgressSummary};
use rune::{col, el, row, text, El, MotionIntent, ScrollSpec, Side, SystemMaterial, Transition};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::computer_labels;
use crate::mot;
use crate::state::{AppState, DecisionKeyState};
use crate::theme::{hit, radius, ts, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

/// Which revision of the sheet a prefs file has already acknowledged.
/// Bump this when the sheet gains a channel the user has not seen, and
/// the once-per-version show runs again.
pub const SHEET_VERSION: u8 = 1;

/// Whether the decision layer can actually run right now: the switch is
/// on *and* the Vault list proves the key. The sheet never guesses this
/// from `enabled` alone (an enabled layer with no key sends nothing).
fn decision_ready(s: &AppState) -> bool {
    let decision = s.decision_config_draft();
    decision.enabled && matches!(s.decision_key_state(), DecisionKeyState::Saved { .. })
}

/// Host of the Gemini Decisions API endpoint
/// (`kumo_provider::decisions::DECISIONS_ENDPOINT`). The daemon wires
/// `GeminiDecisions` against this endpoint regardless of the main bot's
/// provider `base_url`.
pub const GEMINI_DECISIONS_HOST: &str = "generativelanguage.googleapis.com";

/// The one summary both surfaces read: rows from the stored computer
/// config, the provider endpoint host from the bot profile (empty when
/// the bot relies on a provider default this build cannot name), and the
/// decision layer's destination (`GEMINI_DECISIONS_HOST`) when it can run.
pub fn egress_summary(s: &AppState) -> ComputerEgressSummary {
    let config = s.computer_config_draft();
    let ready = decision_ready(s);
    let provider_host = s
        .selected_bot_profile()
        .and_then(|b| b.base_url.as_deref())
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or_default()
        .to_string();
    let decision_host = if ready {
        GEMINI_DECISIONS_HOST.to_string()
    } else {
        String::new()
    };
    ComputerEgressSummary {
        rows: computer_labels::egress_rows(&config, ready),
        provider_host,
        decision_host,
    }
}

/// The header pill's words: how many destinations the config proves are
/// live right now. Same count the sheet's summary line reports.
pub fn pill_text(summary: &ComputerEgressSummary) -> String {
    computer_labels::egress_pill_text(summary.enabled_target_count())
}

/// One row: name, destination (or the honest "hedef yok"), and the state
/// word with its dot (colour never carries the state alone).
fn egress_row(idx: usize, egress: &ComputerEgressRow, theme: &UiTheme) -> El {
    let on = egress.enabled;
    let ink = if on { theme.success } else { theme.text_faint };
    row()
        .key(format!("privacy-row-{idx}"))
        .w_full()
        .gap(10.0)
        .center_y()
        .child(
            col().w(132.0).shrink_by(0.0).child(
                text(egress.name.clone())
                    .key(format!("privacy-row-name-{idx}"))
                    .font(ts::LABEL)
                    .color(theme.text)
                    .truncate(),
            ),
        )
        .child(
            col().grow(1.0).min_w(0.0).child(
                text(computer_labels::egress_target_text(&egress.target))
                    .key(format!("privacy-row-target-{idx}"))
                    .font(ts::CAPTION)
                    .color(theme.text_secondary)
                    .truncate(),
            ),
        )
        .child(
            row()
                .key(format!("privacy-row-state-{idx}"))
                .gap(6.0)
                .center_y()
                .shrink_by(0.0)
                .child(el().size(6.0, 6.0).radius(radius::ROW).fill(ink))
                .child(
                    text(computer_labels::egress_state_word(on).to_string())
                        .key(format!("privacy-row-state-word-{idx}"))
                        .font(ts::CAPTION)
                        .color(ink),
                ),
        )
}

/// The sheet overlay: full-window scrim + the card. Rendered from the root
/// view only while `AppState::privacy_sheet_open` is set.
pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, win_w: f32, win_h: f32) -> El {
    if !s.privacy_sheet_open {
        return el().key("privacy-sheet").h(0.0);
    }
    let summary = egress_summary(s);
    // Roomier than a menu, narrower than the palette: the rows are short
    // label/destination/state triples, and a wide card would stretch the
    // destination column into empty space.
    let card_w = (win_w - 32.0).clamp(0.0, 480.0);
    let card_x = ((win_w - card_w) / 2.0).max(16.0);
    let card_y = if win_w < 600.0 { 16.0 } else { 72.0 };
    let max_h = (win_h - card_y - 16.0).max(0.0);

    let mut rows = col()
        .key("privacy-rows")
        .w_full()
        .min_h(0.0)
        // Bounded and scrollable: a bot with many surface servers must not
        // push the sheet past the window. Chrome (title, note, line, the
        // actions row) keeps its fixed share; the rows take the rest.
        .max_h((max_h - 200.0).max(120.0))
        .scroll(ScrollSpec::default())
        .gap(8.0);
    for (idx, egress) in summary.rows.iter().enumerate() {
        rows = rows.child(egress_row(idx, egress, theme));
    }
    if summary.rows.is_empty() {
        // Honest empty state: the config proves no channel at all.
        rows = rows.child(
            text(computer_labels::EGRESS_EMPTY_LINE.to_string())
                .key("privacy-empty")
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        );
    }

    let card = col()
        .key("privacy-sheet-card")
        .role("dialog")
        .label(computer_labels::EGRESS_TITLE)
        .absolute(card_x, card_y)
        .w(card_w)
        .max_h(max_h)
        .gap(10.0)
        .padding(14.0)
        .radius(radius::CARD)
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .shadow(12.0, 40.0, theme.shadow_color())
        .border(1.0, theme.border)
        .transition(
            Transition::scale(0.96)
                .combined(Transition::offset(0.0, -8.0))
                .combined(Transition::opacity())
                .springs(mot::pair(mot::popover())),
        )
        .on_press(|_st: &mut AppState| {})
        .child(
            text(computer_labels::EGRESS_TITLE.to_string())
                .key("privacy-title")
                .font(ts::DOC)
                .color(theme.text),
        )
        .child(
            text(computer_labels::EGRESS_SCOPE_NOTE.to_string())
                .key("privacy-scope")
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        )
        .child(
            el().key("privacy-divider")
                .w_full()
                .h(1.0)
                .fill(theme.separator),
        )
        .child(rows)
        .child(
            el().key("privacy-divider-summary")
                .w_full()
                .h(1.0)
                .fill(theme.separator),
        )
        .child(
            text(summary.summary_line())
                .key("privacy-summary")
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .wrap(),
        )
        .child(
            row()
                .key("privacy-actions")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(
                    Button::new(computer_labels::EGRESS_CLOSE)
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.close_privacy_sheet())
                        .build(kit)
                        .key("privacy-close"),
                ),
        );

    el().key("privacy-sheet")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        // The pill that opened it takes focus back when the sheet goes
        // (the palette's own rule: the trigger is where the user was).
        .focus_return("header-privacy-pill")
        .child(
            el().key("privacy-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(rune::Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.45,
                })
                .transition(Transition::opacity().springs(mot::pair(mot::popover())))
                .on_press(|st: &mut AppState| st.close_privacy_sheet()),
        )
        .child(card)
}

/// The header pill: compact, always present beside the bot pill, and its
/// count is recomputed from the live config every frame, so a mode, flight
/// or server switch moves the number immediately.
pub fn header_pill(s: &AppState, theme: &UiTheme, narrow: bool) -> El {
    let summary = egress_summary(s);
    let words = pill_text(&summary);
    let open = s.privacy_sheet_open;
    row()
        .key("header-privacy-pill")
        .role("button")
        .label(format!("{}: {words}", computer_labels::EGRESS_PILL_HELP))
        .help(computer_labels::EGRESS_PILL_HELP)
        .help_side(Side::Bottom)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
        .h(if narrow { hit::MD } else { hit::SM })
        .px(10.0)
        .gap(6.0)
        .radius(radius::SHEET)
        .fill(if open {
            theme.selected_fill
        } else {
            theme.raised
        })
        .border(
            1.0,
            if open {
                theme.border_strong
            } else {
                theme.border
            },
        )
        .hover(theme.hover_fill)
        .hover_border(theme.border_strong)
        .press_scale(0.96)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .center_y()
        .on_press(|st: &mut AppState| {
            if st.privacy_sheet_open {
                st.close_privacy_sheet();
            } else {
                st.open_privacy_sheet();
            }
        })
        .child(
            text(words)
                .key("header-privacy-pill-text")
                .font(ts::CAPTION)
                .color(if open {
                    theme.text
                } else {
                    theme.text_secondary
                })
                .truncate(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    use kumo_proto::ComputerMode;
    use rune::{Cx, Env, Runtime};

    fn sheet_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        col().w_full().child(render(s, &kit, &theme, 1280.0, 800.0))
    }

    /// The chat column, so the header pill is in the tree and can be
    /// hit-tested where the user actually sees it.
    fn chat_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        crate::chat::column(s, &kit, &theme, false, 1280.0, 0.0, 0.0)
    }

    fn demo_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        s
    }

    fn key_text(rt: &Runtime<AppState>, key: &str) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
    }

    #[test]
    fn the_pill_counts_only_live_destinations_from_the_real_config() {
        let mut s = demo_state();
        // The demo default (Computer + Open + Sürüş) opens two channels on
        // one machine: the screen and the unattended action.
        assert_eq!(pill_text(&egress_summary(&s)), "Ekran → 2 hedef");
        // A proven surface server adds exactly one destination.
        s.update_computer_config(|c| c.mcp_servers = vec!["browser-a".to_string()]);
        assert_eq!(pill_text(&egress_summary(&s)), "Ekran → 3 hedef");
        // Closing the surface closes both of its channels; the granted
        // server stays live.
        s.update_computer_config(|c| {
            c.mode = ComputerMode::Off;
            c.flight = Some(kumo_proto::ComputerFlightConfig {
                dry_run: false,
                mode: kumo_proto::ComputerFlightMode::Drive,
            });
        });
        assert_eq!(
            pill_text(&egress_summary(&s)),
            "Ekran → 1 hedef",
            "only the granted server is still a destination"
        );
    }

    #[test]
    fn the_sheet_renders_every_row_from_the_summary_and_names_the_state() {
        let mut s = demo_state();
        s.open_privacy_sheet();
        let mut rt = Runtime::new(s, sheet_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            key_text(&rt, "privacy-title").as_deref(),
            Some(computer_labels::EGRESS_TITLE)
        );
        // Default config: Ekran, Ekran görseli, Karar modeli, Sorulmadan
        // eylem — and nothing else.
        for idx in 0..4 {
            assert!(
                rt.elements()
                    .into_iter()
                    .any(|e| e.key.as_deref() == Some(&format!("privacy-row-{idx}"))),
                "row {idx} renders from the summary"
            );
        }
        assert!(
            !rt.elements()
                .into_iter()
                .any(|e| e.key.as_deref() == Some("privacy-row-4")),
            "no fifth row is invented for the default config"
        );
        assert_eq!(
            key_text(&rt, "privacy-row-name-0").as_deref(),
            Some(computer_labels::EGRESS_SCREEN)
        );
        assert_eq!(
            key_text(&rt, "privacy-row-target-0").as_deref(),
            Some(computer_labels::SURFACE_LOCAL)
        );
        assert_eq!(
            key_text(&rt, "privacy-row-state-word-0").as_deref(),
            Some(computer_labels::egress_state_word(true)),
            "the state is a word, not only a colour"
        );
        assert_eq!(
            key_text(&rt, "privacy-row-target-1").as_deref(),
            Some(computer_labels::EGRESS_NO_TARGET),
            "a targetless row says so instead of leaving a gap"
        );
        assert_eq!(
            key_text(&rt, "privacy-row-name-3").as_deref(),
            Some(computer_labels::EGRESS_ACTION)
        );
        // The one deterministic line, from the proto's own method.
        let expected = egress_summary(&rt.state).summary_line();
        assert_eq!(
            key_text(&rt, "privacy-summary").as_deref(),
            Some(expected.as_str())
        );
        assert!(
            rt.elements()
                .into_iter()
                .any(|e| e.key.as_deref() == Some("privacy-close")),
            "the sheet has a visible way out (scrim or Kapat)"
        );
    }

    #[test]
    fn the_sheet_follows_the_live_config_and_kapat_closes_it() {
        let mut s = demo_state();
        s.open_privacy_sheet();
        let mut rt = Runtime::new(s, sheet_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        // Mode off: the first row reads Kapalı in words, and the count
        // follows the same summary the sheet draws.
        rt.state.update_computer_config(|c| {
            c.mode = ComputerMode::Off;
            c.flight = Some(kumo_proto::ComputerFlightConfig::default());
        });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert_eq!(
            key_text(&rt, "privacy-row-state-word-0").as_deref(),
            Some(computer_labels::egress_state_word(false))
        );
        let expected = egress_summary(&rt.state).summary_line();
        assert!(expected.starts_with("Ekran → 0 hedef"), "{expected}");

        // Kapat ends the sheet (the scrim does the same by tap).
        let close = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("privacy-close"))
            .expect("close button");
        let x = close.rect[0] + close.rect[2] / 2.0;
        let y = close.rect[1] + close.rect[3] / 2.0;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.privacy_sheet_open, "Kapat closes the sheet");
    }

    #[test]
    fn the_header_pill_opens_the_sheet_and_reflects_live_config() {
        let s = demo_state();
        let mut rt = Runtime::new(s, chat_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            key_text(&rt, "header-privacy-pill-text").as_deref(),
            Some("Ekran → 2 hedef")
        );
        let pill = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("header-privacy-pill"))
            .expect("pill");
        let x = pill.rect[0] + pill.rect[2] / 2.0;
        let y = pill.rect[1] + pill.rect[3] / 2.0;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.privacy_sheet_open, "the pill opens the sheet");
        assert!(
            !rt.state.privacy_ack_pending(),
            "opening the sheet is the shown-once fact"
        );
        // A live config change moves the number on the next frame.
        rt.state
            .update_computer_config(|c| c.mcp_servers = vec!["computer-b".to_string()]);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert_eq!(
            key_text(&rt, "header-privacy-pill-text").as_deref(),
            Some("Ekran → 3 hedef")
        );
        // The config is the axe test: a general MCP id never counts.
        rt.state.update_computer_config(|c| {
            c.mcp_servers = vec!["github".to_string()];
            c.mode = ComputerMode::Off;
        });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert_eq!(
            key_text(&rt, "header-privacy-pill-text").as_deref(),
            Some("Ekran → 0 hedef")
        );
    }

    #[test]
    fn decision_host_reports_gemini_decisions_endpoint_when_ready_not_main_base_url() {
        let mut s = demo_state();
        if let Some(bot) = s.bots.first_mut() {
            bot.base_url = Some("https://api.openai-proxy.example/v1".to_string());
        }
        s.sync_bot_edit();

        // Off/unready: decision_host stays empty even when bot has a base_url.
        let unready = egress_summary(&s);
        assert_eq!(unready.provider_host, "https://api.openai-proxy.example/v1");
        assert_eq!(unready.decision_host, "");

        // Ready (enabled + key in Vault): decision_host names Gemini Decisions,
        // never copying the main bot's base_url.
        s.set_decision_enabled(true);
        s.apply_client_event(crate::state::ClientEvent::VaultKeysLoaded(Ok(vec![
            kumo_proto::VaultKeyEntry {
                key_name: kumo_proto::ComputerDecisionConfig::default().vault_key,
                provider_hint: None,
                masked_preview: "AIza••••7c1f".to_string(),
                updated_at: "2026-12-23T18:00:00Z".to_string(),
            },
        ])));
        let ready = egress_summary(&s);
        assert_eq!(ready.provider_host, "https://api.openai-proxy.example/v1");
        assert_eq!(ready.decision_host, GEMINI_DECISIONS_HOST);
        assert!(ready
            .summary_line()
            .contains(&format!("karar → {GEMINI_DECISIONS_HOST}")));
    }
}
