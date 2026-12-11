use super::*;

#[tokio::test]
async fn journal_round_trip_and_turn_completion() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    db.begin_turn("turn_1", &bot.id).await.unwrap();
    for (idx, kind) in ["turn_start", "model_request", "tool_call_pending"]
        .iter()
        .enumerate()
    {
        db.journal_step(
            "turn_1",
            &bot.id,
            idx as i64,
            kind,
            &serde_json::json!({ "step": idx }),
        )
        .await
        .unwrap();
    }

    // In-flight turn shows up as unfinished before it is closed out.
    let open = db.unfinished_turns().await.unwrap();
    assert_eq!(open, vec![("turn_1".to_string(), bot.id.clone())]);

    db.finish_turn("turn_1", "completed", Some("end_turn"))
        .await
        .unwrap();

    let entries = db.journal_entries("turn_1").await.unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries.iter().map(|e| e.step_index).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    assert_eq!(entries[0].bot_id, bot.id);
    assert_eq!(entries[0].kind, "turn_start");
    assert_eq!(entries[2].kind, "tool_call_pending");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&entries[2].payload_json).unwrap(),
        serde_json::json!({ "step": 2 })
    );
    assert!(db.unfinished_turns().await.unwrap().is_empty());
}

#[tokio::test]
async fn journal_step_is_idempotent_on_step_index() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    db.begin_turn("turn_dup", &bot.id).await.unwrap();
    db.begin_turn("turn_dup", &bot.id).await.unwrap();
    for _ in 0..2 {
        db.journal_step(
            "turn_dup",
            &bot.id,
            0,
            "model_request",
            &serde_json::json!({ "attempt": 1 }),
        )
        .await
        .unwrap();
    }

    let entries = db.journal_entries("turn_dup").await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].step_index, 0);
    assert_eq!(db.unfinished_turns().await.unwrap().len(), 1);
}

#[tokio::test]
async fn unfinished_turns_surfaces_unclosed_turn() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    db.begin_turn("turn_open", &bot.id).await.unwrap();
    db.begin_turn("turn_done", &bot.id).await.unwrap();
    db.finish_turn("turn_done", "cancelled", Some("user"))
        .await
        .unwrap();

    let open = db.unfinished_turns().await.unwrap();
    assert_eq!(open, vec![("turn_open".to_string(), bot.id.clone())]);
}

/// A turn that was in flight when the process died can never resume, so boot must close
/// it rather than leave `/api/health` reporting a phantom turn forever.
#[tokio::test]
async fn boot_reconciliation_closes_turns_interrupted_by_a_restart() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    db.begin_turn("turn_killed", &bot.id).await.unwrap();
    db.begin_turn("turn_finished", &bot.id).await.unwrap();
    db.finish_turn("turn_finished", "completed", None)
        .await
        .unwrap();

    let closed = db.reconcile_interrupted_turns().await.unwrap();
    assert_eq!(closed, 1, "only the running turn should be closed");
    assert!(
        db.unfinished_turns().await.unwrap().is_empty(),
        "no turn may stay running after reconciliation"
    );
    assert_eq!(
        db.get_turn_status("turn_killed").await.unwrap().as_deref(),
        Some("failed")
    );
    assert_eq!(
        db.get_turn_status("turn_finished")
            .await
            .unwrap()
            .as_deref(),
        Some("completed"),
        "a finished turn must not be rewritten"
    );

    // Idempotent: a second boot has nothing left to close.
    assert_eq!(db.reconcile_interrupted_turns().await.unwrap(), 0);
}

#[tokio::test]
async fn prune_journal_before_removes_old_steps_only() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    db.begin_turn("turn_old", &bot.id).await.unwrap();
    db.journal_step("turn_old", &bot.id, 0, "turn_start", &serde_json::json!({}))
        .await
        .unwrap();
    db.begin_turn("turn_new", &bot.id).await.unwrap();
    db.journal_step("turn_new", &bot.id, 0, "turn_start", &serde_json::json!({}))
        .await
        .unwrap();

    // Pin timestamps so the boundary is deterministic regardless of clock resolution.
    db.with_conn_sync(|conn| {
        conn.execute(
            "UPDATE turn_journal SET created_at = '2020-01-01T00:00:00Z' WHERE turn_id = 'turn_old'",
            [],
        )?;
        conn.execute(
            "UPDATE turn_journal SET created_at = '2026-06-01T00:00:00Z' WHERE turn_id = 'turn_new'",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    assert_eq!(
        db.prune_journal_before("2026-01-01T00:00:00Z")
            .await
            .unwrap(),
        1
    );
    assert!(db.journal_entries("turn_old").await.unwrap().is_empty());
    assert_eq!(db.journal_entries("turn_new").await.unwrap().len(), 1);
    assert_eq!(
        db.prune_journal_before("2026-01-01T00:00:00Z")
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn tool_policy_lookup_precedence_chat_then_bot_then_global() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    assert_eq!(
        db.find_tool_policy(Some(&bot.id), "shell").await.unwrap(),
        None
    );

    db.upsert_tool_policy(None, "shell", "always", None)
        .await
        .unwrap();
    let global = db
        .find_tool_policy(Some(&bot.id), "shell")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(global.scope, "always");
    assert_eq!(global.bot_id, None);

    db.upsert_tool_policy(Some(&bot.id), "shell", "always", Some("cargo "))
        .await
        .unwrap();
    let bot_scoped = db
        .find_tool_policy(Some(&bot.id), "shell")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(bot_scoped.bot_id.as_deref(), Some(bot.id.as_str()));
    assert_eq!(bot_scoped.pattern.as_deref(), Some("cargo "));

    // A different bot still falls through to the global grant.
    let other = db
        .find_tool_policy(Some("bot_other"), "shell")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(other.bot_id, None);

    // Legacy chat scope (rows preserved by migration v13 keep the
    // 'session' scope value) wins over the bot-scoped always grant.
    db.upsert_tool_policy(Some(&bot.id), "shell", "session", None)
        .await
        .unwrap();
    let chat_scoped = db
        .find_tool_policy(Some(&bot.id), "shell")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(chat_scoped.scope, "session");
    assert_eq!(chat_scoped.bot_id.as_deref(), Some(bot.id.as_str()));

    // Re-granting the same identity updates in place instead of duplicating.
    db.upsert_tool_policy(Some(&bot.id), "git_tool", "always", Some("cargo "))
        .await
        .unwrap();
    let first = db
        .find_tool_policy(Some(&bot.id), "git_tool")
        .await
        .unwrap()
        .unwrap();
    db.upsert_tool_policy(Some(&bot.id), "git_tool", "always", Some("git "))
        .await
        .unwrap();
    let refreshed = db
        .find_tool_policy(Some(&bot.id), "git_tool")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refreshed.id, first.id);
    assert_eq!(refreshed.pattern.as_deref(), Some("git "));
    let _ = bot_scoped;

    assert_eq!(db.clear_tool_policies(Some("shell")).await.unwrap(), 3);
    assert_eq!(db.clear_tool_policies(Some("git_tool")).await.unwrap(), 1);
    assert_eq!(
        db.find_tool_policy(Some(&bot.id), "shell").await.unwrap(),
        None
    );
}
