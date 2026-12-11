use super::*;

#[tokio::test]
async fn memories_crud_and_fts5_after_update() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let mem = db
        .add_memory(NewMemory {
            id: None,
            bot_id: bot.id.clone(),
            scope: "global".into(),
            kind: "preference".into(),
            content: "User prefers Rust and Windows PowerShell 5.1".into(),
        })
        .await
        .unwrap();

    let found = db.search_memories(&bot.id, "PowerShell", 10).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, mem.id);

    db.update_memory(&mem.id, "User prefers TypeScript and Vite")
        .await
        .unwrap();
    assert!(db
        .search_memories(&bot.id, "PowerShell", 10)
        .await
        .unwrap()
        .is_empty());
    let updated_hits = db.search_memories(&bot.id, "Vite", 10).await.unwrap();
    assert_eq!(updated_hits.len(), 1);

    assert!(db.delete_memory(&mem.id).await.unwrap());
    assert!(db
        .search_memories(&bot.id, "Vite", 10)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn pinned_memories_set_list_and_unpin() {
    let db = Db::open_in_memory().unwrap();
    let bot = setup_bot(&db).await;

    let mk = |content: &str| NewMemory {
        id: None,
        bot_id: bot.id.clone(),
        scope: "user".into(),
        kind: "fact".into(),
        content: content.into(),
    };
    let a = db.add_memory(mk("birinci bilgi")).await.unwrap();
    let b = db.add_memory(mk("ikinci bilgi")).await.unwrap();
    assert!(!a.pinned && !b.pinned);
    assert!(db.list_pinned_memories(&bot.id).await.unwrap().is_empty());

    let pinned_a = db.set_memory_pinned(&a.id, true).await.unwrap().unwrap();
    assert!(pinned_a.pinned);

    db.set_memory_pinned(&b.id, true).await.unwrap().unwrap();
    let pinned = db.list_pinned_memories(&bot.id).await.unwrap();
    assert_eq!(pinned.len(), 2);
    assert_eq!(pinned[0].id, b.id);
    assert_eq!(pinned[1].id, a.id);
    assert!(pinned.iter().all(|m| m.pinned));

    // The regular listing carries the same flag.
    let all = db.list_memories(&bot.id, None, 10).await.unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|m| m.pinned));

    let unpinned = db.set_memory_pinned(&a.id, false).await.unwrap().unwrap();
    assert!(!unpinned.pinned);
    let pinned = db.list_pinned_memories(&bot.id).await.unwrap();
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].id, b.id);

    assert_eq!(
        db.set_memory_pinned("mem_missing", true).await.unwrap(),
        None
    );
    assert!(db
        .list_pinned_memories("bot_missing")
        .await
        .unwrap()
        .is_empty());
}
