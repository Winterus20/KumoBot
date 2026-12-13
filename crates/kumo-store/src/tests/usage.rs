use super::*;

#[tokio::test]
async fn usage_records_are_bot_isolated_and_track_unknown_and_estimated_rows() {
    let db = Db::open_in_memory().unwrap();
    let bot_a = setup_bot(&db).await;
    let bot_b = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Second Bot".into(),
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

    let mk = |bot_id: &str, prompt: u64, cost: f64, known: bool, estimated: bool| UsageRecord {
        bot_id: Some(bot_id.to_string()),
        provider: "Anthropic".into(),
        model: "claude-sonnet-4-6".into(),
        prompt_tokens: prompt,
        completion_tokens: 10,
        cached_tokens: 5,
        cache_creation_tokens: 2,
        estimated_cost_usd: cost,
        cost_known: known,
        usage_estimated: estimated,
        meter_source: if known { "api_priced" } else { "unpriced" }.into(),
    };

    db.record_usage(mk(&bot_a.id, 100, 0.5, true, false))
        .await
        .unwrap();
    db.record_usage(mk(&bot_a.id, 40, 0.0, false, false))
        .await
        .unwrap();
    db.record_usage(mk(&bot_a.id, 7, 0.0, false, true))
        .await
        .unwrap();
    db.record_usage(mk(&bot_b.id, 900, 2.0, true, false))
        .await
        .unwrap();

    let a = db.get_usage_totals_for_bot(&bot_a.id).await.unwrap();
    assert_eq!(a.total_prompt_tokens, 147);
    assert_eq!(a.total_completion_tokens, 30);
    assert_eq!(a.total_cached_tokens, 15);
    // Each of the three rows records 2 cache-write tokens.
    assert_eq!(a.total_cache_creation_tokens, 6);
    assert_eq!(a.records, 3);
    assert_eq!(a.cost_unknown_records, 2);
    assert_eq!(a.estimated_records, 1);
    // Unknown-price rows contribute no dollars, so only the priced row is summed.
    assert!((a.estimated_cost_usd - 0.5).abs() < 1e-9);

    let b = db.get_usage_totals_for_bot(&bot_b.id).await.unwrap();
    assert_eq!(b.total_prompt_tokens, 900);
    assert_eq!(b.total_cache_creation_tokens, 2);
    assert_eq!(b.records, 1);
    assert_eq!(b.cost_unknown_records, 0);

    let all = db.get_usage_totals().await.unwrap();
    assert_eq!(all.total_prompt_tokens, 1047);
    assert_eq!(all.total_cache_creation_tokens, 8);
    assert_eq!(all.records, 4);
    assert_eq!(all.cost_unknown_records, 2);
    assert_eq!(all.estimated_records, 1);
    assert!((all.estimated_cost_usd - 2.5).abs() < 1e-9);

    // A bot with no usage yet reports zeros rather than failing.
    let empty = db.get_usage_totals_for_bot("bot_missing").await.unwrap();
    assert_eq!(empty, UsageTotals::default());
}

#[tokio::test]
async fn cache_creation_tokens_round_trip_through_bot_and_global_totals() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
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

    let mk = |bot_id: &str, cache_write: u64| UsageRecord {
        bot_id: Some(bot_id.to_string()),
        provider: "Anthropic".into(),
        model: "claude-sonnet-4-6".into(),
        prompt_tokens: 0,
        completion_tokens: 0,
        cached_tokens: 0,
        cache_creation_tokens: cache_write,
        estimated_cost_usd: 0.001,
        cost_known: true,
        usage_estimated: false,
        meter_source: "api_priced".into(),
    };

    db.record_usage(mk(&bot.id, 500)).await.unwrap();

    let bot_totals = db.get_usage_totals_for_bot(&bot.id).await.unwrap();
    assert_eq!(bot_totals.total_cache_creation_tokens, 500);
    let global = db.get_usage_totals().await.unwrap();
    assert_eq!(global.total_cache_creation_tokens, 500);

    // A second bot's writes stay isolated from the first bot's total...
    db.record_usage(mk(&other_bot.id, 40)).await.unwrap();
    assert_eq!(
        db.get_usage_totals_for_bot(&bot.id)
            .await
            .unwrap()
            .total_cache_creation_tokens,
        500
    );
    // ...but both are visible in the global aggregate.
    assert_eq!(
        db.get_usage_totals()
            .await
            .unwrap()
            .total_cache_creation_tokens,
        540
    );

    // The stored column itself must hold the value, not just the derived sum.
    let stored: i64 = db
        .call(move |conn| {
            conn.query_row(
                "SELECT cache_creation_tokens FROM usage_records WHERE bot_id = ?1",
                params![bot.id.clone()],
                |r| r.get(0),
            )
            .map_err(StoreError::from)
        })
        .await
        .unwrap();
    assert_eq!(stored, 500);
}

#[tokio::test]
async fn quota_observations_are_latest_per_bot_and_never_mix_into_usage_totals() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    assert!(db
        .latest_quota_observation(&bot.id)
        .await
        .unwrap()
        .is_none());

    let obs = |pct: f64, used: u64, at: &str| QuotaObservation {
        bot_id: bot.id.clone(),
        provider: "CopilotSdk".into(),
        source: "copilot".into(),
        window_label: "quota".into(),
        remaining_percentage: Some(pct),
        used: Some(used),
        size: Some(100_000),
        reset_at: Some("2027-01-01T00:00:00Z".into()),
        is_unlimited: false,
        wallet_usd: None,
        raw_json: "{}".into(),
        observed_at: at.to_string(),
    };

    db.record_quota_observation(obs(80.0, 100, "2026-12-01T00:00:00Z"))
        .await
        .unwrap();
    db.record_quota_observation(obs(62.5, 375, "2026-12-02T00:00:00Z"))
        .await
        .unwrap();

    let latest = db
        .latest_quota_observation(&bot.id)
        .await
        .unwrap()
        .expect("latest quota observation");
    assert_eq!(latest.remaining_percentage, Some(62.5));
    assert_eq!(latest.used, Some(375));
    assert_eq!(latest.size, Some(100_000));
    assert!(!latest.is_unlimited);

    // Observations are a separate table: they must not appear as token spend.
    let totals = db.get_usage_totals_for_bot(&bot.id).await.unwrap();
    assert_eq!(totals, UsageTotals::default());
    assert_eq!(db.get_usage_totals().await.unwrap().records, 0);

    // A different bot has no observation of its own.
    assert!(db
        .latest_quota_observation("bot_other")
        .await
        .unwrap()
        .is_none());

    // Unlimited entitlements carry no meaningful percentage.
    db.record_quota_observation(QuotaObservation {
        bot_id: bot.id.clone(),
        provider: "CopilotSdk".into(),
        source: "copilot".into(),
        window_label: "quota".into(),
        remaining_percentage: None,
        used: Some(1),
        size: None,
        reset_at: None,
        is_unlimited: true,
        wallet_usd: None,
        raw_json: "{}".into(),
        observed_at: "2026-12-03T00:00:00Z".into(),
    })
    .await
    .unwrap();
    let unlimited = db.latest_quota_observation(&bot.id).await.unwrap().unwrap();
    assert!(unlimited.is_unlimited);
    assert_eq!(unlimited.remaining_percentage, None);

    // Provider/global lookups share the same newest row.
    let by_provider = db
        .latest_quota_observation_for_provider("CopilotSdk")
        .await
        .unwrap()
        .unwrap();
    assert!(by_provider.is_unlimited);
    assert!(db
        .latest_quota_observation_for_provider("Anthropic")
        .await
        .unwrap()
        .is_none());
    assert!(db.latest_quota_observation_any().await.unwrap().is_some());

    // Rows written before migration v3 keep `cost_known = 1` by default.
    db.call(|conn| {
        conn.execute(
            "INSERT INTO usage_records (bot_id, provider, model, prompt_tokens, completion_tokens, cached_tokens, estimated_cost_usd, created_at)
             VALUES ('bot_legacy', 'OpenAiCompat', 'legacy', 10, 5, 0, 0.001, '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let (legacy_flag, legacy_cache_write): (i64, i64) = db
        .call(|conn| {
            conn.query_row(
                "SELECT cost_known, cache_creation_tokens FROM usage_records WHERE bot_id = 'bot_legacy'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(StoreError::from)
        })
        .await
        .unwrap();
    assert_eq!(legacy_flag, 1);
    // Pre-v3 rows never recorded a cache write, so the column's DEFAULT 0 applies.
    assert_eq!(legacy_cache_write, 0);
}

#[tokio::test]
async fn quota_windows_and_wallet_round_trip_latest_per_window() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let obs = |provider: &str, label: &str, wallet: Option<f64>, pct: Option<f64>, at: &str| {
        QuotaObservation {
            bot_id: bot.id.clone(),
            provider: provider.to_string(),
            source: "probe".into(),
            window_label: label.to_string(),
            remaining_percentage: pct,
            used: None,
            size: None,
            reset_at: None,
            is_unlimited: false,
            wallet_usd: wallet,
            raw_json: "{}".into(),
            observed_at: at.to_string(),
        }
    };

    db.record_quota_observation(obs(
        "TokenHarbor",
        "wallet",
        Some(4.25),
        None,
        "2026-12-01T00:00:00Z",
    ))
    .await
    .unwrap();
    db.record_quota_observation(obs(
        "TokenHarbor",
        "plan",
        None,
        Some(80.0),
        "2026-12-01T01:00:00Z",
    ))
    .await
    .unwrap();
    // A newer plan observation supersedes the older one for that window only.
    db.record_quota_observation(obs(
        "TokenHarbor",
        "plan",
        None,
        Some(62.5),
        "2026-12-02T00:00:00Z",
    ))
    .await
    .unwrap();
    db.record_quota_observation(obs(
        "TokenHarbor",
        "wallet",
        Some(3.50),
        None,
        "2026-12-03T00:00:00Z",
    ))
    .await
    .unwrap();

    let windows = db
        .latest_quota_observations_for_provider("TokenHarbor")
        .await
        .unwrap();
    assert_eq!(windows.len(), 2);
    let plan = windows
        .iter()
        .find(|o| o.window_label == "plan")
        .expect("plan window");
    assert_eq!(plan.remaining_percentage, Some(62.5));
    assert_eq!(plan.wallet_usd, None);
    let wallet = windows
        .iter()
        .find(|o| o.window_label == "wallet")
        .expect("wallet window");
    assert_eq!(wallet.wallet_usd, Some(3.50));

    // The singular lookup still returns the single newest row overall.
    let newest = db
        .latest_quota_observation_for_provider("TokenHarbor")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(newest.window_label, "wallet");

    // QuotaView carries provider, window and wallet through From.
    let view = QuotaView::from(wallet);
    assert_eq!(view.provider, "TokenHarbor");
    assert_eq!(view.window_label, "wallet");
    assert_eq!(view.wallet_usd, Some(3.50));

    // A row written without the new columns (the pre-v8 shape, inserted raw)
    // reads back under the legacy quota label through the column default.
    db.call(|conn| {
        conn.execute(
            "INSERT INTO usage_quota_observations (bot_id, provider, source, remaining_percentage, used, size, reset_at, is_unlimited, raw_json, observed_at) VALUES ('bot_legacy', 'LegacyProv', 'copilot', 50.0, 5, 10, NULL, 0, '{}', '2026-12-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let legacy = db
        .latest_quota_observations_for_provider("LegacyProv")
        .await
        .unwrap();
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].window_label, "quota");
    assert_eq!(legacy[0].wallet_usd, None);
}

#[tokio::test]
async fn usage_totals_by_provider_and_today_request_counts() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let mk = |provider: &str,
              prompt: u64,
              completion: u64,
              cache_creation: u64,
              cost: f64,
              cost_known: bool,
              estimated: bool| UsageRecord {
        bot_id: Some(bot.id.clone()),
        provider: provider.to_string(),
        model: "m1".into(),
        prompt_tokens: prompt,
        completion_tokens: completion,
        cached_tokens: 0,
        cache_creation_tokens: cache_creation,
        estimated_cost_usd: cost,
        cost_known,
        usage_estimated: estimated,
        meter_source: "api_priced".into(),
    };

    db.record_usage(mk("CopilotSdk", 100, 50, 7, 0.01, true, false))
        .await
        .unwrap();
    db.record_usage(mk("CopilotSdk", 200, 60, 0, 0.0, false, true))
        .await
        .unwrap();
    db.record_usage(mk("TokenHarbor", 1000, 500, 0, 0.5, true, false))
        .await
        .unwrap();

    let today = db.get_today_request_counts().await.unwrap();
    assert_eq!(
        today
            .iter()
            .find(|(p, _)| p == "CopilotSdk")
            .map(|(_, n)| *n),
        Some(2)
    );
    assert_eq!(
        today
            .iter()
            .find(|(p, _)| p == "TokenHarbor")
            .map(|(_, n)| *n),
        Some(1)
    );

    // An old row counts toward lifetime totals but not toward today.
    db.call(|conn| {
        conn.execute(
            "INSERT INTO usage_records (bot_id, provider, model, prompt_tokens, completion_tokens, cached_tokens, estimated_cost_usd, created_at) VALUES ('bot_old', 'CopilotSdk', 'legacy', 5, 5, 0, 0.001, '2020-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let today_after = db.get_today_request_counts().await.unwrap();
    assert_eq!(
        today_after
            .iter()
            .find(|(p, _)| p == "CopilotSdk")
            .map(|(_, n)| *n),
        Some(2)
    );

    let by_provider = db.get_usage_totals_by_provider().await.unwrap();
    let copilot = &by_provider
        .iter()
        .find(|(p, _)| p == "CopilotSdk")
        .expect("CopilotSdk totals")
        .1;
    assert_eq!(copilot.total_prompt_tokens, 305);
    assert_eq!(copilot.total_completion_tokens, 115);
    assert_eq!(copilot.total_cache_creation_tokens, 7);
    assert_eq!(copilot.records, 3);
    assert_eq!(copilot.cost_unknown_records, 1);
    assert_eq!(copilot.estimated_records, 1);
    assert!((copilot.estimated_cost_usd - 0.011).abs() < 1e-9);

    let harbor = &by_provider
        .iter()
        .find(|(p, _)| p == "TokenHarbor")
        .expect("TokenHarbor totals")
        .1;
    assert_eq!(harbor.total_prompt_tokens, 1000);
    assert_eq!(harbor.total_completion_tokens, 500);
    assert_eq!(harbor.records, 1);
    assert_eq!(harbor.cost_unknown_records, 0);
    assert!((harbor.estimated_cost_usd - 0.5).abs() < 1e-9);

    // The grouped view and the global total are the same numbers.
    let global = db.get_usage_totals().await.unwrap();
    assert_eq!(
        by_provider
            .iter()
            .map(|(_, t)| t.total_prompt_tokens)
            .sum::<u64>(),
        global.total_prompt_tokens
    );
    assert_eq!(
        by_provider.iter().map(|(_, t)| t.records).sum::<u64>(),
        global.records
    );
}

#[test]
fn rail_id_for_provider_maps_debug_names_and_rail_ids() {
    assert_eq!(rail_id_for_provider("CopilotSdk"), Some("copilot_sdk"));
    assert_eq!(rail_id_for_provider("AcpExternal"), Some("acp_opencode"));
    assert_eq!(rail_id_for_provider("TokenHarbor"), Some("token_harbor"));
    // Values that already are rail ids map to themselves.
    assert_eq!(rail_id_for_provider("copilot_sdk"), Some("copilot_sdk"));
    assert_eq!(rail_id_for_provider("acp_opencode"), Some("acp_opencode"));
    assert_eq!(
        rail_id_for_provider("acp_antigravity"),
        Some("acp_antigravity")
    );
    assert_eq!(rail_id_for_provider("token_harbor"), Some("token_harbor"));
    // Everything else stays unmapped rather than guessed.
    assert_eq!(rail_id_for_provider("Anthropic"), None);
    assert_eq!(rail_id_for_provider("OpenAiCompat"), None);
    assert_eq!(rail_id_for_provider(""), None);
}

#[tokio::test]
async fn usage_records_persist_cache_creation_tokens() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    db.record_usage(UsageRecord {
        bot_id: Some(bot.id.clone()),
        provider: "Anthropic".into(),
        model: "claude-sonnet-4".into(),
        prompt_tokens: 100,
        completion_tokens: 50,
        cached_tokens: 30,
        cache_creation_tokens: 70,
        estimated_cost_usd: 0.25,
        cost_known: true,
        usage_estimated: false,
        meter_source: "api_priced".into(),
    })
    .await
    .unwrap();

    let totals = db.get_usage_totals().await.unwrap();
    assert_eq!(totals.total_prompt_tokens, 100);
    assert_eq!(totals.total_completion_tokens, 50);
    assert_eq!(totals.total_cached_tokens, 30);
    assert_eq!(totals.total_cache_creation_tokens, 70);
    assert!((totals.estimated_cost_usd - 0.25).abs() < f64::EPSILON);
}
