//! Adaptive settle probe for `computer_act` steps.
//!
//! `kumo_computer::settle::wait_for_settle` owns the *timing* policy (per
//! action class: first-change budget, quiet window, cap) and takes an
//! injected [`ChangeProbe`]. This module is that probe over the driver's own
//! `list_windows` enumeration: one light poll per tick, comparing the
//! middleware revision map + window title — the same trick
//! `wait_for_change` uses (`wait_scroll::light_poll`), reused here instead of
//! duplicated, so a settle never costs a tree walk.

use async_trait::async_trait;
use kumo_computer::settle::{ChangeProbe, ProbeOutcome};

use super::wait_scroll::{light_poll, LightPollState, LightProbe};
use super::{result_text_joined, ComputerMiddlewareState, RawDriverInvoker};

/// One settle probe bound to a window, its driver invoker and the middleware
/// revision cache.
pub(super) struct WindowChangeProbe<'a> {
    state: &'a ComputerMiddlewareState,
    invoker: &'a mut dyn RawDriverInvoker,
    pid: u32,
    window_id: i64,
    /// Small-counter revision the settle baseline was taken at
    /// (`state.latest_small_revision`): an unseen or moved raw value means
    /// the tree changed.
    baseline_revision: Option<u64>,
    poll: LightPollState,
    /// Number of ticks actually spent at the driver (reported to the read-cost
    /// counters by the caller, which owns the `&mut` state).
    pub(super) polls: u64,
    /// A takeover refusal observed mid-settle. The settle loop cannot abort
    /// on its own (`ChangeProbe::poll` returns an outcome, not an error), so
    /// it is recorded here and the caller stops the batch after the wait
    /// instead of pretending the picture settled.
    pub(super) refusal: Option<String>,
}

impl<'a> WindowChangeProbe<'a> {
    pub(super) fn new(
        state: &'a ComputerMiddlewareState,
        invoker: &'a mut dyn RawDriverInvoker,
        pid: u32,
        window_id: i64,
    ) -> Self {
        Self {
            baseline_revision: state.latest_small_revision(pid, window_id),
            state,
            invoker,
            pid,
            window_id,
            poll: LightPollState::default(),
            polls: 0,
            refusal: None,
        }
    }
}

#[async_trait]
impl ChangeProbe for WindowChangeProbe<'_> {
    async fn poll(&mut self) -> ProbeOutcome {
        self.polls += 1;
        match light_poll(
            self.state,
            self.invoker,
            self.pid,
            self.window_id,
            self.baseline_revision,
            &mut self.poll,
        )
        .await
        {
            Ok(LightProbe::Unchanged) => ProbeOutcome::Unchanged,
            Ok(LightProbe::Changed(revision)) => ProbeOutcome::Changed(revision),
            Ok(LightProbe::Unavailable) => ProbeOutcome::Unavailable,
            Err(refusal) => {
                if self.refusal.is_none() {
                    self.refusal = Some(result_text_joined(&refusal));
                }
                // An unobservable picture is never reported as a quiet one.
                ProbeOutcome::Unavailable
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use serde_json::{json, Value};

    use super::super::{
        execute_computer_tool_with_route, ComputerMiddlewareState, RawDriverInvoker,
    };

    #[derive(Default)]
    struct ListDriver {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        windows: Arc<Mutex<Vec<Value>>>,
    }

    impl ListDriver {
        fn new(windows: Vec<Value>) -> Self {
            Self {
                windows: Arc::new(Mutex::new(windows)),
                ..Self::default()
            }
        }

        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl RawDriverInvoker for ListDriver {
        async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
            self.calls
                .lock()
                .unwrap()
                .push((tool_name.to_string(), args));
            if tool_name == "list_windows" {
                let windows = self.windows.lock().unwrap().clone();
                return Ok(json!({
                    "content": [{ "type": "text", "text": "windows" }],
                    "structuredContent": { "windows": windows },
                    "isError": false
                }));
            }
            Ok(json!({ "content": [{ "type": "text", "text": "ok" }], "isError": false }))
        }

        fn check_takeover(&self, _tool_name: &str) -> Option<String> {
            None
        }
    }

    fn window_entry(raw_revision: u64, title: &str) -> Value {
        json!({
            "pid": 7700,
            "window_id": 132144,
            "title": title,
            "class_name": "Notepad",
            "ui_tree_revision": raw_revision,
        })
    }

    /// The settle probe is a `list_windows` tick, never a tree walk: a
    /// mutation that moves the window revision settles with light polls only,
    /// and the read-cost counters show exactly that.
    #[tokio::test]
    async fn settle_after_a_mutation_polls_list_windows_and_counts_light_ticks() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        // A moving window: the revision the driver reports keeps changing,
        // which is the "the tree moved" signal the settle waits for.
        let driver = ListDriver::new(vec![window_entry(1797123428894416, "Notes")]);
        let mut invoker = driver;

        let res = execute_computer_tool_with_route(
            &mut state,
            &mut invoker,
            "computer_act",
            json!({
                "window": { "pid": 7700, "window_id": 132144 },
                "steps": [{ "verb": "wait", "wait_ms": 0 }]
            }),
            false,
            None,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false, "{res}");
        // A `wait` step is the Read class: no settle poll at all.
        assert_eq!(
            invoker
                .calls()
                .iter()
                .filter(|(name, _)| name == "list_windows")
                .count(),
            0,
            "a read step must not settle"
        );
        assert_eq!(state.last_read_cost().light_polls, 0);

        let mut invoker = ListDriver::new(vec![window_entry(1797123428899999, "Notes")]);
        let res = execute_computer_tool_with_route(
            &mut state,
            &mut invoker,
            "computer_act",
            json!({
                "window": { "pid": 7700, "window_id": 132144 },
                "steps": [{ "verb": "click", "target": "650,560" }]
            }),
            false,
            None,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false, "{res}");
        let settle_ticks = invoker
            .calls()
            .iter()
            .filter(|(name, _)| name == "list_windows")
            .count();
        assert!(
            settle_ticks >= 1,
            "a mutation settles with at least one list_windows tick: {:?}",
            invoker.calls()
        );
        assert!(
            state.last_read_cost().light_polls >= 1,
            "settle ticks are light polls: {:?}",
            state.last_read_cost()
        );
        assert_eq!(
            state.last_read_cost().full_tree_reads,
            1,
            "one consolidated re-read, no per-tick walk: {:?}",
            state.last_read_cost()
        );
    }
}
