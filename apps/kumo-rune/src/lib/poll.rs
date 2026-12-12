use super::*;
use crate::bot_panel;
use crate::worker::client_worker_loop;

/// Native worker host (unchanged): a dedicated thread owns a multi-thread
/// tokio runtime (KumoWsClient::new spawns a tokio task internally) and
/// blocks on the shared worker loop.
#[cfg(not(target_arch = "wasm32"))]
fn spawn_client_worker(
    cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
    ev_tx: Sender<ClientEvent>,
    base_url: String,
) {
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = ev_tx.send(ClientEvent::Failed(format!(
                    "tokio runtime kurulamadı: {e}"
                )));
                return;
            }
        };
        runtime.block_on(client_worker_loop(cmd_rx, ev_tx, base_url));
    });
}

/// Web worker host: wasm32 has no threads, so the worker loop runs as a task
/// on a current-thread runtime + LocalSet held in a thread-local. Rune's poll hook
/// drives the runtime once per frame (pump_client_worker), which keeps the
/// UiCommand / ClientEvent channels and the cadence the native thread
/// provided — poll_app drains events from the same inbox either way.
#[cfg(target_arch = "wasm32")]
fn spawn_client_worker(
    cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
    ev_tx: Sender<ClientEvent>,
    base_url: String,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ev_tx.send(ClientEvent::Failed(format!(
                "tokio runtime kurulamadı: {e}"
            )));
            return;
        }
    };
    let local = tokio::task::LocalSet::new();
    // spawn_local, not Runtime::spawn: the web client's futures are
    // deliberately !Send (browser promises and closures), which a
    // current-thread LocalSet accepts.
    local.spawn_local(client_worker_loop(cmd_rx, ev_tx, base_url));
    WASM_WORKER.with(|slot| *slot.borrow_mut() = Some((runtime, local)));
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static WASM_WORKER: std::cell::RefCell<
        Option<(tokio::runtime::Runtime, tokio::task::LocalSet)>,
    > = const { std::cell::RefCell::new(None) };
}

/// Advances the web worker by one scheduler pass. Called from poll_app on
/// wasm32 only; native has a real thread doing this continuously.
#[cfg(target_arch = "wasm32")]
fn pump_client_worker() {
    WASM_WORKER.with(|slot| {
        let slot = slot.borrow();
        if let Some((runtime, local)) = slot.as_ref() {
            runtime.block_on(local.run_until(async { tokio::task::yield_now().await }));
        }
    });
}

fn ensure_client(s: &mut AppState) {
    if s.client_started {
        return;
    }
    s.client_started = true;
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
    let (ev_tx, ev_rx) = std::sync::mpsc::channel::<ClientEvent>();
    s.cmd_tx = Some(cmd_tx);
    s.inbox_rx = Some(ev_rx);
    // The persisted base URL when rune-prefs.json had one (loaded
    // before ensure_client in poll_app), else the env/default seed
    // AppState::new put in daemon_base_url.
    spawn_client_worker(cmd_rx, ev_tx, s.daemon_base_url.clone());
}

/// Whether the reduced-motion busy-second rollover should force a
/// commit this poll: the displayed whole second changed across the
/// tick AND an avatar surface is on screen (the same surface gate as
/// the avatar tick commit). Pure so the gate is testable without a
/// running poll loop.
pub(super) fn busy_second_should_commit(
    before: Option<u64>,
    after: Option<u64>,
    on_avatar_surface: bool,
) -> bool {
    on_avatar_surface && before.is_some() && after != before
}

pub(super) fn poll_app(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    // Rune prefs load before the worker spawns so a saved base URL
    // is the URL the worker starts with (avatar-motion pattern).
    s.ensure_rune_prefs_loaded();
    ensure_client(s);
    s.ensure_header_model_prefs_loaded();
    s.flush_provider_model_cache();
    // Model lists come from disk first: the picker has rows on its first open
    // even while the daemon is still answering.
    s.ensure_provider_model_cache_loaded();
    s.ensure_avatar_motion_pref_loaded();
    // Persist drift from change points outside the settings lane
    // (panel/rail drag release, approval-mode segment) once, after
    // the drag ends — never mid-drag, never per frame when clean.
    s.persist_rune_prefs_if_changed();
    // Web: no worker thread exists, so the poll hook also drives the
    // current-thread runtime hosting the worker loop (see the wasm
    // spawn_client_worker). Native keeps its dedicated thread.
    #[cfg(target_arch = "wasm32")]
    pump_client_worker();
    let connection_before = s.connection;
    // The bot list and the selected bot arrive from the client. Their rows carry a
    // presence fade, but a transition only runs on an animated commit: without this
    // a first data load mounts every row in one frame (motion gate: pop-in/pop-out
    // on each bot row). Same pattern as the connection strip below.
    let bots_before = s.bots.len();
    let selected_before = s.selected_bot.clone();
    let mut changed = s.poll_client();
    if s.tick_header_effort_probe() {
        changed = true;
    }
    // The picker lives on the Chat tab only; leaving it closes the menu
    // (and any probe it was waiting on) instead of resurrecting it later.
    if s.tab != RailTab::Chat && s.header_model_menu_open {
        s.close_header_model_menu();
        changed = true;
    }
    // Bot editor autosave: fire the debounced commit when due, and keep
    // the panel's bridge TextEdits seeded from the draft strings.
    s.tick_bot_edit();
    if bot_panel::ensure_bot_edits(s) {
        changed = true;
    }
    // The connection strip (and the reconnect button it carries) is moved by data the
    // worker brought, not by input, and Rune lands an unprompted commit at once: the strip
    // used to mount in one frame (gate: `pop-in` + a 30 pt `jump` on
    // `chat-main/timeline-wrap`, and a second `pop-in` for `status-reconnect`). Ask for
    // the animated commit the strip's transition is written for. Scoped to the frames the
    // connection actually changes, so ordinary polls keep landing instantly.
    if s.connection != connection_before {
        tx.animated();
    }
    if s.bots.len() != bots_before || s.selected_bot != selected_before {
        tx.animated();
    }
    // First entry to the Usage tab auto-loads telemetry once; a recorded
    // error stops the loop (the screen shows an honest error + retry).
    if s.tab == RailTab::Usage
        && s.usage.is_none()
        && !s.usage_loading
        && s.usage_error.is_none()
    {
        s.request_usage_refresh();
        changed = true;
    }
    if s.tab == RailTab::Plugins && s.ensure_plugins_loaded() {
        changed = true;
    }
    // The catalog (and with it the background model prefetch) starts as soon
    // as the daemon answers, instead of waiting for the Providers screen or
    // the model menu to be opened.
    if s.connection == ConnectionStatus::Live && s.ensure_providers_loaded() {
        changed = true;
    }
    // First entry to the Providers tab auto-loads the catalog once
    // (task-24); a refresh failure keeps the error visible for retry.
    if s.tab == RailTab::Providers && s.ensure_providers_loaded() {
        changed = true;
    }
    // Pending provider logins auto-poll their status (~4 s) so the
    // device-flow code screen advances on its own; the manual
    // "Durumu sorgula" button remains the fallback.
    if s.tick_provider_login_polls(now) {
        changed = true;
    }
    // First entry to the Settings tab auto-loads Daemon/MCP/Vault once (task-26).
    if s.tab == RailTab::Settings && !s.settings_requested {
        s.ensure_settings_loaded();
        changed = true;
    }
    s.sync_appearance_draft();
    // Refresh the plain reduced-motion field from the last view note
    // before ticking (tick_live_avatars also syncs; kept explicit here).
    s.sync_reduced_motion_from_view();
    // Reduced motion freezes the avatar tick, so a busy turn's elapsed
    // counter would never repaint: capture the displayed whole second
    // before the tick (the tick advances `last_poll_secs` to `now`)
    // and commit below when the rollover happened under a stopped
    // frame loop. One extra commit per displayed second, only while
    // motion is off and a turn is being timed.
    let busy_second_before = if s.avatar_motion_off() {
        s.busy_displayed_second()
    } else {
        None
    };
    let ticked = s.tick_live_avatars(now);
    // Providers scrolls inside the main pane while the rail still steps mascots.
    // Do not commit every poll frame during that scroll (RUNE_PERF_WARN).
    let avatar_surface = matches!(
        s.tab,
        RailTab::Chat | RailTab::Settings | RailTab::Panels | RailTab::Usage | RailTab::Plugins
    ) || s.appearance_bot_id.is_some()
        || s.avatar_hover_bot.is_some();
    // The reduced-motion busy-second rollover commits only on an
    // avatar surface, same as the tick itself: off-surface the Chat
    // elapsed counter is not on screen, and a commit per displayed
    // second would repaint the whole window for nothing.
    let busy_second_commit_this_poll = busy_second_should_commit(
        busy_second_before,
        s.busy_displayed_second(),
        avatar_surface,
    );
    changed || (ticked && avatar_surface) || busy_second_commit_this_poll
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_second_commit_gated_by_surface_and_rollover() {
        // Rollover on an avatar surface commits (the reduced-motion
        // counter repaint).
        assert!(busy_second_should_commit(Some(5), Some(6), true));
        // Same rollover off-surface: no per-second commit.
        assert!(!busy_second_should_commit(Some(5), Some(6), false));
        // No rollover, surface or not: nothing to repaint.
        assert!(!busy_second_should_commit(Some(5), Some(5), true));
        assert!(!busy_second_should_commit(Some(5), Some(5), false));
        // Nothing was being timed before the tick: never a commit.
        assert!(!busy_second_should_commit(None, Some(6), true));
        assert!(!busy_second_should_commit(None, None, true));
        // The stamp clearing mid-tick is a change of the displayed
        // value and still commits on-surface (the counter leaves).
        assert!(busy_second_should_commit(Some(6), None, true));
        assert!(!busy_second_should_commit(Some(6), None, false));
    }
}
