use super::*;

#[tokio::test]
async fn wal_mode_and_foreign_keys_enabled_on_file_db() {
    let temp_dir = std::env::temp_dir().join(format!("kumo_store_wal_{}", Uuid::new_v4().simple()));
    let db_path = temp_dir.join("kumo.db");
    let db = Db::open(&db_path).unwrap();

    let (journal_mode, fk): (String, i64) = db
        .call(|conn| {
            let jm: String = conn.query_row("PRAGMA journal_mode;", [], |r| r.get(0))?;
            let fk: i64 = conn.query_row("PRAGMA foreign_keys;", [], |r| r.get(0))?;
            Ok((jm, fk))
        })
        .await
        .unwrap();

    assert_eq!(journal_mode.to_lowercase(), "wal");
    assert_eq!(fk, 1);

    drop(db);
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn bots_and_primary_switching_crud() {
    let db = Db::open_in_memory().unwrap();
    let b1 = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Bot A".into(),
            role: Some(BotRole::Primary),
            provider: ProviderKind::OpenAiCompat,
            model: "gpt-4o".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "A".into(),
            is_primary: Some(true),
            enabled_plugins: None,
            max_delegation_depth: None,
            appearance: None,
        })
        .await
        .unwrap();

    let b2 = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Bot B".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-1".into(),
            base_url: Some("http://localhost:11434/v1".into()),
            provider_config: None,
            system_prompt: "B".into(),
            is_primary: Some(true),
            enabled_plugins: None,
            max_delegation_depth: Some(2),
            appearance: None,
        })
        .await
        .unwrap();

    let primary = db.get_primary_bot().await.unwrap().unwrap();
    assert_eq!(primary.id, b2.id);

    let b1_after = db.get_bot(&b1.id).await.unwrap().unwrap();
    assert!(!b1_after.is_primary);

    let back = db.set_primary_bot(&b1.id).await.unwrap().unwrap();
    assert!(back.is_primary);
    assert!(!db.get_bot(&b2.id).await.unwrap().unwrap().is_primary);
    assert_eq!(db.list_bots().await.unwrap().len(), 2);
}

#[tokio::test]
async fn update_bot_switches_provider_and_clears_stale_fields() {
    let db = Db::open_in_memory().unwrap();
    let created = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Switcher".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::TokenHarbor,
            model: "deepseek-v4.1-flash:free".into(),
            base_url: Some("https://tokenharbor.ai/v1".into()),
            provider_config: Some(ProviderConfig {
                wire_protocol: Some(kumo_proto::WireProtocol::OpenAi),
                ..Default::default()
            }),
            system_prompt: "Switch cleanly.".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(1),
            appearance: None,
        })
        .await
        .unwrap();

    assert_eq!(
        created.base_url.as_deref(),
        Some("https://tokenharbor.ai/v1")
    );
    assert!(created.provider_config.is_some());

    // Switching provider without explicit base_url / provider_config clears stale values.
    let switched_anthropic = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                name: None,
                role: None,
                provider: Some(ProviderKind::Anthropic),
                model: Some("claude-sonnet-4-20250514".into()),
                base_url: None,
                provider_config: None,
                system_prompt: None,
                is_primary: None,
                enabled_plugins: None,
                max_delegation_depth: None,
                appearance: None,
            },
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(switched_anthropic.provider, ProviderKind::Anthropic);
    assert_eq!(switched_anthropic.base_url, None);
    assert_eq!(switched_anthropic.provider_config, None);

    // Switching to ACP with explicit provider_config and blank base_url stores clean ACP state.
    let switched_acp = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                name: None,
                role: None,
                provider: Some(ProviderKind::AcpExternal),
                model: Some("auto".into()),
                base_url: Some("   ".into()),
                provider_config: Some(ProviderConfig {
                    acp_preset: Some(kumo_proto::AcpPreset::OpenCode),
                    ..Default::default()
                }),
                system_prompt: None,
                is_primary: None,
                enabled_plugins: None,
                max_delegation_depth: None,
                appearance: None,
            },
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(switched_acp.provider, ProviderKind::AcpExternal);
    assert_eq!(switched_acp.base_url, None);
    assert_eq!(
        switched_acp
            .provider_config
            .as_ref()
            .and_then(|c| c.acp_preset),
        Some(kumo_proto::AcpPreset::OpenCode)
    );
}

#[tokio::test]
async fn bot_appearance_defaults_to_empty_and_round_trips() {
    let db = Db::open_in_memory().unwrap();
    let created = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Looker".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-model".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "hi".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(1),
            appearance: None,
        })
        .await
        .unwrap();
    assert_eq!(created.appearance, BotAppearance::default());

    let updated = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                appearance: Some(BotAppearance {
                    body_id: "cloud".into(),
                    hue: Some(145),
                    custom_color: None,
                    mood: Some("happy".into()),
                    image_data_url: None,
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.appearance.body_id, "cloud");
    assert_eq!(updated.appearance.hue, Some(145));
    assert_eq!(updated.appearance.mood.as_deref(), Some("happy"));

    let fetched = db.get_bot(&created.id).await.unwrap().unwrap();
    assert_eq!(fetched.appearance, updated.appearance);
}

#[tokio::test]
async fn bot_appearance_rejects_unknown_body_hue_mood_and_oversized_image() {
    let db = Db::open_in_memory().unwrap();
    let created = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Guard".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-model".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "hi".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(1),
            appearance: None,
        })
        .await
        .unwrap();

    let err = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                appearance: Some(BotAppearance {
                    body_id: "not-a-body".into(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

    let err = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                appearance: Some(BotAppearance {
                    body_id: "cloud".into(),
                    hue: Some(7),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

    let err = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                appearance: Some(BotAppearance {
                    body_id: "cloud".into(),
                    mood: Some("angry".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

    let huge = format!(
        "data:image/png;base64,{}",
        "A".repeat(APPEARANCE_IMAGE_MAX_CHARS)
    );
    let err = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                appearance: Some(BotAppearance {
                    body_id: "cloud".into(),
                    image_data_url: Some(huge),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

    let ok = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                appearance: Some(BotAppearance {
                    body_id: "rocket".into(),
                    hue: Some(15),
                    custom_color: Some("#A1B2C3".into()),
                    mood: Some("neutral".into()),
                    image_data_url: Some("data:image/png;base64,aaa".into()),
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ok.appearance.body_id, "rocket");
    assert_eq!(
        ok.appearance.image_data_url.as_deref(),
        Some("data:image/png;base64,aaa")
    );
    assert_eq!(ok.appearance.custom_color.as_deref(), Some("#a1b2c3"));
}

#[tokio::test]
async fn bot_appearance_rejects_invalid_custom_color() {
    let db = Db::open_in_memory().unwrap();
    let created = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Tint".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-model".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "hi".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(1),
            appearance: None,
        })
        .await
        .unwrap();
    for bad in ["red", "#12345", "#1234567", "123456", "#gggggg"] {
        let err = db
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    computer: None,
                    appearance: Some(BotAppearance {
                        custom_color: Some(bad.into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Validation(_)),
            "{bad}: got {err:?}"
        );
    }
    let ok = db
        .update_bot(
            &created.id,
            UpdateBotRequest {
                computer: None,
                appearance: Some(BotAppearance {
                    custom_color: Some("  #00FF7F ".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ok.appearance.custom_color.as_deref(), Some("#00ff7f"));
}

#[tokio::test]
async fn archive_bot_excludes_from_list_and_hard_delete_removes_everything() {
    let db = Db::open_in_memory().unwrap();
    let primary = setup_bot(&db).await;
    let worker = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Archived Worker".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::Anthropic,
            model: "claude-sonnet-4-20250514".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "You are a worker.".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(3),
            appearance: None,
        })
        .await
        .unwrap();
    let first = append_text(&db, &worker.id, MessageRole::User, "arsiv mesaj bir", 3).await;
    append_text(
        &db,
        &worker.id,
        MessageRole::Assistant,
        "arsiv mesaj iki",
        3,
    )
    .await;
    let memory = db
        .add_memory(NewMemory {
            id: None,
            bot_id: worker.id.clone(),
            scope: "user".into(),
            kind: "fact".into(),
            content: "silinecek hafiza".into(),
        })
        .await
        .unwrap();

    // Primary bot cannot be archived or hard-deleted.
    assert!(matches!(
        db.archive_bot(&primary.id).await.unwrap_err(),
        StoreError::CannotDeletePrimary(_)
    ));
    assert!(matches!(
        db.hard_delete_bot(&primary.id).await.unwrap_err(),
        StoreError::CannotDeletePrimary(_)
    ));
    assert!(db.get_bot(&primary.id).await.unwrap().is_some());

    // Archiving stamps deleted_at, archives both messages, and hides
    // the bot from the active roster while keeping the archived row.
    assert_eq!(db.archive_bot(&worker.id).await.unwrap(), 2);
    assert!(db.get_bot(&worker.id).await.unwrap().is_none());
    assert!(!db
        .list_bots()
        .await
        .unwrap()
        .iter()
        .any(|b| b.id == worker.id));
    let archived = db.list_archived_bots().await.unwrap();
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].id, worker.id);
    assert_eq!(archived[0].name, "Archived Worker");
    assert_eq!(archived[0].archived_messages, 2);
    assert!(!archived[0].deleted_at.is_empty());

    // Hard delete removes messages, memories, and the bot row, and
    // reports the archived count measured before deletion.
    assert_eq!(db.hard_delete_bot(&worker.id).await.unwrap(), 2);
    assert!(db.get_bot(&worker.id).await.unwrap().is_none());
    assert!(db.list_archived_bots().await.unwrap().is_empty());
    assert_eq!(db.get_message(&first.id).await.unwrap(), None);
    assert!(db
        .list_memories(&worker.id, None, 10)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(db.get_memory(&memory.id).await.unwrap(), None);
    assert!(db
        .search_messages_for_bot(&worker.id, "arsiv", 10)
        .await
        .unwrap()
        .is_empty());
    assert!(matches!(
        db.hard_delete_bot(&worker.id).await.unwrap_err(),
        StoreError::NotFound(_)
    ));
}

#[tokio::test]
async fn bot_compaction_state_get_update_and_reset() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
    let msg = append_text(&db, &bot.id, MessageRole::User, "merhaba", 2).await;

    // A fresh bot exists and reports empty (null) compaction state.
    let initial = db
        .get_bot_compaction_state(&bot.id)
        .await
        .unwrap()
        .expect("bot exists");
    assert_eq!(initial.bot_id, bot.id);
    assert_eq!(initial.summary_markdown, None);
    assert_eq!(initial.compacted_up_to_message_id, None);

    let updated = db
        .update_bot_compaction(&bot.id, Some("ozet markdown"), Some(&msg.id))
        .await
        .unwrap()
        .expect("bot exists");
    assert_eq!(updated.bot_id, bot.id);
    assert_eq!(updated.summary_markdown, Some("ozet markdown".into()));
    assert_eq!(updated.compacted_up_to_message_id, Some(msg.id.clone()));
    assert!(db.list_active_messages(&bot.id).await.unwrap().is_empty());

    // Reset (the clear-flow primitive): both fields back to None and the
    // compacted message is active again.
    let reset = db
        .update_bot_compaction(&bot.id, None, None)
        .await
        .unwrap()
        .expect("bot exists");
    assert_eq!(reset.summary_markdown, None);
    assert_eq!(reset.compacted_up_to_message_id, None);
    assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 1);

    assert_eq!(
        db.get_bot_compaction_state("bot_missing").await.unwrap(),
        None
    );
    assert_eq!(
        db.update_bot_compaction("bot_missing", Some("x"), Some("y"))
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn delete_archived_removes_only_archived_and_keeps_memories() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let first = append_text(&db, &bot.id, MessageRole::User, "arsivlenecek ilk mesaj", 3).await;
    append_text(
        &db,
        &bot.id,
        MessageRole::Assistant,
        "arsivlenecek ikinci mesaj",
        3,
    )
    .await;
    let other_bot = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Other Bot".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::Anthropic,
            model: "claude-sonnet-4-20250514".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "You are the second bot.".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(3),
            appearance: None,
        })
        .await
        .unwrap();
    append_text(&db, &other_bot.id, MessageRole::User, "arsiv disi mesaj", 1).await;

    let memory = db
        .add_memory(NewMemory {
            id: None,
            bot_id: bot.id.clone(),
            scope: "user".into(),
            kind: "fact".into(),
            content: "hatirlanacak bilgi".into(),
        })
        .await
        .unwrap();

    assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 2);
    assert_eq!(db.delete_archived_messages(&bot.id).await.unwrap(), 2);
    assert_eq!(db.delete_archived_messages(&bot.id).await.unwrap(), 0);

    assert_eq!(db.get_message(&first.id).await.unwrap(), None);
    assert!(db.list_messages(&bot.id).await.unwrap().is_empty());
    assert!(db
        .search_messages_for_bot(&bot.id, "arsivlenecek", 10)
        .await
        .unwrap()
        .is_empty());

    // The non-archived bot chat and the memory survive untouched.
    assert_eq!(db.list_messages(&other_bot.id).await.unwrap().len(), 1);
    let kept = db.get_memory(&memory.id).await.unwrap().unwrap();
    assert_eq!(kept.content, "hatirlanacak bilgi");
    assert!(!kept.pinned);
}
