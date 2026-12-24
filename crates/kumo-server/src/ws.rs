use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use tracing::{debug, warn};

use super::AppState;

#[derive(Debug, Deserialize)]
pub struct WsQuery {
    pub resume_from: Option<i64>,
}

/// WebSocket endpoint `/ws?resume_from=<event_id>` replaying missed SQLite events then streaming live broadcasts.
pub async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(query): Query<WsQuery>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let resume_from = query.resume_from.unwrap_or(0).max(0);
    ws.on_upgrade(move |socket| handle_socket(socket, state, resume_from))
}

/// Decides whether a live broadcast frame is written to the socket.
///
/// `event_id == 0` is the **ephemeral/live-only sentinel**: the agent loop emits streaming
/// `text_delta` / tool-activity frames that are never persisted to SQLite and therefore carry
/// no resumable id. Those frames must reach the socket (the UI renders streaming text from
/// them) but must never move the resume cursor:
///
/// * a fresh client starts at `resume_from = 0`, so `0 <= 0` would silently drop every delta;
/// * a lagged client must never be rewound to `0`, which would replay the whole event table.
///
/// Any id `> 0` is a persisted event and only goes out once per cursor position.
fn should_forward(event_id: i64, last_sent_id: i64) -> bool {
    if event_id == 0 {
        return true;
    }
    event_id > last_sent_id
}

/// Resume point this socket actually uses. A client cursor greater than the
/// newest persisted id names events the daemon no longer has: the store was
/// replaced, restored or rebuilt and ids restarted low, so the client's stored
/// cursor now points past the head of the log. Trusting it would silence every
/// persisted frame for the whole life of this socket — streaming deltas keep
/// arriving because they bypass the cursor, while `turn_completed` never does,
/// and the turn stays open forever. Clamping to the head keeps the live stream
/// coherent, and clamping rather than zeroing still honours a cursor that is
/// merely behind: a behind-cursor replays its gap as it always did.
fn effective_resume(resume_from: i64, head: i64) -> i64 {
    resume_from.clamp(0, head.max(0))
}

/// Advanced the cursor for persisted events only; ephemeral (`0`) frames leave it untouched.
fn advance_cursor(last_sent_id: &mut i64, event_id: i64) {
    if event_id > 0 {
        *last_sent_id = (*last_sent_id).max(event_id);
    }
}

/// SQLite rows always carry `event_id > 0`; the guard keeps a malformed row from poisoning the
/// cursor used by replay and lag recovery.
fn is_persisted_event(event_id: i64) -> bool {
    event_id > 0
}

async fn handle_socket(mut socket: WebSocket, state: AppState, resume_from: i64) {
    // Subscribe BEFORE querying SQLite so live events emitted concurrently are never lost.
    let mut rx = state.event_tx.subscribe();
    let head = match state.db.latest_event_id().await {
        Ok(head) => head,
        Err(err) => {
            warn!(error = %err, "failed to read the newest persisted event id for the WebSocket resume cursor");
            resume_from
        }
    };
    let resume = effective_resume(resume_from, head);
    if resume != resume_from {
        warn!(
            resume_from,
            head,
            "client resume cursor is ahead of the event log; resuming from head"
        );
    }
    let mut last_sent_id = resume;

    match state.db.events_since(resume, None).await {
        Ok(missed) => {
            for ev in missed {
                // Defensive: replay is a SQLite path, so `0` never shows up here. Skipping it
                // keeps an ephemeral frame from ever advancing the resume cursor.
                if !is_persisted_event(ev.event_id) {
                    continue;
                }
                let id = ev.event_id;
                match serde_json::to_string(&ev) {
                    Ok(json_text) => {
                        if socket.send(Message::Text(json_text.into())).await.is_err() {
                            return;
                        }
                        advance_cursor(&mut last_sent_id, id);
                    }
                    Err(err) => {
                        warn!(error = %err, "failed to serialize replay EventEnvelope");
                    }
                }
            }
        }
        Err(err) => {
            warn!(error = %err, resume_from, "failed to replay SQLite events for WebSocket");
        }
    }

    loop {
        tokio::select! {
            recv_res = rx.recv() => {
                match recv_res {
                    Ok(ev) => {
                        if !should_forward(ev.event_id, last_sent_id) {
                            continue;
                        }
                        match serde_json::to_string(&ev) {
                            Ok(json_text) => {
                                if socket.send(Message::Text(json_text.into())).await.is_err() {
                                    break;
                                }
                                advance_cursor(&mut last_sent_id, ev.event_id);
                            }
                            Err(err) => {
                                warn!(error = %err, "failed to serialize live EventEnvelope");
                            }
                        }
                    }
                    Err(RecvError::Lagged(skipped)) => {
                        debug!(skipped, last_sent_id, "WebSocket broadcast lagged; catching up from SQLite");
                        match state.db.events_since(last_sent_id, None).await {
                            Ok(missed) => {
                                for ev in missed {
                                    if !is_persisted_event(ev.event_id) {
                                        continue;
                                    }
                                    if !should_forward(ev.event_id, last_sent_id) {
                                        continue;
                                    }
                                    if let Ok(json_text) = serde_json::to_string(&ev) {
                                        if socket.send(Message::Text(json_text.into())).await.is_err() {
                                            return;
                                        }
                                        advance_cursor(&mut last_sent_id, ev.event_id);
                                    }
                                }
                            }
                            Err(err) => {
                                warn!(error = %err, "failed to catch up lagged WebSocket from SQLite");
                            }
                        }
                    }
                    Err(RecvError::Closed) => {
                        break;
                    }
                }
            }
            inbound = socket.recv() => {
                match inbound {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{advance_cursor, effective_resume, is_persisted_event, should_forward};

    #[test]
    fn ephemeral_events_are_forwarded_without_touching_the_cursor() {
        // Fresh client at resume_from = 0: streaming deltas must still be delivered.
        assert!(should_forward(0, 0));
        // Reconnecting client at any cursor: deltas are live-only, always forwarded.
        assert!(should_forward(0, 42));
        assert!(should_forward(0, i64::MAX));

        let mut cursor = 7;
        advance_cursor(&mut cursor, 0);
        assert_eq!(
            cursor, 7,
            "ephemeral event must not advance the resume cursor"
        );
    }

    #[test]
    fn persisted_events_are_delivered_exactly_once_per_cursor() {
        assert!(should_forward(1, 0));
        assert!(should_forward(5, 4));
        assert!(!should_forward(4, 4));
        assert!(!should_forward(3, 4));

        let mut cursor = 4;
        advance_cursor(&mut cursor, 5);
        assert_eq!(cursor, 5);
        // A late duplicate must not rewind the cursor.
        advance_cursor(&mut cursor, 2);
        assert_eq!(cursor, 5);
        advance_cursor(&mut cursor, 0);
        assert_eq!(cursor, 5);
    }

    #[test]
    fn only_positive_ids_are_persisted() {
        assert!(!is_persisted_event(0));
        assert!(!is_persisted_event(-1));
        assert!(is_persisted_event(1));
    }

    #[test]
    fn impossible_resume_is_clamped_to_the_event_head() {
        assert_eq!(
            effective_resume(10406, 99),
            99,
            "a stored cursor ahead of the log must not silence the stream"
        );
        // A cursor sitting exactly on the head is legitimate: it just waits for new events.
        assert_eq!(effective_resume(5, 5), 5);
        // A cursor behind the head keeps its place so the replay still covers the gap.
        assert_eq!(effective_resume(3, 9), 3);
        assert_eq!(effective_resume(0, 0), 0);
        // Negative cursors collapse to the start instead of replaying from a nonsense id.
        assert_eq!(effective_resume(-7, 4), 0);
        // An empty log (head 0) offers nothing to resume from.
        assert_eq!(effective_resume(10, 0), 0);
    }
}
