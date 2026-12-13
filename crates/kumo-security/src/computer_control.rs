//! Computer-use control lock: single holder, park/wake, epoch generations,
//! and the observation ledger shared by `kumo-server` (HTTP takeover) and
//! `kumo-agent` (tool dispatch gate).
//!
//! Binding contract (Phase C §4): the lock is injected as
//! `Option<Arc<ComputerControl>>` in both places; `None` means the build
//! did not wire computer control and every computer-surface call must fail
//! closed. One instance is shared — two instances would make the lock
//! meaningless.
//!
//! All state lives in memory: a takeover is a runtime fact, not a durable
//! decision (no store table in this slice). Every holder transition is
//! logged; the server additionally emits a `ComputerSessionChanged` event.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::{DateTime, Utc};
use kumo_proto::{ComputerControlHolder, ComputerLastAction};
use tokio::sync::Notify;

// NOTE: this crate has no `tracing` dependency (and its Cargo.toml is
// outside this slice's ownership), so holder transitions are logged by the
// caller (`kumo-server` session manager) instead of here.

/// One successful state observation (from `get_window_state` /
/// `get_desktop_state` / `verify_state` structured output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub pid: u32,
    pub window_id: i64,
    /// Driver `ui_tree_revision` (never `snapshot_id` — that changes on
    /// every read and proves nothing).
    pub ui_tree_revision: u64,
    pub at: DateTime<Utc>,
}

impl Observation {
    /// Observation stamped at the current instant.
    pub fn now(pid: u32, window_id: i64, ui_tree_revision: u64) -> Self {
        Self {
            pid,
            window_id,
            ui_tree_revision,
            at: Utc::now(),
        }
    }
}

/// Result of a `take` / `hand_back` toggle call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TakeoverChange {
    /// The holder actually changed.
    pub applied: bool,
    /// The same `request_id` was already processed; nothing changed.
    pub replayed: bool,
    pub holder: ComputerControlHolder,
}

/// Verdict of `wait_until_free`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clearance {
    /// Control is (again) with the bot at this epoch.
    Granted { epoch: u64 },
    /// The session was stopped while waiting (or before starting).
    Stopped { generation: u64 },
}

/// RAII parked-call counter: created by
/// [`ComputerControl::note_parked`], decrements on drop.
pub struct ParkedGuard {
    inner: Arc<Mutex<HashMap<String, BotControl>>>,
    bot_id: String,
}

impl Drop for ParkedGuard {
    fn drop(&mut self) {
        let mut guard = lock_inner(&self.inner);
        if let Some(entry) = guard.get_mut(&self.bot_id) {
            entry.parked_calls = entry.parked_calls.saturating_sub(1);
        }
    }
}

#[derive(Debug)]
struct BotControl {
    holder: ComputerControlHolder,
    /// Bumped on every take/hand-back transition.
    epoch: u64,
    /// Bumped by `stop`; waiters observe the change and report `Stopped`.
    generation: u64,
    /// The single remembered replay key (last processed request id).
    last_request_id: Option<String>,
    holder_since: Option<Instant>,
    needs_fresh_read: bool,
    parked_calls: u32,
    observation: Option<Observation>,
    desktop_fingerprint: Option<u64>,
    last_action: Option<ComputerLastAction>,
    last_driver_ok_at: Option<Instant>,
    notify: Arc<Notify>,
}

impl Default for BotControl {
    fn default() -> Self {
        Self {
            holder: ComputerControlHolder::Bot,
            epoch: 0,
            generation: 0,
            last_request_id: None,
            holder_since: None,
            needs_fresh_read: false,
            parked_calls: 0,
            observation: None,
            desktop_fingerprint: None,
            last_action: None,
            last_driver_ok_at: None,
            notify: Arc::new(Notify::new()),
        }
    }
}

fn is_replay(entry: &BotControl, request_id: &str) -> bool {
    !request_id.is_empty() && entry.last_request_id.as_deref() == Some(request_id)
}

fn lock_inner(
    inner: &Mutex<HashMap<String, BotControl>>,
) -> std::sync::MutexGuard<'_, HashMap<String, BotControl>> {
    inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Per-bot computer control records, created lazily on first use.
pub struct ComputerControl {
    inner: Arc<Mutex<HashMap<String, BotControl>>>,
}

impl Default for ComputerControl {
    fn default() -> Self {
        Self::new()
    }
}

impl ComputerControl {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn entry<'a>(bots: &'a mut HashMap<String, BotControl>, bot_id: &str) -> &'a mut BotControl {
        bots.entry(bot_id.to_string()).or_default()
    }

    pub fn holder(&self, bot_id: &str) -> ComputerControlHolder {
        let guard = lock_inner(&self.inner);
        guard
            .get(bot_id)
            .map(|entry| entry.holder)
            .unwrap_or(ComputerControlHolder::Bot)
    }

    pub fn epoch(&self, bot_id: &str) -> u64 {
        let guard = lock_inner(&self.inner);
        guard.get(bot_id).map(|entry| entry.epoch).unwrap_or(0)
    }

    pub fn generation(&self, bot_id: &str) -> u64 {
        let guard = lock_inner(&self.inner);
        guard.get(bot_id).map(|entry| entry.generation).unwrap_or(0)
    }

    pub fn holder_since(&self, bot_id: &str) -> Option<Instant> {
        let guard = lock_inner(&self.inner);
        guard.get(bot_id).and_then(|entry| entry.holder_since)
    }

    pub fn parked_calls(&self, bot_id: &str) -> u32 {
        let guard = lock_inner(&self.inner);
        guard
            .get(bot_id)
            .map(|entry| entry.parked_calls)
            .unwrap_or(0)
    }

    pub fn needs_fresh_read(&self, bot_id: &str) -> bool {
        let guard = lock_inner(&self.inner);
        guard
            .get(bot_id)
            .map(|entry| entry.needs_fresh_read)
            .unwrap_or(false)
    }

    /// Take control for the user (`Bot -> User`). Only the first caller
    /// transitions; a repeat with the same `request_id` is a replay.
    pub fn take(&self, bot_id: &str, request_id: &str) -> TakeoverChange {
        let mut applied = false;
        let mut replayed = false;
        let holder = {
            let mut guard = lock_inner(&self.inner);
            let entry = Self::entry(&mut guard, bot_id);
            if is_replay(entry, request_id) {
                replayed = true;
                entry.holder
            } else {
                entry.last_request_id = Some(request_id.to_string());
                if entry.holder == ComputerControlHolder::Bot {
                    entry.holder = ComputerControlHolder::User;
                    entry.epoch += 1;
                    entry.holder_since = Some(Instant::now());
                    applied = true;
                }
                entry.holder
            }
        };
        TakeoverChange {
            applied,
            replayed,
            holder,
        }
    }

    /// Hand control back to the bot (`User -> Bot`). Sets the fresh-read
    /// flag: the first mutation after hand-back must be refused until a
    /// successful observation lands.
    pub fn hand_back(&self, bot_id: &str, request_id: &str) -> TakeoverChange {
        let mut replayed = false;
        let (applied, holder, notify) = {
            let mut guard = lock_inner(&self.inner);
            let entry = Self::entry(&mut guard, bot_id);
            if is_replay(entry, request_id) {
                replayed = true;
                (false, entry.holder, entry.notify.clone())
            } else {
                entry.last_request_id = Some(request_id.to_string());
                if entry.holder == ComputerControlHolder::User {
                    entry.holder = ComputerControlHolder::Bot;
                    entry.epoch += 1;
                    entry.holder_since = Some(Instant::now());
                    entry.needs_fresh_read = true;
                    (true, entry.holder, entry.notify.clone())
                } else {
                    (false, entry.holder, entry.notify.clone())
                }
            }
        };
        if applied {
            notify.notify_waiters();
        }
        TakeoverChange {
            applied,
            replayed,
            holder,
        }
    }

    /// Mark one in-flight bot call as parked; the returned guard decrements
    /// the counter when the call proceeds or is cancelled.
    pub fn note_parked(&self, bot_id: &str) -> ParkedGuard {
        {
            let mut guard = lock_inner(&self.inner);
            Self::entry(&mut guard, bot_id).parked_calls += 1;
        }
        ParkedGuard {
            inner: Arc::clone(&self.inner),
            bot_id: bot_id.to_string(),
        }
    }

    /// Record a successful observation; clears the fresh-read flag.
    pub fn note_observation(&self, bot_id: &str, obs: Observation) {
        let mut guard = lock_inner(&self.inner);
        let entry = Self::entry(&mut guard, bot_id);
        entry.observation = Some(obs);
        entry.needs_fresh_read = false;
    }

    pub fn observation(&self, bot_id: &str) -> Option<Observation> {
        let guard = lock_inner(&self.inner);
        guard
            .get(bot_id)
            .and_then(|entry| entry.observation.clone())
    }

    /// Drop the stored observation + desktop fingerprint (boot sweep and
    /// session teardown: a stale slot must never validate a later action).
    pub fn clear_observation(&self, bot_id: &str) {
        let mut guard = lock_inner(&self.inner);
        if let Some(entry) = guard.get_mut(bot_id) {
            entry.observation = None;
            entry.desktop_fingerprint = None;
        }
    }

    pub fn note_desktop_fingerprint(&self, bot_id: &str, fp: u64) {
        let mut guard = lock_inner(&self.inner);
        Self::entry(&mut guard, bot_id).desktop_fingerprint = Some(fp);
    }

    /// Record a successful desktop-scoped read (`get_desktop_state`):
    /// stores the frame fingerprint and clears the fresh-read flag. The
    /// window-scoped [`Self::note_observation`] cannot express this (it
    /// requires pid/window), so desktop reads get their own path — this
    /// is the §4.4 fresh-read clearing for desktop targets.
    pub fn note_desktop_observation(&self, bot_id: &str, fingerprint: u64) {
        let mut guard = lock_inner(&self.inner);
        let entry = Self::entry(&mut guard, bot_id);
        entry.desktop_fingerprint = Some(fingerprint);
        entry.needs_fresh_read = false;
    }

    /// Record a successful desktop-scoped read that carried no
    /// comparable fingerprint (imageless payload, no stable structured
    /// fields): clears the fresh-read flag only. No fingerprint is
    /// stored, and any existing baseline stays untouched — inventing
    /// one would poison the §6.2 frame comparison.
    pub fn note_desktop_ok(&self, bot_id: &str) {
        let mut guard = lock_inner(&self.inner);
        Self::entry(&mut guard, bot_id).needs_fresh_read = false;
    }

    pub fn desktop_fingerprint(&self, bot_id: &str) -> Option<u64> {
        let guard = lock_inner(&self.inner);
        guard
            .get(bot_id)
            .and_then(|entry| entry.desktop_fingerprint)
    }

    pub fn note_action(&self, bot_id: &str, action: ComputerLastAction) {
        let mut guard = lock_inner(&self.inner);
        Self::entry(&mut guard, bot_id).last_action = Some(action);
    }

    pub fn last_action(&self, bot_id: &str) -> Option<ComputerLastAction> {
        let guard = lock_inner(&self.inner);
        guard
            .get(bot_id)
            .and_then(|entry| entry.last_action.clone())
    }

    /// Note one successful driver call (liveness source for the DTO).
    pub fn note_driver_ok(&self, bot_id: &str) {
        let mut guard = lock_inner(&self.inner);
        Self::entry(&mut guard, bot_id).last_driver_ok_at = Some(Instant::now());
    }

    pub fn last_driver_ok_at(&self, bot_id: &str) -> Option<Instant> {
        let guard = lock_inner(&self.inner);
        guard.get(bot_id).and_then(|entry| entry.last_driver_ok_at)
    }

    /// Park while the user holds control. Returns `Granted` once the bot
    /// holds control again (with the then-current epoch), or `Stopped`
    /// when the session generation moved (stop). Cancellation is the
    /// caller's `tokio::select!` concern — this future knows no token.
    pub async fn wait_until_free(&self, bot_id: &str, _admitted_epoch: u64) -> Clearance {
        let start_generation = self.generation(bot_id);
        loop {
            let (notify, verdict) = {
                let mut guard = lock_inner(&self.inner);
                let entry = Self::entry(&mut guard, bot_id);
                let notify = entry.notify.clone();
                let verdict = if entry.generation != start_generation {
                    Some(Clearance::Stopped {
                        generation: entry.generation,
                    })
                } else if entry.holder == ComputerControlHolder::Bot {
                    Some(Clearance::Granted { epoch: entry.epoch })
                } else {
                    None
                };
                (notify, verdict)
            };
            if let Some(verdict) = verdict {
                return verdict;
            }
            // Register for notification BEFORE re-checking is unnecessary
            // here: `notify_waiters` has no permit memory, so enable the
            // Notified future first, then re-check under the lock.
            let mut notified = Box::pin(notify.notified());
            let _ = notified.as_mut().enable();
            let (still_parked, generation_now, epoch_now) = {
                let guard = lock_inner(&self.inner);
                match guard.get(bot_id) {
                    Some(entry) => (
                        entry.holder == ComputerControlHolder::User
                            && entry.generation == start_generation,
                        entry.generation,
                        entry.epoch,
                    ),
                    None => (false, start_generation, _admitted_epoch),
                }
            };
            if !still_parked {
                return if generation_now != start_generation {
                    Clearance::Stopped {
                        generation: generation_now,
                    }
                } else {
                    Clearance::Granted { epoch: epoch_now }
                };
            }
            let _parked = self.note_parked(bot_id);
            notified.await;
        }
    }

    /// Forget a bot's control record entirely (bot deleted): observation,
    /// holder, epoch/generation and liveness stamps all go away so no
    /// per-bot state outlives the bot. Parked waiters for a forgotten bot
    /// observe an absent entry as granted-by-default on their next wake
    /// check; deletion tears the session down first, so no waiter should
    /// normally be parked here.
    pub fn forget(&self, bot_id: &str) {
        let mut guard = lock_inner(&self.inner);
        guard.remove(bot_id);
    }

    /// Stop the session: bump the generation (parked calls wake with
    /// `Stopped`) and return control to the bot so a later restart starts
    /// from a clean holder.
    pub fn stop(&self, bot_id: &str) {
        let notify = {
            let mut guard = lock_inner(&self.inner);
            let entry = Self::entry(&mut guard, bot_id);
            entry.generation += 1;
            entry.holder = ComputerControlHolder::Bot;
            entry.holder_since = None;
            entry.needs_fresh_read = false;
            entry.notify.clone()
        };
        notify.notify_waiters();
    }
}

// ---------------------------------------------------------------------------
// Sensitive form target classification (pure; consumed by the agent gate)
// ---------------------------------------------------------------------------

/// Whether writing to an element target needs the bot's secret line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity {
    Normal,
    Sensitive,
}

/// Element metadata from the pre-action `get_window_state` elements list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementMeta {
    /// `<snapshot_id>:N` driver element token.
    pub element_token: String,
    /// UIA role (`Edit`, `Button`, ...).
    pub role: String,
    pub name: Option<String>,
    /// Driver `is_password` flag on the element row.
    pub is_password: bool,
}

const SENSITIVE_NAME_PATTERNS: &[&str] = &[
    "password",
    "şifre",
    "parola",
    "pin",
    "cvv",
    "kart numarası",
    "card number",
    "security code",
];

/// Classify a form target from its pre-action metadata. The driver's own
/// `is_password` flag wins; name patterns are only the second signal.
pub fn classify_form_target(meta: &ElementMeta) -> Sensitivity {
    if meta.is_password {
        return Sensitivity::Sensitive;
    }
    if let Some(name) = &meta.name {
        // Turkish-aware fold: `to_lowercase()` maps 'İ' (U+0130) to
        // "i\u{307}", so "ŞİFRE" never contains "şifre" — fold İ→i first.
        let lowered = name.replace(['İ', 'I'], "i").to_lowercase();
        if SENSITIVE_NAME_PATTERNS
            .iter()
            .any(|pattern| lowered.contains(pattern))
        {
            return Sensitivity::Sensitive;
        }
    }
    Sensitivity::Normal
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::ComputerControlOutcome;

    fn action(tool: &str) -> ComputerLastAction {
        ComputerLastAction {
            action_id: "call_1".into(),
            tool: tool.into(),
            outcome: ComputerControlOutcome::Unverified,
            delivery: None,
            at: "2026-12-12T00:00:00Z".into(),
            detail: None,
        }
    }

    #[test]
    fn takeover_take_replays_same_request_id() {
        let control = ComputerControl::new();
        let first = control.take("bot_1", "req-1");
        assert!(first.applied);
        assert!(!first.replayed);
        assert_eq!(first.holder, ComputerControlHolder::User);

        // Same id again: replay, no state change, epoch frozen.
        let epoch = control.epoch("bot_1");
        let second = control.take("bot_1", "req-1");
        assert!(!second.applied);
        assert!(second.replayed);
        assert_eq!(second.holder, ComputerControlHolder::User);
        assert_eq!(control.epoch("bot_1"), epoch);
    }

    #[test]
    fn takeover_single_holder() {
        let control = ComputerControl::new();
        let first = control.take("bot_1", "req-1");
        assert!(first.applied);
        // A second, different request cannot take what the user already
        // holds: applied stays false (the server answers 200, not 409).
        let second = control.take("bot_1", "req-2");
        assert!(!second.applied);
        assert!(!second.replayed);
        assert_eq!(second.holder, ComputerControlHolder::User);
        assert_eq!(control.holder("bot_1"), ComputerControlHolder::User);
    }

    #[test]
    fn hand_back_sets_needs_fresh_read() {
        let control = ComputerControl::new();
        control.take("bot_1", "req-1");
        let epoch_before = control.epoch("bot_1");

        let back = control.hand_back("bot_1", "req-2");
        assert!(back.applied);
        assert_eq!(back.holder, ComputerControlHolder::Bot);
        assert!(control.needs_fresh_read("bot_1"));
        assert_eq!(control.epoch("bot_1"), epoch_before + 1);

        // A successful observation clears the flag.
        control.note_observation(
            "bot_1",
            Observation {
                pid: 10,
                window_id: 20,
                ui_tree_revision: 99,
                at: Utc::now(),
            },
        );
        assert!(!control.needs_fresh_read("bot_1"));
        assert_eq!(control.observation("bot_1").unwrap().ui_tree_revision, 99);
    }

    #[test]
    fn hand_back_replay_does_not_bump_epoch_twice() {
        let control = ComputerControl::new();
        control.take("bot_1", "req-1");
        let first = control.hand_back("bot_1", "req-2");
        assert!(first.applied);
        let epoch = control.epoch("bot_1");
        let second = control.hand_back("bot_1", "req-2");
        assert!(!second.applied);
        assert!(second.replayed);
        assert_eq!(control.epoch("bot_1"), epoch);
        // Hand-back while already the bot's: applied stays false.
        let third = control.hand_back("bot_1", "req-3");
        assert!(!third.applied);
        assert!(!third.replayed);
    }

    #[tokio::test]
    async fn wait_until_free_parks_until_hand_back() {
        let control = Arc::new(ComputerControl::new());
        control.take("bot_1", "req-1");
        let admitted = control.epoch("bot_1");

        let c2 = Arc::clone(&control);
        let parked = tokio::spawn(async move { c2.wait_until_free("bot_1", admitted).await });

        // The waiter parks (counter rises) and stays parked.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(control.parked_calls("bot_1"), 1);
        assert!(!parked.is_finished());

        control.hand_back("bot_1", "req-2");
        let clearance = tokio::time::timeout(std::time::Duration::from_secs(2), parked)
            .await
            .expect("waiter wakes after hand-back")
            .unwrap();
        assert_eq!(
            clearance,
            Clearance::Granted {
                epoch: control.epoch("bot_1")
            }
        );
        assert_eq!(control.parked_calls("bot_1"), 0, "guard dropped after wake");
    }

    #[tokio::test]
    async fn wait_until_free_grants_immediately_when_bot_holds() {
        let control = ComputerControl::new();
        let clearance = control.wait_until_free("bot_1", 0).await;
        assert_eq!(clearance, Clearance::Granted { epoch: 0 });
    }

    #[tokio::test]
    async fn stop_wakes_parked_waiter_with_stopped() {
        let control = Arc::new(ComputerControl::new());
        control.take("bot_1", "req-1");
        let c2 = Arc::clone(&control);
        let parked = tokio::spawn(async move { c2.wait_until_free("bot_1", 1).await });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(control.parked_calls("bot_1"), 1);

        control.stop("bot_1");
        let clearance = tokio::time::timeout(std::time::Duration::from_secs(2), parked)
            .await
            .expect("waiter wakes on stop")
            .unwrap();
        assert!(matches!(clearance, Clearance::Stopped { generation: 1 }));
        assert_eq!(control.holder("bot_1"), ComputerControlHolder::Bot);
    }

    #[test]
    fn parked_guard_counts_and_releases() {
        let control = ComputerControl::new();
        let guard = control.note_parked("bot_1");
        assert_eq!(control.parked_calls("bot_1"), 1);
        drop(guard);
        assert_eq!(control.parked_calls("bot_1"), 0);
    }

    #[test]
    fn ledger_round_trips_action_fingerprint_and_liveness() {
        let control = ComputerControl::new();
        control.note_action("bot_1", action("click"));
        assert_eq!(control.last_action("bot_1").unwrap().tool, "click");
        control.note_desktop_fingerprint("bot_1", 4242);
        assert_eq!(control.desktop_fingerprint("bot_1"), Some(4242));
        assert!(control.last_driver_ok_at("bot_1").is_none());
        control.note_driver_ok("bot_1");
        assert!(control.last_driver_ok_at("bot_1").is_some());
        // Bots are independent ledgers.
        assert_eq!(control.holder("other"), ComputerControlHolder::Bot);
        assert!(control.last_action("other").is_none());
    }

    #[tokio::test]
    async fn forget_drops_the_bot_record() {
        let control = ComputerControl::new();
        control.take("bot_1", "r1");
        control.note_observation("bot_1", Observation::now(1, 2, 3));
        control.note_driver_ok("bot_1");
        control.forget("bot_1");
        assert_eq!(control.holder("bot_1"), ComputerControlHolder::Bot);
        assert!(control.observation("bot_1").is_none());
        assert!(control.last_driver_ok_at("bot_1").is_none());
        assert_eq!(control.epoch("bot_1"), 0);
        // Forgetting an unknown bot is a no-op, never a panic.
        control.forget("bot_1");
        control.forget("never_seen");
    }

    #[test]
    fn desktop_observation_clears_fresh_read_without_a_window() {
        let control = ComputerControl::new();
        control.take("bot_1", "r1");
        control.hand_back("bot_1", "r2");
        assert!(control.needs_fresh_read("bot_1"));
        control.note_desktop_observation("bot_1", 777);
        assert!(!control.needs_fresh_read("bot_1"));
        assert_eq!(control.desktop_fingerprint("bot_1"), Some(777));
        assert!(
            control.observation("bot_1").is_none(),
            "no window observation invented"
        );
    }

    #[test]
    fn classify_form_target_uses_password_flag_then_name() {
        let normal = ElementMeta {
            element_token: "snap:1".into(),
            role: "Edit".into(),
            name: Some("Search".into()),
            is_password: false,
        };
        assert_eq!(classify_form_target(&normal), Sensitivity::Normal);

        let password_flag = ElementMeta {
            is_password: true,
            ..normal.clone()
        };
        assert_eq!(classify_form_target(&password_flag), Sensitivity::Sensitive);

        for name in ["Password", "ŞİFRE", "card number", "Security Code"] {
            let meta = ElementMeta {
                name: Some(name.into()),
                ..normal.clone()
            };
            assert_eq!(
                classify_form_target(&meta),
                Sensitivity::Sensitive,
                "{name}"
            );
        }
    }
}
