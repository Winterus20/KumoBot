use super::*;

use std::collections::BTreeMap;

async fn setup_worker_bot(db: &Db, name: &str) -> BotProfile {
    db.create_bot(CreateBotRequest {
        computer: None,
        name: name.into(),
        role: Some(BotRole::Worker),
        provider: ProviderKind::Anthropic,
        model: "claude-sonnet-4-20250514".into(),
        base_url: None,
        provider_config: None,
        system_prompt: "You are Kumo.".into(),
        is_primary: Some(false),
        enabled_plugins: None,
        max_delegation_depth: Some(3),
        appearance: None,
    })
    .await
    .unwrap()
}

async fn make_checkpoint(
    db: &Db,
    id: &str,
    bot_id: &str,
    user_message_id: &str,
) -> CheckpointRecord {
    db.create_checkpoint(NewCheckpoint {
        id: id.into(),
        bot_id: bot_id.into(),
        user_message_id: user_message_id.into(),
    })
    .await
    .unwrap()
}

fn set_message_created_at(db: &Db, message_id: &str, created_at: &str) {
    db.with_conn_sync(|conn| -> StoreResult<()> {
        conn.execute(
            "UPDATE messages SET created_at = ?1 WHERE id = ?2",
            params![created_at, message_id],
        )?;
        Ok(())
    })
    .unwrap();
}

fn set_checkpoint_created_at(db: &Db, id: &str, created_at: &str) {
    db.with_conn_sync(|conn| -> StoreResult<()> {
        conn.execute(
            "UPDATE turn_checkpoints SET created_at = ?1 WHERE id = ?2",
            params![created_at, id],
        )?;
        Ok(())
    })
    .unwrap();
}

async fn attach(
    db: &Db,
    id: &str,
    filename: &str,
    rel_path: &str,
    bot_id: &str,
    message_id: &str,
) {
    db.create_attachment(NewAttachment {
        id: Some(id.into()),
        filename: filename.into(),
        rel_path: rel_path.into(),
        content_type: Some("text/plain".into()),
        size_bytes: 12,
    })
    .await
    .unwrap();
    db.bind_attachments(&[id.to_string()], bot_id, message_id)
        .await
        .unwrap();
}

fn validation_message(err: StoreError) -> String {
    match err {
        StoreError::Validation(msg) => msg,
        other => panic!("expected StoreError::Validation, got {other:?}"),
    }
}

#[tokio::test]
async fn migration_v24_creates_turn_checkpoints_table_and_indexes() {
    let db = Db::open_in_memory().unwrap();
    let (version, name, table_count, indexes, columns): (i64, String, i64, Vec<String>, Vec<String>) =
        db.with_conn_sync(|conn| {
            let version: i64 =
                conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })?;
            let name: String = conn.query_row(
                "SELECT name FROM schema_migrations WHERE version = 24",
                [],
                |r| r.get(0),
            )?;
            let table_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'turn_checkpoints'",
                [],
                |r| r.get(0),
            )?;
            let mut index_stmt = conn.prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'index' AND tbl_name = 'turn_checkpoints' AND name LIKE 'idx_%'
                 ORDER BY name",
            )?;
            let indexes: Vec<String> = index_stmt
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut column_stmt = conn.prepare("PRAGMA table_info(turn_checkpoints)")?;
            let columns: Vec<String> = column_stmt
                .query_map([], |r| r.get(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((version, name, table_count, indexes, columns))
        })
        .unwrap();

    assert_eq!(version, 24);
    assert_eq!(name, "turn_checkpoints");
    assert_eq!(table_count, 1);
    assert_eq!(
        indexes,
        vec![
            "idx_turn_checkpoints_bot_user".to_string(),
            "idx_turn_checkpoints_created".to_string(),
        ]
    );
    assert_eq!(
        columns,
        vec![
            "id".to_string(),
            "bot_id".to_string(),
            "user_message_id".to_string(),
            "status".to_string(),
            "snapshot_dir".to_string(),
            "note".to_string(),
            "created_at".to_string(),
            "updated_at".to_string(),
        ]
    );
}

#[tokio::test]
async fn checkpoint_create_get_and_update_snapshot() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let created = make_checkpoint(&db, "turn_1", &bot.id, "msg_u1").await;
    assert_eq!(created.id, "turn_1");
    assert_eq!(created.bot_id, bot.id);
    assert_eq!(created.user_message_id, "msg_u1");
    assert_eq!(created.status, "none");
    assert_eq!(created.snapshot_dir, None);
    assert_eq!(created.note, None);
    assert!(!created.created_at.is_empty());
    assert!(!created.updated_at.is_empty());

    let fetched = db.get_checkpoint("turn_1").await.unwrap().unwrap();
    assert_eq!(fetched, created);
    assert!(db.get_checkpoint("missing").await.unwrap().is_none());

    let by_message = db
        .get_checkpoint_for_message(&bot.id, "msg_u1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(by_message.id, "turn_1");
    assert!(db
        .get_checkpoint_for_message(&bot.id, "msg_other")
        .await
        .unwrap()
        .is_none());
    assert!(db
        .get_checkpoint_for_message("bot_other", "msg_u1")
        .await
        .unwrap()
        .is_none());

    db.set_checkpoint_snapshot("turn_1", "ready", Some("turn_1"), None)
        .await
        .unwrap();
    let ready = db.get_checkpoint("turn_1").await.unwrap().unwrap();
    assert_eq!(ready.status, "ready");
    assert_eq!(ready.snapshot_dir.as_deref(), Some("turn_1"));
    assert_eq!(ready.note, None);

    db.set_checkpoint_snapshot("turn_1", "failed", None, Some("disk full"))
        .await
        .unwrap();
    let failed = db.get_checkpoint("turn_1").await.unwrap().unwrap();
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.snapshot_dir, None);
    assert_eq!(failed.note.as_deref(), Some("disk full"));

    assert!(matches!(
        db.set_checkpoint_snapshot("missing", "ready", Some("missing"), None)
            .await
            .unwrap_err(),
        StoreError::NotFound(_)
    ));
}

#[tokio::test]
async fn rewind_messages_truncates_target_and_later_and_removes_checkpoints() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let m1 = append_text(&db, &bot.id, MessageRole::User, "first prompt", 1).await;
    let m2 = append_text(&db, &bot.id, MessageRole::Assistant, "first answer", 1).await;
    let m3 = append_text(&db, &bot.id, MessageRole::User, "target prompt", 1).await;
    let m4 = append_text(&db, &bot.id, MessageRole::Assistant, "target answer", 1).await;
    let m5 = append_text(&db, &bot.id, MessageRole::User, "later prompt", 1).await;

    set_message_created_at(&db, &m1.id, "2026-01-01T00:00:00+00:00");
    set_message_created_at(&db, &m2.id, "2026-01-01T00:00:05+00:00");
    set_message_created_at(&db, &m3.id, "2026-01-01T00:00:10+00:00");
    set_message_created_at(&db, &m4.id, "2026-01-01T00:00:20+00:00");
    set_message_created_at(&db, &m5.id, "2026-01-01T00:00:30+00:00");

    attach(
        &db,
        "att_early",
        "early.txt",
        "artifacts/uploads/att_early/early.txt",
        &bot.id,
        &m1.id,
    )
    .await;
    attach(
        &db,
        "att_target",
        "target.txt",
        "artifacts/uploads/att_target/target.txt",
        &bot.id,
        &m3.id,
    )
    .await;
    attach(
        &db,
        "att_later",
        "later.txt",
        "artifacts/uploads/att_later/later.txt",
        &bot.id,
        &m4.id,
    )
    .await;

    make_checkpoint(&db, "ck_early", &bot.id, &m1.id).await;
    set_checkpoint_created_at(&db, "ck_early", "2026-01-01T00:00:06+00:00");
    make_checkpoint(&db, "ck_target", &bot.id, &m3.id).await;
    set_checkpoint_created_at(&db, "ck_target", "2026-01-01T00:00:01+00:00");
    make_checkpoint(&db, "ck_time", &bot.id, "msg_unrelated").await;
    set_checkpoint_created_at(&db, "ck_time", "2026-01-01T00:00:11+00:00");
    make_checkpoint(&db, "ck_removed", &bot.id, &m4.id).await;
    set_checkpoint_created_at(&db, "ck_removed", "2026-01-01T00:00:02+00:00");

    let result = db.rewind_messages(&bot.id, &m3.id).await.unwrap();
    assert_eq!(result.prompt, "target prompt");
    assert_eq!(result.target_created_at, "2026-01-01T00:00:10+00:00");
    assert_eq!(result.removed_messages, 3);
    assert_eq!(
        result.attachment_rel_paths,
        vec![
            "artifacts/uploads/att_target/target.txt".to_string(),
            "artifacts/uploads/att_later/later.txt".to_string(),
        ]
    );
    let mut removed_ids: Vec<String> = result
        .removed_checkpoints
        .iter()
        .map(|cp| cp.id.clone())
        .collect();
    removed_ids.sort();
    assert_eq!(
        removed_ids,
        vec![
            "ck_removed".to_string(),
            "ck_target".to_string(),
            "ck_time".to_string(),
        ]
    );

    let remaining: Vec<String> = db
        .list_messages(&bot.id)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(remaining, vec![m1.id.clone(), m2.id.clone()]);
    for removed in [&m3, &m4, &m5] {
        assert!(db.get_message(&removed.id).await.unwrap().is_none());
    }

    assert!(db.get_checkpoint("ck_early").await.unwrap().is_some());
    for removed in ["ck_target", "ck_time", "ck_removed"] {
        assert!(db.get_checkpoint(removed).await.unwrap().is_none());
    }

    // Attachments of earlier messages survive; removed ones cascade with their messages.
    let remaining_attachments = db.list_attachments_for_bot(&bot.id).await.unwrap();
    assert_eq!(
        remaining_attachments
            .iter()
            .map(|a| a.rel_path.clone())
            .collect::<Vec<_>>(),
        vec!["artifacts/uploads/att_early/early.txt".to_string()]
    );
}

#[tokio::test]
async fn rewind_messages_compaction_reconciliation() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let m1 = append_text(&db, &bot.id, MessageRole::User, "one", 1).await;
    let m2 = append_text(&db, &bot.id, MessageRole::Assistant, "two", 1).await;
    let m3 = append_text(&db, &bot.id, MessageRole::User, "three", 1).await;
    let m4 = append_text(&db, &bot.id, MessageRole::Assistant, "four", 1).await;

    db.update_bot_compaction(&bot.id, Some("## Summary"), Some(&m2.id))
        .await
        .unwrap()
        .unwrap();

    // Rewind to m3: the cutoff m2 survives, so compaction stays intact.
    let result = db.rewind_messages(&bot.id, &m3.id).await.unwrap();
    assert_eq!(result.removed_messages, 2);
    let state = db
        .get_bot_compaction_state(&bot.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.summary_markdown.as_deref(), Some("## Summary"));
    assert_eq!(
        state.compacted_up_to_message_id.as_deref(),
        Some(m2.id.as_str())
    );
    assert!(db.get_message(&m4.id).await.unwrap().is_none());

    // Append a fresh turn and compact up to its assistant message; rewinding
    // to its user message removes that cutoff, so both columns must reset.
    let n1 = append_text(&db, &bot.id, MessageRole::User, "new one", 1).await;
    let n2 = append_text(&db, &bot.id, MessageRole::Assistant, "new two", 1).await;
    db.update_bot_compaction(&bot.id, Some("## New Summary"), Some(&n2.id))
        .await
        .unwrap()
        .unwrap();

    let result = db.rewind_messages(&bot.id, &n1.id).await.unwrap();
    assert_eq!(result.removed_messages, 2);
    let state = db
        .get_bot_compaction_state(&bot.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.summary_markdown, None);
    assert_eq!(state.compacted_up_to_message_id, None);
    assert!(db.get_message(&m1.id).await.unwrap().is_some());
    assert!(db.get_message(&m2.id).await.unwrap().is_some());
}

#[tokio::test]
async fn rewind_messages_validation_errors_leave_messages_intact() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
    let other = setup_worker_bot(&db, "Other Bot").await;

    let user_msg = append_text(&db, &bot.id, MessageRole::User, "hello", 1).await;
    let assistant_msg = append_text(&db, &bot.id, MessageRole::Assistant, "hi", 1).await;

    let missing = validation_message(
        db.rewind_messages(&bot.id, "msg_missing")
            .await
            .unwrap_err(),
    );
    assert!(missing.contains("not found"), "{missing}");
    assert!(missing.contains("msg_missing"), "{missing}");

    let wrong_bot = validation_message(
        db.rewind_messages(&other.id, &user_msg.id)
            .await
            .unwrap_err(),
    );
    assert!(wrong_bot.contains("not found"), "{wrong_bot}");

    let non_user = validation_message(
        db.rewind_messages(&bot.id, &assistant_msg.id)
            .await
            .unwrap_err(),
    );
    assert!(non_user.contains("not a user message"), "{non_user}");
    assert!(!non_user.contains("not found"), "{non_user}");

    assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 2);
}

#[tokio::test]
async fn memory_id_map_and_prune_memories_except() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
    let other = setup_worker_bot(&db, "Other Bot").await;

    let mk = |id: &str, bot_id: &str, content: &str| NewMemory {
        id: Some(id.into()),
        bot_id: bot_id.into(),
        scope: "global".into(),
        kind: "fact".into(),
        content: content.into(),
    };
    db.add_memory(mk("mem_a1", &bot.id, "alpha one"))
        .await
        .unwrap();
    db.add_memory(mk("mem_a2", &bot.id, "alpha two"))
        .await
        .unwrap();
    db.add_memory(mk("mem_b1", &other.id, "beta one"))
        .await
        .unwrap();

    let map = db.all_memory_ids_by_bot().await.unwrap();
    let mut expected = BTreeMap::new();
    expected.insert(bot.id.clone(), vec!["mem_a1".to_string(), "mem_a2".to_string()]);
    expected.insert(other.id.clone(), vec!["mem_b1".to_string()]);
    assert_eq!(map, expected);

    let pruned = db
        .prune_memories_except(&bot.id, &["mem_a1".to_string()])
        .await
        .unwrap();
    assert_eq!(pruned, 1);
    assert!(db.get_memory("mem_a1").await.unwrap().is_some());
    assert!(db.get_memory("mem_a2").await.unwrap().is_none());
    assert!(db.get_memory("mem_b1").await.unwrap().is_some());
    assert!(db
        .search_memories(&bot.id, "two", 10)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        db.prune_memories_except(&bot.id, &["mem_a1".to_string()])
            .await
            .unwrap(),
        0
    );

    // Empty keep set deletes every remaining memory of that bot only.
    assert_eq!(db.prune_memories_except(&bot.id, &[]).await.unwrap(), 1);
    assert!(db.get_memory("mem_a1").await.unwrap().is_none());
    assert!(db.get_memory("mem_b1").await.unwrap().is_some());
    let map = db.all_memory_ids_by_bot().await.unwrap();
    assert_eq!(map.len(), 1);
    assert_eq!(map.get(&other.id), Some(&vec!["mem_b1".to_string()]));
}

#[tokio::test]
async fn delete_checkpoints_for_bot_returns_and_removes_only_that_bot() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
    let other = setup_worker_bot(&db, "Other Bot").await;

    make_checkpoint(&db, "ck_a1", &bot.id, "msg_a1").await;
    make_checkpoint(&db, "ck_a2", &bot.id, "msg_a2").await;
    make_checkpoint(&db, "ck_b1", &other.id, "msg_b1").await;
    db.set_checkpoint_snapshot("ck_a1", "ready", Some("ck_a1"), None)
        .await
        .unwrap();

    let removed = db.delete_checkpoints_for_bot(&bot.id).await.unwrap();
    let mut ids: Vec<String> = removed.iter().map(|cp| cp.id.clone()).collect();
    ids.sort();
    assert_eq!(ids, vec!["ck_a1".to_string(), "ck_a2".to_string()]);
    let a1 = removed.iter().find(|cp| cp.id == "ck_a1").unwrap();
    assert_eq!(a1.status, "ready");
    assert_eq!(a1.snapshot_dir.as_deref(), Some("ck_a1"));

    assert!(db.get_checkpoint("ck_a1").await.unwrap().is_none());
    assert!(db.get_checkpoint("ck_a2").await.unwrap().is_none());
    assert!(db.get_checkpoint("ck_b1").await.unwrap().is_some());

    assert!(db
        .delete_checkpoints_for_bot(&bot.id)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn earliest_ready_checkpoint_at_or_after_orders_and_filters() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
    let other = setup_worker_bot(&db, "Other Bot").await;

    make_checkpoint(&db, "cp_none", &bot.id, "msg_none").await;
    make_checkpoint(&db, "cp_ready_no_dir", &bot.id, "msg_no_dir").await;
    db.set_checkpoint_snapshot("cp_ready_no_dir", "ready", None, None)
        .await
        .unwrap();
    make_checkpoint(&db, "cp_ready1", &bot.id, "msg_ready1").await;
    db.set_checkpoint_snapshot("cp_ready1", "ready", Some("cp_ready1"), None)
        .await
        .unwrap();
    make_checkpoint(&db, "cp_skipped", &bot.id, "msg_skipped").await;
    db.set_checkpoint_snapshot("cp_skipped", "skipped", Some("cp_skipped"), Some("no root"))
        .await
        .unwrap();
    make_checkpoint(&db, "cp_other_ready", &other.id, "msg_other").await;
    db.set_checkpoint_snapshot("cp_other_ready", "ready", Some("cp_other_ready"), None)
        .await
        .unwrap();
    make_checkpoint(&db, "cp_ready_tie", &bot.id, "msg_tie1").await;
    db.set_checkpoint_snapshot("cp_ready_tie", "ready", Some("cp_ready_tie"), None)
        .await
        .unwrap();
    make_checkpoint(&db, "cp_ready_tie2", &bot.id, "msg_tie2").await;
    db.set_checkpoint_snapshot("cp_ready_tie2", "ready", Some("cp_ready_tie2"), None)
        .await
        .unwrap();
    make_checkpoint(&db, "cp_failed", &bot.id, "msg_failed").await;
    db.set_checkpoint_snapshot("cp_failed", "failed", Some("cp_failed"), Some("io error"))
        .await
        .unwrap();
    make_checkpoint(&db, "cp_ready_late", &bot.id, "msg_late").await;
    db.set_checkpoint_snapshot("cp_ready_late", "ready", Some("cp_ready_late"), None)
        .await
        .unwrap();

    set_checkpoint_created_at(&db, "cp_none", "2026-01-01T00:00:01+00:00");
    set_checkpoint_created_at(&db, "cp_ready_no_dir", "2026-01-01T00:00:07+00:00");
    set_checkpoint_created_at(&db, "cp_ready1", "2026-01-01T00:00:05+00:00");
    set_checkpoint_created_at(&db, "cp_skipped", "2026-01-01T00:00:06+00:00");
    set_checkpoint_created_at(&db, "cp_other_ready", "2026-01-01T00:00:04+00:00");
    set_checkpoint_created_at(&db, "cp_ready_tie", "2026-01-01T00:00:10+00:00");
    set_checkpoint_created_at(&db, "cp_ready_tie2", "2026-01-01T00:00:10+00:00");
    set_checkpoint_created_at(&db, "cp_failed", "2026-01-01T00:00:20+00:00");
    set_checkpoint_created_at(&db, "cp_ready_late", "2026-01-01T00:00:30+00:00");

    // Global lookup: another bot's ready checkpoint earlier in time wins.
    let earliest = db
        .earliest_ready_checkpoint_at_or_after("2026-01-01T00:00:00+00:00")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(earliest.id, "cp_other_ready");

    // Inclusive boundary; skipped rows and ready rows without snapshot_dir are ignored.
    let at_ready1 = db
        .earliest_ready_checkpoint_at_or_after("2026-01-01T00:00:05+00:00")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(at_ready1.id, "cp_ready1");

    // Equal timestamps break the tie by rowid ASC (insertion order).
    let tie = db
        .earliest_ready_checkpoint_at_or_after("2026-01-01T00:00:06+00:00")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(tie.id, "cp_ready_tie");

    // Failed row at 00:00:20 is ignored; late ready row wins.
    let late = db
        .earliest_ready_checkpoint_at_or_after("2026-01-01T00:00:11+00:00")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(late.id, "cp_ready_late");

    assert!(db
        .earliest_ready_checkpoint_at_or_after("2026-01-01T00:01:00+00:00")
        .await
        .unwrap()
        .is_none());
}
