//! Flight-mode classification: how a step is delivered and whether it may
//! mutate at all.
//!
//! The flight mode lives on the bot (`ComputerFlightConfig`), a separate axis
//! from the surface (`ComputerMode`) and from the approval level
//! (`ComputerPermissionLevel`). This module turns that axis into two
//! deterministic answers the rest of the engine needs:
//!
//! - [`step_class`] — what a verb does to the desktop (read / mutate / needs
//!   the foreground),
//! - [`flight_denial`] — the refusal reason for that verb under that flight,
//!   or `None` when the flight permits it.
//!
//! Unknown verbs are classified as [`StepClass::Mutate`] on purpose: a verb
//! nobody taught this module can only be treated as an action, never as a
//! free read.

use kumo_proto::bot::{ComputerFlightConfig, ComputerFlightMode};

use crate::normalize::{same_name, verb_key};

/// What one verb does to the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepClass {
    /// Observes without changing anything (`wait`, all reads).
    Read,
    /// Changes desktop state; usually deliverable in the background.
    Mutate,
    /// Changes desktop state **and** needs the user's cursor/focus
    /// (real input, not a background `Invoke`/`ValuePattern`).
    ForegroundRequired,
}

/// Verbs that never change desktop state.
///
/// The driver reading verbs of `COMPUTER_TOOL_ALLOWLIST` (`// Reading.`) plus
/// `wait` (no mutation of its own) and the read semantic tools.
const READ_VERBS: &[&str] = &[
    "wait",
    "list_windows",
    "list_apps",
    "get_window_state",
    "get_desktop_state",
    "zoom",
    "get_screen_size",
    "get_cursor_position",
    "get_agent_cursor_state",
    "check_permissions",
    "health_report",
    "debug_window_info",
    "get_session",
    "list_sessions",
    "verify_state",
    "get_guide",
    "parse_visual_regions",
    "clipboard_read",
    "computer_find",
    "computer_check",
    "computer_say",
];

/// Verbs that need real foreground input.
///
/// `focus` maps to `bring_to_front`, which steals foreground focus and cannot
/// run in Background flight. `scroll`, `press_key`, and `hotkey` intentionally
/// stay `StepClass::Mutate` per the Background flight contract (`computer_gate`
/// tests permit background-able `scroll` batches).
const FOREGROUND_VERBS: &[&str] = &[
    "focus",
    "click",
    "double_click",
    "right_click",
    "drag",
    "type_text",
    "set_value",
    "invoke_menu",
    "launch_app",
];

/// Classify one driver verb.
pub fn step_class(verb: &str) -> StepClass {
    let key = verb_key(verb);
    if READ_VERBS.iter().any(|known| same_name(&key, &verb_key(known))) {
        return StepClass::Read;
    }
    if FOREGROUND_VERBS
        .iter()
        .any(|known| same_name(&key, &verb_key(known)))
    {
        return StepClass::ForegroundRequired;
    }
    StepClass::Mutate
}

/// The stored flight's label for telemetry (`SixClocksEntry::flight_mode`).
pub fn flight_label(flight: Option<&ComputerFlightConfig>) -> &'static str {
    match flight.map(ComputerFlightConfig::effective_mode) {
        None | Some(ComputerFlightMode::Drive) => "drive",
        Some(ComputerFlightMode::Background) => "background",
        Some(ComputerFlightMode::Guide) => "guide",
        Some(ComputerFlightMode::DryRun) => "dry_run",
    }
}

/// Why this flight refuses `verb`, or `None` when it may run.
///
/// The reason always carries a stable code (`dry_run_refused`,
/// `background_foreground_unavailable`, `guide_mutation_withheld`) so callers
/// and tests match on the code rather than on prose.
pub fn flight_denial(flight: Option<&ComputerFlightConfig>, verb: &str) -> Option<String> {
    let flight = flight?;
    let class = step_class(verb);
    match flight.effective_mode() {
        ComputerFlightMode::Drive => None,
        ComputerFlightMode::DryRun => {
            if class == StepClass::Read {
                return None;
            }
            Some(format!(
                "dry_run_refused: this bot flies in DryRun, so `{verb}` was not executed; \
                 the plan is returned instead of an action."
            ))
        }
        ComputerFlightMode::Background => {
            if class != StepClass::ForegroundRequired {
                return None;
            }
            Some(format!(
                "background_foreground_unavailable: `{verb}` needs the foreground, which \
                 Background flight never takes; switch this bot's flight mode to Drive to \
                 use it."
            ))
        }
        ComputerFlightMode::Guide => {
            if class == StepClass::Read {
                return None;
            }
            Some(format!(
                "guide_mutation_withheld: this bot flies in Guide, so `{verb}` is withheld; \
                 the target is highlighted for you to perform it yourself."
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight(dry_run: bool, mode: ComputerFlightMode) -> ComputerFlightConfig {
        ComputerFlightConfig { dry_run, mode }
    }

    #[test]
    fn classifies_reads_mutations_and_foreground_verbs() {
        assert_eq!(step_class("wait"), StepClass::Read);
        assert_eq!(step_class("focus"), StepClass::ForegroundRequired);
        assert_eq!(step_class("get_window_state"), StepClass::Read);
        assert_eq!(step_class("computer_find"), StepClass::Read);
        assert_eq!(step_class("scroll"), StepClass::Mutate);
        assert_eq!(step_class("press_key"), StepClass::Mutate);
        assert_eq!(step_class("hotkey"), StepClass::Mutate);
        assert_eq!(step_class("type"), StepClass::Mutate);
        assert_eq!(step_class("click"), StepClass::ForegroundRequired);
        assert_eq!(step_class("type_text"), StepClass::ForegroundRequired);
        assert_eq!(step_class("launch_app"), StepClass::ForegroundRequired);
        // Fail-closed: an unknown verb is an action, never a free read.
        assert_eq!(step_class("fsync_registry"), StepClass::Mutate);
        assert_eq!(step_class(" DOUBLE_CLICK "), StepClass::ForegroundRequired);
    }

    #[test]
    fn labels_cover_every_flight_and_the_default() {
        assert_eq!(flight_label(None), "drive");
        assert_eq!(flight_label(Some(&flight(false, ComputerFlightMode::Drive))), "drive");
        assert_eq!(
            flight_label(Some(&flight(false, ComputerFlightMode::Background))),
            "background"
        );
        assert_eq!(
            flight_label(Some(&flight(false, ComputerFlightMode::Guide))),
            "guide"
        );
        assert_eq!(
            flight_label(Some(&flight(false, ComputerFlightMode::DryRun))),
            "dry_run"
        );
        // A stored legacy `dry_run: true` wins over an unwritten mode.
        assert_eq!(flight_label(Some(&flight(true, ComputerFlightMode::Drive))), "dry_run");
    }

    #[test]
    fn drive_and_none_never_deny() {
        assert_eq!(flight_denial(None, "click"), None);
        assert_eq!(flight_denial(None, "type_text"), None);
        let drive = flight(false, ComputerFlightMode::Drive);
        assert_eq!(flight_denial(Some(&drive), "click"), None);
        assert_eq!(flight_denial(Some(&drive), "get_window_state"), None);
    }

    #[test]
    fn dry_run_denies_mutation_only() {
        let dry = flight(false, ComputerFlightMode::DryRun);
        let scroll = flight_denial(Some(&dry), "scroll").expect("mutation is refused");
        assert!(scroll.contains("dry_run_refused"));
        let click = flight_denial(Some(&dry), "click").expect("foreground mutation is refused");
        assert!(click.contains("dry_run_refused"));
        assert_eq!(flight_denial(Some(&dry), "wait"), None);
        assert_eq!(flight_denial(Some(&dry), "get_window_state"), None);

        // The legacy flag behaves identically.
        let legacy = flight(true, ComputerFlightMode::Drive);
        assert!(flight_denial(Some(&legacy), "type_text")
            .is_some_and(|reason| reason.contains("dry_run_refused")));
    }

    #[test]
    fn background_denies_foreground_and_points_at_drive() {
        let background = flight(false, ComputerFlightMode::Background);
        let click =
            flight_denial(Some(&background), "click").expect("foreground step is refused");
        assert!(click.contains("background_foreground_unavailable"));
        assert!(click.contains("Drive"), "the reason must name the fix: {click}");
        let focus =
            flight_denial(Some(&background), "focus").expect("focus steals foreground");
        assert!(focus.contains("background_foreground_unavailable"));
        assert_eq!(flight_denial(Some(&background), "scroll"), None);
        assert_eq!(flight_denial(Some(&background), "press_key"), None);
        assert_eq!(flight_denial(Some(&background), "wait"), None);
    }

    #[test]
    fn guide_withholds_every_mutation() {
        let guide = flight(false, ComputerFlightMode::Guide);
        let scroll = flight_denial(Some(&guide), "scroll").expect("mutation is withheld");
        assert!(scroll.contains("guide_mutation_withheld"));
        let click = flight_denial(Some(&guide), "click").expect("mutation is withheld");
        assert!(click.contains("guide_mutation_withheld"));
        assert_eq!(flight_denial(Some(&guide), "computer_find"), None);
    }
}
