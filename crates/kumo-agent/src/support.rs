//! Shared support for the loop phases: tool collection, provider resolution,
//! secret lookup, system-update draining, event emission, and pure helpers.

use super::mcp_surface;
use super::tools;
use super::tools::{ToolRegistry, ToolSource};
use super::usage_meter::TurnUsage;
use super::{AgentError, AgentLoop, AgentResult};
use chrono::Utc;
use kumo_bots::primary_management_tool_defs;
use kumo_proto::{BotProfile, BotRole, EventEnvelope, EventKind, ProviderKind, ToolCallDto};
use kumo_provider::{
    build_tokenharbor_provider, vault_candidates_for_openai_base, vault_candidates_for_provider,
    vault_key_for_openai_base, AnthropicProvider, ChatToolDef, ModelProvider, OpenAiCompatProvider,
    ProviderError, DEFAULT_OPENAI_BASE_URL,
};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

impl AgentLoop {
    pub(crate) async fn collect_tools_for_bot(&self, bot: &BotProfile) -> Vec<ChatToolDef> {
        // The computer-status block is queued by the turn loop immediately
        // before it drains (`turn_loop::execute_turn_loop`, and the external
        // turn path), which is the single push site. This collector only
        // assembles tools: pushing here would leave a second block queued
        // after the drain, and consecutive pushes must never stack the same
        // block within one drained message.
        let mut registry = ToolRegistry::new();

        for def in tools::builtin_tool_defs_including_fs_edit() {
            // A malformed builtin name is a programming error, not a runtime condition.
            let _ = registry.insert(def, ToolSource::Builtin);
        }

        if bot.role == BotRole::Primary {
            for def in primary_management_tool_defs() {
                let _ = registry.insert(def, ToolSource::Management);
            }
        }

        let plugin_tools = self.inner.plugin_manager.list_plugin_tools().await;
        for pt in plugin_tools {
            let allowed = bot.enabled_plugins.is_empty()
                || bot.enabled_plugins.iter().any(|p| p == &pt.plugin_id);
            if !allowed {
                continue;
            }
            let source = ToolSource::Plugin(pt.plugin_id.clone());
            if let Err(reason) = registry.insert(
                ChatToolDef {
                    name: pt.name,
                    description: pt.description,
                    input_schema: pt.parameters,
                },
                source,
            ) {
                tracing::warn!(
                    plugin = %pt.plugin_id,
                    reason = %reason,
                    "skipping plugin tool that collides with another tool"
                );
            }
        }

        let ext = self
            .inner
            .external_tools
            .read()
            .ok()
            .and_then(|g| g.clone());
        if let Some(provider) = ext {
            for def in provider.list_tools().await {
                // One decision for both sides of the gate: a tool the
                // dispatch gate would refuse is never advertised (the model
                // is never shown an uncallable tool, and is never denied a
                // tool it was shown). `mcp_tool_advertised` is that gate,
                // single-sourced, so advertise and dispatch cannot drift
                // apart — it covers the forbidden code-executing tools
                // (`browser_run_code_unsafe`, `browser_evaluate` and the
                // name-pattern class), the computer-surface mode/allowlist
                // rule, the F14 malformed-claim tripwire and (N1) an
                // unverifiable surface name: a raw name carrying
                // non-ASCII/control characters, or the format stage's
                // marker for one, is hidden here exactly as the dispatch
                // gate refuses it with `FORBIDDEN_TOOL_UNVERIFIABLE_NAME`.
                if !mcp_surface::mcp_tool_advertised(&bot.computer, &def.name) {
                    // Only hostile input (a name the formatter cannot
                    // produce, or an unverifiable surface name) is worth a
                    // WARN; a forbidden tool, `Off` mode or a missing
                    // allowlist entry is a persistent configuration state,
                    // so it logs at DEBUG instead of re-warning every turn.
                    if mcp_surface::is_surface_claim_tripwire(&def.name) {
                        tracing::warn!(
                            bot_id = %bot.id,
                            tool = %mcp_surface::single_line_echo(&def.name),
                            "hiding malformed or unverifiable computer-surface MCP tool name"
                        );
                    } else {
                        tracing::debug!(
                            bot_id = %bot.id,
                            tool = %mcp_surface::single_line_echo(&def.name),
                            "hiding MCP tool the dispatch gate would refuse"
                        );
                    }
                    continue;
                }
                if let Err(reason) = registry.insert(def, ToolSource::Mcp("mcp".to_string())) {
                    tracing::warn!(reason = %reason, "skipping MCP tool that collides");
                }
            }
        }

        // Sorted output keeps the serialized tool block byte-stable across iterations,
        // which is what lets the provider's prompt cache hit on the prefix.
        if registry.is_empty() {
            tracing::warn!(bot_id = %bot.id, "bot has no tools registered");
        } else {
            tracing::debug!(bot_id = %bot.id, tools = registry.len(), "resolved tool set");
        }
        registry.into_sorted_vec()
    }

    pub(crate) fn resolve_provider(&self, bot: &BotProfile) -> AgentResult<Arc<dyn ModelProvider>> {
        if let Ok(guard) = self.inner.custom_providers.read() {
            if let Some(p) = guard.get(&bot.id) {
                return Ok(Arc::clone(p));
            }
        }

        match bot.provider {
            ProviderKind::OpenAiCompat => {
                // Single-source the candidate list from the catalog (B1/B2):
                // the runtime must offer exactly the keys the server-side
                // models/test path offers for the same base, so a rail's key
                // never reaches a foreign API host. An unset bot base talks
                // to the OpenAI default, exactly like the provider below.
                let base_url = bot
                    .base_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                    .unwrap_or(DEFAULT_OPENAI_BASE_URL);
                let candidates = vault_candidates_for_openai_base(base_url, Some(&bot.id));
                let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
                let api_key = self.find_first_secret(&candidate_refs)?;
                let is_local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
                let key = match api_key {
                    Some(k) => k,
                    None if is_local => String::new(),
                    None => {
                        let expected =
                            vault_key_for_openai_base(base_url).unwrap_or("openai_api_key");
                        return Err(AgentError::MissingProviderKey(expected.to_string()));
                    }
                };
                Ok(Arc::new(OpenAiCompatProvider::new(
                    key,
                    Some(base_url.to_string()),
                )))
            }
            ProviderKind::Anthropic => {
                let candidates = vault_candidates_for_provider(bot.provider, Some(&bot.id));
                let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
                let api_key = self.find_first_secret(&candidate_refs)?.ok_or_else(|| {
                    AgentError::MissingProviderKey("anthropic_api_key".to_string())
                })?;
                let base_url = bot
                    .base_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                    .map(str::to_string);
                Ok(Arc::new(AnthropicProvider::new(api_key, base_url)))
            }
            ProviderKind::TokenHarbor => {
                let candidates = vault_candidates_for_provider(bot.provider, Some(&bot.id));
                let candidate_refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
                let api_key = self.find_first_secret(&candidate_refs)?.ok_or_else(|| {
                    AgentError::MissingProviderKey("tokenharbor_api_key".to_string())
                })?;
                let base_url = bot
                    .base_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty());
                Ok(build_tokenharbor_provider(
                    api_key,
                    base_url,
                    bot.provider_config.as_ref(),
                ))
            }
            ProviderKind::AcpExternal | ProviderKind::CopilotSdk | ProviderKind::CodexAppServer => {
                Err(AgentError::Provider(ProviderError::External(format!(
                    "provider {:?} is executed by ExternalAgentManager, not ModelProvider",
                    bot.provider
                ))))
            }
        }
    }

    pub(crate) fn find_first_secret(&self, candidates: &[&str]) -> AgentResult<Option<String>> {
        // The provider-crate helper is the single read point (m3): it skips
        // empty values and trims, which this loop previously did not.
        Ok(kumo_provider::find_first_secret(
            &self.inner.vault,
            candidates,
        )?)
    }

    pub(crate) fn drain_system_updates(&self, bot_id: &str) -> Vec<String> {
        let Ok(mut guard) = self.inner.system_updates.lock() else {
            return Vec::new();
        };
        let Some(queue) = guard.get_mut(bot_id) else {
            return Vec::new();
        };
        // Order invariant: ordinary updates keep queue order, the computer
        // block sits immediately ahead of the usage meter, and the usage
        // meter deliberately goes last so the model reads live spend after any
        // other update, and so the tail block is always the freshest meter.
        // With no computer block queued this is exactly the previous order.
        let mut rest: Vec<String> = Vec::new();
        let mut computers: Vec<String> = Vec::new();
        let mut meters: Vec<String> = Vec::new();
        for update in queue.drain(..) {
            if is_usage_meter_block(&update) {
                meters.push(update);
            } else if is_computer_block(&update) {
                computers.push(update);
            } else {
                rest.push(update);
            }
        }
        rest.extend(computers);
        rest.extend(meters);
        rest
    }

    pub(crate) fn emit_ephemeral_event(&self, bot_id: Option<String>, kind: EventKind) {
        let _ = self.inner.event_tx.send(EventEnvelope {
            event_id: 0,
            bot_id,
            kind,
            created_at: Utc::now().to_rfc3339(),
        });
    }

    pub(crate) async fn emit_persisted_event(&self, bot_id: Option<&str>, kind: &EventKind) {
        match self.inner.db.append_event(bot_id, kind).await {
            Ok(env) => {
                let _ = self.inner.event_tx.send(env);
            }
            Err(err) => {
                // Persistence failed, but the live UI must still see the
                // event: log loudly and broadcast an ephemeral copy
                // (event_id 0) instead of dropping the turn on the floor.
                tracing::error!(bot_id = ?bot_id, error = ?err, "failed to persist event; broadcasting ephemeral copy");
                let _ = self.inner.event_tx.send(EventEnvelope {
                    event_id: 0,
                    bot_id: bot_id.map(str::to_string),
                    kind: kind.clone(),
                    created_at: Utc::now().to_rfc3339(),
                });
            }
        }
    }
}

/// True when a queued system update is a usage-meter block (and so may be replaced).
pub(crate) fn is_usage_meter_block(text: &str) -> bool {
    text.trim_start()
        .starts_with("<system-update type=\"usage_meter\">")
}

/// True when a queued system update is a computer-status block (and so may be replaced).
pub(crate) fn is_computer_block(text: &str) -> bool {
    text.trim_start()
        .starts_with("<system-update type=\"computer\">")
}

/// Hook payload shape for turn usage. Plain JSON so Luau meters need no `kumo-proto` change.
pub(crate) fn turn_usage_json(turn: &TurnUsage) -> serde_json::Value {
    json!({
        "prompt": turn.normalized.uncached_input,
        "completion": turn.normalized.output,
        "cached": turn.normalized.cache_read,
        "cache_creation": turn.normalized.cache_write,
        "normalized": {
            "uncached_input": turn.normalized.uncached_input,
            "cache_read": turn.normalized.cache_read,
            "cache_write": turn.normalized.cache_write,
            "output": turn.normalized.output,
        },
        "est_cost_usd": turn.est_cost_usd,
        "estimated": turn.estimated,
        "calls": turn.calls,
        "source": turn.source.as_str(),
    })
}

pub(crate) fn tool_batch_signature(calls: &[ToolCallDto]) -> String {
    serde_json::to_string(
        &calls
            .iter()
            .map(|c| (&c.name, &c.arguments))
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default()
}

pub(crate) fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count();
    chars.div_ceil(4).max(1) as u32
}

/// Serializes a tool result, mapping a serialization failure into the tool's error channel.
pub(crate) fn json_tool_result(value: serde_json::Value) -> Result<String, String> {
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

/// Maps a tool's `Result<String, String>` onto the dispatcher's `(output, is_error)` pair.
pub(crate) fn split_result(result: Result<String, String>) -> (String, bool) {
    match result {
        Ok(out) => (out, false),
        Err(err) => (err, true),
    }
}

/// Resolves the deadline for one tool call.
///
/// A tool may pass `timeout_seconds` to extend or shorten its own limit — this is how a
/// model asks for enough time to run a real build without every other call inheriting that
/// budget. The request is clamped to `max_tool_timeout` rather than rejected, so a model
/// asking for something unreasonably large still gets a usable call instead of an error it
/// would only retry.
pub(crate) fn resolve_tool_timeout(
    args: &serde_json::Value,
    default_timeout: Duration,
    max_timeout: Duration,
) -> Duration {
    let requested = args
        .get("timeout_seconds")
        .and_then(|v| v.as_u64())
        .filter(|secs| *secs > 0)
        .map(Duration::from_secs);

    match requested {
        Some(d) => d.min(max_timeout.max(Duration::from_secs(1))),
        None => default_timeout.min(max_timeout.max(Duration::from_secs(1))),
    }
}

/// Journal step numbering: 1000 slots per iteration so a tool batch can be recorded
/// without renumbering later steps.
pub(crate) fn journal_step_index(iteration: usize, slot: usize) -> i64 {
    (iteration as i64) * 1000 + slot as i64
}
