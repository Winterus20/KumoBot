//! Live-stream client mirroring apps/kumo-ui/src/lib/ws.ts (`KumoWsClient`,
//! `buildWsUrl`). Native targets run on tokio-tungstenite; wasm32 targets
//! bridge the same control/state machine onto the browser WebSocket
//! (web-sys), with reconnect backoff via setTimeout. The public API
//! (new/start/take_events/status_receiver/...) is identical on both.
//!
//! Transport choice (plan 11 §3.3 leaves the WS dependency to this line;
//! rune-docs/09 §2.2 flags the choice as spike-open):
//! tokio-tungstenite is the async, tokio-native WebSocket stack. The
//! blocking `tungstenite` core would force a dedicated thread and manual
//! bridging into the async UI runtime, and reqwest exposes no stable
//! WebSocket client API. The crate is also already in the workspace lock
//! graph (axum's server-side WS), and its rustls feature aligns the client
//! TLS stack with the workspace reqwest rustls configuration.
//!
//! Behavior mirrored from ws.ts:
//! - connects to /ws?resume_from={cursor} (see [`crate::config::build_ws_url`]);
//! - every envelope advances the cursor only when its `event_id` is strictly
//!   greater (ephemeral `event_id == 0` streaming frames never move it, the
//!   same contract the server documents in kumo-server ws.rs), persists the
//!   cursor through the configured [`CursorStore`], and is forwarded;
//! - reconnect backoff: attempt n waits min(30 s, 1 s * 2^(n-1)) plus
//!   0..400 ms jitter; a successful open resets the attempt counter;
//! - malformed frames are ignored and counted ([`KumoWsClient::malformed_count`]),
//!   where the web client silently swallowed them (plan 11 §2 requires the
//!   counter to be logged).

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use kumo_proto::EventEnvelope;
use tokio::sync::{mpsc, watch};
#[cfg(not(target_arch = "wasm32"))]
use futures_util::{SinkExt, StreamExt};
#[cfg(not(target_arch = "wasm32"))]
use tokio_tungstenite::tungstenite::Message;

use crate::api::KumoApiClient;
use crate::config::{build_ws_url, resolve_base_url};
use crate::cursor::CursorStore;
use crate::error::ClientError;

/// Connection lifecycle (ws.ts `WsStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsStatus {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
}

/// Outcome of parsing one incoming text frame (ws.ts onmessage): a frame is
/// either a single envelope or an array of envelopes; unparseable payloads
/// increment `malformed` instead of failing the stream.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameOutcome {
    pub events: Vec<EventEnvelope>,
    pub malformed: u64,
}

/// Parses one WS text frame. Mirrors the ws.ts handler: JSON first, arrays
/// fan out per element, each element is validated as an `EventEnvelope`,
/// and bad data is counted, never fatal.
pub fn parse_ws_frame(text: &str) -> FrameOutcome {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return FrameOutcome { events: Vec::new(), malformed: 1 },
    };
    match value {
        serde_json::Value::Array(items) => {
            let mut outcome = FrameOutcome::default();
            for item in items {
                match serde_json::from_value(item) {
                    Ok(envelope) => outcome.events.push(envelope),
                    Err(_) => outcome.malformed += 1,
                }
            }
            outcome
        }
        serde_json::Value::Object(_) => match serde_json::from_value(value) {
            Ok(envelope) => FrameOutcome { events: vec![envelope], malformed: 0 },
            Err(_) => FrameOutcome { events: Vec::new(), malformed: 1 },
        },
        _ => FrameOutcome { events: Vec::new(), malformed: 1 },
    }
}

/// Exponential backoff base for reconnect `attempt` (1-based, ws.ts
/// `scheduleReconnect`): 1 s, 2 s, 4 s, 8 s, 16 s, then capped at 30 s.
pub fn backoff_base_delay(attempt: u32) -> Duration {
    let exponent = attempt.saturating_sub(1).min(5);
    let millis = 1000u64.saturating_mul(1u64 << exponent);
    Duration::from_millis(millis.min(30_000))
}

/// Backoff base plus jitter (ws.ts adds a random 0..400 ms).
pub fn backoff_delay(attempt: u32, jitter: Duration) -> Duration {
    backoff_base_delay(attempt) + jitter
}

#[cfg(not(target_arch = "wasm32"))]
fn jitter_now() -> Duration {
    // Dependency-free jitter: xorshift64 over the system-time nanos,
    // reduced to the ws.ts 0..400 ms window.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15);
    let mut state = nanos ^ 0xa076_1d64_78bd_642f;
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    Duration::from_millis(state % 400)
}


/// wasm32 jitter seed: wall-clock millis from the JS Date clock (the std
/// SystemTime clock is unavailable on wasm32-unknown-unknown). Same
/// xorshift reduction to the 0..400 ms window as the native version.
#[cfg(target_arch = "wasm32")]
fn jitter_now() -> Duration {
    let nanos = js_sys::Date::now() as u64;
    let mut state = nanos ^ 0xa076_1d64_78bd_642f;
    state ^= state << 13;
    state ^= state >> 7;
    Duration::from_millis(state % 400)
}

#[derive(Debug)]
enum Control {
    Start,
    Stop,
    ReconnectNow,
    SetBaseUrl(String),
    SetCursor(i64),
    ResetCursor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    /// Keep doing whatever the current phase does.
    Continue,
    /// Leave the current socket/sleep phase and reconnect (if running).
    Break,
}

#[derive(Debug)]
struct Shared {
    cursor: AtomicI64,
    malformed: AtomicU64,
    cursor_tx: watch::Sender<i64>,
}

impl Shared {
    fn publish_cursor(&self, value: i64) {
        self.cursor.store(value, Ordering::Relaxed);
        let _ = self.cursor_tx.send(value);
    }
}

fn advance_cursor(
    shared: &Shared,
    store: &dyn CursorStore,
    base_url: &str,
    cursor: &mut i64,
    event_id: i64,
) {
    // ws.ts setCursor guard: only forward progress is persisted/applied,
    // which also keeps ephemeral event_id 0 frames off the resume cursor.
    if event_id > *cursor {
        *cursor = event_id;
        store.save(base_url, event_id);
        shared.publish_cursor(event_id);
    }
}

fn reset_cursor(shared: &Shared, store: &dyn CursorStore, base_url: &str, cursor: &mut i64) {
    *cursor = 0;
    store.save(base_url, 0);
    shared.publish_cursor(0);
}

/// Applies one control message to the loop state.
/// Returns whether the current socket/sleep phase should be abandoned.
#[allow(clippy::too_many_arguments)]
fn handle_control(
    control: Control,
    shared: &Shared,
    store: &dyn CursorStore,
    base_url: &mut String,
    cursor: &mut i64,
    stopped: &mut bool,
    attempt: &mut u32,
    status_tx: &watch::Sender<(WsStatus, u32)>,
) -> Flow {
    match control {
        Control::Start => {
            *stopped = false;
            *attempt = 0;
            // While sleeping between retries, Start reconnects immediately;
            // while connected it is a no-op handled by the caller loop.
            Flow::Break
        }
        Control::Stop => {
            *stopped = true;
            *attempt = 0;
            let _ = status_tx.send((WsStatus::Disconnected, 0));
            Flow::Break
        }
        Control::ReconnectNow => {
            *stopped = false;
            *attempt = 0;
            Flow::Break
        }
        Control::SetBaseUrl(next) => {
            *base_url = resolve_base_url(&next);
            *cursor = store.load(base_url);
            shared.publish_cursor(*cursor);
            if *stopped { Flow::Continue } else { *attempt = 0; Flow::Break }
        }
        Control::SetCursor(event_id) => {
            advance_cursor(shared, store, base_url, cursor, event_id);
            Flow::Continue
        }
        Control::ResetCursor => {
            reset_cursor(shared, store, base_url, cursor);
            // Resume-from-0 must take effect now: while running, break the
            // current phase so the reconnect uses the reset cursor instead
            // of waiting out the old socket/backoff (mirrors SetBaseUrl).
            if *stopped { Flow::Continue } else { *attempt = 0; Flow::Break }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn run_loop(
    mut control_rx: mpsc::Receiver<Control>,
    events_tx: mpsc::UnboundedSender<EventEnvelope>,
    status_tx: watch::Sender<(WsStatus, u32)>,
    shared: Arc<Shared>,
    store: Arc<dyn CursorStore>,
    initial_base_url: String,
) {
    let mut base_url = resolve_base_url(&initial_base_url);
    let mut cursor = store.load(&base_url);
    shared.publish_cursor(cursor);
    let mut stopped = true;
    let mut attempt: u32 = 0;

    'outer: loop {
        if stopped {
            match control_rx.recv().await {
                Some(control) => {
                    let _ = handle_control(
                        control, &shared, store.as_ref(), &mut base_url, &mut cursor,
                        &mut stopped, &mut attempt, &status_tx,
                    );
                    continue 'outer;
                }
                None => return,
            }
        }

        let status = if attempt == 0 {
            WsStatus::Connecting
        } else {
            WsStatus::Reconnecting
        };
        let _ = status_tx.send((status, attempt));

        let url = build_ws_url(&base_url, cursor);
        match tokio_tungstenite::connect_async(url.as_str()).await {
            Ok((mut socket, _response)) => {
                attempt = 0;
                let _ = status_tx.send((WsStatus::Connected, 0));
                'inner: loop {
                    tokio::select! {
                        control = control_rx.recv() => {
                            match control {
                                Some(ctrl) => {
                                    let flow = handle_control(
                                        ctrl, &shared, store.as_ref(), &mut base_url, &mut cursor,
                                        &mut stopped, &mut attempt, &status_tx,
                                    );
                                    if flow == Flow::Break {
                                        let _ = socket.send(Message::Close(None)).await;
                                        break 'inner;
                                    }
                                }
                                None => return,
                            }
                        }
                        message = socket.next() => {
                            match message {
                                Some(Ok(Message::Text(text))) => {
                                    let outcome = parse_ws_frame(text.as_str());
                                    if outcome.malformed > 0 {
                                        shared.malformed.fetch_add(outcome.malformed, Ordering::Relaxed);
                                        tracing::warn!(
                                            malformed = outcome.malformed,
                                            "ignored malformed websocket frame(s)"
                                        );
                                    }
                                    for envelope in outcome.events {
                                        // Cursor advances only after a
                                        // successful forward: a dropped UI
                                        // receiver must not silently lose the
                                        // event — resume replays from the
                                        // last forwarded id on reconnect.
                                        let event_id = envelope.event_id;
                                        if events_tx.send(envelope).is_ok() {
                                            advance_cursor(
                                                &shared, store.as_ref(), &base_url, &mut cursor,
                                                event_id,
                                            );
                                        }
                                    }
                                }
                                Some(Ok(Message::Binary(_))) => {
                                    shared.malformed.fetch_add(1, Ordering::Relaxed);
                                    tracing::warn!("ignored binary websocket frame");
                                }
                                Some(Ok(Message::Close(_))) | None => break 'inner,
                                // Ping/Pong and any other control frames need
                                // no application handling.
                                Some(Ok(_)) => {}
                                Some(Err(err)) => {
                                    tracing::debug!(error = %err, "websocket receive failed");
                                    break 'inner;
                                }
                            }
                        }
                    }
                }
            }
            Err(err) => {
                tracing::debug!(error = %err, url, "websocket connect failed");
            }
        }

        if stopped {
            continue 'outer;
        }

        // ws.ts scheduleReconnect: attempt is incremented first, then the
        // exp backoff + jitter delay is computed from it.
        attempt += 1;
        let _ = status_tx.send((WsStatus::Reconnecting, attempt));
        let delay = backoff_delay(attempt, jitter_now());
        // Sleep out the backoff; control messages that do not request a
        // reconnect/reset (cursor updates) resume the remaining wait phase
        // instead of cutting the delay short.
        'wait: loop {
            tokio::select! {
                _ = tokio::time::sleep(delay) => break 'wait,
                control = control_rx.recv() => {
                    match control {
                        Some(ctrl) => {
                            let flow = handle_control(
                                ctrl, &shared, store.as_ref(), &mut base_url, &mut cursor,
                                &mut stopped, &mut attempt, &status_tx,
                            );
                            if flow == Flow::Continue {
                                continue 'wait;
                            }
                            break 'wait;
                        }
                        None => return,
                    }
                }
            }
        }
    }
}

/// Events pushed from the browser WebSocket callbacks into the wasm loop.
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
enum SocketEvent {
    Open,
    Text(String),
    Binary,
    Closed,
    Error,
}

/// wasm32 sleep via window.setTimeout (the tokio time driver is
/// unavailable on wasm32-unknown-unknown). Resolves immediately when no
/// window exists (non-browser embedding); the once-closure is forgotten
/// after scheduling so it stays alive until it fires.
#[cfg(target_arch = "wasm32")]
async fn wasm_sleep(millis: u64) {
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
        millis.min(i32::MAX as u64) as i32,
    );
    callback.forget();
    // The timer may be cancelled by dropping this future (select between
    // the timer and the control channel) while the JS callback still
    // fires later; sending into the dropped oneshot is a harmless no-op.
    let _ = rx.await;
}

/// wasm32 live-stream loop: the same control/state machine as the native
/// run_loop, bridged onto the browser WebSocket. Callbacks push into an
/// mpsc channel and the loop selects between socket events and control
/// messages exactly like the native socket.next()/control_rx.recv() pair.
/// Reconnect backoff uses setTimeout; a Continue control restarts the
/// full delay, matching the native wait loop. Constraints vs native:
/// ping/pong frames have no browser equivalent (the browser answers pings
/// itself), binary frames surface as non-text message data, and
/// spawn_local tasks cannot be aborted (shutdown parks the loop stopped).
#[cfg(target_arch = "wasm32")]
async fn run_loop_wasm(
    mut control_rx: mpsc::Receiver<Control>,
    events_tx: mpsc::UnboundedSender<EventEnvelope>,
    status_tx: watch::Sender<(WsStatus, u32)>,
    shared: Arc<Shared>,
    store: Arc<dyn CursorStore>,
    initial_base_url: String,
) {
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;

    let mut base_url = resolve_base_url(&initial_base_url);
    let mut cursor = store.load(&base_url);
    shared.publish_cursor(cursor);
    let mut stopped = true;
    let mut attempt: u32 = 0;

    'outer: loop {
        if stopped {
            match control_rx.recv().await {
                Some(control) => {
                    let _ = handle_control(
                        control, &shared, store.as_ref(), &mut base_url, &mut cursor,
                        &mut stopped, &mut attempt, &status_tx,
                    );
                    continue 'outer;
                }
                None => return,
            }
        }

        let status = if attempt == 0 {
            WsStatus::Connecting
        } else {
            WsStatus::Reconnecting
        };
        let _ = status_tx.send((status, attempt));

        let url = build_ws_url(&base_url, cursor);
        match web_sys::WebSocket::new(&url) {
            Ok(socket) => {
                let (socket_tx, mut socket_rx) = mpsc::unbounded_channel::<SocketEvent>();
                let onopen = Closure::wrap(Box::new({
                    let tx = socket_tx.clone();
                    move |_: web_sys::Event| {
                        let _ = tx.send(SocketEvent::Open);
                    }
                }) as Box<dyn FnMut(web_sys::Event)>);
                socket.set_onopen(Some(onopen.as_ref().unchecked_ref()));
                let onmessage = Closure::wrap(Box::new({
                    let tx = socket_tx.clone();
                    move |event: web_sys::MessageEvent| {
                        let msg = match event.data().as_string() {
                            Some(text) => SocketEvent::Text(text),
                            None => SocketEvent::Binary,
                        };
                        let _ = tx.send(msg);
                    }
                }) as Box<dyn FnMut(web_sys::MessageEvent)>);
                socket.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
                let onclose = Closure::wrap(Box::new({
                    let tx = socket_tx.clone();
                    move |_: web_sys::CloseEvent| {
                        let _ = tx.send(SocketEvent::Closed);
                    }
                }) as Box<dyn FnMut(web_sys::CloseEvent)>);
                socket.set_onclose(Some(onclose.as_ref().unchecked_ref()));
                let onerror = Closure::wrap(Box::new({
                    let tx = socket_tx.clone();
                    move |_: web_sys::ErrorEvent| {
                        let _ = tx.send(SocketEvent::Error);
                    }
                }) as Box<dyn FnMut(web_sys::ErrorEvent)>);
                socket.set_onerror(Some(onerror.as_ref().unchecked_ref()));

                'inner: loop {
                    // tokio::select needs the macros feature, unavailable on
                    // wasm32-unknown-unknown; race both channels with
                    // futures_util::future::select (control channel wins ties).
                    let control_fut = Box::pin(async { control_rx.recv().await });
                    let socket_fut = Box::pin(async { socket_rx.recv().await });
                    match futures_util::future::select(control_fut, socket_fut).await {
                        futures_util::future::Either::Left((Some(ctrl), _)) => {
                            let flow = handle_control(
                                ctrl, &shared, store.as_ref(), &mut base_url, &mut cursor,
                                &mut stopped, &mut attempt, &status_tx,
                            );
                            if flow == Flow::Break {
                                break 'inner;
                            }
                        }
                        futures_util::future::Either::Left((None, _)) => return,
                        futures_util::future::Either::Right((event, _)) => match event {
                                Some(SocketEvent::Open) => {
                                    attempt = 0;
                                    let _ = status_tx.send((WsStatus::Connected, 0));
                                }
                                Some(SocketEvent::Text(text)) => {
                                    let outcome = parse_ws_frame(text.as_str());
                                    if outcome.malformed > 0 {
                                        shared.malformed.fetch_add(outcome.malformed, Ordering::Relaxed);
                                        tracing::warn!(
                                            malformed = outcome.malformed,
                                            "ignored malformed websocket frame(s)"
                                        );
                                    }
                                    for envelope in outcome.events {
                                        // Same cursor-after-send contract as
                                        // the native loop: advance only when
                                        // the forward succeeded.
                                        let event_id = envelope.event_id;
                                        if events_tx.send(envelope).is_ok() {
                                            advance_cursor(
                                                &shared, store.as_ref(), &base_url, &mut cursor,
                                                event_id,
                                            );
                                        }
                                    }
                                }
                                Some(SocketEvent::Binary) => {
                                    shared.malformed.fetch_add(1, Ordering::Relaxed);
                                    tracing::warn!("ignored binary websocket frame");
                                }
                                Some(SocketEvent::Closed) | Some(SocketEvent::Error) | None => break 'inner,
                            }
                        }
                    }

                socket.set_onopen(None);
                socket.set_onmessage(None);
                socket.set_onclose(None);
                socket.set_onerror(None);
                let _ = socket.close();
                drop(socket_tx);
                drop(onopen);
                drop(onmessage);
                drop(onclose);
                drop(onerror);
            }
            Err(err) => {
                tracing::debug!(error = ?err, url, "websocket connect failed");
            }
        }

        if stopped {
            continue 'outer;
        }

        attempt += 1;
        let _ = status_tx.send((WsStatus::Reconnecting, attempt));
        let delay = backoff_delay(attempt, jitter_now());
        'wait: loop {
            // Race the backoff timer against control messages (same
            // select replacement rationale as the inner loop above).
            let timer_fut = Box::pin(wasm_sleep(delay.as_millis() as u64));
            let control_fut = Box::pin(async { control_rx.recv().await });
            match futures_util::future::select(timer_fut, control_fut).await {
                futures_util::future::Either::Left(((), _)) => break 'wait,
                futures_util::future::Either::Right((control, _)) => {
                    match control {
                        Some(ctrl) => {
                            let flow = handle_control(
                                ctrl, &shared, store.as_ref(), &mut base_url, &mut cursor,
                                &mut stopped, &mut attempt, &status_tx,
                            );
                            if flow == Flow::Continue {
                                continue 'wait;
                            }
                            break 'wait;
                        }
                        None => return,
                    }
                }
            }
        }
    }
}
/// Live event-stream client (ws.ts `KumoWsClient`).
///
/// Owns a background task that connects, streams, and reconnects. Envelopes
/// arrive on the channel handed out by [`KumoWsClient::take_events`];
/// status and cursor are also published on watch channels. Dropping the
/// client (or calling [`KumoWsClient::shutdown`]) ends the task.
pub struct KumoWsClient {
    control_tx: mpsc::Sender<Control>,
    events_rx: std::sync::Mutex<Option<mpsc::UnboundedReceiver<EventEnvelope>>>,
    status_rx: watch::Receiver<(WsStatus, u32)>,
    cursor_rx: watch::Receiver<i64>,
    shared: Arc<Shared>,
    #[cfg(not(target_arch = "wasm32"))]
    task: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl std::fmt::Debug for KumoWsClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KumoWsClient")
            .field("cursor", &self.cursor())
            .field("malformed_count", &self.malformed_count())
            .finish_non_exhaustive()
    }
}

impl KumoWsClient {
    /// Creates a client streaming from `base_url` with `store` persisting
    /// the resume cursor. The background task starts immediately but stays
    /// stopped until [`KumoWsClient::start`] (ws.ts constructor parity).
    pub fn new(base_url: impl AsRef<str>, store: Arc<dyn CursorStore>) -> Self {
        let (control_tx, control_rx) = mpsc::channel(16);
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let (status_tx, status_rx) = watch::channel((WsStatus::Disconnected, 0u32));
        let (cursor_tx, cursor_rx) = watch::channel(0i64);
        let shared = Arc::new(Shared {
            cursor: AtomicI64::new(0),
            malformed: AtomicU64::new(0),
            cursor_tx,
        });
        #[cfg(not(target_arch = "wasm32"))]
        let task = tokio::spawn(run_loop(
            control_rx,
            events_tx,
            status_tx,
            Arc::clone(&shared),
            store,
            base_url.as_ref().to_string(),
        ));
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(run_loop_wasm(
            control_rx,
            events_tx,
            status_tx,
            Arc::clone(&shared),
            store,
            base_url.as_ref().to_string(),
        ));
        Self {
            control_tx,
            events_rx: std::sync::Mutex::new(Some(events_rx)),
            status_rx,
            cursor_rx,
            shared,
            #[cfg(not(target_arch = "wasm32"))]
            task: std::sync::Mutex::new(Some(task)),
        }
    }

    /// Takes ownership of the envelope receiver (single consumer, like the
    /// ws.ts onEvent callback). Returns None when already taken.
    pub fn take_events(&self) -> Option<mpsc::UnboundedReceiver<EventEnvelope>> {
        self.events_rx.lock().ok().and_then(|mut slot| slot.take())
    }

    /// Current (status, attempt) pair (ws.ts onStatusChange payload).
    pub fn status(&self) -> (WsStatus, u32) {
        *self.status_rx.borrow()
    }

    /// A clone of the status watch channel for change subscribers.
    pub fn status_receiver(&self) -> watch::Receiver<(WsStatus, u32)> {
        self.status_rx.clone()
    }

    /// A clone of the cursor watch channel; notified whenever the
    /// persisted cursor advances (ws.ts onCursorChange).
    pub fn cursor_receiver(&self) -> watch::Receiver<i64> {
        self.cursor_rx.clone()
    }

    /// Current resume cursor.
    pub fn cursor(&self) -> i64 {
        self.shared.cursor.load(Ordering::Relaxed)
    }

    /// Number of malformed frames ignored so far (plan 11 §2 counter).
    pub fn malformed_count(&self) -> u64 {
        self.shared.malformed.load(Ordering::Relaxed)
    }

    fn send(&self, control: Control) {
        let _ = self.control_tx.try_send(control);
    }

    /// Starts (or restarts) streaming with a fresh attempt counter.
    pub fn start(&self) {
        self.send(Control::Start);
    }

    /// Stops streaming; publishes (Disconnected, 0). The task stays alive
    /// so a later [`KumoWsClient::start`] works without recreation.
    pub fn stop(&self) {
        self.send(Control::Stop);
    }

    /// Drops the current socket and reconnects immediately (attempt reset).
    pub fn reconnect_now(&self) {
        self.send(Control::ReconnectNow);
    }

    /// Switches endpoint: reloads that base URL's cursor (ws.ts
    /// `setBaseUrl`) and reconnects when running.
    pub fn set_base_url(&self, base_url: impl AsRef<str>) {
        self.send(Control::SetBaseUrl(base_url.as_ref().to_string()));
    }

    /// Advances the persisted cursor when `event_id` is ahead (ws.ts
    /// `setCursor`); stale or ephemeral ids are ignored.
    pub fn set_cursor(&self, event_id: i64) {
        self.send(Control::SetCursor(event_id));
    }

    /// Resets the persisted cursor to 0 (ws.ts `resetCursor`).
    pub fn reset_cursor(&self) {
        self.send(Control::ResetCursor);
    }

    /// Polling fallback (plan 11 §2): reads events after the current cursor
    /// via `GET /api/events?since=`, advances/persists the cursor per
    /// envelope, and returns them in order.
    pub async fn poll_events(
        &self,
        api: &KumoApiClient,
    ) -> Result<Vec<EventEnvelope>, ClientError> {
        let events = api.list_events(self.cursor()).await?;
        for envelope in &events {
            self.set_cursor(envelope.event_id);
        }
        Ok(events)
    }

    /// Aborts the background task (app shutdown override; dropping the
    /// client also ends it once the control channel closes).
    pub async fn shutdown(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(mut slot) = self.task.lock() {
            if let Some(handle) = slot.take() {
                handle.abort();
            }
        }
        // wasm32: spawn_local tasks cannot be aborted; parking the loop in
        // the stopped state is the closest equivalent (the task then waits
        // on the control channel until the client is dropped).
        #[cfg(target_arch = "wasm32")]
        self.stop();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::cursor::InMemoryCursorStore;
    use std::time::Duration;
    use tokio::net::TcpListener;

    fn envelope_json(event_id: i64, delta: &str) -> String {
        // Built with json! so no manual brace escaping can drift.
        serde_json::json!({
            "event_id": event_id,
            "bot_id": "bot-1",
            "kind": {
                "type": "text_delta",
                "data": {"turn_id": "t1", "delta": delta},
            },
            "created_at": "2026-01-01T00:00:00Z",
        })
        .to_string()
    }

    #[test]
    fn backoff_curve_is_1s_doubling_to_30s_cap() {
        let expected_secs = [1u64, 2, 4, 8, 16, 30, 30, 30];
        for (index, secs) in expected_secs.iter().enumerate() {
            let attempt = index as u32 + 1;
            assert_eq!(
                backoff_base_delay(attempt),
                Duration::from_secs(*secs),
                "attempt {attempt}"
            );
        }
        assert_eq!(backoff_base_delay(0), Duration::from_secs(1));
        assert_eq!(backoff_base_delay(u32::MAX), Duration::from_secs(30));
    }

    #[test]
    fn backoff_delay_adds_jitter_on_top_of_base() {
        assert_eq!(
            backoff_delay(1, Duration::from_millis(399)),
            Duration::from_millis(1399)
        );
        assert_eq!(
            backoff_delay(9, Duration::from_millis(1)),
            Duration::from_secs(30) + Duration::from_millis(1)
        );
    }

    #[test]
    fn parse_single_envelope_frame() {
        let outcome = parse_ws_frame(&envelope_json(7, "hi"));
        assert_eq!(outcome.malformed, 0);
        assert_eq!(outcome.events.len(), 1);
        assert_eq!(outcome.events[0].event_id, 7);
    }

    #[test]
    fn parse_array_frame_fans_out() {
        let text = format!("[{},{}]", envelope_json(1, "a"), envelope_json(2, "b"));
        let outcome = parse_ws_frame(&text);
        assert_eq!(outcome.malformed, 0);
        assert_eq!(outcome.events.len(), 2);
        assert_eq!(outcome.events[1].event_id, 2);
    }

    #[test]
    fn parse_garbage_frame_counts_one_malformed() {
        let outcome = parse_ws_frame("this is not json {");
        assert!(outcome.events.is_empty());
        assert_eq!(outcome.malformed, 1);
        let outcome = parse_ws_frame("42");
        assert_eq!(outcome.malformed, 1);
    }

    #[test]
    fn parse_array_with_one_bad_element_keeps_good_and_counts_bad() {
        let text = format!("[{},{{\"nope\":true}}]", envelope_json(3, "x"));
        let outcome = parse_ws_frame(&text);
        assert_eq!(outcome.events.len(), 1);
        assert_eq!(outcome.events[0].event_id, 3);
        assert_eq!(outcome.malformed, 1);
    }

    #[test]
    fn parse_object_missing_fields_counts_malformed() {
        let outcome = parse_ws_frame(r#"{"event_id":1}"#);
        assert!(outcome.events.is_empty());
        assert_eq!(outcome.malformed, 1);
    }

    #[tokio::test]
    async fn mock_ws_stream_advances_cursor_and_counts_malformed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://127.0.0.1:{port}");

        let server_handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            // Persisted envelope, garbage frame, ephemeral delta (id 0),
            // then a batched array frame.
            socket
                .send(Message::Text(envelope_json(41, "a").into()))
                .await
                .unwrap();
            socket
                .send(Message::Text("garbage{".to_string().into()))
                .await
                .unwrap();
            socket
                .send(Message::Text(envelope_json(0, "streaming").into()))
                .await
                .unwrap();
            let batch = format!("[{}]", envelope_json(42, "b"));
            socket.send(Message::Text(batch.into())).await.unwrap();
            tokio::time::sleep(Duration::from_millis(150)).await;
        });

        let store = Arc::new(InMemoryCursorStore::new());
        let client = KumoWsClient::new(&base_url, Arc::clone(&store) as Arc<dyn CursorStore>);
        let mut events = client.take_events().unwrap();
        client.start();

        let mut received_ids = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while received_ids.len() < 3 {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let envelope = tokio::time::timeout(remaining, events.recv())
                .await
                .expect("timed out waiting for ws envelopes")
                .expect("events channel closed");
            received_ids.push(envelope.event_id);
        }
        assert_eq!(received_ids, vec![41, 0, 42]);

        // Cursor persisted at the last persisted id; ephemeral 0 never moved it.
        assert_eq!(client.cursor(), 42);
        assert_eq!(store.load(&base_url), 42);
        assert_eq!(client.malformed_count(), 1);
        assert_eq!(client.status().0, WsStatus::Connected);

        client.stop();
        client.shutdown().await;
        let _ = server_handle.await;
    }

    #[tokio::test]
    async fn mock_ws_resume_cursor_sent_on_connect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://127.0.0.1:{port}");

        let (request_tx, request_rx) = tokio::sync::oneshot::channel::<String>();
        let server_handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            // Peek (without consuming) at the HTTP upgrade request so the
            // handshake below still sees the full request on the stream.
            let mut peek_buf = [0u8; 4096];
            let mut request_text = String::new();
            for _ in 0..50 {
                match stream.peek(&mut peek_buf).await {
                    Ok(n) => {
                        request_text = String::from_utf8_lossy(&peek_buf[..n]).to_string();
                        if request_text.contains("\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let _ = request_tx.send(request_text);
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
            let _ = socket.send(Message::Close(None)).await;
        });

        let store = Arc::new(InMemoryCursorStore::new());
        store.save(&base_url, 99);
        let client = KumoWsClient::new(&base_url, Arc::clone(&store) as Arc<dyn CursorStore>);
        client.start();
        let request_text = tokio::time::timeout(Duration::from_secs(5), request_rx)
            .await
            .expect("timed out waiting for the ws handshake")
            .unwrap();
        let request_line = request_text.lines().next().unwrap_or_default();
        assert!(
            request_line.contains("/ws?resume_from=99"),
            "handshake must resume from the persisted cursor, got: {request_line}"
        );
        assert_eq!(client.cursor(), 99);
        client.shutdown().await;
        let _ = server_handle.await;
    }
}
