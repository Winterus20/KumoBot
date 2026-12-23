//! Adaptive settle: wait exactly as long as the action type justifies.
//!
//! The Phase-0 bug this replaces is the "early read trap": a fixed short read
//! after a mutation saw the old tree, the executor concluded "no change", and
//! the next step fired against a stale picture. The rule here is per action
//! class:
//!
//! | class | behaviour |
//! |---|---|
//! | [`SettleClass::Read`] / [`SettleClass::Focus`] | no wait at all (`cap_ms` 0) |
//! | [`SettleClass::Scroll`] | poll for a change, 200 ms cap |
//! | [`SettleClass::Mutate`] | wait up to 800 ms for the first change, then 120 ms quiet, 1100 ms cap |
//! | [`SettleClass::MutateWithLoading`] | wait up to 1500 ms for the first change, same quiet rule, 1800 ms cap (spinner/load) |
//!
//! The probe is injected, so this module never captures the screen itself and
//! never sleeps past the cap.

use std::time::Duration;

use async_trait::async_trait;

use crate::flight::{step_class, StepClass};
use crate::normalize::{same_name, verb_key};

/// Poll interval for [`wait_for_settle`].
pub const SETTLE_POLL_MS: u64 = 100;

/// How much settling a verb needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleClass {
    /// Reads nothing changed; do not wait.
    Read,
    /// A scroll repaints but the tree usually changes at most once.
    Scroll,
    /// Focusing may raise a dialog; a short cap only.
    Focus,
    /// A mutation: wait for the first change, then a quiet window.
    Mutate,
    /// A mutation that starts a load (spinner, page navigation).
    MutateWithLoading,
}

/// The numbers behind one settle class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettlePlan {
    /// How long to wait for the **first** change before giving up (0 = the
    /// class expects no change at all).
    pub first_change_budget_ms: u64,
    /// How long the picture must stay unchanged after the last change for the
    /// settle to count as done (0 = a single change is enough).
    pub quiet_ms: u64,
    /// Hard ceiling; the wait never outlives it.
    pub cap_ms: u64,
}

/// Classify one verb.
pub fn settle_class(verb: &str, loading_hint: bool) -> SettleClass {
    let key = verb_key(verb);
    if same_name(&key, "scroll") {
        return SettleClass::Scroll;
    }
    if same_name(&key, "focus") {
        return SettleClass::Focus;
    }
    if step_class(verb) == StepClass::Read {
        return SettleClass::Read;
    }
    if loading_hint {
        return SettleClass::MutateWithLoading;
    }
    SettleClass::Mutate
}

/// The plan for one class.
pub fn settle_plan(class: SettleClass) -> SettlePlan {
    match class {
        SettleClass::Read | SettleClass::Focus => SettlePlan {
            first_change_budget_ms: 0,
            quiet_ms: 0,
            cap_ms: 0,
        },
        SettleClass::Scroll => SettlePlan {
            first_change_budget_ms: 200,
            quiet_ms: 0,
            cap_ms: 200,
        },
        SettleClass::Mutate => SettlePlan {
            first_change_budget_ms: 800,
            quiet_ms: 120,
            cap_ms: 1100,
        },
        SettleClass::MutateWithLoading => SettlePlan {
            first_change_budget_ms: 1500,
            quiet_ms: 120,
            cap_ms: 1800,
        },
    }
}

/// One observation of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// Nothing moved since the last poll.
    Unchanged,
    /// Something moved; the value is the new revision/tick the probe saw.
    Changed(u64),
    /// The probe cannot see the picture right now (capture down, window gone).
    Unavailable,
}

/// The injected picture probe (`LocalObserver` implements this for real).
#[async_trait]
pub trait ChangeProbe: Send {
    /// One poll of the current picture.
    async fn poll(&mut self) -> ProbeOutcome;
}

/// What one settle wait actually did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettleReport {
    /// Number of polls that reported a change.
    pub changes: u32,
    /// Milliseconds spent waiting (never exceeds the plan's cap).
    pub waited_ms: u64,
    /// True only when the plan's own settle condition was met.
    pub settled: bool,
    /// True when the probe was used at all (false for a no-wait plan).
    pub probe_used: bool,
}

/// Poll `probe` until the plan's settle condition is met or the cap expires.
///
/// A `cap_ms` of 0 returns immediately: the class expects no change, so waiting
/// would only slow the turn down.
pub async fn wait_for_settle(probe: &mut dyn ChangeProbe, plan: &SettlePlan) -> SettleReport {
    if plan.cap_ms == 0 {
        return SettleReport {
            changes: 0,
            waited_ms: 0,
            settled: true,
            probe_used: false,
        };
    }

    let mut report = SettleReport {
        changes: 0,
        waited_ms: 0,
        settled: false,
        probe_used: true,
    };
    let mut last_change_at = 0u64;

    loop {
        match probe.poll().await {
            ProbeOutcome::Unchanged => {}
            ProbeOutcome::Changed(_) => {
                report.changes = report.changes.saturating_add(1);
                last_change_at = report.waited_ms;
            }
            ProbeOutcome::Unavailable => {
                // Not a settle: the caller must not treat an unobservable
                // picture as a quiet one.
                return report;
            }
        }

        if report.changes > 0 && report.waited_ms >= last_change_at.saturating_add(plan.quiet_ms) {
            report.settled = true;
            return report;
        }
        if report.changes == 0 && report.waited_ms >= plan.first_change_budget_ms {
            return report;
        }
        if report.waited_ms >= plan.cap_ms {
            return report;
        }

        let remaining = plan.cap_ms.saturating_sub(report.waited_ms);
        let step = SETTLE_POLL_MS.min(remaining).max(1);
        tokio::time::sleep(Duration::from_millis(step)).await;
        report.waited_ms = report.waited_ms.saturating_add(step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ScriptedProbe {
        script: Vec<ProbeOutcome>,
        polls: usize,
    }

    impl ScriptedProbe {
        fn new(script: Vec<ProbeOutcome>) -> Self {
            Self { script, polls: 0 }
        }
    }

    #[async_trait]
    impl ChangeProbe for ScriptedProbe {
        async fn poll(&mut self) -> ProbeOutcome {
            self.polls += 1;
            self.script
                .get(self.polls - 1)
                .copied()
                .unwrap_or(ProbeOutcome::Unchanged)
        }
    }

    #[test]
    fn classes_follow_the_verb_and_the_loading_hint() {
        assert_eq!(settle_class("get_window_state", false), SettleClass::Read);
        assert_eq!(settle_class("wait", true), SettleClass::Read);
        assert_eq!(settle_class("focus", false), SettleClass::Focus);
        assert_eq!(settle_class("scroll", true), SettleClass::Scroll);
        assert_eq!(settle_class("click", false), SettleClass::Mutate);
        assert_eq!(settle_class("type_text", false), SettleClass::Mutate);
        assert_eq!(
            settle_class("click", true),
            SettleClass::MutateWithLoading,
            "a loading hint upgrades a mutation"
        );
        assert_eq!(
            settle_class("get_window_state", true),
            SettleClass::Read,
            "a loading hint never makes a read wait"
        );
    }

    #[test]
    fn plans_carry_the_documented_numbers() {
        assert_eq!(settle_plan(SettleClass::Read).cap_ms, 0);
        assert_eq!(settle_plan(SettleClass::Focus).cap_ms, 0);
        let scroll = settle_plan(SettleClass::Scroll);
        assert_eq!(scroll.cap_ms, 200);
        let mutate = settle_plan(SettleClass::Mutate);
        assert_eq!(mutate.first_change_budget_ms, 800);
        assert_eq!(mutate.quiet_ms, 120);
        assert_eq!(mutate.cap_ms, 1100);
        assert!(mutate.cap_ms > mutate.first_change_budget_ms);
        let loading = settle_plan(SettleClass::MutateWithLoading);
        assert_eq!(loading.first_change_budget_ms, 1500);
        assert_eq!(loading.quiet_ms, 120);
        assert_eq!(loading.cap_ms, 1800);
        assert!(loading.cap_ms > loading.first_change_budget_ms);
    }

    #[tokio::test]
    async fn late_change_before_budget_still_finishes_quiet_window() {
        let plan = SettlePlan {
            first_change_budget_ms: 60,
            quiet_ms: 30,
            cap_ms: 200,
        };
        let mut probe = ScriptedProbe::new(vec![
            ProbeOutcome::Unchanged,
            ProbeOutcome::Changed(42),
            ProbeOutcome::Unchanged,
        ]);

        let report = wait_for_settle(&mut probe, &plan).await;
        assert!(report.settled, "late change must finish quiet window within cap_ms");
        assert_eq!(report.changes, 1);
        assert!(report.waited_ms <= plan.cap_ms);
    }

    #[tokio::test]
    async fn a_change_then_quiet_counts_as_settled() {
        let plan = settle_plan(SettleClass::Mutate);
        let mut probe = ScriptedProbe::new(vec![ProbeOutcome::Changed(7)]);

        let report = wait_for_settle(&mut probe, &plan).await;
        assert!(report.settled);
        assert!(report.probe_used);
        assert_eq!(report.changes, 1);
        assert!(
            report.waited_ms >= plan.quiet_ms,
            "the quiet window must be honoured, waited {} ms",
            report.waited_ms
        );
        assert!(report.waited_ms <= plan.cap_ms, "never sleeps past the cap");
    }

    #[tokio::test]
    async fn a_silent_window_ends_at_the_first_change_budget() {
        // A tiny artificial plan keeps this test at ~60 ms instead of 800 ms.
        let plan = SettlePlan {
            first_change_budget_ms: 60,
            quiet_ms: 0,
            cap_ms: 60,
        };
        let mut probe = ScriptedProbe::new(Vec::new());

        let report = wait_for_settle(&mut probe, &plan).await;
        assert!(!report.settled, "an unchanged picture never counts as settled");
        assert_eq!(report.changes, 0);
        assert_eq!(report.waited_ms, 60);
        assert!(probe.polls <= 3, "the cap limits the poll count");
    }

    #[tokio::test]
    async fn an_unavailable_probe_is_never_reported_as_settled() {
        let plan = settle_plan(SettleClass::MutateWithLoading);
        let mut probe = ScriptedProbe::new(vec![ProbeOutcome::Unavailable]);

        let report = wait_for_settle(&mut probe, &plan).await;
        assert!(!report.settled);
        assert!(report.probe_used);
        assert_eq!(report.changes, 0);
        assert!(report.waited_ms < plan.cap_ms, "returns without burning the cap");
    }

    #[tokio::test]
    async fn no_wait_classes_do_not_poll() {
        for class in [SettleClass::Read, SettleClass::Focus] {
            let plan = settle_plan(class);
            let mut probe = ScriptedProbe::new(vec![ProbeOutcome::Changed(1)]);
            let report = wait_for_settle(&mut probe, &plan).await;
            assert!(report.settled, "nothing to settle is a settled picture");
            assert!(!report.probe_used);
            assert_eq!(probe.polls, 0);
            assert_eq!(report.waited_ms, 0);
        }
    }

    #[tokio::test]
    async fn scroll_stops_on_the_first_change() {
        let plan = settle_plan(SettleClass::Scroll);
        let mut probe = ScriptedProbe::new(vec![ProbeOutcome::Changed(3)]);

        let report = wait_for_settle(&mut probe, &plan).await;
        assert!(report.settled);
        assert_eq!(report.changes, 1);
        assert_eq!(report.waited_ms, 0, "no quiet window is configured for scroll");
    }
}
