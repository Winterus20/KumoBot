use std::sync::atomic::Ordering;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use kumo_proto::EventEnvelope;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

use crate::config::build_ws_url;

use super::*;

#[cfg(not(target_arch = "wasm32"))]
pub(super) async fn run_loop(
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
                        control,
                        &shared,
                        store.as_ref(),
                        &mut base_url,
                        &mut cursor,
                        &mut stopped,
                        &mut attempt,
                        &status_tx,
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
