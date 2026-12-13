//! `switch_model` execution/verification and `bot_delegate` sub-turns.

use super::control::BotRoute;
use super::reroute::{
    codex_rail_available, parse_rail_target, provider_config_for_target, rail_target_for_bot,
    route_switch_block, vault_candidates_for_target, RailTarget, ALL_RAIL_TARGETS,
};
use super::{AgentError, AgentLoop, TurnContext};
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

        let res = Box::pin(self.run_turn_with_options(&worker_bot_id, prompt, next_depth))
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

        Ok(json!({
            "target_bot_id": target_bot.id,
            "target_bot_name": target_bot.name,
            "turn_id": res.turn_id,
            "delegation_depth": next_depth,
            "response": final_reply,
        })
        .to_string())
    }
}
