//! Public turn entry points (`run_turn`/`start_turn`), per-bot lock acquisition,
//! and turn preparation.

use super::control::{apply_route_overlay, route_is_stale};
use super::support::estimate_tokens;
use super::{ActiveTurnGuard, AgentError, AgentLoop, AgentResult, CancelToken, TurnContext};
use kumo_proto::{BotProfile, EventKind, MessageRole, SendMessageResponse};
use kumo_store::{NewCheckpoint, NewMessage, StoreError};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

impl AgentLoop {
    /// Runs a complete user turn to completion and returns `SendMessageResponse`.
    pub async fn run_turn(
        &self,
        bot_id: &str,
        user_text: &str,
    ) -> AgentResult<SendMessageResponse> {
        self.run_turn_with_options(bot_id, user_text, 0).await
    }

    /// Runs a complete user turn for `bot_id` (the bot is the chat) at a delegation depth.
    pub async fn run_turn_with_options(
        &self,
        bot_id: &str,
        user_text: &str,
        delegation_depth: u32,
    ) -> AgentResult<SendMessageResponse> {
        let bot_lock = self.bot_mutex(bot_id);
        let _seq_guard = self.acquire_bot_lock(bot_lock, bot_id).await?;

        let (bot, user_msg_id, turn_id, cancel) = self.prepare_turn(bot_id, user_text, &[]).await?;

        let bot_mode = bot.computer.mode;
        let _active_guard = ActiveTurnGuard {
            bot_id: bot_id.to_string(),
            turn_id: turn_id.clone(),
            active_cancels: Arc::clone(&self.inner.active_cancels),
        };

        let result = self
            .execute_turn_loop(
                TurnContext {
                    bot_id: bot_id.to_string(),
                    bot,
                    turn_id: turn_id.clone(),
                    delegation_depth,
                    cancel,
                    route_switches: Arc::new(Mutex::new(0)),
                },
                user_text,
            )
            .await;
        drop(_active_guard);
        self.notify_computer_turn_finished(bot_id, bot_mode).await;
        result?;

        Ok(SendMessageResponse {
            bot_id: bot_id.to_string(),
            user_message_id: user_msg_id,
            turn_id,
            accepted: true,
        })
    }

    /// The workspace root every `fs_read`/shell tool resolves paths against;
    /// the HTTP layer writes uploads under the same root.
    pub fn workspace_root(&self) -> &std::path::Path {
        &self.inner.workspace_root
    }

    /// Persists the user message, registers the cancellation handle, spawns the turn on Tokio,
    /// and returns `SendMessageResponse` immediately for non-blocking HTTP streaming.
    pub async fn start_turn(
        &self,
        bot_id: &str,
        user_text: &str,
    ) -> AgentResult<SendMessageResponse> {
        self.start_turn_inner(bot_id, user_text, &[]).await
    }

    /// Like [`Self::start_turn`], but binds previously uploaded attachments
    /// (ids from `POST /api/uploads`) to the persisted user message before
    /// the turn spawns, so the first context build already carries the
    /// attachment manifest. Unknown or already-bound ids fail the turn
    /// before any message is persisted.
    pub async fn start_turn_with_attachments(
        &self,
        bot_id: &str,
        user_text: &str,
        attachment_ids: &[String],
    ) -> AgentResult<SendMessageResponse> {
        self.start_turn_inner(bot_id, user_text, attachment_ids)
            .await
    }

    async fn start_turn_inner(
        &self,
        bot_id: &str,
        user_text: &str,
        attachment_ids: &[String],
    ) -> AgentResult<SendMessageResponse> {
        let bot_lock = self.bot_mutex(bot_id);
        let (bot, user_msg_id, turn_id, cancel) =
            self.prepare_turn(bot_id, user_text, attachment_ids).await?;

        let agent = self.clone();
        let bot_owned = bot_id.to_string();
        let user_text_owned = user_text.to_string();
        let turn_id_owned = turn_id.clone();

        tokio::spawn(async move {
            let seq_guard = match agent.acquire_bot_lock(bot_lock, &bot_owned).await {
                Ok(guard) => guard,
                Err(err) => {
                    agent
                        .emit_persisted_event(
                            Some(&bot_owned),
                            &EventKind::TurnError {
                                turn_id: turn_id_owned,
                                error: err.to_string(),
                            },
                        )
                        .await;
                    return;
                }
            };
            let bot_mode = bot.computer.mode;
            let _active_guard = ActiveTurnGuard {
                bot_id: bot_owned.clone(),
                turn_id: turn_id_owned.clone(),
                active_cancels: Arc::clone(&agent.inner.active_cancels),
            };
            if let Err(err) = agent
                .execute_turn_loop(
                    TurnContext {
                        bot_id: bot_owned.clone(),
                        bot,
                        turn_id: turn_id_owned.clone(),
                        delegation_depth: 0,
                        cancel,
                        route_switches: Arc::new(Mutex::new(0)),
                    },
                    &user_text_owned,
                )
                .await
            {
                // Fallback only: errors the loop already reported must not be
                // emitted a second time (see `turn_error_already_emitted`).
                if !Self::turn_error_already_emitted(&err) {
                    agent
                        .emit_persisted_event(
                            Some(&bot_owned),
                            &EventKind::TurnError {
                                turn_id: turn_id_owned,
                                error: err.to_string(),
                            },
                        )
                        .await;
                }
            }
            drop(_active_guard);
            agent
                .notify_computer_turn_finished(&bot_owned, bot_mode)
                .await;
            drop(seq_guard);
        });

        Ok(SendMessageResponse {
            bot_id: bot_id.to_string(),
            user_message_id: user_msg_id,
            turn_id,
            accepted: true,
        })
    }

    fn bot_mutex(&self, bot_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut guard = match self.inner.bot_locks.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        Arc::clone(
            guard
                .entry(bot_id.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    }

    /// Acquires the per-bot turn lock, failing instead of parking forever.
    ///
    /// A nested turn (delegation) or a caller that never releases the lock must not be
    /// able to wedge a bot chat permanently: a lock acquisition is not a cancellation
    /// checkpoint, so an unbounded `.await` here would be unrecoverable by `cancel_turn`.
    async fn acquire_bot_lock(
        &self,
        bot_lock: Arc<tokio::sync::Mutex<()>>,
        bot_id: &str,
    ) -> AgentResult<tokio::sync::OwnedMutexGuard<()>> {
        match tokio::time::timeout(self.inner.config.turn_lock_timeout, bot_lock.lock_owned()).await
        {
            Ok(guard) => Ok(guard),
            Err(_) => Err(AgentError::BotBusy {
                bot_id: bot_id.to_string(),
                waited: self.inner.config.turn_lock_timeout,
            }),
        }
    }

    async fn prepare_turn(
        &self,
        bot_id: &str,
        user_text: &str,
        attachment_ids: &[String],
    ) -> AgentResult<(BotProfile, String, String, CancelToken)> {
        let mut bot = self
            .inner
            .db
            .get_bot(bot_id)
            .await?
            .ok_or_else(|| AgentError::BotNotFound(bot_id.to_string()))?;

        // A stored bot route (written by `switch_model` in an earlier turn
        // of this bot's chat, or by the host exhaustion reroute below) wins
        // over the persisted profile only while the persisted routing fields
        // still match the pre-switch provenance snapshot the route was
        // recorded against (`route_is_stale` compares DB vs provenance,
        // never DB vs the route's mutated model).
        //
        // A route is a routing-field replacement, not a whole-profile
        // snapshot: it is applied through `apply_route_overlay`, so every
        // other field (notably `computer`, which the writers copy verbatim
        // from an older turn) always comes from the freshly loaded DB profile.
        // Staleness is a routing fingerprint against provenance, not a
        // timestamp alone: a newer DB stamp whose routing fields still equal
        // the provenance is a non-routing write (settings-only `update_bot`,
        // computer mode, appearance, name — compaction no longer bumps the
        // stamp at all) and must keep the user's model choice alive, with
        // settings merged from the DB.
        if let Some(route) = self.bot_route_entry(bot_id) {
            if route_is_stale(&bot, &route) {
                self.clear_bot_route(bot_id);
            } else {
                apply_route_overlay(&mut bot, &route.profile);
            }
        }
        bot = self.host_reroute_if_exhausted(bot_id, bot).await;

        // Validate uploads before persisting anything: every id must exist
        // and still be unbound, otherwise the send fails cleanly.
        if !attachment_ids.is_empty() {
            let found = self.inner.db.get_attachments(attachment_ids).await?;
            let all_unbound =
                found.len() == attachment_ids.len() && found.iter().all(|a| a.message_id.is_none());
            if !all_unbound {
                return Err(StoreError::Validation(
                    "attachment ids must reference existing unbound uploads".into(),
                )
                .into());
            }
        }

        let user_msg = self
            .inner
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: bot_id.to_string(),
                role: MessageRole::User,
                content_text: user_text.to_string(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: estimate_tokens(user_text),
                raw_artifact_path: None,
            })
            .await?;

        if !attachment_ids.is_empty() {
            self.inner
                .db
                .bind_attachments(attachment_ids, bot_id, &user_msg.id)
                .await?;
        }

        let turn_id = format!("turn_{}", Uuid::new_v4().simple());
        // Every turn gets a checkpoint row right after its user message exists;
        // the workspace snapshot is captured lazily before the first mutating tool.
        self.inner
            .db
            .create_checkpoint(NewCheckpoint {
                id: turn_id.clone(),
                bot_id: bot_id.to_string(),
                user_message_id: user_msg.id.clone(),
            })
            .await?;
        let cancel = CancelToken::default();
        if let Ok(mut guard) = self.inner.active_cancels.lock() {
            if let Some((_, prev)) =
                guard.insert(bot_id.to_string(), (turn_id.clone(), cancel.clone()))
            {
                prev.cancel();
            }
        }

        Ok((bot, user_msg.id, turn_id, cancel))
    }
}
