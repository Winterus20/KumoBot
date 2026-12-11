use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use kumo_proto::{
    ArchivedBotSummary, BotDeleteMode, BotProfile, ClearChatResponse, CreateBotRequest,
    DeleteArchivedResponse, DeleteBotRequest, DeleteBotResponse, MemoryItemDto, UpdateBotRequest,
    UpdateMemoryPinRequest,
};
use serde::{Deserialize, Serialize};

use super::messages::remove_attachment_files;
use super::ApiError;
use crate::AppState;

#[derive(Debug, Serialize, Deserialize)]
pub struct CancelBotResponse {
    pub bot_id: String,
    pub cancelled: bool,
}

pub async fn list_bots(State(state): State<AppState>) -> Result<Json<Vec<BotProfile>>, ApiError> {
    Ok(Json(state.bot_manager.list_bots().await?))
}

pub async fn create_bot(
    State(state): State<AppState>,
    Json(req): Json<CreateBotRequest>,
) -> Result<(StatusCode, Json<BotProfile>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("bot name cannot be empty"));
    }
    let bot = state.bot_manager.create_bot(req).await?;
    Ok((StatusCode::CREATED, Json(bot)))
}

pub async fn update_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotRequest>,
) -> Result<Json<BotProfile>, ApiError> {
    let updated = state
        .bot_manager
        .update_bot(&id, req)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("bot '{id}' not found")))?;
    Ok(Json(updated))
}

pub async fn set_primary_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BotProfile>, ApiError> {
    let updated = state.bot_manager.set_primary(&id).await?;
    Ok(Json(updated))
}

/// Deletes a bot: archive soft-deletes it and archives its messages,
/// complete permanently removes bot, messages, and memories. The
/// primary bot is refused with 409.
pub async fn delete_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DeleteBotRequest>,
) -> Result<Json<DeleteBotResponse>, ApiError> {
    // Complete mode removes the files too; archive keeps them with the bot.
    let paths = if req.mode == BotDeleteMode::Complete {
        state
            .db
            .list_attachments_for_bot(&id)
            .await?
            .iter()
            .map(|a| a.rel_path.clone())
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let resp = state.bot_manager.delete_bot(&id, req.mode).await?;
    remove_attachment_files(&state, &paths).await;
    Ok(Json(resp))
}

/// Lists soft-deleted (archived) bots with archived-message counts.
pub async fn list_archived_bots(
    State(state): State<AppState>,
) -> Result<Json<Vec<ArchivedBotSummary>>, ApiError> {
    Ok(Json(state.bot_manager.list_archived_bots().await?))
}

/// Permanently deletes an archived bot (complete mode).
pub async fn delete_archived_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteBotResponse>, ApiError> {
    let paths = state
        .db
        .list_attachments_for_bot(&id)
        .await?
        .iter()
        .map(|a| a.rel_path.clone())
        .collect::<Vec<_>>();
    let resp = state.bot_manager.delete_archived_bot(&id).await?;
    remove_attachment_files(&state, &paths).await;
    Ok(Json(resp))
}

/// Clears a bot's chat: durable facts are flushed to memory first, then the active
/// messages are archived (kept in the vault) and the bot compaction state is reset.
pub async fn clear_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ClearChatResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    if state.agent_loop.is_turn_active(&id) {
        return Err(ApiError::conflict(
            "cannot clear a bot chat while a turn is running",
        ));
    }
    let flushed_memories = state.agent_loop.flush_bot_facts(&id).await?;
    let archived_messages = state.db.archive_bot_messages(&id).await?;
    state.db.update_bot_compaction(&id, None, None).await?;
    Ok(Json(ClearChatResponse {
        bot_id: id,
        archived_messages,
        flushed_memories,
    }))
}

pub async fn list_bot_memories(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<MemoryItemDto>>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    Ok(Json(state.db.list_memories(&id, None, 100).await?))
}

pub async fn delete_archived_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteArchivedResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let paths = state
        .db
        .list_attachments_for_archived_messages(&id)
        .await?
        .iter()
        .map(|a| a.rel_path.clone())
        .collect::<Vec<_>>();
    let deleted = state.db.delete_archived_messages(&id).await?;
    remove_attachment_files(&state, &paths).await;
    Ok(Json(DeleteArchivedResponse { deleted }))
}

pub async fn update_memory_pin(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateMemoryPinRequest>,
) -> Result<Json<MemoryItemDto>, ApiError> {
    let updated = state
        .db
        .set_memory_pinned(&id, req.pinned)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("memory '{id}' not found")))?;
    Ok(Json(updated))
}

pub async fn cancel_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CancelBotResponse>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let cancelled = state.agent_loop.cancel_turn(&id);
    Ok(Json(CancelBotResponse {
        bot_id: id,
        cancelled,
    }))
}
