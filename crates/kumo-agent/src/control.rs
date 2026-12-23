//! AgentLoop construction, external/provider registration, per-bot route and
//! system-update state, usage-meter refresh, and turn cancellation/status.

use super::computer_gate::{ComputerControlPort, ComputerSessionLifecycle};
use super::computer_status::{build_computer_status_update, computer_mode_suffix};
use super::reroute::rail_target_for_bot;
use super::support::{is_computer_block, is_usage_meter_block};
use super::usage_meter::{build_usage_meter_update, TurnUsage};
use super::{AgentConfig, AgentError, AgentLoop, AgentLoopInner, AgentResult, InstantActionHook};
use chrono::DateTime;
use kumo_bots::BotManager;
use kumo_external::ExternalAgentManager;
use kumo_hooks::PluginManager;
use kumo_memory::MemoryEngine;
use kumo_proto::{BotProfile, ComputerMode, EventEnvelope, ProviderConfig, ProviderKind};
use kumo_provider::{ExternalToolProvider, ModelProvider, ProviderError};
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
                computer_control: RwLock::new(None),
                computer_lifecycle: RwLock::new(None),
                six_clocks: RwLock::new(None),
                decider: RwLock::new(None),
                deciders: RwLock::new(HashMap::new()),
                on_instant_action: RwLock::new(None),
                external_agents: RwLock::new(None),
                custom_providers: RwLock::new(HashMap::new()),
                system_updates: Mutex::new(HashMap::new()),
                bot_routes: Mutex::new(HashMap::new()),
                active_cancels: Arc::new(Mutex::new(HashMap::new())),
                active_external_turns: Arc::new(Mutex::new(HashMap::new())),
                bot_locks: Mutex::new(HashMap::new()),
                fast_slot: crate::fast_intent::FastSlot::new(),
            }),
        }
    }

    pub fn set_external_tools(&self, provider: Arc<dyn ExternalToolProvider>) {
        if let Ok(mut guard) = self.inner.external_tools.write() {
            *guard = Some(provider);
        }
    }

    /// Wires the shared computer-control lock (§4.2). kumod injects the
    /// single instance also held by server state; a second instance
    /// would make the park/epoch invariants meaningless.
    pub fn set_computer_control(&self, control: Arc<dyn ComputerControlPort>) {
        if let Ok(mut guard) = self.inner.computer_control.write() {
            *guard = Some(control);
        }
    }

    /// The wired computer-control lock, if any (§4.2 `Some` = production
    /// path; `None` fails computer-surface calls closed at dispatch).
    pub(crate) fn computer_control(&self) -> Option<Arc<dyn ComputerControlPort>> {
        self.inner
            .computer_control
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Wires the server-owned computer session lifecycle hook (auto-start on
    /// tool activity and stand-down on turn completion).
    pub fn set_computer_lifecycle(&self, lifecycle: Arc<dyn ComputerSessionLifecycle>) {
        if let Ok(mut guard) = self.inner.computer_lifecycle.write() {
            *guard = Some(lifecycle);
        }
    }

    fn computer_lifecycle(&self) -> Option<Arc<dyn ComputerSessionLifecycle>> {
        self.inner
            .computer_lifecycle
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Wires the six-clocks latency telemetry sink for computer-use actions.
    pub fn set_six_clocks(&self, sink: Arc<kumo_computer::clocks::SixClocksSink>) {
        if let Ok(mut guard) = self.inner.six_clocks.write() {
            *guard = Some(sink);
        }
    }

    pub(crate) fn six_clocks(&self) -> Option<Arc<kumo_computer::clocks::SixClocksSink>> {
        self.inner
            .six_clocks
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Wires the cheap closed-set decision backend the engine may consult
    /// (the sequential `step_done` pre-check). `None` — the default — means
    /// every such question falls back to the main model, exactly as before
    /// this layer existed.
    ///
    /// A backend is a *convenience*, never an authority: it only answers
    /// narrow yes/no or single-select questions the loop already knows how to
    /// consume, and any failure (unavailable, timeout, below threshold)
    /// hands the decision back to the planner.
    pub fn set_decider(&self, decider: Option<Arc<dyn kumo_computer::decider::DeciderBackend>>) {
        if let Ok(mut guard) = self.inner.decider.write() {
            *guard = decider;
        }
    }

    pub(crate) fn decider(&self) -> Option<Arc<dyn kumo_computer::decider::DeciderBackend>> {
        self.inner
            .decider
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Wires a per-bot closed-set decision backend, overriding the default
    /// global slot for `bot_id`. Passing `None` clears the bot-specific
    /// override so [`Self::decider_for_bot`] falls back to the global slot or
    /// [`kumo_computer::decider::LocalHeuristic`].
    pub fn set_decider_for_bot(
        &self,
        bot_id: &str,
        backend: Option<Arc<dyn kumo_computer::decider::DeciderBackend>>,
    ) {
        if let Ok(mut guard) = self.inner.deciders.write() {
            match backend {
                Some(backend) => {
                    guard.insert(bot_id.to_string(), backend);
                }
                None => {
                    guard.remove(bot_id);
                }
            }
        }
    }

    /// Resolves the active decision backend for `bot_id`: checks the per-bot
    /// map first, then the default global slot (`set_decider`), and finally
    /// falls back to [`kumo_computer::decider::LocalHeuristic`].
    pub fn decider_for_bot(
        &self,
        bot_id: &str,
    ) -> Arc<dyn kumo_computer::decider::DeciderBackend> {
        if let Some(backend) = self
            .inner
            .deciders
            .read()
            .ok()
            .and_then(|guard| guard.get(bot_id).cloned())
        {
            return backend;
        }
        if let Some(backend) = self.decider() {
            return backend;
        }
        Arc::new(kumo_computer::decider::LocalHeuristic)
    }

    /// Wires a callback invoked after an instant command runs on an
    /// external-provider bot, receiving `(bot_id, formatted_system_update)`.
    pub fn set_on_instant_action(&self, hook: InstantActionHook) {
        if let Ok(mut guard) = self.inner.on_instant_action.write() {
            *guard = Some(hook);
        }
    }

    pub(crate) fn on_instant_action(&self) -> Option<InstantActionHook> {
        self.inner
            .on_instant_action
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    pub(crate) async fn notify_computer_activity(
        &self,
        bot_id: &str,
        mode: ComputerMode,
    ) -> Result<(), String> {
        if !matches!(mode, ComputerMode::Computer | ComputerMode::Vm) {
            return Ok(());
        }
        if let Some(lifecycle) = self.computer_lifecycle() {
            lifecycle.activate_computer_session(bot_id, mode).await?;
        }
        Ok(())
    }

    pub(crate) async fn notify_computer_turn_finished(&self, bot_id: &str, mode: ComputerMode) {
        if !matches!(mode, ComputerMode::Computer | ComputerMode::Vm) {
            return;
        }
        if let Some(lifecycle) = self.computer_lifecycle() {
            lifecycle.finish_computer_turn(bot_id, mode).await;
        }
    }

    /// Whether an external tool provider (the MCP surface) is wired at
    /// all. Synchronous readability is the point: the computer-status
    /// push runs before tool collection, and `list_tools` is async, so
    /// driver registration is derived from this wiring bit plus the bot's
    /// allowlist (`computer_status::driver_status`). A poisoned lock
    /// reads as unwired (fail-closed: never claim a driver we cannot
    /// confirm can be advertised).
    fn external_tools_wired(&self) -> bool {
        self.inner
            .external_tools
            .read()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    /// Queues the hand-back notice (§4.4 step 2) at the message tail:
    /// control returned to the bot, so the next mutation waits for a
    /// fresh read. Called by the server's takeover path on `hand_back`.
    pub fn push_computer_control_returned(&self, bot_id: &str) {
        self.push_system_update(
            bot_id,
            "<system-update type=\"computer\">control returned; re-read state before acting</system-update>",
        );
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

    /// Returns the stored route profile for `bot_id`, if one was written
    /// by `switch_model` or by the host exhaustion reroute.
    ///
    /// The returned copy is only a source of routing fields: the read sites
    /// apply it through [`apply_route_overlay`]. Staleness is decided
    /// against the route's provenance snapshot, not this mutated copy —
    /// see [`BotRoute::with_provenance`] and [`route_is_stale`]; callers that
    /// need provenance use [`Self::bot_route_entry`].
    pub(crate) fn bot_route(&self, bot_id: &str) -> Option<BotProfile> {
        self.bot_route_entry(bot_id).map(|route| route.profile)
    }

    /// Returns the full stored route (mutated profile plus provenance
    /// snapshot) for `bot_id`, if any.
    pub(crate) fn bot_route_entry(&self, bot_id: &str) -> Option<BotRoute> {
        self.inner
            .bot_routes
            .lock()
            .ok()
            .and_then(|guard| guard.get(bot_id).cloned())
    }

    /// Stores a route override for `bot_id`.
    ///
    /// The route profile's routing fields (`provider`, `model`, `base_url`,
    /// and the routing sub-fields of `provider_config`) replace the ones
    /// loaded from the DB on the next turn; every other field — including
    /// the `provider_config` setting sub-fields — is ignored at the read
    /// site ([`apply_route_overlay`]), so callers must not rely on any
    /// non-routing field surviving. Callers build the route with
    /// [`BotRoute::with_provenance`], capturing the pre-switch DB routing
    /// from the DB profile (`switch_model` and the host reroute both do);
    /// every stored route carries that provenance snapshot.
    pub(crate) fn set_bot_route(&self, bot_id: &str, route: BotRoute) {
        if let Ok(mut guard) = self.inner.bot_routes.lock() {
            guard.insert(bot_id.to_string(), route);
        }
    }

    /// Drops the stored route override for `bot_id`, if any. A stale route
    /// (the DB stamp differs from the route's together with a routing-field
    /// change) is cleared instead of merely ignored, so it can never be
    /// re-applied by a later reader.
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
        // Live fields ride inside the same block (§4/§7 durum metni):
        // for Computer/Vm modes the model must see whether the control
        // lock is wired at all, who holds it, and whether a fresh read
        // is pending, plus the driver registration state and the fixed
        // UWP/priority hints (`computer_status::computer_mode_suffix` is
        // the single source for that tail on both turn paths). Browser
        // mode never gains suffix bytes, and an unwired lock in a
        // test/default build keeps `Off` silent.
        let external_wired = self.external_tools_wired();
        let drv = super::computer_status::driver_status(&bot.computer, external_wired);
        let block = build_computer_status_update(&bot.computer).map(|block| {
            let suffix = match bot.computer.mode {
                ComputerMode::Computer | ComputerMode::Vm => {
                    let live_fields = match self.computer_control() {
                        None => " control=unwired".to_string(),
                        Some(control) => {
                            let raw_holder = control.holder(bot_id);
                            let holder_str =
                                if !matches!(drv, super::computer_status::DriverStatus::Ready)
                                    && raw_holder == super::computer_gate::ComputerHolder::Bot
                                {
                                    "none"
                                } else {
                                    raw_holder.as_str()
                                };
                            let mut suffix = format!(
                                " holder={} parked={}",
                                holder_str,
                                control.parked_calls(bot_id)
                            );
                            if control.needs_fresh_read(bot_id) {
                                suffix.push_str(" fresh_read=pending");
                            }
                            suffix
                        }
                    };
                    computer_mode_suffix(&bot.computer, external_wired, &live_fields)
                }
                ComputerMode::Browser | ComputerMode::Off => String::new(),
            };
            if suffix.is_empty() {
                block
            } else {
                block.replacen("</system-update>", &format!("{suffix}</system-update>"), 1)
            }
        });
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

    /// Ensures a `Computer`/`Vm` bot's `computer-` driver clone is registered
    /// and reflected in `bot.computer.mcp_servers` before building the status
    /// block or collecting tools, preventing a spurious `driver=not_started`
    /// on turn 1 when lazy registration runs.
    pub(crate) async fn ensure_computer_bootstrapped(&self, bot_id: &str, bot: &mut BotProfile) {
        if !matches!(bot.computer.mode, ComputerMode::Computer | ComputerMode::Vm) {
            return;
        }
        // Always run idempotent `ensure_computer_for_turn` instead of short-circuiting on
        // the persisted `mcp_servers` allowlist: after a user `✕` stop removes the MCP
        // clone from `McpManager`, `bot.computer.mcp_servers` still lists `computer-<id>`,
        // and re-ensuring restores the live shim seamlessly on the next turn.
        let mgr = self
            .inner
            .external_agents
            .read()
            .ok()
            .and_then(|g| g.clone());
        let Some(mgr) = mgr else {
            return;
        };
        if let Some(server_id) = mgr.ensure_computer_for_turn(bot_id, &bot.computer).await {
            if !bot.computer.mcp_servers.iter().any(|id| id == &server_id) {
                bot.computer.mcp_servers.push(server_id.clone());
            }
            if let Ok(Some(latest)) = self.inner.bot_manager.get_bot(bot_id).await {
                if matches!(
                    latest.computer.mode,
                    ComputerMode::Computer | ComputerMode::Vm
                ) && !latest
                    .computer
                    .mcp_servers
                    .iter()
                    .any(|id| id == &server_id)
                {
                    let mut updated = latest.computer.clone();
                    updated.mcp_servers.push(server_id);
                    let _ = self
                        .inner
                        .bot_manager
                        .update_bot(
                            bot_id,
                            kumo_proto::UpdateBotRequest {
                                computer: Some(updated),
                                ..Default::default()
                            },
                        )
                        .await;
                }
            }
        }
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

    /// Whether a turn is currently active (native or external ACP/Copilot) on `bot_id`.
    pub fn is_turn_active(&self, bot_id: &str) -> bool {
        let native = self
            .inner
            .active_cancels
            .lock()
            .map(|guard| guard.contains_key(bot_id))
            .unwrap_or(false);
        let external = self
            .inner
            .active_external_turns
            .lock()
            .map(|guard| guard.get(bot_id).copied().unwrap_or(0) > 0)
            .unwrap_or(false);
        native || external
    }

    /// Flushes durable facts from `bot_id`'s chat into the bot's long-term memories via the
    /// memory engine. Returns how many new facts were inserted. Used by chat clear,
    /// which archives the messages right after flushing.
    pub async fn flush_bot_facts(&self, bot_id: &str) -> AgentResult<u32> {
        Ok(self.inner.memory.flush_bot_facts(bot_id).await?)
    }

    /// Invalidates `bot_id`'s persistent ACP external session (cached
    /// process eviction plus stored-row deletion) so the next external turn
    /// starts a brand-new agent session. Used by chat clear, right after
    /// the messages are archived. A no-op when no external-agent manager
    /// is wired.
    pub async fn invalidate_external_session(&self, bot_id: &str) -> AgentResult<()> {
        let mgr = self
            .inner
            .external_agents
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let Some(mgr) = mgr else {
            return Ok(());
        };
        mgr.invalidate_external_session(bot_id)
            .await
            .map_err(|err| {
                AgentError::Provider(ProviderError::External(err.to_string()))
            })
    }

    pub fn active_turn_count(&self) -> u32 {
        self.inner
            .active_cancels
            .lock()
            .map(|g| g.len() as u32)
            .unwrap_or(0)
    }
}

/// Pre-switch routing snapshot of a bot profile: the routing fields and
/// DB stamp as they were *before* a route mutated them.
///
/// This is the provenance a stored route carries so staleness can compare
/// the live DB profile against the routing the user had at switch time —
/// never against the route's own mutated model/provider/base_url, which
/// differ from the DB profile by construction (that difference is the
/// route's whole purpose). Built from the DB profile at switch/reroute
/// time via [`BotRoute::with_provenance`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RouteProvenance {
    pub id: String,
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: Option<String>,
    pub provider_config: Option<ProviderConfig>,
    pub updated_at: String,
}

impl RouteProvenance {
    pub(crate) fn from_profile(profile: &BotProfile) -> Self {
        Self {
            id: profile.id.clone(),
            provider: profile.provider,
            model: profile.model.clone(),
            base_url: profile.base_url.clone(),
            provider_config: profile.provider_config.clone(),
            updated_at: profile.updated_at.clone(),
        }
    }
}

/// A stored model route: the mutated profile later applied by
/// [`apply_route_overlay`], plus the pre-switch [`RouteProvenance`] it was
/// recorded against. Routes are in-memory only and both production writers
/// (`switch_model`, host reroute) always record provenance, so there is no
/// legacy provenance-less shape.
#[derive(Debug, Clone)]
pub(crate) struct BotRoute {
    pub profile: BotProfile,
    pub provenance: RouteProvenance,
}

impl BotRoute {
    /// Builds a route from its mutated `profile`, capturing provenance
    /// from `source` — the DB profile as it was before the mutation.
    /// `source` must be a different profile value than the mutated copy
    /// (capture it before mutating, or load it from the DB).
    pub(crate) fn with_provenance(profile: BotProfile, source: &BotProfile) -> Self {
        Self {
            profile,
            provenance: RouteProvenance::from_profile(source),
        }
    }
}

/// Applies a stored route to a freshly loaded bot profile.
///
/// Only the routing fields are copied (`provider`, `model`, `base_url`, and
/// the routing sub-fields of `provider_config`: `wire_protocol`,
/// `acp_preset`, `acp_command`, `acp_args`, `acp_agent`). The remaining
/// `provider_config` sub-fields are settings, not routing — `acp_effort`,
/// `acp_sandbox`, `acp_isolated_profile`, `working_dir` — and always come
/// from `target` (the DB profile), never from the route snapshot. Every
/// other field on `target` is likewise left exactly as the DB loaded it —
/// notably `computer`, system prompt, plugins and timestamps.
///
/// This is the single read-site invariant for stored routes: a route is a
/// provider/model replacement, never a whole-profile snapshot. Assigning the
/// route profile wholesale used to resurrect a stale `computer: Browser`
/// after the user turned computer use off (F4), and copying the whole
/// `provider_config` used to freeze settings at switch time.
pub(crate) fn apply_route_overlay(target: &mut BotProfile, route: &BotProfile) {
    target.provider = route.provider;
    target.model = route.model.clone();
    target.base_url = route.base_url.clone();
    target.provider_config =
        merged_provider_config(&target.provider_config, &route.provider_config);
}

/// Merges a route's `provider_config` onto the DB profile's: routing
/// sub-fields from `route`, setting sub-fields from `target`. `None` on both
/// sides stays `None`; a one-sided `None` contributes `None` for its half.
fn merged_provider_config(
    target: &Option<ProviderConfig>,
    route: &Option<ProviderConfig>,
) -> Option<ProviderConfig> {
    if target.is_none() && route.is_none() {
        return None;
    }
    let db = target.clone().unwrap_or_default();
    let routed = route.clone().unwrap_or_default();
    Some(ProviderConfig {
        wire_protocol: routed.wire_protocol,
        acp_preset: routed.acp_preset,
        acp_command: routed.acp_command,
        acp_args: routed.acp_args,
        acp_agent: routed.acp_agent,
        acp_effort: db.acp_effort,
        acp_sandbox: db.acp_sandbox,
        acp_isolated_profile: db.acp_isolated_profile,
        working_dir: db.working_dir,
    })
}

/// Whether the routing sub-fields of two `provider_config`s agree. `None`
/// and a config whose routing sub-fields are all `None` route identically,
/// so they compare equal; setting sub-fields never participate.
///
/// Edge (deliberately not normalized): `Some("")` / `Some(vec![])` on a
/// routing sub-field count as routing being present, so they compare
/// unequal to `None`. The effect is conservative — against a
/// stamp-differing write it drops the route rather than keeping it — and
/// equal empty values still compare equal to each other.
fn provider_config_routing_equal(a: &Option<ProviderConfig>, b: &Option<ProviderConfig>) -> bool {
    fn routing_empty(cfg: &ProviderConfig) -> bool {
        cfg.wire_protocol.is_none()
            && cfg.acp_preset.is_none()
            && cfg.acp_command.is_none()
            && cfg.acp_args.is_none()
            && cfg.acp_agent.is_none()
    }
    match (a.as_ref(), b.as_ref()) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.wire_protocol == y.wire_protocol
                && x.acp_preset == y.acp_preset
                && x.acp_command == y.acp_command
                && x.acp_args == y.acp_args
                && x.acp_agent == y.acp_agent
        }
        (Some(x), None) => routing_empty(x),
        (None, Some(y)) => routing_empty(y),
    }
}

/// Whether `db_bot`'s routing fields still match the pre-switch
/// provenance snapshot. The route's own mutated profile is never
/// consulted here: its model/provider/base_url differ from the DB by
/// construction, so comparing against it would read every settings-only
/// write (which bumps `updated_at` unconditionally) as a user routing
/// edit and drop the route.
fn routing_matches_provenance(db_bot: &BotProfile, provenance: &RouteProvenance) -> bool {
    db_bot.provider == provenance.provider
        && db_bot.model == provenance.model
        && db_bot.base_url == provenance.base_url
        && provider_config_routing_equal(&db_bot.provider_config, &provenance.provider_config)
}

/// Whether the DB profile's stamp differs from the provenance stamp.
///
/// Both values are RFC 3339 strings, but they are not byte-comparable in
/// general: `chrono` omits the fractional part when it is zero, and `'+'`
/// sorts before `'.'`, so a fractionless stamp of the same second would read
/// as *older* than a fractional one. Parsing first makes the comparison
/// chronological; unparseable stamps (legacy hand-written rows) fall back to
/// plain inequality. The comparison is `!=`, not `>`: a clock step backwards
/// (NTP correction) followed by a real user model change must still drop the
/// route, while an exactly equal stamp keeps the historical route-wins rule.
fn stamp_differs(db_stamp: &str, provenance_stamp: &str) -> bool {
    match (
        DateTime::parse_from_rfc3339(db_stamp),
        DateTime::parse_from_rfc3339(provenance_stamp),
    ) {
        (Ok(db), Ok(provenance)) => db != provenance,
        _ => db_stamp != provenance_stamp,
    }
}

/// Whether a stored route must be dropped instead of applied to `db_bot`.
///
/// Provenance routes compare the DB profile against the pre-switch
/// snapshot the route was recorded from — never against the route's own
/// mutated profile: a different profile id (on the route profile or the
/// provenance), or a DB stamp that differs from the provenance stamp (in
/// either direction — a clock step backwards must not shadow a real
/// edit) **together with** DB routing fields that diverge from the
/// provenance (provider/model/base_url/routing-provider-config). The
/// stamp alone is not a user-edit signal (`update_bot` bumps it
/// unconditionally, compaction bookkeeping aside): settings-only writes
/// — computer mode, appearance, name, provider-config *settings* such
/// as `acp_effort`/`acp_isolated_profile` — keep DB routing equal to the
/// provenance, so the route survives with settings merged from the DB
/// ([`merged_provider_config`]). A real user routing edit diverges from
/// the provenance and drops the route, DB winning — including the host
/// exhaustion reroute, which must not be resurrected from a spent rail.
/// For the same profile id, an exactly equal stamp is never stale: the
/// route wins.
pub(crate) fn route_is_stale(db_bot: &BotProfile, route: &BotRoute) -> bool {
    if route.profile.id != db_bot.id {
        return true;
    }
    let provenance = &route.provenance;
    provenance.id != db_bot.id
        || (stamp_differs(&db_bot.updated_at, &provenance.updated_at)
            && !routing_matches_provenance(db_bot, provenance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::route_test_profile;
    use kumo_proto::{AcpPreset, ComputerConfig, ComputerMode, ProviderConfig, ProviderKind};

    /// Builds the production-shaped route for a switch away from
    /// `provenance`: mutated routing on the profile, pre-switch routing
    /// carried only in provenance. The profile's model differs from the
    /// provenance model by construction — that is the switch.
    fn switched_route(provenance: &BotProfile, provider: ProviderKind, model: &str) -> BotRoute {
        let mut profile = provenance.clone();
        profile.provider = provider;
        profile.model = model.into();
        BotRoute::with_provenance(profile, provenance)
    }

    #[test]
    fn compaction_stamp_bump_keeps_the_switch_model_route() {
        // Sequence this locks: at switch time the DB profile was
        // OpenAiCompat/`db-model`; the route mutated it to
        // Anthropic/`route-model`. A later bookkeeping write bumps the DB
        // stamp (compaction used to; `update_bot` still does) without
        // touching routing. Turn N+1 must keep the route: DB routing still
        // equals the *provenance*, even though DB model != route model.
        // (Comparing DB against the mutated route profile — the old code —
        // dropped the route here, because the models differ by design.)
        let provenance = route_test_profile(
            "b1",
            ProviderKind::OpenAiCompat,
            "db-model",
            "2026-01-02T00:00:00+00:00",
        );
        let mut route_profile = provenance.clone();
        route_profile.provider = ProviderKind::Anthropic;
        route_profile.model = "route-model".into();
        route_profile.base_url = Some("https://api.anthropic.com".into());
        let route = BotRoute::with_provenance(route_profile, &provenance);

        // DB after the stamp bump: routing identical to provenance, plus a
        // settings-only provider_config (effort) that must not drop it.
        let mut db_bot = provenance.clone();
        db_bot.updated_at = "2026-01-02T00:00:01+00:00".into();
        db_bot.provider_config = Some(ProviderConfig {
            acp_effort: Some("high".into()),
            ..Default::default()
        });

        assert!(
            !route_is_stale(&db_bot, &route),
            "a differing stamp with DB routing equal to the provenance is a \
             bookkeeping/settings write, not a user model change — even \
             though the DB model differs from the route model by construction"
        );

        // The overlay read site keeps the user's rail/model on the next turn,
        // with the DB effort setting merged in.
        let mut turn_bot = db_bot.clone();
        apply_route_overlay(&mut turn_bot, &route.profile);
        assert_eq!(turn_bot.provider, ProviderKind::Anthropic);
        assert_eq!(turn_bot.model, "route-model");
        assert_eq!(
            turn_bot
                .provider_config
                .expect("merged config")
                .acp_effort
                .as_deref(),
            Some("high")
        );
    }

    #[test]
    fn a_real_model_change_still_invalidates_the_route() {
        // The mirror case: the user edits the bot's routing from the UI after
        // the route was recorded. Every routing field independently counts —
        // each arm below diverges from the *provenance* in exactly one field
        // (DB model == provenance model in the provider/base_url/preset
        // arms), so no arm's drop can be attributed to the route's own
        // mutated model, which differs from the DB model in every arm.
        let base = route_test_profile(
            "b1",
            ProviderKind::OpenAiCompat,
            "db-model",
            "2026-01-02T00:00:00+00:00",
        );
        let route = switched_route(&base, ProviderKind::OpenAiCompat, "route-model");
        // DB helper: provenance routing with a newer stamp.
        let newer = |db: &mut BotProfile| {
            db.updated_at = "2026-01-02T00:00:01+00:00".into();
        };

        // Control arm: DB routing == provenance (model `db-model`, not the
        // route's `route-model`) with a differing stamp must NOT drop.
        let mut unchanged = base.clone();
        newer(&mut unchanged);
        assert!(
            !route_is_stale(&unchanged, &route),
            "DB routing equal to provenance keeps the route despite the \
             DB model differing from the route model"
        );

        // Model arm: DB model diverges from provenance.
        let mut other_model = base.clone();
        other_model.model = "db-model-v2".into();
        newer(&mut other_model);
        assert!(
            route_is_stale(&other_model, &route),
            "a DB model diverging from provenance must drop the route"
        );

        // Provider arm: sole divergence is the provider.
        let mut other_provider = base.clone();
        other_provider.provider = ProviderKind::Anthropic;
        newer(&mut other_provider);
        assert!(route_is_stale(&other_provider, &route));

        // Base-url arm: sole divergence is the base URL.
        let mut other_base_url = base.clone();
        other_base_url.base_url = Some("https://example.test".into());
        newer(&mut other_base_url);
        assert!(route_is_stale(&other_base_url, &route));

        // Preset arm: sole divergence is the routing sub-field — the DB
        // model still equals the provenance model here.
        let mut other_config = base.clone();
        other_config.provider_config = Some(ProviderConfig {
            acp_preset: Some(AcpPreset::OpenCode),
            ..Default::default()
        });
        newer(&mut other_config);
        assert!(
            route_is_stale(&other_config, &route),
            "an acp_preset diverging from provenance must drop the route \
             even when the DB model equals the provenance model"
        );

        // A route carrying another profile id never applies.
        let mut foreign = route.clone();
        foreign.profile.id = "b2".into();
        assert!(route_is_stale(&base, &foreign));

        // A provenance recorded for another profile id never applies either.
        let mut foreign_source = base.clone();
        foreign_source.id = "b2".into();
        let foreign_provenance =
            switched_route(&foreign_source, ProviderKind::OpenAiCompat, "route-model");
        // `switched_route` keeps the source id on the profile; restore the
        // usual shape (profile id b1, provenance id b2) to isolate the arm.
        let mut isolated = foreign_provenance;
        isolated.profile.id = "b1".into();
        assert!(route_is_stale(&base, &isolated));
    }

    #[test]
    fn isolated_profile_setting_change_keeps_route_preset_change_drops_it() {
        // `acp_isolated_profile` (and the other setting sub-fields) are not
        // routing: the user flipping profile isolation in the DB after a
        // `switch_model` must keep the route — and the model — alive, with
        // the DB setting value winning at the overlay. A routing sub-field
        // change (`acp_preset`) is a rail change and drops the route.
        //
        // Fixture shape (provenance): at switch time the DB profile was
        // AcpExternal/`db-model` with preset OpenCode and stale settings;
        // the route mutated only the model to `route-model`. The DB bot
        // below still carries `db-model` (== provenance, != route model),
        // so keeping the route cannot be credited to DB/route model
        // equality — the old fixture had exactly that masking equality.
        let mut provenance = route_test_profile(
            "b1",
            ProviderKind::AcpExternal,
            "db-model",
            "2026-01-02T00:00:00+00:00",
        );
        provenance.provider_config = Some(ProviderConfig {
            acp_preset: Some(AcpPreset::OpenCode),
            acp_effort: Some("low".into()),
            acp_isolated_profile: Some(false),
            working_dir: Some("/route-work".into()),
            ..Default::default()
        });
        let route = switched_route(&provenance, ProviderKind::AcpExternal, "route-model");

        // DB after a settings-only write: same routing as provenance
        // (preset OpenCode, model `db-model`), newer settings, newer stamp.
        let mut db_bot = provenance.clone();
        db_bot.updated_at = "2026-01-02T00:00:01+00:00".into();
        db_bot.provider_config = Some(ProviderConfig {
            acp_preset: Some(AcpPreset::OpenCode),
            acp_effort: Some("high".into()),
            acp_isolated_profile: Some(true),
            working_dir: Some("/db-work".into()),
            ..Default::default()
        });

        assert!(
            !route_is_stale(&db_bot, &route),
            "a settings-only provider_config change must not drop the route \
             (DB model != route model must not matter — provenance decides)"
        );

        let mut target = db_bot.clone();
        apply_route_overlay(&mut target, &route.profile);
        assert_eq!(target.model, "route-model", "the route model survives");
        let cfg = target.provider_config.expect("merged config");
        assert_eq!(cfg.acp_preset, Some(AcpPreset::OpenCode));
        assert_eq!(
            cfg.acp_isolated_profile,
            Some(true),
            "settings always come from the DB profile"
        );
        assert_eq!(cfg.acp_effort.as_deref(), Some("high"));
        assert_eq!(cfg.working_dir.as_deref(), Some("/db-work"));

        // The mirror case: only the routing sub-field diverges from the
        // provenance now (DB model still == provenance model).
        let mut preset_changed = db_bot.clone();
        preset_changed.provider_config = Some(ProviderConfig {
            acp_preset: Some(AcpPreset::ClaudeCode),
            acp_effort: Some("high".into()),
            acp_isolated_profile: Some(true),
            working_dir: Some("/db-work".into()),
            ..Default::default()
        });
        assert!(
            route_is_stale(&preset_changed, &route),
            "an acp_preset diverging from provenance is a routing change \
             and must drop the route on its own"
        );
    }

    #[test]
    fn equal_and_fractionless_stamps_compare_chronologically() {
        // Equal stamps keep the historical behaviour: for the same profile
        // the route wins. Provenance stamp is `.500000000+00:00`; the route
        // profile's mutated model differs from the DB model by construction.
        let provenance = route_test_profile(
            "b1",
            ProviderKind::OpenAiCompat,
            "db-model",
            "2026-01-02T00:00:00.500000000+00:00",
        );
        let route = switched_route(&provenance, ProviderKind::Anthropic, "route-model");
        let db_bot = provenance.clone();
        assert!(!route_is_stale(&db_bot, &route));

        // Same instant in a different RFC 3339 representation: shifted
        // offset (+02:00 wall clock) and trimmed trailing zeros still parse
        // to the same instant, so the stamps are equal and the route wins
        // even though the DB model has since diverged from provenance.
        let mut same_instant = route_test_profile(
            "b1",
            ProviderKind::OpenAiCompat,
            "user-changed-model",
            "2026-01-02T02:00:00.5+02:00",
        );
        assert!(!route_is_stale(&same_instant, &route));
        same_instant.updated_at = "2026-01-02T00:00:00.500+00:00".into();
        assert!(
            !route_is_stale(&same_instant, &route),
            "trailing-zero differences alone must not read as a stamp change"
        );

        // Same second, fraction on one side only: `'+'` sorts before `'.'`,
        // so byte comparison would order the stamps the wrong way. The parsed
        // comparison must still see them as different instants and, with the
        // DB routing also differing from provenance, drop the route.
        let fractionless_provenance = route_test_profile(
            "b1",
            ProviderKind::OpenAiCompat,
            "db-model",
            "2026-01-02T00:00:00+00:00",
        );
        let fractionless_route = switched_route(
            &fractionless_provenance,
            ProviderKind::Anthropic,
            "route-model",
        );
        let mut fractional_db = fractionless_provenance.clone();
        fractional_db.model = "user-changed-model".into();
        fractional_db.updated_at = "2026-01-02T00:00:00.500000000+00:00".into();
        assert!(
            route_is_stale(&fractional_db, &fractionless_route),
            "a fractional DB stamp differs from the same second's fractionless one"
        );
    }

    #[test]
    fn backward_clock_stamp_with_a_model_change_still_drops_the_route() {
        // NTP step backwards: the DB stamp ends up *earlier* than the
        // provenance stamp although a real user model edit landed after the
        // route was recorded. `!=` (not `>`) must still drop the route; an
        // older-stamp comparison would resurrect the switched-to model over
        // the user's newer edit.
        let provenance = route_test_profile(
            "b1",
            ProviderKind::OpenAiCompat,
            "db-model",
            "2026-01-02T00:00:05+00:00",
        );
        let route = switched_route(&provenance, ProviderKind::OpenAiCompat, "route-model");
        let mut db_bot = provenance.clone();
        db_bot.model = "user-changed-model".into();
        db_bot.updated_at = "2026-01-02T00:00:00+00:00".into();
        assert!(
            route_is_stale(&db_bot, &route),
            "differing stamps plus DB routing diverging from provenance must \
             drop the route even when the DB stamp moved backwards"
        );

        // DB routing still equal to provenance with a backwards stamp: not a
        // user edit, the route survives (the stamp alone never drops it).
        let mut same_routing = provenance.clone();
        same_routing.updated_at = "2026-01-02T00:00:00+00:00".into();
        assert!(!route_is_stale(&same_routing, &route));
    }

    #[test]
    fn non_routing_profile_writes_keep_the_route() {
        // Computer mode / appearance / name rewrites bump the stamp but never
        // touch routing: the route survives (and `apply_route_overlay` still
        // refuses to copy the route's computer snapshot). The DB model here
        // is the provenance model, which differs from the route model.
        let provenance = route_test_profile(
            "b1",
            ProviderKind::Anthropic,
            "db-model",
            "2026-01-02T00:00:00+00:00",
        );
        let mut route = switched_route(&provenance, ProviderKind::Anthropic, "route-model");
        route.profile.computer = ComputerConfig {
            mode: ComputerMode::Browser,
            ..Default::default()
        };

        let mut db_bot = provenance.clone();
        db_bot.updated_at = "2026-01-02T00:00:05+00:00".into();
        assert!(!route_is_stale(&db_bot, &route));

        let mut target = db_bot.clone();
        apply_route_overlay(&mut target, &route.profile);
        assert_eq!(
            target.computer.mode,
            ComputerMode::Off,
            "the route is a routing replacement only"
        );
    }

    #[test]
    fn none_and_routing_empty_provider_configs_are_equivalent() {
        // `None` and a config with no routing sub-fields route identically.
        // Setting sub-fields never participate in the routing comparison.
        let empty = Some(ProviderConfig::default());
        let settings_only = Some(ProviderConfig {
            acp_effort: Some("high".into()),
            acp_isolated_profile: Some(true),
            ..Default::default()
        });
        assert!(provider_config_routing_equal(&None, &None));
        assert!(provider_config_routing_equal(&None, &empty));
        assert!(provider_config_routing_equal(&empty, &None));
        assert!(provider_config_routing_equal(&None, &settings_only));
        assert!(provider_config_routing_equal(&settings_only, &None));

        // A routing sub-field on one side only breaks the equivalence.
        let routed = Some(ProviderConfig {
            acp_preset: Some(AcpPreset::OpenCode),
            ..Default::default()
        });
        assert!(!provider_config_routing_equal(&None, &routed));
        assert!(!provider_config_routing_equal(&routed, &None));
        assert!(!provider_config_routing_equal(&settings_only, &routed));
    }

    #[test]
    fn merged_provider_config_both_none_stays_none_and_one_sided_none_merges() {
        // Both-None stays None (no config materializes from a bare route).
        assert_eq!(merged_provider_config(&None, &None), None);

        // DB settings survive a routing-only route config.
        let db = Some(ProviderConfig {
            acp_effort: Some("high".into()),
            acp_isolated_profile: Some(true),
            working_dir: Some("/db-work".into()),
            ..Default::default()
        });
        let route = Some(ProviderConfig {
            acp_preset: Some(AcpPreset::OpenCode),
            acp_effort: Some("low".into()),
            ..Default::default()
        });
        let merged = merged_provider_config(&db, &route).expect("merged config");
        assert_eq!(merged.acp_preset, Some(AcpPreset::OpenCode));
        assert_eq!(merged.acp_effort.as_deref(), Some("high"));
        assert_eq!(merged.acp_isolated_profile, Some(true));
        assert_eq!(merged.working_dir.as_deref(), Some("/db-work"));

        // Route-side None contributes None routing; DB settings still apply.
        let merged = merged_provider_config(&db, &None).expect("merged config");
        assert_eq!(merged.acp_preset, None);
        assert_eq!(merged.acp_effort.as_deref(), Some("high"));

        // DB-side None contributes None settings; route routing applies.
        let merged = merged_provider_config(&None, &route).expect("merged config");
        assert_eq!(merged.acp_preset, Some(AcpPreset::OpenCode));
        assert_eq!(merged.acp_effort, None);
        assert_eq!(merged.acp_isolated_profile, None);
    }

    #[test]
    fn unparseable_legacy_stamps_fall_back_to_string_equality() {
        // Legacy/hand-written stamps that chrono cannot parse compare by
        // plain string equality: identical strings are the same stamp,
        // different strings differ.
        assert!(!stamp_differs("legacy-stamp", "legacy-stamp"));
        assert!(stamp_differs("legacy-other", "legacy-stamp"));
        // One side parseable, the other not: also plain inequality.
        assert!(stamp_differs("2026-01-02T00:00:00+00:00", "legacy-stamp"));

        // Through `route_is_stale`: an equal legacy stamp keeps the route
        // even when DB routing diverged from provenance...
        let provenance =
            route_test_profile("b1", ProviderKind::OpenAiCompat, "db-model", "legacy-stamp");
        let route = switched_route(&provenance, ProviderKind::OpenAiCompat, "route-model");
        let mut db_bot = provenance.clone();
        db_bot.model = "user-changed-model".into();
        assert!(
            !route_is_stale(&db_bot, &route),
            "identical legacy stamp strings are equal: the route wins"
        );

        // ...while a different legacy string plus a provenance divergence
        // drops it, and a different string alone (routing == provenance)
        // does not.
        db_bot.updated_at = "legacy-other".into();
        assert!(
            route_is_stale(&db_bot, &route),
            "different legacy stamp strings differ: with a provenance \
             divergence the route must drop"
        );
        let mut same_routing = provenance.clone();
        same_routing.updated_at = "legacy-other".into();
        assert!(!route_is_stale(&same_routing, &route));
    }
}
