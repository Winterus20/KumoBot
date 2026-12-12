use super::*;

/// A shipped v3 install must pick up the `shell_jobs` table on the next daemon start
/// without disturbing existing rows.
#[tokio::test]
async fn migration_v4_applies_on_top_of_an_existing_v3_database() {
    let temp_dir = std::env::temp_dir().join(format!("kumo_store_v4_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("kumo.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        crate::schema::configure_pragmas(&conn, false).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at TEXT NOT NULL
            );",
        )
        .unwrap();
        for migration in crate::schema::MIGRATIONS.iter().filter(|m| m.version <= 3) {
            conn.execute_batch(migration.sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                params![migration.version, migration.name, Utc::now().to_rfc3339()],
            )
            .unwrap();
        }
    }

    let db = Db::open(&db_path).unwrap();
    let (version, has_shell_jobs): (i64, i64) = db
        .with_conn_sync(|conn| {
            let version: i64 =
                conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })?;
            let has_shell_jobs: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'shell_jobs'",
                [],
                |r| r.get(0),
            )?;
            Ok((version, has_shell_jobs))
        })
        .unwrap();
    assert_eq!(version, crate::schema::MIGRATIONS.last().unwrap().version);
    assert_eq!(has_shell_jobs, 1);

    let job = sample_shell_job("job_v4", "bot_v4", ShellJobStatus::Running);
    db.insert_shell_job(job.clone()).await.unwrap();
    assert_eq!(db.get_shell_job("job_v4").await.unwrap(), Some(job));

    drop(db);
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn migration_v3_upgrades_an_existing_v2_database() {
    let temp_dir = std::env::temp_dir().join(format!("kumo_store_v3_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("kumo.db");

    // Build a database that looks like a shipped v2 install: migrations 1 and 2 only.
    {
        let conn = Connection::open(&db_path).unwrap();
        crate::schema::configure_pragmas(&conn, false).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at TEXT NOT NULL
            );",
        )
        .unwrap();
        for migration in crate::schema::MIGRATIONS.iter().filter(|m| m.version <= 2) {
            conn.execute_batch(migration.sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                params![migration.version, migration.name, Utc::now().to_rfc3339()],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO usage_records (provider, model, prompt_tokens, created_at)
             VALUES ('Anthropic', 'claude-sonnet-4', 42, '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
    }

    // Opening runs v3 (and every later migration) over the pre-existing data.
    let db = Db::open(&db_path).unwrap();
    let (version, rows): (i64, i64) = db
        .with_conn_sync(|conn| {
            let version: i64 =
                conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })?;
            let rows: i64 =
                conn.query_row("SELECT COUNT(*) FROM turn_journal", [], |r| r.get(0))?;
            Ok((version, rows))
        })
        .unwrap();
    assert_eq!(version, crate::schema::MIGRATIONS.last().unwrap().version);
    assert_eq!(rows, 0);

    // Migration v13 wipes usage_records, so the pre-existing v2 row does
    // not survive the full upgrade; totals restart from zero.
    let totals = db.get_usage_totals().await.unwrap();
    assert_eq!(totals.total_prompt_tokens, 0);
    assert_eq!(totals.total_cache_creation_tokens, 0);

    drop(db);
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn migration_v3_applies_once_and_reruns_are_noops() {
    let db = Db::open_in_memory().unwrap();

    let (max_version, applied, has_cache_creation_col): (i64, i64, i64) = db
        .with_conn_sync(|conn| {
            let max_version: i64 = conn.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )?;
            let applied: i64 =
                conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))?;
            let has_cache_creation_col: i64 = conn.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('usage_records') WHERE name = 'cache_creation_tokens'",
                [],
                |r| r.get(0),
            )?;
            Ok((max_version, applied, has_cache_creation_col))
        })
        .unwrap();

    assert_eq!(
        max_version,
        crate::schema::MIGRATIONS.last().unwrap().version
    );
    assert_eq!(applied, crate::schema::MIGRATIONS.len() as i64);
    assert_eq!(has_cache_creation_col, 1);

    // Re-running the runner must not re-apply v3 (which contains a non-idempotent ALTER).
    db.with_conn_sync(crate::schema::run_migrations).unwrap();
    let applied_after: i64 = db
        .with_conn_sync(|conn| {
            conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
                .map_err(StoreError::from)
        })
        .unwrap();
    assert_eq!(applied_after, crate::schema::MIGRATIONS.len() as i64);
}

#[tokio::test]
async fn migration_v17_creates_ui_prefs_and_roundtrips() {
    let db = Db::open_in_memory().unwrap();

    let (max_version, has_ui_prefs): (i64, i64) = db
        .with_conn_sync(|conn| {
            let version: i64 =
                conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })?;
            let has_table: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'ui_prefs'",
                [],
                |r| r.get(0),
            )?;
            Ok((version, has_table))
        })
        .unwrap();
    assert_eq!(
        max_version,
        crate::schema::MIGRATIONS.last().unwrap().version
    );
    assert_eq!(has_ui_prefs, 1);

    // Unset scope/key reads back as None, then set/get round-trips and
    // re-setting the same key upserts instead of conflicting.
    assert_eq!(
        db.get_ui_pref("global", "header_model_prefs")
            .await
            .unwrap(),
        None
    );
    db.set_ui_pref("global", "header_model_prefs", r#"{"visible":{}}"#)
        .await
        .unwrap();
    assert_eq!(
        db.get_ui_pref("global", "header_model_prefs")
            .await
            .unwrap()
            .as_deref(),
        Some(r#"{"visible":{}}"#)
    );
    db.set_ui_pref(
        "global",
        "header_model_prefs",
        r#"{"visible":{"a":["m1"]}}"#,
    )
    .await
    .unwrap();
    assert_eq!(
        db.get_ui_pref("global", "header_model_prefs")
            .await
            .unwrap()
            .as_deref(),
        Some(r#"{"visible":{"a":["m1"]}}"#)
    );
    // Scopes are independent namespaces.
    assert_eq!(
        db.get_ui_pref("other", "header_model_prefs").await.unwrap(),
        None
    );
}
