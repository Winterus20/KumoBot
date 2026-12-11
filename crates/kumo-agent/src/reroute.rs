//! Host quota-exhaustion rerouting for external rails, plus the static rail
//! catalog (`RailTarget` rows) and quota/rail resolution helpers.

use std::collections::HashMap;
use kumo_proto::{AcpPreset, BotProfile, ProviderConfig, ProviderKind};
use kumo_provider::{
    is_external_provider,
    DEFAULT_ANTHROPIC_BASE_URL,
    DEFAULT_OPENAI_BASE_URL,
    TOKENHARBOR_OPENAI_BASE_URL,
};
use kumo_security::Vault;
use kumo_store::QuotaObservation;

impl AgentLoop {
    /// Host-side quota reroute for external rails.
    ///
    /// External agents cannot call `switch_model` (no tool injection into the
    /// ACP/Copilot runtimes), so the host applies the same policy at turn
    /// start: when the newest quota windows of this bot's rail are exhausted
    /// (remaining <= 5% or used >= size) and another connected rail still has
    /// a window with room, a bot route to that rail's catalog default
    /// model is stored for this bot. Best-effort by construction: every
    /// store/catalog failure is logged and the original bot is returned, so
    /// a quota lookup can never block or fail a turn.
    pub(crate) async fn host_reroute_if_exhausted(&self, bot_id: &str, bot: BotProfile) -> BotProfile {
        if !is_external_provider(bot.provider) {
            return bot;
        }
        let Some(current) = rail_target_for_bot(&bot) else {
            return bot;
        };
        let current_obs = self
            .latest_quota_observations_for_rail(current.rail_id)
            .await;
        if !current_obs.iter().any(quota_is_exhausted) {
            return bot;
        }
        for target in ALL_RAIL_TARGETS {
            if target.rail_id == current.rail_id {
                continue;
            }
            let target_obs = self
                .latest_quota_observations_for_rail(target.rail_id)
                .await;
            let has_room = target_obs.iter().any(quota_has_room);
            if !has_room {
                continue;
            }
            // Key-based rails need a stored secret; local external rails
            // (ACP/Copilot) authenticate outside the Vault, so they count
            // as connected on their own. (`has_room` alone must never make
            // a keyless API rail eligible.)
            let connected = match target.kind {
                ProviderKind::AcpExternal | ProviderKind::CopilotSdk => true,
                _ => self.rail_has_vault_key(target, &bot.id),
            };
            if !connected {
                continue;
            }
            let mut routed = bot.clone();
            routed.provider = target.kind;
            routed.model = target.default_model.to_string();
            routed.base_url = target.default_base_url.map(str::to_string);
            routed.provider_config =
                provider_config_for_target(target, bot.provider_config.clone());
            // Best-effort listing check on the catalog default model: never
            // blocks the reroute (quota is exhausted), but a missing model
            // must be visible in the log instead of silent.
            let secret = {
                let candidates = vault_candidates_for_target(target, bot_id);
                let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
                self.find_first_secret(&refs).ok().flatten()
            };
            if let Some(warning) =
                self.verify_switch_model_listed(target, &routed.model, secret.as_deref()).await
            {
                tracing::warn!(
                    bot_id = %bot_id,
                    rail = target.rail_id,
                    model = %routed.model,
                    %warning,
                    "quota reroute target model not in live list"
                );
            }
            self.set_bot_route(bot_id, routed.clone());
            self.push_system_update(
                bot_id,
                route_switch_block(&routed, current.rail_id, "host quota reroute"),
            );
            tracing::warn!(
                bot_id = %bot_id,
                from_rail = current.rail_id,
                to_rail = target.rail_id,
                "quota exhausted: host rerouted bot chat to another rail"
            );
            return routed;
        }
        tracing::info!(
            bot_id = %bot_id,
            rail = current.rail_id,
            "quota exhausted but no other connected rail has remaining quota; keeping current route"
        );
        bot
    }

    /// Newest quota observation per window for a rail, merging the stored
    /// provider spellings (Debug kind name and rail id). Failures degrade to
    /// an empty list: quota is advisory context, never turn-blocking.
    pub(crate) async fn latest_quota_observations_for_rail(&self, rail_id: &str) -> Vec<QuotaObservation> {
        let mut by_window: HashMap<String, QuotaObservation> = HashMap::new();
        for key in provider_keys_for_rail(rail_id) {
            let Ok(rows) = self
                .inner
                .db
                .latest_quota_observations_for_provider(key)
                .await
            else {
                continue;
            };
            for obs in rows {
                let entry = by_window
                    .entry(obs.window_label.clone())
                    .or_insert_with(|| obs.clone());
                if obs.observed_at > entry.observed_at {
                    *entry = obs;
                }
            }
        }
        let mut out: Vec<QuotaObservation> = by_window.into_values().collect();
        out.sort_by(|a, b| b.observed_at.cmp(&a.observed_at));
        out
    }

    /// True when any Vault candidate for `target` resolves to a stored secret.
    fn rail_has_vault_key(&self, target: &RailTarget, bot_id: &str) -> bool {
        let candidates = vault_candidates_for_target(target, bot_id);
        if candidates.is_empty() {
            return false;
        }
        let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
        matches!(self.find_first_secret(&refs), Ok(Some(_)))
    }
}

/// Static catalog row for one rail.
///
/// One table drives `switch_model` validation, the host exhaustion reroute
/// and catalog-default base URLs, so the three can never disagree about
/// what a rail id means. Ids, defaults and base URLs mirror the live
/// provider catalog (`kumo_provider::build_provider_catalog`); the live
/// catalog is not built per switch because building it probes CLIs and the
/// network, which a tool call must not do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RailTarget {
    pub(crate) rail_id: &'static str,
    pub(crate) kind: ProviderKind,
    pub(crate) acp_preset: Option<AcpPreset>,
    pub(crate) default_base_url: Option<&'static str>,
    pub(crate) default_model: &'static str,
}

const ALL_RAIL_TARGETS: &[RailTarget] = &[
    RailTarget {
        rail_id: "token_harbor",
        kind: ProviderKind::TokenHarbor,
        acp_preset: None,
        default_base_url: Some(TOKENHARBOR_OPENAI_BASE_URL),
        default_model: "deepseek-v4.1-flash:free",
    },
    RailTarget {
        rail_id: "acp_opencode",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::OpenCode),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "acp_antigravity",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::Antigravity),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "copilot_sdk",
        kind: ProviderKind::CopilotSdk,
        acp_preset: None,
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "open_ai_compat",
        kind: ProviderKind::OpenAiCompat,
        acp_preset: None,
        default_base_url: Some(DEFAULT_OPENAI_BASE_URL),
        default_model: "gpt-4o",
    },
    RailTarget {
        rail_id: "anthropic",
        kind: ProviderKind::Anthropic,
        acp_preset: None,
        default_base_url: Some(DEFAULT_ANTHROPIC_BASE_URL),
        default_model: "claude-sonnet-4-20250514",
    },
];

fn rail_target_by_id(rail_id: &str) -> Option<RailTarget> {
    ALL_RAIL_TARGETS
        .iter()
        .find(|t| t.rail_id == rail_id)
        .copied()
}

/// The catalog target describing a bot's current route, if it has one.
pub(crate) fn rail_target_for_bot(bot: &BotProfile) -> Option<RailTarget> {
    match bot.provider {
        ProviderKind::TokenHarbor => rail_target_by_id("token_harbor"),
        ProviderKind::CopilotSdk => rail_target_by_id("copilot_sdk"),
        ProviderKind::OpenAiCompat => rail_target_by_id("open_ai_compat"),
        ProviderKind::Anthropic => rail_target_by_id("anthropic"),
        ProviderKind::AcpExternal => {
            let preset = bot
                .provider_config
                .as_ref()
                .and_then(|c| c.acp_preset)
                .unwrap_or(AcpPreset::OpenCode);
            match preset {
                AcpPreset::Antigravity => rail_target_by_id("acp_antigravity"),
                _ => rail_target_by_id("acp_opencode"),
            }
        }
    }
}

/// Parses a `switch_model` provider argument: a rail id, a ProviderKind
/// name (Debug or snake_case), or a close alias. Case and separators are
/// ignored so `TokenHarbor`, `token_harbor` and `tokenharbor` agree.
pub(crate) fn parse_rail_target(input: &str, current: &BotProfile) -> Option<RailTarget> {
    let normalized: String = input
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "tokenharbor" => rail_target_by_id("token_harbor"),
        "acpopencode" | "opencode" => rail_target_by_id("acp_opencode"),
        "acpantigravity" | "antigravity" | "agy" => rail_target_by_id("acp_antigravity"),
        "copilotsdk" | "copilot" => rail_target_by_id("copilot_sdk"),
        "openaicompat" | "openaicompatible" | "openai" => rail_target_by_id("open_ai_compat"),
        "anthropic" => rail_target_by_id("anthropic"),
        "acpexternal" => {
            if current.provider == ProviderKind::AcpExternal {
                rail_target_for_bot(current)
            } else {
                rail_target_by_id("acp_opencode")
            }
        }
        _ => rail_target_by_id(input.trim()),
    }
}

/// Vault secret candidates for a rail, bot-specific key first (the same
/// pattern `resolve_provider` uses). ACP rails without a Vault key (the
/// Antigravity CLI authenticates via its own OAuth sign-in) yield only the
/// bot-specific candidate, and possibly none at all.
pub(crate) fn vault_candidates_for_target(target: &RailTarget, bot_id: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if !bot_id.trim().is_empty() {
        keys.push(format!("bot_{bot_id}"));
    }
    match target.kind {
        ProviderKind::TokenHarbor => {
            keys.push("tokenharbor_api_key".to_string());
            keys.push("tokenharbor".to_string());
        }
        ProviderKind::OpenAiCompat => {
            keys.push("openai_api_key".to_string());
            keys.push("openrouter_api_key".to_string());
            keys.push("deepseek_api_key".to_string());
            keys.push("openai".to_string());
        }
        ProviderKind::Anthropic => {
            keys.push("anthropic_api_key".to_string());
            keys.push("anthropic".to_string());
        }
        ProviderKind::CopilotSdk => {
            keys.push("github_copilot_token".to_string());
            keys.push("github_token".to_string());
        }
        ProviderKind::AcpExternal => {
            if target.rail_id == "acp_opencode" {
                keys.push("opencode_api_key".to_string());
            }
        }
    }
    keys
}

/// Stored provider spellings under which quota rows for a rail may exist:
/// the ProviderKind Debug name (written by the agent loop) and the rail id
/// (written by probes). Both must be read or windows appear to vanish.
fn provider_keys_for_rail(rail_id: &str) -> Vec<&'static str> {
    match rail_id {
        "token_harbor" => vec!["TokenHarbor", "token_harbor"],
        "copilot_sdk" => vec!["CopilotSdk", "copilot_sdk"],
        "acp_opencode" => vec!["AcpExternal", "acp_opencode"],
        "acp_antigravity" => vec!["acp_antigravity"],
        "open_ai_compat" => vec!["OpenAiCompat"],
        "anthropic" => vec!["Anthropic"],
        _ => Vec::new(),
    }
}

fn quota_is_exhausted(obs: &QuotaObservation) -> bool {
    if obs.remaining_percentage.is_some_and(|pct| pct <= 5.0) {
        return true;
    }
    matches!((obs.used, obs.size), (Some(used), Some(size)) if size > 0 && used >= size)
}

fn quota_has_room(obs: &QuotaObservation) -> bool {
    obs.is_unlimited
        || obs.remaining_percentage.is_some_and(|pct| pct > 5.0)
        || matches!((obs.used, obs.size), (Some(used), Some(size)) if used < size)
}

/// Provider config for a switched route: ACP preset from the target rail,
/// wire protocol preserved only when staying on TokenHarbor, working
/// directory preserved. Model-bound extras (effort, agent, args) are
/// dropped rather than carried onto a model that may reject them.
pub(crate) fn provider_config_for_target(
    target: &RailTarget,
    current: Option<ProviderConfig>,
) -> Option<ProviderConfig> {
    let cur = current.unwrap_or_default();
    Some(ProviderConfig {
        wire_protocol: if target.kind == ProviderKind::TokenHarbor {
            cur.wire_protocol
        } else {
            None
        },
        acp_preset: target.acp_preset,
        acp_command: None,
        acp_args: None,
        acp_agent: None,
        acp_effort: None,
        acp_sandbox: None,
        working_dir: cur.working_dir,
    })
}

/// The `<system-update type="route_switch">` announcement queued when a
/// route changes. Queued at the message tail like every other update; the
/// system prompt prefix is never modified.
pub(crate) fn route_switch_block(bot: &BotProfile, from_rail: &str, reason: &str) -> String {
    let to_rail = rail_target_for_bot(bot)
        .map(|t| t.rail_id)
        .unwrap_or("unknown");
    format!("<system-update type=\"route_switch\">model route switched ({reason}): rail {from_rail} -> {to_rail} provider={:?} model={} base_url={}. Applies from the next model call; system prompt prefix unchanged.</system-update>", bot.provider, bot.model, bot.base_url.as_deref().unwrap_or("(rail default)"))
}
