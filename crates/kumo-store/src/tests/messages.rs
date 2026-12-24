use super::*;

#[tokio::test]
async fn attachments_bind_to_message_and_list_with_it() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
    let att = db
        .create_attachment(NewAttachment {
            id: Some("att-1".into()),
            filename: "rapor.pdf".into(),
            rel_path: "artifacts/uploads/att-1/rapor.pdf".into(),
            content_type: Some("application/pdf".into()),
            size_bytes: 2048,
        })
        .await
        .unwrap();
    assert!(att.message_id.is_none() && att.bot_id.is_none());
    assert_eq!(db.list_unbound_attachments().await.unwrap().len(), 1);

    let mk_user = |id: &str, text: &str| NewMessage {
        id: Some(id.into()),
        bot_id: bot.id.clone(),
        role: MessageRole::User,
        content_text: text.into(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        token_count: 0,
        raw_artifact_path: None,
    };
    let msg = db
        .append_message(mk_user("msg-1", "buna bak"))
        .await
        .unwrap();
    let bound = db
        .bind_attachments(&["att-1".into()], &bot.id, &msg.id)
        .await
        .unwrap();
    assert_eq!(bound.len(), 1);
    assert_eq!(bound[0].bot_id.as_deref(), Some(bot.id.as_str()));
    assert_eq!(bound[0].message_id.as_deref(), Some(msg.id.as_str()));
    assert!(db.list_unbound_attachments().await.unwrap().is_empty());

    let listed = db.list_active_messages(&bot.id).await.unwrap();
    let found = listed.iter().find(|m| m.id == msg.id).expect("message");
    assert_eq!(found.attachments.len(), 1);
    assert_eq!(found.attachments[0].filename, "rapor.pdf");
    assert_eq!(found.attachments[0].size_bytes, 2048);

    // Already bound elsewhere, and unknown ids, both fail the bind.
    let other = db.append_message(mk_user("msg-2", "diger")).await.unwrap();
    assert!(matches!(
        db.bind_attachments(&["att-1".into()], &bot.id, &other.id)
            .await
            .unwrap_err(),
        StoreError::Validation(_)
    ));
    assert!(matches!(
        db.bind_attachments(&["yok".into()], &bot.id, &other.id)
            .await
            .unwrap_err(),
        StoreError::NotFound(_)
    ));

    let removed = db
        .delete_attachment("att-1")
        .await
        .unwrap()
        .expect("removed");
    assert_eq!(removed.id, "att-1");
    assert!(db.delete_attachment("att-1").await.unwrap().is_none());
    let listed = db.list_active_messages(&bot.id).await.unwrap();
    let found = listed.iter().find(|m| m.id == msg.id).expect("message");
    assert!(found.attachments.is_empty());
}

#[tokio::test]
async fn messages_compaction_pruning_and_fts5_search() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let m1 = db
        .append_message(NewMessage {
            id: None,
            bot_id: bot.id.clone(),
            role: MessageRole::User,
            content_text: "Deploy the quantum flux capacitor on server alpha-7".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 12,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let m2 = db
        .append_message(NewMessage {
            id: None,
            bot_id: bot.id.clone(),
            role: MessageRole::Tool,
            content_text: "Huge build log containing secret_marker_991 and diagnostics".into(),
            tool_calls: vec![],
            tool_call_id: Some("call_1".into()),
            token_count: 1500,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let m3 = db
        .append_message(NewMessage {
            id: None,
            bot_id: bot.id.clone(),
            role: MessageRole::Assistant,
            content_text: "All tests passed cleanly.".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 8,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    // Prune m2: is_pruned must become true while raw content_text & FTS5 remain intact!
    assert!(db
        .mark_message_pruned(&m2.id, Some("artifacts/m2.txt"))
        .await
        .unwrap());
    let m2_pruned = db.get_message(&m2.id).await.unwrap().unwrap();
    assert!(m2_pruned.is_pruned);
    assert_eq!(
        m2_pruned.raw_artifact_path.as_deref(),
        Some("artifacts/m2.txt")
    );
    assert!(m2_pruned.content_text.contains("secret_marker_991"));

    // FTS5 search finds pruned message raw content & punctuation queries safely
    let hits = db.search_messages(&bot.id, "alpha-7", 10).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, m1.id);

    let pruned_hits = db
        .search_messages(&bot.id, "secret_marker_991", 10)
        .await
        .unwrap();
    assert_eq!(pruned_hits.len(), 1);
    assert_eq!(pruned_hits[0].id, m2.id);

    // Compaction moves active window forward without deleting raw messages
    db.update_bot_compaction(&bot.id, Some("## Summary\nDeployed alpha-7."), Some(&m2.id))
        .await
        .unwrap();
    let active = db.list_active_messages(&bot.id).await.unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, m3.id);
    assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 3);
}

/// `search_messages` is the *active chat* search; `search_messages_for_bot`
/// is the vault. Clearing a conversation only sets `archived_at`, and the FTS
/// row survives that update, so the archive filter is what keeps a cleared
/// message out of the in-chat search while the vault still finds it.
#[tokio::test]
async fn active_chat_search_skips_archived_messages_but_the_vault_keeps_them() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;
    let msg = db
        .append_message(NewMessage {
            id: None,
            bot_id: bot.id.clone(),
            role: MessageRole::User,
            content_text: "archived_marker_42 stays".into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            token_count: 0,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let hits = db.search_messages(&bot.id, "archived_marker_42", 10).await.unwrap();
    assert_eq!(hits.len(), 1, "live message is searchable");
    assert_eq!(hits[0].id, msg.id);

    db.archive_bot_messages(&bot.id).await.unwrap();

    let hits = db.search_messages(&bot.id, "archived_marker_42", 10).await.unwrap();
    assert!(hits.is_empty(), "archived message must leave the chat search");

    let vault = db
        .search_messages_for_bot(&bot.id, "archived_marker_42", 10)
        .await
        .unwrap();
    assert_eq!(vault.len(), 1, "the vault still finds it");
    assert_eq!(vault[0].id, msg.id);
}

/// A natural-language question rarely satisfies every FTS term at once. The AND pass
/// finds nothing, so search must fall back to OR or recall degrades to "most recent".
#[tokio::test]
async fn message_search_falls_back_to_or_when_no_term_matches_all() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    db.append_message(NewMessage {
        id: None,
        bot_id: bot.id.clone(),
        role: MessageRole::User,
        content_text: "The deployment pipeline failed on the staging cluster".into(),
        tool_calls: vec![],
        tool_call_id: None,
        token_count: 12,
        raw_artifact_path: None,
    })
    .await
    .unwrap();

    // No single message contains every one of these words.
    let hits = db
        .search_messages(&bot.id, "how did the deployment fail yesterday", 10)
        .await
        .unwrap();
    assert_eq!(
        hits.len(),
        1,
        "OR fallback should surface the partial match"
    );
    assert!(hits[0].content_text.contains("deployment"));

    // A query that matches nothing at all must still return empty, not everything.
    let none = db
        .search_messages(&bot.id, "zzzznope qqqqnothere", 10)
        .await
        .unwrap();
    assert!(none.is_empty());
}

fn tool_call(id: &str, name: &str) -> ToolCallDto {
    ToolCallDto {
        id: id.to_string(),
        name: name.to_string(),
        arguments: serde_json::json!({ "path": "src/main.rs" }),
    }
}

fn assistant_turn_msg(bot_id: &str, tool_calls: Vec<ToolCallDto>) -> NewMessage {
    NewMessage {
        id: None,
        bot_id: bot_id.to_string(),
        role: MessageRole::Assistant,
        content_text: "Let me check those files.".into(),
        tool_calls,
        tool_call_id: None,
        token_count: 20,
        raw_artifact_path: None,
    }
}

fn tool_result_msg(bot_id: &str, call_id: &str, text: &str) -> NewMessage {
    NewMessage {
        id: None,
        bot_id: bot_id.to_string(),
        role: MessageRole::Tool,
        content_text: text.to_string(),
        tool_calls: vec![],
        tool_call_id: Some(call_id.to_string()),
        token_count: 5,
        raw_artifact_path: None,
    }
}

#[tokio::test]
async fn append_assistant_tool_turn_writes_all_rows_in_one_transaction() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let (assistant, tools) = db
        .append_assistant_tool_turn(
            assistant_turn_msg(
                &bot.id,
                vec![
                    tool_call("call_a", "read_file"),
                    tool_call("call_b", "list_dir"),
                ],
            ),
            vec![
                tool_result_msg(&bot.id, "call_a", "fn main() {}"),
                tool_result_msg(&bot.id, "call_b", "src/main.rs"),
            ],
        )
        .await
        .unwrap();

    assert_eq!(assistant.role, MessageRole::Assistant);
    assert_eq!(assistant.tool_calls.len(), 2);
    assert_eq!(assistant.tool_call_id, None);
    assert_eq!(tools.len(), 2);
    assert!(tools.iter().all(|t| t.role == MessageRole::Tool));

    let active = db.list_active_messages(&bot.id).await.unwrap();
    assert_eq!(active.len(), 3);
    assert_eq!(active[0].id, assistant.id);
    assert_eq!(active[0].role, MessageRole::Assistant);
    assert_eq!(active[1].id, tools[0].id);
    assert_eq!(active[1].role, MessageRole::Tool);
    assert_eq!(active[1].tool_call_id.as_deref(), Some("call_a"));
    assert_eq!(active[2].id, tools[1].id);
    assert_eq!(active[2].role, MessageRole::Tool);
    assert_eq!(active[2].tool_call_id.as_deref(), Some("call_b"));

    // Every declared call id has exactly one matching tool row.
    let declared: Vec<&str> = active[0].tool_calls.iter().map(|c| c.id.as_str()).collect();
    for call_id in declared {
        assert_eq!(
            active
                .iter()
                .filter(|m| m.tool_call_id.as_deref() == Some(call_id))
                .count(),
            1
        );
    }
}

#[tokio::test]
async fn append_assistant_tool_turn_without_tool_calls_matches_append_message() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let (assistant, tools) = db
        .append_assistant_tool_turn(
            NewMessage {
                content_text: "Done.".into(),
                ..assistant_turn_msg(&bot.id, vec![])
            },
            vec![],
        )
        .await
        .unwrap();

    assert_eq!(assistant.content_text, "Done.");
    assert!(tools.is_empty());
    assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 1);
}

#[tokio::test]
async fn append_assistant_tool_turn_rejects_unknown_tool_call_id_and_writes_nothing() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let err = db
        .append_assistant_tool_turn(
            assistant_turn_msg(&bot.id, vec![tool_call("call_a", "read_file")]),
            vec![tool_result_msg(&bot.id, "call_zzz", "nope")],
        )
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");

    assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 0);
    assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 0);

    // A stray extra result is rejected too, even when the declared calls are all covered.
    let err = db
        .append_assistant_tool_turn(
            assistant_turn_msg(&bot.id, vec![tool_call("call_a", "read_file")]),
            vec![
                tool_result_msg(&bot.id, "call_a", "ok"),
                tool_result_msg(&bot.id, "call_extra", "surprise"),
            ],
        )
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");
    assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 0);
}

#[tokio::test]
async fn append_assistant_tool_turn_rejects_fewer_results_than_calls() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let err = db
        .append_assistant_tool_turn(
            assistant_turn_msg(
                &bot.id,
                vec![
                    tool_call("call_a", "read_file"),
                    tool_call("call_b", "list_dir"),
                ],
            ),
            vec![tool_result_msg(&bot.id, "call_a", "only one")],
        )
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Validation(_)), "got {err:?}");
    assert_eq!(db.list_messages(&bot.id).await.unwrap().len(), 0);
}

#[tokio::test]
async fn archive_hides_from_lists_but_vault_search_still_finds() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let first = append_text(
        &db,
        &bot.id,
        MessageRole::User,
        "kuzey ruzgari esti bugun",
        4,
    )
    .await;
    append_text(&db, &bot.id, MessageRole::Assistant, "kuzey gelen cevap", 6).await;
    db.update_bot_compaction(&bot.id, Some("ozet"), Some(&first.id))
        .await
        .unwrap();
    assert_eq!(db.list_active_messages(&bot.id).await.unwrap().len(), 1);

    assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 2);
    assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 0);
    assert!(db.list_messages(&bot.id).await.unwrap().is_empty());
    assert!(db.list_active_messages(&bot.id).await.unwrap().is_empty());

    let vault = db
        .search_messages_for_bot(&bot.id, "kuzey", 10)
        .await
        .unwrap();
    assert_eq!(vault.len(), 2);
    assert_eq!(vault[0].content_text, "kuzey gelen cevap");
    assert_eq!(vault[1].content_text, "kuzey ruzgari esti bugun");
    assert!(db
        .search_messages_for_bot("bot_missing", "kuzey", 10)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn list_messages_paged_pages_newest_first_then_ascends() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let mut ids = Vec::new();
    for content in [
        "sayfa bir",
        "sayfa iki",
        "sayfa uc",
        "sayfa dort",
        "sayfa bes",
    ] {
        let msg = append_text(&db, &bot.id, MessageRole::User, content, 1).await;
        ids.push(msg.id);
    }
    let contents = |page: &[MessageDto]| -> Vec<String> {
        page.iter().map(|m| m.content_text.clone()).collect()
    };

    let latest = db.list_messages_paged(&bot.id, None, 3).await.unwrap();
    assert_eq!(
        contents(&latest),
        vec![
            "sayfa uc".to_string(),
            "sayfa dort".to_string(),
            "sayfa bes".to_string()
        ]
    );

    let older = db
        .list_messages_paged(&bot.id, Some(ids[2].clone()), 2)
        .await
        .unwrap();
    assert_eq!(
        contents(&older),
        vec!["sayfa bir".to_string(), "sayfa iki".to_string()]
    );

    let before_first = db
        .list_messages_paged(&bot.id, Some(ids[0].clone()), 100)
        .await
        .unwrap();
    assert!(before_first.is_empty());

    let all = db.list_messages_paged(&bot.id, None, 100).await.unwrap();
    assert_eq!(all.len(), 5);
    assert_eq!(all[0].content_text, "sayfa bir");

    assert!(db
        .list_messages_paged(&bot.id, Some("msg_yok".into()), 10)
        .await
        .unwrap()
        .is_empty());

    // Archived rows never enter a page.
    assert_eq!(db.archive_bot_messages(&bot.id).await.unwrap(), 5);
    assert!(db
        .list_messages_paged(&bot.id, None, 100)
        .await
        .unwrap()
        .is_empty());
}
