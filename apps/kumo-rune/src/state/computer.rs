//! Computer-session state (Faz C §3/§4/§5): the proto snapshot per bot,
//! the takeover/stop state seam (the in-app controls are gone; the
//! system-wide desktop overlay owns them) and the live
//! frame poll. State changes arrive two ways and land in the same place
//! (`apply_computer_session`): the `ComputerSessionChanged` envelope
//! (state/events.rs) and the GET/start/takeover/stop responses the
//! worker forwards as `ComputerSessionLoaded`. Frames never ride an
//! envelope: they poll at the 500 ms contract cadence only while the
//! İş panel is visible, decode on this (poll) thread into RAM, and age
//! by the server-reported `age_ms` — the card can never say "canlı"
//! for a frame the server has not freshly backed.

use super::*;
use kumo_proto::{
    ComputerControlHolder, ComputerDecisionConfig, ComputerFlightConfig, ComputerFlightMode,
    ComputerMode, ComputerSessionState,
};

use crate::computer_labels;
use crate::computer_labels::{frame_state_for_age, ComputerFrameState};

/// Session snapshot poll cadence (poll seconds): state transitions also
/// arrive as envelopes, so the GET poll only has to learn the initial
/// snapshot, the NoDriver reason, and the server's on-GET
/// Disconnected computation (Faz C §3).
const COMPUTER_SESSION_POLL_SECS: f64 = 2.0;
/// Frame poll cadence: the server cache TTL (Faz C §3.1, 500 ms), so a
/// poll inside the window is a cache hit and the driver is not loaded
/// twice for one picture.
const COMPUTER_FRAME_POLL_SECS: f64 = 0.5;
/// Consecutive frame failures that stop the poll (Faz C §5.2): past
/// three, the card shows the failure with Yeniden dene instead of
/// hammering a dead endpoint every half second.
const COMPUTER_FRAME_MAX_ERRORS: u32 = 3;

/// Rows the bot panel's Denetim kaydı lists. The endpoint clamps to
/// `1..=1000`; this is the panel's reading budget, not a wire ceiling —
/// enough decisions to see a session's shape, few enough to stay one
/// glance.
pub const COMPUTER_AUDIT_LIMIT: u32 = 20;

/// Audit refresh cadence while the Bot tab is open: a decision a turn just
/// made appears without the user pressing anything, at a pace that cannot
/// be mistaken for live streaming.
const COMPUTER_AUDIT_POLL_SECS: f64 = 5.0;

/// Field slugs of the decision block's bound text drafts. They also ride
/// `BotEditState::focused_field`, so `sync_decision_edits` never rewrites
/// a field the user is typing in.
const DECISION_MODEL_FIELD: &str = "decision_model";
const DECISION_VAULT_KEY_FIELD: &str = "decision_vault_key";

/// Maximum number of bots whose decoded live frames and frame metadata
/// stay resident in RAM at once (the selected bot plus at most one
/// recently viewed bot).
const COMPUTER_FRAME_CACHE_MAX: usize = 2;

fn retain_capped_keys<V>(
    map: &mut HashMap<String, V>,
    priority: &[String],
    limit: usize,
) {
    if map.len() <= limit {
        return;
    }
    let mut keep: Vec<String> = Vec::with_capacity(limit);
    for id in priority {
        if map.contains_key(id) && !keep.iter().any(|k| k == id) && keep.len() < limit {
            keep.push(id.clone());
        }
    }
    if keep.len() < limit {
        let mut extras: Vec<String> = map
            .keys()
            .filter(|k| !keep.iter().any(|kept| kept == *k))
            .cloned()
            .collect();
        extras.sort();
        for id in extras {
            if keep.len() >= limit {
                break;
            }
            keep.push(id);
        }
    }
    map.retain(|k, _| keep.iter().any(|kept| kept == k));
}

fn frame_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else {
        "image/jpeg"
    }
}

impl AppState {
    /// The latest snapshot for `bot_id`, when one has landed.
    pub fn computer_session(&self, bot_id: &str) -> Option<&ComputerSessionDto> {
        self.computer_sessions.get(bot_id)
    }

    /// Whether the selected bot's session can be stopped right now: any
    /// active, starting, pending, or transiently disconnected session.
    /// The desktop overlay's stop `✕` and hardware `Esc` answer to the
    /// same state machine on the server; this gate guards the state
    /// seam's own stop request.
    pub fn computer_session_stoppable(&self, bot_id: &str) -> bool {
        self.computer_sessions.get(bot_id).is_some_and(|s| {
            matches!(
                s.state,
                ComputerSessionState::Starting
                    | ComputerSessionState::Ready
                    | ComputerSessionState::BotDriving
                    | ComputerSessionState::UserDriving
                    | ComputerSessionState::BotWaiting
                    | ComputerSessionState::LoginPending
                    | ComputerSessionState::ApprovalPending
                    | ComputerSessionState::Disconnected
            )
        })
    }

    /// Frame freshness for the card, from server-reported ages only:
    /// the polled frame meta wins, then the DTO's own frame info, then
    /// "no frame yet". A stopped poll (three failures) reads Failed.
    pub fn computer_frame_state(&self, bot_id: &str) -> ComputerFrameState {
        if self.computer_frame_poll_stopped.contains(bot_id) {
            return ComputerFrameState::Failed;
        }
        if let Some((_, age_ms, _, _)) = self.computer_frame_meta.get(bot_id) {
            return frame_state_for_age(Some(*age_ms));
        }
        match self
            .computer_sessions
            .get(bot_id)
            .and_then(|s| s.frame.as_ref())
        {
            Some(frame) => frame_state_for_age(Some(frame.age_ms)),
            None => ComputerFrameState::Waiting,
        }
    }

    /// The server-reported age behind [`Self::computer_frame_state`]:
    /// the polled frame meta wins, then the DTO's own frame info. The
    /// card pairs it with the frame state to close the picture past
    /// the stale window (`frame_image_closed`) without waiting for the
    /// session side to report Disconnected.
    pub fn computer_frame_age_ms(&self, bot_id: &str) -> Option<u64> {
        if let Some((_, age_ms, _, _)) = self.computer_frame_meta.get(bot_id) {
            return Some(*age_ms);
        }
        self.computer_sessions
            .get(bot_id)
            .and_then(|s| s.frame.as_ref())
            .map(|f| f.age_ms)
    }

    /// The last 204 frame reason (raw server token) for `bot_id`, when
    /// the newest frame answer carried one. The card maps it to
    /// Turkish beside the Waiting line, so an endless wait says why.
    pub fn computer_driver_reason(&self, bot_id: &str) -> Option<&str> {
        self.computer_driver_reason.get(bot_id).map(String::as_str)
    }

    /// Lands one session snapshot (envelope or HTTP response): clears
    /// the in-flight markers for that bot and drops the decoded frame
    /// when the new state owns no frame area, so a Disconnected or
    /// Stopped transition can never leave a stale picture on screen.
    ///
    /// A landed snapshot is a successful server answer, so the last
    /// action error clears with it — a stale error must never outlive
    /// the state it described (this is also what retires the English
    /// fail-start line once the DTO's Turkish reason has landed).
    ///
    /// The pending-takeover marker clears when the snapshot proves the
    /// flight settled: holder changed, OR the session left an active
    /// driving state (`BotDriving` from `Ready` while `holder` is still
    /// `Bot` must NOT clear a pending `Take`). An explicit
    /// `ComputerTakeoverSettled` from the worker also clears it
    /// unconditionally even when `applied: false`. A periodic GET that
    /// still names the same holder in the same state cannot prove the
    /// flight landed.
    pub fn apply_computer_session(&mut self, session: ComputerSessionDto) {
        let bot_id = session.bot_id.clone();
        self.computer_action_error.remove(&bot_id);
        let flight_settled = self.computer_sessions.get(&bot_id).is_some_and(|prev| {
            prev.holder != session.holder
                || (prev.state != session.state
                    && !matches!(session.state, ComputerSessionState::BotDriving))
        });
        if flight_settled {
            self.computer_pending_takeover.remove(&bot_id);
        }
        if !crate::computer_labels::session_shows_frame(session.state) {
            self.computer_frames.remove(&bot_id);
            self.computer_frame_meta.remove(&bot_id);
            self.computer_frame_in_flight.remove(&bot_id);
            self.computer_driver_reason.remove(&bot_id);
        }
        self.computer_sessions.insert(bot_id, session);
    }

    /// Asks the worker for one GET snapshot (single-flight per bot).
    pub fn load_computer_session(&mut self, bot_id: &str) {
        if !self.computer_loading.insert(bot_id.to_string()) {
            return;
        }
        self.computer_last_session_poll
            .insert(bot_id.to_string(), self.last_poll_secs);
        self.send_command(UiCommand::LoadComputerSession {
            bot_id: bot_id.to_string(),
        });
    }

    /// The takeover seam (Faz C §4.1): bot-held → take, human-held →
    /// hand back, always with a fresh request id (the server's replay
    /// key). No auto-return exists anywhere. The in-app buttons that
    /// used to press this are gone (the desktop overlay owns both
    /// controls); the seam stays the app's one state-machine path.
    pub fn toggle_computer_takeover(&mut self, bot_id: &str) {
        // Single-flight at the state seam: a press while a flight is
        // pending never sends a second takeover (the toggle also
        // disables itself, but the shortcut/double-click race lands
        // here, not in the view).
        if self.computer_pending_takeover.contains_key(bot_id) {
            return;
        }
        let Some(session) = self.computer_sessions.get(bot_id) else {
            return;
        };
        let action = match session.holder {
            Some(ComputerControlHolder::Bot) => ComputerTakeoverAction::Take,
            Some(ComputerControlHolder::User) => {
                crate::allow_foreground_activation();
                ComputerTakeoverAction::HandBack
            }
            // Unwired: no holder proven, nothing to take or hand back.
            None => return,
        };
        let request_id = format!("{}-{}", bot_id, self.next_id("takeover"));
        self.computer_pending_takeover
            .insert(bot_id.to_string(), action);
        self.send_command(UiCommand::ComputerTakeover {
            bot_id: bot_id.to_string(),
            request: ComputerTakeoverRequest { action, request_id },
        });
    }

    /// Durdur (Faz C §4.5): stops the session (which cancels the bot
    /// turn server-side). The stop controls are the desktop overlay's
    /// (`✕` and hardware `Esc` in its lock module), so no in-app button
    /// or key calls this any more; the state seam stays here.
    /// Tracked in `computer_stopping` (separate from `computer_loading`
    /// so periodic 2 s session GET polls never block the stop).
    pub fn stop_computer_session(&mut self, bot_id: &str) {
        if !self.computer_session_stoppable(bot_id) {
            return;
        }
        // Insert-guard (single-flight): a second press while a stop is
        // already in flight sends nothing.
        if !self.computer_stopping.insert(bot_id.to_string()) {
            return;
        }
        self.send_command(UiCommand::StopComputerSession {
            bot_id: bot_id.to_string(),
            request: ComputerStopRequest { reason: None },
        });
    }

    /// Yeniden dene after the frame poll stopped (Faz C §5.2): clears
    /// the failure bookkeeping and polls once now.
    pub fn retry_computer_frame(&mut self, bot_id: &str) {
        // Single-flight, like tick_computer's poll: a retry while a
        // frame poll is already unanswered sends no second one.
        if self.computer_frame_in_flight.contains(bot_id) {
            return;
        }
        self.computer_frame_errors.remove(bot_id);
        self.computer_frame_poll_stopped.remove(bot_id);
        self.computer_frame_in_flight.insert(bot_id.to_string());
        self.computer_last_frame_poll
            .insert(bot_id.to_string(), self.last_poll_secs);
        self.send_command(UiCommand::PollComputerFrame {
            bot_id: bot_id.to_string(),
        });
    }

    /// One successful frame answer (204, cache hit or fresh decode):
    /// the consecutive-failure counter and the poll stop reset. The
    /// contract counts *consecutive* failures (§5.2), so any success —
    /// not only a newly decoded picture — re-earns the full budget.
    fn note_computer_frame_success(&mut self, bot_id: &str) {
        self.computer_frame_errors.remove(bot_id);
        self.computer_frame_poll_stopped.remove(bot_id);
    }

    /// A landed frame poll: decodes new bytes (a repeated `seq` is a
    /// server cache hit — decode once, refresh the age only), keeps
    /// the last good picture on 204, and counts failures toward the
    /// three-strike poll stop. Decode runs here (poll thread), like
    /// the avatar photo cache, so the view only reads `rune::Image`s.
    /// Any landing releases the single-flight slot, success or not.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_computer_frame_loaded(
        &mut self,
        bot_id: String,
        seq: u64,
        age_ms: u64,
        width: u32,
        height: u32,
        bytes: Vec<u8>,
        driver_reason: Option<String>,
    ) {
        self.computer_frame_in_flight.remove(&bot_id);
        // The newest frame answer owns the 204 reason: a 204 stores
        // its token for the Waiting row; any later answer without one
        // (200/cache hit) clears it, so a stale reason never outlives
        // the picture it was waiting for.
        match driver_reason {
            Some(reason) if !reason.trim().is_empty() => {
                self.computer_driver_reason
                    .insert(bot_id.clone(), reason.trim().to_string());
            }
            _ => {
                self.computer_driver_reason.remove(&bot_id);
            }
        }
        if bytes.is_empty() {
            // 204: no new picture, but a successful answer — the
            // consecutive counter resets. The known picture's age
            // refreshes regardless of seq (the label may cross
            // canlı → stale honestly); with no known picture there is
            // no meta to age and Waiting stays Waiting.
            self.note_computer_frame_success(&bot_id);
            if let Some(meta) = self.computer_frame_meta.get_mut(&bot_id) {
                meta.1 = age_ms;
            }
            return;
        }
        let known = self
            .computer_frame_meta
            .get(&bot_id)
            .is_some_and(|meta| meta.0 == seq && self.computer_frames.contains_key(&bot_id));
        if known {
            // Server cache hit: a success for the consecutive counter
            // even though nothing was re-decoded.
            self.note_computer_frame_success(&bot_id);
            if let Some(meta) = self.computer_frame_meta.get_mut(&bot_id) {
                meta.1 = age_ms;
            }
            return;
        }
        if self.computer_image_cache.is_none() {
            self.computer_image_cache = Some(crate::avatar::photo::new_cache());
        }
        let decoded = {
            let cache = self.computer_image_cache.as_ref().expect("just set");
            let img = cache.load_mime(bytes.clone(), frame_mime(&bytes), width.max(1) as f32, 2.0);
            let ok = img.wait().is_ok() && img.error().is_none() && img.size().is_some();
            ok.then_some(img)
        };
        match decoded {
            Some(img) => {
                self.note_computer_frame_success(&bot_id);
                self.computer_frames.insert(bot_id.clone(), img);
                self.computer_frame_meta
                    .insert(bot_id.clone(), (seq, age_ms, width, height));
                self.trim_computer_frame_cache(Some(&bot_id));
            }
            None => self.note_computer_frame_failed(&bot_id),
        }
    }

    /// Caps `computer_frames` and `computer_frame_meta` at
    /// [`COMPUTER_FRAME_CACHE_MAX`], prioritizing `selected_bot` and
    /// `keep_extra`.
    pub(crate) fn trim_computer_frame_cache(&mut self, keep_extra: Option<&str>) {
        let mut priority = Vec::with_capacity(COMPUTER_FRAME_CACHE_MAX);
        if let Some(sel) = self.selected_bot.as_deref() {
            priority.push(sel.to_string());
        }
        if let Some(extra) = keep_extra {
            if !priority.iter().any(|k| k == extra) {
                priority.push(extra.to_string());
            }
        }
        retain_capped_keys(&mut self.computer_frames, &priority, COMPUTER_FRAME_CACHE_MAX);
        retain_capped_keys(
            &mut self.computer_frame_meta,
            &priority,
            COMPUTER_FRAME_CACHE_MAX,
        );
    }

    /// Evicts cached frames/meta for bots other than `selected_bot` and
    /// `prev_bot` when switching bots, keeping at most
    /// [`COMPUTER_FRAME_CACHE_MAX`] entries in RAM.
    pub(crate) fn evict_non_selected_computer_frames(&mut self, prev_bot: Option<&str>) {
        let mut keep: Vec<String> = Vec::with_capacity(COMPUTER_FRAME_CACHE_MAX);
        if let Some(sel) = self.selected_bot.as_deref() {
            keep.push(sel.to_string());
        }
        if let Some(prev) = prev_bot {
            if !keep.iter().any(|k| k == prev) && keep.len() < COMPUTER_FRAME_CACHE_MAX {
                keep.push(prev.to_string());
            }
        }
        self.computer_frames
            .retain(|k, _| keep.iter().any(|kept| kept == k));
        self.computer_frame_meta
            .retain(|k, _| keep.iter().any(|kept| kept == k));
    }

    /// One failed frame poll: counts toward the three-strike stop;
    /// the last good picture (if any) stays, honestly aged. The
    /// failure also releases the single-flight slot — the answer (or
    /// its absence) landed either way.
    pub fn note_computer_frame_failed(&mut self, bot_id: &str) {
        self.computer_frame_in_flight.remove(bot_id);
        let errors = self
            .computer_frame_errors
            .entry(bot_id.to_string())
            .or_insert(0);
        *errors += 1;
        if *errors >= COMPUTER_FRAME_MAX_ERRORS {
            self.computer_frame_poll_stopped.insert(bot_id.to_string());
        }
    }

    /// Poll-tick driver (called from `tick_live_avatars`, which runs
    /// every poll): keeps the selected bot's snapshot fresh while its
    /// mode is on, and polls frames only while the İş panel is visible
    /// (§5.1) — a hidden panel never captures the screen.
    pub fn tick_computer(&mut self, now_secs: f64) {
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        let mode_on = self
            .selected_bot_profile()
            .is_some_and(|b| b.computer.mode != ComputerMode::Off);
        if !mode_on || self.connection != ConnectionStatus::Live {
            return;
        }
        let due = self
            .computer_last_session_poll
            .get(&bot_id)
            .is_none_or(|last| now_secs - *last >= COMPUTER_SESSION_POLL_SECS);
        if due && !self.computer_loading.contains(&bot_id) {
            self.load_computer_session(&bot_id);
        }
        let panel_visible = self.right_panel_open && self.right_panel_tab == 1;
        if !panel_visible || self.computer_frame_poll_stopped.contains(&bot_id) {
            return;
        }
        let Some(session) = self.computer_sessions.get(&bot_id) else {
            return;
        };
        if !crate::computer_labels::session_shows_frame(session.state) {
            return;
        }
        // Single-flight, the session poll's pattern: while one frame
        // poll is unanswered no new one is produced, so a slow server
        // cannot accumulate an unbounded command tail at cadence.
        let frame_due = self
            .computer_last_frame_poll
            .get(&bot_id)
            .is_none_or(|last| now_secs - *last >= COMPUTER_FRAME_POLL_SECS);
        if frame_due && !self.computer_frame_in_flight.contains(&bot_id) {
            self.computer_frame_in_flight.insert(bot_id.clone());
            self.computer_last_frame_poll
                .insert(bot_id.clone(), now_secs);
            self.send_command(UiCommand::PollComputerFrame { bot_id });
        }
    }

    /// Fetch the selected bot's newest audit rows (`force` = the Yenile
    /// button and the poll tick, which must refetch even though the list
    /// already belongs to this bot). Single-flight: a request already in
    /// flight is never doubled. A failed list keeps its error line and is
    /// retried by the next due tick.
    pub fn request_computer_audit_load(&mut self, force: bool) {
        let Some(bot_id) = self.selected_bot.clone() else {
            self.computer_audit.clear();
            self.computer_audit_bot = None;
            self.computer_audit_loading = false;
            self.computer_audit_error = None;
            return;
        };
        if self.computer_audit_loading {
            return;
        }
        if !force
            && self.computer_audit_bot.as_deref() == Some(bot_id.as_str())
            && self.computer_audit_error.is_none()
        {
            return;
        }
        if self.computer_audit_bot.as_deref() != Some(bot_id.as_str()) {
            // Another bot's decisions are not this bot's evidence: drop
            // them before asking, so the panel never shows one bot's
            // history under another bot's name while the answer is due.
            self.computer_audit.clear();
        }
        self.computer_audit_bot = Some(bot_id.clone());
        self.computer_audit_loading = true;
        self.computer_audit_error = None;
        self.computer_audit_last_poll = self.last_poll_secs;
        self.send_command(UiCommand::LoadComputerAudit {
            bot_id,
            limit: COMPUTER_AUDIT_LIMIT,
        });
    }

    /// Audit refresh while the Bot tab is open (the panel is the only
    /// surface that lists the decisions). A closed panel or the İş tab asks
    /// the server for nothing; a bot switch in the open panel loads its own
    /// list on the first due tick.
    pub fn tick_computer_audit(&mut self, now_secs: f64) {
        if self.connection != ConnectionStatus::Live {
            return;
        }
        if !self.right_panel_open || self.right_panel_tab != 0 {
            return;
        }
        if self.selected_bot.is_none() || self.computer_audit_loading {
            return;
        }
        // A bot the list does not belong to yet is due immediately (a
        // switch must not wait a whole cadence to show its own decisions).
        let list_is_this_bot = self.computer_audit_bot.as_deref() == self.selected_bot.as_deref();
        if list_is_this_bot && now_secs - self.computer_audit_last_poll < COMPUTER_AUDIT_POLL_SECS {
            return;
        }
        self.request_computer_audit_load(true);
    }
}

/// What the Vault list says about the decision block's key name. The
/// block never guesses: `Missing` is only reachable once the list has
/// answered for this run, and the open action asks for it before the
/// block claims anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionKeyState {
    /// The list has never landed this run and nothing is in flight: the
    /// block knows nothing yet and says nothing.
    Unknown,
    /// A `SetVaultKey` from this block is in flight.
    Saving,
    /// The list is on its way.
    Loading,
    /// The key exists; the preview is the server's masked one.
    Saved { masked: String },
    /// A landed list answered and the key name is not in it.
    Missing,
    /// The list request failed before any list ever landed.
    Failed { message: String },
}

/// The decision layer's confidence gate, clamped to the band the proto
/// runtime accepts (`ComputerDecisionConfig::threshold` clamps the same
/// way, so a mis-stored value can never make the layer act on noise).
fn clamp_decision_threshold_pct(pct: u8) -> u8 {
    pct.clamp(50, 99)
}

impl AppState {
    /// The decision block's config as the section reads it: the stored
    /// `Some(..)`, or the proto defaults when the bot has never configured
    /// it (a fresh bot shows `gemini-decision-1` / `%85` / `gemini_decision`
    /// instead of empty fields).
    pub fn decision_config_draft(&self) -> ComputerDecisionConfig {
        self.bot_edit.computer.decision.clone().unwrap_or_default()
    }

    /// Seed the block's two bound text drafts from the stored config.
    /// Called by `sync_bot_edit`; a field the user is typing in keeps its
    /// text (its edit is the source of truth until the commit).
    pub(crate) fn sync_decision_edits(&mut self) {
        let config = self.decision_config_draft();
        if self.bot_edit.focused_field.as_deref() != Some(DECISION_MODEL_FIELD) {
            seed_decision_edit(&mut self.bot_edit.decision_model_edit, &config.model);
        }
        if self.bot_edit.focused_field.as_deref() != Some(DECISION_VAULT_KEY_FIELD) {
            seed_decision_edit(
                &mut self.bot_edit.decision_vault_key_edit,
                &config.vault_key,
            );
        }
    }

    /// The model draft is now the field being typed in.
    pub fn decision_model_typed(&mut self) {
        self.bot_edit.focused_field = Some(DECISION_MODEL_FIELD.to_string());
    }

    /// The vault-key-name draft is now the field being typed in.
    pub fn decision_vault_key_typed(&mut self) {
        self.bot_edit.focused_field = Some(DECISION_VAULT_KEY_FIELD.to_string());
    }

    /// Commit the model draft (Enter/blur). An empty id is refused with
    /// the dictionary's line and nothing is sent: `is_usable` needs a
    /// model, so storing an empty one would be a switch that cannot work.
    pub fn commit_decision_model(&mut self) {
        self.bot_edit.focused_field = None;
        let model = self.bot_edit.decision_model_edit.text.trim().to_string();
        if model.is_empty() {
            self.bot_edit.decision_error = Some(computer_labels::DECISION_MODEL_EMPTY.to_string());
            self.sync_decision_edits();
            return;
        }
        if self.decision_config_draft().model != model {
            self.bot_edit.decision_error = None;
            self.update_decision_config(|d| d.model = model);
            return;
        }
        self.bot_edit.decision_error = None;
        self.sync_decision_edits();
    }

    /// Commit the vault-key-name draft (Enter/blur), same rule as
    /// [`Self::commit_decision_model`].
    pub fn commit_decision_vault_key(&mut self) {
        self.bot_edit.focused_field = None;
        let key_name = self
            .bot_edit
            .decision_vault_key_edit
            .text
            .trim()
            .to_string();
        if key_name.is_empty() {
            self.bot_edit.decision_error =
                Some(computer_labels::DECISION_KEY_NAME_EMPTY.to_string());
            self.sync_decision_edits();
            return;
        }
        if self.decision_config_draft().vault_key != key_name {
            self.bot_edit.decision_error = None;
            self.update_decision_config(|d| d.vault_key = key_name);
            return;
        }
        self.bot_edit.decision_error = None;
        self.sync_decision_edits();
    }

    /// Master switch. Writing through `update_decision_config`
    /// materialises the config on first use (proto: `None` behaves exactly
    /// like `enabled: false`), so the user's model/threshold picks survive
    /// a later off/on instead of being rebuilt from the defaults.
    pub fn set_decision_enabled(&mut self, enabled: bool) {
        if self.decision_config_draft().enabled == enabled {
            return;
        }
        self.update_decision_config(|d| d.enabled = enabled);
    }

    /// Confidence-gate pick (state seam; the slider quantises 50..=99).
    /// A no-op value sends nothing, so a cancelled drag is silent.
    pub fn set_decision_threshold_pct(&mut self, pct: u8) {
        let clamped = clamp_decision_threshold_pct(pct);
        if self.decision_config_draft().threshold_pct == clamped {
            return;
        }
        self.update_decision_config(|d| d.threshold_pct = clamped);
    }

    /// The kit slider's seam (`f32` value, `done` on release/keyboard):
    /// rounds, clamps and ignores a non-finite or no-op value.
    pub fn set_decision_threshold_from_slider(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        let pct = value.round().clamp(50.0, 99.0) as u8;
        self.set_decision_threshold_pct(pct);
    }

    /// Open/close the "Karar modeli" sub-block. Opening asks the Vault
    /// list — the block's key state is the server's list, never a local
    /// guess — and a closed block asks nothing.
    pub fn toggle_decision_block(&mut self) {
        self.bot_edit.decision_open = !self.bot_edit.decision_open;
        if self.bot_edit.decision_open {
            self.request_vault_keys();
        }
    }

    /// Ask the worker for the Vault key list (single-flight through
    /// `vault_loading`, the flag the Settings pane's own load uses).
    pub fn request_vault_keys(&mut self) {
        if self.vault_loading {
            return;
        }
        self.vault_loading = true;
        self.send_command(UiCommand::LoadVaultKeys);
    }

    /// Save the block's API key into the Vault under the draft's key name.
    /// The value goes straight from the text draft into the one command
    /// and nowhere else: it never enters the profile, the audit log or the
    /// rendered tree (the field stays masked), and the landed save wipes
    /// the draft (`replace_text`, which also zeroes the old allocation).
    pub fn save_decision_api_key(&mut self) {
        if self.bot_edit.decision_key_saving {
            return;
        }
        // A name typed but not blurred yet commits first: the key must
        // land under the name the user is looking at, and the block's
        // saved-state lookup reads the stored draft.
        self.commit_decision_vault_key();
        let key_name = self.decision_config_draft().vault_key.trim().to_string();
        // A pasted key often carries a trailing newline; trimming here is
        // the only place the value is touched before it reaches the wire.
        let secret = self.bot_edit.decision_api_key_edit.text.trim().to_string();
        if key_name.is_empty() {
            self.bot_edit.decision_error =
                Some(computer_labels::DECISION_KEY_NAME_EMPTY.to_string());
            return;
        }
        if secret.is_empty() {
            self.bot_edit.decision_error = Some(computer_labels::DECISION_KEY_EMPTY.to_string());
            return;
        }
        self.bot_edit.decision_error = None;
        self.bot_edit.decision_key_saving = true;
        self.send_command(UiCommand::SetVaultKey {
            key_name,
            secret_value: secret,
        });
    }

    /// The Vault list's verdict on the block's key name. Absence is only
    /// claimed from a list that landed: an empty `vault_keys` before the
    /// first answer is not the same fact as "no such key".
    pub fn decision_key_state(&self) -> DecisionKeyState {
        if self.bot_edit.decision_key_saving {
            return DecisionKeyState::Saving;
        }
        let key_name = self.decision_config_draft().vault_key.trim().to_string();
        if !key_name.is_empty() {
            if let Some(entry) = self.vault_keys.iter().find(|k| k.key_name == key_name) {
                return DecisionKeyState::Saved {
                    masked: entry.masked_preview.clone(),
                };
            }
        }
        if self.vault_loading {
            return DecisionKeyState::Loading;
        }
        if !self.vault_keys_loaded {
            // Nothing has answered yet: an error is the only fact, and
            // "no key" would be an invented one.
            return match &self.vault_error {
                Some(message) => DecisionKeyState::Failed {
                    message: message.clone(),
                },
                None => DecisionKeyState::Unknown,
            };
        }
        // A landed list proved presence or absence; a later refresh
        // failing does not un-prove it (its error line belongs to the
        // Settings Vault pane's list).
        DecisionKeyState::Missing
    }

    /// One clamp-mutate-commit for the decision sub-struct, on the same
    /// whole-config draft path as every other pick in the section.
    fn update_decision_config(&mut self, change: impl FnOnce(&mut ComputerDecisionConfig)) {
        let mut cfg = self.computer_config_draft();
        let decision = cfg
            .decision
            .get_or_insert_with(ComputerDecisionConfig::default);
        change(decision);
        self.commit_computer_config(cfg);
    }

    /// The flight config as the section reads it: the stored `Some(..)`,
    /// or the proto default (Sürüş, no legacy dry-run) when the bot has
    /// never configured it. `None` on the wire means exactly this, so the
    /// chips start lit on Sürüş instead of on nothing.
    pub fn flight_config_draft(&self) -> ComputerFlightConfig {
        self.computer_config_draft().flight.unwrap_or_default()
    }

    /// One clamp-mutate-commit for the flight sub-struct, beside
    /// [`Self::update_decision_config`] and on the same whole-config
    /// draft path: every other field of the config (mode, permission,
    /// allowlist, decision) rides along untouched.
    pub fn update_flight_config(&mut self, change: impl FnOnce(&mut ComputerFlightConfig)) {
        let mut cfg = self.computer_config_draft();
        let flight = cfg.flight.get_or_insert_with(ComputerFlightConfig::default);
        change(flight);
        self.commit_computer_config(cfg);
    }

    /// A flight pick (state seam; the chips call this). `mode` is the
    /// writer of truth: picking a real mode clears the legacy `dry_run`
    /// flag, so a row stored before `mode` existed cannot keep reading
    /// Deneme after the user asked for Sürüş/Arka plan/Rehber. A no-op
    /// pick (the chip is already lit) sends nothing.
    pub fn set_flight_mode(&mut self, mode: ComputerFlightMode) {
        let current = self.flight_config_draft();
        if current.effective_mode() == mode && !current.dry_run {
            return;
        }
        self.update_flight_config(|f| {
            f.mode = mode;
            f.dry_run = false;
        });
    }
}

/// Rewrite one bound draft only when it actually differs (a same-value
/// seed must not reset the caret under a rebuild).
fn seed_decision_edit(edit: &mut TextEdit, value: &str) {
    if edit.text != value {
        edit.replace_text(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer_labels;
    use kumo_proto::{ComputerAppKind, ComputerDriverUnavailableReason};

    /// Minimal contract-shaped DTO (Faz C §2.2) through JSON so a new
    /// defaulted field on the C2 side cannot break this fixture.
    fn dto(bot_id: &str, state: &str, holder: &str) -> ComputerSessionDto {
        serde_json::from_value(serde_json::json!({
            "bot_id": bot_id,
            "server_id": "computer-aabbccdd",
            "state": state,
            "state_since": "2026-12-13T10:00:00Z",
            "mode": "computer",
            "driver": { "available": true, "identity_verified": true },
            "target": null,
            "targets": [],
            "holder": holder,
            "holder_since": null,
            "parked_calls": 0,
            "needs_fresh_read": false,
            "paused_turn_id": null,
            "frame": null,
            "liveness_age_ms": null,
            "last_action": null,
            "session_label": "kumo",
        }))
        .expect("contract-shaped session DTO parses")
    }

    fn app_with(session: ComputerSessionDto) -> AppState {
        let mut s = AppState::new();
        s.bots.push(kumo_proto::BotProfile {
            id: session.bot_id.clone(),
            name: "Alpha".to_string(),
            role: kumo_proto::BotRole::Primary,
            provider: kumo_proto::ProviderKind::OpenAiCompat,
            model: "demo".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: true,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            appearance: kumo_proto::BotAppearance::default(),
            computer: kumo_proto::ComputerConfig {
                mode: ComputerMode::Computer,
                ..Default::default()
            },
            created_at: "2026-12-13T09:00:00Z".to_string(),
            updated_at: "2026-12-13T09:00:00Z".to_string(),
        });
        s.selected_bot = Some(session.bot_id.clone());
        s.connection = ConnectionStatus::Live;
        s.apply_computer_session(session);
        s
    }

    #[test]
    fn no_frame_means_no_live_label() {
        // Faz C §10.4: frame:None renders Waiting, never "canlı".
        let s = app_with(dto("bot-1", "bot_driving", "bot"));
        assert_eq!(
            s.computer_frame_state("bot-1"),
            ComputerFrameState::Waiting,
            "no frame yet is said, not drawn live"
        );
        assert_eq!(
            computer_labels::frame_label(s.computer_frame_state("bot-1")),
            "İlk kare bekleniyor…"
        );
    }

    #[test]
    fn stale_frame_renders_its_real_age() {
        let mut s = app_with(dto("bot-1", "ready", "bot"));
        s.computer_frame_meta
            .insert("bot-1".to_string(), (7, 4_000, 960, 540));
        assert_eq!(
            computer_labels::frame_label(s.computer_frame_state("bot-1")),
            "Son kare 4 sn önce"
        );
        assert_eq!(
            s.computer_frame_state("bot-1"),
            ComputerFrameState::Stale { seconds: 4 }
        );
    }

    #[test]
    fn over_ten_seconds_closes_the_frame_area() {
        // Faz C §10.4/§5.2: past 10 s the session reads Disconnected
        // (server-side) and the frame area closes — the picture drops.
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.computer_frame_meta
            .insert("bot-1".to_string(), (7, 11_000, 960, 540));
        assert_eq!(
            s.computer_frame_state("bot-1"),
            ComputerFrameState::Waiting,
            "an 11 sn frame is no frame"
        );
        s.apply_computer_session(dto("bot-1", "disconnected", "bot"));
        assert!(s.computer_frames.is_empty());
        assert!(
            s.computer_frame_meta.is_empty(),
            "the stale picture is gone"
        );
        assert_eq!(
            computer_labels::session_state_label(ComputerSessionState::Disconnected),
            "Bağlantı koptu"
        );
    }

    #[test]
    fn takeover_toggles_action_and_marks_pending() {
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        // No cmd_tx in tests: send_command is a no-op sink, the pending
        // marker is the observable half of the toggle.
        s.toggle_computer_takeover("bot-1");
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take),
            "bot-held toggles to Devral"
        );
        s.apply_computer_session(dto("bot-1", "user_driving", "user"));
        assert!(
            s.computer_pending_takeover.is_empty(),
            "the landed snapshot clears the pending marker"
        );
        assert_eq!(
            computer_labels::button::HAND_BACK,
            "Ajana geri ver",
            "the dictionary keeps the overlay's wording"
        );
        s.toggle_computer_takeover("bot-1");
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::HandBack),
            "human-held toggles back to the agent"
        );
    }

    #[test]
    fn no_driver_session_carries_its_reason() {
        let mut raw = serde_json::to_value(dto("bot-1", "no_driver", "bot")).unwrap();
        raw["driver"] = serde_json::json!({
            "available": false,
            "reason": "missing_binary",
            "detail": "cua-driver bulunamadı",
        });
        let session: ComputerSessionDto = serde_json::from_value(raw).unwrap();
        let s = app_with(session);
        let driver = &s.computer_sessions["bot-1"].driver;
        assert_eq!(
            driver.reason,
            Some(ComputerDriverUnavailableReason::MissingBinary)
        );
        assert_eq!(
            computer_labels::driver_reason_label(driver.reason.unwrap()),
            "Sürücü yok: kurulu değil",
            "the card's reason line reads from the dictionary"
        );
        assert_eq!(driver.detail.as_deref(), Some("cua-driver bulunamadı"));
        assert!(
            !s.computer_session_stoppable("bot-1"),
            "a driverless session cannot be stopped into existence"
        );
    }

    #[test]
    fn uwp_target_is_flagged_for_the_card() {
        let mut raw = serde_json::to_value(dto("bot-1", "ready", "bot")).unwrap();
        raw["target"] = serde_json::json!({
            "pid": 42, "window_id": 7, "app_kind": "uwp",
            "bound_at": "2026-12-13T10:00:00Z",
        });
        let session: ComputerSessionDto = serde_json::from_value(raw).unwrap();
        assert!(computer_labels::target_is_uwp(
            session.target.expect("bound target").app_kind
        ));
        assert!(!computer_labels::target_is_uwp(ComputerAppKind::Desktop));
        assert_eq!(computer_labels::UWP_LINE, "UWP desteklenmiyor (ölçülmedi)");
    }

    #[test]
    fn three_frame_failures_stop_the_poll_until_retry() {
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.note_computer_frame_failed("bot-1");
        s.note_computer_frame_failed("bot-1");
        assert!(
            !s.computer_frame_poll_stopped.contains("bot-1"),
            "two failures do not stop the poll yet"
        );
        s.note_computer_frame_failed("bot-1");
        assert!(s.computer_frame_poll_stopped.contains("bot-1"));
        assert_eq!(
            s.computer_frame_state("bot-1"),
            ComputerFrameState::Failed,
            "the stopped poll reads as a failed frame, with Yeniden dene"
        );
        assert_eq!(
            computer_labels::frame_label(ComputerFrameState::Failed),
            "Kare çözülemedi"
        );
        s.retry_computer_frame("bot-1");
        assert!(!s.computer_frame_poll_stopped.contains("bot-1"));
        assert!(
            s.computer_frame_errors.is_empty(),
            "retry re-earns its own failures"
        );
    }

    /// Drains the test command channel counting one variant: the
    /// poll/toggle tests observe what `send_command` really produced.
    fn count_commands(rx: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>) -> (usize, usize) {
        let (mut frames, mut takeovers) = (0, 0);
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                UiCommand::PollComputerFrame { .. } => frames += 1,
                UiCommand::ComputerTakeover { .. } => takeovers += 1,
                _ => {}
            }
        }
        (frames, takeovers)
    }

    #[test]
    fn a_204_resets_the_consecutive_failure_counter() {
        // Faz C §5.2 counts *consecutive* failures: fail, fail, 204,
        // fail must not stop the poll — the 204 is a success.
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.computer_frame_meta
            .insert("bot-1".to_string(), (7, 4_000, 960, 540));
        s.note_computer_frame_failed("bot-1");
        s.note_computer_frame_failed("bot-1");
        assert_eq!(s.computer_frame_errors.get("bot-1"), Some(&2));
        // A 204 whose seq does not match the known picture still
        // refreshes its age and resets the counter.
        s.apply_computer_frame_loaded("bot-1".to_string(), 99, 500, 960, 540, Vec::new(), None);
        assert!(
            s.computer_frame_errors.is_empty(),
            "the 204 success re-earns the failure budget"
        );
        assert_eq!(
            s.computer_frame_meta.get("bot-1").map(|m| m.1),
            Some(500),
            "the age refreshed without a seq match"
        );
        s.note_computer_frame_failed("bot-1");
        assert_eq!(s.computer_frame_errors.get("bot-1"), Some(&1));
        assert!(
            !s.computer_frame_poll_stopped.contains("bot-1"),
            "fail, fail, 204, fail keeps the poll alive"
        );
    }

    #[test]
    fn pending_takeover_survives_a_same_holder_snapshot() {
        // A periodic GET that still names the old holder cannot prove
        // the flight landed: the pending marker (and its disabled
        // toggle) must survive it; only the holder change clears it.
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.toggle_computer_takeover("bot-1");
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take)
        );
        s.apply_computer_session(dto("bot-1", "bot_driving", "bot"));
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take),
            "a same-holder snapshot does not clear the flight"
        );
        s.apply_computer_session(dto("bot-1", "user_driving", "user"));
        assert!(
            s.computer_pending_takeover.is_empty(),
            "the holder change proves the landing"
        );
    }

    #[test]
    fn a_second_toggle_while_pending_sends_no_second_takeover() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.cmd_tx = Some(tx);
        s.toggle_computer_takeover("bot-1");
        s.toggle_computer_takeover("bot-1");
        let (_, takeovers) = count_commands(&mut rx);
        assert_eq!(takeovers, 1, "double-click sends exactly one Take");
    }

    #[test]
    fn queued_get_failure_keeps_pending_takeover_but_takeover_failure_clears_it() {
        // Regression: a GET poll queued before the toggle press lands
        // its failure after the press; that must not clear the pending
        // marker (a second press would send a second Take). Only the
        // takeover flight's own failure releases the toggle.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.cmd_tx = Some(tx);
        s.computer_loading.insert("bot-1".to_string());
        s.toggle_computer_takeover("bot-1");
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take)
        );
        s.apply_client_event(ClientEvent::ComputerSessionFailed {
            bot_id: "bot-1".to_string(),
            message: "get failed".to_string(),
            status: None,
            op: ComputerSessionOp::Load,
        });
        assert!(
            !s.computer_loading.contains("bot-1"),
            "the GET flight itself still ends"
        );
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take),
            "a queued GET failure does not clear the takeover flight"
        );
        s.toggle_computer_takeover("bot-1");
        let (_, takeovers) = count_commands(&mut rx);
        assert_eq!(takeovers, 1, "no second Take while the first is pending");
        s.apply_client_event(ClientEvent::ComputerSessionFailed {
            bot_id: "bot-1".to_string(),
            message: "take failed".to_string(),
            status: None,
            op: ComputerSessionOp::Takeover,
        });
        assert!(
            s.computer_pending_takeover.is_empty(),
            "the takeover's own failure releases the toggle"
        );
        s.toggle_computer_takeover("bot-1");
        let (_, takeovers) = count_commands(&mut rx);
        assert_eq!(takeovers, 1, "after the failure the toggle sends again");
    }

    #[test]
    fn retry_while_a_frame_poll_is_in_flight_sends_no_second_poll() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.cmd_tx = Some(tx);
        s.computer_frame_poll_stopped.insert("bot-1".to_string());
        s.computer_frame_errors.insert("bot-1".to_string(), 3);
        s.computer_frame_in_flight.insert("bot-1".to_string());
        s.retry_computer_frame("bot-1");
        let (frames, _) = count_commands(&mut rx);
        assert_eq!(frames, 0, "retry is single-flight like the poll tick");
        assert!(
            s.computer_frame_poll_stopped.contains("bot-1"),
            "the in-flight guard leaves the failure bookkeeping untouched"
        );
        // Once the flight lands, retry goes through again.
        s.note_computer_frame_failed("bot-1");
        s.retry_computer_frame("bot-1");
        let (frames, _) = count_commands(&mut rx);
        assert_eq!(frames, 1);
        assert!(!s.computer_frame_poll_stopped.contains("bot-1"));
    }

    #[test]
    fn tick_computer_polls_frames_only_with_the_panel_open_single_flight() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.cmd_tx = Some(tx);
        // Panel closed: the session poll runs, no frame poll exists.
        s.tick_computer(100.0);
        let (frames, _) = count_commands(&mut rx);
        assert_eq!(frames, 0, "a hidden panel never captures the screen");
        // Panel open on the İş tab: one frame poll goes out…
        s.right_panel_open = true;
        s.right_panel_tab = 1;
        s.tick_computer(101.0);
        let (frames, _) = count_commands(&mut rx);
        assert_eq!(frames, 1);
        assert!(s.computer_frame_in_flight.contains("bot-1"));
        // …and while it is unanswered, due ticks produce no second one.
        s.tick_computer(102.0);
        let (frames, _) = count_commands(&mut rx);
        assert_eq!(frames, 0, "single-flight: no tail behind a slow server");
        // The landing releases the slot; the next due tick polls again.
        s.apply_computer_frame_loaded("bot-1".to_string(), 1, 100, 960, 540, Vec::new(), None);
        assert!(!s.computer_frame_in_flight.contains("bot-1"));
        s.tick_computer(103.0);
        let (frames, _) = count_commands(&mut rx);
        assert_eq!(frames, 1);
    }

    #[test]
    fn unwired_holder_refuses_a_takeover_press() {
        // SEC-F4: `holder: None` (unwired) proves no holder — a stray
        // takeover press must not fabricate a Bot holder, and it sends
        // nothing to the server.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut raw = serde_json::to_value(dto("bot-1", "ready", "bot")).unwrap();
        raw["holder"] = serde_json::Value::Null;
        let session: ComputerSessionDto = serde_json::from_value(raw).unwrap();
        assert_eq!(session.holder, None);
        let mut s = app_with(session);
        s.cmd_tx = Some(tx);
        s.toggle_computer_takeover("bot-1");
        assert!(
            s.computer_pending_takeover.is_empty(),
            "an unwired press marks no flight"
        );
        let (_, takeovers) = count_commands(&mut rx);
        assert_eq!(takeovers, 0, "an unwired press sends no takeover");
        assert_eq!(computer_labels::CONTROL_UNWIRED_LINE, "Kontrol bağlı değil");
    }

    #[test]
    fn a_landed_snapshot_clears_the_stale_action_error() {
        // A successful DTO proves the current state; the previous
        // failure must not keep describing it.
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.computer_action_error
            .insert("bot-1".to_string(), "bayat hata".to_string());
        s.apply_computer_session(dto("bot-1", "bot_driving", "bot"));
        assert!(
            s.computer_action_error.is_empty(),
            "the landed snapshot clears the stale error"
        );
    }

    #[test]
    fn pending_takeover_clears_when_the_state_settles() {
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.toggle_computer_takeover("bot-1");
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take)
        );
        // Same holder, settled state (e.g. a stop landing): the
        // flight's premise is gone, so the marker clears with it.
        s.apply_computer_session(dto("bot-1", "ready", "bot"));
        assert!(
            s.computer_pending_takeover.is_empty(),
            "a state change settles the pending takeover"
        );
    }

    #[test]
    fn the_last_204_reason_is_kept_until_a_fresh_answer() {
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.apply_computer_frame_loaded(
            "bot-1".to_string(),
            3,
            500,
            960,
            540,
            Vec::new(),
            Some("no bound window".to_string()),
        );
        assert_eq!(s.computer_driver_reason("bot-1"), Some("no bound window"));
        assert_eq!(
            computer_labels::frame_reason_label(s.computer_driver_reason("bot-1").unwrap()),
            "Bağlı pencere yok",
            "the Waiting row shows the reason in Turkish"
        );
        // A fresh non-204 answer supersedes the reason.
        s.apply_computer_frame_loaded("bot-1".to_string(), 4, 120, 960, 540, vec![1, 2, 3], None);
        assert_eq!(s.computer_driver_reason("bot-1"), None);
    }

    #[test]
    fn a_409_driver_token_lands_as_one_turkish_error_line() {
        let mut s = app_with(dto("bot-1", "off", "bot"));
        s.apply_client_event(ClientEvent::ComputerSessionFailed {
            bot_id: "bot-1".to_string(),
            message: "driver unavailable: missing_binary".to_string(),
            status: Some(409),
            op: ComputerSessionOp::Load,
        });
        assert_eq!(
            s.computer_action_error.get("bot-1").map(String::as_str),
            Some("Sürücü bulunamadı"),
            "no raw English token beside the Turkish DTO reason"
        );
    }

    #[test]
    fn session_envelope_lands_in_apply_computer_session() {
        // The ComputerSessionChanged arm (events.rs) funnels here; the
        // envelope round-trip itself is proto's contract test.
        let mut s = AppState::new();
        s.apply_computer_session(dto("bot-9", "bot_waiting", "user"));
        let session = s.computer_session("bot-9").expect("snapshot stored");
        assert_eq!(session.state, ComputerSessionState::BotWaiting);
        assert_eq!(session.holder, Some(ComputerControlHolder::User));
        assert_eq!(
            computer_labels::TAKEOVER_WAITING_LINE,
            "Devralındı, bot bekliyor"
        );
    }

    #[test]
    fn takeover_settled_clears_pending_even_when_holder_and_state_unchanged() {
        let mut s = app_with(dto("bot-1", "ready", "bot"));
        s.toggle_computer_takeover("bot-1");
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take)
        );
        // Periodic GET seeing Ready -> BotDriving (holder still Bot) must
        // NOT prematurely clear pending takeover.
        s.apply_client_event(ClientEvent::ComputerSessionLoaded(dto(
            "bot-1",
            "bot_driving",
            "bot",
        )));
        assert_eq!(
            s.computer_pending_takeover.get("bot-1"),
            Some(&ComputerTakeoverAction::Take),
            "Ready -> BotDriving GET must not clear pending Take"
        );
        // Even if the takeover POST returns applied:false with identical
        // holder+state (e.g. desktop overlay already took control or replay),
        // ComputerTakeoverSettled ALWAYS releases the pending lock.
        s.apply_client_event(ClientEvent::ComputerTakeoverSettled {
            bot_id: "bot-1".to_string(),
            session: dto("bot-1", "bot_driving", "bot"),
        });
        assert!(
            s.computer_pending_takeover.is_empty(),
            "ComputerTakeoverSettled always clears pending_takeover"
        );
    }

    #[test]
    fn background_session_loading_does_not_block_stop() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.cmd_tx = Some(tx);
        // Background 2s poll in flight:
        s.load_computer_session("bot-1");
        assert!(s.computer_loading.contains("bot-1"));
        // Stop must still fire and mark computer_stopping separately:
        s.stop_computer_session("bot-1");
        assert!(s.computer_stopping.contains("bot-1"));
        let mut stops = 0;
        while let Ok(cmd) = rx.try_recv() {
            if matches!(cmd, UiCommand::StopComputerSession { .. }) {
                stops += 1;
            }
        }
        assert_eq!(stops, 1, "background GET loading must not drop stop");
        // Duplicate stop while stopping is still guarded:
        s.stop_computer_session("bot-1");
        let mut extra_stops = 0;
        while let Ok(cmd) = rx.try_recv() {
            if matches!(cmd, UiCommand::StopComputerSession { .. }) {
                extra_stops += 1;
            }
        }
        assert_eq!(extra_stops, 0);
        // Stop settling clears computer_stopping without dropping unrelated GET loading:
        s.apply_client_event(ClientEvent::ComputerStopSettled {
            bot_id: "bot-1".to_string(),
            session: dto("bot-1", "stopped", "bot"),
        });
        assert!(!s.computer_stopping.contains("bot-1"));
        assert!(s.computer_loading.contains("bot-1"));
    }

    #[test]
    fn the_audit_poll_runs_only_with_the_bot_tab_open_single_flight() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = app_with(dto("bot-1", "ready", "bot"));
        s.cmd_tx = Some(tx);
        s.last_poll_secs = 100.0;

        // Panel closed: the audit list asks the server for nothing.
        s.tick_computer_audit(100.0);
        assert!(rx.try_recv().is_err(), "a closed panel never polls");

        // The İş tab (index 1) is not the Bot tab: decisions are listed
        // only where the Bilgisayar section lives.
        s.right_panel_open = true;
        s.right_panel_tab = 1;
        s.tick_computer_audit(100.0);
        assert!(rx.try_recv().is_err(), "only the Bot tab lists decisions");

        // Bot tab: one request, carrying the panel's reading budget.
        s.right_panel_tab = 0;
        s.tick_computer_audit(100.0);
        match rx.try_recv().expect("the open Bot tab loads the list") {
            UiCommand::LoadComputerAudit { bot_id, limit } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(limit, COMPUTER_AUDIT_LIMIT);
            }
            _ => panic!("expected LoadComputerAudit"),
        }
        assert!(s.computer_audit_loading, "the list is marked in flight");
        assert_eq!(s.computer_audit_bot.as_deref(), Some("bot-1"));

        // While the answer is unanswered, a due tick sends no second one.
        s.tick_computer_audit(110.0);
        assert!(rx.try_recv().is_err(), "single-flight: no doubled request");

        // The landing releases the slot; the 5 s cadence still gates the
        // next refresh, so a poll tick loop cannot hammer the endpoint.
        s.computer_audit_loading = false;
        s.tick_computer_audit(103.0);
        assert!(rx.try_recv().is_err(), "the cadence has not elapsed yet");
        s.tick_computer_audit(105.0);
        assert!(
            matches!(rx.try_recv(), Ok(UiCommand::LoadComputerAudit { .. })),
            "5 s after the last request the list refreshes"
        );
    }

    #[test]
    fn the_audit_list_belongs_to_its_bot_and_refetches_on_a_bot_switch() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = app_with(dto("bot-1", "ready", "bot"));
        s.cmd_tx = Some(tx);
        s.computer_audit_bot = Some("bot-1".to_string());
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-1".to_string(),
            result: Ok(Vec::new()),
        });

        // A settled list for this bot is left in place.
        s.request_computer_audit_load(false);
        assert!(rx.try_recv().is_err(), "a loaded list is not refetched");

        // Yenile forces a refetch of the same bot.
        s.request_computer_audit_load(true);
        match rx.try_recv().expect("force refetches") {
            UiCommand::LoadComputerAudit { bot_id, .. } => assert_eq!(bot_id, "bot-1"),
            _ => panic!("expected LoadComputerAudit"),
        }

        // A bot switch makes the next load a different question, and the
        // previous bot's rows leave with it: the panel never shows one
        // bot's decisions under another bot's name.
        s.computer_audit_loading = false;
        s.computer_audit = vec![kumo_client::ComputerAuditEntry {
            decision: "auto_allow".to_string(),
            created_at: "2026-12-13T14:05:09+00:00".to_string(),
            ..Default::default()
        }];
        s.selected_bot = Some("bot-2".to_string());
        s.request_computer_audit_load(false);
        assert!(
            s.computer_audit.is_empty(),
            "another bot's decisions are not this bot's evidence"
        );
        match rx.try_recv().expect("a bot switch loads the new bot's list") {
            UiCommand::LoadComputerAudit { bot_id, .. } => assert_eq!(bot_id, "bot-2"),
            _ => panic!("expected LoadComputerAudit for the new bot"),
        }

        // An answer for the bot the panel no longer shows is dropped whole.
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-1".to_string(),
            result: Ok(Vec::new()),
        });
        assert!(
            s.computer_audit_loading,
            "a stale answer neither replaces the list nor clears the flight"
        );
        assert_eq!(
            s.computer_audit_bot.as_deref(),
            Some("bot-2"),
            "the panel keeps belonging to the selected bot"
        );
    }

    #[test]
    fn starting_and_disconnected_are_stoppable() {        for state in ["starting", "disconnected"] {
            let s = app_with(dto("bot-1", state, "bot"));
            assert!(
                s.computer_session_stoppable("bot-1"),
                "{state} must be stoppable"
            );
        }
        for state in ["off", "stopped", "no_driver"] {
            let s = app_with(dto("bot-1", state, "bot"));
            assert!(
                !s.computer_session_stoppable("bot-1"),
                "{state} must not be stoppable"
            );
        }
    }

    /// A demo state with one selected bot, so the decision block's draft
    /// path (profile -> draft -> commit) runs exactly as the panel drives it.
    fn decision_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        s
    }

    fn decision_draft(s: &AppState) -> kumo_proto::ComputerDecisionConfig {
        s.decision_config_draft()
    }

    #[test]
    fn the_decision_switch_commits_through_the_computer_draft_path() {
        let mut s = decision_state();
        let computer_before = s.computer_config_draft();
        assert!(
            computer_before.decision.is_none(),
            "a bot nobody configured carries no decision struct"
        );
        // The block still reads the proto defaults, so a fresh bot shows
        // the id, threshold and key name the runtime serves.
        let defaults = kumo_proto::ComputerDecisionConfig::default();
        assert_eq!(decision_draft(&s).model, defaults.model);
        assert_eq!(decision_draft(&s).threshold_pct, 85);
        assert_eq!(decision_draft(&s).vault_key, defaults.vault_key);
        assert!(!decision_draft(&s).enabled);

        s.set_decision_enabled(true);
        let draft = s.computer_config_draft();
        let decision = draft.decision.clone().expect("first pick materialises it");
        assert!(decision.enabled, "the switch's value lands in the draft");
        assert_eq!(decision.model, defaults.model);
        assert_eq!(decision.threshold_pct, defaults.threshold_pct);
        assert_eq!(decision.vault_key, defaults.vault_key);
        // Every other field of the section rides along untouched: the
        // decision layer is one sub-struct, not a second config path.
        assert_eq!(draft.mode, computer_before.mode);
        assert_eq!(draft.permission_level, computer_before.permission_level);
        assert_eq!(draft.browser_profile, computer_before.browser_profile);
        assert_eq!(draft.captcha_policy, computer_before.captcha_policy);
        assert_eq!(draft.approval_timeout_secs, computer_before.approval_timeout_secs);
        assert_eq!(draft.mcp_servers, computer_before.mcp_servers);
        assert_eq!(
            s.bot_edit.bot_pending_field.as_deref(),
            Some("computer"),
            "the commit rides the section's one pending key"
        );

        // Off keeps the picks: turning the layer back on later must not
        // silently rebuild it from the defaults.
        s.set_decision_threshold_pct(92);
        s.set_decision_enabled(false);
        let kept = s.computer_config_draft().decision.expect("still stored");
        assert!(!kept.enabled);
        assert_eq!(kept.threshold_pct, 92, "an off switch keeps the threshold");
    }

    #[test]
    fn decision_model_and_key_name_drafts_commit_only_real_values() {
        let mut s = decision_state();
        assert_eq!(
            s.bot_edit.decision_model_edit.text,
            kumo_proto::ComputerDecisionConfig::default().model,
            "the draft is seeded from the stored config"
        );

        s.bot_edit.decision_model_edit.replace_text(" gemini-decision-2 ");
        s.commit_decision_model();
        assert_eq!(
            decision_draft(&s).model, "gemini-decision-2",
            "a typed id commits trimmed"
        );
        assert!(s.bot_edit.decision_error.is_none());
        assert!(
            s.bot_edit.focused_field.is_none(),
            "the blur that commits releases the field for the next sync"
        );

        // An empty id is refused: `is_usable` needs a model, so storing
        // one would be a switch that cannot work.
        let kept = decision_draft(&s).model;
        s.bot_edit.decision_model_edit.replace_text("   ");
        s.commit_decision_model();
        assert_eq!(decision_draft(&s).model, kept, "nothing is committed");
        assert_eq!(
            s.bot_edit.decision_error.as_deref(),
            Some(computer_labels::DECISION_MODEL_EMPTY),
            "the refusal names the field in the dictionary's words"
        );
        assert_eq!(
            s.bot_edit.decision_model_edit.text, kept,
            "the empty draft is reseeded from the stored id"
        );

        s.bot_edit.decision_vault_key_edit.replace_text("kumo_decision");
        s.commit_decision_vault_key();
        assert_eq!(decision_draft(&s).vault_key, "kumo_decision");
        let kept_name = decision_draft(&s).vault_key;
        s.bot_edit.decision_vault_key_edit.replace_text("");
        s.commit_decision_vault_key();
        assert_eq!(decision_draft(&s).vault_key, kept_name);
        assert_eq!(
            s.bot_edit.decision_error.as_deref(),
            Some(computer_labels::DECISION_KEY_NAME_EMPTY)
        );
    }

    #[test]
    fn the_threshold_stays_inside_the_proto_band() {
        let mut s = decision_state();
        // The slider is clamped before it can reach the draft: below 50
        // acts on noise, above 99 never acts (the proto's own words).
        s.set_decision_threshold_from_slider(49.0);
        assert_eq!(decision_draft(&s).threshold_pct, 50);
        s.set_decision_threshold_from_slider(120.0);
        assert_eq!(decision_draft(&s).threshold_pct, 99);
        s.set_decision_threshold_from_slider(84.6);
        assert_eq!(decision_draft(&s).threshold_pct, 85, "the slider rounds");
        // A non-finite value and a no-op pick send nothing.
        let before = s.computer_config_draft();
        s.set_decision_threshold_from_slider(f32::NAN);
        assert_eq!(s.computer_config_draft(), before);
        s.set_decision_threshold_pct(85);
        assert_eq!(s.computer_config_draft(), before);

        // Our clamp and the proto's runtime clamp agree: a value stored
        // from anywhere else cannot make the layer act on noise.
        for stored in [1_u8, 49, 50, 85, 99, 100, 255] {
            let config = kumo_proto::ComputerDecisionConfig {
                threshold_pct: stored,
                ..Default::default()
            };
            let ours = kumo_proto::ComputerDecisionConfig {
                threshold_pct: clamp_decision_threshold_pct(stored),
                ..Default::default()
            };
            assert_eq!(
                ours.threshold(),
                config.threshold(),
                "{stored} clamps to the same probability the runtime uses"
            );
        }
    }

    #[test]
    fn the_decision_block_asks_the_vault_list_only_when_opened() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = decision_state();
        s.cmd_tx = Some(tx);
        assert!(!s.bot_edit.decision_open);
        // Closed: nothing is asked and nothing is claimed.
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Unknown,
            "an unasked list proves nothing"
        );
        assert!(rx.try_recv().is_err(), "a closed block asks nothing");

        s.toggle_decision_block();
        assert!(s.bot_edit.decision_open);
        match rx.try_recv().expect("opening asks the list") {
            UiCommand::LoadVaultKeys => {}
            _ => panic!("expected LoadVaultKeys"),
        }
        assert!(s.vault_loading, "the flight is marked");
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Loading,
            "an unanswered list is loading, never 'missing'"
        );

        // A second open gesture does not double the request.
        s.toggle_decision_block();
        assert!(!s.bot_edit.decision_open);
        s.toggle_decision_block();
        assert!(rx.try_recv().is_err(), "single-flight through vault_loading");
    }

    #[test]
    fn the_key_state_reads_the_vault_list_not_a_local_guess() {
        let mut s = decision_state();
        // Before any list ever landed, an error is the only fact — and
        // the block does not turn an empty local list into "no key".
        assert_eq!(s.decision_key_state(), DecisionKeyState::Unknown);
        s.apply_client_event(crate::state::ClientEvent::VaultKeysLoaded(Err(
            "bağlantı yok".to_string()
        )));
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Failed {
                message: "bağlantı yok".to_string()
            },
            "a failed first ask says it could not ask, not that the key is gone"
        );

        s.apply_client_event(crate::state::ClientEvent::VaultKeysLoaded(Ok(Vec::new())));
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Missing,
            "an answered empty list proves the key is absent"
        );

        let entry = kumo_proto::VaultKeyEntry {
            key_name: kumo_proto::ComputerDecisionConfig::default().vault_key,
            provider_hint: None,
            masked_preview: "AIza••••7c1f".to_string(),
            updated_at: "2026-12-15T09:00:00Z".to_string(),
        };
        s.apply_client_event(crate::state::ClientEvent::VaultKeysLoaded(Ok(vec![
            entry.clone()
        ])));
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Saved {
                masked: "AIza••••7c1f".to_string()
            },
            "the block shows the server's masked preview, never the value"
        );

        // A later refresh failing does not un-prove a landed list: the
        // last answer still stands (its error belongs to Settings' list).
        s.apply_client_event(crate::state::ClientEvent::VaultKeysLoaded(Err(
            "bağlantı yok".to_string()
        )));
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Saved {
                masked: "AIza••••7c1f".to_string()
            },
            "the landed presence survives a failed refresh"
        );
    }

    #[test]
    fn the_api_key_goes_to_the_vault_command_and_nowhere_else() {
        const SECRET: &str = "AIzaSyD-secret-value-9f1";
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = decision_state();
        s.cmd_tx = Some(tx);
        s.bot_edit.decision_api_key_edit.replace_text(SECRET);
        // The key name is what the profile stores; the value never is.
        let stored = serde_json::to_string(&s.computer_config_draft()).expect("draft serializes");
        assert!(
            !stored.contains(SECRET),
            "the secret never enters ComputerConfig"
        );
        assert!(
            !stored.contains("secret-value"),
            "not even a fragment of the key reaches the DTO"
        );
        assert_eq!(
            decision_draft(&s).vault_key,
            kumo_proto::ComputerDecisionConfig::default().vault_key
        );

        // Enter/Kaydet: one SetVaultKey carrying the name and the value —
        // the single place the value is allowed to travel.
        s.save_decision_api_key();
        match rx.try_recv().expect("the save asks the vault") {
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
        assert!(s.bot_edit.decision_key_saving);
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Saving,
            "the block says it is saving, not that the key exists"
        );

        // A second press while the first is in flight sends nothing.
        s.save_decision_api_key();
        assert!(rx.try_recv().is_err(), "single-flight");

        // The landed save wipes the draft: a secret is not kept in RAM
        // once the vault owns it.
        s.apply_client_event(crate::state::ClientEvent::VaultKeySaved(Ok(
            kumo_proto::VaultKeyEntry {
                key_name: kumo_proto::ComputerDecisionConfig::default().vault_key,
                provider_hint: None,
                masked_preview: "AIza••••7c1f".to_string(),
                updated_at: "2026-12-15T09:00:00Z".to_string(),
            },
        )));
        assert_eq!(s.bot_edit.decision_api_key_edit.text, "");
        assert!(!s.bot_edit.decision_key_saving);
        assert!(s.bot_edit.decision_error.is_none());

        // A refused save is that block's error line, and the draft stays
        // so the user can retry without pasting the key again.
        s.bot_edit.decision_api_key_edit.replace_text(SECRET);
        s.save_decision_api_key();
        match rx.try_recv().expect("the retry asks the vault again") {
            UiCommand::SetVaultKey {
                key_name,
                secret_value,
            } => {
                assert_eq!(key_name, "gemini_decision");
                assert_eq!(secret_value, SECRET);
            }
            _ => panic!("expected SetVaultKey for the retry"),
        }
        s.apply_client_event(crate::state::ClientEvent::VaultKeySaved(Err(
            "vault yazılamadı".to_string()
        )));
        assert_eq!(
            s.bot_edit.decision_error.as_deref(),
            Some("vault yazılamadı")
        );
        assert!(!s.bot_edit.decision_key_saving);
        assert_eq!(
            s.bot_edit.decision_api_key_edit.text, SECRET,
            "a failed save keeps the draft for the retry (still one slot only)"
        );

        // Empty input is refused before any command exists.
        s.bot_edit.decision_api_key_edit.replace_text("   ");
        s.save_decision_api_key();
        assert!(rx.try_recv().is_err(), "nothing to save sends nothing");
        assert_eq!(
            s.bot_edit.decision_error.as_deref(),
            Some(computer_labels::DECISION_KEY_EMPTY)
        );
    }

    #[test]
    fn a_key_name_typed_before_saving_is_the_name_the_key_lands_under() {
        const SECRET: &str = "AIzaSyD-secret-value-9f1";
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = decision_state();
        s.cmd_tx = Some(tx);
        s.bot_edit.decision_vault_key_edit.replace_text("kumo_decision");
        s.bot_edit.decision_api_key_edit.replace_text(SECRET);
        // The name field is still mid-typing (never blurred): the save
        // commits it first, so the key lands under the name on screen —
        // and the block's saved-state lookup reads the same stored name.
        s.save_decision_api_key();
        assert_eq!(decision_draft(&s).vault_key, "kumo_decision");
        // The name commit is one UpdateBot, the save one SetVaultKey.
        let mut saved_name = None;
        while let Ok(cmd) = rx.try_recv() {
            if let UiCommand::SetVaultKey { key_name, .. } = cmd {
                saved_name = Some(key_name);
            }
        }
        assert_eq!(
            saved_name.as_deref(),
            Some("kumo_decision"),
            "the typed name wins over the previously stored one"
        );
        assert!(s.bot_edit.decision_key_saving);
        with_key_named(&mut s, "kumo_decision", "AIza••••7c1f");
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Saving,
            "the flight still owns the state until it lands"
        );
        s.apply_client_event(crate::state::ClientEvent::VaultKeySaved(Ok(
            kumo_proto::VaultKeyEntry {
                key_name: "kumo_decision".to_string(),
                provider_hint: None,
                masked_preview: "AIza••••7c1f".to_string(),
                updated_at: "2026-12-15T09:00:00Z".to_string(),
            },
        )));
        assert_eq!(
            s.decision_key_state(),
            DecisionKeyState::Saved {
                masked: "AIza••••7c1f".to_string()
            },
            "the saved key is found under the same stored name"
        );
    }

    fn with_key_named(s: &mut AppState, name: &str, masked: &str) {
        s.apply_client_event(crate::state::ClientEvent::VaultKeysLoaded(Ok(vec![
            kumo_proto::VaultKeyEntry {
                key_name: name.to_string(),
                provider_hint: None,
                masked_preview: masked.to_string(),
                updated_at: "2026-12-15T09:00:00Z".to_string(),
            },
        ])));
    }

    #[test]
    fn a_rejected_computer_commit_rewinds_the_decision_drafts() {
        // The typed id shows before the server confirms it; a refusal must
        // put the stored id back in the field, not leave the rejected text
        // looking saved under a switch that refused it.
        let mut s = decision_state();
        s.bot_edit.decision_model_edit.replace_text("gemini-refused-1");
        s.commit_decision_model();
        let rejected = decision_draft(&s).model;
        assert_eq!(rejected, "gemini-refused-1");
        s.apply_client_event(crate::state::ClientEvent::BotUpdateFailed {
            field: Some("computer".to_string()),
            message: "model desteklenmiyor".to_string(),
        });
        assert_eq!(
            decision_draft(&s).model,
            kumo_proto::ComputerDecisionConfig::default().model,
            "the draft rolled back"
        );
        assert_eq!(
            s.bot_edit.decision_model_edit.text,
            kumo_proto::ComputerDecisionConfig::default().model,
            "and the field follows it"
        );
        assert_eq!(
            s.bot_edit.field_errors.get("computer").map(String::as_str),
            Some("model desteklenmiyor"),
            "the section's own error line carries the refusal"
        );
    }

    fn tiny_png_bytes() -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
            2,
            2,
            image::Rgb([200u8, 30, 30]),
        ));
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        img.write_with_encoder(encoder).expect("png encodes");
        png
    }

    fn bot_profile_with_id(id: &str) -> kumo_proto::BotProfile {
        kumo_proto::BotProfile {
            id: id.to_string(),
            name: id.to_string(),
            role: kumo_proto::BotRole::Worker,
            provider: kumo_proto::ProviderKind::OpenAiCompat,
            model: "demo".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: false,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            appearance: kumo_proto::BotAppearance::default(),
            computer: kumo_proto::ComputerConfig::default(),
            created_at: "2026-12-13T09:00:00Z".to_string(),
            updated_at: "2026-12-13T09:00:00Z".to_string(),
        }
    }

    #[test]
    fn computer_frame_cache_is_capped_at_two_and_evicts_on_bot_switch() {
        let mut s = app_with(dto("bot-1", "bot_driving", "bot"));
        s.bots.push(bot_profile_with_id("bot-2"));
        s.bots.push(bot_profile_with_id("bot-3"));

        let png = tiny_png_bytes();
        for (i, id) in ["bot-1", "bot-2", "bot-3"].iter().enumerate() {
            s.apply_computer_frame_loaded(
                (*id).to_string(),
                (i + 1) as u64,
                100,
                2,
                2,
                png.clone(),
                None,
            );
        }
        assert!(
            s.computer_frames.len() <= COMPUTER_FRAME_CACHE_MAX,
            "frames map stays capped at {} (got {})",
            COMPUTER_FRAME_CACHE_MAX,
            s.computer_frames.len()
        );
        assert!(
            s.computer_frame_meta.len() <= COMPUTER_FRAME_CACHE_MAX,
            "frame meta map stays capped at {} (got {})",
            COMPUTER_FRAME_CACHE_MAX,
            s.computer_frame_meta.len()
        );
        assert!(
            s.computer_frames.contains_key("bot-1"),
            "selected bot frame stays cached"
        );
        assert!(
            s.computer_frames.contains_key("bot-3"),
            "most recently loaded frame stays cached"
        );
        assert!(
            !s.computer_frames.contains_key("bot-2"),
            "older non-selected bot frame is evicted past the cap"
        );

        // Switching across bots evicts older non-selected bot frames immediately.
        s.select_bot("bot-2");
        assert!(
            s.computer_frames.contains_key("bot-1"),
            "previous bot remains warm for quick A<->B toggle"
        );
        s.select_bot("bot-3");
        assert!(
            !s.computer_frames.contains_key("bot-1"),
            "switching to bot-3 evicts bot-1 immediately"
        );
        assert!(!s.computer_frame_meta.contains_key("bot-1"));
    }
}
