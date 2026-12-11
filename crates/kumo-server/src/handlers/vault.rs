use axum::extract::{Path, State};
use axum::Json;
use kumo_proto::{ProviderKind, SetVaultKeyRequest, VaultKeyEntry};
use serde::{Deserialize, Serialize};

use super::ApiError;
use crate::AppState;

#[derive(Debug, Serialize, Deserialize)]
pub struct DeleteVaultKeyResponse {
    pub key_name: String,
    pub deleted: bool,
}

pub async fn list_vault_keys(
    State(state): State<AppState>,
) -> Result<Json<Vec<VaultKeyEntry>>, ApiError> {
    Ok(Json(state.vault.list_keys()?))
}

pub async fn set_vault_key(
    State(state): State<AppState>,
    Json(req): Json<SetVaultKeyRequest>,
) -> Result<Json<VaultKeyEntry>, ApiError> {
    if req.secret_value.is_empty() {
        return Err(ApiError::bad_request("secret_value cannot be empty"));
    }
    let is_copilot_token = matches!(req.key_name.trim(), "github_copilot_token" | "github_token");
    let entry = state.vault.set_secret(req)?;
    // The Copilot SDK client captures the credential when it starts, so a token
    // written after a failed start would otherwise be ignored until the daemon
    // restarts. Dropping the client makes the next request pick the new token up.
    if is_copilot_token {
        state.external_agents.shutdown().await;
    }
    Ok(Json(entry))
}

pub async fn delete_vault_key(
    State(state): State<AppState>,
    Path(key_name): Path<String>,
) -> Result<Json<DeleteVaultKeyResponse>, ApiError> {
    let mut deleted = state.vault.delete_secret(&key_name)?;
    if !deleted {
        // Provider cards delete by the canonical key name, but the
        // credential may have been saved under an alias of the same
        // provider (the catalog counts those as the provider's key).
        // Resolve through the provider's candidate list so the card's
        // delete actually removes it instead of silently no-oping.
        for kind in [
            ProviderKind::TokenHarbor,
            ProviderKind::OpenAiCompat,
            ProviderKind::Anthropic,
            ProviderKind::CopilotSdk,
        ] {
            let candidates = kumo_provider::vault_candidates_for_provider(kind, None);
            if candidates.iter().any(|c| c == &key_name) {
                for candidate in &candidates {
                    if state.vault.delete_secret(candidate)? {
                        deleted = true;
                    }
                }
                break;
            }
        }
    }
    if deleted && matches!(key_name.trim(), "github_copilot_token" | "github_token") {
        // Drop the Copilot SDK client like set_vault_key does: it
        // captured the deleted credential at startup.
        state.external_agents.shutdown().await;
    }
    Ok(Json(DeleteVaultKeyResponse { key_name, deleted }))
}
