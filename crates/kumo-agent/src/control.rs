//! AgentLoop construction, external/provider registration, per-bot route and
//! system-update state, usage-meter refresh, and turn cancellation/status.

use super::computer_status::build_computer_status_update;
use super::reroute::rail_target_for_bot;
use super::support::{is_computer_block, is_usage_meter_block};
use super::usage_meter::{build_usage_meter_update, TurnUsage};
use super::{AgentConfig, AgentLoop, AgentLoopInner, AgentResult};
use kumo_bots::BotManager;
use kumo_external::ExternalAgentManager;
use kumo_hooks::PluginManager;
use kumo_memory::MemoryEngine;
use kumo_proto::{BotProfile, EventEnvelope};
use kumo_provider::{ExternalToolProvider, ModelProvider};
use kumo_security::{ApprovalGate, Vault};
use kumo_store::{Db, QuotaView};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::broadcast;

impl AgentLoop {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: Db,
        vault: Vault,
        approval_gate: ApprovalGate,
        plugin_manager: PluginManager,
        memory: MemoryEngine,
        bot_manager: BotManager,
        event_tx: broadcast::Sender<EventEnvelope>,
        workspace_root: impl Into<PathBuf>,
        config: AgentConfig,
    ) -> Self {
        Self {
            inner: Arc::new(AgentLoopInner {
                db,
                vault,
                approval_gate,
                plugin_manager,
                memory,
                bot_manager,
                event_tx,
                workspace_root: workspace_root.into(),
                config,
                external_tools: RwLock::new(None),
                external_agents: RwLock::new(None),
                custom_providers: RwLock::new(HashMap::new()),
                system_updates: Mutex::new(HashMap::new()),
                bot_routes: Mutex::new(HashMap::new()),
                active_cancels: Arc::new(Mutex::new(HashMap::new())),
                bot_locks: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn set_external_tools(&self, provider: Arc<dyn ExternalToolProvider>) {
        if let Ok(mut guard) = self.inner.external_tools.write() {
            *guard = Some(provider);
        }
    }

    pub fn set_external_agents(&self, manager: ExternalAgentManager) {
        if let Ok(mut guard) = self.inner.external_agents.write() {
            *guard = Some(manager);
        }
    }

    /// Registers a custom `ModelProvider` keyed by bot ID.
    pub fn register_provider(&self, key: impl Into<String>, provider: Arc<dyn ModelProvider>) {
        if let Ok(mut guard) = self.inner.custom_providers.write() {
            guard.insert(key.into(), provider);
        }
    }

    /// Enqueues a `<system-update>` notification to be appended at the tail of the next LLM
    /// request for `bot_id` (preserving the fixed system prompt prefix for prompt cache).
    pub fn push_system_update(&self, bot_id: &str, text: impl Into<String>) {
        if let Ok(mut guard) = self.inner.system_updates.lock() {
            guard
                .entry(bot_id.to_string())
                .or_default()
                .push_back(text.into());
        }
    }

    /// Returns the stored route override for `bot_id`, if one was written
    /// by `switch_model` or by the host exhaustion reroute.
    ///
    /// The returned copy is only a source of routing fields: the read sites
    /// apply it through [`apply_route_overlay`], and its `updated_at` field is
    /// the route's provenance stamp for [`route_is_stale`].
    pub(crate) fn bot_route(&self, bot_id: &str) -> Option<BotProfile> {
        self.inner
            .bot_routes
            .lock()
            .ok()
            .and_then(|guard| guard.get(bot_id).cloned())
    }

    /// Stores a route override for `bot_id`.
    ///
    /// The override is a copy of a bot profile whose routing fields
    /// (`provider`, `model`, `base_url`, `provider_config`) replace the ones
    /// loaded from the DB on the next turn; every other field is ignored at
    /// the read site ([`apply_route_overlay`]), so callers must not rely on
    /// any non-routing field surviving. The copy's `updated_at` is kept
    /// verbatim as the route's provenance stamp: [`route_is_stale`] compares
    /// it against the DB profile, so callers must pass a profile derived from
    /// the DB bot (which `switch_model` and the host reroute both clone) and
    /// never a hand-built profile.
    pub(crate) fn set_bot_route(&self, bot_id: &str, bot: BotProfile) {
        if let Ok(mut guard) = self.inner.bot_routes.lock() {
            guard.insert(bot_id.to_string(), bot);
        }
    }

    /// Drops the stored route override for `bot_id`, if any. A stale route
    /// (the DB profile moved past the route's stamp) is cleared instead of
    /// merely ignored, so it can never be re-applied by a later reader.
    pub(crate) fn clear_bot_route(&self, bot_id: &str) {
        if let Ok(mut guard) = self.inner.bot_routes.lock() {
            guard.remove(bot_id);
        }
    }

    /// Replaces the queued `usage_meter` block (or appends one if none is queued), so a
    /// tool loop can refresh live spend without stacking one meter per model call.
    ///
    /// Only blocks tagged `type="usage_meter"` are touched; every other queued update
    /// keeps its order and is untouched. `push_system_update` keeps its append-only
    /// semantics for all other callers.
    pub(crate) fn replace_usage_meter_update(&self, bot_id: &str, block: impl Into<String>) {
        let block = block.into();
        let Ok(mut guard) = self.inner.system_updates.lock() else {
            return;
        };
        let queue = guard.entry(bot_id.to_string()).or_default();
        if block.is_empty() {
            queue.retain(|existing| !is_usage_meter_block(existing));
            return;
        }
        match queue
            .iter()
            .rposition(|existing| is_usage_meter_block(existing))
        {
            Some(idx) => queue[idx] = block,
            None => queue.push_back(block),
        }
    }

    /// Queues (or refreshes) the computer-status block built from `bot`'s
    /// profile snapshot under `bot_id`'s queue.
    ///
    /// Callers pass the bot profile captured at turn start, so a config
    /// change mid-turn never alters the block this turn sees, and the same
    /// config always yields the same bytes. At most one block is ever queued
    /// for a bot: any previously queued computer block (from an earlier
    /// iteration or an earlier push in this iteration) is dropped first and
    /// the fresh block is appended, so a drain never delivers the same block
    /// twice in one message and never delivers two different snapshots side
    /// by side. When computer mode is `Off` every queued copy is dropped,
    /// leaving the queue byte-identical to a bot that never had computer use
    /// enabled.
    ///
    /// The queue key is the turn's `bot_id`, not the profile's `id` field:
    /// the system-update queue belongs to the chat being driven, and the two
    /// must never be able to diverge (m4).
    pub(crate) fn push_computer_status_for(&self, bot_id: &str, bot: &BotProfile) {
        let block = build_computer_status_update(&bot.computer);
        let Ok(mut guard) = self.inner.system_updates.lock() else {
            return;
        };
        let queue = guard.entry(bot_id.to_string()).or_default();
        match block {
            Some(block) => {
                queue.retain(|existing| !is_computer_block(existing));
                queue.push_back(block);
            }
            None => queue.retain(|existing| !is_computer_block(existing)),
        }
    }

    /// Compatibility shim for the external-turn path, which still passes only
    /// the profile. Migrate that call site to [`Self::push_computer_status_for`]
    /// and delete this wrapper.
    pub(crate) fn push_computer_status(&self, bot: &BotProfile) {
        self.push_computer_status_for(&bot.id, bot);
    }

    /// Newest quota views for `bot`'s rail (all windows), for the meter.
    /// Best-effort: any store failure yields no quota lines, never an error.
    pub(crate) async fn latest_quota_views_for_bot(&self, bot: &BotProfile) -> Vec<QuotaView> {
        let obs = match rail_target_for_bot(bot) {
            Some(target) => {
                self.latest_quota_observations_for_rail(target.rail_id)
                    .await
            }
            None => self
                .inner
                .db
                .latest_quota_observations_for_provider(&format!("{:?}", bot.provider))
                .await
                .unwrap_or_default(),
        };
        obs.iter().map(QuotaView::from).collect()
    }
    /// Records the turn's usage (already persisted by the caller) and refreshes the meter.
    pub(crate) async fn push_usage_meter(
        &self,
        bot_id: &str,
        turn: &TurnUsage,
        quota: &[QuotaView],
    ) {
        if !self.inner.config.usage_meter.enabled {
            return;
        }
        let totals = self
            .inner
            .db
            .get_usage_totals_for_bot(bot_id)
            .await
            .unwrap_or_default();
        let block = build_usage_meter_update(turn, &totals, quota, &self.inner.config.usage_meter);
        self.replace_usage_meter_update(bot_id, block);
    }

    /// Signals an active turn on `bot_id` to cancel immediately.
    pub fn cancel_turn(&self, bot_id: &str) -> bool {
        let mut any = false;
        if let Ok(guard) = self.inner.active_cancels.lock() {
            if let Some((_, token)) = guard.get(bot_id) {
                token.cancel();
                any = true;
            }
        }
        if let Ok(guard) = self.inner.external_agents.read() {
            if let Some(mgr) = guard.as_ref() {
                if mgr.cancel_turn(bot_id) {
                    any = true;
                }
            }
        }
        any
    }

    /// Whether a turn is currently active (holding a cancellation token) on `bot_id`.
    pub fn is_turn_active(&self, bot_id: &str) -> bool {
        self.inner
            .active_cancels
            .lock()
            .map(|guard| guard.contains_key(bot_id))
            .unwrap_or(false)
    }

    /// Flushes durable facts from `bot_id`'s chat into the bot's long-term memories via the
    /// memory engine. Returns how many new facts were inserted. Used by chat clear,
    /// which archives the messages right after flushing.
    pub async fn flush_bot_facts(&self, bot_id: &str) -> AgentResult<u32> {
        Ok(self.inner.memory.flush_bot_facts(bot_id).await?)
    }

    pub fn active_turn_count(&self) -> u32 {
        self.inner
            .active_cancels
            .lock()
            .map(|g| g.len() as u32)
            .unwrap_or(0)
    }
}

/// Applies a stored route to a freshly loaded bot profile.
///
/// Only the routing fields are copied (`provider`, `model`, `base_url`,
/// `provider_config`). Every other field on `target` is left exactly as the
/// DB loaded it — notably `computer`, system prompt, plugins and timestamps.
///
/// This is the single read-site invariant for stored routes: a route is a
/// provider/model replacement, never a whole-profile snapshot. Assigning the
/// route profile wholesale used to resurrect a stale `computer: Browser`
/// after the user turned computer use off (F4).
pub(crate) fn apply_route_overlay(target: &mut BotProfile, route: &BotProfile) {
    target.provider = route.provider;
    target.model = route.model.clone();
    target.base_url = route.base_url.clone();
    target.provider_config = route.provider_config.clone();
}

/// Whether a stored route must be dropped instead of applied to `db_bot`.
///
/// The route profile's `updated_at` field is its provenance stamp: the
/// `updated_at` of the profile the route was derived from when it was
/// written. A strictly newer DB stamp means the persisted profile was
/// rewritten after the route was recorded (the user changed the bot), so the
/// DB wins and the stale route is skipped. Equal stamps keep the existing
/// behaviour: the stored route wins. Both values are RFC 3339 stamps with the
/// same UTC offset, so lexicographic order is chronological order.
///
/// A route carrying a different profile id than the DB bot never applies
/// either, so it is treated as stale and cleared.
pub(crate) fn route_is_stale(db_bot: &BotProfile, route: &BotProfile) -> bool {
    route.id != db_bot.id || route.updated_at.as_str() < db_bot.updated_at.as_str()
}
