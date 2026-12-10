//! Multi-bot profiles, Primary Bot orchestration, and `<system-update>` roster notifications.

use kumo_proto::{
    ArchivedBotSummary, BotDeleteMode, BotProfile, BotRole, CreateBotRequest, DeleteBotResponse,
    EventEnvelope, EventKind, UpdateBotRequest,
};
use serde_json::json;
use thiserror::Error;
use tokio::sync::broadcast;

use kumo_provider::ChatToolDef;
use kumo_store::{Db, StoreError};

/// Default maximum delegation chain depth when a bot profile specifies `0` or uses default.
pub const DEFAULT_MAX_DELEGATION_DEPTH: u32 = 3;

/// Errors returned by [`BotManager`] and delegation checks.
#[derive(Debug, Error)]
pub enum BotError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("bot '{0}' not found")]
    NotFound(String),
    #[error("only a Primary bot can initiate root delegation (bot '{0}' is Worker)")]
    NotPrimary(String),
    #[error("cannot delegate task from bot '{0}' to itself")]
    SelfDelegation(String),
    #[error("delegation depth {depth} exceeds max_delegation_depth ({max_depth})")]
    DelegationDepthExceeded { depth: u32, max_depth: u32 },
    #[error("cannot delete primary bot '{0}'")]
    CannotDeletePrimary(String),
}

pub type BotResult<T> = Result<T, BotError>;

/// Manages multi-bot profiles, 1-click Primary Bot handoff, delegation guards, and roster updates.
#[derive(Clone)]
pub struct BotManager {
    db: Db,
    event_tx: broadcast::Sender<EventEnvelope>,
}

impl BotManager {
    pub fn new(db: Db, event_tx: broadcast::Sender<EventEnvelope>) -> Self {
        Self { db, event_tx }
    }

    /// Returns the designated Primary bot, promoting the first existing bot when
    /// none is designated yet. Returns None when the database holds no bots:
    /// this never creates a bot implicitly; callers create one explicitly via
    /// create_bot when they need a default profile.
    pub async fn ensure_default_primary(&self) -> BotResult<Option<BotProfile>> {
        if let Some(primary) = self.db.get_primary_bot().await? {
            if primary.role != BotRole::Primary {
                return Ok(Some(self.set_primary(&primary.id).await?));
            }
            return Ok(Some(primary));
        }

        let existing = self.db.list_bots().await?;
        if let Some(first) = existing.into_iter().next() {
            return Ok(Some(self.set_primary(&first.id).await?));
        }

        Ok(None)
    }

    pub async fn list_bots(&self) -> BotResult<Vec<BotProfile>> {
        Ok(self.db.list_bots().await?)
    }

    pub async fn get_bot(&self, id: &str) -> BotResult<Option<BotProfile>> {
        Ok(self.db.get_bot(id).await?)
    }

    pub async fn find_bot_by_id_or_name(&self, id_or_name: &str) -> BotResult<Option<BotProfile>> {
        let needle = id_or_name.trim();
        if needle.is_empty() {
            return Ok(None);
        }
        if let Some(exact) = self.db.get_bot(needle).await? {
            return Ok(Some(exact));
        }
        let bots = self.db.list_bots().await?;
        Ok(bots
            .into_iter()
            .find(|b| b.name.eq_ignore_ascii_case(needle)))
    }

    pub async fn get_primary_bot(&self) -> BotResult<Option<BotProfile>> {
        Ok(self.db.get_primary_bot().await?)
    }

    pub async fn create_bot(&self, mut req: CreateBotRequest) -> BotResult<BotProfile> {
        let want_primary = req.is_primary.unwrap_or(req.role == Some(BotRole::Primary));
        if want_primary {
            req.role = Some(BotRole::Primary);
            req.is_primary = Some(true);
            let existing = self.db.list_bots().await?;
            for b in existing {
                if b.role == BotRole::Primary || b.is_primary {
                    let _ = self
                        .db
                        .update_bot(
                            &b.id,
                            UpdateBotRequest {
                                role: Some(BotRole::Worker),
                                is_primary: Some(false),
                                ..Default::default()
                            },
                        )
                        .await?;
                }
            }
        } else if req.role.is_none() {
            req.role = Some(BotRole::Worker);
        }

        if req.max_delegation_depth.is_none() {
            req.max_delegation_depth = Some(DEFAULT_MAX_DELEGATION_DEPTH);
        }

        let created = self.db.create_bot(req).await?;
        self.emit_roster_updated().await;
        Ok(created)
    }

    pub async fn update_bot(
        &self,
        id: &str,
        req: UpdateBotRequest,
    ) -> BotResult<Option<BotProfile>> {
        if req.is_primary == Some(true) || req.role == Some(BotRole::Primary) {
            let promoted = self.set_primary(id).await?;
            let mut rest = req;
            rest.is_primary = Some(true);
            rest.role = Some(BotRole::Primary);
            let updated = self.db.update_bot(&promoted.id, rest).await?;
            self.emit_roster_updated().await;
            return Ok(updated);
        }

        let updated = self.db.update_bot(id, req).await?;
        if updated.is_some() {
            self.emit_roster_updated().await;
        }
        Ok(updated)
    }

    /// 1-click Primary Bot handoff: promotes `id` to `BotRole::Primary` (`is_primary = true`),
    /// demotes any previous Primary bot to `BotRole::Worker`, and emits `BotRosterUpdated`.
    pub async fn set_primary(&self, id: &str) -> BotResult<BotProfile> {
        let Some(_) = self.db.get_bot(id).await? else {
            return Err(BotError::NotFound(id.to_string()));
        };

        let existing = self.db.list_bots().await?;
        for b in existing {
            if b.id != id && (b.role == BotRole::Primary || b.is_primary) {
                let _ = self
                    .db
                    .update_bot(
                        &b.id,
                        UpdateBotRequest {
                            role: Some(BotRole::Worker),
                            is_primary: Some(false),
                            ..Default::default()
                        },
                    )
                    .await?;
            }
        }

        let updated = self
            .db
            .update_bot(
                id,
                UpdateBotRequest {
                    role: Some(BotRole::Primary),
                    is_primary: Some(true),
                    ..Default::default()
                },
            )
            .await?
            .ok_or_else(|| BotError::NotFound(id.to_string()))?;

        self.emit_roster_updated().await;
        Ok(updated)
    }

    /// Deletes a bot in the requested mode. Archive soft-deletes the bot
    /// and archives its messages; Complete permanently removes the bot,
    /// all of its messages, and its memories. The primary bot cannot be
    /// deleted in either mode.
    pub async fn delete_bot(
        &self,
        bot_id: &str,
        mode: BotDeleteMode,
    ) -> BotResult<DeleteBotResponse> {
        let Some(bot) = self.db.get_bot(bot_id).await? else {
            return Err(BotError::NotFound(bot_id.to_string()));
        };
        if bot.is_primary || bot.role == BotRole::Primary {
            return Err(BotError::CannotDeletePrimary(bot_id.to_string()));
        }
        let archived_messages = match mode {
            BotDeleteMode::Archive => self.db.archive_bot(bot_id).await,
            BotDeleteMode::Complete => self.db.hard_delete_bot(bot_id).await,
        }
        .map_err(|err| match err {
            StoreError::CannotDeletePrimary(id) => BotError::CannotDeletePrimary(id),
            other => BotError::Store(other),
        })?;
        self.emit_roster_updated().await;
        Ok(DeleteBotResponse {
            bot_id: bot_id.to_string(),
            mode,
            archived_messages,
        })
    }

    /// Returns the soft-deleted (archived) bots with archived-message counts.
    pub async fn list_archived_bots(&self) -> BotResult<Vec<ArchivedBotSummary>> {
        Ok(self.db.list_archived_bots().await?)
    }

    /// Permanently deletes an archived bot regardless of its deleted_at
    /// stamp. The primary bot still cannot be hard-deleted.
    pub async fn delete_archived_bot(&self, bot_id: &str) -> BotResult<DeleteBotResponse> {
        let archived_messages = self
            .db
            .hard_delete_bot(bot_id)
            .await
            .map_err(|err| match err {
                StoreError::CannotDeletePrimary(id) => BotError::CannotDeletePrimary(id),
                StoreError::NotFound(_) => BotError::NotFound(bot_id.to_string()),
                other => BotError::Store(other),
            })?;
        self.emit_roster_updated().await;
        Ok(DeleteBotResponse {
            bot_id: bot_id.to_string(),
            mode: BotDeleteMode::Complete,
            archived_messages,
        })
    }

    /// Emits the current roster as a persisted `BotRosterUpdated` event,
    /// without any roster mutation having occurred.
    ///
    /// Used once at daemon startup so a client that connects late (with a
    /// cursor already past the last mutation event) still learns the up-
    /// to-date roster from replay instead of showing a stale or empty list.
    /// An empty database emits an empty roster on purpose: "no bots" is a
    /// definitive answer the client can render, distinct from "not loaded yet".
    pub async fn emit_current_roster(&self) {
        self.emit_roster_updated().await;
    }

    async fn emit_roster_updated(&self) {
        if let Ok(bots) = self.db.list_bots().await {
            let kind = EventKind::BotRosterUpdated { bots };
            if let Ok(env) = self.db.append_event(None, &kind).await {
                let _ = self.event_tx.send(env);
            }
        }
    }
}

/// Validates a delegation transition from `caller` to `target` at `current_depth`.
///
/// Enforces:
/// - No self-delegation.
/// - Root caller (`current_depth == 0`) must have `BotRole::Primary`.
/// - `next_depth <= max_delegation_depth` (defaults to `3` if configured as `0`).
pub fn validate_delegation(
    caller: &BotProfile,
    target: &BotProfile,
    current_depth: u32,
) -> BotResult<u32> {
    if current_depth == 0 && caller.role != BotRole::Primary {
        return Err(BotError::NotPrimary(caller.id.clone()));
    }
    if caller.id == target.id {
        return Err(BotError::SelfDelegation(caller.id.clone()));
    }

    let max_depth = if caller.max_delegation_depth == 0 {
        DEFAULT_MAX_DELEGATION_DEPTH
    } else {
        caller.max_delegation_depth
    };
    let next_depth = current_depth.saturating_add(1);
    if next_depth > max_depth {
        return Err(BotError::DelegationDepthExceeded {
            depth: next_depth,
            max_depth,
        });
    }
    Ok(next_depth)
}

/// Formats a `<system-update>` roster notification suitable for appending at the message tail
/// without mutating the fixed system prompt prefix.
pub fn format_roster_update(bots: &[BotProfile]) -> String {
    let mut lines = Vec::with_capacity(bots.len() + 2);
    lines.push("<system-update type=\"bot_roster\">".to_string());
    for bot in bots {
        let role = match bot.role {
            BotRole::Primary => "primary",
            BotRole::Worker => "worker",
        };
        lines.push(format!(
            "- id={} | name={} | role={} | model={} | primary={}",
            bot.id, bot.name, role, bot.model, bot.is_primary
        ));
    }
    lines.push("</system-update>".to_string());
    lines.join("\n")
}

/// Management tool schemas injected ONLY when the active bot has `BotRole::Primary`.
pub fn primary_management_tool_defs() -> Vec<ChatToolDef> {
    vec![
        ChatToolDef {
            name: "bot_list".to_string(),
            description: "List all configured bots, their roles (primary/worker), models, and primary status."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ChatToolDef {
            name: "bot_delegate".to_string(),
            description: "Delegate a focused sub-task to another bot by bot_id or name and return its result."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "target_bot": {
                        "type": "string",
                        "description": "Target bot ID or name"
                    },
                    "prompt": {
                        "type": "string",
                        "description": "Task instructions for the target bot"
                    }
                },
                "required": ["target_bot", "prompt"]
            }),
        },
        ChatToolDef {
            name: "bot_stop".to_string(),
            description: "Stop/cancel an active running turn for a bot ID."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot_id": {
                        "type": "string",
                        "description": "Active bot ID whose turn to cancel"
                    }
                },
                "required": ["bot_id"]
            }),
        },
        ChatToolDef {
            name: "bot_set_primary".to_string(),
            description: "Transfer Primary Bot role (1-click handoff) to another bot profile."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot_id": {
                        "type": "string",
                        "description": "Target bot ID or name to promote to Primary"
                    }
                },
                "required": ["bot_id"]
            }),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::ProviderKind;

    #[tokio::test]
    async fn primary_handoff_updates_roles_and_emits_roster_event() {
        let db = Db::open_in_memory().unwrap();
        let (tx, mut rx) = broadcast::channel(32);
        let mgr = BotManager::new(db.clone(), tx);

        let prime = mgr
            .create_bot(CreateBotRequest {
                name: "Kumo Prime".into(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: Some("http://localhost:11434/v1".into()),
                provider_config: None,
                system_prompt: "You are Kumo Prime, the primary assistant.".into(),
                is_primary: Some(true),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(DEFAULT_MAX_DELEGATION_DEPTH),
                appearance: None,
            })
            .await
            .unwrap();
        assert_eq!(prime.role, BotRole::Primary);
        assert!(prime.is_primary);

        let worker = mgr
            .create_bot(CreateBotRequest {
                name: "Coder Worker".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-coder".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You write code.".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();
        assert_eq!(worker.role, BotRole::Worker);
        assert!(!worker.is_primary);

        // Drain earlier events
        while rx.try_recv().is_ok() {}

        let promoted = mgr.set_primary(&worker.id).await.unwrap();
        assert_eq!(promoted.role, BotRole::Primary);
        assert!(promoted.is_primary);

        let old_prime = mgr.get_bot(&prime.id).await.unwrap().unwrap();
        assert_eq!(old_prime.role, BotRole::Worker);
        assert!(!old_prime.is_primary);

        let ev = rx.recv().await.unwrap();
        assert!(matches!(ev.kind, EventKind::BotRosterUpdated { .. }));

        let roster_msg = format_roster_update(&mgr.list_bots().await.unwrap());
        assert!(roster_msg.contains("<system-update type=\"bot_roster\">"));
        assert!(roster_msg.contains("Coder Worker"));
    }

    #[tokio::test]
    async fn delegation_depth_limit_rejects_above_max_depth() {
        let db = Db::open_in_memory().unwrap();
        let (tx, _rx) = broadcast::channel(16);
        let mgr = BotManager::new(db, tx);

        let prime = mgr
            .create_bot(CreateBotRequest {
                name: "Kumo Prime".into(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: Some("http://localhost:11434/v1".into()),
                provider_config: None,
                system_prompt: "You are Kumo Prime, the primary assistant.".into(),
                is_primary: Some(true),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(DEFAULT_MAX_DELEGATION_DEPTH),
                appearance: None,
            })
            .await
            .unwrap();
        let worker = mgr
            .create_bot(CreateBotRequest {
                name: "Researcher".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "Research".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();

        assert_eq!(validate_delegation(&prime, &worker, 0).unwrap(), 1);
        assert_eq!(validate_delegation(&prime, &worker, 2).unwrap(), 3);
        let err = validate_delegation(&prime, &worker, 3).unwrap_err();
        assert!(matches!(
            err,
            BotError::DelegationDepthExceeded {
                depth: 4,
                max_depth: 3
            }
        ));

        let self_err = validate_delegation(&prime, &prime, 0).unwrap_err();
        assert!(matches!(self_err, BotError::SelfDelegation(_)));
    }

    #[tokio::test]
    async fn ensure_default_primary_returns_none_on_empty_database() {
        let db = Db::open_in_memory().unwrap();
        let (tx, _rx) = broadcast::channel(16);
        let mgr = BotManager::new(db, tx);

        // No implicit bot creation: an empty database stays empty.
        let primary = mgr.ensure_default_primary().await.unwrap();
        assert!(primary.is_none());
        assert!(mgr.list_bots().await.unwrap().is_empty());
    }
}
