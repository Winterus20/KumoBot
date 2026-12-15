//! Bilgisayar section > Uçuş: how an action may run (Sürüş / Arka plan /
//! Rehber / Deneme). A separate axis from the mode (which surface exists)
//! and from the permission level (how much it asks); the picks mirror
//! `kumo_proto::ComputerFlightMode` one for one and commit through
//! [`AppState::update_flight_config`](crate::state::AppState::update_flight_config).
//!
//! The row sits directly under the surface chips so the two axis labels
//! read together ("Mod" / "Uçuş"), and the line under it states what the
//! chosen flight will actually do — a safety pick the user cannot predict
//! is a pick they cannot make. `mode` is the writer of truth: choosing a
//! real flight clears a legacy `dry_run` flag (`set_flight_mode`), so a
//! row stored before `mode` existed cannot keep reading Deneme.

use super::*;
use kumo_proto::ComputerFlightMode;

use crate::computer_labels;

pub(super) fn flight_block(s: &AppState, theme: &UiTheme) -> Vec<El> {
    let flight = s.flight_config_draft().effective_mode();
    let mut out = Vec::new();
    // Four picks, two per row, keys from the proto's snake_case slugs.
    let slugs: [(ComputerFlightMode, &str); 4] = [
        (ComputerFlightMode::Drive, "surus"),
        (ComputerFlightMode::Background, "arka-plan"),
        (ComputerFlightMode::Guide, "rehber"),
        (ComputerFlightMode::DryRun, "deneme"),
    ];
    let mut seg = col()
        .key("bot-computer-flight-field")
        .w_full()
        .gap(6.0)
        .child(field_label(computer_labels::FLIGHT_FIELD, theme));
    for (ri, chunk) in slugs.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("bot-computer-flight-row-{ri}"))
            .w_full()
            .gap(6.0);
        for (value, slug) in chunk {
            let v = *value;
            r = r.child(chip(
                format!("bot-computer-flight-{slug}"),
                computer_labels::flight_label(v),
                flight == v,
                theme,
                move |st: &mut AppState| st.set_flight_mode(v),
            ));
        }
        seg = seg.child(r);
    }
    // The line states the cost of the pick, and (only) the two pick that
    // act unsupervised or act not at all are not drawn as errors: nothing
    // here carries a risk the user could mistake for a recommendation.
    seg = seg.child(
        text(computer_labels::flight_description(flight).to_string())
            .key("bot-computer-flight-desc")
            .font(ts::LABEL)
            .color(theme.text_secondary)
            .wrap(),
    );
    out.push(seg);
    out
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;

    use rune::{Env, Runtime};

    #[test]
    fn the_four_flights_are_offered_as_clickable_chips() {
        // Open section at the top of the window: the chips exist, each
        // carries its accessible name, and a press commits the flight
        // through the one state seam.
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(has_key(&rt, "bot-computer-flight-field"), "the picker renders");
        for slug in ["surus", "arka-plan", "rehber", "deneme"] {
            let key = format!("bot-computer-flight-{slug}");
            assert!(has_key(&rt, &key), "{key} is offered");
            assert_eq!(
                find(&rt, &key).label.as_deref(),
                Some(slug_label(slug)),
                "{key} keeps its accessible name"
            );
        }
        // Sürüş is the stored default, so it starts lit; the description
        // line is the dictionary's line for that flight.
        assert_eq!(
            find(&rt, "bot-computer-flight-desc").text.as_deref(),
            Some(computer_labels::flight_description(ComputerFlightMode::Drive))
        );

        // A press commits Deneme and the description follows it.
        let deneme = centre(&find(&rt, "bot-computer-flight-deneme"));
        click(&mut rt, deneme);
        assert_eq!(
            rt.state.flight_config_draft().effective_mode(),
            ComputerFlightMode::DryRun,
            "the press commits the flight"
        );
        assert!(
            !rt.state.flight_config_draft().dry_run,
            "a real mode pick clears the legacy dry_run flag; mode is the writer of truth"
        );
        assert_eq!(
            find(&rt, "bot-computer-flight-desc").text.as_deref(),
            Some(computer_labels::flight_description(ComputerFlightMode::DryRun))
        );
        assert!(
            rt.state.flight_config_draft().mode == ComputerFlightMode::DryRun,
            "the stored mode is the one the chip stands for"
        );

        // Back to Sürüş: the commit goes through the same seam again.
        let surus = centre(&find(&rt, "bot-computer-flight-surus"));
        click(&mut rt, surus);
        assert_eq!(
            rt.state.flight_config_draft().effective_mode(),
            ComputerFlightMode::Drive
        );
    }

    #[test]
    fn a_legacy_dry_run_row_reads_deneme_and_a_real_pick_clears_it() {
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        // A pre-`mode` row: plan-only through the legacy flag.
        s.update_flight_config(|f| {
            f.dry_run = true;
        });
        let mut rt = Runtime::new(s, computer_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "bot-computer-flight-desc").text.as_deref(),
            Some(computer_labels::flight_description(ComputerFlightMode::DryRun)),
            "a plan-only row shows Deneme, never a contradicting Sürüş"
        );
        // The user picks a real mode: the old flag is superseded, not kept
        // beside it.
        let arka_plan = centre(&find(&rt, "bot-computer-flight-arka-plan"));
        click(&mut rt, arka_plan);
        let stored = rt.state.flight_config_draft();
        assert!(!stored.dry_run, "the legacy flag is cleared");
        assert_eq!(stored.mode, ComputerFlightMode::Background);
        assert!(stored.is_background());
    }

    #[test]
    fn the_flight_pick_rides_the_whole_config_commit_and_preserves_the_rest() {
        // A flight pick must not clear the gate, the allowlist or the
        // decision opt-in: it is one field of one whole-config commit.
        let mut s = panel_state();
        let before = s.computer_config_draft();
        s.set_flight_mode(ComputerFlightMode::Guide);
        let after = s.computer_config_draft();
        assert_eq!(after.mode, before.mode);
        assert_eq!(after.permission_level, before.permission_level);
        assert_eq!(after.approval_timeout_secs, before.approval_timeout_secs);
        assert_eq!(after.mcp_servers, before.mcp_servers);
        assert_eq!(after.decision, before.decision);
        assert!(after.flight.is_some_and(|f| f.is_guide()));
        // The commit travels on the computer field, and the rollback
        // snapshot holds the pre-commit value.
        assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("computer"));
        assert_eq!(s.bot_edit.computer_rollback.as_ref(), Some(&before));
        // A no-op pick sends nothing new: the draft already says Guide.
        let committed = s.computer_config_draft();
        s.set_flight_mode(ComputerFlightMode::Guide);
        assert_eq!(
            s.computer_config_draft(),
            committed,
            "the chip already lit does not re-commit"
        );
    }

    fn slug_label(slug: &str) -> &'static str {
        match slug {
            "surus" => computer_labels::flight_label(ComputerFlightMode::Drive),
            "arka-plan" => computer_labels::flight_label(ComputerFlightMode::Background),
            "rehber" => computer_labels::flight_label(ComputerFlightMode::Guide),
            "deneme" => computer_labels::flight_label(ComputerFlightMode::DryRun),
            other => panic!("unexpected flight slug {other}"),
        }
    }
}
