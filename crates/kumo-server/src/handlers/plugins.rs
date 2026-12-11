use axum::extract::{Path, Query, State};
use axum::Json;
use kumo_proto::{PluginLogEntry, PluginSummary, UiActionRequest, UiActionResponse, UiPanel};
use serde::Deserialize;

use super::ApiError;
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct PluginLogsQuery {
    pub plugin_id: Option<String>,
}

pub async fn list_plugins(
    State(state): State<AppState>,
) -> Result<Json<Vec<PluginSummary>>, ApiError> {
    Ok(Json(state.plugin_manager.list_plugins().await))
}

pub async fn reload_plugin(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PluginSummary>, ApiError> {
    let summary = state
        .plugin_manager
        .load_or_reload_plugin(&id, false)
        .await?;
    Ok(Json(summary))
}

pub async fn approve_plugin(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PluginSummary>, ApiError> {
    let summary = state.plugin_manager.approve_plugin(&id).await?;
    Ok(Json(summary))
}

pub async fn list_plugin_logs(
    State(state): State<AppState>,
    Query(query): Query<PluginLogsQuery>,
) -> Result<Json<Vec<PluginLogEntry>>, ApiError> {
    Ok(Json(
        state.plugin_manager.list_logs(query.plugin_id.as_deref()),
    ))
}

pub async fn list_ui_panels(State(state): State<AppState>) -> Result<Json<Vec<UiPanel>>, ApiError> {
    Ok(Json(state.plugin_manager.list_panels().await))
}

pub async fn dispatch_ui_action(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut req): Json<UiActionRequest>,
) -> Result<Json<UiActionResponse>, ApiError> {
    if req.panel_id.trim().is_empty() {
        req.panel_id = id.clone();
    }
    let resp = state.plugin_manager.dispatch_panel_action(&id, req).await?;
    Ok(Json(resp))
}
