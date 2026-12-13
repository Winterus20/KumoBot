//! `switch_model` execution/verification and `bot_delegate` sub-turns.

use super::control::BotRoute;
use super::reroute::{
    codex_rail_available, parse_rail_target, provider_config_for_target, rail_target_for_bot,
    route_switch_block, vault_candidates_for_target, RailTarget, ALL_RAIL_TARGETS,
};
use super::{qa_role, AgentError, AgentLoop, TurnContext};
use kumo_bots::validate_delegation;
use kumo_proto::{AcpPreset, ApprovalKind, MessageRole, ProviderKind};
use kumo_provider::{fetch_anthropic_models, fetch_openai_models};
use serde_json::json;
use std::time::Duration;

impl AgentLoop {
    /// Executes `switch_model`.
    ///
    /// Validation, in order: the target rail must be in the static catalog
    /// table, a Vault key must exist for API-key rails, and the model should
    /// appear in the rail's live model list (best-effort: a mismatch or an
    /// unreachable lister produces a warning in the result, never a refusal,
    /// because a stale list must not strand the model). The catalog default
    /// base URL is always forced; a model-supplied `base_url` is ignored.
    /// Staying on the same rail needs no approval; changing rails goes
    /// through the Approval Gate (`ApprovalKind::Custom`). At most 2
    /// successful switches per turn.
    pub(crate) async fn exec_switch_model(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let model = args
            .get("model")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "switch_model requires a non-empty 'model'".to_string())?
            .to_string();
        let current = rail_target_for_bot(&ctx.bot);
        let target = match args
            .get("provider")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => parse_rail_target(raw, &ctx.bot).ok_or_else(|| {
                let rails = ALL_RAIL_TARGETS
                    .iter()
                    .map(|t| t.rail_id)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("switch_model: unknown provider '{raw}'; use one of {rails}")
            })?,
            // No provider and no current rail (e.g. a Custom-preset bot):
            // a model-only switch has no target to resolve, so it fails
            // honestly instead of inventing a rail. Accepted behavior.
            None => current
                .ok_or_else(|| "switch_model: cannot determine the current rail".to_string())?,
        };
        if let Ok(guard) = ctx.route_switches.lock() {
            if *guard >= 2 {
                return Err(
                    "switch_model refused: limit of 2 switches per turn reached".to_string()
                );
            }
        }
        let candidates = vault_candidates_for_target(&target, &ctx.bot.id);
        let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
        let secret = self
            .find_first_secret(&candidate_refs)
            .map_err(|e| e.to_string())?;
        let is_api_key_rail = matches!(
            target.kind,
            ProviderKind::TokenHarbor | ProviderKind::OpenAiCompat | ProviderKind::Anthropic
        );
        if is_api_key_rail && secret.is_none() {
            let expected = candidates
                .iter()
                .find(|c| !c.starts_with("bot_"))
                .cloned()
                .unwrap_or_default();
            return Err(format!(
                "switch_model refused: missing Vault key '{expected}' for rail {}",
                target.rail_id
            ));
        }
        // Rail availability gates acceptance (MAJOR-6): the Codex rail runs
        // on the user's own binary + sign-in (ADR 0006 — no Vault key), so
        // both are verified here the same way API-key rails verify a stored
        // key; otherwise the switch succeeds and the next model call dies
        // on spawn/login.
        if target.kind == ProviderKind::CodexAppServer && !codex_rail_available() {
            return Err(
                "switch_model refused: codex rail is not available (codex binary missing or not signed in via 'codex login')"
                    .to_string(),
            );
        }
        let warning = self
            .verify_switch_model_listed(&target, &model, secret.as_deref())
            .await;
        // Same rail means the same rail id: kind+preset would wrongly
        // treat two OpenAI-compat rails (e.g. openrouter -> open_ai_compat)
        // as one and skip approval for a real rail change.
        let same_rail = current.is_some_and(|c| c.rail_id == target.rail_id);
        if !same_rail {
            match self
                .require_tool_approval(
                    ctx,
                    "switch_model",
                    ApprovalKind::Custom,
                    format!(
                        "Switch model route to rail={} model={model}",
                        target.rail_id
                    ),
                    args.clone(),
                )
                .await
                .map_err(|e| e.to_string())?
            {
                Ok(()) => {}
                Err(denial) => return Err(denial),
            }
        }
        let user_base_url = args
            .get("base_url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut routed = ctx.bot.clone();
        routed.provider = target.kind;
        routed.model = model.clone();
        routed.base_url = target.default_base_url.map(str::to_string);
        routed.provider_config =
            provider_config_for_target(&target, ctx.bot.provider_config.clone());
        let switches_used = {
            let mut guard = ctx
                .route_switches
                .lock()
                .map_err(|_| "switch_model counter poisoned".to_string())?;
            if *guard >= 2 {
                return Err(
                    "switch_model refused: limit of 2 switches per turn reached".to_string()
                );
            }
            *guard += 1;
            *guard
        };
        // Provenance is the DB profile at switch time, not `ctx.bot` (which
        // may already carry a turn-start route overlay) and never the
        // mutated `routed` copy. A load failure falls back to the turn
        // snapshot rather than refusing the switch. The fallback snapshot
        // may already carry that overlay, so the recorded provenance may
        // equal the overlay's routing instead of the DB routing; the next
        // DB write then reads as a routing divergence and drops this route
        // early (conservative, but logged below instead of silent).
        let provenance_source = match self.inner.db.get_bot(&ctx.bot_id).await {
            Ok(Some(bot)) => bot,
            Ok(None) => {
                tracing::warn!(
                    bot_id = %ctx.bot_id,
                    "get_bot returned no profile at switch time; falling back to the \
                     turn snapshot for route provenance (it may carry a route overlay, \
                     so this route may drop early at the next DB write)"
                );
                ctx.bot.clone()
            }
            Err(err) => {
                tracing::warn!(
                    bot_id = %ctx.bot_id,
                    error = ?err,
                    "get_bot failed at switch time; falling back to the turn snapshot \
                     for route provenance (it may carry a route overlay, so this route \
                     may drop early at the next DB write)"
                );
                ctx.bot.clone()
            }
        };
        self.set_bot_route(
            &ctx.bot_id,
            BotRoute::with_provenance(routed.clone(), &provenance_source),
        );
        let from_rail = current.map(|c| c.rail_id).unwrap_or("unknown");
        self.push_system_update(
            &ctx.bot_id,
            route_switch_block(&routed, from_rail, "switch_model"),
        );
        let base_url_ignored = user_base_url
            .as_deref()
            .is_some_and(|u| Some(u) != routed.base_url.as_deref());
        serde_json::to_string_pretty(&json!({
            "status": "switched",
            "rail_id": target.rail_id,
            "provider": format!("{:?}", target.kind),
            "model": model,
            "base_url": routed.base_url,
            "base_url_source": "catalog_default",
            "user_base_url_ignored": base_url_ignored,
            "warning": warning,
            "switches_used": switches_used,
            "switch_limit_per_turn": 2,
            "applies": "next_model_call"
        }))
        .map_err(|e| e.to_string())
    }

    /// Best-effort live model-list check for `switch_model`. Returns a
    /// warning when the model is not listed or the list cannot be fetched;
    /// `None` when the model is listed (or is a rail-level `auto` alias).
    /// Never blocks a switch: the live list is a hint, not a gate.
    pub(crate) async fn verify_switch_model_listed(
        &self,
        target: &RailTarget,
        model: &str,
        secret: Option<&str>,
    ) -> Option<String> {
        if model.eq_ignore_ascii_case("auto") || model.eq_ignore_ascii_case("default") {
            return None;
        }
        let check = async {
            match target.kind {
                ProviderKind::AcpExternal => {
                    let preset = target.acp_preset.unwrap_or(AcpPreset::OpenCode);
                    let mgr = self
                        .inner
                        .external_agents
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    match mgr {
                        Some(mgr) => mgr
                            .list_acp_models(preset, None)
                            .await
                            .ok()
                            .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>()),
                        None => None,
                    }
                }
                ProviderKind::CopilotSdk => {
                    let mgr = self
                        .inner
                        .external_agents
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    match mgr {
                        Some(mgr) => mgr
                            .list_copilot_models()
                            .await
                            .ok()
                            .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>()),
                        None => None,
                    }
                }
                ProviderKind::CodexAppServer => {
                    let mgr = self
                        .inner
                        .external_agents
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    match mgr {
                        Some(mgr) => mgr
                            .list_codex_models()
                            .await
                            .ok()
                            .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>()),
                        None => None,
                    }
                }
                ProviderKind::TokenHarbor | ProviderKind::OpenAiCompat => {
                    let base = target.default_base_url?;
                    let key = secret?;
                    fetch_openai_models(base, key)
                        .await
                        .ok()
                        .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>())
                }
                ProviderKind::Anthropic => {
                    let base = target.default_base_url?;
                    let key = secret?;
                    fetch_anthropic_models(base, key)
                        .await
                        .ok()
                        .map(|models| models.into_iter().map(|m| m.id).collect::<Vec<_>>())
                }
            }
        };
        let listed: Option<Vec<String>> = tokio::time::timeout(Duration::from_secs(15), check)
            .await
            .unwrap_or_default();
        match listed {
            Some(ids) if !ids.is_empty() && !ids.iter().any(|id| id == model) => Some(format!(
                "model '{model}' was not in the live {} model list; switching anyway",
                target.rail_id
            )),
            Some(_) => None,
            None => Some(format!(
                "could not verify model '{model}' against the live {} model list; switching anyway",
                target.rail_id
            )),
        }
    }
    /// Runs the `bot_delegate` sub-turn.
    ///
    /// With no `role` this is the historical plain delegation: the target bot
    /// runs `prompt` and the caller gets its last assistant reply back. With
    /// `role: "qa"` the sub-turn instead runs the fixed verification prompt in
    /// [`super::qa_role`] and the caller gets a structured verdict. A `fail`
    /// verdict comes back as repair guidance (command, exit code, evidence
    /// tail) so the caller knows exactly what has to pass before the work
    /// counts as done; a QA pass never edits files, and its command still goes
    /// through the Approval Gate — an approval block is a `fail` with
    /// `reason: "approval required"`, never a silent approval.
    pub(crate) async fn exec_bot_delegate(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let target_needle = args
            .get("target_bot")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "bot_delegate requires 'target_bot'".to_string())?;
        let prompt = args
            .get("prompt")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "bot_delegate requires 'prompt'".to_string())?;
        // Parsed before any sub-turn is spawned: an unknown role is refused
        // rather than silently degrading to a plain delegation the caller
        // did not ask for.
        let qa = qa_role::parse_role(args)?;

        let target_bot = self
            .inner
            .bot_manager
            .find_bot_by_id_or_name(target_needle)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("target bot '{target_needle}' not found"))?;

        let next_depth = validate_delegation(&ctx.bot, &target_bot, ctx.delegation_depth)
            .map_err(|e| e.to_string())?;

        let worker_bot_id = target_bot.id.clone();

        // A delegated turn re-enters `run_turn_with_options`, which takes the target
        // bot's lock and lands in the target bot's own chat. Targeting the calling bot
        // would wait on a lock this task already holds, so it must be rejected first.
        if worker_bot_id == ctx.bot_id {
            return Err(AgentError::DelegationToSelf(worker_bot_id).to_string());
        }

        // Where this sub-turn's own rows begin: the QA pass reads the tool
        // results written after this point to detect an Approval Gate block.
        let history_len = self
            .inner
            .db
            .list_messages(&worker_bot_id)
            .await
            .map_err(|e| e.to_string())?
            .len();

        let turn_prompt = match &qa {
            Some(request) => qa_role::qa_prompt(request, prompt),
            None => prompt.to_string(),
        };

        let res = Box::pin(self.run_turn_with_options(&worker_bot_id, &turn_prompt, next_depth))
            .await
            .map_err(|e| format!("delegated turn failed: {e}"))?;

        let messages = self
            .inner
            .db
            .list_messages(&worker_bot_id)
            .await
            .map_err(|e| e.to_string())?;
        let final_reply = messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::Assistant)
            .map(|m| m.content_text.clone())
            .unwrap_or_default();

        let Some(request) = qa else {
            return Ok(json!({
                "target_bot_id": target_bot.id,
                "target_bot_name": target_bot.name,
                "turn_id": res.turn_id,
                "delegation_depth": next_depth,
                "response": final_reply,
            })
            .to_string());
        };

        let mut verdict = match qa_role::approval_blocker(&new_tool_results(&messages, history_len))
        {
            // The command never ran, so the sub-turn's own claim cannot
            // stand, whatever it said.
            Some(detail) => qa_role::approval_required(
                request.verify_command.as_deref().unwrap_or_default(),
                &detail,
            ),
            None => qa_role::parse_verdict(&final_reply),
        };
        // A verdict that names no command is attributed the declared one, so
        // the repair guidance always names what has to pass.
        if verdict.command.is_empty() {
            if let Some(command) = request.verify_command.as_deref() {
                verdict.command = command.to_string();
            }
        }
        if !verdict.passed {
            // Fail comes back as guidance, not as a bare verdict: the caller
            // has to know which command failed and what it printed.
            return Ok(qa_role::fail_report(&verdict));
        }
        Ok(json!({
            "role": qa_role::QA_ROLE,
            "target_bot_id": target_bot.id,
            "target_bot_name": target_bot.name,
            "turn_id": res.turn_id,
            "delegation_depth": next_depth,
            "verdict": qa_role::verdict_json(&verdict),
        })
        .to_string())
    }
}

/// The tool-result texts a delegated turn produced after `history_len`
/// messages, in write order. Only text is used: an approval block is always
/// the single-line rejection text from the gate.
fn new_tool_results(messages: &[kumo_proto::MessageDto], history_len: usize) -> Vec<String> {
    messages
        .iter()
        .skip(history_len)
        .filter(|message| message.role == MessageRole::Tool)
        .map(|message| message.content_text.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AgentConfig;
    use kumo_proto::{BotProfile, BotRole, CreateBotRequest, EventEnvelope};
    use kumo_provider::{MockProvider, MockTurn, ProviderRequest};
    use serde_json::Value;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tokio::sync::broadcast;

    /// Minimal harness for one delegation round: a Primary bot, a Worker bot,
    /// and the runtime's real Approval Gate, so the QA approval path is
    /// exercised against the same code the daemon uses.
    struct DelegateEnv {
        dir: PathBuf,
        db: kumo_store::Db,
        agent: AgentLoop,
        primary: BotProfile,
        worker: BotProfile,
    }

    impl DelegateEnv {
        async fn new(label: &str, approval_wait_timeout: Duration) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "kumo_agent_delegate_{label}_{}",
                uuid::Uuid::new_v4().simple()
            ));
            let workspace = dir.join("workspace");
            std::fs::create_dir_all(&workspace).unwrap();
            std::fs::create_dir_all(dir.join("plugins")).unwrap();

            let db = kumo_store::Db::open_in_memory().unwrap();
            let vault =
                kumo_security::Vault::open(dir.join("vault.json"), Some("delegate-test-key"))
                    .unwrap();
            let (event_tx, _rx) = broadcast::channel::<EventEnvelope>(128);
            let gate = kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
            let plugins = kumo_hooks::PluginManager::new(
                dir.join("plugins"),
                db.clone(),
                vault.clone(),
                gate.clone(),
                event_tx.clone(),
            );
            let memory = kumo_memory::MemoryEngine::new(
                db.clone(),
                plugins.clone(),
                event_tx.clone(),
                kumo_memory::MemoryConfig::default(),
            );
            let bots = kumo_bots::BotManager::new(db.clone(), event_tx.clone());

            let primary = bots
                .create_bot(CreateBotRequest {
                    name: "Kumo Prime".into(),
                    role: Some(BotRole::Primary),
                    provider: ProviderKind::OpenAiCompat,
                    model: "test-model".into(),
                    base_url: Some("http://localhost:11434/v1".into()),
                    provider_config: None,
                    system_prompt: "primary".into(),
                    is_primary: Some(true),
                    enabled_plugins: Some(Vec::new()),
                    max_delegation_depth: Some(3),
                    appearance: None,
                    computer: None,
                })
                .await
                .unwrap();
            let worker = bots
                .create_bot(CreateBotRequest {
                    name: "WorkerOne".into(),
                    role: Some(BotRole::Worker),
                    provider: ProviderKind::OpenAiCompat,
                    model: "test-model".into(),
                    base_url: None,
                    provider_config: None,
                    system_prompt: "worker".into(),
                    is_primary: Some(false),
                    enabled_plugins: None,
                    max_delegation_depth: Some(3),
                    appearance: None,
                    computer: None,
                })
                .await
                .unwrap();

            let agent = AgentLoop::new(
                db.clone(),
                vault,
                gate,
                plugins,
                memory,
                bots,
                event_tx.clone(),
                workspace,
                AgentConfig {
                    approval_wait_timeout,
                    ..Default::default()
                },
            );

            Self {
                dir,
                db,
                agent,
                primary,
                worker,
            }
        }

        /// Runs one Primary turn whose only tool call is `bot_delegate` with
        /// `delegate_args`, queueing `worker_turns` for the target bot.
        /// Returns the `bot_delegate` tool result and the worker's mock.
        async fn run_delegate(
            &self,
            delegate_args: Value,
            worker_turns: Vec<MockTurn>,
        ) -> (String, Arc<MockProvider>) {
            let prime_mock = Arc::new(MockProvider::from_turns([
                MockTurn::tool_call("del_1", "bot_delegate", delegate_args),
                MockTurn::text("Delegation handled"),
            ]));
            let worker_mock = Arc::new(MockProvider::from_turns(worker_turns));
            self.agent
                .register_provider(&self.primary.id, prime_mock.clone());
            self.agent
                .register_provider(&self.worker.id, worker_mock.clone());

            self.agent
                .run_turn(&self.primary.id, "Delegate the task")
                .await
                .unwrap();

            let messages = self.db.list_messages(&self.primary.id).await.unwrap();
            (tool_result(&messages, "del_1"), worker_mock)
        }
    }

    impl Drop for DelegateEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// The last user text the target bot was asked to run.
    fn user_text(request: &ProviderRequest) -> String {
        request
            .messages
            .last()
            .map(|m| m.content.clone())
            .unwrap_or_default()
    }

    fn tool_result(messages: &[kumo_proto::MessageDto], call_id: &str) -> String {
        messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::Tool && m.tool_call_id.as_deref() == Some(call_id))
            .map(|m| m.content_text.clone())
            .unwrap_or_else(|| panic!("no tool result for call {call_id}"))
    }

    #[tokio::test]
    async fn plain_delegation_without_role_keeps_its_previous_shape() {
        let env = DelegateEnv::new("plain", Duration::from_secs(5)).await;
        let (result, worker_mock) = env
            .run_delegate(
                json!({ "target_bot": "WorkerOne", "prompt": "Summarize status" }),
                vec![MockTurn::text("Worker status: OK")],
            )
            .await;

        // The sub-turn prompt is passed through untouched: no QA wrapper.
        assert_eq!(
            user_text(&worker_mock.recorded_requests()[0]),
            "Summarize status"
        );

        let value: Value = serde_json::from_str(&result).expect("plain delegation is JSON");
        assert_eq!(value["target_bot_id"], json!(env.worker.id));
        assert_eq!(value["target_bot_name"], json!("WorkerOne"));
        assert_eq!(value["delegation_depth"], json!(1));
        assert_eq!(value["response"], json!("Worker status: OK"));
        // The QA-only keys must not leak into a plain delegation.
        assert!(value.get("verdict").is_none(), "{value}");
        assert!(value.get("role").is_none(), "{value}");
    }

    #[tokio::test]
    async fn qa_role_runs_the_verification_prompt_and_returns_the_verdict() {
        let env = DelegateEnv::new("qa_pass", Duration::from_secs(5)).await;
        let (result, worker_mock) = env
            .run_delegate(
                json!({
                    "target_bot": "WorkerOne",
                    "prompt": "Refactored the delegate paths",
                    "role": "qa",
                    "changed_files": ["crates/kumo-agent/src/delegation.rs"],
                    "verify_command": "cargo test -p kumo-agent"
                }),
                vec![MockTurn::text(
                    r#"{"verdict":"pass","command":"cargo test -p kumo-agent","exit_code":0,"reason":"all green","evidence":"test result: ok. 120 passed"}"#,
                )],
            )
            .await;

        let prompt = user_text(&worker_mock.recorded_requests()[0]);
        assert!(prompt.contains("QA verifier"), "{prompt}");
        assert!(
            prompt.contains("crates/kumo-agent/src/delegation.rs"),
            "{prompt}"
        );
        assert!(prompt.contains("`cargo test -p kumo-agent`"), "{prompt}");
        assert!(prompt.contains("Refactored the delegate paths"), "{prompt}");

        let value: Value = serde_json::from_str(&result).expect("qa pass is JSON");
        assert_eq!(value["role"], json!("qa"));
        assert_eq!(value["verdict"]["verdict"], json!("pass"));
        assert_eq!(value["verdict"]["exit_code"], json!(0));
        assert_eq!(
            value["verdict"]["command"],
            json!("cargo test -p kumo-agent")
        );
        // Only the structured decision comes back, never a free-form reply.
        assert!(value.get("response").is_none(), "{value}");
    }

    #[tokio::test]
    async fn qa_fail_returns_repair_guidance_not_a_bare_verdict() {
        let env = DelegateEnv::new("qa_fail", Duration::from_secs(5)).await;
        let (result, _worker_mock) = env
            .run_delegate(
                json!({
                    "target_bot": "WorkerOne",
                    "prompt": "Changed the parser",
                    "role": "qa",
                    "verify_command": "cargo test -p kumo-agent"
                }),
                vec![MockTurn::text(
                    r#"{"verdict":"fail","command":"cargo test -p kumo-agent","exit_code":101,"reason":"one test failed","evidence":"test failure in qa_role::tests::x"}"#,
                )],
            )
            .await;

        assert!(result.contains("QA verdict: fail"), "{result}");
        assert!(
            result.contains("command: `cargo test -p kumo-agent`"),
            "{result}"
        );
        assert!(result.contains("exit_code: 101"), "{result}");
        assert!(result.contains("reason: one test failed"), "{result}");
        assert!(
            result.contains("test failure in qa_role::tests::x"),
            "{result}"
        );
        assert!(
            result.contains("This work is not done until this command passes."),
            "{result}"
        );
    }

    #[tokio::test]
    async fn qa_reply_without_a_verdict_is_a_fail_closed_failure() {
        let env = DelegateEnv::new("qa_no_verdict", Duration::from_secs(5)).await;
        let (result, _worker_mock) = env
            .run_delegate(
                json!({
                    "target_bot": "WorkerOne",
                    "prompt": "Changed nothing",
                    "role": "qa",
                    "verify_command": "cargo test -p kumo-agent"
                }),
                vec![MockTurn::text("Looks fine to me, ship it.")],
            )
            .await;

        assert!(result.contains("QA verdict: fail"), "{result}");
        assert!(result.contains("qa produced no verdict"), "{result}");
        // The declared command is named even when QA reported none.
        assert!(result.contains("`cargo test -p kumo-agent`"), "{result}");
        assert!(result.contains("ship it"), "{result}");
    }

    #[tokio::test]
    async fn qa_approval_block_turns_a_claimed_pass_into_approval_required() {
        // No approver in this test: the shell call stalls on the Approval
        // Gate and the wait expires, which must beat the QA model's own
        // "pass" claim.
        let env = DelegateEnv::new("qa_approval", Duration::from_millis(300)).await;
        let (result, _worker_mock) = env
            .run_delegate(
                json!({
                    "target_bot": "WorkerOne",
                    "prompt": "Changed the parser",
                    "role": "qa",
                    "verify_command": "cargo test -p kumo-agent"
                }),
                vec![
                    MockTurn::tool_call(
                        "qa_shell",
                        "shell_exec",
                        json!({ "command": "cargo test -p kumo-agent" }),
                    ),
                    MockTurn::text(
                        r#"{"verdict":"pass","command":"cargo test -p kumo-agent","exit_code":0,"reason":"trust me","evidence":""}"#,
                    ),
                ],
            )
            .await;

        assert!(result.contains("QA verdict: fail"), "{result}");
        assert!(result.contains("reason: approval required"), "{result}");
        assert!(result.contains("pending_approval:"), "{result}");
    }

    #[tokio::test]
    async fn unknown_role_is_refused_before_any_sub_turn_runs() {
        let env = DelegateEnv::new("unknown_role", Duration::from_secs(5)).await;
        let (result, worker_mock) = env
            .run_delegate(
                json!({
                    "target_bot": "WorkerOne",
                    "prompt": "Check it",
                    "role": "reviewer"
                }),
                vec![MockTurn::text("never reached")],
            )
            .await;

        assert!(result.contains("unknown role 'reviewer'"), "{result}");
        assert!(
            worker_mock.recorded_requests().is_empty(),
            "no sub-turn may be spawned for an unknown role"
        );
    }
}
