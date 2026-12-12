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
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use kumo_proto::EventEnvelope;
use tokio::sync::watch;

use crate::config::resolve_base_url;
use crate::cursor::CursorStore;

mod client;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use client::KumoWsClient;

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
        Err(_) => {
            return FrameOutcome {
                events: Vec::new(),
                malformed: 1,
            }
        }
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
            Ok(envelope) => FrameOutcome {
                events: vec![envelope],
                malformed: 0,
            },
            Err(_) => FrameOutcome {
                events: Vec::new(),
                malformed: 1,
            },
        },
        _ => FrameOutcome {
            events: Vec::new(),
            malformed: 1,
        },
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
            if *stopped {
                Flow::Continue
            } else {
                *attempt = 0;
                Flow::Break
            }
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
            if *stopped {
                Flow::Continue
            } else {
                *attempt = 0;
                Flow::Break
            }
        }
    }
}
