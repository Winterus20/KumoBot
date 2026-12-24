//! "Bilgisayar" section (mounted by Settings > Bilgisayar since the right
//! panel's Bot tab was slimmed): computer-use mode, flight (execution),
//! permission level, approval timeout, browser profile, CAPTCHA policy,
//! the MCP-server allowlist and the audit list (`ComputerConfig`,
//! committed whole through `AppState::update_computer_config`). Chips and
//! switches commit immediately (the provider_config selector pattern);
//! there is no text field here, so nothing debounces.
//! The section reads the BotEditState draft, not the profile: a server
//! echo cannot rewind a pending pick. `vm_placement` has no picker yet
//! (Faz D), so the VM mode shows it as one read-only line instead of
//! leaving it invisible.
//!
//! Split (Phase 3): this file is the assembly only. Each axis lives in
//! its own module and each block returns the exact sibling sequence it
//! used to append inline, so the element keys and the measured rects stay
//! byte-identical: `mode` (surface + gate + timeout), `flight` (how an
//! action may run), `browser` (profile + CAPTCHA), `mcp` (the
//! computer-surface allowlist) and `audit` (the stored decisions). The
//! dictionary is `crate::computer_labels`.

use super::*;
use crate::computer_labels;

mod audit;
mod browser;
mod flight;
mod mcp;
mod mode;

use audit::audit_block;
use browser::{captcha_block, profile_block};
use flight::flight_block;
use mcp::mcp_block;
use mode::{mode_block, permission_block};

/// One secondary note line (label size, secondary ink, wrapped).
pub(super) fn note_line(key: &str, body: &str, theme: &UiTheme) -> El {
    text(body.to_string())
        .key(key.to_string())
        .font(ts::LABEL)
        .color(theme.text_secondary)
        .wrap()
}

pub(crate) fn computer_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let cfg = s.computer_config_draft();
    let open = s.bot_edit.computer_open;
    // The mode + permission summary stays on the **closed** header: the
    // security-relevant values are glanceable without opening the section.
    // The flight mode is one of them (DESIGN §6: critical settings such as
    // permissions and the mode stay visible while the section is closed).
    // Open, the chips under it already carry those same three words, so the
    // header drops the summary instead of saying them twice (COPY R2).
    let summary = (!open).then(|| {
        format!(
            "Mod: {} · İzin: {} · {}",
            computer_labels::mode_label(cfg.mode),
            computer_labels::permission_label(cfg.permission_level),
            computer_labels::flight_summary(cfg.flight.unwrap_or_default().effective_mode()),
        )
    });
    let mut out = col()
        .key("bot-computer")
        .w_full()
        .gap(12.0)
        .child(expander_header(
            "bot-computer-toggle",
            "Bilgisayar",
            summary,
            open,
            theme,
            |st: &mut AppState| {
                st.bot_edit.computer_open = !st.bot_edit.computer_open;
                // The privacy sheet is shown once per version, on the first
                // open of this section — never at startup, where it would
                // cover the first frame for someone who has not asked for
                // anything yet. The header pill remains the permanent door.
                if st.bot_edit.computer_open && st.privacy_ack_pending() {
                    st.open_privacy_sheet();
                }
            },
        ));
    if let Some(err) = error_line(s, "computer", theme) {
        out = out.child(err);
    }
    if !open {
        return out;
    }
    for block in mode_block(s, theme) {
        out = out.child(block);
    }
    for block in flight_block(s, theme) {
        out = out.child(block);
    }
    for block in permission_block(s, theme) {
        out = out.child(block);
    }
    for block in profile_block(s, theme) {
        out = out.child(block);
    }
    for block in captcha_block(s, theme) {
        out = out.child(block);
    }
    for block in mcp_block(s, kit, theme) {
        out = out.child(block);
    }
    for block in audit_block(s, kit, theme) {
        out = out.child(block);
    }
    out
}

#[cfg(test)]
mod testkit {
    //! Shared render + hit-test helpers for the section's test modules:
    //! every child module renders its own block at the top of the window
    //! (the Bilgisayar section is a long settings column, so a control
    //! that sits below the scroll viewport cannot be hit-tested).
    use super::*;

    use rune::{Cx, ElementInfo, Runtime};

    pub(super) fn theme_for(s: &AppState, cx: &mut Cx<AppState>) -> UiTheme {
        UiTheme::new(s.theme_pref.is_dark(cx.system_dark()))
    }

    /// The whole Bilgisayar section alone, at the top of the window (the
    /// section lives in Settings > Bilgisayar; the Bot tab no longer
    /// carries it).
    pub(super) fn computer_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = theme_for(s, cx);
        let kit = std::sync::Arc::new(theme.kit());
        col().w_full().child(computer_section(s, &kit, &theme))
    }

    /// One demo bot selected, so the panel renders its real sections
    /// (computer config + the audit list) instead of the empty-selection
    /// note.
    pub(super) fn panel_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        s
    }

    pub(super) fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
    }

    pub(super) fn find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key}"))
    }

    pub(super) fn centre(e: &ElementInfo) -> (f32, f32) {
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    }

    pub(super) fn click(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::*;
    use crate::state::AppState;

    use rune::{Env, Runtime};

    #[test]
    fn the_closed_header_summary_carries_the_flight_mode() {
        // The closed section is glanceable: mode, gate and flight all read
        // without opening it, and the flight chip's word is the one the
        // summary uses (no second vocabulary).
        let cfg_of = |s: &AppState| s.computer_config_draft();
        let mut s = panel_state();
        s.bot_edit.computer_open = false;
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let cfg = cfg_of(&rt.state);
        let expected = format!(
            "Mod: {} · İzin: {} · {}",
            crate::computer_labels::mode_label(cfg.mode),
            crate::computer_labels::permission_label(cfg.permission_level),
            crate::computer_labels::flight_summary(cfg.flight.unwrap_or_default().effective_mode()),
        );
        assert_eq!(
            find(&rt, "bot-computer-toggle-summary").text.as_deref(),
            Some(expected.as_str())
        );
        assert!(
            expected.contains("Uçuş: "),
            "the summary names the flight: {expected}"
        );

        // A stricter flight is reflected the moment it commits, without
        // reopening the section.
        rt.state.set_flight_mode(kumo_proto::ComputerFlightMode::DryRun);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "bot-computer-toggle-summary").text.as_deref(),
            Some(
                format!(
                    "Mod: {} · İzin: {} · Uçuş: Deneme",
                    crate::computer_labels::mode_label(cfg_of(&rt.state).mode),
                    crate::computer_labels::permission_label(cfg_of(&rt.state).permission_level),
                )
                .as_str()
            )
        );
    }

    #[test]
    fn first_expand_opens_the_privacy_sheet_once_per_version() {
        // The section lives in Settings now, but its first-expand privacy
        // sheet contract is unchanged: opening the expander while the
        // current sheet version is unacknowledged opens the sheet; a
        // second expand afterwards does not reopen it.
        let mut s = panel_state();
        s.bot_edit.computer_open = false;
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.privacy_sheet_open, "nothing opens at startup");
        assert!(rt.state.privacy_ack_pending());
        let toggle = centre(&find(&rt, "bot-computer-toggle"));
        click(&mut rt, toggle);
        assert!(rt.state.bot_edit.computer_open, "the press opens the section");
        assert!(
            rt.state.privacy_sheet_open,
            "first expand shows the privacy sheet"
        );
        assert!(
            !rt.state.privacy_ack_pending(),
            "opening the sheet records the shown-once ack"
        );

        rt.state.close_privacy_sheet();
        rt.state.bot_edit.computer_open = false;
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        let toggle = centre(&find(&rt, "bot-computer-toggle"));
        click(&mut rt, toggle);
        assert!(rt.state.bot_edit.computer_open, "the press reopens the section");
        assert!(
            !rt.state.privacy_sheet_open,
            "the sheet is shown once per version, not on every expand"
        );
    }
}
