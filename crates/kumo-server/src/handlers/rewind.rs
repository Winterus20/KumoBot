use axum::extract::{Path, State};
use axum::Json;
use kumo_agent::AgentError;
use kumo_proto::{RewindPreviewResponse, RewindRequest, RewindResponse};
use kumo_store::StoreError;

use super::ApiError;
use crate::AppState;

/// Shared error mapping for the rewind endpoints: a running turn is a
/// conflict; a store validation failure is a 404 when the target message
/// was not found and a 400 for any other invalid target (e.g. non-user).
fn map_rewind_error(err: AgentError) -> ApiError {
    match err {
        AgentError::TurnActive(_) => ApiError::conflict("cannot rewind while a turn is running"),
        AgentError::Store(StoreError::Validation(msg)) => {
            if msg.contains("not found") {
                ApiError::not_found(msg)
            } else {
                ApiError::bad_request(msg)
            }
        }
        other => other.into(),
    }
}

/// Rewinds a bot's chat to the given user message.
///
/// `Conversation` truncates the messages only; `Everything` additionally
/// restores the workspace tree and bot long-term memories to the turn
/// checkpoint. A running turn refuses the rewind with 409.
pub async fn rewind_messages(
    State(state): State<AppState>,
    Path((id, message_id)): Path<(String, String)>,
    Json(req): Json<RewindRequest>,
) -> Result<Json<RewindResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    if state.agent_loop.is_turn_active(&id) {
        return Err(ApiError::conflict(
            "cannot rewind while a turn is running",
        ));
    }

    let outcome = state
        .agent_loop
        .rewind_to_message(&id, &message_id, req.mode)
        .await
        .map_err(map_rewind_error)?;

    Ok(Json(RewindResponse {
        bot_id: id,
        message_id,
        mode: req.mode,
        prompt: outcome.prompt,
        removed_messages: outcome.removed_messages,
        restored_files: outcome.restored_files,
        deleted_files: outcome.deleted_files,
        workspace_restored: outcome.workspace_restored,
        warning: outcome.warning,
    }))
}

/// Dry-run of a rewind: reports how many messages would be removed and which
/// workspace files would be restored or deleted, without changing anything.
pub async fn rewind_preview(
    State(state): State<AppState>,
    Path((id, message_id)): Path<(String, String)>,
) -> Result<Json<RewindPreviewResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    if state.agent_loop.is_turn_active(&id) {
        return Err(ApiError::conflict(
            "cannot rewind while a turn is running",
        ));
    }

    let preview = state
        .agent_loop
        .preview_rewind(&id, &message_id)
        .await
        .map_err(map_rewind_error)?;

    Ok(Json(RewindPreviewResponse {
        removed_messages: preview.removed_messages,
        restored_files: preview.restored_files,
        deleted_files: preview.deleted_files,
        workspace_restored: preview.workspace_restored,
        warning: preview.warning,
    }))
}
