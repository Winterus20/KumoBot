//! Host quota-exhaustion rerouting for external rails, plus the static rail
//! catalog (`RailTarget` rows) and quota/rail resolution helpers.

use super::control::BotRoute;
use super::AgentLoop;
use kumo_proto::{AcpPreset, BotProfile, ProviderConfig, ProviderKind};
use kumo_provider::catalog::{
    CLINE_API_BASE_URL, COMMANDCODE_API_BASE_URL, KILOCODE_BASE_URL, OPENROUTER_BASE_URL,
    XAI_GROK_BASE_URL,
};
use kumo_provider::{
    is_external_provider, vault_key_for_openai_base, DEFAULT_ANTHROPIC_BASE_URL,
    DEFAULT_OPENAI_BASE_URL, TOKENHARBOR_OPENAI_BASE_URL,
};
use kumo_store::QuotaObservation;
use std::collections::HashMap;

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
    pub(crate) async fn host_reroute_if_exhausted(
        &self,
        bot_id: &str,
        bot: BotProfile,
    ) -> BotProfile {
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
            // An API rail without a catalog default model ("auto") cannot be
            // a host-reroute target: routeing onto it would send the literal
            // model "auto" at an HTTP API. "auto" is only meaningful when the
            // caller supplies a real model (switch_model). ACP/Codex/Copilot
            // "auto" rows are runtime-managed aliases and are unaffected.
            if target.default_model == "auto"
                && matches!(
                    target.kind,
                    ProviderKind::TokenHarbor
                        | ProviderKind::OpenAiCompat
                        | ProviderKind::Anthropic
                )
            {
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
            // a keyless API rail eligible.) Codex also authenticates
            // outside the Vault (ADR 0006), but its rail is only up when
            // the binary exists and the user signed in (MAJOR-6).
            let connected = match target.kind {
                ProviderKind::AcpExternal | ProviderKind::CopilotSdk => true,
                ProviderKind::CodexAppServer => codex_rail_available(),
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
            if let Some(warning) = self
                .verify_switch_model_listed(target, &routed.model, secret.as_deref())
                .await
            {
                tracing::warn!(
                    bot_id = %bot_id,
                    rail = target.rail_id,
                    model = %routed.model,
                    %warning,
                    "quota reroute target model not in live list"
                );
            }
            // Provenance is the DB profile at reroute time, not `bot`
            // (which may already carry a live route overlay applied in
            // `prepare_turn`) and never the mutated `routed` copy. A load
            // failure falls back to the incoming bot snapshot. The fallback
            // snapshot may already carry that overlay, so the recorded
            // provenance may equal the overlay's routing instead of the DB
            // routing; the next DB write then reads as a routing divergence
            // and drops this route early (conservative, but logged below
            // instead of silent).
            let provenance_source = match self.inner.db.get_bot(bot_id).await {
                Ok(Some(db_bot)) => db_bot,
                Ok(None) => {
                    tracing::warn!(
                        bot_id = %bot_id,
                        "get_bot returned no profile at reroute time; falling back to the \
                         incoming bot snapshot for route provenance (it may carry a route \
                         overlay, so this route may drop early at the next DB write)"
                    );
                    bot.clone()
                }
                Err(err) => {
                    tracing::warn!(
                        bot_id = %bot_id,
                        error = ?err,
                        "get_bot failed at reroute time; falling back to the incoming bot \
                         snapshot for route provenance (it may carry a route overlay, so \
                         this route may drop early at the next DB write)"
                    );
                    bot.clone()
                }
            };
            self.set_bot_route(
                bot_id,
                BotRoute::with_provenance(routed.clone(), &provenance_source),
            );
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
    pub(crate) async fn latest_quota_observations_for_rail(
        &self,
        rail_id: &str,
    ) -> Vec<QuotaObservation> {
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

/// Availability of the Codex rail for reroute/switch acceptance (MAJOR-6).
///
/// The catalog card only reads Ready when the binary exists and the user's
/// own `codex login` succeeded (ADR 0006 — the Vault never holds a Codex
/// token), so the acceptance paths gate on the same two probes instead of
/// treating the rail as unconditionally connected.
pub(crate) fn codex_rail_available() -> bool {
    codex_rail_available_from_probes(
        kumo_provider::resolve_cli_binary("codex").is_some(),
        kumo_provider::auth_probe::codex_signed_in(),
    )
}

/// Pure AND of the two Codex availability probes (MAJOR-6), split out so
/// the acceptance rule is unit-testable without the host's CLI state.
pub(crate) fn codex_rail_available_from_probes(bin_present: bool, signed_in: bool) -> bool {
    bin_present && signed_in
}

/// Static catalog row for one rail.
///
/// One table drives `switch_model` validation, the host exhaustion reroute
/// and catalog-default base URLs, so the three can never disagree about
/// what a rail id means. Ids and base URLs mirror the live provider
/// catalog (`kumo_provider::build_provider_catalog`); `default_model`
/// mirrors the catalog default where one exists — the ACP and Copilot
/// rails carry `Some("auto")` there and mirror it here, while Codex
/// alone in that group carries `None`, so its row also says "auto":
/// the runtime-managed alias that `verify_switch_model_listed`
/// bypasses instead of searching a live list (MINOR-8). For API rails
/// without a catalog default model the "auto" row is valid only for
/// `switch_model`, where the caller supplies a real model; such a rail
/// must never be a host-reroute target (see the guard in
/// `host_reroute_if_exhausted`). The live catalog itself is not built per
/// switch because building it probes CLIs and the network, which a tool
/// call must not do. The catalog's `openrouter_ori` card is deliberately
/// absent: it is an info-only meta entry (always unavailable, no preset),
/// not a runnable rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RailTarget {
    pub(crate) rail_id: &'static str,
    pub(crate) kind: ProviderKind,
    pub(crate) acp_preset: Option<AcpPreset>,
    pub(crate) default_base_url: Option<&'static str>,
    pub(crate) default_model: &'static str,
}

pub(crate) const ALL_RAIL_TARGETS: &[RailTarget] = &[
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
        rail_id: "codex_appserver",
        kind: ProviderKind::CodexAppServer,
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
    RailTarget {
        rail_id: "openrouter",
        kind: ProviderKind::OpenAiCompat,
        acp_preset: None,
        default_base_url: Some(OPENROUTER_BASE_URL),
        default_model: "openrouter/free",
    },
    RailTarget {
        rail_id: "kilocode",
        kind: ProviderKind::OpenAiCompat,
        acp_preset: None,
        default_base_url: Some(KILOCODE_BASE_URL),
        default_model: "auto",
    },
    RailTarget {
        rail_id: "xai_grok_api",
        kind: ProviderKind::OpenAiCompat,
        acp_preset: None,
        default_base_url: Some(XAI_GROK_BASE_URL),
        default_model: "grok-4.7",
    },
    RailTarget {
        rail_id: "cline_api",
        kind: ProviderKind::OpenAiCompat,
        acp_preset: None,
        default_base_url: Some(CLINE_API_BASE_URL),
        default_model: "auto",
    },
    RailTarget {
        rail_id: "commandcode_api",
        kind: ProviderKind::OpenAiCompat,
        acp_preset: None,
        default_base_url: Some(COMMANDCODE_API_BASE_URL),
        default_model: "auto",
    },
    RailTarget {
        rail_id: "acp_commandcode",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::CommandCode),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "cline",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::Cline),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "acp_claude_code",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::ClaudeCode),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "acp_kilocode",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::KiloCode),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "acp_grok",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::Grok),
        default_base_url: None,
        default_model: "auto",
    },
    RailTarget {
        rail_id: "cursor_acp",
        kind: ProviderKind::AcpExternal,
        acp_preset: Some(AcpPreset::Cursor),
        default_base_url: None,
        default_model: "auto",
    },
];

fn rail_target_by_id(rail_id: &str) -> Option<RailTarget> {
    ALL_RAIL_TARGETS
        .iter()
        .find(|t| t.rail_id == rail_id)
        .copied()
}

/// Host portion of a URL-ish base string, for debug logging only:
/// `None` when there is no scheme or the authority is empty.
fn url_host(base: &str) -> Option<&str> {
    let authority = base.split_once("://")?.1;
    let authority = authority.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = host_port.split(':').next()?;
    (!host.is_empty()).then_some(host)
}

/// The catalog target describing a bot's current route, if it has one.
pub(crate) fn rail_target_for_bot(bot: &BotProfile) -> Option<RailTarget> {
    match bot.provider {
        ProviderKind::TokenHarbor => rail_target_by_id("token_harbor"),
        ProviderKind::CopilotSdk => rail_target_by_id("copilot_sdk"),
        ProviderKind::CodexAppServer => rail_target_by_id("codex_appserver"),
        ProviderKind::OpenAiCompat => {
            // All OpenAI-compat rails share one kind, so the base URL host
            // decides which catalog rail this bot is on (host-based and
            // scheme/port-insensitive via `vault_key_for_openai_base`).
            // Unknown/custom hosts, a missing base URL, and the
            // OpenAI/TokenHarbor hosts keep the historical generic rail:
            // a TokenHarbor-hosted OpenAI-compat bot deliberately stays
            // generic here (the token_harbor rail is the TokenHarbor kind).
            let base = bot
                .base_url
                .as_deref()
                .map(str::trim)
                .filter(|base| !base.is_empty());
            let key = base.and_then(vault_key_for_openai_base);
            // Unknown-but-parseable hosts keep the generic rail; log once
            // per resolution at debug so a mistyped host is diagnosable
            // without spamming on missing/invalid base URLs.
            if key.is_none() {
                if let Some(host) = base.and_then(url_host) {
                    tracing::debug!(host = %host, "OpenAI-compat base_url host matches no known rail; using generic open_ai_compat rail");
                }
            }
            match key {
                Some("openrouter_api_key") => rail_target_by_id("openrouter"),
                Some("kilocode_api_key") => rail_target_by_id("kilocode"),
                Some("xai_api_key") => rail_target_by_id("xai_grok_api"),
                Some("cline_api_key") => rail_target_by_id("cline_api"),
                Some("commandcode_api_key") => rail_target_by_id("commandcode_api"),
                _ => rail_target_by_id("open_ai_compat"),
            }
        }
        ProviderKind::Anthropic => rail_target_by_id("anthropic"),
        ProviderKind::AcpExternal => {
            let preset = bot
                .provider_config
                .as_ref()
                .and_then(|c| c.acp_preset)
                .unwrap_or(AcpPreset::OpenCode);
            match preset {
                AcpPreset::OpenCode => rail_target_by_id("acp_opencode"),
                AcpPreset::Antigravity => rail_target_by_id("acp_antigravity"),
                AcpPreset::CommandCode => rail_target_by_id("acp_commandcode"),
                AcpPreset::Cline => rail_target_by_id("cline"),
                AcpPreset::ClaudeCode => rail_target_by_id("acp_claude_code"),
                AcpPreset::KiloCode => rail_target_by_id("acp_kilocode"),
                AcpPreset::Grok => rail_target_by_id("acp_grok"),
                AcpPreset::Cursor => rail_target_by_id("cursor_acp"),
                // Custom-preset bots have no catalog rail: falling back
                // to OpenCode would silently drop their `acp_command`.
                // Callers treat `None` as no-rail (host reroute keeps the
                // bot, route announcements say "unknown", model-only
                // switches error honestly).
                AcpPreset::Custom => None,
            }
        }
    }
}

/// Parses a `switch_model` provider argument: a rail id, a ProviderKind
/// name (Debug or snake_case), or a close alias. Case and separators are
/// ignored so `TokenHarbor`, `token_harbor` and `tokenharbor` agree.
///
/// Bare-brand rule: when a brand maps to a single catalog id, the bare
/// brand means that id ("kilocode" is the API rail id, "cline" is the ACP
/// rail id). When a brand has both an API and an ACP/CLI rail, the bare
/// brand means the CLI/ACP one ("grok", "commandcode"); the API rail is
/// spelled with an `api` suffix (clineapi, grokapi, commandcodeapi).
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
        "codexappserver" | "codex" => rail_target_by_id("codex_appserver"),
        "openaicompat" | "openaicompatible" | "openai" => rail_target_by_id("open_ai_compat"),
        "anthropic" => rail_target_by_id("anthropic"),
        "openrouter" => rail_target_by_id("openrouter"),
        "kilocode" => rail_target_by_id("kilocode"),
        "kilo" => rail_target_by_id("acp_kilocode"),
        "acpkilocode" | "kilocodeacp" | "kiloacp" => rail_target_by_id("acp_kilocode"),
        "cline" => rail_target_by_id("cline"),
        "clineapi" => rail_target_by_id("cline_api"),
        "acpcline" | "clineacp" => rail_target_by_id("cline"),
        "commandcode" => rail_target_by_id("acp_commandcode"),
        "commandcodeapi" => rail_target_by_id("commandcode_api"),
        "acpcommandcode" | "commandcodeacp" | "cmdc" => rail_target_by_id("acp_commandcode"),
        "grok" => rail_target_by_id("acp_grok"),
        "acpgrok" | "grokacp" | "grokbuild" => rail_target_by_id("acp_grok"),
        "xai" | "xaiapi" | "grokapi" | "xaigrokapi" => rail_target_by_id("xai_grok_api"),
        "cursor" | "cursoragent" | "acpcursor" | "cursoracp" => rail_target_by_id("cursor_acp"),
        "claude" | "claudecode" | "acpclaudecode" | "claudeacp" => {
            rail_target_by_id("acp_claude_code")
        }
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
///
/// Rail id wins first: each dedicated API rail tries only its own key (the
/// B2 bearer-leak direction — a rail's credential must never travel to
/// another rail's host). The `open_ai_compat` rail likewise tries only
/// its own keys: model verification runs before approval, so a foreign
/// bearer (e.g. an OpenRouter key) must never be sent to the OpenAI
/// host just because it happens to be stored (B2).
pub(crate) fn vault_candidates_for_target(target: &RailTarget, bot_id: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if !bot_id.trim().is_empty() {
        keys.push(format!("bot_{bot_id}"));
    }
    match target.rail_id {
        "token_harbor" => {
            keys.push("tokenharbor_api_key".to_string());
            keys.push("tokenharbor".to_string());
            return keys;
        }
        "openrouter" => {
            keys.push("openrouter_api_key".to_string());
            return keys;
        }
        "kilocode" => {
            keys.push("kilocode_api_key".to_string());
            return keys;
        }
        "xai_grok_api" => {
            keys.push("xai_api_key".to_string());
            return keys;
        }
        "cline_api" => {
            keys.push("cline_api_key".to_string());
            return keys;
        }
        "commandcode_api" => {
            keys.push("commandcode_api_key".to_string());
            return keys;
        }
        _ => {}
    }
    match target.kind {
        ProviderKind::TokenHarbor => {
            keys.push("tokenharbor_api_key".to_string());
            keys.push("tokenharbor".to_string());
        }
        ProviderKind::OpenAiCompat => {
            // Only the generic `open_ai_compat` rail reaches here (every
            // dedicated OpenAI-compat rail returned above): its own keys
            // only, never OpenRouter/DeepSeek keys (B2, see doc above).
            keys.push("openai_api_key".to_string());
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
        ProviderKind::CodexAppServer => {}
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
/// New rails read only their own rail-id spelling (the Antigravity
/// precedent): the generic Debug spellings ("OpenAiCompat", "AcpExternal")
/// are shared across rails and would cross-match another rail's windows.
/// `acp_opencode` follows the new-rails rule too: its agent-reported rows
/// are now written under the rail id, and the shared "AcpExternal"
/// spelling mixed every preset's rows together, so it is no longer read.
///
/// Conscious scope: `quota_probe` only emits probes for token_harbor,
/// acp_opencode, acp_antigravity and copilot_sdk; the newer API rails
/// produce no quota observations (API-key bots write none), so host
/// reroute can never target them. Parity covers switch/identity/
/// mapping only, not quota coverage.
fn provider_keys_for_rail(rail_id: &str) -> Vec<&'static str> {
    match rail_id {
        "token_harbor" => vec!["TokenHarbor", "token_harbor"],
        "copilot_sdk" => vec!["CopilotSdk", "copilot_sdk"],
        "codex_appserver" => vec!["CodexAppServer", "codex_appserver"],
        "acp_opencode" => vec!["acp_opencode"],
        "acp_antigravity" => vec!["acp_antigravity"],
        "open_ai_compat" => vec!["OpenAiCompat"],
        "anthropic" => vec!["Anthropic"],
        "openrouter" => vec!["openrouter"],
        "kilocode" => vec!["kilocode"],
        "xai_grok_api" => vec!["xai_grok_api"],
        "cline_api" => vec!["cline_api"],
        "commandcode_api" => vec!["commandcode_api"],
        "acp_commandcode" => vec!["acp_commandcode"],
        "cline" => vec!["cline"],
        "acp_claude_code" => vec!["acp_claude_code"],
        "acp_kilocode" => vec!["acp_kilocode"],
        "acp_grok" => vec!["acp_grok"],
        "cursor_acp" => vec!["cursor_acp"],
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
        acp_isolated_profile: cur.acp_isolated_profile,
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
