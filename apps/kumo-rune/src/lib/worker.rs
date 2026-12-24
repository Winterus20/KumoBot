use super::*;

use crate::state::ComputerSessionOp;

/// HTTP status behind a computer-session client error, when the
/// daemon answered (the 409 driver-token family included); transport
/// failures have no status. The state arm maps token messages to
/// Turkish only on this signal.
fn computer_error_status(err: &kumo_client::ClientError) -> Option<u16> {
    match err {
        kumo_client::ClientError::Http(api) => Some(api.status),
        kumo_client::ClientError::Decode { status, .. } => Some(*status),
        kumo_client::ClientError::Transport(_) => None,
    }
}

/// Error line for a failed `rewind_bot` call, shown in the rewind dialog.
/// The two expected refusals speak the dialog's language: 409 / a message
/// naming a running turn (the daemon's "cannot rewind while a turn is
/// running", or an agent's TurnActive text) reads as "the bot is working",
/// and a missing message reads as "not found, reload". Anything else keeps
/// the daemon's own message so the real reason is visible instead of a
/// generic apology; an empty message falls back to a plain retry line.
fn rewind_error_text(err: &kumo_client::ClientError) -> String {
    let message = err.to_string();
    let lower = message.to_ascii_lowercase();
    let status = computer_error_status(err);
    if status == Some(409)
        || lower.contains("running turn")
        || lower.contains("turn is running")
        || lower.contains("turn is active")
    {
        return "Bot çalışıyor; önce yanıtı durdur.".to_string();
    }
    if status == Some(404) || lower.contains("not found") {
        return "Mesaj bulunamadı; sohbeti yenileyip dene.".to_string();
    }
    let trimmed = message.trim();
    if trimmed.is_empty() {
        "Geri alınamadı; tekrar dene.".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Turkish line for a failed in-chat search: the daemon's own reason is
/// kept verbatim (never swallowed); only an empty one falls back to the
/// plain retry sentence.
fn search_error_text(err: &kumo_client::ClientError) -> String {
    let message = err.to_string();
    let trimmed = message.trim();
    if trimmed.is_empty() {
        "Arama başarısız; tekrar dene.".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn base_url() -> String {
    // The browser has no process environment: the empty value resolves to
    // the same-origin base URL, exactly like an unset KUMO_BASE_URL natively.
    #[cfg(not(target_arch = "wasm32"))]
    let raw = std::env::var("KUMO_BASE_URL").unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    let raw = String::new();
    kumo_client::resolve_base_url(&raw)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn cursor_dir() -> std::path::PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return std::path::PathBuf::from(appdata).join("KumoBot");
        }
    }
    std::env::temp_dir().join("kumo-rune")
}

/// Wasm stub: there is no filesystem to persist the resume cursor in and the
/// web client shim ignores the path. The dummy location keeps the shared
/// worker code unchanged; on the web the cursor lives in memory instead.
#[cfg(target_arch = "wasm32")]
pub(crate) fn cursor_dir() -> std::path::PathBuf {
    std::path::PathBuf::from("kumo-cursor")
}

fn map_ws_status(status: WsStatus) -> ConnectionStatus {
    match status {
        WsStatus::Connected => ConnectionStatus::Live,
        WsStatus::Connecting | WsStatus::Reconnecting => ConnectionStatus::Connecting,
        WsStatus::Disconnected => ConnectionStatus::Offline,
    }
}

/// Poll-fallback timer (5 s): the tokio time driver is unavailable on
/// wasm32-unknown-unknown, so the wasm build sleeps via
/// window.setTimeout (same pattern as kumo-client's wasm_sleep).
#[cfg(not(target_arch = "wasm32"))]
async fn poll_sleep() {
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
}

#[cfg(target_arch = "wasm32")]
async fn poll_sleep() {
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return;
    };
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let callback = Closure::once(move |_: wasm_bindgen::JsValue| {
        let _ = tx.send(());
    });
    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        5_000,
    );
    callback.forget();
    let _ = rx.await;
}

/// Millisecond sleep for the install poll loop: tokio's time driver
/// natively, `window.setTimeout` on wasm (same split as `poll_sleep`).
#[cfg(not(target_arch = "wasm32"))]
async fn sleep_millis(ms: u64) {
    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
}

#[cfg(target_arch = "wasm32")]
async fn sleep_millis(ms: u64) {
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return;
    };
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let callback = Closure::once(move |_: wasm_bindgen::JsValue| {
        let _ = tx.send(());
    });
    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        ms.min(i32::MAX as u64) as i32,
    );
    callback.forget();
    let _ = rx.await;
}

/// Build the terminal install result the card already knows how to
/// render from one status snapshot, so the background poll and the
/// cancel path land on the exact ProviderInstallDone handling.
fn install_response_from_status(
    status: &kumo_proto::ProviderInstallStatusResponse,
    session_id: &str,
) -> ProviderInstallResponse {
    let cancelled = status.phase == ProviderInstallPhase::Cancelled;
    let error = status
        .error
        .clone()
        .or_else(|| cancelled.then(|| "Kurulum iptal edildi.".to_string()));
    ProviderInstallResponse {
        ok: status.phase == ProviderInstallPhase::Completed,
        session_id: Some(session_id.to_string()),
        installed: status.installed,
        command: None,
        output: status.tail_output.clone(),
        detail: status.detail.clone(),
        error,
        next_step: status.next_step,
    }
}

fn install_is_terminal(phase: ProviderInstallPhase) -> bool {
    matches!(
        phase,
        ProviderInstallPhase::Completed
            | ProviderInstallPhase::Failed
            | ProviderInstallPhase::Cancelled
    )
}

/// Poll one background install job until it terminates: every ~700 ms
/// a status snapshot becomes a ProviderInstallProgress event, and the
/// terminal snapshot is posted as ProviderInstallDone through the
/// existing result path (plus a catalog refresh on success). The
/// iteration cap is a fail-safe only; a lost session errors out of
/// the status call long before it.
async fn poll_install_job(
    api: KumoApiClient,
    ev_tx: Sender<ClientEvent>,
    rail_id: String,
    session_id: String,
) {
    for _ in 0..2400 {
        sleep_millis(700).await;
        let payload = ProviderInstallStatusRequest {
            rail_id: rail_id.clone(),
            session_id: session_id.clone(),
            action: ProviderInstallStatusAction::Status,
        };
        match api.install_status(&payload).await {
            Ok(status) => {
                if install_is_terminal(status.phase) {
                    let ok = status.phase == ProviderInstallPhase::Completed;
                    let response = install_response_from_status(&status, &session_id);
                    let _ = ev_tx.send(ClientEvent::ProviderInstallDone {
                        rail_id: rail_id.clone(),
                        response,
                    });
                    // A terminal job can change the binary even when it did
                    // not "succeed": a failed uninstall may still have
                    // removed the shim. Refresh whenever the presence reading
                    // disagrees with a clean success.
                    if ok || !status.installed {
                        if let Ok(list) = api.list_providers().await {
                            let _ = ev_tx.send(ClientEvent::ProvidersLoaded(list));
                        }
                    }
                    break;
                }
                let _ = ev_tx.send(ClientEvent::ProviderInstallProgress {
                    rail_id: rail_id.clone(),
                    session_id: session_id.clone(),
                    phase: status.phase,
                    tail: status.tail_output.clone().unwrap_or_default(),
                });
            }
            Err(e) => {
                let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                    rail_id: Some(rail_id.clone()),
                    message: e.to_string(),
                });
                break;
            }
        }
    }
}

/// Host the install poll on the current runtime: a plain spawn on
/// native, `spawn_local` on wasm (the web client's futures are
/// deliberately !Send, and the worker loop already runs inside a
/// LocalSet there).
fn spawn_install_poll(
    api: KumoApiClient,
    ev_tx: Sender<ClientEvent>,
    rail_id: String,
    session_id: String,
) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        tokio::spawn(poll_install_job(api, ev_tx, rail_id, session_id));
    }
    #[cfg(target_arch = "wasm32")]
    {
        tokio::task::spawn_local(poll_install_job(api, ev_tx, rail_id, session_id));
    }
}

/// In-flight provider-model loads, keyed by the full request identity
/// (see `provider_model_load_key`): an identical twin load is dropped
/// instead of paying a second daemon round trip.
type ModelLoadInFlight = Arc<std::sync::Mutex<std::collections::HashSet<String>>>;

/// Per-rail serialization locks for model loads (see
/// `load_provider_models_job`). The map stays bounded by the number of
/// rails ever loaded.
type ModelLoadRailLocks =
    Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>>;

/// Field key of a single-field UpdateBot payload. BotUpdateFailed carries
/// this key so the UI can map the error onto the matching draft slot.
/// Every payload the UI builds maps to exactly one key; the `computer`
/// arm is load-bearing: without it a failed Bilgisayar commit fell
/// through to None, the event defaulted to "provider_config" (a key the
/// computer section never reads) and the pick kept looking saved.
fn update_bot_field(request: &kumo_proto::UpdateBotRequest) -> Option<String> {
    let field = if request.appearance.is_some() {
        "appearance"
    } else if request.provider_config.is_some() {
        "provider_config"
    } else if request.computer.is_some() {
        "computer"
    } else if request.name.is_some() {
        "name"
    } else if request.model.is_some() {
        "model"
    } else if request.base_url.is_some() {
        "base_url"
    } else if request.system_prompt.is_some() {
        "system_prompt"
    } else if request.provider.is_some() {
        "provider"
    } else if request.role.is_some() {
        "role"
    } else if request.enabled_plugins.is_some() {
        "plugins"
    } else if request.max_delegation_depth.is_some() {
        "delegation"
    } else if request.is_primary.is_some() {
        "primary"
    } else {
        return None;
    };
    Some(field.to_string())
}

/// Identity of one model-load request. Two loads dedupe only when every
/// field matches: the daemon enriches the named model's efforts and may
/// resolve a bot-scoped vault key / base URL, so a different `model`,
/// `bot_id` or `base_url` is a different question, and `open_models`
/// changes what the landing does on screen.
fn provider_model_load_key(
    rail_id: &str,
    query: &ProviderModelsQuery,
    open_models: bool,
) -> String {
    format!(
        "{rail_id}|{:?}|{:?}|{:?}|{:?}|{:?}|{open_models}",
        query.provider, query.acp_preset, query.base_url, query.bot_id, query.model
    )
}

/// Claim a load slot: false when an identical load is already running.
fn begin_provider_model_load(in_flight: &ModelLoadInFlight, key: &str) -> bool {
    match in_flight.lock() {
        Ok(mut set) => set.insert(key.to_string()),
        Err(poisoned) => poisoned.into_inner().insert(key.to_string()),
    }
}

fn end_provider_model_load(in_flight: &ModelLoadInFlight, key: &str) {
    match in_flight.lock() {
        Ok(mut set) => {
            set.remove(key);
        }
        Err(poisoned) => {
            poisoned.into_inner().remove(key);
        }
    }
}

/// The lock one rail's loads serialize on (created on first use).
fn provider_model_rail_lock(
    locks: &ModelLoadRailLocks,
    rail_id: &str,
) -> Arc<tokio::sync::Mutex<()>> {
    let mut map = match locks.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    map.entry(rail_id.to_string())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

/// Run one provider-model load off the worker loop (the install-poll
/// spawn pattern): the loop stays free to serve other commands (and
/// stream envelopes) while the daemon answers. Loads for the same rail
/// serialize on a lock so their landings keep send order — the UI
/// resolves an effort probe against the landing it expects, and a
/// late-arriving older list must not overwrite a newer one. The
/// in-flight slot is released before the event posts, so a reload the
/// UI queues in reaction to the landing is never deduped away.
struct ProviderModelLoadJob {
    api: KumoApiClient,
    ev_tx: Sender<ClientEvent>,
    in_flight: ModelLoadInFlight,
    key: String,
    rail_lock: Arc<tokio::sync::Mutex<()>>,
    query: ProviderModelsQuery,
    rail_id: String,
    open_models: bool,
}

async fn load_provider_models_job(job: ProviderModelLoadJob) {
    let ProviderModelLoadJob {
        api,
        ev_tx,
        in_flight,
        key,
        rail_lock,
        query,
        rail_id,
        open_models,
    } = job;
    let result = {
        let _rail_guard = rail_lock.lock().await;
        api.list_provider_models(&query).await
    };
    end_provider_model_load(&in_flight, &key);
    match result {
        Ok(models) => {
            let _ = ev_tx.send(ClientEvent::ProviderModelsLoaded {
                rail_id,
                models,
                open_models,
            });
        }
        Err(e) => {
            let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                rail_id: Some(rail_id),
                message: e.to_string(),
            });
        }
    }
}

/// Host one model-load job on the current runtime: a plain spawn on
/// native, `spawn_local` on wasm (same split as `spawn_install_poll`).
fn spawn_provider_models_load(job: ProviderModelLoadJob) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        tokio::spawn(load_provider_models_job(job));
    }
    #[cfg(target_arch = "wasm32")]
    {
        tokio::task::spawn_local(load_provider_models_job(job));
    }
}

/// Shared snapshot fetch (startup + every (re)connect): health, bot
/// roster, the chosen bot's messages when the choice changed since the
/// last snapshot, and SDUI panels. Returns the chosen bot id so the next
/// snapshot can skip re-loading an unchanged bot's history.
async fn load_snapshot(
    api: &KumoApiClient,
    ev_tx: &Sender<ClientEvent>,
    prev_selected: Option<&str>,
) -> Option<String> {
    if let Ok(health) = api.get_health().await {
        let _ = ev_tx.send(ClientEvent::DaemonHealth(health));
    }
    let bots = match api.list_bots().await {
        Ok(bots) => bots,
        Err(e) => {
            let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
            return prev_selected.map(str::to_string);
        }
    };
    let chosen = bots
        .iter()
        .find(|b| b.is_primary)
        .or_else(|| bots.first())
        .map(|b| b.id.clone());
    let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 bots forwarded"));
    if chosen.is_some() && chosen.as_deref() != prev_selected {
        let id = chosen.clone().unwrap();
        #[cfg(target_arch = "wasm32")]
        web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 messages start"));
        match api
            .list_messages(&id, &ListMessagesOptions::default())
            .await
        {
            Ok(msgs) => {
                let _ = ev_tx.send(ClientEvent::MessagesLoaded {
                    bot_id: id,
                    messages: msgs,
                });
                #[cfg(target_arch = "wasm32")]
                web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(
                    "WSDBG2 messages forwarded",
                ));
            }
            Err(e) => {
                let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
            }
        }
    }
    match api.list_ui_panels().await {
        Ok(panels) => {
            let _ = ev_tx.send(ClientEvent::PanelsLoaded(panels));
            #[cfg(target_arch = "wasm32")]
            web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 panels forwarded"));
        }
        Err(e) => {
            let _ = ev_tx.send(ClientEvent::PanelsFailed(e.to_string()));
        }
    }
    chosen
}

/// Repairs a resume cursor that outlived the daemon's event log. A stored
/// cursor above the daemon's newest persisted event names events that no
/// longer exist (the data dir was replaced, restored or rebuilt and the ids
/// restarted low); the socket would then drop every persisted frame while
/// ephemeral stream deltas kept arriving — the answer renders but the turn
/// never completes. Returns true when the cursor was reset.
async fn repair_cursor_ahead(api: &KumoApiClient, ws: &KumoWsClient) -> bool {
    use kumo_client::CursorStore as _;
    let Ok(Some(head)) = api.event_head().await else {
        return false;
    };
    let stored = FileCursorStore::new(cursor_dir()).load(&api.base_url());
    if stored <= head {
        return false;
    }
    ws.reset_cursor();
    true
}

/// Shared worker body: loads bots + selected bot messages, starts the
/// stream, then serves UiCommands and forwards daemon events. Both targets
/// run this exact loop; only how the future is hosted differs (see
/// spawn_client_worker below).
pub(crate) async fn client_worker_loop(
    mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
    ev_tx: Sender<ClientEvent>,
    base_url: String,
) {
    let api = KumoApiClient::new(&base_url);
    let store: Arc<FileCursorStore> = Arc::new(FileCursorStore::new(cursor_dir()));
    let ws = KumoWsClient::new(&base_url, store);
    // A cursor from an older event log would silence every persisted frame
    // on the very first connection: repair it before Start so the reset
    // control sits ahead of Start in the FIFO control channel.
    repair_cursor_ahead(&api, &ws).await;
    ws.start();
    let mut events_rx = ws.take_events();
    let mut status_rx = ws.status_receiver();

    // Initial load through the shared snapshot helper; a later
    // (re)connect re-runs the same path below.
    let mut snapshot_bot = load_snapshot(&api, &ev_tx, None).await;

    // Background install sessions by rail, so a cancel command
    // can name the daemon job it should terminate.
    let mut install_sessions: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    // Spawned model loads: in-flight dedup set + per-rail locks.
    let model_loads_in_flight: ModelLoadInFlight =
        Arc::new(std::sync::Mutex::new(std::collections::HashSet::new()));
    let model_load_rail_locks: ModelLoadRailLocks =
        Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut last_status: Option<WsStatus> = None;
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 loop entry"));
    'outer: loop {
        // Forward status transitions by re-borrowing each round.
        // A recreated `changed()` future dropped by select! marks
        // the current value as seen, which loses the Connected
        // transition whenever another branch wins the race (the
        // event-replay flood on wasm did exactly that, leaving the
        // UI stuck on Connecting while the socket was open).
        let current_status = status_rx.borrow().0;
        if Some(current_status) != last_status {
            let was_connected = last_status == Some(WsStatus::Connected);
            last_status = Some(current_status);
            let _ = ev_tx.send(ClientEvent::WsStatus(map_ws_status(current_status)));
            #[cfg(target_arch = "wasm32")]
            web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 status forwarded"));
            // Every transition into Connected resyncs the
            // snapshot (roster/panels always; the chosen bot's
            // messages only when the choice changed).
            if current_status == WsStatus::Connected && !was_connected {
                // A repaired cursor plays the log from the start;
                // force the message snapshot too so the reload
                // (which replaces the bot's rows) lands after the
                // replay can no longer matter.
                let repaired = repair_cursor_ahead(&api, &ws).await;
                let prev = if repaired { None } else { snapshot_bot.as_deref() };
                snapshot_bot = load_snapshot(&api, &ev_tx, prev).await;
            }
        }
        let env_fut = async {
            match events_rx.as_mut() {
                Some(rx) => rx.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            maybe_env = env_fut => {
                match maybe_env {
                    Some(env) => {
                        let _ = ev_tx.send(ClientEvent::Envelope(Box::new(env)));
                    }
                    None => {
                        events_rx = None;
                    }
                }
            }
            _ = status_rx.wait_for(|cur| Some(cur.0) != last_status) => {}
            // Poll fallback: while the socket is down, fetch
            // missed envelopes over HTTP every 5s; the branch is
            // disabled (guard) as soon as we are Connected.
            _ = poll_sleep(), if current_status != WsStatus::Connected => {
                if let Ok(envelopes) = ws.poll_events(&api).await {
                    for env in envelopes {
                        let _ = ev_tx.send(ClientEvent::Envelope(Box::new(env)));
                    }
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    None => break 'outer,
                    Some(UiCommand::SendMessage { bot_id, content, attachment_ids }) => {
                        let payload = SendMessageRequest {
                            content: content.clone(),
                            attachment_ids: attachment_ids.clone(),
                        };
                        match api.send_message(&bot_id, &payload).await {
                            Ok(resp) => {
                                // resp.user_message_id is the persisted id of
                                // the message the optimistic `local-N` row
                                // stands for: the state handler renames the row
                                // to it on TurnStarted so rewind can target it.
                                let _ = ev_tx.send(ClientEvent::TurnStarted {
                                    bot_id: resp.bot_id,
                                    turn_id: resp.turn_id,
                                    user_message_id: resp.user_message_id,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::SendFailed {
                                    bot_id,
                                    content,
                                    attachment_ids,
                                    error: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::UploadDraftFile { local_id, filename, content_type, source }) => {
                        let bytes = match &source {
                            DraftSource::Handle(handle) => handle.read().await.map_err(|e| e.to_string()),
                            DraftSource::Bytes(bytes) => Ok(bytes.clone()),
                        };
                        let result = match bytes {
                            Ok(bytes) => api
                                .upload_file(&filename, content_type.as_deref(), bytes)
                                .await
                                .map_err(|e| e.to_string()),
                            Err(e) => Err(format!("Dosya okunamadı: {e}")),
                        };
                        let _ = ev_tx.send(ClientEvent::UploadFinished { local_id, result });
                    }
                    Some(UiCommand::CancelBot { bot_id }) => {
                        if let Err(e) = api.cancel_bot(&bot_id).await {
                            let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                        }
                    }
                    Some(UiCommand::DecideApproval { id, decision, always }) => {
                        let payload = DecideApprovalRequest {
                            decision,
                            decided_by: "kumo-rune".to_string(),
                            reason: always.then(|| "always-allow".to_string()),
                            always,
                        };
                        match api.decide_approval(&id, &payload).await {
                            Ok(resp) => {
                                // The always click's honest outcome
                                // travels ahead of the resolved
                                // envelope: the pending marker still
                                // exists here, and apply_approval
                                // clears it when the envelope lands.
                                // Deny never records a policy, so it
                                // keeps its marker untouched.
                                if always && decision == kumo_proto::ApprovalDecision::Approve
                                {
                                    let _ = ev_tx.send(
                                        ClientEvent::ApprovalPolicyOutcome {
                                            id: id.clone(),
                                            policy_recorded: resp.policy_recorded,
                                        },
                                    );
                                }
                                let env = EventEnvelope {
                                    event_id: 0,
                                    bot_id: resp.approval.bot_id.clone(),
                                    kind: EventKind::ApprovalResolved {
                                        approval: resp.approval,
                                    },
                                    created_at: String::new(),
                                };
                                let _ = ev_tx.send(ClientEvent::Envelope(Box::new(env)));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::ClearChat { bot_id }) => {
                        if let Err(e) = api.clear_bot_chat(&bot_id).await {
                            let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                        }
                    }
                    // Rewind ("Buraya geri dön"): the answer always travels
                    // back as RewindFinished, keyed by bot + message so the
                    // dialog can tell its own answer from a stale one. A
                    // refused call (409 while a turn runs, 404 unknown
                    // message) lands as a Turkish line for the dialog.
                    Some(UiCommand::RewindMessage { bot_id, message_id, mode }) => {
                        let result = match api.rewind_bot(&bot_id, &message_id, mode).await {
                            Ok(response) => Ok(response),
                            Err(e) => Err(rewind_error_text(&e)),
                        };
                        let _ = ev_tx.send(ClientEvent::RewindFinished {
                            bot_id,
                            message_id,
                            mode,
                            result,
                        });
                    }
                    // Rewind preview (read-only dry run for the open dialog):
                    // same error mapping as the real call (409 while a turn
                    // runs, 404 unknown message) so the preview box and the
                    // dialog error line speak one language.
                    Some(UiCommand::PreviewRewind { bot_id, message_id }) => {
                        let result = match api.rewind_preview(&bot_id, &message_id).await {
                            Ok(preview) => Ok(preview),
                            Err(e) => Err(rewind_error_text(&e)),
                        };
                        let _ = ev_tx.send(ClientEvent::RewindPreviewReady {
                            bot_id,
                            message_id,
                            result,
                        });
                    }
                    Some(UiCommand::LoadBotMessages { bot_id }) => {
                        match api
                            .list_messages(&bot_id, &ListMessagesOptions::default())
                            .await
                        {
                            Ok(msgs) => {
                                let _ = ev_tx.send(ClientEvent::MessagesLoaded {
                                    bot_id,
                                    messages: msgs,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                            }
                        }
                    }
                    // In-chat search: the answer always travels back as
                    // SearchDone, echoing the bot and the query it was asked
                    // for, so the card can drop a late answer for an older
                    // keystroke instead of landing it under a newer query.
                    Some(UiCommand::SearchMessages { bot_id, query }) => {
                        let result = match api
                            .search_messages(&bot_id, &query, crate::state::SEARCH_LIMIT)
                            .await
                        {
                            Ok(hits) => Ok(hits),
                            Err(e) => Err(search_error_text(&e)),
                        };
                        let _ = ev_tx.send(ClientEvent::SearchDone {
                            bot_id,
                            query,
                            result,
                        });
                    }
                    Some(UiCommand::LoadBots) => {
                        match api.list_bots().await {
                            Ok(bots) => {
                                let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::LoadPlugins) => {
                        match api.list_plugins().await {
                            Ok(list) => {
                                let _ = ev_tx.send(ClientEvent::PluginsLoaded(list));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::PluginsFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::ApprovePlugin { plugin_id }) => {
                        match api.approve_plugin(&plugin_id).await {
                            Ok(plugin) => {
                                let _ = ev_tx.send(ClientEvent::PluginUpdated(plugin));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::PluginsFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::ReloadPlugin { plugin_id }) => {
                        match api.reload_plugin(&plugin_id).await {
                            Ok(plugin) => {
                                let _ = ev_tx.send(ClientEvent::PluginUpdated(plugin));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::PluginsFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::UpdateAppearance { bot_id, appearance }) => {
                        let payload = kumo_proto::UpdateBotRequest {
                            appearance: Some(appearance),
                            ..Default::default()
                        };
                        match api.update_bot(&bot_id, &payload).await {
                            Ok(profile) => {
                                let _ = ev_tx.send(ClientEvent::BotUpdated(profile));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                    field: Some("appearance".to_string()),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::UpdateBot { bot_id, request }) => {
                        let field = update_bot_field(&request);
                        match api.update_bot(&bot_id, &request).await {
                            Ok(profile) => {
                                let _ = ev_tx.send(ClientEvent::BotUpdated(profile));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                    field,
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::CreateBot { request }) => {
                        match api.create_bot(&request).await {
                            Ok(profile) => {
                                let _ = ev_tx.send(ClientEvent::BotCreated(profile));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::BotCreateFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::SetPrimaryBot { bot_id }) => {
                        let payload = kumo_proto::UpdateBotRequest {
                            is_primary: Some(true),
                            role: Some(kumo_proto::BotRole::Primary),
                            ..Default::default()
                        };
                        match api.update_bot(&bot_id, &payload).await {
                            Ok(profile) => {
                                let _ = ev_tx.send(ClientEvent::BotUpdated(profile));
                                if let Ok(bots) = api.list_bots().await {
                                    let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                    field: Some("primary".to_string()),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::DeleteBot { bot_id, mode }) => {
                        let payload = kumo_proto::DeleteBotRequest { mode };
                        match api.delete_bot(&bot_id, &payload).await {
                            Ok(_) => {
                                let _ = ev_tx.send(ClientEvent::BotDeleted { bot_id });
                                match api.list_bots().await {
                                    Ok(bots) => {
                                        let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                                    }
                                }
                                if let Ok(list) = api.list_archived_bots().await {
                                    let _ = ev_tx.send(ClientEvent::ArchivedBotsLoaded(list));
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                    field: Some("delete".to_string()),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::LoadArchivedBots) => {
                        match api.list_archived_bots().await {
                            Ok(list) => {
                                let _ = ev_tx.send(ClientEvent::ArchivedBotsLoaded(list));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ArchivedBotsFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::DeleteArchivedBot { bot_id }) => {
                        match api.delete_archived_bot(&bot_id).await {
                            Ok(_) => {
                                let _ = ev_tx.send(ClientEvent::ArchivedBotDeleted { bot_id });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ArchivedBotsFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::LoadPanels) => {
                        match api.list_ui_panels().await {
                            Ok(panels) => {
                                let _ = ev_tx.send(ClientEvent::PanelsLoaded(panels));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::PanelsFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::PanelAction { panel_id, action_id, payload }) => {
                        let request = UiActionRequest {
                            panel_id: panel_id.clone(),
                            action_id,
                            payload,
                        };
                        match api.dispatch_ui_action(&panel_id, &request).await {
                            Ok(response) => {
                                let _ = ev_tx.send(ClientEvent::PanelActionResult {
                                    panel_id,
                                    response,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::PanelsFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::RefreshUsage) => {
                        match api.refresh_telemetry_usage().await {
                            Ok(()) => match api.get_telemetry().await {
                                Ok(summary) => {
                                    let _ =
                                        ev_tx.send(ClientEvent::TelemetryLoaded(summary));
                                }
                                Err(e) => {
                                    let _ = ev_tx
                                        .send(ClientEvent::TelemetryFailed(e.to_string()));
                                }
                            },
                            Err(e) => {
                                let _ =
                                    ev_tx.send(ClientEvent::TelemetryFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::LoadProviders) => {
                        match api.list_providers().await {
                            Ok(list) => {
                                let _ = ev_tx.send(ClientEvent::ProvidersLoaded(list));
                            }
                            Err(e) => {
                                let _ = ev_tx
                                    .send(ClientEvent::ProvidersFailed(e.to_string()));
                            }
                        }
                    }
                    Some(UiCommand::ProviderLogin {
                        rail_id,
                        action,
                        session_id,
                        auth_code,
                    }) => {
                        let payload = ProviderLoginRequest {
                            rail_id: rail_id.clone(),
                            action,
                            session_id,
                            auth_code,
                        };
                        match api.provider_login(&payload).await {
                            Ok(response) => {
                                let completed =
                                    response.phase == ProviderLoginPhase::Completed;
                                let _ = ev_tx.send(ClientEvent::ProviderLoginDone {
                                    rail_id,
                                    response,
                                });
                                if completed {
                                    if let Ok(list) = api.list_providers().await {
                                        let _ =
                                            ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                    rail_id: Some(rail_id),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::ProviderLogout { rail_id }) => {
                        let payload = ProviderLogoutRequest {
                            rail_id: rail_id.clone(),
                        };
                        match api.provider_logout(&payload).await {
                            Ok(response) => {
                                let signed_out = response.ok;
                                let _ = ev_tx.send(ClientEvent::ProviderLogoutDone {
                                    rail_id,
                                    response,
                                });
                                if signed_out {
                                    if let Ok(list) = api.list_providers().await {
                                        let _ =
                                            ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                    rail_id: Some(rail_id),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::InstallProvider { rail_id, action }) => {
                        // Background first: the daemon starts the
                        // job and hands back a session id the poll
                        // task follows (~700 ms), so the worker
                        // loop stays responsive and the card can
                        // show live output + cancel. A background
                        // start that fails (or answers without a
                        // session) falls back to the sync call.
                        match api
                            .install_provider_with_background(&rail_id, action, true)
                            .await
                        {
                            Ok(response) => {
                                if let Some(session_id) = response.session_id.clone() {
                                    install_sessions
                                        .insert(rail_id.clone(), session_id.clone());
                                    let _ = ev_tx.send(ClientEvent::ProviderInstallProgress {
                                        rail_id: rail_id.clone(),
                                        session_id: session_id.clone(),
                                        phase: ProviderInstallPhase::Pending,
                                        tail: response.output.clone().unwrap_or_default(),
                                    });
                                    spawn_install_poll(
                                        api.clone(),
                                        ev_tx.clone(),
                                        rail_id.clone(),
                                        session_id,
                                    );
                                } else {
                                    let ok = response.ok;
                                    let installed = response.installed;
                                    let _ = ev_tx.send(ClientEvent::ProviderInstallDone {
                                        rail_id: rail_id.clone(),
                                        response,
                                    });
                                    if ok || !installed {
                                        if let Ok(list) = api.list_providers().await {
                                            let _ =
                                                ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                        }
                                    }
                                }
                            }
                            Err(_) => {
                                match api.install_provider(&rail_id, action).await {
                                    Ok(response) => {
                                        let ok = response.ok;
                                        let _ = ev_tx.send(ClientEvent::ProviderInstallDone {
                                            rail_id: rail_id.clone(),
                                            response,
                                        });
                                        if ok {
                                            if let Ok(list) = api.list_providers().await {
                                                let _ =
                                                    ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                            rail_id: Some(rail_id),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                    Some(UiCommand::CancelProviderInstall { rail_id }) => {
                        if let Some(session_id) = install_sessions.get(&rail_id).cloned() {
                            let payload = ProviderInstallStatusRequest {
                                rail_id: rail_id.clone(),
                                session_id: session_id.clone(),
                                action: ProviderInstallStatusAction::Cancel,
                            };
                            match api.install_status(&payload).await {
                                Ok(status) => {
                                    if install_is_terminal(status.phase) {
                                        install_sessions.remove(&rail_id);
                                        let ok = status.phase == ProviderInstallPhase::Completed;
                                        let response =
                                            install_response_from_status(&status, &session_id);
                                        let _ = ev_tx.send(ClientEvent::ProviderInstallDone {
                                            rail_id: rail_id.clone(),
                                            response,
                                        });
                                        if ok {
                                            if let Ok(list) = api.list_providers().await {
                                                let _ =
                                                    ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                            }
                                        }
                                    } else {
                                        let _ = ev_tx.send(ClientEvent::ProviderInstallProgress {
                                            rail_id: rail_id.clone(),
                                            session_id: session_id.clone(),
                                            phase: status.phase,
                                            tail: status.tail_output.clone().unwrap_or_default(),
                                        });
                                    }
                                }
                                Err(e) => {
                                    let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                        rail_id: Some(rail_id),
                                        message: e.to_string(),
                                    });
                                }
                            }
                        }
                    }
                    Some(UiCommand::LoadUiModelPrefs) => {
                        // Best-effort mirror: a failed load
                        // stays silent (None) so the local prefs
                        // keep working and the connection state
                        // is never flipped by a prefs endpoint.
                        match api.get_model_prefs().await {
                            Ok(prefs) => {
                                let _ = ev_tx.send(ClientEvent::UiModelPrefsLoaded(Some(prefs)));
                            }
                            Err(_) => {
                                let _ = ev_tx.send(ClientEvent::UiModelPrefsLoaded(None));
                            }
                        }
                    }
                    Some(UiCommand::SaveUiModelPrefs { prefs }) => {
                        let _ = api.put_model_prefs(&prefs).await;
                    }
                    Some(UiCommand::TestProvider {
                        rail_id,
                        provider,
                        acp_preset,
                        base_url,
                        model,
                    }) => {
                        let payload = ProviderTestRequest {
                            provider,
                            acp_preset,
                            base_url,
                            model,
                            provider_config: None,
                            bot_id: None,
                        };
                        match api.test_provider(&payload).await {
                            Ok(response) => {
                                let _ = ev_tx.send(ClientEvent::ProviderTestDone {
                                    rail_id,
                                    response,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                    rail_id: Some(rail_id),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::LoadProviderModels {
                        rail_id,
                        provider,
                        acp_preset,
                        base_url,
                        bot_id,
                        model,
                        open_models,
                    }) => {
                        let query = ProviderModelsQuery {
                            provider,
                            acp_preset,
                            base_url,
                            bot_id,
                            model,
                        };
                        // Off-loop spawn (install-poll pattern):
                        // a slow ACP handshake must not park the
                        // command queue behind it. An identical
                        // load already running dedupes the twin;
                        // different-param loads still run, but
                        // per-rail locks keep their landings in
                        // send order.
                        let key =
                            provider_model_load_key(&rail_id, &query, open_models);
                        if begin_provider_model_load(&model_loads_in_flight, &key) {
                            let rail_lock = provider_model_rail_lock(
                                &model_load_rail_locks,
                                &rail_id,
                            );
                            spawn_provider_models_load(ProviderModelLoadJob {
                                api: api.clone(),
                                ev_tx: ev_tx.clone(),
                                in_flight: model_loads_in_flight.clone(),
                                key,
                                rail_lock,
                                query,
                                rail_id,
                                open_models,
                            });
                        }
                    }
                    Some(UiCommand::SetProviderVaultKey {
                        rail_id,
                        key_name,
                        secret_value,
                    }) => {
                        let payload = SetVaultKeyRequest {
                            key_name: key_name.clone(),
                            secret_value,
                            provider_hint: None,
                        };
                        match api.set_vault_key(&payload).await {
                            Ok(_) => {
                                let _ = ev_tx.send(ClientEvent::ProviderVaultDone {
                                    rail_id,
                                    key_name,
                                    deleted: false,
                                });
                                if let Ok(list) = api.list_providers().await {
                                    let _ =
                                        ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                    rail_id: Some(rail_id),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::DeleteProviderVaultKey { rail_id, key_name }) => {
                        match api.delete_vault_key(&key_name).await {
                            Ok(resp) if resp.deleted => {
                                let _ = ev_tx.send(ClientEvent::ProviderVaultDone {
                                    rail_id,
                                    key_name,
                                    deleted: true,
                                });
                                if let Ok(list) = api.list_providers().await {
                                    let _ =
                                        ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                }
                            }
                            Ok(_) => {
                                // 200 but nothing matched: surface
                                // it instead of claiming success,
                                // and refresh so the card shows
                                // the key still present.
                                let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                    rail_id: Some(rail_id),
                                    message: format!("Anahtar bulunamadı: {key_name}."),
                                });
                                if let Ok(list) = api.list_providers().await {
                                    let _ =
                                        ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                    rail_id: Some(rail_id),
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::Reconnect) => {
                        ws.reconnect_now();
                    }
                    Some(UiCommand::LoadDaemonStatus) => {
                        use kumo_client::CursorStore as _;
                        let resolved = api.base_url();
                        let cursor = FileCursorStore::new(cursor_dir()).load(&resolved);
                        let health = match api.get_health().await {
                            Ok(h) => Ok(h),
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = ev_tx.send(ClientEvent::DaemonStatusLoaded {
                            health,
                            cursor,
                            base_url: resolved,
                        });
                    }
                    Some(UiCommand::SetDaemonBaseUrl { base_url }) => {
                        api.set_base_url(&base_url);
                        ws.set_base_url(&base_url);
                        let _ = ev_tx.send(ClientEvent::DaemonBaseUrlApplied(api.base_url()));
                    }
                    Some(UiCommand::ResetDaemonCursor) => {
                        ws.reset_cursor();
                        ws.reconnect_now();
                        let _ = ev_tx.send(ClientEvent::DaemonCursorReset);
                    }
                    Some(UiCommand::LoadMcpServers) => {
                        let result = match api.list_mcp_servers().await {
                            Ok(list) => Ok(list),
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = ev_tx.send(ClientEvent::McpServersLoaded(result));
                    }
                    Some(UiCommand::LoadVaultKeys) => {
                        let result = match api.list_vault_keys().await {
                            Ok(list) => Ok(list),
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = ev_tx.send(ClientEvent::VaultKeysLoaded(result));
                    }
                    Some(UiCommand::SetVaultKey { key_name, secret_value }) => {
                        let payload = SetVaultKeyRequest {
                            key_name: key_name.clone(),
                            secret_value,
                            provider_hint: None,
                        };
                        match api.set_vault_key(&payload).await {
                            Ok(entry) => {
                                let _ = ev_tx.send(ClientEvent::VaultKeySaved(Ok(entry)));
                                match api.list_vault_keys().await {
                                    Ok(keys) => {
                                        let _ = ev_tx.send(ClientEvent::VaultKeysLoaded(Ok(keys)));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx
                                            .send(ClientEvent::VaultKeysLoaded(Err(e.to_string())));
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::VaultKeySaved(Err(e.to_string())));
                            }
                        }
                    }
                    Some(UiCommand::DeleteVaultKey { key_name }) => {
                        match api.delete_vault_key(&key_name).await {
                            Ok(resp) if !resp.deleted => {
                                let _ = ev_tx.send(ClientEvent::VaultKeyDeleted(Err(
                                    format!("Anahtar bulunamadı: {key_name}."),
                                )));
                            }
                            Ok(_) => {
                                let _ = ev_tx.send(ClientEvent::VaultKeyDeleted(Ok(key_name.clone())));
                                match api.list_vault_keys().await {
                                    Ok(keys) => {
                                        let _ = ev_tx.send(ClientEvent::VaultKeysLoaded(Ok(keys)));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx
                                            .send(ClientEvent::VaultKeysLoaded(Err(e.to_string())));
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::VaultKeyDeleted(Err(e.to_string())));
                            }
                        }
                    }
                    Some(UiCommand::LoadToolPolicies { bot_id }) => {
                        let result = match api.list_tool_policies(&bot_id).await {
                            Ok(list) => Ok(list),
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = ev_tx.send(ClientEvent::ToolPoliciesLoaded { bot_id, result });
                    }
                    Some(UiCommand::RevokeToolPolicy { bot_id, tool, pattern }) => {
                        let payload = kumo_proto::DeleteToolPolicyRequest {
                            tool: tool.clone(),
                            pattern: pattern.clone(),
                        };
                        match api.delete_tool_policy(&bot_id, &payload).await {
                            Ok(resp) => {
                                let _ = ev_tx
                                    .send(ClientEvent::ToolPolicyRevoked(Ok(resp.removed)));
                                // Reload after every outcome (a 0-removal
                                // means the row was already gone): the pane
                                // then shows what the daemon holds, never
                                // what the client assumed.
                                let result = match api.list_tool_policies(&bot_id).await {
                                    Ok(list) => Ok(list),
                                    Err(e) => Err(e.to_string()),
                                };
                                let _ = ev_tx.send(ClientEvent::ToolPoliciesLoaded {
                                    bot_id,
                                    result,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ToolPolicyRevoked(Err(
                                    e.to_string(),
                                )));
                            }
                        }
                    }
                    // Computer session (Faz C §3): snapshot/
                    // takeover/stop answer with the session DTO (the
                    // takeover/stop responses carry it nested); the
                    // frame poll answers with bytes + headers, never
                    // parsed as JSON. Assumed C2 client surface:
                    // get_computer_session / takeover_computer /
                    // stop_computer_session / get_computer_frame
                    // (contract §3 names the frame method and its
                    // types exactly).
                    Some(UiCommand::LoadComputerSession { bot_id }) => {
                        match api.get_computer_session(&bot_id).await {
                            Ok(session) => {
                                let _ = ev_tx.send(ClientEvent::ComputerSessionLoaded(session));
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ComputerSessionFailed {
                                    bot_id,
                                    status: computer_error_status(&e),
                                    message: e.to_string(),
                                    op: ComputerSessionOp::Load,
                                });
                            }
                        }
                    }
                    Some(UiCommand::ComputerTakeover { bot_id, request }) => {
                        match api.takeover_computer(&bot_id, &request).await {
                            Ok(response) => {
                                let _ = ev_tx.send(ClientEvent::ComputerTakeoverSettled {
                                    bot_id,
                                    session: response.session,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ComputerSessionFailed {
                                    bot_id,
                                    status: computer_error_status(&e),
                                    message: e.to_string(),
                                    op: ComputerSessionOp::Takeover,
                                });
                            }
                        }
                    }
                    Some(UiCommand::StopComputerSession { bot_id, request }) => {
                        match api.stop_computer_session(&bot_id, &request).await {
                            Ok(response) => {
                                let _ = ev_tx.send(ClientEvent::ComputerStopSettled {
                                    bot_id,
                                    session: response.session,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ComputerSessionFailed {
                                    bot_id,
                                    status: computer_error_status(&e),
                                    message: e.to_string(),
                                    op: ComputerSessionOp::Stop,
                                });
                            }
                        }
                    }
                    Some(UiCommand::PollComputerFrame { bot_id }) => {
                        let query = kumo_client::FrameQuery {
                            target: kumo_client::FrameQueryTarget::Window,
                        };
                        match api.get_computer_frame(&bot_id, &query).await {
                            Ok(frame) => {
                                let _ = ev_tx.send(ClientEvent::ComputerFrameLoaded {
                                    bot_id,
                                    seq: frame.headers.seq,
                                    age_ms: frame.headers.age_ms,
                                    width: frame.headers.width,
                                    height: frame.headers.height,
                                    bytes: frame.bytes,
                                    driver_reason: frame.headers.driver_reason,
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ClientEvent::ComputerFrameFailed {
                                    bot_id,
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Some(UiCommand::LoadComputerAudit { bot_id, limit }) => {
                        let result = match api.list_computer_audit(&bot_id, limit).await {
                            Ok(rows) => Ok(rows),
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = ev_tx.send(ClientEvent::ComputerAuditLoaded { bot_id, result });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_client::ProviderModelsQuery;
    use kumo_proto::{AcpPreset, ProviderKind};
    use std::sync::Arc;

    fn model_query(model: Option<&str>) -> ProviderModelsQuery {
        ProviderModelsQuery {
            provider: ProviderKind::AcpExternal,
            acp_preset: Some(AcpPreset::OpenCode),
            base_url: None,
            bot_id: None,
            model: model.map(str::to_string),
        }
    }

    #[test]
    fn model_load_key_distinguishes_every_param() {
        let base = model_query(Some("gpt-5"));
        let key = provider_model_load_key("acp_opencode", &base, false);
        // Identical twin: same key (the dedup case).
        assert_eq!(key, provider_model_load_key("acp_opencode", &base, false));
        // A different named model is a different question (effort probe).
        assert_ne!(
            key,
            provider_model_load_key("acp_opencode", &model_query(Some("claude")), false)
        );
        // open_models changes the landing's screen effect.
        assert_ne!(key, provider_model_load_key("acp_opencode", &base, true));
        // A different rail never dedupes against this one.
        assert_ne!(key, provider_model_load_key("acp_cline", &base, false));
    }

    #[test]
    fn computer_error_status_carries_the_http_status() {
        let http = kumo_client::ClientError::Http(kumo_client::ApiError::new(
            409,
            "driver unavailable: missing_binary",
            "{}",
        ));
        assert_eq!(computer_error_status(&http), Some(409));
        let decode_err = serde_json::from_str::<serde_json::Value>("not json").unwrap_err();
        let decode = kumo_client::ClientError::Decode {
            status: 422,
            body_text: "x".to_string(),
            source: decode_err,
        };
        assert_eq!(computer_error_status(&decode), Some(422));
    }

    #[test]
    fn search_error_text_keeps_the_reason_and_falls_back_when_empty() {
        let other = kumo_client::ClientError::Http(kumo_client::ApiError::new(
            500,
            "disk full",
            "{}",
        ));
        assert_eq!(search_error_text(&other), "disk full");
        let empty = kumo_client::ClientError::Http(kumo_client::ApiError::new(500, "  ", "{}"));
        assert_eq!(search_error_text(&empty), "Arama başarısız; tekrar dene.");
    }

    #[test]
    fn rewind_error_text_speaks_turkish_for_refusals_and_keeps_other_reasons() {
        let busy = kumo_client::ClientError::Http(kumo_client::ApiError::new(
            409,
            "cannot rewind while a turn is running",
            "{}",
        ));
        assert_eq!(
            rewind_error_text(&busy),
            "Bot çalışıyor; önce yanıtı durdur."
        );
        // TurnActive wording without a status still maps to the same line.
        let turn_active = kumo_client::ClientError::Http(kumo_client::ApiError::new(
            400,
            "bot 'b1' has a running turn; stop it before rewinding",
            "{}",
        ));
        assert_eq!(
            rewind_error_text(&turn_active),
            "Bot çalışıyor; önce yanıtı durdur."
        );
        let missing = kumo_client::ClientError::Http(kumo_client::ApiError::new(
            404,
            "message 'm1' not found",
            "{}",
        ));
        assert_eq!(
            rewind_error_text(&missing),
            "Mesaj bulunamadı; sohbeti yenileyip dene."
        );
        // Any other daemon message stays verbatim (never swallowed).
        let other = kumo_client::ClientError::Http(kumo_client::ApiError::new(
            500,
            "disk full",
            "{}",
        ));
        assert_eq!(rewind_error_text(&other), "disk full");
        // An empty message falls back to the plain retry line.
        let empty = kumo_client::ClientError::Http(kumo_client::ApiError::new(500, "  ", "{}"));
        assert_eq!(rewind_error_text(&empty), "Geri alınamadı; tekrar dene.");
    }

    #[test]
    fn model_load_dedup_claims_once_until_released() {
        let in_flight: ModelLoadInFlight =
            Arc::new(std::sync::Mutex::new(std::collections::HashSet::new()));
        let key = provider_model_load_key("acp_opencode", &model_query(None), true);
        assert!(
            begin_provider_model_load(&in_flight, &key),
            "first claim wins"
        );
        assert!(
            !begin_provider_model_load(&in_flight, &key),
            "identical twin is deduped while running"
        );
        end_provider_model_load(&in_flight, &key);
        assert!(
            begin_provider_model_load(&in_flight, &key),
            "slot frees for the next load after release"
        );
    }

    #[test]
    fn model_load_rail_lock_is_shared_per_rail_only() {
        let locks: ModelLoadRailLocks =
            Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        let first = provider_model_rail_lock(&locks, "acp_opencode");
        let again = provider_model_rail_lock(&locks, "acp_opencode");
        let other = provider_model_rail_lock(&locks, "acp_cline");
        assert!(
            Arc::ptr_eq(&first, &again),
            "same rail serializes on one lock"
        );
        assert!(
            !Arc::ptr_eq(&first, &other),
            "different rails stay independent"
        );
    }

    #[test]
    fn update_bot_field_maps_the_computer_payload_to_its_own_slot() {
        use kumo_proto::{ComputerConfig, ProviderConfig, UpdateBotRequest};

        // B1: a computer commit must fail into "computer", never fall
        // through to None (which the event defaulted to provider_config,
        // a slot the Bilgisayar section never reads).
        let req = UpdateBotRequest {
            computer: Some(ComputerConfig::default()),
            ..Default::default()
        };
        assert_eq!(update_bot_field(&req).as_deref(), Some("computer"));

        // The neighbouring single-field payloads keep their keys.
        let req = UpdateBotRequest {
            provider_config: Some(ProviderConfig::default()),
            ..Default::default()
        };
        assert_eq!(update_bot_field(&req).as_deref(), Some("provider_config"));
        let req = UpdateBotRequest {
            name: Some("x".to_string()),
            ..Default::default()
        };
        assert_eq!(update_bot_field(&req).as_deref(), Some("name"));
        assert_eq!(update_bot_field(&UpdateBotRequest::default()), None);
    }
}
