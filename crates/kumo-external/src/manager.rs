//! Unified manager for ACP CLI runners (`opencode acp`, `agy acp`) and official `copilot-sdk`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use kumo_proto::{
    AcpPreset, BotProfile, McpServerConfig, ProviderConfig, ProviderKind, ProviderModelInfo,
    ProviderTestResponse,
};
use kumo_store::{Db, ExternalSessionRecord};
use tokio::sync::{mpsc, Mutex as AsyncMutex, Semaphore};
use tracing::{debug, warn};

use kumo_security::{ApprovalGate, Vault};

use super::acp::{
    build_acp_command, normalize_absolute_cwd, probe_acp_model_efforts, probe_acp_models,
    probe_acp_models_with_efforts, AcpClient, AcpPermissionContext, AcpSessionInfo, PromptOutcome,
    SessionNewParams,
};
use super::codex_appserver::CodexAppServerManager;
use super::copilot::CopilotSdkManager;
use super::quota_probe::{
    probe_antigravity, probe_opencode_go, probe_tokenharbor, QuotaProbeResult,
};
use super::{ExternalAgentEvent, ExternalError, ExternalResult};

const MAX_CONCURRENT_EXTERNAL_TURNS: usize = 4;
const ACP_PERMISSION_TIMEOUT: Duration = Duration::from_secs(300);

/// Coordinates all external agent runtimes (ACP stdio CLIs and GitHub Copilot SDK).
#[derive(Clone)]
pub struct ExternalAgentManager {
    vault: Vault,
    approval_gate: ApprovalGate,
    workspace_root: PathBuf,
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
    concurrency_limit: Arc<Semaphore>,
}

impl std::fmt::Debug for ExternalAgentManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalAgentManager")
            .field("workspace_root", &self.workspace_root)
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
}

impl ExternalAgentManager {
    pub fn new(
        vault: Vault,
        approval_gate: ApprovalGate,
        workspace_root: impl Into<PathBuf>,
        db: Db,
    ) -> Self {
        let copilot = CopilotSdkManager::new(vault.clone(), approval_gate.clone());
        let codex = CodexAppServerManager::new();
        Self {
            vault,
            approval_gate,
            workspace_root: normalize_absolute_cwd(&workspace_root.into()),
            db,
            mcp: None,
            copilot,
            codex,
            persistent_acp: Arc::new(StdMutex::new(HashMap::new())),
            bot_locks: Arc::new(StdMutex::new(HashMap::new())),
            concurrency_limit: Arc::new(Semaphore::new(MAX_CONCURRENT_EXTERNAL_TURNS)),
        }
    }

    /// Attach the daemon's MCP manager so enabled MCP servers are passed
    /// through to ACP agents (`mcpServers`) on every session create/load.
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

    fn cached_acp(&self, kumo_bot_id: &str) -> Option<PersistentAcp> {
        self.persistent_acp
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(kumo_bot_id)
            .cloned()
    }

    fn evict_cached_acp(&self, kumo_bot_id: &str) {
        if let Ok(mut cache) = self.persistent_acp.lock() {
            cache.remove(kumo_bot_id);
        }
    }

    /// Spawn a fresh ACP process and run the ACP handshake on it.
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
    ) -> ExternalResult<AcpClient> {
        let client = AcpClient::spawn(
            format!("acp-{preset:?}"),
            binary,
            args,
            Some(working_dir),
            env,
            Some(tx.clone()),
            Some(perm_ctx),
            self.workspace_root.clone(),
        )
        .await?;
        // Start detached: nothing may flow into a turn channel before the
        // manager explicitly attaches it right before the prompt.
        client.set_event_sink(None);
        let _init = client.initialize().await?;
        Ok(client)
    }

    /// The persisted session id for this bot when its preset+cwd still match
    /// the requested turn; a mismatch means the stored session belongs to a
    /// different setup and must not be loaded into this client.
    async fn stored_session_id(
        &self,
        kumo_bot_id: &str,
        preset: AcpPreset,
        working_dir: &Path,
    ) -> Option<String> {
        let record = self
            .db
            .get_external_session(kumo_bot_id)
            .await
            .ok()
            .flatten()?;
        if record.preset == preset_store_str(preset)
            && record.cwd == working_dir.to_string_lossy()
        {
            Some(record.session_id)
        } else {
            None
        }
    }

    /// Configure model/effort on the session, then send one prompt turn.
    async fn run_acp_prompt(
        &self,
        client: &AcpClient,
        session: &AcpSessionInfo,
        bot: &BotProfile,
        effort: Option<&str>,
        effective_prompt: &str,
        tx: &mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let warnings = client.configure_session(session, &bot.model, effort).await?;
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
        bot: &BotProfile,
        effort: Option<&str>,
        client: &AcpClient,
        session: &AcpSessionInfo,
    ) {
        let entry = PersistentAcp {
            client: client.clone(),
            session_id: session.session_id.clone(),
            info: session.clone(),
            preset,
            cwd: working_dir.to_path_buf(),
        };
        if let Ok(mut cache) = self.persistent_acp.lock() {
            cache.insert(kumo_bot_id.to_string(), entry);
        }
        let record = ExternalSessionRecord {
            bot_id: kumo_bot_id.to_string(),
            preset: preset_store_str(preset).to_string(),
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
                self.copilot
                    .run_turn(bot, kumo_bot_id, prompt, Some(&working_dir), tx)
                    .await
            }
            ProviderKind::CodexAppServer => {
                // Serialize turns per bot like the ACP arm below: the Codex
                // manager keeps per-bot active-turn records and one shared
                // child process, so two concurrent prompts on one bot must
                // queue here instead of overwriting each other's registration
                // (codex audit MAJOR-3).
                let bot_lock = self.bot_lock(kumo_bot_id);
                let _bot_guard = bot_lock.lock().await;
                self.codex
                    .run_turn(bot, kumo_bot_id, prompt, Some(&working_dir), tx)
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
                    timeout: ACP_PERMISSION_TIMEOUT,
                    workspace_root: self.workspace_root.clone(),
                };

                let env = self.acp_env(preset);
                // MCP passthrough: every enabled MCP server is handed to the
                // ACP agent to spawn itself (no per-bot provider_config
                // filtering exists). `additional_directories` stays empty:
                // the API is ready, but no turn source populates it yet.
                let mcp_servers = match &self.mcp {
                    Some(mcp) => mcp_configs_to_acp_json(&mcp.enabled_configs().await),
                    None => Vec::new(),
                };
                let params = SessionNewParams {
                    cwd: working_dir.clone(),
                    mcp_servers,
                    additional_directories: Vec::new(),
                };

                let effort = cfg.and_then(|c| c.acp_effort.as_deref());
                let effective_prompt = if bot.system_prompt.trim().is_empty() {
                    prompt.to_string()
                } else {
                    format!(
                        "[System Instructions]\n{}\n\n[User Request]\n{}",
                        bot.system_prompt.trim(),
                        prompt
                    )
                };

                // Fast path: reuse the persistent client and its live session
                // when preset and cwd are unchanged. No session_load here:
                // load replays the whole history as updates, which would
                // duplicate already-delivered chunks. A dead process fails
                // on prompt below and falls into the fresh-spawn retry.
                // (session_load is only used after a fresh spawn to resume a
                // persisted session across daemon restarts.)
                let mut spawned_fresh = false;
                let mut resolved: Option<(AcpClient, AcpSessionInfo)> = None;
                if let Some(cached) = self.cached_acp(kumo_bot_id) {
                    if cached.preset == preset && cached.cwd == working_dir {
                        resolved = Some((cached.client.clone(), cached.info.clone()));
                    } else {
                        self.evict_cached_acp(kumo_bot_id);
                        // Eviction must not leave the stale process alive
                        // behind other clones: detach and terminate it.
                        cached.client.set_event_sink(None);
                        cached.client.terminate().await;
                    }
                }
                if resolved.is_none() {
                    let client = match self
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
                        Ok(client) => client,
                        Err(err) => return Err(err),
                    };
                    spawned_fresh = true;
                    // Detach before load: session/load replays history as
                    // session/update notifications, and those must not leak
                    // into this turn's event channel (the sink is re-attached
                    // right before the prompt below).
                    client.set_event_sink(None);
                    let stored_sid = self
                        .stored_session_id(kumo_bot_id, preset, &working_dir)
                        .await;
                    match load_or_new_session(&client, &params, stored_sid.as_deref()).await {
                        Ok(info) => resolved = Some((client, info)),
                        Err(err) => {
                            client.set_event_sink(None);
                            client.terminate().await;
                            return Err(err);
                        }
                    }
                }

                let (client, session_info) = resolved.expect("session resolved above");
                // Attach this turn's sender: a reused persistent client still
                // points at the previous turn's (closed) channel.
                client.set_event_sink(Some(tx.clone()));
                match self
                    .run_acp_prompt(
                        &client,
                        &session_info,
                        bot,
                        effort,
                        &effective_prompt,
                        &tx,
                    )
                    .await
                {
                    Ok(()) => {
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
                            bot,
                            effort,
                            &client,
                            &session_info,
                        )
                        .await;
                        Ok(())
                    }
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
                        let retry_client = match self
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
                            Ok(client) => client,
                            Err(fresh_err) => {
                                client.set_event_sink(None);
                                client.terminate().await;
                                return Err(fresh_err);
                            }
                        };
                        retry_client.set_event_sink(None);
                        let stored_sid = self
                            .stored_session_id(kumo_bot_id, preset, &working_dir)
                            .await;
                        let retry_info =
                            match load_or_new_session(&retry_client, &params, stored_sid.as_deref())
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
                            .run_acp_prompt(
                                &retry_client,
                                &retry_info,
                                bot,
                                effort,
                                &effective_prompt,
                                &tx,
                            )
                            .await
                        {
                            Ok(()) => {
                                retry_client.set_event_sink(None);
                                self.persist_acp_session(
                                    kumo_bot_id,
                                    preset,
                                    &working_dir,
                                    bot,
                                    effort,
                                    &retry_client,
                                    &retry_info,
                                )
                                .await;
                                client.set_event_sink(None);
                                client.terminate().await;
                                Ok(())
                            }
                            Err(retry_err) => {
                                retry_client.set_event_sink(None);
                                client.set_event_sink(None);
                                retry_client.terminate().await;
                                client.terminate().await;
                                Err(retry_err)
                            }
                        }
                    }
                }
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

    pub async fn list_acp_models(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ExternalResult<Vec<ProviderModelInfo>> {
        let cwd = self.resolve_working_dir(cfg);
        let env = self.acp_env(preset);
        probe_acp_models(preset, cfg, &cwd, &env).await
    }

    pub async fn probe_acp_model_efforts(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        model_id: &str,
    ) -> ExternalResult<ProviderModelInfo> {
        let cwd = self.resolve_working_dir(cfg);
        let env = self.acp_env(preset);
        probe_acp_model_efforts(preset, cfg, &cwd, &env, model_id).await
    }

    /// Single-spawn probe returning the model list and, when a model is
    /// named, that model's effort entry from the same ACP client/session
    /// (`session/new` list + `set_config_option` levels), so the picker
    /// never pays two CLI spawns for one cold answer.
    pub async fn probe_acp_models_with_efforts(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
        effort_model: Option<&str>,
    ) -> ExternalResult<(Vec<ProviderModelInfo>, Option<ProviderModelInfo>)> {
        let cwd = self.resolve_working_dir(cfg);
        let env = self.acp_env(preset);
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

    pub async fn test_acp(
        &self,
        preset: AcpPreset,
        cfg: Option<&ProviderConfig>,
    ) -> ProviderTestResponse {
        let started = Instant::now();
        let cwd = self.resolve_working_dir(cfg);
        let env = self.acp_env(preset);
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

/// Convert MCP server configs to the ACP `mcpServers` JSON shape
/// (`{name, command, args, env}` with `env` as a JSON object).
fn mcp_configs_to_acp_json(configs: &[McpServerConfig]) -> Vec<serde_json::Value> {
    configs
        .iter()
        .map(|config| {
            let env = config
                .env
                .iter()
                .map(|(key, value)| (key.clone(), serde_json::Value::String(value.clone())))
                .collect::<serde_json::Map<String, serde_json::Value>>();
            serde_json::json!({
                "name": config.name,
                "command": config.command,
                "args": config.args,
                "env": env,
            })
        })
        .collect()
}

/// Load `stored_session_id` into a fresh client when given, falling back to
/// a brand-new session when there is none or the load fails (unknown id,
/// agent without load support, process restarted).
async fn load_or_new_session(
    client: &AcpClient,
    params: &SessionNewParams,
    stored_session_id: Option<&str>,
) -> ExternalResult<AcpSessionInfo> {
    if let Some(session_id) = stored_session_id {
        match client.session_load(session_id, params).await {
            Ok(info) => return Ok(info),
            Err(err) => {
                debug!(
                    error = %err,
                    session_id,
                    "ACP session_load failed; creating a new session"
                );
            }
        }
    }
    client.session_new(params).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_configs_to_acp_json_maps_fields_and_env_object() {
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
        assert_eq!(out[0]["env"]["KEY"], "value");
        assert_eq!(out[0]["env"]["OTHER"], "2");
        assert!(out[0].get("id").is_none(), "ACP shape has no KumoBot id");

        assert!(mcp_configs_to_acp_json(&[]).is_empty());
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

        let missing = prompt_stop_failure(&outcome(None))
            .expect("a missing stopReason must be flagged");
        assert!(missing.contains("stopReason"), "{missing}");
    }
}
