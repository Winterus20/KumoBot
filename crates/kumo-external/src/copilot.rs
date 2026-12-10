//! Official Rust `copilot-sdk` integration implementing KumoBot external execution,
//! permission bridging into `ApprovalGate`, live model discovery, and auth health checks.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use copilot_sdk::handler::{PermissionHandler, PermissionResult};
use copilot_sdk::session::Session;
use copilot_sdk::types::{
    CreateSessionOptions, MessageOptions, PermissionRequestData, PermissionRequestKind, RequestId,
    SessionId, SystemMessageConfig,
};
use copilot_sdk::{Client, ClientMode, ClientOptions};
use kumo_proto::{
    ApprovalKind, ApprovalStatus, BotProfile, ProviderModelInfo, ProviderTestResponse,
};
use serde_json::Value;
use tokio::sync::{mpsc, Mutex, Notify};
use tracing::{debug, warn};

use kumo_provider::{
    find_first_secret, normalize_inclusive_both, resolve_cli_binary, NormalizedUsage,
};
use kumo_security::{ApprovalGate, Vault};
use kumo_store::QuotaView;

use super::{ExternalAgentEvent, ExternalError, ExternalResult, OutputStream};

const COPILOT_TURN_TIMEOUT: Duration = Duration::from_secs(300);
const COPILOT_APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

type ActiveCopilotTurns = Arc<StdMutex<HashMap<String, (Arc<Session>, Arc<Notify>)>>>;

/// Extracts the bot model the runtime must be asked for, or `None` to leave the
/// runtime on its own default (`auto` / `default` are runtime-managed values,
/// not model ids).
fn requested_model(bot: &BotProfile) -> Option<String> {
    let model = bot.model.trim();
    if model.is_empty()
        || model.eq_ignore_ascii_case("auto")
        || model.eq_ignore_ascii_case("default")
    {
        None
    } else {
        Some(model.to_string())
    }
}

/// Detects the runtime's "model is not available to this account/session"
/// rejection. The Copilot runtime accepts a model id at `session.create` and
/// only fails once a turn runs, so this is the only signal that a configured
/// model is not entitled for the signed-in account.
fn is_model_unavailable(err: &ExternalError) -> bool {
    let text = err.to_string();
    text.contains("is not available") || text.contains("model_not_supported")
}

/// The runtime routes turns on its own when no model is pinned. That pseudo-model
/// is absent from the CAPI catalog (it has no capabilities or pricing), yet it is
/// the only selection guaranteed to resolve for every account tier, so every
/// Copilot listing leads with it.
fn with_auto_model(mut models: Vec<ProviderModelInfo>) -> Vec<ProviderModelInfo> {
    models.retain(|m| !m.id.eq_ignore_ascii_case("auto"));
    models.insert(
        0,
        ProviderModelInfo {
            id: "auto".to_string(),
            display_name: Some("Auto (Copilot routing)".to_string()),
            // Routing target varies per turn, so pricing and capability claims
            // are deliberately left unknown rather than inherited from one model.
            is_free: false,
            context_window: None,
            supported_efforts: Vec::new(),
            default_effort: None,
            ..Default::default()
        },
    );
    models
}

/// Bridges Copilot SDK tool/shell/write permission requests into KumoBot's `ApprovalGate`.
pub struct KumoCopilotPermissionHandler {
    pub approval_gate: ApprovalGate,
    pub bot_id: String,
    pub timeout: Duration,
    pub event_tx: Option<mpsc::Sender<ExternalAgentEvent>>,
    pub cancel_notify: Arc<Notify>,
}

/// Token and quota numbers parsed out of one Copilot `assistant.usage` event.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopilotUsageReport {
    /// `inputTokens` minus cache reads and writes: the uncached remainder.
    pub normalized: NormalizedUsage,
    pub used_context: Option<u64>,
    pub context_size: Option<u64>,
    pub remaining_pct: Option<f64>,
    pub used: Option<u64>,
    pub size: Option<u64>,
    pub reset_at: Option<String>,
    pub unlimited: Option<bool>,
}

/// Parses a Copilot `assistant.usage` payload.
///
/// `inputTokens` INCLUDES `cacheReadTokens` and `cacheWriteTokens`
/// (see `AssistantUsageData`), so both are subtracted before pricing. `quotaSnapshots`
/// is an undocumented-extra (`#[doc(hidden)]`) map keyed by quota type; the
/// `premium_interactions` entry is preferred, else the first entry is used so a renamed
/// key still surfaces something.
pub fn parse_copilot_assistant_usage(data: &Value) -> Option<CopilotUsageReport> {
    let read_u64 = |key: &str| data.get(key).and_then(|v| v.as_u64());
    let input = read_u64("inputTokens");
    let output = read_u64("outputTokens");
    let cache_read = read_u64("cacheReadTokens").unwrap_or(0);
    let cache_write = read_u64("cacheWriteTokens").unwrap_or(0);

    if input.is_none() && output.is_none() {
        return None;
    }

    let normalized = normalize_inclusive_both(
        input.unwrap_or(0),
        cache_read,
        cache_write,
        output.unwrap_or(0),
    );

    let mut report = CopilotUsageReport {
        normalized,
        // The prompt that was actually sent is the context in use, and the runtime
        // reports the effective prompt cap alongside it.
        used_context: input.filter(|v| *v > 0),
        context_size: read_u64("maxPromptTokens"),
        ..Default::default()
    };

    if let Some(snapshots) = data.get("quotaSnapshots").and_then(|v| v.as_object()) {
        let chosen = snapshots
            .get("premium_interactions")
            .or_else(|| snapshots.values().next());
        if let Some(snapshot) = chosen {
            report.remaining_pct = snapshot.get("remainingPercentage").and_then(|v| v.as_f64());
            report.used = snapshot.get("usedRequests").and_then(|v| v.as_u64());
            report.size = snapshot.get("entitlementRequests").and_then(|v| v.as_u64());
            report.reset_at = snapshot
                .get("resetDate")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            report.unlimited = snapshot
                .get("isUnlimitedEntitlement")
                .and_then(|v| v.as_bool());
        }
    }

    Some(report)
}

/// Maps an `account.getQuota` JSON payload onto the meter's quota axis.
///
/// Prefers the `premium_interactions` snapshot and falls back to the first one. A
/// negative/absent `entitlementRequests` means an unlimited entitlement, matching the
/// SDK docs. An error payload, an empty snapshot map, or a malformed body yields `None`
/// so the caller records no observation and the turn proceeds untouched.
pub fn parse_copilot_quota_snapshots(raw: &Value) -> Option<QuotaView> {
    let snapshots = raw.get("quotaSnapshots")?.as_object()?;
    let snapshot = snapshots
        .get("premium_interactions")
        .or_else(|| snapshots.values().next())?;

    let unlimited = snapshot
        .get("isUnlimitedEntitlement")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let size = snapshot
        .get("entitlementRequests")
        .and_then(|v| v.as_i64())
        .and_then(|v| u64::try_from(v).ok());
    let used = snapshot
        .get("usedRequests")
        .and_then(|v| v.as_i64())
        .and_then(|v| u64::try_from(v).ok());
    let remaining = snapshot
        .get("remainingPercentage")
        .and_then(|v| v.as_f64())
        .filter(|p| p.is_finite());

    Some(QuotaView {
        remaining_pct: if unlimited { None } else { remaining },
        used,
        size,
        reset_at: snapshot
            .get("resetDate")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        unlimited,
        ..Default::default()
    })
}

/// Parses a Copilot session.usage.getMetrics payload into whole AI credits.
///
/// totalNanoAiu is in nano-AI-units; one AI credit is 1e9 nano-AIU, and the
/// fractional remainder is truncated. An aiCreditsStatus of unavailable means
/// no amount was reported at all (zero is not a zero-cost claim), so the
/// payload yields None. Snake-case keys are accepted as a fallback.
pub fn parse_copilot_session_metrics(raw: &Value) -> Option<u64> {
    let status = raw
        .get("aiCreditsStatus")
        .or_else(|| raw.get("ai_credits_status"))
        .and_then(|v| v.as_str());
    if status.is_some_and(|s| s.eq_ignore_ascii_case("unavailable")) {
        return None;
    }
    let total_nano_aiu = raw
        .get("totalNanoAiu")
        .or_else(|| raw.get("total_nano_aiu"))
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0)?;
    Some((total_nano_aiu / 1_000_000_000.0) as u64)
}

/// Best-effort session credit tally via the experimental
/// session.rpc().usage().get_metrics() call.
///
/// Returns the whole AI credits plus the verbatim metrics JSON. Any failure
/// (experimental API unavailable, timeout, unparseable payload) is logged at
/// debug level and yields None - a quota probe must never fail a turn.
pub(crate) async fn session_usage_metrics(session: &Session) -> Option<(u64, String)> {
    let result =
        tokio::time::timeout(Duration::from_secs(5), session.rpc().usage().get_metrics()).await;
    match result {
        Ok(Ok(metrics)) => {
            let raw = serde_json::to_value(&metrics).ok()?;
            let credits = parse_copilot_session_metrics(&raw)?;
            Some((credits, raw.to_string()))
        }
        Ok(Err(err)) => {
            debug!(error = %err, "Copilot session usage metrics probe failed (experimental API)");
            None
        }
        Err(_) => {
            debug!("Copilot session usage metrics probe timed out (experimental API)");
            None
        }
    }
}

/// Maps Copilot PermissionRequestKind to KumoBot ApprovalKind.
pub fn map_copilot_permission_kind(kind: Option<&PermissionRequestKind>) -> ApprovalKind {
    match kind {
        Some(PermissionRequestKind::Shell) => ApprovalKind::ShellExec,
        Some(PermissionRequestKind::Write) => ApprovalKind::FsWrite,
        _ => ApprovalKind::Custom,
    }
}

/// Summarizes a Copilot `PermissionRequestData` for display in KumoBot's Approval Center.
pub fn summarize_copilot_permission(data: &PermissionRequestData) -> String {
    let kind_label = match data.kind {
        Some(PermissionRequestKind::Shell) => "shell",
        Some(PermissionRequestKind::Write) => "write",
        Some(PermissionRequestKind::Read) => "read",
        Some(PermissionRequestKind::Url) => "url",
        Some(PermissionRequestKind::Mcp) => "mcp",
        Some(PermissionRequestKind::CustomTool) => "custom_tool",
        Some(PermissionRequestKind::Memory) => "memory",
        Some(PermissionRequestKind::Hook) => "hook",
        Some(PermissionRequestKind::ExtensionLaunch) => "extension_launch",
        _ => "action",
    };

    let inner = data.extra.get("permissionRequest").unwrap_or(&data.extra);

    let detail = inner
        .get("fullCommandText")
        .or_else(|| inner.get("command"))
        .or_else(|| inner.get("fileName"))
        .or_else(|| inner.get("path"))
        .or_else(|| inner.get("url"))
        .or_else(|| inner.get("toolName"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match detail {
        Some(d) => format!("Copilot {kind_label}: {d}"),
        None => format!("Copilot {kind_label} permission request"),
    }
}

#[async_trait]
impl PermissionHandler for KumoCopilotPermissionHandler {
    async fn handle(
        &self,
        _session_id: SessionId,
        _request_id: RequestId,
        data: PermissionRequestData,
    ) -> PermissionResult {
        let approval_kind = map_copilot_permission_kind(data.kind.as_ref());
        let summary = summarize_copilot_permission(&data);
        let payload = serde_json::Value::from(&data);

        if let Some(tx) = &self.event_tx {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalNeeded {
                    summary: summary.clone(),
                    payload: payload.clone(),
                })
                .await;
        }

        let timeout = if self.timeout.is_zero() {
            COPILOT_APPROVAL_TIMEOUT
        } else {
            self.timeout
        };

        let status = self
            .approval_gate
            .request_and_wait(
                Some(self.bot_id.clone()),
                approval_kind,
                summary,
                payload,
                timeout,
                Some(&self.cancel_notify),
            )
            .await
            .unwrap_or(ApprovalStatus::Denied);

        if status == ApprovalStatus::Approved {
            PermissionResult::approve_once()
        } else {
            PermissionResult::reject(Some(
                "Denied or expired in KumoBot Approval Center".to_string(),
            ))
        }
    }
}

/// Lazy-initialized manager for the official Rust `copilot-sdk` runtime.
#[derive(Clone)]
pub struct CopilotSdkManager {
    vault: Vault,
    approval_gate: ApprovalGate,
    client: Arc<Mutex<Option<Arc<Client>>>>,
    active_turns: ActiveCopilotTurns,
}

impl std::fmt::Debug for CopilotSdkManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopilotSdkManager").finish_non_exhaustive()
    }
}

struct ActiveCopilotGuard {
    bot_id: String,
    active_turns: ActiveCopilotTurns,
}

impl Drop for ActiveCopilotGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.active_turns.lock() {
            guard.remove(&self.bot_id);
        }
    }
}

impl CopilotSdkManager {
    pub fn new(vault: Vault, approval_gate: ApprovalGate) -> Self {
        Self {
            vault,
            approval_gate,
            client: Arc::new(Mutex::new(None)),
            active_turns: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    async fn ensure_client(&self) -> ExternalResult<Arc<Client>> {
        let mut guard = self.client.lock().await;
        if let Some(existing) = guard.as_ref() {
            return Ok(Arc::clone(existing));
        }

        let token = find_first_secret(&self.vault, &["github_copilot_token", "github_token"])
            .ok()
            .flatten();

        let mut opts = ClientOptions::new(ClientMode::CodingAgent);
        if let Some(tok) = token {
            opts = opts.with_github(|g| g.with_token(tok));
        } else {
            // No Vault token: fall back to the signed-in user, matching the
            // SDK default (stored copilot CLI credentials, then env tokens
            // COPILOT_GITHUB_TOKEN / GH_TOKEN / GITHUB_TOKEN, then gh auth).
            opts = opts.with_github(|g| g.with_use_logged_in_user(true));
        }

        let started = Client::start(opts)
            .await
            .map_err(|e| ExternalError::ProcessFailed {
                code: None,
                message: format!("failed to start Copilot SDK runtime: {e}"),
            })?;
        let arc = Arc::new(started);
        *guard = Some(Arc::clone(&arc));
        Ok(arc)
    }

    pub async fn run_turn(
        &self,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        tx: mpsc::Sender<ExternalAgentEvent>,
    ) -> ExternalResult<()> {
        let client = self.ensure_client().await?;
        let requested_model = requested_model(bot);
        // Shared across attempts: a retry is only safe while the first attempt has
        // not pushed anything to the caller yet, otherwise output would duplicate.
        let produced = Arc::new(AtomicBool::new(false));

        let first = self
            .run_sdk_turn(
                &client,
                bot,
                kumo_bot_id,
                prompt,
                working_dir,
                tx.clone(),
                requested_model.clone(),
                Arc::clone(&produced),
            )
            .await;

        match first {
            Err(err)
                if requested_model.is_some()
                    && !produced.load(Ordering::SeqCst)
                    && is_model_unavailable(&err) =>
            {
                warn!(
                    model = %requested_model.as_deref().unwrap_or_default(),
                    error = %err,
                    "Copilot runtime rejected the configured model; retrying on the runtime default"
                );
                self.run_sdk_turn(
                    &client,
                    bot,
                    kumo_bot_id,
                    prompt,
                    working_dir,
                    tx,
                    None,
                    produced,
                )
                .await
            }
            other => other,
        }
    }
    #[allow(clippy::too_many_arguments)]
    async fn run_sdk_turn(
        &self,
        client: &Arc<Client>,
        bot: &BotProfile,
        kumo_bot_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        tx: mpsc::Sender<ExternalAgentEvent>,
        model: Option<String>,
        produced: Arc<AtomicBool>,
    ) -> ExternalResult<()> {
        let cancel_notify = Arc::new(Notify::new());

        let perm_handler = Arc::new(KumoCopilotPermissionHandler {
            approval_gate: self.approval_gate.clone(),
            bot_id: bot.id.clone(),
            timeout: COPILOT_APPROVAL_TIMEOUT,
            event_tx: Some(tx.clone()),
            cancel_notify: Arc::clone(&cancel_notify),
        });

        let mut cfg = CreateSessionOptions::default()
            .with_permissions(|group| group.with_on_request(perm_handler));
        cfg.events.streaming = Some(true);

        let model_trimmed = model.as_deref().map(str::trim).unwrap_or("");
        if !model_trimmed.is_empty() {
            cfg = cfg.with_model(model_trimmed.to_string());
        }

        if !bot.system_prompt.trim().is_empty() {
            cfg = cfg.with_system_message(
                SystemMessageConfig::new()
                    .with_mode("append")
                    .with_content(bot.system_prompt.clone()),
            );
        }

        if let Some(dir) = working_dir {
            cfg = cfg.with_working_directory(dir.to_path_buf());
        }

        if let Some(effort) = bot
            .provider_config
            .as_ref()
            .and_then(|c| c.acp_effort.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        {
            let effort_str = effort.to_string();
            cfg = cfg.with_inference(move |inf| inf.with_reasoning_effort(effort_str));
        }

        let session = Arc::new(client.create_session(cfg).await.map_err(|e| {
            ExternalError::ProcessFailed {
                code: None,
                message: format!("Copilot create_session failed: {e}"),
            }
        })?);

        if let Ok(mut guard) = self.active_turns.lock() {
            guard.insert(
                kumo_bot_id.to_string(),
                (Arc::clone(&session), Arc::clone(&cancel_notify)),
            );
        }
        let _active_guard = ActiveCopilotGuard {
            bot_id: kumo_bot_id.to_string(),
            active_turns: Arc::clone(&self.active_turns),
        };

        let emitted_delta = Arc::new(AtomicBool::new(false));
        let emitted_delta_task = Arc::clone(&emitted_delta);
        let produced_task = Arc::clone(&produced);
        let mut events = session.subscribe();
        let ev_tx = tx.clone();
        let forward_task = tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                match event.event_type.as_str() {
                    "assistant.message_delta" => {
                        if let Some(delta) = event.data.get("deltaContent").and_then(|v| v.as_str())
                        {
                            if !delta.is_empty() {
                                emitted_delta_task.store(true, Ordering::SeqCst);
                                produced_task.store(true, Ordering::SeqCst);
                                if ev_tx
                                    .send(ExternalAgentEvent::OutputChunk {
                                        stream: OutputStream::Stdout,
                                        text: delta.to_string(),
                                    })
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        }
                    }
                    "assistant.reasoning_delta" => {
                        if let Some(delta) = event.data.get("deltaContent").and_then(|v| v.as_str())
                        {
                            let s = delta.trim();
                            if !s.is_empty() {
                                produced_task.store(true, Ordering::SeqCst);
                                let _ = ev_tx
                                    .send(ExternalAgentEvent::ToolActivity {
                                        name: "thought".to_string(),
                                        summary: s.chars().take(200).collect(),
                                    })
                                    .await;
                            }
                        }
                    }
                    "tool.execution_start" => {
                        let name = event
                            .data
                            .get("toolName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        produced_task.store(true, Ordering::SeqCst);
                        let _ = ev_tx
                            .send(ExternalAgentEvent::ToolActivity {
                                name: name.clone(),
                                summary: format!("Running {name}"),
                            })
                            .await;
                    }
                    "tool.execution_complete" => {
                        let name = event
                            .data
                            .get("toolName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        let ok = event
                            .data
                            .get("success")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true);
                        let _ = ev_tx
                            .send(ExternalAgentEvent::ToolActivity {
                                name: name.clone(),
                                summary: if ok {
                                    format!("Completed {name}")
                                } else {
                                    format!("Failed {name}")
                                },
                            })
                            .await;
                    }
                    "session.error" => {
                        let msg = event
                            .data
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Copilot session error")
                            .to_string();
                        // Not an output mark: `Failed` only carries an error, and the same
                        // failure also surfaces from `send_and_wait`, so a retry stays safe.
                        let _ = ev_tx.send(ExternalAgentEvent::Failed { error: msg }).await;
                    }
                    "assistant.message" => {
                        // The runtime attributes each response to the concrete model
                        // it routed to, which is the only way to see through `auto`.
                        if let Some(model) = event.data.get("model").and_then(|v| v.as_str()) {
                            if !model.is_empty() {
                                let _ = ev_tx
                                    .send(ExternalAgentEvent::ModelResolved {
                                        model: model.to_string(),
                                    })
                                    .await;
                            }
                        }
                    }
                    "assistant.usage" => {
                        // Per-call token counts plus a subscription quota snapshot. These
                        // are the runtime's own numbers: we forward them untouched and never
                        // price them ourselves, because Copilot bills in requests/credits.
                        if let Some(report) = parse_copilot_assistant_usage(&event.data) {
                            let _ = ev_tx
                                .send(ExternalAgentEvent::Usage {
                                    normalized: Some(report.normalized),
                                    used_context: report.used_context,
                                    context_size: report.context_size,
                                    cost: None,
                                    currency: None,
                                    remaining_pct: report.remaining_pct,
                                    reset_at: report.reset_at,
                                    unlimited: report.unlimited,
                                    source: "copilot".to_string(),
                                })
                                .await;
                        }
                    }
                    _ => {}
                }
            }
        });

        let send_res = session
            .send_and_wait(MessageOptions::new(prompt).with_wait_timeout(COPILOT_TURN_TIMEOUT))
            .await;

        // Best-effort session credit tally while the session is still active
        // (before disconnect and before the active-session guard is dropped).
        // The Usage variant has no used/size/raw_json fields, so the credit
        // amount rides the existing cost plus currency channel (currency
        // credits, the same non-USD channel ACP uses); the raw metrics
        // payload stays inside the helper result. Failures are logged inside
        // the helper and never fail the turn.
        if let Some((credits, _raw_json)) = session_usage_metrics(&session).await {
            debug!(credits, "Copilot session usage metrics");
            let _ = tx
                .send(ExternalAgentEvent::Usage {
                    normalized: None,
                    used_context: None,
                    context_size: None,
                    cost: Some(credits as f64),
                    currency: Some("credits".to_string()),
                    remaining_pct: None,
                    reset_at: None,
                    unlimited: None,
                    source: "copilot".to_string(),
                })
                .await;
        }

        // Give the subscriber a brief beat to drain trailing deltas before aborting.
        tokio::time::sleep(Duration::from_millis(50)).await;
        forward_task.abort();
        if let Err(err) = session.disconnect().await {
            debug!(error = %err, "Copilot session disconnect warning");
        }

        match send_res {
            Ok(Some(final_ev)) => {
                if !emitted_delta.load(Ordering::SeqCst) {
                    if let Some(content) = final_ev.data.get("content").and_then(|v| v.as_str()) {
                        if !content.is_empty() {
                            produced.store(true, Ordering::SeqCst);
                            let _ = tx
                                .send(ExternalAgentEvent::OutputChunk {
                                    stream: OutputStream::Stdout,
                                    text: content.to_string(),
                                })
                                .await;
                        }
                    }
                }
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(err) => Err(ExternalError::ProcessFailed {
                code: None,
                message: format!("Copilot turn failed: {err}"),
            }),
        }
    }

    pub fn cancel_turn(&self, bot_id: &str) -> bool {
        let entry = self
            .active_turns
            .lock()
            .ok()
            .and_then(|g| g.get(bot_id).cloned());
        if let Some((session, cancel_notify)) = entry {
            cancel_notify.notify_waiters();
            tokio::spawn(async move {
                if let Err(err) = session.abort().await {
                    warn!(error = %err, "Copilot session.abort failed");
                }
            });
            true
        } else {
            false
        }
    }

    async fn resolve_copilot_token(&self) -> Option<String> {
        if let Ok(Some(tok)) =
            find_first_secret(&self.vault, &["github_copilot_token", "github_token"])
        {
            let trimmed = tok.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }

        for env_key in ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"] {
            if let Ok(val) = std::env::var(env_key) {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }

        let gh_bin = resolve_cli_binary("gh")?;
        let output = tokio::process::Command::new(gh_bin)
            .args(["auth", "token"])
            .output()
            .await
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if token.is_empty() {
            None
        } else {
            Some(token)
        }
    }

    pub async fn list_models(&self) -> ExternalResult<Vec<ProviderModelInfo>> {
        let sdk_result = match self.ensure_client().await {
            Ok(client) => client
                .list_models()
                .await
                .map_err(|e| ExternalError::ProcessFailed {
                    code: None,
                    message: format!("Copilot list_models failed: {e}"),
                }),
            Err(err) => Err(err),
        };

        if let Ok(models) = &sdk_result {
            if !models.is_empty() {
                return Ok(with_auto_model(
                    models
                        .iter()
                        .map(|m| {
                            let is_free = m
                                .billing
                                .as_ref()
                                .and_then(|b| b.multiplier)
                                .map(|x| x == 0.0)
                                .unwrap_or(false);
                            let context_window = m
                                .capabilities
                                .limits
                                .as_ref()
                                .and_then(|l| l.max_context_window_tokens)
                                .and_then(|v| u64::try_from(v).ok());
                            let supports = m.capabilities.supports.as_ref();
                            let supports_reasoning = supports
                                .and_then(|s| s.reasoning_effort)
                                .unwrap_or(false)
                                || supports.and_then(|s| s.thinking).unwrap_or(false)
                                || m.supported_reasoning_efforts
                                    .as_ref()
                                    .map(|v| !v.is_empty())
                                    .unwrap_or(false);
                            ProviderModelInfo {
                                id: m.id.clone(),
                                display_name: if m.name.trim().is_empty() {
                                    None
                                } else {
                                    Some(m.name.clone())
                                },
                                is_free,
                                context_window,
                                supported_efforts: m
                                    .supported_reasoning_efforts
                                    .clone()
                                    .unwrap_or_default(),
                                default_effort: m.default_reasoning_effort.clone(),
                                price_input_micro_per_mtok: None,
                                price_output_micro_per_mtok: None,
                                supports_vision: supports.and_then(|s| s.vision),
                                supports_tools: supports.and_then(|s| s.tool_calls),
                                supports_reasoning,
                            }
                        })
                        .collect(),
                ));
            }
        }

        if let Some(tok) = self.resolve_copilot_token().await {
            match fetch_copilot_capi_models(&tok).await {
                Ok(capi_models) if !capi_models.is_empty() => {
                    return Ok(with_auto_model(capi_models));
                }
                Ok(_) => {}
                Err(err) => {
                    warn!(error = %err, "Copilot CAPI /models fallback failed");
                    if sdk_result.is_err() {
                        return Err(err);
                    }
                }
            }
        }

        match sdk_result {
            Ok(_) => Ok(Vec::new()),
            Err(err) => Err(err),
        }
    }

    /// Reads the subscription quota snapshot from the Copilot runtime.
    ///
    /// `client.account().get_quota()` is marked **Experimental** in the SDK, so any
    /// failure is logged and reported as "no observation" - a quota probe must never
    /// fail a turn.
    pub async fn quota_snapshot(&self) -> Option<QuotaView> {
        let client = match self.ensure_client().await {
            Ok(c) => c,
            Err(err) => {
                debug!(error = %err, "Copilot quota probe skipped: runtime unavailable");
                return None;
            }
        };
        match client.rpc().account().get_quota().await {
            Ok(result) => match serde_json::to_value(&result) {
                Ok(raw) => parse_copilot_quota_snapshots(&raw),
                Err(err) => {
                    warn!(error = %err, "Copilot quota payload could not be decoded");
                    None
                }
            },
            Err(err) => {
                warn!(error = %err, "Copilot quota probe failed (experimental API)");
                None
            }
        }
    }

    pub async fn test_connection(&self) -> ProviderTestResponse {
        let started = Instant::now();
        let client = match self.ensure_client().await {
            Ok(c) => c,
            Err(e) => {
                return ProviderTestResponse {
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    models_count: None,
                    detail: None,
                    error: Some(e.to_string()),
                };
            }
        };

        let auth = client.get_auth_status().await;
        let models = self.list_models().await;
        let latency_ms = started.elapsed().as_millis() as u64;

        match auth {
            Ok(status) => {
                let models_count = models.as_ref().ok().map(|m| m.len() as u32);
                let detail = format!(
                    "authenticated={} type={} login={}",
                    status.is_authenticated,
                    status.auth_type.as_deref().unwrap_or("none"),
                    status.login.as_deref().unwrap_or("unknown"),
                );
                let error = if status.is_authenticated {
                    None
                } else {
                    status
                        .status_message
                        .or_else(|| Some("Copilot SDK is not authenticated: use Sign in with GitHub on the Providers page, install/sign in to the GitHub CLI (gh auth login), or store github_copilot_token in the Vault".to_string()))
                };
                ProviderTestResponse {
                    ok: status.is_authenticated,
                    latency_ms,
                    models_count,
                    detail: Some(detail),
                    error,
                }
            }
            Err(e) => ProviderTestResponse {
                ok: false,
                latency_ms,
                models_count: None,
                detail: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn shutdown(&self) {
        let existing = {
            let mut guard = self.client.lock().await;
            guard.take()
        };
        if let Some(client) = existing {
            if let Err(err) = client.stop().await {
                warn!(?err, "Copilot SDK client stop error");
            }
        }
    }
}

const COPILOT_CAPI_MODELS_URL: &str = "https://api.githubcopilot.com/models";

pub(crate) fn parse_copilot_capi_models(body: &Value) -> Vec<ProviderModelInfo> {
    let items = body
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| body.as_array())
        .cloned()
        .unwrap_or_default();

    let mut seen = HashSet::new();
    let mut models = Vec::new();

    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if id.starts_with("copilot-search-") || id.ends_with("-utility") {
            continue;
        }
        if let Some(kind) = item.pointer("/capabilities/type").and_then(|v| v.as_str()) {
            if !kind.eq_ignore_ascii_case("chat") {
                continue;
            }
        }
        if let Some(policy_state) = item.pointer("/policy/state").and_then(|v| v.as_str()) {
            if policy_state.eq_ignore_ascii_case("disabled") {
                continue;
            }
        }
        if !seen.insert(id.to_string()) {
            continue;
        }

        let display_name = item
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let context_window = item
            .pointer("/capabilities/limits/max_context_window_tokens")
            .and_then(|v| v.as_u64());
        let is_free = item
            .pointer("/billing/multiplier")
            .and_then(|v| v.as_f64())
            .map(|m| m == 0.0)
            .unwrap_or(false);

        let mut supported_efforts = Vec::new();
        if let Some(arr) = item
            .pointer("/capabilities/supports/reasoning_effort")
            .and_then(|v| v.as_array())
        {
            for val in arr {
                let Some(raw) = val.as_str() else {
                    continue;
                };
                let normalized = raw.trim().to_ascii_lowercase();
                if !normalized.is_empty() && !supported_efforts.contains(&normalized) {
                    supported_efforts.push(normalized);
                }
            }
        }

        let default_effort = item
            .pointer("/capabilities/supports/default_reasoning_effort")
            .or_else(|| item.get("default_reasoning_effort"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let supports_vision = item
            .pointer("/capabilities/supports/vision")
            .and_then(|v| v.as_bool());
        let supports_tools = item
            .pointer("/capabilities/supports/toolCalls")
            .or_else(|| item.pointer("/capabilities/supports/tool_calls"))
            .and_then(|v| v.as_bool());
        let supports_reasoning = !supported_efforts.is_empty() || default_effort.is_some();

        models.push(ProviderModelInfo {
            id: id.to_string(),
            display_name,
            is_free,
            context_window,
            supported_efforts,
            default_effort,
            price_input_micro_per_mtok: None,
            price_output_micro_per_mtok: None,
            supports_vision,
            supports_tools,
            supports_reasoning,
        });
    }

    models
}

async fn fetch_copilot_capi_models(token: &str) -> ExternalResult<Vec<ProviderModelInfo>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("Copilot CAPI client init failed: {e}"),
        })?;

    let resp = client
        .get(COPILOT_CAPI_MODELS_URL)
        .bearer_auth(token.trim())
        .header("Copilot-Integration-Id", "copilot-developer-cli")
        .header("Accept", "application/json")
        .header("User-Agent", "KumoBot/0.1")
        .send()
        .await
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("Copilot CAPI /models request failed: {e}"),
        })?;

    let status = resp.status();
    if !status.is_success() {
        let body_text = resp.text().await.unwrap_or_default();
        return Err(ExternalError::ProcessFailed {
            code: Some(i32::from(status.as_u16())),
            message: format!(
                "Copilot CAPI /models HTTP {}: {}",
                status.as_u16(),
                body_text
            ),
        });
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("Copilot CAPI /models invalid JSON: {e}"),
        })?;

    Ok(parse_copilot_capi_models(&body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use copilot_sdk::PermissionDecision;
    use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
    use serde_json::json;
    use tokio::sync::broadcast;

    use kumo_store::Db;

    #[test]
    fn maps_copilot_permission_kinds_and_summarizes() {
        assert_eq!(
            map_copilot_permission_kind(Some(&PermissionRequestKind::Shell)),
            ApprovalKind::ShellExec
        );
        assert_eq!(
            map_copilot_permission_kind(Some(&PermissionRequestKind::Write)),
            ApprovalKind::FsWrite
        );
        assert_eq!(
            map_copilot_permission_kind(Some(&PermissionRequestKind::Read)),
            ApprovalKind::Custom
        );

        let req = PermissionRequestData {
            kind: Some(PermissionRequestKind::Shell),
            tool_call_id: Some("tc_1".into()),
            managed_approval_required: None,
            managed_settings_enabled: false,
            extra: json!({ "fullCommandText": "cargo test --workspace" }),
        };
        let summary = summarize_copilot_permission(&req);
        assert!(summary.contains("shell"));
        assert!(summary.contains("cargo test --workspace"));
    }

    #[tokio::test]
    async fn copilot_permission_handler_bridges_approve_and_deny_via_approval_gate() {
        let db = Db::open_in_memory().unwrap();
        let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(32);
        let gate = ApprovalGate::with_broadcaster(db, event_tx);

        let gate_for_decider = gate.clone();
        let decider = tokio::spawn(async move {
            let mut count = 0;
            while let Ok(env) = event_rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    count += 1;
                    let decision = if count == 1 {
                        ApprovalDecision::Approve
                    } else {
                        ApprovalDecision::Deny
                    };
                    gate_for_decider
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision,
                                decided_by: "reviewer".into(),
                                reason: None,
                            },
                        )
                        .await
                        .unwrap();
                    if count == 2 {
                        break;
                    }
                }
            }
        });

        let handler = KumoCopilotPermissionHandler {
            approval_gate: gate,
            bot_id: "bot_cp".into(),
            timeout: Duration::from_secs(10),
            event_tx: None,
            cancel_notify: Arc::new(Notify::new()),
        };

        let req = PermissionRequestData {
            kind: Some(PermissionRequestKind::Shell),
            tool_call_id: None,
            managed_approval_required: None,
            managed_settings_enabled: false,
            extra: json!({ "command": "ls" }),
        };

        let res1 = handler
            .handle("cp_sess".into(), RequestId::from("req_1"), req.clone())
            .await;
        assert!(matches!(
            res1,
            PermissionResult::Decision {
                decision: PermissionDecision::ApproveOnce(_),
                ..
            }
        ));

        let res2 = handler
            .handle("cp_sess".into(), RequestId::from("req_2"), req)
            .await;
        assert!(matches!(
            res2,
            PermissionResult::Decision {
                decision: PermissionDecision::Reject(_),
                ..
            }
        ));

        let _ = decider.await;
    }

    #[test]
    fn parse_copilot_capi_models_filters_chat_enabled_and_extracts_efforts() {
        let payload = json!({
            "data": [
                {
                    "id": "claude-opus-5.5",
                    "name": "Claude Opus 5.5",
                    "policy": { "state": "disabled" },
                    "capabilities": {
                        "type": "chat",
                        "limits": { "max_context_window_tokens": 200000 },
                        "supports": { "reasoning_effort": ["low", "medium", "high", "xhigh", "max"] }
                    }
                },
                {
                    "id": "gpt-5.6-luna",
                    "name": "GPT-5.6 Luna",
                    "policy": { "state": "enabled" },
                    "billing": { "multiplier": 0.0 },
                    "capabilities": {
                        "type": "chat",
                        "limits": { "max_context_window_tokens": 328000 },
                        "supports": {
                            "reasoning_effort": ["none", "low", "medium", "high", "xhigh", "max"],
                            "default_reasoning_effort": "medium"
                        }
                    }
                },
                {
                    "id": "gpt-5.6-luna-utility",
                    "name": "Utility",
                    "capabilities": { "type": "chat" }
                },
                {
                    "id": "copilot-search-a",
                    "name": "Search A",
                    "capabilities": { "type": "chat" }
                },
                {
                    "id": "text-embedding-3-small",
                    "name": "Embedding",
                    "capabilities": { "type": "embeddings" }
                },
                {
                    "id": "gpt-6-luna-decisions",
                    "name": "Decisions",
                    "capabilities": { "type": "decisions" }
                },
                {
                    "id": "gpt-4.1",
                    "name": "GPT-4.1",
                    "policy": { "state": "enabled" },
                    "capabilities": {
                        "type": "chat",
                        "limits": { "max_context_window_tokens": 128000 },
                        "supports": {}
                    }
                }
            ]
        });

        let parsed = parse_copilot_capi_models(&payload);
        assert_eq!(parsed.len(), 2);

        assert_eq!(parsed[0].id, "gpt-5.6-luna");
        assert_eq!(parsed[0].display_name.as_deref(), Some("GPT-5.6 Luna"));
        assert!(parsed[0].is_free);
        assert_eq!(parsed[0].context_window, Some(328_000));
        assert_eq!(
            parsed[0].supported_efforts,
            vec!["none", "low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(parsed[0].default_effort.as_deref(), Some("medium"));

        assert_eq!(parsed[1].id, "gpt-4.1");
        assert!(!parsed[1].is_free);
        assert_eq!(parsed[1].context_window, Some(128_000));
        assert!(parsed[1].supported_efforts.is_empty());
        assert_eq!(parsed[1].default_effort, None);
    }

    #[test]
    fn parse_copilot_assistant_usage_normalizes_tokens_and_quota() {
        // Fixture mirrors a real `assistant.usage` payload: inputTokens INCLUDES both
        // cache-read and cache-write tokens.
        let payload = json!({
            "inputTokens": 12000,
            "outputTokens": 340,
            "cacheReadTokens": 9000,
            "cacheWriteTokens": 500,
            "maxPromptTokens": 200000,
            "quotaSnapshots": {
                "premium_interactions": {
                    "entitlementRequests": 100000,
                    "usedRequests": 37500,
                    "remainingPercentage": 62.5,
                    "resetDate": "2027-01-01T00:00:00Z",
                    "isUnlimitedEntitlement": false
                }
            }
        });

        let report = parse_copilot_assistant_usage(&payload).expect("usage report");
        assert_eq!(report.normalized.uncached_input, 2_500);
        assert_eq!(report.normalized.cache_read, 9_000);
        assert_eq!(report.normalized.cache_write, 500);
        assert_eq!(report.normalized.output, 340);
        // Uncached + reads + writes must reconstruct the provider's inputTokens exactly.
        assert_eq!(report.normalized.total_input(), 12_000);

        assert_eq!(report.used_context, Some(12_000));
        assert_eq!(report.context_size, Some(200_000));
        assert_eq!(report.remaining_pct, Some(62.5));
        assert_eq!(report.used, Some(37_500));
        assert_eq!(report.size, Some(100_000));
        assert_eq!(report.reset_at.as_deref(), Some("2027-01-01T00:00:00Z"));
        assert_eq!(report.unlimited, Some(false));

        // A payload without token counts is not a usage event at all.
        assert!(parse_copilot_assistant_usage(&json!({ "model": "gpt-5.6-luna" })).is_none());

        // Missing cache fields still work (they are optional in the wire record).
        let simple = json!({ "inputTokens": 100, "outputTokens": 10 });
        let report = parse_copilot_assistant_usage(&simple).unwrap();
        assert_eq!(report.normalized.uncached_input, 100);
        assert_eq!(report.normalized.cache_read, 0);
        assert_eq!(report.remaining_pct, None);
    }

    #[test]
    fn parse_copilot_assistant_usage_falls_back_to_the_first_quota_snapshot() {
        let payload = json!({
            "inputTokens": 10,
            "outputTokens": 2,
            "quotaSnapshots": {
                "chat": {
                    "entitlementRequests": -1,
                    "usedRequests": 7,
                    "remainingPercentage": 99.0,
                    "isUnlimitedEntitlement": true
                }
            }
        });
        let report = parse_copilot_assistant_usage(&payload).unwrap();
        assert_eq!(report.used, Some(7));
        assert_eq!(report.size, None);
        assert_eq!(report.unlimited, Some(true));
    }

    #[test]
    fn parse_copilot_quota_snapshots_prefers_premium_interactions() {
        let raw = json!({
            "quotaSnapshots": {
                "chat": {
                    "entitlementRequests": 1000,
                    "usedRequests": 10,
                    "remainingPercentage": 99.0,
                    "isUnlimitedEntitlement": false
                },
                "premium_interactions": {
                    "entitlementRequests": 300,
                    "usedRequests": 150,
                    "remainingPercentage": 50.0,
                    "resetDate": "2027-02-01T00:00:00Z",
                    "isUnlimitedEntitlement": false
                }
            }
        });
        let view = parse_copilot_quota_snapshots(&raw).expect("quota view");
        assert_eq!(view.remaining_pct, Some(50.0));
        assert_eq!(view.used, Some(150));
        assert_eq!(view.size, Some(300));
        assert_eq!(view.reset_at.as_deref(), Some("2027-02-01T00:00:00Z"));
        assert!(!view.unlimited);

        // Unlimited entitlements carry no meaningful percentage.
        let unlimited = json!({
            "quotaSnapshots": {
                "premium_interactions": {
                    "entitlementRequests": -1,
                    "usedRequests": 4,
                    "remainingPercentage": 100.0,
                    "isUnlimitedEntitlement": true
                }
            }
        });
        let view = parse_copilot_quota_snapshots(&unlimited).unwrap();
        assert!(view.unlimited);
        assert_eq!(view.remaining_pct, None);
        assert_eq!(view.size, None);
        assert_eq!(view.used, Some(4));

        // A quota error / malformed body yields no observation instead of failing a turn.
        assert!(parse_copilot_quota_snapshots(&json!({ "error": { "code": -32601 } })).is_none());
        assert!(parse_copilot_quota_snapshots(&json!({ "quotaSnapshots": {} })).is_none());
    }

    #[test]
    fn quota_error_never_fails_the_turn() {
        // The probe is best-effort: a malformed quota payload maps to `None` rather than an
        // error, so `execute_external_turn` proceeds and simply records no observation.
        assert!(parse_copilot_quota_snapshots(&json!([
            { "jsonrpc": "2.0", "id": 1, "error": { "code": -32601, "message": "Method not found" } }
        ]))
        .is_none());
        assert!(parse_copilot_quota_snapshots(&json!(null)).is_none());
    }

    #[test]
    fn sdk_quota_result_serializes_into_the_shape_we_parse() {
        // `quota_snapshot()` round-trips the typed SDK result through `serde_json` before
        // parsing it, so the wire key names must match our reader exactly.
        use std::collections::HashMap;

        let mut snapshots = HashMap::new();
        snapshots.insert(
            "premium_interactions".to_string(),
            copilot_sdk::rpc::AccountQuotaSnapshot {
                entitlement_requests: 300,
                used_requests: 150,
                remaining_percentage: 50.0,
                reset_date: Some("2027-02-01T00:00:00Z".into()),
                is_unlimited_entitlement: false,
                ..Default::default()
            },
        );
        let result = copilot_sdk::rpc::AccountGetQuotaResult {
            quota_snapshots: snapshots,
        };
        let raw = serde_json::to_value(&result).unwrap();

        let view = parse_copilot_quota_snapshots(&raw).expect("quota view from SDK types");
        assert_eq!(view.remaining_pct, Some(50.0));
        assert_eq!(view.used, Some(150));
        assert_eq!(view.size, Some(300));
        assert_eq!(view.reset_at.as_deref(), Some("2027-02-01T00:00:00Z"));
        assert!(!view.unlimited);

        // An empty snapshot map (a valid response for some account types) is no observation.
        let empty = copilot_sdk::rpc::AccountGetQuotaResult {
            quota_snapshots: HashMap::new(),
        };
        assert!(parse_copilot_quota_snapshots(&serde_json::to_value(&empty).unwrap()).is_none());
    }

    #[test]
    fn sdk_assistant_usage_struct_serializes_into_the_keys_we_read() {
        // The forwarding loop reads `event.data` as raw JSON; these are the exact keys the
        // SDK's own `AssistantUsageData` uses on the wire (camelCase, inputTokens includes
        // cache). Deserializing into the SDK type and back proves the key names we read.
        let wire = json!({
            "inputTokens": 12000,
            "outputTokens": 340,
            "cacheReadTokens": 9000,
            "cacheWriteTokens": 500,
            "maxPromptTokens": 200000,
            "model": "claude-sonnet-4-6"
        });
        let typed: copilot_sdk::session_events::AssistantUsageData =
            serde_json::from_value(wire.clone()).expect("SDK accepts the payload shape");
        let raw = serde_json::to_value(&typed).unwrap();
        assert_eq!(raw["inputTokens"], json!(12_000));
        assert_eq!(raw["cacheReadTokens"], json!(9_000));
        assert_eq!(raw["cacheWriteTokens"], json!(500));

        let report = parse_copilot_assistant_usage(&wire).expect("usage report");
        assert_eq!(report.normalized.uncached_input, 2_500);
        assert_eq!(report.normalized.total_input(), 12_000);
        assert_eq!(report.context_size, Some(200_000));
    }

    #[test]
    fn parse_copilot_session_metrics_converts_nano_aiu_and_skips_unavailable() {
        let raw = json!({
            "totalNanoAiu": 2_500_000_000.0,
            "aiCreditsStatus": "complete"
        });
        // 2.5e9 nano-AIU is 2.5 credits; the fractional credit is truncated.
        assert_eq!(parse_copilot_session_metrics(&raw), Some(2));

        let snake = json!({ "total_nano_aiu": 1_000_000_000.0 });
        assert_eq!(parse_copilot_session_metrics(&snake), Some(1));

        let unavailable = json!({
            "totalNanoAiu": 0.0,
            "aiCreditsStatus": "unavailable"
        });
        assert_eq!(parse_copilot_session_metrics(&unavailable), None);

        assert_eq!(parse_copilot_session_metrics(&json!({})), None);
        assert_eq!(
            parse_copilot_session_metrics(&json!({ "totalNanoAiu": -5.0 })),
            None
        );
    }

    #[test]
    fn sdk_usage_metrics_serializes_into_the_keys_we_read() {
        let result = copilot_sdk::session_events::UsageGetMetricsResult {
            total_nano_aiu: Some(3_000_000_000.0),
            ai_credits_status: Some(copilot_sdk::session_events::AiCreditsStatus::Complete),
            ..Default::default()
        };
        let raw = serde_json::to_value(&result).unwrap();
        assert_eq!(raw["totalNanoAiu"], json!(3_000_000_000.0));
        assert_eq!(parse_copilot_session_metrics(&raw), Some(3));

        let unavailable = copilot_sdk::session_events::UsageGetMetricsResult {
            total_nano_aiu: Some(0.0),
            ai_credits_status: Some(copilot_sdk::session_events::AiCreditsStatus::Unavailable),
            ..Default::default()
        };
        let raw = serde_json::to_value(&unavailable).unwrap();
        assert_eq!(parse_copilot_session_metrics(&raw), None);
    }

    #[test]
    fn with_auto_model_leads_the_list_and_dedupes() {
        let given = vec![
            ProviderModelInfo {
                id: "gpt-4.1".into(),
                display_name: Some("GPT-4.1".into()),
                is_free: false,
                context_window: Some(128_000),
                supported_efforts: vec!["low".into()],
                default_effort: Some("low".into()),
                ..Default::default()
            },
            ProviderModelInfo {
                id: "auto".into(),
                display_name: Some("stale auto".into()),
                is_free: true,
                context_window: Some(1),
                supported_efforts: vec!["bogus".into()],
                default_effort: Some("bogus".into()),
                ..Default::default()
            },
        ];

        let out = with_auto_model(given);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "auto");
        assert_eq!(
            out[0].display_name.as_deref(),
            Some("Auto (Copilot routing)")
        );
        // Routing target varies per turn, so auto must not carry capability claims.
        assert!(out[0].supported_efforts.is_empty());
        assert_eq!(out[0].default_effort, None);
        assert_eq!(out[0].context_window, None);
        // Remaining models keep their order and data.
        assert_eq!(out[1].id, "gpt-4.1");
        assert_eq!(out[1].context_window, Some(128_000));
    }

    #[test]
    fn with_auto_model_only_adds_one_entry() {
        let out = with_auto_model(Vec::new());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "auto");

        let out = with_auto_model(out);
        assert_eq!(out.len(), 1);
    }

    fn bot_with_model(model: &str) -> BotProfile {
        BotProfile {
            id: "bot_cp".into(),
            name: "Copilot".into(),
            role: kumo_proto::BotRole::Primary,
            provider: kumo_proto::ProviderKind::CopilotSdk,
            model: model.into(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: false,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 3,
            appearance: kumo_proto::BotAppearance::default(),
            created_at: "2026-12-07T00:00:00Z".into(),
            updated_at: "2026-12-07T00:00:00Z".into(),
        }
    }

    #[test]
    fn requested_model_skips_runtime_managed_values() {
        assert_eq!(requested_model(&bot_with_model("")), None);
        assert_eq!(requested_model(&bot_with_model("  ")), None);
        assert_eq!(requested_model(&bot_with_model("auto")), None);
        assert_eq!(requested_model(&bot_with_model("AUTO")), None);
        assert_eq!(requested_model(&bot_with_model("default")), None);
        assert_eq!(
            requested_model(&bot_with_model(" gpt-4.1 ")),
            Some("gpt-4.1".to_string())
        );
        assert_eq!(
            requested_model(&bot_with_model("mai-code-2-flash")),
            Some("mai-code-2-flash".to_string())
        );
    }

    #[test]
    fn is_model_unavailable_matches_runtime_rejections() {
        let unavailable = ExternalError::ProcessFailed {
            code: None,
            message: "Copilot turn failed: Execution failed: Model \"mai-code-2-flash\" is not available.".into(),
        };
        assert!(is_model_unavailable(&unavailable));

        let not_supported = ExternalError::ProcessFailed {
            code: Some(400),
            message: "Copilot CAPI /models HTTP 400: {\"code\":\"model_not_supported\"}".into(),
        };
        assert!(is_model_unavailable(&not_supported));

        let unrelated = ExternalError::ProcessFailed {
            code: None,
            message: "Copilot session error: rate limit exceeded".into(),
        };
        assert!(!is_model_unavailable(&unrelated));
    }
}
