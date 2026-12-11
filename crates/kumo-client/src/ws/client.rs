use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;

use kumo_proto::EventEnvelope;
use tokio::sync::{mpsc, watch};

use crate::api::KumoApiClient;
use crate::cursor::CursorStore;
use crate::error::ClientError;

#[cfg(not(target_arch = "wasm32"))]
use super::native::run_loop;
#[cfg(target_arch = "wasm32")]
use super::wasm::run_loop_wasm;

use super::*;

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
