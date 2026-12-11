use super::*;

#[tokio::test]
async fn plugin_kv_and_events_cursor_sync() {
    let db = Db::open_in_memory().unwrap();
    db.kv_set("channel-telegram", "offset", &serde_json::json!(12345))
        .await
        .unwrap();
    assert_eq!(
        db.kv_get("channel-telegram", "offset").await.unwrap(),
        Some(serde_json::json!(12345))
    );
    assert_eq!(db.kv_list("channel-telegram").await.unwrap().len(), 1);
    assert!(db.kv_delete("channel-telegram", "offset").await.unwrap());
    assert_eq!(db.kv_get("channel-telegram", "offset").await.unwrap(), None);

    let e1 = db
        .append_event(
            Some("bot_1"),
            &EventKind::TextDelta {
                turn_id: "t1".into(),
                delta: "Hello".into(),
            },
        )
        .await
        .unwrap();
    let e2 = db
        .append_event(
            Some("bot_1"),
            &EventKind::TextDelta {
                turn_id: "t1".into(),
                delta: " world".into(),
            },
        )
        .await
        .unwrap();

    assert_eq!(e1.event_id, 1);
    assert_eq!(e2.event_id, 2);
    assert_eq!(e1.bot_id.as_deref(), Some("bot_1"));
    assert_eq!(e2.bot_id.as_deref(), Some("bot_1"));

    let since_1 = db.events_since(1, None).await.unwrap();
    assert_eq!(since_1.len(), 1);
    assert_eq!(since_1[0].event_id, 2);
    assert_eq!(db.latest_event_id().await.unwrap(), 2);
}
