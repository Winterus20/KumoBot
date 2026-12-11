use super::*;

use kumo_proto::{
    ArchivedBotSummary, BotDeleteMode, BotProfile, BotRole, CreateBotRequest, DeleteBotResponse,
    EventEnvelope, EventKind, UpdateBotRequest,
};
use kumo_store::{Db, StoreError};
use tokio::sync::broadcast;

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
