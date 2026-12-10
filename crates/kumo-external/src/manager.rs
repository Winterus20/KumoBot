//! Unified manager for ACP CLI runners (`opencode acp`, `agy acp`) and official `copilot-sdk`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use kumo_proto::{
    AcpPreset, BotProfile, ProviderConfig, ProviderKind, ProviderModelInfo, ProviderTestResponse,
};
use tokio::sync::{mpsc, Semaphore};
use tracing::debug;

use kumo_security::{ApprovalGate, Vault};

use super::acp::{
    build_acp_command, normalize_absolute_cwd, probe_acp_model_efforts, probe_acp_models,
    AcpClient, AcpPermissionContext,
};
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
    copilot: CopilotSdkManager,
    active_acp: Arc<StdMutex<HashMap<String, (AcpClient, String)>>>,
    concurrency_limit: Arc<Semaphore>,
}

impl std::fmt::Debug for ExternalAgentManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalAgentManager")
            .field("workspace_root", &self.workspace_root)
            .finish_non_exhaustive()
    }
}

struct ActiveAcpGuard {
    kumo_bot_id: String,
    active_acp: Arc<StdMutex<HashMap<String, (AcpClient, String)>>>,
}

impl Drop for ActiveAcpGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.active_acp.lock() {
            guard.remove(&self.kumo_bot_id);
        }
    }
}

impl ExternalAgentManager {
    pub fn new(
        vault: Vault,
        approval_gate: ApprovalGate,
        workspace_root: impl Into<PathBuf>,
    ) -> Self {
        let copilot = CopilotSdkManager::new(vault.clone(), approval_gate.clone());
        Self {
            vault,
            approval_gate,
            workspace_root: normalize_absolute_cwd(&workspace_root.into()),
            copilot,
            active_acp: Arc::new(StdMutex::new(HashMap::new())),
            concurrency_limit: Arc::new(Semaphore::new(MAX_CONCURRENT_EXTERNAL_TURNS)),
        }
    }

    pub fn copilot(&self) -> &CopilotSdkManager {
        &self.copilot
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
            ProviderKind::AcpExternal => {
                let cfg = bot.provider_config.as_ref();
                let preset = cfg
                    .and_then(|c| c.acp_preset)
                    .unwrap_or(AcpPreset::OpenCode);
                let (binary, args) = build_acp_command(preset, cfg)?;

                let perm_ctx = AcpPermissionContext {
                    approval_gate: self.approval_gate.clone(),
                    bot_id: bot.id.clone(),
                    timeout: ACP_PERMISSION_TIMEOUT,
                };

                let env = self.acp_env(preset);
                let client = AcpClient::spawn(
                    format!("acp-{preset:?}"),
                    &binary,
                    &args,
                    Some(&working_dir),
                    &env,
                    Some(tx.clone()),
                    Some(perm_ctx),
                )
                .await?;

                let _init = client.initialize().await?;
                let acp_session = client.session_new(&working_dir).await?;

                if let Ok(mut guard) = self.active_acp.lock() {
                    guard.insert(
                        kumo_bot_id.to_string(),
                        (client.clone(), acp_session.session_id.clone()),
                    );
                }
                let _guard = ActiveAcpGuard {
                    kumo_bot_id: kumo_bot_id.to_string(),
                    active_acp: Arc::clone(&self.active_acp),
                };

                let effort = cfg.and_then(|c| c.acp_effort.as_deref());
                let warnings = client
                    .configure_session(&acp_session, &bot.model, effort)
                    .await;
                for message in warnings {
                    let _ = tx.send(ExternalAgentEvent::Warning { message }).await;
                }

                let effective_prompt = if bot.system_prompt.trim().is_empty() {
                    prompt.to_string()
                } else {
                    format!(
                        "[System Instructions]\n{}\n\n[User Request]\n{}",
                        bot.system_prompt.trim(),
                        prompt
                    )
                };

                let prompt_res = client
                    .prompt(&acp_session.session_id, &effective_prompt)
                    .await;
                client.terminate().await;

                match prompt_res {
                    Ok(_) => Ok(()),
                    Err(err) => {
                        debug!(error = %err, "ACP session/prompt error");
                        Err(err)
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
    pub fn cancel_turn(&self, kumo_bot_id: &str) -> bool {
        let acp_entry = self
            .active_acp
            .lock()
            .ok()
            .and_then(|g| g.get(kumo_bot_id).cloned());
        if let Some((client, acp_sid)) = acp_entry {
            tokio::spawn(async move {
                client.cancel(&acp_sid).await;
            });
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

    pub async fn list_copilot_models(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        self.copilot.list_models().await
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
    }
}
