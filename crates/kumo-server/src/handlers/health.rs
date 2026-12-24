use axum::extract::{Query, State};
use axum::Json;
use kumo_proto::EventEnvelope;
use serde::Deserialize;
use serde_json::json;

use super::ApiError;
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct EventsQuery {
    pub since: Option<i64>,
    pub limit: Option<usize>,
}

pub async fn api_not_found() -> ApiError {
    ApiError::not_found("API endpoint not found")
}

/// Explain what `active_bots` actually counts, so operators do not read it as
/// "HTTP connections" or "turns currently executing".
const ACTIVE_TURN_SEMANTICS: &str = "active_bots/active_turns count turns holding a live \
cancellation token: queued-but-not-yet-executing turns are included. journal_running_turns is the \
durable count of turns whose journal row is still 'running'; queued_turns is the derived \
difference (an upper bound) between the two.";

/// Liveness probe plus turn/plugin telemetry.
///
/// The payload is built as JSON (not `HealthResponse`) because the clarifying
/// counters are additive and `kumo-proto` is a frozen contract. Every field the
/// UI reads (`status`, `version`, `uptime_secs`, `active_bots`,
/// `active_plugins`) keeps its name and type.
pub async fn get_health(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let active_plugins = state.plugin_manager.active_plugin_count().await;
    let active_turns = state.agent_loop.active_turn_count();
    let (journal_running_turns, journal_error) = match state.db.unfinished_turns().await {
        Ok(turns) => (turns.len() as u32, None),
        Err(err) => {
            // Health must stay available even if the journal table is unhappy,
            // but it must not claim "ok" while the database is failing.
            tracing::warn!(error = %err, "health: failed to read turn journal counts");
            (0, Some(err.to_string()))
        }
    };
    let queued_turns = active_turns.saturating_sub(journal_running_turns);

    // Newest persisted event id, so a client can detect a resume cursor
    // that outlived the event log (the store was replaced or rebuilt and
    // ids restarted low) instead of silently missing every persisted
    // frame. Additive JSON: kumo-proto stays frozen.
    let event_head = match state.db.latest_event_id().await {
        Ok(head) => Some(head),
        Err(err) => {
            tracing::warn!(error = %err, "health: failed to read event head");
            None
        }
    };

    Ok(Json(json!({
        "status": if journal_error.is_some() { "degraded" } else { "ok" },
        "journal_error": journal_error,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": state.started_at.elapsed().as_secs(),
        "active_bots": active_turns,
        "active_plugins": active_plugins,
        "active_turns": active_turns,
        "queued_turns": queued_turns,
        "journal_running_turns": journal_running_turns,
        "active_turn_semantics": ACTIVE_TURN_SEMANTICS,
        "event_head": event_head,
    })))
}

pub async fn list_events(
    State(state): State<AppState>,
    Query(query): Query<EventsQuery>,
) -> Result<Json<Vec<EventEnvelope>>, ApiError> {
    let since = query.since.unwrap_or(0).max(0);
    let limit = query.limit.unwrap_or(500).min(5000);
    let events = state.db.events_since(since, Some(limit)).await?;
    Ok(Json(events))
}
