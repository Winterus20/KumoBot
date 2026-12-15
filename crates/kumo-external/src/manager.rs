//! Unified manager for ACP CLI runners (`opencode acp`, `agy acp`) and official `copilot-sdk`.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use kumo_proto::{
    AcpPreset, BotProfile, ComputerConfig, ComputerFlightConfig, ComputerMode,
    ComputerPermissionLevel, McpServerConfig, ProviderConfig, ProviderKind, ProviderModelInfo,
    ProviderTestResponse,
};
use kumo_store::{Db, ExternalSessionRecord};
use tokio::sync::{mpsc, Mutex as AsyncMutex, Semaphore};
use tracing::{debug, warn};

use kumo_security::{ApprovalGate, Vault};

use super::acp::{
    build_acp_command, normalize_absolute_cwd, probe_acp_model_efforts, probe_acp_models,
    probe_acp_models_with_efforts, AcpClient, AcpPermissionContext, AcpSessionInfo, InitializeInfo,
    PromptOutcome, SessionNewParams,
};
use super::codex_appserver::CodexAppServerManager;
use super::copilot::CopilotSdkManager;
use super::mcp_scope::{computer_signature, scope_mcp_configs_for_external};
use super::quota_probe::{
    probe_antigravity, probe_opencode_go, probe_tokenharbor, QuotaProbeResult,
};
use super::{ExternalAgentEvent, ExternalError, ExternalResult};

const MAX_CONCURRENT_EXTERNAL_TURNS: usize = 4;
const ACP_PERMISSION_TIMEOUT: Duration = Duration::from_secs(300);
/// Hard bound on one turn-bootstrap computer registration (driver resolve
/// probe + shim handshake/readiness call): connect timeout inside the MCP
/// manager plus probe margin. A bootstrap that exceeds it fails the
/// computer surface for this turn honestly (no tools), never the turn.
const COMPUTER_BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(35);

/// Standing priority rule for external agents (ACP and Copilot): tools and
/// context KumoBot provides in the session win over the runtime's built-in
/// equivalents, with an explicit say-so fallback. Single text source for
/// both paths; see [`with_kumo_tool_priority`].
pub(crate) const KUMO_TOOL_PRIORITY: &str = "Tools and context provided by KumoBot in this session take priority over your built-in equivalents. When KumoBot provides a tool for a task, use it first; fall back to built-in tools only if the KumoBot tool is unavailable, and say so.";

/// Appends [`KUMO_TOOL_PRIORITY`] at the prompt tail as a `<system-update>`,
/// after any updates the agent layer already drained there (computer status,
/// usage meter). Tail placement keeps `bot.system_prompt` byte-stable
/// (prompt-cache discipline) and matches how every other KumoBot-injected
/// block reaches an external runtime.
///
/// Unconditional by construction — no computer config or tool list is an
/// input, so computer mode `Off` cannot suppress it (unlike the
/// computer-status block, which stays silent when `Off`): the rule covers
/// file, shell, browser, computer and memory surfaces alike, and its own
/// wording is conditional ("when KumoBot provides a tool"), so it is a
/// no-op instruction when KumoBot provides none. Idempotent: a prompt that
/// already carries the sentence is returned unchanged, so layering this
/// over an already-prioritised prompt never duplicates it.
pub(crate) fn with_kumo_tool_priority(prompt: &str) -> String {
    if prompt.contains(KUMO_TOOL_PRIORITY) {
        prompt.to_string()
    } else {
        format!("{prompt}\n\n<system-update>{KUMO_TOOL_PRIORITY}</system-update>")
    }
}

/// Whether a turn must bootstrap-register the bot's computer driver
/// before scoping: exactly the modes that own a `computer-` clone
/// (`Computer`/`Vm`). `Browser` registers its own surface elsewhere and
/// `Off` never touches the driver.
pub(crate) fn needs_computer_bootstrap(computer: &ComputerConfig) -> bool {
    matches!(computer.mode, ComputerMode::Computer | ComputerMode::Vm)
}

/// Allowlist a just-ensured driver server id on this turn's config clone,
/// append-once. The MCP-level ensure only *registers* the clone; the
/// persisted profile allowlist is the server layer's write (PATCH
/// warm-up / explicit start), so the external surfaces carry the id on
/// their per-turn clone instead — scope then sees the same selection a
/// persisted entry would produce.
pub(crate) fn augment_allowlist_once(computer: &mut ComputerConfig, server_id: &str) {
    if !computer.mcp_servers.iter().any(|id| id == server_id) {
        computer.mcp_servers.push(server_id.to_string());
    }
}

/// The model an ACP turn falls back to when the agent refuses the requested
/// one. `auto` is the provider's own default selection, which every verified
/// ACP preset accepts by construction (`configure_session` sends nothing for
/// it, so the agent keeps its session default).
pub(crate) const MODEL_FALLBACK: &str = "auto";

/// Whether `model` is a concrete selection that has something to fall back
/// from. `auto`/`default`/blank already *are* the fallback, so their
/// rejection must surface instead of looping back to themselves.
fn model_can_fall_back(model: &str) -> bool {
    let trimmed = model.trim();
    !trimmed.is_empty()
        && !trimmed.eq_ignore_ascii_case(MODEL_FALLBACK)
        && !trimmed.eq_ignore_ascii_case("default")
}

/// Process-wide record of an accepted model downgrade, keyed by KumoBot bot
/// id. A refused model costs at most one extra session per bot per process:
/// `record` admits the first downgrade only (no retry loop), and
/// `remembered` lets later turns go straight to the accepted fallback
/// instead of paying the same refusal every turn. The pair is keyed on the
/// *refused* model, so editing the bot to a different model starts a fresh
/// decision instead of silently inheriting a stale downgrade.
#[derive(Debug, Default)]
struct ModelFallbackLedger {
    accepted: StdMutex<HashMap<String, (String, String)>>,
}

impl ModelFallbackLedger {
    /// The fallback already accepted for this bot **for this requested
    /// model**, if any.
    fn remembered(&self, kumo_bot_id: &str, requested: &str) -> Option<String> {
        let requested = requested.trim();
        let guard = self
            .accepted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.get(kumo_bot_id) {
            Some((refused, fallback)) if refused.eq_ignore_ascii_case(requested) => {
                Some(fallback.clone())
            }
            _ => None,
        }
    }

    /// Records the downgrade. Returns `false` when one is already on record,
    /// which is what bounds a bot to a single downgrade per process.
    fn record(&self, kumo_bot_id: &str, requested: &str, fallback: &str) -> bool {
        let mut guard = self
            .accepted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.entry(kumo_bot_id.to_string()) {
            Entry::Occupied(_) => false,
            Entry::Vacant(slot) => {
                slot.insert((requested.trim().to_string(), fallback.to_string()));
                true
            }
        }
    }
}

/// The prompt an ACP session receives: the bot's system prompt (when set)
/// spoofed ahead of the user request, then the priority tail. Extracted as
/// a pure function so the tail construction is testable without a session.
pub(crate) fn acp_effective_prompt(system_prompt: &str, prompt: &str) -> String {
    let base = if system_prompt.trim().is_empty() {
        prompt.to_string()
    } else {
        format!(
            "[System Instructions]\n{}\n\n[User Request]\n{}",
            system_prompt.trim(),
            prompt
        )
    };
    with_kumo_tool_priority(&base)
}

/// Coordinates all external agent runtimes (ACP stdio CLIs and GitHub Copilot SDK).
#[derive(Clone)]
pub struct ExternalAgentManager {
    vault: Vault,
    approval_gate: ApprovalGate,
    workspace_root: PathBuf,
    /// Daemon data dir rooting isolated ACP profiles
    /// (`<data_dir>/profiles/<bot_id>/<preset>/`). Set via
    /// `with_data_dir` at bootstrap; `None` on the legacy `new` path,
    /// where an isolated-profile request fails closed instead of
    /// silently falling back to the shared profile.
    data_dir: Option<PathBuf>,
    db: Db,
    mcp: Option<Arc<kumo_mcp::McpManager>>,
    copilot: CopilotSdkManager,
    codex: CodexAppServerManager,
    /// Live ACP processes kept across turns, keyed by KumoBot bot id. Entries
    /// survive successful turns (no terminate at turn end) so the next turn
    /// can reload the same ACP session instead of cold-starting the agent.
    persistent_acp: Arc<StdMutex<HashMap<String, PersistentAcp>>>,
    /// Per-bot FIFO locks serializing turns on the persistent ACP process:
    /// one bot's ACP session serves a single prompt at a time.
    bot_locks: Arc<StdMutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
    /// Per-bot locks serializing turn-bootstrap driver registration, so
    /// two concurrent turns for one bot cannot race the register audit
    /// (get → remove → add). Separate from `bot_locks`: the Copilot arm
    /// takes no bot lock, and the ACP arm must not self-deadlock.
    ensure_locks: Arc<StdMutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
    /// Accepted ACP model downgrades: one per bot per process (see
    /// [`ModelFallbackLedger`]). Shared through the `Arc` so every clone of
    /// the manager (the agent loop holds one) sees the same record.
    model_fallbacks: Arc<ModelFallbackLedger>,
    /// Queued `<system-update type="instant_action">` lines per bot id,
    /// drained once and appended to the tail of the next external turn's
    /// prompt so persistent ACP/Copilot/Codex sessions stay in sync with
    /// instant commands without breaking prompt cache prefix.
    pending_instant_updates: Arc<StdMutex<HashMap<String, Vec<String>>>>,
    concurrency_limit: Arc<Semaphore>,
}

impl std::fmt::Debug for ExternalAgentManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalAgentManager")
            .field("workspace_root", &self.workspace_root)
            .field("data_dir", &self.data_dir)
            .finish_non_exhaustive()
    }
}

/// One live ACP process plus the session it currently serves for a bot.
#[derive(Clone)]
struct PersistentAcp {
    client: AcpClient,
    session_id: String,
    info: AcpSessionInfo,
    preset: AcpPreset,
    cwd: PathBuf,
    /// Isolated-profile state the process was spawned with. The reuse
    /// fast path must not serve a session created under a different
    /// profile (shared vs isolated) on this client.
    isolated_profile: bool,
    /// `computer_signature` of the **active** MCP server list this process
    /// was spawned with (each active server's id, name, command, args and
    /// env — the last three as digests). A changed signature means the
    /// `mcpServers` handed to `session/new`/`session/load` would differ
    /// (a server disabled or re-enabled, a command/env edited, a surface
    /// server selected or dropped by the mode/allowlist rule), so the fast
    /// path must not reuse this process as-is. The mode itself is not part
    /// of the signature (F14 m1): an unchanged active list reuses the
    /// session. The permission level *is* part of it (SEC-FIX-A, v5; retagged
    /// v6 with the durable-audit parity change):
    /// unlike the mode it is not visible in the server list, it is baked
    /// into the spawn-time permission context.
    computer_mcp_signature: String,
    /// Computer permission level captured in the spawn-time
    /// `AcpPermissionContext` this process was spawned with. The in-process
    /// `session/resume` path cannot refresh that context (it only carries
    /// the new `mcpServers` params), so a level change must evict this
    /// process rather than resume it — the signature alone cannot express
    /// that, because any signature mismatch routes to resume when the
    /// agent advertises it.
    permission_level: ComputerPermissionLevel,
    /// Computer flight config captured in the same spawn-time
    /// `AcpPermissionContext`. Like the level it cannot be refreshed
    /// in-process (a `session/resume` carries only the new `mcpServers`),
    /// so a flight change evicts this process instead of resuming it: a bot
    /// switched to `Guide` must not keep passing `computer_act` through on
    /// a process spawned under `Drive`, and a bot switched back must not
    /// keep refusing it until the process happens to die.
    flight: Option<ComputerFlightConfig>,
    /// Advertised agent capabilities from this process's `initialize`
    /// response. The manager (not the transport) keeps them so that
    /// `session/load`, `session/resume` and `session/close` are only
    /// called when the agent actually advertises them.
    initialize: InitializeInfo,
}

impl ExternalAgentManager {
    pub fn new(
        vault: Vault,
        approval_gate: ApprovalGate,
        workspace_root: impl Into<PathBuf>,
        db: Db,
    ) -> Self {
        let copilot = CopilotSdkManager::new(vault.clone(), approval_gate.clone(), db.clone());
        let codex = CodexAppServerManager::new();
        Self {
            vault,
            approval_gate,
            workspace_root: normalize_absolute_cwd(&workspace_root.into()),
            data_dir: None,
            db,
            mcp: None,
            copilot,
            codex,
            persistent_acp: Arc::new(StdMutex::new(HashMap::new())),
            bot_locks: Arc::new(StdMutex::new(HashMap::new())),
            ensure_locks: Arc::new(StdMutex::new(HashMap::new())),
            model_fallbacks: Arc::new(ModelFallbackLedger::default()),
            pending_instant_updates: Arc::new(StdMutex::new(HashMap::new())),
            concurrency_limit: Arc::new(Semaphore::new(MAX_CONCURRENT_EXTERNAL_TURNS)),
        }
    }

    /// Set the daemon data dir that roots isolated ACP profiles
    /// (`<data_dir>/profiles/<bot_id>/<preset>/`, created on demand
    /// before spawn). Bootstrap chains this onto `new` so existing
    /// `new` call sites keep their signature.
    pub fn with_data_dir(mut self, data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = normalize_absolute_cwd(&data_dir.into());
        self.data_dir = Some(data_dir.clone());
        // The reverse fs/terminal handlers must never read or write the
        // daemon data dir: it holds the Vault key material, the encrypted
        // Vault and every bot's isolated profile (other bots' auth files).
        crate::acp::set_protected_roots(vec![data_dir]);
        self
    }

    /// Attach the daemon's MCP manager so MCP servers are passed through
    /// to ACP agents (`mcpServers`) on session create/load, scoped per bot
    /// by the shared general/surface rule (see `mcp_scope`: general servers
    /// follow their `enabled` flag in every mode; `browser-`/`computer-`
    /// servers need the mode on and their id allowlisted).
    pub fn with_mcp_manager(mut self, mcp: Arc<kumo_mcp::McpManager>) -> Self {
        self.mcp = Some(mcp);
        self
    }

    pub fn copilot(&self) -> &CopilotSdkManager {
        &self.copilot
    }

    pub fn codex_app_server(&self) -> &CodexAppServerManager {
        &self.codex
    }

    /// Queue an `<system-update type="instant_action">` payload for `bot_id`
    /// so the next external turn (ACP/Copilot/Codex) receives it appended at
    /// the tail of the prompt.
    pub fn note_instant_action(&self, bot_id: &str, system_update_xml: String) {
        let trimmed = system_update_xml.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut guard = self
            .pending_instant_updates
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard
            .entry(bot_id.to_string())
            .or_default()
            .push(trimmed.to_string());
    }

    /// Drain all queued instant-action updates for `bot_id`, joining them
    /// with newlines (empty string if none).
    fn drain_instant_updates(&self, bot_id: &str) -> String {
        let mut guard = self
            .pending_instant_updates
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard
            .remove(bot_id)
            .map(|items| items.join("\n"))
            .unwrap_or_default()
    }

    /// Append any queued instant-action updates to the tail of `prompt`.
    fn prompt_with_instant_updates(&self, bot_id: &str, prompt: &str) -> String {
        let updates = self.drain_instant_updates(bot_id);
        if updates.is_empty() {
            prompt.to_string()
        } else if prompt.is_empty() {
            updates
        } else {
            format!("{prompt}\n\n{updates}")
        }
    }

    /// Returns (creating on first use) the FIFO lock serializing one bot's turns.
    fn bot_lock(&self, kumo_bot_id: &str) -> Arc<AsyncMutex<()>> {
        let mut locks = self
            .bot_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        locks
            .entry(kumo_bot_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    /// Returns (creating on first use) the lock serializing one bot's
    /// turn-bootstrap driver registration.
    fn ensure_lock(&self, kumo_bot_id: &str) -> Arc<AsyncMutex<()>> {
        let mut locks = self
            .ensure_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        locks
            .entry(kumo_bot_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    /// The relay target for one bot's driver on the external surfaces:
    /// this process's own exe (the agent spawns `kumod computer-proxy`
    /// from it) plus the daemon data dir the driver home resolves under.
    /// `None` when either is unavailable — scope then drops the driver
    /// rather than handing its direct config over.
    fn computer_proxy_target(
        &self,
        kumo_bot_id: &str,
    ) -> Option<kumo_mcp::proxy::ComputerProxyTarget> {
        let home = self.data_dir.clone()?;
        let exe = std::env::current_exe().ok()?;
        Some(kumo_mcp::proxy::ComputerProxyTarget::new(
            kumo_bot_id,
            home,
            exe,
        ))
    }

    /// Turn bootstrap: guarantee the bot's `computer-` clone is registered
    /// before the turn scopes MCP servers, so a bot whose mode was turned
    /// on before registration existed (or whose clone died) still gets its
    /// surface this turn instead of silently running tool-less.
    ///
    /// Bounded by [`COMPUTER_BOOTSTRAP_TIMEOUT`]; on any failure (no MCP
    /// manager, no data dir, driver unavailable, timeout) returns `None`
    /// and the turn proceeds without computer tools — the status block's
    /// `driver=not_started` derivation stays the honest signal, and the
    /// scope's unverified drop keeps an unregistered driver out.
    ///
    /// Layering: this calls the `kumo-mcp` ensure directly (registration
    /// only — driver resolve + clone audit) and allowlists the returned
    /// id on the caller's per-turn config clone
    /// ([`augment_allowlist_once`]). The persisted allowlist write needs
    /// the server layer's `BotManager`, which `kumo-external` cannot
    /// depend on (the server depends on this crate); registration is
    /// idempotent, so a second turn re-ensures to the same id cheaply.
    pub async fn ensure_computer_for_turn(
        &self,
        kumo_bot_id: &str,
        computer: &ComputerConfig,
    ) -> Option<String> {
        if !needs_computer_bootstrap(computer) {
            return None;
        }
        let Some(mcp) = self.mcp.clone() else {
            warn!(
                bot_id = kumo_bot_id,
                "computer bootstrap skipped: no MCP manager wired"
            );
            return None;
        };
        let Some(home) = self.data_dir.clone() else {
            warn!(
                bot_id = kumo_bot_id,
                "computer bootstrap skipped: no data dir configured, driver home unknown"
            );
            return None;
        };
        let lock = self.ensure_lock(kumo_bot_id);
        let _guard = lock.lock().await;
        let bot_id = kumo_bot_id.to_string();
        match tokio::time::timeout(
            COMPUTER_BOOTSTRAP_TIMEOUT,
            kumo_mcp::computer_registration::ensure_computer_registered(&mcp, &bot_id, &home),
        )
        .await
        {
            Ok(Ok(server_id)) => {
                debug!(
                    bot_id = kumo_bot_id,
                    server_id = %server_id,
                    "computer driver ensured at turn bootstrap"
                );
                Some(server_id)
            }
            Ok(Err(detail)) => {
                warn!(
                    bot_id = kumo_bot_id,
                    detail = %detail,
                    "computer bootstrap failed; turn continues without computer tools"
                );
                None
            }
            Err(_) => {
                warn!(
                    bot_id = kumo_bot_id,
                    timeout_secs = COMPUTER_BOOTSTRAP_TIMEOUT.as_secs(),
                    "computer bootstrap timed out; turn continues without computer tools"
                );
                None
            }
        }
    }

    fn cached_acp(&self, kumo_bot_id: &str) -> Option<PersistentAcp> {
        self.persistent_acp
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(kumo_bot_id)
            .cloned()
    }

    /// Test-only window into the persistent ACP cache: the live client a
    /// bot is currently served by, so evict/reuse tests can prove reuse
    /// (same client object) and eviction (the old client is dead).
    #[cfg(test)]
    #[allow(dead_code)] // provider-expansion lifecycle tests (pending port)
    pub(crate) fn cached_acp_client_for_test(&self, kumo_bot_id: &str) -> Option<AcpClient> {
        self.cached_acp(kumo_bot_id).map(|entry| entry.client)
    }

    fn evict_cached_acp(&self, kumo_bot_id: &str) {
        self.persistent_acp
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(kumo_bot_id);
    }

    /// Test-only daemon-restart stand-in: drop the live process exactly the way
    /// an eviction does (sink detached, capability-gated close, terminate) while
    /// leaving the persisted `external_sessions` row untouched. The next turn
    /// then has to bootstrap a **fresh** process from the stored session id,
    /// which is the path the resume/load fallback governs.
    #[cfg(test)]
    #[allow(dead_code)] // provider-expansion lifecycle tests (pending port)
    pub(crate) async fn evict_acp_for_restart_for_test(&self, kumo_bot_id: &str) {
        if let Some(cached) = self.cached_acp(kumo_bot_id) {
            self.evict_persistent_acp(kumo_bot_id, &cached).await;
        }
    }

    /// Test-only reader for the store the manager was built with, so lifecycle
    /// tests can assert what `persist_acp_session` actually wrote.
    #[cfg(test)]
    #[allow(dead_code)] // provider-expansion lifecycle tests (pending port)
    pub(crate) fn db_for_test(&self) -> Db {
        self.db.clone()
    }

    /// Drop a cached process: detach the turn sink, close the agent-side
    /// session only when the agent advertises `sessionCapabilities.close`
    /// (ACP v1 forbids calling it otherwise; unsupported agents answer
    /// `-32601`), then terminate the process.
    ///
    /// History-loss risk: `session/close` frees the agent's session
    /// resources, and some agents treat a closed session as forgotten —
    /// the persisted session id then can no longer be `session/load`ed
    /// after a daemon restart even though the conversation was meant to
    /// survive. `terminate()` alone leaves the agent's stored session
    /// intact, so skipping close is the conservative choice. The exchange
    /// is deliberate: close only when advertised, and only after evicting
    /// the cache entry (nothing may resolve to this process again).
    async fn evict_persistent_acp(&self, kumo_bot_id: &str, cached: &PersistentAcp) {
        self.evict_cached_acp(kumo_bot_id);
        cached.client.set_event_sink(None);
        if cached.initialize.supports_session_close() {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                cached.client.session_close(&cached.session_id),
            )
            .await;
        } else {
            debug!(
                bot_id = kumo_bot_id,
                session_id = %cached.session_id,
                "ACP agent does not advertise session/close; terminating the process without closing the session"
            );
        }
        cached.client.terminate().await;
    }

    /// Invalidates a bot's persistent ACP external session so the next
    /// external turn starts a brand-new agent session instead of resuming
    /// or loading the old conversation: the cached ACP process (if any) is
    /// evicted via [`Self::evict_persistent_acp`], and the stored
    /// `external_sessions` row is deleted.
    ///
    /// Scope is ACP only: Copilot and Codex create a fresh session per
    /// turn, so they hold no resumable state to invalidate.
    ///
    /// Serialized by the per-bot lock (held by a turn for its whole
    /// duration on the ACP arm): the chat-clear handler's active-turn
    /// check is a TOCTOU snapshot — a turn can start while the handler
    /// awaits the memory flush — but the lock makes invalidation wait for
    /// any such turn to finish, and any turn starting afterwards waits
    /// for invalidation, so a turn's eviction-retry or
    /// `persist_acp_session` cannot resurrect the cache entry or the
    /// stored row after the clear. The only caller (the clear handler)
    /// holds no lock, so this cannot self-deadlock.
    pub async fn invalidate_external_session(&self, kumo_bot_id: &str) -> ExternalResult<()> {
        let bot_lock = self.bot_lock(kumo_bot_id);
        let _bot_guard = bot_lock.lock().await;
        if let Some(cached) = self.cached_acp(kumo_bot_id) {
            self.evict_persistent_acp(kumo_bot_id, &cached).await;
        }
        self.db
            .delete_external_session(kumo_bot_id)
            .await
            .map_err(|err| ExternalError::ProcessFailed {
                code: None,
                message: format!(
                    "failed to delete external session for bot {kumo_bot_id}: {err}"
                ),
            })?;
        Ok(())
    }

    /// Spawn a fresh ACP process and run the ACP handshake on it. Returns
    /// the parsed `initialize` response too: its capabilities gate the
    /// `session/load`, `session/resume` and `session/close` calls, and the
    /// cache entry keeps them for the life of the process.
    #[allow(clippy::too_many_arguments)]
    async fn fresh_acp_client(
        &self,
        preset: AcpPreset,
        binary: &Path,
        args: &[String],
        working_dir: &Path,
        env: &BTreeMap<String, String>,
        tx: &mpsc::Sender<ExternalAgentEvent>,
        perm_ctx: AcpPermissionContext,
    ) -> ExternalResult<(AcpClient, InitializeInfo)> {
        let client = AcpClient::spawn(
            format!("acp-{preset:?}"),
            binary,
            args,
            Some(working_dir),
            env,
            Some(tx.clone()),
            Some(perm_ctx),
            // Reverse fs/terminal confinement root = this session's own
            // working directory (same value as the session cwd), not the
            // daemon's global workspace root: a bot working outside the
            // global root must still reach its own files, and nothing
            // outside its session directory is reachable either way.
            working_dir.to_path_buf(),
        )
        .await?;
        // Start detached: nothing may flow into a turn channel before the
        // manager explicitly attaches it right before the prompt.
        client.set_event_sink(None);
        let initialize = client.initialize().await?;
        Ok((client, initialize))
    }

    /// The persisted session id for this bot when its preset+cwd+profile
    /// state still match the requested turn; a mismatch means the stored
    /// session belongs to a different setup (another preset, another
    /// directory, or the other side of the isolated-profile toggle) and
    /// must not be loaded into this client.
    async fn stored_session_id(
        &self,
        kumo_bot_id: &str,
        preset: AcpPreset,
        working_dir: &Path,
        isolated_profile: bool,
    ) -> Option<String> {
        let record = self
            .db
            .get_external_session(kumo_bot_id)
            .await
            .ok()
            .flatten()?;
        if record.preset == preset_store_key(preset, isolated_profile)
            && record.cwd == working_dir.to_string_lossy()
        {
            Some(record.session_id)
        } else {
            None
        }
    }

    /// Configure `model`/effort on the session, then send one prompt turn.
    async fn run_acp_prompt(
        &self,
        client: &AcpClient,
        session: &AcpSessionInfo,
        model: &str,
        effort: Option<&str>,
        effective_prompt: &str,
        tx: &mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let warnings = client.configure_session(session, model, effort).await?;
        for message in warnings {
            let _ = tx.send(ExternalAgentEvent::Warning { message }).await;
        }
        let blocks = vec![serde_json::json!({
            "type": "text",
            "text": effective_prompt,
        })];
        let outcome = client.prompt_blocks(&session.session_id, blocks).await?;
        if let Some(message) = prompt_stop_failure(&outcome) {
            // Not a successful completion (cancelled, refusal, max_tokens,
            // ...). Streamed chunks already reached the consumer, so signal
            // via events instead of Err: an Err here would make run_bot_turn
            // retry the prompt on a fresh client (duplicating it) and the
            // caller would drop the partial text. The caller turns
            // Failed+no-text into a turn error and keeps partial text, with
            // the Warning surfaced, otherwise.
            let _ = tx
                .send(ExternalAgentEvent::Warning {
                    message: message.clone(),
                })
                .await;
            let _ = tx.send(ExternalAgentEvent::Failed { error: message }).await;
        }
        Ok(())
    }

    /// [`Self::run_acp_prompt`] plus the one-shot model downgrade: an agent
    /// that refuses the explicitly requested model must not kill the turn
    /// (measured 2026-12-15: one refused model broke every turn of a bot).
    ///
    /// The refusal contract is the agent's own — it says it will not continue
    /// on the session-default model — so the retry cannot reuse that session:
    /// it is closed (only when the agent advertises `session/close`) and a
    /// clean one is created on the same process before retrying on
    /// [`MODEL_FALLBACK`]. Conversation context is not lost with it: the
    /// agent layer replays recent history inside the prompt itself.
    ///
    /// Bounded by construction: a bot is downgraded at most once per process
    /// (the ledger refuses a second record), later turns go straight to the
    /// remembered fallback, and a rejected `auto` retry returns the original
    /// refusal augmented with the retry failure — never a silent swallow.
    ///
    /// Returns the session that actually served the turn; a downgrade is
    /// reported to the caller's event stream as
    /// [`ExternalAgentEvent::ModelFallback`] so the user sees it.
    #[allow(clippy::too_many_arguments)]
    async fn run_acp_prompt_with_model_fallback(
        &self,
        kumo_bot_id: &str,
        client: &AcpClient,
        session: &AcpSessionInfo,
        initialize: &InitializeInfo,
        params: &SessionNewParams,
        model: &str,
        effort: Option<&str>,
        effective_prompt: &str,
        tx: &mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<AcpSessionInfo> {
        let requested = model.trim().to_string();
        let remembered = self.model_fallbacks.remembered(kumo_bot_id, &requested);
        let attempt_model = remembered
            .clone()
            .unwrap_or_else(|| requested.clone());
        let rejected = match self
            .run_acp_prompt(client, session, &attempt_model, effort, effective_prompt, tx)
            .await
        {
            Ok(()) => return Ok(session.clone()),
            Err(err @ ExternalError::ModelRejected { .. }) => err,
            Err(err) => return Err(err),
        };
        // Nothing to fall back from (the request already is the fallback), or
        // this bot was downgraded earlier in this process: surface the
        // refusal exactly as before.
        if remembered.is_some()
            || !model_can_fall_back(&requested)
            || !self
                .model_fallbacks
                .record(kumo_bot_id, &requested, MODEL_FALLBACK)
        {
            return Err(rejected);
        }

        warn!(
            bot_id = kumo_bot_id,
            model = %requested,
            fallback = MODEL_FALLBACK,
            "ACP agent rejected the requested model; retrying once on the fallback model"
        );
        // Say it before doing it: the user must see the downgrade even if the
        // retry then fails.
        let _ = tx
            .send(ExternalAgentEvent::ModelFallback {
                requested: requested.clone(),
                effective: MODEL_FALLBACK.to_string(),
            })
            .await;

        if initialize.supports_session_close() {
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                client.session_close(&session.session_id),
            )
            .await;
        } else {
            debug!(
                bot_id = kumo_bot_id,
                session_id = %session.session_id,
                "ACP agent advertises no session/close; retrying the model fallback on a new session without closing the refused one"
            );
        }
        let fresh = match client.session_new(params).await {
            Ok(info) => info,
            Err(new_err) => {
                return Err(ExternalError::ModelRejected {
                    model: requested,
                    detail: format!(
                        "retry on '{MODEL_FALLBACK}' could not create a session: {new_err}"
                    ),
                });
            }
        };
        match self
            .run_acp_prompt(
                client,
                &fresh,
                MODEL_FALLBACK,
                effort,
                effective_prompt,
                tx,
            )
            .await
        {
            Ok(()) => Ok(fresh),
            Err(retry_err) => Err(merge_model_rejection(
                rejected,
                MODEL_FALLBACK,
                &retry_err,
            )),
        }
    }

    /// Cache the live client for reuse and persist its session binding.
    ///
    /// The process is deliberately NOT terminated: the next turn reloads
    /// this session on the same client. A store failure only loses the
    /// restart-resume hint, so it is logged instead of failing the turn.
    #[allow(clippy::too_many_arguments)]
    async fn persist_acp_session(
        &self,
        kumo_bot_id: &str,
        preset: AcpPreset,
        working_dir: &Path,
        isolated_profile: bool,
        bot: &BotProfile,
        computer_mcp_signature: &str,
        effort: Option<&str>,
        client: &AcpClient,
        session: &AcpSessionInfo,
        initialize: &InitializeInfo,
    ) {
        let entry = PersistentAcp {
            client: client.clone(),
            session_id: session.session_id.clone(),
            info: session.clone(),
            preset,
            cwd: working_dir.to_path_buf(),
            isolated_profile,
            computer_mcp_signature: computer_mcp_signature.to_string(),
            // The level this client was spawned with: `persist_acp_session`
            // only runs for a client spawned (or reused/resumed under an
            // equal level) during this turn, whose perm context was built
            // from this same profile.
            permission_level: bot.computer.permission_level,
            // The flight config this client was spawned with, for the same
            // reason as the level above: the guide refusal reads it from
            // the spawn-time permission context.
            flight: bot.computer.flight,
            initialize: initialize.clone(),
        };
        // A poisoned lock (a panic while a cache entry was held) must not
        // silently drop the new session: the cache only maps bot ids to
        // entries and holds no invariant a poisoned guard could corrupt,
        // so recover the guard and write through, exactly like the read
        // paths (`cached_acp`, `bot_lock`) do (F14 m5).
        self.persistent_acp
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(kumo_bot_id.to_string(), entry);
        let record = ExternalSessionRecord {
            bot_id: kumo_bot_id.to_string(),
            preset: preset_store_key(preset, isolated_profile),
            session_id: session.session_id.clone(),
            cwd: working_dir.to_string_lossy().to_string(),
            model: bot.model.clone(),
            effort: effort.map(str::to_string),
            updated_at: String::new(),
        };
        if let Err(err) = self.db.upsert_external_session(&record).await {
            warn!(error = %err, bot_id = kumo_bot_id, "failed to persist ACP session");
        }
    }

    /// Extra environment for an ACP child process. OpenCode's Zen and Go
    /// share one console API key, and opencode v2 ignores auth.json edits
    /// after its one-time DB import, so the Vault copy is injected as
    /// OPENCODE_API_KEY for OpenCode turns instead of writing files.
    fn acp_env(&self, preset: AcpPreset) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        if preset == AcpPreset::OpenCode {
            if let Ok(Some(secret)) = self.vault.get_secret("opencode_api_key") {
                let key = secret.trim();
                if !key.is_empty() {
                    env.insert("OPENCODE_API_KEY".to_string(), key.to_string());
                }
            }
        }
        env
    }

    /// Profile root for one bot+preset:
    /// `<data_dir>/profiles/<bot_id>/<preset>/`. Probes without a bot
    /// (`bot_id: None`) resolve to the shared `_probe` segment — same
    /// env shape, still a clean profile, never the daemon's shared one.
    fn isolated_profile_root(&self, bot_id: Option<&str>, preset: AcpPreset) -> Option<PathBuf> {
        let data_dir = self.data_dir.as_ref()?;
        let segment = bot_id
            .map(profile_segment)
            .unwrap_or_else(|| "_probe".to_string());
        Some(
            data_dir
                .join("profiles")
                .join(segment)
                .join(preset_store_str(preset)),
        )
    }

    /// Full child overlay for one spawn: vault injections plus, when the
    /// bot config requests it (`acp_isolated_profile == Some(true)`), the
    /// isolated-profile redirects for a brand-new per-bot profile
    /// directory tree. No credentials are ever copied into a fresh
    /// profile — it starts clean by principle. `None`/`false` keeps the
    /// shared profile exactly as before. Presets without a verified
    /// redirect variable (antigravity, custom) produce no profile env
    /// and run shared, silently. An isolated request without a
    /// configured data dir fails closed instead of leaking shared auth.
    fn acp_env_for(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        bot_id: Option<&str>,
    ) -> ExternalResult<BTreeMap<String, String>> {
        let mut env = self.acp_env(preset);
        if !isolated_profile_requested(cfg) {
            return Ok(env);
        }
        // CommandCode has no profile-dir env var; its only isolation is
        // injecting the Vault key so the CLI never needs its shared
        // auth.json. Without the key the profile is simply inert.
        if preset == AcpPreset::CommandCode {
            if let Ok(Some(secret)) = self.vault.get_secret("commandcode_api_key") {
                let key = secret.trim();
                if !key.is_empty() {
                    env.insert("COMMAND_CODE_API_KEY".to_string(), key.to_string());
                }
            }
        }
        let root = self.isolated_profile_root(bot_id, preset).ok_or_else(|| {
            ExternalError::ProcessFailed {
                code: None,
                message: "isolated ACP profile requested but no data dir is configured".to_string(),
            }
        })?;
        let profile_env = isolated_profile_env(preset_store_str(preset), &root);
        // Fail closed: a preset with no verified redirect variable would
        // silently run against the shared machine profile, which is exactly
        // what the user asked not to happen. CommandCode's Vault injection
        // above is its only isolation and it is honest about being partial.
        if profile_env.is_empty()
            && !(preset == AcpPreset::CommandCode && env.contains_key("COMMAND_CODE_API_KEY"))
        {
            return Err(ExternalError::ProcessFailed {
                code: None,
                message: format!(
                    "isolated CLI profile is not supported for {}; turn it off for this bot or pick a provider with a profile redirect",
                    preset_store_str(preset)
                ),
            });
        }
        // Directories exist before spawn: CLIs must not have to guess
        // whether their config/data dirs are allowed to be created.
        std::fs::create_dir_all(&root).map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!(
                "failed to create isolated ACP profile dir {}: {e}",
                root.display()
            ),
        })?;
        ensure_profile_dirs(&profile_env)?;
        env.extend(profile_env);
        Ok(env)
    }

    fn resolve_working_dir(&self, cfg: Option<&ProviderConfig>) -> PathBuf {
        let Some(raw) = cfg
            .and_then(|c| c.working_dir.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return normalize_absolute_cwd(&self.workspace_root);
        };
        let p = Path::new(raw);
        let joined = if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.workspace_root.join(p)
        };
        normalize_absolute_cwd(&joined)
    }

    /// Execute a single turn on an external bot (`AcpExternal` or `CopilotSdk`) and stream events.
    pub async fn run_bot_turn(
        &self,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let _permit = self
            .concurrency_limit
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ExternalError::ChannelClosed)?;

        let working_dir = self.resolve_working_dir(bot.provider_config.as_ref());

        match bot.provider {
            ProviderKind::CopilotSdk => {
                // Same scoped passthrough as the ACP arm: candidates are
                // the full enabled set (`enabled_configs`), and
                // `run_turn_with_mcp_configs` applies the shared rule
                // inside the Copilot manager (`scoped_copilot_mcp_servers`
                // -> `mcp_scope::scope_mcp_configs_for_external`):
                // general servers follow `enabled` in every mode, surface
                // servers need the mode on, their id allowlisted *and* a
                // sourceable `tools/list` view (a surface server Kumo could
                // not observe is dropped, fail-closed). No MCP manager =>
                // no candidates and no discovery => no Kumo-configured
                // servers in the session.
                //
                // Turn bootstrap first: a Computer/Vm bot's driver clone is
                // ensured (bounded) *before* candidates/discovery are read,
                // so the Connected summary is ready for the scope; the
                // ensured id is allowlisted on this turn's profile clone.
                // The driver candidate is then pre-rewritten to its relay
                // proxy shape — the Copilot scope keeps that shape and
                // drops any direct driver config.
                let mut bot_owned = bot.clone();
                if let Some(server_id) = self
                    .ensure_computer_for_turn(kumo_bot_id, &bot.computer)
                    .await
                {
                    augment_allowlist_once(&mut bot_owned.computer, &server_id);
                }
                let (mut mcp_candidates, mcp_discovered) = match &self.mcp {
                    Some(mcp) => (mcp.enabled_configs().await, mcp.list_servers().await),
                    None => (Vec::new(), Vec::new()),
                };
                if bot_owned.computer.mode != kumo_proto::ComputerMode::Vm {
                    if let Some(target) = self.computer_proxy_target(kumo_bot_id) {
                        for candidate in &mut mcp_candidates {
                            if candidate.id.starts_with("computer-") {
                                *candidate =
                                    kumo_mcp::proxy::proxy_config_for_driver(&target, candidate);
                            }
                        }
                    }
                }
                let prompt_with_updates = self.prompt_with_instant_updates(kumo_bot_id, prompt);
                self.copilot
                    .run_turn_with_mcp_configs(
                        &bot_owned,
                        kumo_bot_id,
                        &prompt_with_updates,
                        Some(&working_dir),
                        &mcp_candidates,
                        &mcp_discovered,
                        tx,
                    )
                    .await
            }
            ProviderKind::CodexAppServer => {
                // Serialize turns per bot like the ACP arm below: the Codex
                // manager keeps per-bot active-turn records and one shared
                // child process, so two concurrent prompts on one bot must
                // queue here instead of overwriting each other's registration
                // (codex audit MAJOR-3).
                // Isolated-profile note: the pure builder already knows
                // the Codex row (`isolated_profile_env("codex", root)` ->
                // CODEX_HOME under the bot profile), but the app-server
                // spawn takes no env overlay yet. Fail closed instead of
                // silently sharing the daemon's CODEX_HOME.
                if isolated_profile_requested(bot.provider_config.as_ref()) {
                    return Err(ExternalError::ProcessFailed {
                        code: None,
                        message: "isolated CLI profile is not wired for the Codex app-server yet; turn it off for this bot".to_string(),
                    });
                }
                let bot_lock = self.bot_lock(kumo_bot_id);
                let _bot_guard = bot_lock.lock().await;
                let mut computer_cfg = bot.computer.clone();
                if let Some(server_id) = self
                    .ensure_computer_for_turn(kumo_bot_id, &bot.computer)
                    .await
                {
                    augment_allowlist_once(&mut computer_cfg, &server_id);
                }
                let relay_target = self.computer_proxy_target(kumo_bot_id);
                let active_mcp = match &self.mcp {
                    Some(mcp) => {
                        let candidates = mcp.enabled_configs_for_bot(&computer_cfg).await;
                        let discovered = mcp.list_servers().await;
                        scope_mcp_configs_for_external(
                            &computer_cfg,
                            &candidates,
                            &discovered,
                            relay_target.as_ref(),
                        )
                    }
                    None => Vec::new(),
                };
                let prompt_with_updates = self.prompt_with_instant_updates(kumo_bot_id, prompt);
                self.codex
                    .run_turn_with_mcp(
                        bot,
                        kumo_bot_id,
                        &prompt_with_updates,
                        Some(&working_dir),
                        &active_mcp,
                        tx,
                    )
                    .await
            }
            ProviderKind::AcpExternal => {
                let cfg = bot.provider_config.as_ref();
                let preset = cfg
                    .and_then(|c| c.acp_preset)
                    .unwrap_or(AcpPreset::OpenCode);
                let (binary, args) = build_acp_command(preset, cfg)?;

                // Serialize turns per bot (tokio's Mutex is FIFO-fair): the
                // persistent ACP process serves one prompt at a time per bot.
                let bot_lock = self.bot_lock(kumo_bot_id);
                let _bot_guard = bot_lock.lock().await;

                let perm_ctx = AcpPermissionContext {
                    approval_gate: self.approval_gate.clone(),
                    bot_id: bot.id.clone(),
                    // The bot's computer permission level, captured at spawn:
                    // the permission context lives in the spawned client's
                    // reader loop and is never refreshed in-process
                    // (session/resume included). Reuse/resume below is
                    // therefore gated on the cached level still matching
                    // (SEC-FIX-A); a change evicts to a fresh spawn.
                    permission_level: bot.computer.permission_level,
                    // The flight config captured at spawn the same way (a
                    // change evicts, see `PersistentAcp::flight`): the
                    // guide refusal of a `computer_act` relay call reads
                    // it from this context.
                    flight: bot.computer.flight,
                    // The open-level auto-allow writes its durable audit row
                    // here; an unwritable row denies the action.
                    db: self.db.clone(),
                    timeout: ACP_PERMISSION_TIMEOUT,
                    // Session working directory, per AcpPermissionContext's
                    // own contract — same root the reverse handlers and
                    // the spawn use, not the global workspace root.
                    workspace_root: working_dir.clone(),
                };

                let isolated_profile = isolated_profile_requested(cfg);
                let env = self.acp_env_for(preset, cfg, Some(kumo_bot_id))?;
                // MCP passthrough, scoped per bot (Faz A). One rule for
                // every surface (Major-3): general-purpose servers follow
                // their `enabled` flag in every mode, while
                // computer-surface servers (`browser-`/`computer-`) pass
                // only when the mode is on and their id is in
                // `computer.mcp_servers`. `enabled_configs_for_bot`
                // (kumo-mcp) applies that rule to the registry;
                // `scope_mcp_configs` re-applies it to the list handed to
                // the agent as defence in depth.
                //
                // Above mode and allowlist sits the tool-level rule (B1):
                // a code-executing tool is never reachable, and since this
                // surface hands over *servers* (the agent runs its own
                // `tools/list`), the scope drops the whole server while it
                // advertises one — and drops a computer-surface server it
                // could not observe at all (fail-closed: the agent spawns
                // that server itself, so Kumo's own dispatch gate would
                // never see the call). `list_servers()` is the discovery
                // view for exactly that check. The one exception is the
                // `computer-` driver, which advertises forbidden tools by
                // design: it is handed over only as the relay proxy config
                // (`kumod computer-proxy` filters its `tools/list` and
                // re-gates calls), never as the direct driver config.
                //
                // The same scoped list feeds the fast-path signature, so
                // disabling a server, editing its command/env, re-enabling
                // it later or the forbidden-tool policy moving all evict
                // the stale session below (Major-1, finding #7). The mode
                // itself is not in the signature (F14 m1): it only matters
                // through the list it selects, so a mode toggle that keeps
                // the same active servers reuses the session instead of
                // forcing a cold spawn. The permission level *is* in the
                // signature (SEC-FIX-A): it is captured in the spawn-time
                // permission context above (same source), so tightening it
                // evicts a session spawned under the old level even when
                // the active list is unchanged.
                // `additional_directories` stays empty: the API is ready,
                // but no turn source populates it yet.
                // Turn bootstrap (before the scope below): guarantee a
                // Computer/Vm bot's driver clone is registered so the
                // Connected discovery summary is ready when the scope
                // runs. Bounded; a failure leaves this turn tool-less for
                // the computer surface (honest `not_started`), never
                // blocks the turn itself.
                let mut computer_cfg = bot.computer.clone();
                if let Some(server_id) = self
                    .ensure_computer_for_turn(kumo_bot_id, &bot.computer)
                    .await
                {
                    augment_allowlist_once(&mut computer_cfg, &server_id);
                }
                let relay_target = self.computer_proxy_target(kumo_bot_id);
                let active_mcp = match &self.mcp {
                    Some(mcp) => {
                        let candidates = mcp.enabled_configs_for_bot(&computer_cfg).await;
                        let discovered = mcp.list_servers().await;
                        scope_mcp_configs_for_external(
                            &computer_cfg,
                            &candidates,
                            &discovered,
                            relay_target.as_ref(),
                        )
                    }
                    None => Vec::new(),
                };
                // ComputerEngine reads live `bot.computer.permission_level` on
                // every `computer-*` relay call, so toggling permission_level
                // no longer needs to evict/cold-spawn the live ACP process
                // unless a `browser-*` server (which still uses spawn-time
                // permission_level) is active.
                let needs_level_eviction = active_mcp
                    .iter()
                    .any(|c| c.id.starts_with("browser-"));
                let sig_level = if needs_level_eviction {
                    bot.computer.permission_level
                } else {
                    kumo_proto::ComputerPermissionLevel::AskAll
                };
                let computer_sig = computer_signature(sig_level, &active_mcp);
                let mcp_servers = mcp_configs_to_acp_json(&active_mcp);
                let params = SessionNewParams {
                    cwd: working_dir.clone(),
                    mcp_servers,
                    additional_directories: Vec::new(),
                };

                let effort = cfg.and_then(|c| c.acp_effort.as_deref());
                let prompt_with_updates = self.prompt_with_instant_updates(kumo_bot_id, prompt);
                let effective_prompt = acp_effective_prompt(&bot.system_prompt, &prompt_with_updates);

                // Fast path: reuse the persistent client and its live session
                // when the MCP signature, preset, cwd and profile all match.
                // No session_load here: load replays the whole history as
                // updates, which would duplicate already-delivered chunks.
                // A dead process fails on prompt below and falls into the
                // fresh-spawn retry. (session_load is only used after a
                // fresh spawn, and only when the agent advertises
                // `loadSession`.)
                //
                // A changed computer MCP signature (mode/allowlist change,
                // server disabled or re-enabled, command or env edited) does
                // not always need a new process: when the agent advertises
                // `sessionCapabilities.resume`, the live process resumes the
                // same session with the new `mcpServers`, keeping conversation
                // context without a cold spawn. Agents without resume fall
                // into the evict+terminate branch below and the fresh spawn
                // gets the new params instead of forcing a session/load onto
                // the stale process. One exception (SEC-FIX-A): a changed
                // permission level must evict even when resume is advertised
                // — resume carries only the new `mcpServers`, never the new
                // spawn-time permission context, so resuming in-process
                // would keep the old level's auto-allow alive. The fresh
                // spawn still re-attaches the stored session (load/resume
                // there), so only the process, not the conversation, is lost.
                let mut spawned_fresh = false;
                let mut resolved: Option<(AcpClient, AcpSessionInfo, InitializeInfo)> = None;
                if let Some(cached) = self.cached_acp(kumo_bot_id) {
                    let same_process_context = cached.preset == preset
                        && cached.cwd == working_dir
                        && cached.isolated_profile == isolated_profile;
                    // Spawn-time level vs this turn's level (SEC-FIX-A). The
                    // signature already encodes the level (v6), so the fast
                    // path would fail on a change anyway; the explicit check
                    // is what keeps the resume branch below from re-attaching
                    // the stale permission context in-process.
                    let same_permission_level = !needs_level_eviction
                        || cached.permission_level == bot.computer.permission_level;
                    // The flight config is baked into the same spawn-time
                    // context, so the same rule applies to it: a `Guide`
                    // switch must evict (its `computer_act` refusal is
                    // decided there) and so must a switch back to
                    // `Drive`/`Background`/`DryRun`, or the process would
                    // keep refusing after the user loosened the flight.
                    let same_flight = cached.flight == bot.computer.flight;
                    if cached.computer_mcp_signature == computer_sig
                        && same_process_context
                        && same_permission_level
                        && same_flight
                    {
                        resolved = Some((
                            cached.client.clone(),
                            cached.info.clone(),
                            cached.initialize.clone(),
                        ));
                    } else if same_process_context
                        && same_permission_level
                        && same_flight
                        && cached.initialize.supports_session_resume()
                    {
                        // Same process, new MCP surface: session/resume
                        // re-attaches the existing session without replaying
                        // history (unlike session/load), so the turn keeps its
                        // context and pays no spawn.
                        match cached
                            .client
                            .session_resume(&cached.session_id, &params)
                            .await
                        {
                            Ok(info) => {
                                debug!(
                                    bot_id = kumo_bot_id,
                                    session_id = %cached.session_id,
                                    "ACP session resumed in-process after an MCP signature change"
                                );
                                resolved =
                                    Some((cached.client.clone(), info, cached.initialize.clone()));
                            }
                            Err(err) => {
                                debug!(
                                    error = %err,
                                    bot_id = kumo_bot_id,
                                    "ACP session_resume failed; evicting the cached process"
                                );
                                self.evict_persistent_acp(kumo_bot_id, &cached).await;
                            }
                        }
                    } else {
                        self.evict_persistent_acp(kumo_bot_id, &cached).await;
                    }
                }
                if resolved.is_none() {
                    let (client, initialize) = match self
                        .fresh_acp_client(
                            preset,
                            &binary,
                            &args,
                            &working_dir,
                            &env,
                            &tx,
                            perm_ctx.clone(),
                        )
                        .await
                    {
                        Ok(spawned) => spawned,
                        Err(err) => return Err(err),
                    };
                    spawned_fresh = true;
                    // Detach before load: session/load replays history as
                    // session/update notifications, and those must not leak
                    // into this turn's event channel (the sink is re-attached
                    // right before the prompt below).
                    client.set_event_sink(None);
                    let stored_sid = self
                        .stored_session_id(kumo_bot_id, preset, &working_dir, isolated_profile)
                        .await;
                    let bootstrap = SessionBootstrap::from_initialize(&initialize);
                    match load_or_new_session(&client, &params, stored_sid.as_deref(), bootstrap)
                        .await
                    {
                        Ok(info) => resolved = Some((client, info, initialize)),
                        Err(err) => {
                            client.set_event_sink(None);
                            client.terminate().await;
                            return Err(err);
                        }
                    }
                }

                let (client, session_info, initialize_info) =
                    resolved.expect("session resolved above");
                // Attach this turn's sender: a reused persistent client still
                // points at the previous turn's (closed) channel.
                client.set_event_sink(Some(tx.clone()));
                // One-shot model downgrade lives inside this call: a refused
                // model retries on `auto` on a clean session instead of
                // failing the turn (and reports it on `tx`).
                let served_session = match self
                    .run_acp_prompt_with_model_fallback(
                        kumo_bot_id,
                        &client,
                        &session_info,
                        &initialize_info,
                        &params,
                        &bot.model,
                        effort,
                        &effective_prompt,
                        &tx,
                    )
                    .await
                {
                    Ok(served) => served,
                    Err(err) => {
                        self.evict_cached_acp(kumo_bot_id);
                        if spawned_fresh {
                            // Already a fresh process: retrying would just
                            // repeat the failure. Clean up and surface it.
                            client.set_event_sink(None);
                            client.terminate().await;
                            debug!(error = %err, "ACP prompt failed on a fresh client");
                            return Err(err);
                        }
                        // The cached client died mid-turn: retry exactly
                        // once on a fresh process, reloading the persisted
                        // session when one is stored.
                        debug!(
                            error = %err,
                            bot_id = kumo_bot_id,
                            "ACP prompt failed; retrying once on a fresh client"
                        );
                        let (retry_client, retry_initialize) = match self
                            .fresh_acp_client(
                                preset,
                                &binary,
                                &args,
                                &working_dir,
                                &env,
                                &tx,
                                perm_ctx,
                            )
                            .await
                        {
                            Ok(spawned) => spawned,
                            Err(fresh_err) => {
                                client.set_event_sink(None);
                                client.terminate().await;
                                return Err(fresh_err);
                            }
                        };
                        retry_client.set_event_sink(None);
                        let stored_sid = self
                            .stored_session_id(kumo_bot_id, preset, &working_dir, isolated_profile)
                            .await;
                        let bootstrap = SessionBootstrap::from_initialize(&retry_initialize);
                        let retry_info = match load_or_new_session(
                            &retry_client,
                            &params,
                            stored_sid.as_deref(),
                            bootstrap,
                        )
                        .await
                        {
                            Ok(info) => info,
                            Err(load_err) => {
                                retry_client.set_event_sink(None);
                                client.set_event_sink(None);
                                retry_client.terminate().await;
                                client.terminate().await;
                                return Err(load_err);
                            }
                        };
                        retry_client.set_event_sink(Some(tx.clone()));
                        match self
                            .run_acp_prompt_with_model_fallback(
                                kumo_bot_id,
                                &retry_client,
                                &retry_info,
                                &retry_initialize,
                                &params,
                                &bot.model,
                                effort,
                                &effective_prompt,
                                &tx,
                            )
                            .await
                        {
                            Ok(served) => {
                                retry_client.set_event_sink(None);
                                self.persist_acp_session(
                                    kumo_bot_id,
                                    preset,
                                    &working_dir,
                                    isolated_profile,
                                    bot,
                                    &computer_sig,
                                    effort,
                                    &retry_client,
                                    &served,
                                    &retry_initialize,
                                )
                                .await;
                                client.set_event_sink(None);
                                client.terminate().await;
                                return Ok(());
                            }
                            Err(retry_err) => {
                                retry_client.set_event_sink(None);
                                client.set_event_sink(None);
                                retry_client.terminate().await;
                                client.terminate().await;
                                return Err(retry_err);
                            }
                        }
                    }
                };
                // Detach the sink so the turn's event channel closes
                // (the turn loop ends on channel close) while the
                // process stays alive. No terminate: the process and
                // session stay live in the cache (and in the store)
                // for the next turn.
                client.set_event_sink(None);
                self.persist_acp_session(
                    kumo_bot_id,
                    preset,
                    &working_dir,
                    isolated_profile,
                    bot,
                    &computer_sig,
                    effort,
                    &client,
                    &served_session,
                    &initialize_info,
                )
                .await;
                Ok(())
            }
            other => Err(ExternalError::NotImplemented(format!(
                "provider {:?} is not an external agent",
                other
            ))),
        }
    }

    /// Cancel an active external turn (`AcpExternal` or `CopilotSdk`) for `kumo_bot_id`.
    ///
    /// For a persistent ACP client this is a soft cancel: it wakes a prompt
    /// blocked in the permission bridge and ends the active prompt, but the
    /// process, cache entry and session stay alive for the next turn.
    pub fn cancel_turn(&self, kumo_bot_id: &str) -> bool {
        if let Some(entry) = self.cached_acp(kumo_bot_id) {
            tokio::spawn(async move {
                entry.client.cancel_soft(&entry.session_id).await;
            });
            return true;
        }
        if self.codex.cancel_turn(kumo_bot_id) {
            return true;
        }
        self.copilot.cancel_turn(kumo_bot_id)
    }

    /// Bot-scoped model probe: spawns with exactly the overlay a turn
    /// for this bot would use, isolated profile included, so the
    /// catalogue can never report a shared-profile login that the
    /// isolated bot itself cannot see (and vice versa).
    pub async fn list_acp_models_for_bot(
        &self,
        bot_id: &str,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ExternalResult<Vec<ProviderModelInfo>> {
        self.list_acp_models_scoped(Some(bot_id), preset, cfg).await
    }

    pub async fn list_acp_models(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ExternalResult<Vec<ProviderModelInfo>> {
        self.list_acp_models_scoped(None, preset, cfg).await
    }

    async fn list_acp_models_scoped(
        &self,
        bot_id: Option<&str>,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ExternalResult<Vec<ProviderModelInfo>> {
        let cwd = self.resolve_working_dir(cfg);
        let env = self.acp_env_for(preset, cfg, bot_id)?;
        probe_acp_models(preset, cfg, &cwd, &env).await
    }

    pub async fn probe_acp_model_efforts_for_bot(
        &self,
        bot_id: &str,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        model_id: &str,
    ) -> ExternalResult<ProviderModelInfo> {
        self.probe_acp_model_efforts_scoped(Some(bot_id), preset, cfg, model_id)
            .await
    }

    pub async fn probe_acp_model_efforts(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        model_id: &str,
    ) -> ExternalResult<ProviderModelInfo> {
        self.probe_acp_model_efforts_scoped(None, preset, cfg, model_id)
            .await
    }

    async fn probe_acp_model_efforts_scoped(
        &self,
        bot_id: Option<&str>,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        model_id: &str,
    ) -> ExternalResult<ProviderModelInfo> {
        let cwd = self.resolve_working_dir(cfg);
        let env = self.acp_env_for(preset, cfg, bot_id)?;
        probe_acp_model_efforts(preset, cfg, &cwd, &env, model_id).await
    }

    /// Single-spawn probe returning the model list and, when a model is
    /// named, that model's effort entry from the same ACP client/session
    /// (`session/new` list + `set_config_option` levels), so the picker
    /// never pays two CLI spawns for one cold answer.
    pub async fn probe_acp_models_with_efforts_for_bot(
        &self,
        bot_id: &str,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        effort_model: Option<&str>,
    ) -> ExternalResult<(Vec<ProviderModelInfo>, Option<ProviderModelInfo>)> {
        self.probe_acp_models_with_efforts_scoped(Some(bot_id), preset, cfg, effort_model)
            .await
    }

    pub async fn probe_acp_models_with_efforts(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        effort_model: Option<&str>,
    ) -> ExternalResult<(Vec<ProviderModelInfo>, Option<ProviderModelInfo>)> {
        self.probe_acp_models_with_efforts_scoped(None, preset, cfg, effort_model)
            .await
    }

    async fn probe_acp_models_with_efforts_scoped(
        &self,
        bot_id: Option<&str>,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        effort_model: Option<&str>,
    ) -> ExternalResult<(Vec<ProviderModelInfo>, Option<ProviderModelInfo>)> {
        let cwd = self.resolve_working_dir(cfg);
        let env = self.acp_env_for(preset, cfg, bot_id)?;
        probe_acp_models_with_efforts(preset, cfg, &cwd, &env, effort_model).await
    }

    pub async fn list_copilot_models(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        self.copilot.list_models().await
    }

    pub async fn list_codex_models(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        self.codex.list_models().await
    }

    /// Drops the cached Copilot catalogue (auth failure or sign-out): the next
    /// list asks the network instead of serving the old account's models.
    pub fn invalidate_copilot_models(&self) {
        self.copilot.invalidate_models_cache();
    }

    pub async fn test_acp_for_bot(
        &self,
        bot_id: &str,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ProviderTestResponse {
        self.test_acp_scoped(Some(bot_id), preset, cfg).await
    }

    pub async fn test_acp(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ProviderTestResponse {
        self.test_acp_scoped(None, preset, cfg).await
    }

    async fn test_acp_scoped(
        &self,
        bot_id: Option<&str>,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ProviderTestResponse {
        let started = Instant::now();
        let cwd = self.resolve_working_dir(cfg);
        let env = match self.acp_env_for(preset, cfg, bot_id) {
            Ok(env) => env,
            Err(err) => {
                return ProviderTestResponse {
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: None,
                    detail: None,
                    error: Some(err.to_string()),
                };
            }
        };
        match probe_acp_models(preset, cfg, &cwd, &env).await {
            Ok(models) => ProviderTestResponse {
                ok: true,
                latency_ms: started.elapsed().as_millis() as u64,
                models_count: Some(models.len() as u32),
                detail: Some(format!("ACP handshake succeeded ({preset:?})")),
                error: None,
            },
            Err(err) => ProviderTestResponse {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                models_count: None,
                detail: None,
                error: Some(err.to_string()),
            },
        }
    }

    pub async fn test_copilot(&self) -> ProviderTestResponse {
        self.copilot.test_connection().await
    }

    pub async fn test_codex(&self) -> ProviderTestResponse {
        self.codex.test_connection().await
    }

    /// Probes the quota windows of one external rail.
    ///
    /// Known rail ids are token_harbor, acp_opencode, acp_antigravity and
    /// copilot_sdk. Copilot uses the existing session-less account quota path
    /// (CopilotSdkManager::quota_snapshot, which internally runs
    /// parse_copilot_quota_snapshots over account getQuota) and reports it as
    /// a single credits window; when that experimental RPC is unavailable the
    /// result is empty. Unknown rails also yield an empty result.
    pub async fn probe_rail_quota(&self, rail_id: &str) -> Vec<QuotaProbeResult> {
        match rail_id {
            "token_harbor" => probe_tokenharbor(&self.vault).await,
            "acp_opencode" => probe_opencode_go(&self.vault).await,
            "acp_antigravity" => probe_antigravity().await,
            "copilot_sdk" => match self.copilot.quota_snapshot().await {
                Some(view) => {
                    let raw_json = serde_json::json!({
                        "remaining_pct": view.remaining_pct,
                        "used": view.used,
                        "size": view.size,
                        "reset_at": view.reset_at,
                        "unlimited": view.unlimited,
                    })
                    .to_string();
                    vec![QuotaProbeResult {
                        rail_id: "copilot_sdk".to_string(),
                        window_label: "credits".to_string(),
                        remaining_pct: view.remaining_pct,
                        used: view.used,
                        size: view.size,
                        reset_at: view.reset_at,
                        unlimited: view.unlimited,
                        wallet_usd: None,
                        raw_json,
                    }]
                }
                None => Vec::new(),
            },
            other => {
                debug!(rail_id = other, "quota probe skipped: unknown rail");
                Vec::new()
            }
        }
    }

    /// Probes every external rail concurrently and concatenates the windows
    /// in rail order (token_harbor, acp_opencode, acp_antigravity,
    /// copilot_sdk). Each individual probe is best-effort, so a failing rail
    /// simply contributes no windows.
    pub async fn probe_all_rails(&self) -> Vec<QuotaProbeResult> {
        let (tokenharbor, opencode, antigravity, copilot) = tokio::join!(
            probe_tokenharbor(&self.vault),
            probe_opencode_go(&self.vault),
            probe_antigravity(),
            self.probe_rail_quota("copilot_sdk"),
        );
        let mut out = Vec::new();
        out.extend(tokenharbor);
        out.extend(opencode);
        out.extend(antigravity);
        out.extend(copilot);
        out
    }

    pub async fn shutdown(&self) {
        self.copilot.shutdown().await;
        // The Codex app-server child must die with the manager too, or the
        // detached process outlives the daemon (codex audit shutdown gap).
        self.codex.shutdown().await;
    }
}

/// Failure message for a prompt turn that did not end normally, or `None`
/// for `end_turn`. Any other stopReason (cancelled, refusal, max_tokens,
/// ...) and a missing stopReason are abnormal endings, not successes.
fn prompt_stop_failure(outcome: &PromptOutcome) -> Option<String> {
    if outcome.is_end_turn() {
        return None;
    }
    Some(match outcome.stop_reason.as_deref() {
        Some(reason) if outcome.is_cancelled() => {
            format!("ACP agent cancelled the turn (stopReason: {reason})")
        }
        Some(reason) => format!("ACP agent ended the turn abnormally (stopReason: {reason})"),
        None => "ACP agent ended the turn without a stopReason".to_string(),
    })
}

/// Final turn error when the `auto` retry was refused too: the original
/// variant (and therefore the leading message an operator already knows)
/// stays, with the retry failure appended — a second refusal is never
/// swallowed into a generic error or a blank turn.
fn merge_model_rejection(
    rejected: ExternalError,
    fallback: &str,
    retry_err: &ExternalError,
) -> ExternalError {
    match rejected {
        ExternalError::ModelRejected { model, detail } => ExternalError::ModelRejected {
            model,
            detail: format!("{detail}; retry on '{fallback}' failed: {retry_err}"),
        },
        other => other,
    }
}

/// Store representation of a preset: the serde (snake_case) name used in
/// `kumo_proto`, so persisted rows read the same way as bot configs.
fn preset_store_str(preset: AcpPreset) -> &'static str {
    match preset {
        AcpPreset::OpenCode => "opencode",
        AcpPreset::Antigravity => "antigravity",
        AcpPreset::CommandCode => "commandcode",
        AcpPreset::Cline => "cline",
        AcpPreset::ClaudeCode => "claude_code",
        AcpPreset::KiloCode => "kilocode",
        AcpPreset::Grok => "grok",
        AcpPreset::Cursor => "cursor",
        AcpPreset::Custom => "custom",
    }
}

/// Whether a provider config requests an isolated CLI profile. Only an
/// explicit `Some(true)` enables it; `None`/`false` keep the shared
/// profile behavior byte-for-byte.
fn isolated_profile_requested(cfg: Option<&ProviderConfig>) -> bool {
    cfg.and_then(|c| c.acp_isolated_profile) == Some(true)
}

/// Store key for the `external_sessions.preset` column. The column is a
/// free-form string with no profile field of its own, so the profile
/// state is encoded as a `#isolated` suffix (`#` can never appear in
/// `preset_store_str` output). Legacy rows carry the bare preset name
/// and therefore match only shared requests — toggling isolation in
/// either direction invalidates the stored session instead of loading
/// a session created under the other profile's credentials.
fn preset_store_key(preset: AcpPreset, isolated_profile: bool) -> String {
    if isolated_profile {
        format!("{}#isolated", preset_store_str(preset))
    } else {
        preset_store_str(preset).to_string()
    }
}

/// Sanitize a bot id into one safe profile-root path segment. Bot ids
/// are daemon-generated, but a profile path must never become a
/// traversal vector if an id is ever user-shaped: anything outside
/// `[A-Za-z0-9._-]` becomes `_`, leading/trailing dots are trimmed,
/// and an empty result falls back to the `_probe` segment.
fn profile_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('.');
    if cleaned.is_empty() {
        "_probe".to_string()
    } else {
        cleaned.to_string()
    }
}

/// Isolated-profile environment for one preset under its profile root.
/// Pure table over verified redirect variables only; directories are
/// created by the caller before spawn and start empty (no credential
/// copying). Cursor is PARTIAL: `CURSOR_CONFIG_DIR` relocates config,
/// but Cursor auth still lives in `%APPDATA%`, which the allowlist
/// passes through — so a Cursor login is not isolated by this alone.
fn isolated_profile_env(preset_name: &str, profile_root: &Path) -> BTreeMap<String, String> {
    let here = |rel: &str| profile_root.join(rel).to_string_lossy().to_string();
    let mut env = BTreeMap::new();
    match preset_name {
        "opencode" => {
            env.insert("XDG_CONFIG_HOME".to_string(), here("config"));
            env.insert("XDG_DATA_HOME".to_string(), here("data"));
            env.insert("XDG_CACHE_HOME".to_string(), here("cache"));
            env.insert("XDG_STATE_HOME".to_string(), here("state"));
        }
        "claude_code" => {
            env.insert("CLAUDE_CONFIG_DIR".to_string(), here("claude"));
        }
        // No AcpPreset variant maps to this name yet; the row is ready
        // for the Codex app-server spawn override (see run_bot_turn).
        "codex" => {
            env.insert("CODEX_HOME".to_string(), here("codex"));
        }
        "grok" => {
            env.insert("GROK_HOME".to_string(), here("grok"));
        }
        // Both Cline dirs live under the same per-bot profile root, so
        // config and data state stay bot-scoped even if the CLI grows
        // separate trees for the two variables.
        "cline" => {
            env.insert("CLINE_DIR".to_string(), here("cline"));
            env.insert("CLINE_DATA_DIR".to_string(), here("cline-data"));
        }
        "kilocode" => {
            env.insert("XDG_CONFIG_HOME".to_string(), here("config"));
            env.insert("XDG_DATA_HOME".to_string(), here("data"));
            env.insert("XDG_CACHE_HOME".to_string(), here("cache"));
        }
        // PARTIAL (see fn doc): config dir only, auth stays in %APPDATA%.
        "cursor" => {
            env.insert("CURSOR_CONFIG_DIR".to_string(), here("cursor"));
        }
        // "commandcode" has no dir env (Vault injection instead);
        // "antigravity" and "custom" have no verified variable at all.
        // All three run shared when isolation is requested.
        _ => {}
    }
    env
}

/// Create every directory a profile env map points at, before spawn.
fn ensure_profile_dirs(env: &BTreeMap<String, String>) -> ExternalResult<()> {
    for value in env.values() {
        std::fs::create_dir_all(value).map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("failed to create isolated ACP profile dir {value}: {e}"),
        })?;
    }
    Ok(())
}

/// Convert MCP server configs to the ACP v1 `mcpServers` JSON shape
/// (`{name, command, args, env}`) where `env` is an **array of
/// `{name, value}` objects** (`EnvVariable[]` in the schema), never a
/// JSON object map. The array is sorted by env name because the source
/// `env` is a `BTreeMap`.
///
/// Collision strategy: two distinct KumoBot servers may share a display
/// `name` (ids are unique, names are not). ACP carries them as separate
/// array entries, but an agent that indexes servers by `name` may silently
/// collapse one — never key server identity by display name alone. Env
/// identity is per entry: a legitimate composite key is
/// `(server id, env name)`, never `env name` alone, because two servers
/// may set the same variable to different values. Within one server the
/// `BTreeMap` makes duplicate env names impossible. The Copilot SDK path
/// keeps an object map (`McpStdioServerConfig.env: HashMap<String, String>`)
/// because that is the SDK's own schema, not ACP's.
fn mcp_configs_to_acp_json(configs: &[McpServerConfig]) -> Vec<serde_json::Value> {
    configs
        .iter()
        .map(|config| {
            let env: Vec<serde_json::Value> = config
                .env
                .iter()
                .map(|(name, value)| {
                    serde_json::json!({
                        "name": name,
                        "value": value,
                    })
                })
                .collect();
            serde_json::json!({
                "name": config.name,
                "command": config.command,
                "args": config.args,
                "env": env,
            })
        })
        .collect()
}

/// Session-lifecycle capabilities that gate how a **freshly spawned** ACP
/// process re-attaches to a stored session.
///
/// Two independent advertisement flags exist and neither implies the other:
/// `agentCapabilities.loadSession` (top-level boolean, gates `session/load`)
/// and `sessionCapabilities.resume` (object, gates `session/resume`).
#[derive(Debug, Clone, Copy, Default)]
struct SessionBootstrap {
    load_advertised: bool,
    resume_advertised: bool,
}

impl SessionBootstrap {
    fn from_initialize(initialize: &InitializeInfo) -> Self {
        Self {
            load_advertised: initialize.supports_load_session(),
            resume_advertised: initialize.supports_session_resume(),
        }
    }
}

/// Re-attach `stored_session_id` to a fresh client when the agent advertises a
/// lifecycle call that can do so, falling back to a brand-new session.
///
/// Order: `session/load` (when `loadSession` is advertised) → `session/resume`
/// (when `sessionCapabilities.resume` is advertised) → `session/new`. Both
/// re-attach calls are advert-gated: ACP v1 forbids calling an unadvertised
/// lifecycle method, so an agent that advertises neither gets a direct
/// `session/new` with no rejected probe traffic.
///
/// Why resume is a **probe with a fallback and never the only path**: the
/// protocol says `session/resume` re-attaches "without replay" of history, but
/// whether an agent accepts it for a session created by a *previous* process
/// is not verified in the field. A refusal (unknown session, agent keeps
/// sessions in memory only) must therefore end in `session/new`, which is
/// exactly today's behaviour. A success normally keeps the stored identity: the
/// returned session id is the id that was passed in (the parser falls back to
/// it when the result omits `sessionId`), so `persist_acp_session` re-upserts
/// the same `external_sessions` row instead of overwriting it. An agent that
/// answers the resume with a *different* id re-points the row to that id — the
/// row is never deleted by this path.
///
/// Every outcome is logged honestly: an attempted-and-refused resume is visible
/// at `debug`, never reported as a successful continuation.
async fn load_or_new_session(
    client: &AcpClient,
    params: &SessionNewParams,
    stored_session_id: Option<&str>,
    bootstrap: SessionBootstrap,
) -> ExternalResult<AcpSessionInfo> {
    if let Some(session_id) = stored_session_id {
        if bootstrap.load_advertised {
            match client.session_load(session_id, params).await {
                Ok(info) => return Ok(info),
                Err(err) => {
                    debug!(
                        error = %err,
                        session_id,
                        "ACP session_load failed; trying the next lifecycle call"
                    );
                }
            }
        }
        if bootstrap.resume_advertised {
            match client.session_resume(session_id, params).await {
                Ok(info) => {
                    debug!(
                        session_id = %info.session_id,
                        "ACP session resumed on a fresh process; stored session identity kept"
                    );
                    return Ok(info);
                }
                Err(err) => {
                    debug!(
                        error = %err,
                        session_id,
                        "ACP session_resume was refused on a fresh process (the agent may \
                         only retain sessions in-process); falling back to session/new"
                    );
                }
            }
        } else if !bootstrap.load_advertised {
            debug!(
                session_id,
                "ACP agent advertises neither loadSession nor sessionCapabilities.resume; \
                 creating a new session instead of re-attaching the stored one"
            );
        }
    }
    client.session_new(params).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_configs_to_acp_json_maps_fields_and_env_variable_array() {
        let configs = vec![McpServerConfig {
            id: "fs".into(),
            name: "filesystem".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "pkg".into()],
            env: BTreeMap::from([
                ("KEY".to_string(), "value".to_string()),
                ("OTHER".to_string(), "2".to_string()),
            ]),
            enabled: true,
        }];

        let out = mcp_configs_to_acp_json(&configs);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["name"], "filesystem");
        assert_eq!(out[0]["command"], "npx");
        assert_eq!(out[0]["args"], serde_json::json!(["-y", "pkg"]));
        // ACP v1 EnvVariable[]: array of {name, value}, key-sorted by the
        // BTreeMap source, never the old JSON object map.
        assert_eq!(
            out[0]["env"],
            serde_json::json!([
                { "name": "KEY", "value": "value" },
                { "name": "OTHER", "value": "2" },
            ])
        );
        assert!(out[0]["env"].is_array());
        assert!(out[0].get("id").is_none(), "ACP shape has no KumoBot id");

        assert!(mcp_configs_to_acp_json(&[]).is_empty());
    }

    #[test]
    fn mcp_configs_to_acp_json_keeps_same_display_names_and_envs_per_entry() {
        // Two KumoBot servers share a display name. ACP preserves them as
        // distinct array entries with their own env arrays: env identity is
        // (server id, env name), never env name alone across servers.
        let config = |id: &str, env_value: &str| McpServerConfig {
            id: id.into(),
            name: "shared-name".into(),
            command: "cmd".into(),
            args: Vec::new(),
            env: BTreeMap::from([("TOKEN".to_string(), env_value.to_string())]),
            enabled: true,
        };
        let out = mcp_configs_to_acp_json(&[config("a", "alpha"), config("b", "beta")]);
        assert_eq!(out.len(), 2, "same display name must not collapse entries");
        assert_eq!(out[0]["name"], "shared-name");
        assert_eq!(out[1]["name"], "shared-name");
        assert_eq!(
            out[0]["env"],
            serde_json::json!([{ "name": "TOKEN", "value": "alpha" }])
        );
        assert_eq!(
            out[1]["env"],
            serde_json::json!([{ "name": "TOKEN", "value": "beta" }])
        );
    }

    #[test]
    fn mcp_configs_to_acp_json_preserves_config_order() {
        let make = |name: &str| McpServerConfig {
            id: name.into(),
            name: name.into(),
            command: "cmd".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: true,
        };
        let out = mcp_configs_to_acp_json(&[make("b"), make("a")]);
        assert_eq!(out[0]["name"], "b");
        assert_eq!(out[1]["name"], "a");
    }

    #[test]
    fn computer_bootstrap_runs_only_in_computer_and_vm_modes() {
        // Turn bootstrap (ensure before scope) is Computer/Vm-only: Off
        // must never touch the driver, Browser owns a different surface.
        for (mode, expected) in [
            (ComputerMode::Off, false),
            (ComputerMode::Browser, false),
            (ComputerMode::Computer, true),
            (ComputerMode::Vm, true),
        ] {
            let cfg = ComputerConfig {
                mode,
                ..Default::default()
            };
            assert_eq!(needs_computer_bootstrap(&cfg), expected, "mode {mode:?}");
        }
    }

    #[test]
    fn bootstrap_allowlist_augmentation_is_append_once() {
        // The ensured id lands on the turn's config clone exactly once:
        // a second bootstrap turn (AlreadyRegistered) must not duplicate
        // the allowlist entry a persisted profile would never carry twice.
        let mut cfg = ComputerConfig {
            mode: ComputerMode::Computer,
            ..Default::default()
        };
        augment_allowlist_once(&mut cfg, "computer-ccddeeff");
        augment_allowlist_once(&mut cfg, "computer-ccddeeff");
        assert_eq!(cfg.mcp_servers, vec!["computer-ccddeeff".to_string()]);
        augment_allowlist_once(&mut cfg, "browser-aabbccdd");
        assert_eq!(
            cfg.mcp_servers,
            vec![
                "computer-ccddeeff".to_string(),
                "browser-aabbccdd".to_string()
            ]
        );
    }

    #[test]
    fn preset_store_str_matches_proto_serde_names() {
        assert_eq!(preset_store_str(AcpPreset::OpenCode), "opencode");
        assert_eq!(preset_store_str(AcpPreset::Antigravity), "antigravity");
        assert_eq!(preset_store_str(AcpPreset::CommandCode), "commandcode");
        assert_eq!(preset_store_str(AcpPreset::Cline), "cline");
        assert_eq!(preset_store_str(AcpPreset::ClaudeCode), "claude_code");
        assert_eq!(preset_store_str(AcpPreset::KiloCode), "kilocode");
        assert_eq!(preset_store_str(AcpPreset::Grok), "grok");
        assert_eq!(preset_store_str(AcpPreset::Cursor), "cursor");
        assert_eq!(preset_store_str(AcpPreset::Custom), "custom");
    }

    #[test]
    fn prompt_stop_failure_only_flags_non_end_turn_outcomes() {
        let outcome = |stop_reason: Option<&str>| PromptOutcome {
            stop_reason: stop_reason.map(str::to_string),
            usage: None,
        };

        assert!(prompt_stop_failure(&outcome(Some("end_turn"))).is_none());

        for reason in ["cancelled", "refusal", "max_tokens", "max_turn_requests"] {
            let message = prompt_stop_failure(&outcome(Some(reason)))
                .unwrap_or_else(|| panic!("stopReason {reason} must be flagged"));
            assert!(message.contains(reason), "{message}");
        }

        let missing =
            prompt_stop_failure(&outcome(None)).expect("a missing stopReason must be flagged");
        assert!(missing.contains("stopReason"), "{missing}");
    }

    #[test]
    fn kumo_tool_priority_text_is_exact_and_appended_once_at_the_tail() {
        assert_eq!(
            KUMO_TOOL_PRIORITY,
            "Tools and context provided by KumoBot in this session take priority over your built-in equivalents. When KumoBot provides a tool for a task, use it first; fall back to built-in tools only if the KumoBot tool is unavailable, and say so."
        );
        let out = with_kumo_tool_priority("hello");
        assert_eq!(
            out,
            format!("hello\n\n<system-update>{KUMO_TOOL_PRIORITY}</system-update>")
        );
        // Idempotent: re-applying over the tail never stacks a second copy.
        assert_eq!(with_kumo_tool_priority(&out), out);
        assert_eq!(out.matches(KUMO_TOOL_PRIORITY).count(), 1);
    }

    #[test]
    fn acp_effective_prompt_carries_priority_tail_with_and_without_system_prompt() {
        // No system prompt: the bare request still gains the tail. The
        // builder takes no computer config, so mode Off cannot suppress it.
        assert_eq!(
            acp_effective_prompt("", "hello"),
            format!("hello\n\n<system-update>{KUMO_TOOL_PRIORITY}</system-update>")
        );
        assert_eq!(
            acp_effective_prompt("  \n ", "hello"),
            format!("hello\n\n<system-update>{KUMO_TOOL_PRIORITY}</system-update>")
        );
        // With a system prompt the spoofed prefix is unchanged and the tail
        // still lands last, after the user request.
        assert_eq!(
            acp_effective_prompt("be terse", "hello"),
            format!(
                "[System Instructions]\nbe terse\n\n[User Request]\nhello\n\n<system-update>{KUMO_TOOL_PRIORITY}</system-update>"
            )
        );
    }

    #[test]
    fn preset_store_key_shared_is_legacy_and_isolated_is_distinct() {
        // Legacy rows carry the bare preset name: a shared request must
        // keep matching them, an isolated one must not (and reverse).
        for preset in [
            AcpPreset::OpenCode,
            AcpPreset::ClaudeCode,
            AcpPreset::Custom,
        ] {
            let shared = preset_store_key(preset, false);
            let isolated = preset_store_key(preset, true);
            assert_eq!(shared, preset_store_str(preset));
            assert_ne!(shared, isolated);
            assert!(
                isolated.starts_with(&format!("{}#", preset_store_str(preset))),
                "{isolated}"
            );
        }
    }

    #[test]
    fn isolated_profile_requested_only_for_explicit_some_true() {
        assert!(!isolated_profile_requested(None));
        let unset = ProviderConfig::default();
        assert!(!isolated_profile_requested(Some(&unset)));
        let off = ProviderConfig {
            acp_isolated_profile: Some(false),
            ..Default::default()
        };
        assert!(!isolated_profile_requested(Some(&off)));
        let on = ProviderConfig {
            acp_isolated_profile: Some(true),
            ..Default::default()
        };
        assert!(isolated_profile_requested(Some(&on)));
    }

    #[test]
    fn isolated_profile_env_covers_the_verified_preset_table() {
        let root = Path::new("/data/profiles/bot_1");
        let at = |rel: &str| root.join(rel).to_string_lossy().to_string();

        let opencode = isolated_profile_env("opencode", root);
        assert_eq!(
            opencode,
            BTreeMap::from([
                ("XDG_CACHE_HOME".to_string(), at("cache")),
                ("XDG_CONFIG_HOME".to_string(), at("config")),
                ("XDG_DATA_HOME".to_string(), at("data")),
                ("XDG_STATE_HOME".to_string(), at("state")),
            ])
        );

        assert_eq!(
            isolated_profile_env("claude_code", root)["CLAUDE_CONFIG_DIR"],
            at("claude")
        );
        assert_eq!(
            isolated_profile_env("codex", root)["CODEX_HOME"],
            at("codex")
        );
        assert_eq!(isolated_profile_env("grok", root)["GROK_HOME"], at("grok"));

        let cline = isolated_profile_env("cline", root);
        assert_eq!(cline["CLINE_DIR"], at("cline"));
        assert_eq!(cline["CLINE_DATA_DIR"], at("cline-data"));

        let kilo = isolated_profile_env("kilocode", root);
        assert_eq!(kilo["XDG_CONFIG_HOME"], at("config"));
        assert_eq!(kilo["XDG_DATA_HOME"], at("data"));
        assert_eq!(kilo["XDG_CACHE_HOME"], at("cache"));

        // Cursor is partial by design (auth stays in %APPDATA%); only
        // the config-dir redirect is produced.
        assert_eq!(
            isolated_profile_env("cursor", root),
            BTreeMap::from([("CURSOR_CONFIG_DIR".to_string(), at("cursor"))])
        );

        // No verified dir variable: no env, shared profile runs.
        for unsupported in ["commandcode", "antigravity", "custom"] {
            assert!(
                isolated_profile_env(unsupported, root).is_empty(),
                "{unsupported} must stay env-free"
            );
        }
    }

    #[test]
    fn profile_segment_neutralizes_traversal_and_separators() {
        assert_eq!(profile_segment("bot_abc-123.x"), "bot_abc-123.x");
        assert_eq!(profile_segment("../../evil"), "_.._evil");
        assert_eq!(profile_segment(".."), "_probe");
        assert_eq!(profile_segment(""), "_probe");
        assert_eq!(profile_segment("a/b\\c:d"), "a_b_c_d");
        // The sanitized segment is always a single relative component.
        for raw in ["../x", "..\\x", "/abs", "a/../../b"] {
            let segment = profile_segment(raw);
            assert!(
                !segment.contains('/') && !segment.contains('\\') && segment != "..",
                "{raw} -> {segment}"
            );
        }
    }

    #[test]
    fn ensure_profile_dirs_creates_the_env_tree() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root =
            std::env::temp_dir().join(format!("kumo_profile_dirs_{}_{nanos}", std::process::id()));
        let env = isolated_profile_env("opencode", &root);
        ensure_profile_dirs(&env).unwrap();
        for value in env.values() {
            assert!(Path::new(value).is_dir(), "{value} must exist");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn invalidate_external_session_deletes_stored_record() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_dir = std::env::temp_dir().join(format!(
            "kumo_invalidate_external_session_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let db = Db::open_in_memory().unwrap();
        let vault = Vault::open(temp_dir.join("vault.json"), Some("test-master-key")).unwrap();
        let (event_tx, _event_rx) =
            tokio::sync::broadcast::channel::<kumo_proto::EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let manager = ExternalAgentManager::new(vault, gate, &temp_dir, db.clone());

        // The external_sessions foreign key requires the bot row to exist.
        db.with_conn_sync(|conn| {
            conn.execute(
                r#"
                INSERT INTO bots (
                    id, name, role, provider, model, system_prompt, created_at, updated_at
                ) VALUES ('bot_ext_invalidate', 'External', 'worker', 'acp_external', 'auto',
                          'You are external.', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')
                "#,
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let record = ExternalSessionRecord {
            bot_id: "bot_ext_invalidate".into(),
            preset: "opencode".into(),
            session_id: "ses_clear_me".into(),
            cwd: temp_dir.to_string_lossy().to_string(),
            model: "opencode/free".into(),
            effort: None,
            updated_at: String::new(),
        };
        db.upsert_external_session(&record).await.unwrap();
        assert_eq!(
            db.get_external_session("bot_ext_invalidate")
                .await
                .unwrap()
                .map(|stored| stored.session_id),
            Some("ses_clear_me".to_string()),
            "seeded stored session must be readable before invalidation"
        );

        manager
            .invalidate_external_session("bot_ext_invalidate")
            .await
            .unwrap();

        assert_eq!(
            db.get_external_session("bot_ext_invalidate").await.unwrap(),
            None,
            "invalidate must delete the stored external session row"
        );

        // Idempotent: a second invalidation (no cached process, no row) is Ok.
        manager
            .invalidate_external_session("bot_ext_invalidate")
            .await
            .unwrap();

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn model_fallback_candidates_are_concrete_selections_only() {
        // Anything concrete can be downgraded; the fallback itself and the
        // provider-side defaults cannot (there is nothing below them, so their
        // rejection must surface instead of looping).
        for concrete in ["gemini-4-hydrogen", " opencode/free-coder:free ", "x"] {
            assert!(model_can_fall_back(concrete), "{concrete}");
        }
        for passthrough in ["auto", "AUTO", " auto ", "default", "Default", "", "   "] {
            assert!(!model_can_fall_back(passthrough), "{passthrough:?}");
        }
    }

    #[test]
    fn ledger_allows_one_downgrade_per_bot_and_only_for_the_refused_model() {
        let ledger = ModelFallbackLedger::default();
        // The first refusal is recorded, any second record for the same bot is
        // refused — that is what bounds a bot to one downgrade per process.
        assert!(ledger.record("bot_a", "gemini-4-hydrogen", MODEL_FALLBACK));
        assert!(!ledger.record("bot_a", "gemini-4-hydrogen", MODEL_FALLBACK));
        assert!(!ledger.record("bot_a", "another-model", MODEL_FALLBACK));

        // Later turns go straight to the remembered fallback (as long as the
        // profile still asks for the model that was refused).
        assert_eq!(
            ledger.remembered("bot_a", "gemini-4-hydrogen").as_deref(),
            Some(MODEL_FALLBACK)
        );
        assert_eq!(
            ledger
                .remembered("bot_a", " GEMINI-4-HYDROGEN ")
                .as_deref(),
            Some(MODEL_FALLBACK)
        );
        // An edited profile is a new decision, not an inherited downgrade.
        assert_eq!(ledger.remembered("bot_a", "another-model"), None);
        // Another bot is unaffected.
        assert_eq!(ledger.remembered("bot_b", "gemini-4-hydrogen"), None);
        assert!(ledger.record("bot_b", "x", MODEL_FALLBACK));
    }

    #[test]
    fn merged_rejection_keeps_the_original_variant_and_adds_the_retry_failure() {
        let rejected = ExternalError::ModelRejected {
            model: "gemini-4-hydrogen".to_string(),
            detail: "session/set_config_option: -32001; session/set_model: -32001".to_string(),
        };
        let retry = ExternalError::ProcessFailed {
            code: None,
            message: "unknown model".to_string(),
        };
        let merged = merge_model_rejection(rejected, MODEL_FALLBACK, &retry);
        assert!(
            matches!(merged, ExternalError::ModelRejected { .. }),
            "the refusal must stay the reported variant: {merged:?}"
        );
        let text = merged.to_string();
        assert!(text.contains("gemini-4-hydrogen"), "{text}");
        assert!(text.contains("session/set_model"), "{text}");
        assert!(text.contains("retry on 'auto' failed"), "{text}");
        assert!(text.contains("unknown model"), "{text}");
    }

    /// Mock ACP agent used by the model-fallback tests. Every model-selection
    /// path is refused (`model not found`), `session/close` is advertised, and
    /// `session/prompt` reports the call counters so a test can prove exactly
    /// how many sessions/closes/attempts ran. `MOCK_PROMPT_MODE=reject` makes
    /// the prompt fail too, which is the "refused twice" shape.
    const MOCK_MODEL_FALLBACK_SCRIPT: &str = r#"
import readline from "node:readline";

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const promptMode = process.env.MOCK_PROMPT_MODE ?? "ok";
let news = 0;
let closes = 0;
let prompts = 0;

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.id === undefined || !msg.method) return;

  if (msg.method === "initialize") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        protocolVersion: 1,
        agentCapabilities: { sessionCapabilities: { close: {} } }
      }
    });
  } else if (msg.method === "session/new") {
    news += 1;
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        sessionId: `sess_${news}`,
        availableModels: [{ modelId: "default-model", name: "Default" }]
      }
    });
  } else if (msg.method === "session/set_config_option") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32001, message: "model not found" }
    });
  } else if (msg.method === "session/set_model") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32001, message: "unknown model" }
    });
  } else if (msg.method === "session/close") {
    closes += 1;
    send({ jsonrpc: "2.0", id: msg.id, result: {} });
  } else if (msg.method === "session/prompt") {
    prompts += 1;
    const counts = `prompts=${prompts} news=${news} closes=${closes}`;
    if (promptMode === "reject") {
      send({
        jsonrpc: "2.0",
        id: msg.id,
        error: { code: -32001, message: `unknown model (${counts})` }
      });
      return;
    }
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: msg.params?.sessionId,
        update: {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: counts }
        }
      }
    });
    send({ jsonrpc: "2.0", id: msg.id, result: { stopReason: "end_turn" } });
  }
});
"#;

    /// Builds the mock client and the manager over a fresh temp dir. `None`
    /// when the host has no node (the ACP mocks are node scripts).
    async fn spawn_model_fallback_mock(
        test_name: &str,
        env: BTreeMap<String, String>,
        tx: &mpsc::Sender<ExternalAgentEvent>,
    ) -> Option<(ExternalAgentManager, AcpClient, InitializeInfo, PathBuf)> {
        let node_bin = kumo_provider::resolve_cli_binary("node")?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_dir = std::env::temp_dir()
            .join(format!("kumo_{test_name}_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let script_path = temp_dir.join("mock_acp_model_fallback.mjs");
        std::fs::write(&script_path, MOCK_MODEL_FALLBACK_SCRIPT).unwrap();

        let db = Db::open_in_memory().unwrap();
        let vault = Vault::open(temp_dir.join("vault.json"), Some("test-master-key")).unwrap();
        let (event_tx, _event_rx) =
            tokio::sync::broadcast::channel::<kumo_proto::EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let manager = ExternalAgentManager::new(vault, gate, &temp_dir, db.clone());

        let args = vec![script_path.to_string_lossy().to_string()];
        let client = AcpClient::spawn(
            "mock-acp-model-fallback",
            &node_bin,
            &args,
            Some(&temp_dir),
            &env,
            Some(tx.clone()),
            None,
            temp_dir.clone(),
        )
        .await
        .unwrap();
        let initialize = client.initialize().await.unwrap();
        Some((manager, client, initialize, temp_dir))
    }

    #[tokio::test]
    async fn acp_model_rejection_retries_once_on_auto_and_reports_the_fallback() {
        let (tx, mut rx) = mpsc::channel(64);
        let Some((manager, client, initialize, temp_dir)) =
            spawn_model_fallback_mock("acp_model_fallback_ok", BTreeMap::new(), &tx).await
        else {
            return; // no node on this host: the mock cannot run
        };

        let params = SessionNewParams::new(temp_dir.clone());
        let refused = client.session_new(&params).await.unwrap();
        assert_eq!(refused.session_id, "sess_1");

        let served = manager
            .run_acp_prompt_with_model_fallback(
                "bot_model_fallback",
                &client,
                &refused,
                &initialize,
                &params,
                "gemini-4-hydrogen",
                None,
                "hello",
                &tx,
            )
            .await
            .expect("a refused model must not kill the turn");

        // The retry ran on the clean replacement session, not on the refused one.
        assert_eq!(served.session_id, "sess_2");

        let mut chunks = String::new();
        let mut fallback: Option<(String, String)> = None;
        while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
            match ev {
                ExternalAgentEvent::OutputChunk { text, .. } => chunks.push_str(&text),
                ExternalAgentEvent::ModelFallback {
                    requested,
                    effective,
                } => fallback = Some((requested, effective)),
                _ => {}
            }
        }
        client.set_event_sink(None);

        // Exactly one prompt attempt, one close, two sessions: the fallback is
        // a single retry, never a loop.
        assert!(
            chunks.contains("prompts=1 news=2 closes=1"),
            "call counters: {chunks}"
        );
        let (requested, effective) = fallback.expect("the downgrade must be reported to the user");
        assert_eq!(requested, "gemini-4-hydrogen");
        assert_eq!(effective, MODEL_FALLBACK);

        client.terminate().await;
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn acp_double_rejection_surfaces_the_error_and_never_downgrades_twice() {
        let (tx, _rx) = mpsc::channel(64);
        let env = BTreeMap::from([("MOCK_PROMPT_MODE".to_string(), "reject".to_string())]);
        let Some((manager, client, initialize, temp_dir)) =
            spawn_model_fallback_mock("acp_model_fallback_reject", env, &tx).await
        else {
            return; // no node on this host: the mock cannot run
        };

        let params = SessionNewParams::new(temp_dir.clone());
        let refused = client.session_new(&params).await.unwrap();

        let err = manager
            .run_acp_prompt_with_model_fallback(
                "bot_model_fallback",
                &client,
                &refused,
                &initialize,
                &params,
                "gemini-4-hydrogen",
                None,
                "hello",
                &tx,
            )
            .await
            .expect_err("a second refusal must surface, not be swallowed");
        assert!(
            matches!(err, ExternalError::ModelRejected { .. }),
            "the refusal stays the reported variant: {err:?}"
        );
        let text = err.to_string();
        assert!(text.contains("gemini-4-hydrogen"), "{text}");
        assert!(text.contains("retry on 'auto' failed"), "{text}");
        assert!(text.contains("news=2 closes=1"), "counters: {text}");

        // Same bot, next turn in this process: the downgrade is not repeated
        // (the ledger already holds it), so no extra session or close runs.
        let second = manager
            .run_acp_prompt_with_model_fallback(
                "bot_model_fallback",
                &client,
                &refused,
                &initialize,
                &params,
                "gemini-4-hydrogen",
                None,
                "hello",
                &tx,
            )
            .await
            .expect_err("the remembered fallback is refused too: the turn errors");
        assert!(
            matches!(second, ExternalError::ProcessFailed { .. }),
            "the second turn goes straight to the remembered fallback: {second:?}"
        );
        let text = second.to_string();
        assert!(
            text.contains("news=2 closes=1"),
            "no second downgrade may run: {text}"
        );

        client.set_event_sink(None);
        client.terminate().await;
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn instant_updates_drain_once_and_append_at_tail() {
        let dir = std::env::temp_dir().join(format!("kumo-ext-instant-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(dir.join("test.db")).unwrap();
        let vault = Vault::open(dir.join("vault.json"), Some("test-master-key")).unwrap();
        let gate = ApprovalGate::new(db.clone());
        let mgr = ExternalAgentManager::new(vault, gate, &dir, db);

        mgr.note_instant_action("bot1", "<system-update type=\"instant_action\">opened calc</system-update>".into());
        mgr.note_instant_action("bot1", "<system-update type=\"instant_action\">clicked 10,20</system-update>".into());

        let first = mgr.prompt_with_instant_updates("bot1", "continue");
        assert!(first.starts_with("continue\n\n<system-update type=\"instant_action\">opened calc</system-update>"));
        assert!(first.contains("clicked 10,20"));

        // Second drain is empty — updates are delivered once.
        let second = mgr.prompt_with_instant_updates("bot1", "next");
        assert_eq!(second, "next");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
