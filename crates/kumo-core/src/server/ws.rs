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

async fn handle_socket(mut socket: WebSocket, state: AppState, resume_from: i64) {
    // Subscribe BEFORE querying SQLite so live events emitted concurrently are never lost.
    let mut rx = state.event_tx.subscribe();
    let mut last_sent_id = resume_from;

    match state.db.events_since(resume_from, None).await {
        Ok(missed) => {
            for ev in missed {
                let id = ev.event_id;
                match serde_json::to_string(&ev) {
                    Ok(json_text) => {
                        if socket.send(Message::Text(json_text.into())).await.is_err() {
                            return;
                        }
                        last_sent_id = last_sent_id.max(id);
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
                        if ev.event_id <= last_sent_id {
                            continue;
                        }
                        match serde_json::to_string(&ev) {
                            Ok(json_text) => {
                                if socket.send(Message::Text(json_text.into())).await.is_err() {
                                    break;
                                }
                                last_sent_id = ev.event_id;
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
                                    if ev.event_id <= last_sent_id {
                                        continue;
                                    }
                                    if let Ok(json_text) = serde_json::to_string(&ev) {
                                        if socket.send(Message::Text(json_text.into())).await.is_err() {
                                            return;
                                        }
                                        last_sent_id = ev.event_id;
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
