//! Per-bot decision backend wiring for computer use (Computer Engine v2).
//!
//! The decision layer answers three narrow closed-set question shapes and
//! never plans or approves. Two rules are enforced here, at the only place the
//! daemon constructs a backend:
//!
//! 1. **Default off.** `bot.computer.decision` is opt-in; a bot whose config is
//!    missing, disabled or incomplete ([`ComputerDecisionConfig::is_usable`])
//!    gets the network-free [`LocalHeuristic`]. Nothing is asked of the
//!    Decisions API on its behalf.
//! 2. **No key, no client.** The network backend is built only when the Vault
//!    really holds the configured key. A blank or missing key keeps the
//!    heuristic, so a half-configured bot never sends a request that can only
//!    fail.
//!
//! The backend is resolved from the **live** bot row every time a computer
//! turn starts ([`install_for_bot`]), so enabling the layer takes effect on the
//! next turn instead of at the next daemon restart.

use std::sync::Arc;

use kumo_agent::AgentLoop;
use kumo_computer::decider::{DeciderBackend, GeminiDecisions, LocalHeuristic};
use kumo_proto::ComputerDecisionConfig;
use kumo_provider::decisions::DecisionClient;
use kumo_security::Vault;
use kumo_store::Db;

/// Name the daemon reports for "no decision model is involved".
pub const LOCAL_BACKEND: &str = "local_heuristic";

/// Build the decision backend for one bot's live configuration.
///
/// Never performs a network call: constructing [`GeminiDecisions`] only wraps
/// the client, and the client itself fails closed on a blank key.
pub fn backend_for(
    vault: &Vault,
    decision: Option<&ComputerDecisionConfig>,
) -> Arc<dyn DeciderBackend> {
    let Some(config) = decision.filter(|config| config.is_usable()) else {
        return Arc::new(LocalHeuristic);
    };
    match vault.get_secret(&config.vault_key) {
        Ok(Some(key)) if !key.trim().is_empty() => Arc::new(GeminiDecisions::new(
            DecisionClient::new(key).with_model(config.model.clone()),
            config.threshold(),
        )),
        Ok(_) => {
            tracing::debug!(
                backend = LOCAL_BACKEND,
                vault_key = %config.vault_key,
                "decision layer is enabled but the Vault holds no key; keeping the local heuristic"
            );
            Arc::new(LocalHeuristic)
        }
        Err(err) => {
            // Never echo the key or its value; the error names the vault only.
            tracing::warn!(
                backend = LOCAL_BACKEND,
                vault_key = %config.vault_key,
                error = %err,
                "Vault refused the decision key; keeping the local heuristic"
            );
            Arc::new(LocalHeuristic)
        }
    }
}

/// Resolve and install the backend for one bot on the shared agent loop.
///
/// Returns the installed backend's name so the caller can log it; a bot that
/// is gone or unreadable keeps the previously installed backend instead of
/// silently dropping the layer.
pub async fn install_for_bot(
    agent_loop: &AgentLoop,
    db: &Db,
    vault: &Vault,
    bot_id: &str,
) -> Option<&'static str> {
    let bot = match db.get_bot(bot_id).await {
        Ok(Some(bot)) => bot,
        Ok(None) => {
            tracing::warn!(bot_id = %bot_id, "cannot wire the decider: bot not found");
            return None;
        }
        Err(err) => {
            tracing::warn!(bot_id = %bot_id, error = %err, "cannot wire the decider: bot read failed");
            return None;
        }
    };
    let backend = backend_for(vault, bot.computer.decision.as_ref());
    let name = backend.name();
    agent_loop.set_decider_for_bot(bot_id, Some(backend));
    tracing::debug!(bot_id = %bot_id, decider = %name, "decision backend wired");
    Some(name)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use kumo_proto::SetVaultKeyRequest;

    fn temp_vault(label: &str) -> (Vault, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kumod_decider_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&root).unwrap();
        let vault = Vault::open(root.join("vault.json"), Some("decider-test-key")).unwrap();
        (vault, root)
    }

    fn usable(enabled: bool) -> ComputerDecisionConfig {
        ComputerDecisionConfig {
            enabled,
            ..ComputerDecisionConfig::default()
        }
    }

    #[test]
    fn a_bot_without_a_usable_config_never_gets_the_network_backend() {
        let (vault, root) = temp_vault("off");
        // No config at all (the default) and a disabled config.
        assert_eq!(backend_for(&vault, None).name(), LOCAL_BACKEND);
        assert_eq!(backend_for(&vault, Some(&usable(false))).name(), LOCAL_BACKEND);

        // Enabled but incomplete: a blank model or key name is unusable.
        let blank_model = ComputerDecisionConfig {
            enabled: true,
            model: "   ".to_string(),
            ..ComputerDecisionConfig::default()
        };
        assert!(!blank_model.is_usable());
        assert_eq!(backend_for(&vault, Some(&blank_model)).name(), LOCAL_BACKEND);
        let blank_key = ComputerDecisionConfig {
            enabled: true,
            vault_key: "  ".to_string(),
            ..ComputerDecisionConfig::default()
        };
        assert!(!blank_key.is_usable());
        assert_eq!(backend_for(&vault, Some(&blank_key)).name(), LOCAL_BACKEND);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_usable_config_without_a_stored_key_stays_local() {
        let (vault, root) = temp_vault("nokey");
        let config = usable(true);
        assert!(config.is_usable());
        assert_eq!(backend_for(&vault, Some(&config)).name(), LOCAL_BACKEND);

        // A key stored under another name is not this bot's key.
        vault
            .set_secret(SetVaultKeyRequest {
                key_name: "someone_else".to_string(),
                secret_value: "AIza-not-this-bots-key".to_string(),
                provider_hint: Some("gemini".to_string()),
            })
            .unwrap();
        assert_eq!(backend_for(&vault, Some(&config)).name(), LOCAL_BACKEND);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_stored_key_builds_the_network_backend_with_the_configured_gate() {
        let (vault, root) = temp_vault("key");
        let config = ComputerDecisionConfig {
            enabled: true,
            threshold_pct: 70,
            model: "gemini-decision-1".to_string(),
            ..ComputerDecisionConfig::default()
        };
        vault
            .set_secret(SetVaultKeyRequest {
                key_name: config.vault_key.clone(),
                secret_value: "AIza-test-key".to_string(),
                provider_hint: Some("gemini".to_string()),
            })
            .unwrap();

        let backend = backend_for(&vault, Some(&config));
        assert_eq!(backend.name(), "gemini_decisions");
        assert!(
            (backend.threshold() - 0.70).abs() < 1e-6,
            "the bot's own confidence gate is used, got {}",
            backend.threshold()
        );

        // The local default carries the shared gate, not a per-bot override.
        assert!(
            (backend_for(&vault, None).threshold()
                - kumo_computer::decider::DEFAULT_DECIDER_THRESHOLD)
                .abs()
                < 1e-6
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_blank_stored_key_is_not_a_key() {
        let (vault, root) = temp_vault("blank");
        let config = usable(true);
        // The Vault refuses an empty secret outright; the constructor must
        // still treat "no usable key" as "stay local".
        assert!(vault
            .set_secret(SetVaultKeyRequest {
                key_name: config.vault_key.clone(),
                secret_value: String::new(),
                provider_hint: None,
            })
            .is_err());
        assert_eq!(backend_for(&vault, Some(&config)).name(), LOCAL_BACKEND);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn installing_decider_for_bot_b_does_not_overwrite_bot_a() {
        let (vault, root) = temp_vault("two_bots");
        let db = Db::open_in_memory().unwrap();
        let (event_tx, _) = tokio::sync::broadcast::channel(16);
        let approval_gate = kumo_security::ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let plugins_dir = root.join("plugins");
        let workspace_dir = root.join("workspace");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        std::fs::create_dir_all(&workspace_dir).unwrap();
        let plugin_manager = kumo_hooks::PluginManager::new(
            &plugins_dir,
            db.clone(),
            vault.clone(),
            approval_gate.clone(),
            event_tx.clone(),
        );
        let memory = kumo_memory::MemoryEngine::new(
            db.clone(),
            plugin_manager.clone(),
            event_tx.clone(),
            kumo_memory::MemoryConfig::default(),
        );
        let bot_manager = kumo_bots::BotManager::new(db.clone(), event_tx.clone());
        let agent_loop = AgentLoop::new(
            db.clone(),
            vault.clone(),
            approval_gate,
            plugin_manager,
            memory,
            bot_manager.clone(),
            event_tx,
            workspace_dir,
            kumo_agent::AgentConfig::default(),
        );

        let bot_a_config = ComputerDecisionConfig {
            enabled: true,
            threshold_pct: 70,
            model: "gemini-decision-1".to_string(),
            vault_key: "bot_a_decision_key".to_string(),
        };
        vault
            .set_secret(SetVaultKeyRequest {
                key_name: bot_a_config.vault_key.clone(),
                secret_value: "AIza-bot-a-key".to_string(),
                provider_hint: Some("gemini".to_string()),
            })
            .unwrap();

        let bot_a = bot_manager
            .create_bot(kumo_proto::CreateBotRequest {
                name: "Bot A".to_string(),
                role: Some(kumo_proto::BotRole::Primary),
                provider: kumo_proto::ProviderKind::OpenAiCompat,
                model: "test-v1".to_string(),
                base_url: None,
                provider_config: None,
                system_prompt: "Bot A".to_string(),
                is_primary: Some(true),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(1),
                appearance: None,
                computer: Some(kumo_proto::ComputerConfig {
                    decision: Some(bot_a_config),
                    ..Default::default()
                }),
            })
            .await
            .unwrap();

        let bot_b = bot_manager
            .create_bot(kumo_proto::CreateBotRequest {
                name: "Bot B".to_string(),
                role: Some(kumo_proto::BotRole::Worker),
                provider: kumo_proto::ProviderKind::OpenAiCompat,
                model: "test-v1".to_string(),
                base_url: None,
                provider_config: None,
                system_prompt: "Bot B".to_string(),
                is_primary: Some(false),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(1),
                appearance: None,
                computer: Some(kumo_proto::ComputerConfig {
                    decision: None,
                    ..Default::default()
                }),
            })
            .await
            .unwrap();

        assert_eq!(
            install_for_bot(&agent_loop, &db, &vault, &bot_a.id).await,
            Some("gemini_decisions")
        );
        assert_eq!(
            install_for_bot(&agent_loop, &db, &vault, &bot_b.id).await,
            Some(LOCAL_BACKEND)
        );

        let decider_a = agent_loop.decider_for_bot(&bot_a.id);
        let decider_b = agent_loop.decider_for_bot(&bot_b.id);
        assert_eq!(decider_a.name(), "gemini_decisions");
        assert!((decider_a.threshold() - 0.70).abs() < 1e-6);
        assert_eq!(decider_b.name(), LOCAL_BACKEND);

        let _ = std::fs::remove_dir_all(root);
    }
}
