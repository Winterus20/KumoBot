use std::sync::atomic::Ordering;
use std::sync::Arc;

use kumo_proto::EventEnvelope;
use tokio::sync::{mpsc, watch};

use crate::config::build_ws_url;

use super::*;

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
pub(super) async fn run_loop_wasm(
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
                })
                    as Box<dyn FnMut(web_sys::MessageEvent)>);
                socket.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
                let onclose = Closure::wrap(Box::new({
                    let tx = socket_tx.clone();
                    move |_: web_sys::CloseEvent| {
                        let _ = tx.send(SocketEvent::Closed);
                    }
                })
                    as Box<dyn FnMut(web_sys::CloseEvent)>);
                socket.set_onclose(Some(onclose.as_ref().unchecked_ref()));
                let onerror = Closure::wrap(Box::new({
                    let tx = socket_tx.clone();
                    move |_: web_sys::ErrorEvent| {
                        let _ = tx.send(SocketEvent::Error);
                    }
                })
                    as Box<dyn FnMut(web_sys::ErrorEvent)>);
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
                                ctrl,
                                &shared,
                                store.as_ref(),
                                &mut base_url,
                                &mut cursor,
                                &mut stopped,
                                &mut attempt,
                                &status_tx,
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
                                    shared
                                        .malformed
                                        .fetch_add(outcome.malformed, Ordering::Relaxed);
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
                                            &shared,
                                            store.as_ref(),
                                            &base_url,
                                            &mut cursor,
                                            event_id,
                                        );
                                    }
                                }
                            }
                            Some(SocketEvent::Binary) => {
                                shared.malformed.fetch_add(1, Ordering::Relaxed);
                                tracing::warn!("ignored binary websocket frame");
                            }
                            Some(SocketEvent::Closed) | Some(SocketEvent::Error) | None => {
                                break 'inner
                            }
                        },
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
                futures_util::future::Either::Right((control, _)) => match control {
                    Some(ctrl) => {
                        let flow = handle_control(
                            ctrl,
                            &shared,
                            store.as_ref(),
                            &mut base_url,
                            &mut cursor,
                            &mut stopped,
                            &mut attempt,
                            &status_tx,
                        );
                        if flow == Flow::Continue {
                            continue 'wait;
                        }
                        break 'wait;
                    }
                    None => return,
                },
            }
        }
    }
}
