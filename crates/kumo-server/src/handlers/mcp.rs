use axum::extract::State;
use axum::Json;
use kumo_proto::{McpServerConfig, McpServerSummary};

use super::ApiError;
use crate::AppState;

pub async fn list_mcp_servers(
    State(state): State<AppState>,
) -> Result<Json<Vec<McpServerSummary>>, ApiError> {
    Ok(Json(state.mcp_manager.list_servers().await))
}

pub async fn upsert_mcp_server(
    State(state): State<AppState>,
    Json(config): Json<McpServerConfig>,
) -> Result<Json<McpServerSummary>, ApiError> {
    if config.id.trim().is_empty() {
        return Err(ApiError::bad_request("MCP server id cannot be empty"));
    }
    Ok(Json(state.mcp_manager.add_or_update_server(config).await))
}
