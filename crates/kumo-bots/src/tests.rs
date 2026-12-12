use kumo_proto::{BotRole, CreateBotRequest, EventKind};
use kumo_store::Db;
use tokio::sync::broadcast;

    use super::*;
    use kumo_proto::ProviderKind;

    #[tokio::test]
    async fn primary_handoff_updates_roles_and_emits_roster_event() {
        let db = Db::open_in_memory().unwrap();
        let (tx, mut rx) = broadcast::channel(32);
        let mgr = BotManager::new(db.clone(), tx);

        let prime = mgr
            .create_bot(CreateBotRequest {
                computer: None,
                name: "Kumo Prime".into(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: Some("http://localhost:11434/v1".into()),
                provider_config: None,
                system_prompt: "You are Kumo Prime, the primary assistant.".into(),
                is_primary: Some(true),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(DEFAULT_MAX_DELEGATION_DEPTH),
                appearance: None,
            })
            .await
            .unwrap();
        assert_eq!(prime.role, BotRole::Primary);
        assert!(prime.is_primary);

        let worker = mgr
            .create_bot(CreateBotRequest {
                computer: None,
                name: "Coder Worker".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-coder".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You write code.".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();
        assert_eq!(worker.role, BotRole::Worker);
        assert!(!worker.is_primary);

        // Drain earlier events
        while rx.try_recv().is_ok() {}

        let promoted = mgr.set_primary(&worker.id).await.unwrap();
        assert_eq!(promoted.role, BotRole::Primary);
        assert!(promoted.is_primary);

        let old_prime = mgr.get_bot(&prime.id).await.unwrap().unwrap();
        assert_eq!(old_prime.role, BotRole::Worker);
        assert!(!old_prime.is_primary);

        let ev = rx.recv().await.unwrap();
        assert!(matches!(ev.kind, EventKind::BotRosterUpdated { .. }));

        let roster_msg = format_roster_update(&mgr.list_bots().await.unwrap());
        assert!(roster_msg.contains("<system-update type=\"bot_roster\">"));
        assert!(roster_msg.contains("Coder Worker"));
    }

    #[tokio::test]
    async fn delegation_depth_limit_rejects_above_max_depth() {
        let db = Db::open_in_memory().unwrap();
        let (tx, _rx) = broadcast::channel(16);
        let mgr = BotManager::new(db, tx);

        let prime = mgr
            .create_bot(CreateBotRequest {
                computer: None,
                name: "Kumo Prime".into(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: Some("http://localhost:11434/v1".into()),
                provider_config: None,
                system_prompt: "You are Kumo Prime, the primary assistant.".into(),
                is_primary: Some(true),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(DEFAULT_MAX_DELEGATION_DEPTH),
                appearance: None,
            })
            .await
            .unwrap();
        let worker = mgr
            .create_bot(CreateBotRequest {
                computer: None,
                name: "Researcher".into(),
                role: Some(BotRole::Worker),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "Research".into(),
                is_primary: Some(false),
                enabled_plugins: None,
                max_delegation_depth: Some(3),
                appearance: None,
            })
            .await
            .unwrap();

        assert_eq!(validate_delegation(&prime, &worker, 0).unwrap(), 1);
        assert_eq!(validate_delegation(&prime, &worker, 2).unwrap(), 3);
        let err = validate_delegation(&prime, &worker, 3).unwrap_err();
        assert!(matches!(
            err,
            BotError::DelegationDepthExceeded {
                depth: 4,
                max_depth: 3
            }
        ));

        let self_err = validate_delegation(&prime, &prime, 0).unwrap_err();
        assert!(matches!(self_err, BotError::SelfDelegation(_)));
    }

    #[tokio::test]
    async fn ensure_default_primary_returns_none_on_empty_database() {
        let db = Db::open_in_memory().unwrap();
        let (tx, _rx) = broadcast::channel(16);
        let mgr = BotManager::new(db, tx);

        // No implicit bot creation: an empty database stays empty.
        let primary = mgr.ensure_default_primary().await.unwrap();
        assert!(primary.is_none());
        assert!(mgr.list_bots().await.unwrap().is_empty());
    }
