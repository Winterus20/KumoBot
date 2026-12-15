use super::run_migrations;
use rusqlite::{Connection, OptionalExtension};

fn column_names(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .expect("prepare table_info");
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .expect("query table_info");
    rows.map(|r| r.expect("column name")).collect()
}

#[test]
fn fresh_database_reaches_the_newest_version_with_every_table() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn).unwrap();

    let usage_columns = column_names(&conn, "usage_records");
    for expected in [
        "cost_known",
        "usage_estimated",
        "meter_source",
        "cache_creation_tokens",
    ] {
        assert!(
            usage_columns.iter().any(|c| c == expected),
            "usage_records is missing {expected}: {usage_columns:?}"
        );
    }

    // Both branches' tables must exist side by side.
    for table in ["turn_journal", "shell_jobs", "usage_quota_observations"] {
        assert!(
            !column_names(&conn, table).is_empty(),
            "{table} was not created"
        );
    }

    // Migration v8 adds the per-window quota columns to the quota table.
    let quota_columns = column_names(&conn, "usage_quota_observations");
    for expected in ["window_label", "wallet_usd"] {
        assert!(
            quota_columns.iter().any(|c| c == expected),
            "usage_quota_observations is missing {expected}: {quota_columns:?}"
        );
    }

    // Migration v13 (bot_single_chat): there is no sessions table; the
    // bot is the chat. Bots carry the compaction columns, and every
    // former session-keyed column is bot_id now (or gone entirely).
    assert!(
        column_names(&conn, "sessions").is_empty(),
        "sessions table must not exist after v13"
    );
    let bot_columns = column_names(&conn, "bots");
    for expected in [
        "compaction_summary",
        "compacted_up_to_message_id",
        "deleted_at",
    ] {
        assert!(
            bot_columns.iter().any(|c| c == expected),
            "bots is missing {expected}: {bot_columns:?}"
        );
    }
    let bot_message_columns = column_names(&conn, "messages");
    assert!(
        bot_message_columns.iter().any(|c| c == "bot_id"),
        "messages is missing bot_id: {bot_message_columns:?}"
    );
    assert!(
        !bot_message_columns.iter().any(|c| c == "session_id"),
        "messages still has session_id: {bot_message_columns:?}"
    );
    let fts_columns = column_names(&conn, "messages_fts");
    assert!(
        fts_columns.iter().any(|c| c == "bot_id"),
        "messages_fts is missing bot_id: {fts_columns:?}"
    );
    assert!(
        !fts_columns.iter().any(|c| c == "session_id"),
        "messages_fts still has session_id: {fts_columns:?}"
    );
    for table in [
        "memories",
        "approvals",
        "events",
        "usage_records",
        "turn_journal",
        "turns",
        "shell_jobs",
        "usage_quota_observations",
        "tool_policies",
    ] {
        let cols = column_names(&conn, table);
        assert!(
            !cols.iter().any(|c| c == "session_id")
                && !cols.iter().any(|c| c == "source_session_id"),
            "{table} still has a session column: {cols:?}"
        );
    }
    let message_columns = column_names(&conn, "messages");
    assert!(
        message_columns.iter().any(|c| c == "archived_at"),
        "messages is missing archived_at: {message_columns:?}"
    );
    let memory_columns = column_names(&conn, "memories");
    assert!(
        memory_columns.iter().any(|c| c == "pinned"),
        "memories is missing pinned: {memory_columns:?}"
    );

    // Migration v23 creates the verified action-replay cache: one row per
    // (bot, app, normalized intent, tree signature) tuple, with its hit
    // bookkeeping. The unique index is what makes `upsert` idempotent.
    let replay_columns = column_names(&conn, "computer_action_replay");
    for expected in [
        "id",
        "bot_id",
        "app_id",
        "intent_norm",
        "tree_sig",
        "steps_json",
        "hits",
        "created_at",
        "last_hit_at",
    ] {
        assert!(
            replay_columns.iter().any(|c| c == expected),
            "computer_action_replay is missing {expected}: {replay_columns:?}"
        );
    }
    let replay_key_index: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'index'
             AND name = 'idx_computer_action_replay_key'",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    let replay_key_index = replay_key_index.expect("v23 must create the unique key index");
    assert!(
        replay_key_index.contains("UNIQUE"),
        "the key index must be unique: {replay_key_index}"
    );
    for expected in ["bot_id", "app_id", "intent_norm", "tree_sig"] {
        assert!(
            replay_key_index.contains(expected),
            "the key index is missing {expected}: {replay_key_index}"
        );
    }

    // The cache-write column carries DEFAULT 0, so rows written before it existed read
    // back as zero rather than NULL (the value was never recorded, and a bot total
    // spanning them is a lower bound).
    let default_value: i64 = conn
        .query_row(
            "SELECT CAST(dflt_value AS INTEGER) FROM pragma_table_info('usage_records')
             WHERE name = 'cache_creation_tokens'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(default_value, 0);

    let latest: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(latest, super::MIGRATIONS.last().unwrap().version);

    // A second boot must not re-apply anything or duplicate a column.
    run_migrations(&mut conn).unwrap();
    assert_eq!(
        column_names(&conn, "usage_records")
            .iter()
            .filter(|c| *c == "cache_creation_tokens")
            .count(),
        1
    );
}

/// The hazard this rebase introduced: our branch shipped a v3 named
/// `usage_meter_truthfulness_and_quota_observations`, and `main` shipped a *different*
/// v3 named `turn_journal_and_tool_policies`. A developer database that ran our branch
/// records version 3 with OUR name, so a purely numeric `version > max(version)` gate
/// would skip `main`'s v3 forever - leaving `turn_journal` missing and breaking the
/// agent loop at runtime, with no error at migration time.
#[test]
fn database_from_the_diverged_v3_branch_gains_both_schemas() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn).unwrap();

    // Rewind to the state our pre-rebase draft left behind: version 3 recorded under
    // our old name, `main`'s v3 tables absent, and no v4/v5.
    conn.execute_batch(
        "DROP TABLE IF EXISTS turn_journal;
         DROP TABLE IF EXISTS turns;
         DROP TABLE IF EXISTS tool_policies;
         DROP TABLE IF EXISTS shell_jobs;
         DROP TABLE IF EXISTS usage_quota_observations;
         DELETE FROM schema_migrations WHERE version >= 3;
         INSERT INTO schema_migrations (version, name, applied_at)
         VALUES (3, 'usage_meter_truthfulness_and_quota_observations', '2026-12-01T00:00:00Z');",
    )
    .unwrap();

    assert!(column_names(&conn, "turn_journal").is_empty());

    run_migrations(&mut conn).unwrap();

    // `main`'s v3 must now exist again...
    assert!(
        !column_names(&conn, "turn_journal").is_empty(),
        "turn_journal is missing: the diverged version 3 skipped main's migration"
    );
    // ...and so must the later migrations and our quota table.
    assert!(!column_names(&conn, "shell_jobs").is_empty());
    assert!(!column_names(&conn, "usage_quota_observations").is_empty());
    // The recorded name is corrected to what this build declares.
    let (v3_name, latest): (String, i64) = conn
        .query_row(
            "SELECT (SELECT name FROM schema_migrations WHERE version = 3),
                    (SELECT MAX(version) FROM schema_migrations)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(v3_name, "turn_journal_and_tool_policies");
    assert_eq!(latest, super::MIGRATIONS.last().unwrap().version);
    assert!(
        column_names(&conn, "bots")
            .iter()
            .any(|c| c == "appearance_json"),
        "migration v6 must add bots.appearance_json"
    );
}

#[test]
fn earlier_v3_draft_without_the_cache_write_column_is_repaired_in_place() {
    // Same diverged-draft database, but the column was never added at all. The name
    // check re-applies v3 and v5, and every ALTER is guarded, so the column appears
    // exactly once without a "duplicate column" failure.
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn).unwrap();
    conn.execute_batch(
        "ALTER TABLE usage_records DROP COLUMN cache_creation_tokens;
         INSERT INTO usage_records (bot_id, provider, model, prompt_tokens,
                                    completion_tokens, cached_tokens, estimated_cost_usd,
                                    created_at)
         VALUES ('bot_old', 'OpenAiCompat', 'legacy', 10, 5, 0, 0.001,
                 '2026-01-01T00:00:00Z');",
    )
    .unwrap();
    assert!(!column_names(&conn, "usage_records")
        .iter()
        .any(|c| c == "cache_creation_tokens"));

    run_migrations(&mut conn).unwrap();

    assert!(column_names(&conn, "usage_records")
        .iter()
        .any(|c| c == "cache_creation_tokens"));
    // The row written before the repair keeps its data and reads back as zero.
    let (prompt, cache_write): (i64, i64) = conn
        .query_row(
            "SELECT prompt_tokens, cache_creation_tokens FROM usage_records WHERE bot_id = 'bot_old'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(prompt, 10);
    assert_eq!(cache_write, 0);

    // Running it again is a no-op, so `Db::open` stays safe on every boot.
    run_migrations(&mut conn).unwrap();
    assert_eq!(
        column_names(&conn, "usage_records")
            .iter()
            .filter(|c| *c == "cache_creation_tokens")
            .count(),
        1
    );
}

#[test]
fn v6_database_with_mock_provider_row_is_migrated_to_open_ai_compat() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn).unwrap();

    // Rewind to a v6-shaped database holding a legacy mock bot row (the
    // provider column is free TEXT, so the old string is still storable).
    conn.execute_batch("DELETE FROM schema_migrations WHERE version >= 7;")
        .unwrap();
    conn.execute_batch(
        "INSERT INTO bots (id, name, role, provider, model, base_url, system_prompt, is_primary, enabled_plugins_json, max_delegation_depth, created_at, updated_at) VALUES ('bot_mock', 'Legacy', 'worker', 'mock', 'mock-1', NULL, 'legacy prompt', 0, '[]', 3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
    )
    .unwrap();

    run_migrations(&mut conn).unwrap();

    let provider: String = conn
        .query_row("SELECT provider FROM bots WHERE id = 'bot_mock'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(provider, "open_ai_compat");
    let latest: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(latest, super::MIGRATIONS.last().unwrap().version);

    // Re-running stays a no-op for the migrated row.
    run_migrations(&mut conn).unwrap();
    let provider: String = conn
        .query_row("SELECT provider FROM bots WHERE id = 'bot_mock'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(provider, "open_ai_compat");
}

#[test]
fn v7_database_gains_quota_window_columns_and_index() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&mut conn).unwrap();

    // Rewind to a v7-shaped database: no window columns, no v8 index, and one
    // observation written in the old shape.
    conn.execute_batch(
        "DROP INDEX IF EXISTS idx_usage_quota_observations_provider_window;
         ALTER TABLE usage_quota_observations DROP COLUMN wallet_usd;
         ALTER TABLE usage_quota_observations DROP COLUMN window_label;
         DELETE FROM schema_migrations WHERE version >= 8;
         INSERT INTO usage_quota_observations
             (bot_id, provider, source, remaining_percentage, used, size,
              reset_at, is_unlimited, raw_json, observed_at)
         VALUES ('bot_old', 'CopilotSdk', 'copilot', 62.5, 375, 1000, NULL, 0,
                 '{}', '2026-12-01T00:00:00Z');",
    )
    .unwrap();
    let before = column_names(&conn, "usage_quota_observations");
    assert!(!before.iter().any(|c| c == "window_label"));
    assert!(!before.iter().any(|c| c == "wallet_usd"));

    run_migrations(&mut conn).unwrap();

    let after = column_names(&conn, "usage_quota_observations");
    for expected in ["window_label", "wallet_usd"] {
        assert!(
            after.iter().any(|c| c == expected),
            "usage_quota_observations is missing {expected} after upgrade: {after:?}"
        );
    }
    let index: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'index'
             AND name = 'idx_usage_quota_observations_provider_window'",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert!(
        index.is_some(),
        "migration v8 must create the provider/window index"
    );

    // Migration v13 wipes quota observations, so the pre-v8 row does not
    // survive the upgrade; only the rebuilt empty table remains. (The
    // legacy default label itself is covered by the fresh-database path
    // and by store-level quota tests.)
    let surviving: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM usage_quota_observations WHERE bot_id = 'bot_old'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(surviving, 0);
    let latest: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(latest, super::MIGRATIONS.last().unwrap().version);

    // Re-running stays a no-op and never duplicates a column.
    run_migrations(&mut conn).unwrap();
    assert_eq!(
        column_names(&conn, "usage_quota_observations")
            .iter()
            .filter(|c| *c == "window_label")
            .count(),
        1
    );
}

#[test]
fn v12_database_upgrades_to_bot_single_chat_preserving_bots_and_policies() {
    // A database in its exact v12 shape: sessions table present, every
    // chat-keyed table still carrying session_id, schema_migrations
    // recorded through v12. Migration v13 must drop the sessions table,
    // wipe the chat-keyed tables, rebuild them bot-keyed, and preserve
    // bots (with provider config), plugin KV and tool policies.
    let mut conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        r#"
        CREATE TABLE bots (
            id TEXT PRIMARY KEY, name TEXT NOT NULL, role TEXT NOT NULL,
            provider TEXT NOT NULL, model TEXT NOT NULL, base_url TEXT,
            system_prompt TEXT NOT NULL, is_primary INTEGER NOT NULL DEFAULT 0,
            enabled_plugins_json TEXT NOT NULL DEFAULT '[]',
            max_delegation_depth INTEGER NOT NULL DEFAULT 3,
            provider_config_json TEXT NOT NULL DEFAULT '{}',
            appearance_json TEXT NOT NULL DEFAULT '{}',
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL
        );
        CREATE TABLE sessions (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            title TEXT NOT NULL, summary_markdown TEXT,
            compacted_up_to_msg_id TEXT,
            status TEXT NOT NULL DEFAULT 'active',
            is_default INTEGER NOT NULL DEFAULT 0, closed_at TEXT,
            kind TEXT NOT NULL DEFAULT 'extra', parent_session_id TEXT,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL
        );
        CREATE TABLE messages (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            role TEXT NOT NULL, content_text TEXT NOT NULL,
            tool_calls_json TEXT NOT NULL DEFAULT '[]', tool_call_id TEXT,
            token_count INTEGER NOT NULL DEFAULT 0,
            is_pruned INTEGER NOT NULL DEFAULT 0, raw_artifact_path TEXT,
            archived_at TEXT, created_at TEXT NOT NULL
        );
        CREATE VIRTUAL TABLE messages_fts USING fts5(
            message_id UNINDEXED, session_id UNINDEXED, content_text
        );
        CREATE TABLE memories (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            scope TEXT NOT NULL, kind TEXT NOT NULL, content TEXT NOT NULL,
            source_session_id TEXT, created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL, pinned INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE approvals (
            id TEXT PRIMARY KEY, session_id TEXT, bot_id TEXT,
            kind TEXT NOT NULL, summary TEXT NOT NULL,
            payload_json TEXT NOT NULL, status TEXT NOT NULL,
            decided_by TEXT, decided_at TEXT, created_at TEXT NOT NULL
        );
        CREATE TABLE events (
            event_id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT,
            kind TEXT NOT NULL, payload_json TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE plugin_kv (
            plugin_id TEXT NOT NULL, key TEXT NOT NULL,
            value_json TEXT NOT NULL, updated_at TEXT NOT NULL,
            PRIMARY KEY (plugin_id, key)
        );
        CREATE TABLE usage_records (
            id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, bot_id TEXT,
            provider TEXT NOT NULL, model TEXT NOT NULL,
            prompt_tokens INTEGER NOT NULL DEFAULT 0,
            completion_tokens INTEGER NOT NULL DEFAULT 0,
            cached_tokens INTEGER NOT NULL DEFAULT 0,
            cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
            estimated_cost_usd REAL NOT NULL DEFAULT 0.0,
            cost_known INTEGER NOT NULL DEFAULT 1,
            usage_estimated INTEGER NOT NULL DEFAULT 0,
            meter_source TEXT NOT NULL DEFAULT 'api_priced',
            created_at TEXT NOT NULL
        );
        CREATE TABLE turn_journal (
            turn_id TEXT NOT NULL, session_id TEXT NOT NULL,
            step_index INTEGER NOT NULL, kind TEXT NOT NULL,
            payload_json TEXT NOT NULL, created_at TEXT NOT NULL,
            PRIMARY KEY (turn_id, step_index)
        );
        CREATE TABLE turns (
            turn_id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
            status TEXT NOT NULL, stop_reason TEXT,
            started_at TEXT NOT NULL, ended_at TEXT
        );
        CREATE TABLE tool_policies (
            id TEXT PRIMARY KEY, bot_id TEXT, tool_name TEXT NOT NULL,
            scope TEXT NOT NULL, session_id TEXT, pattern TEXT,
            created_at TEXT NOT NULL
        );
        CREATE TABLE shell_jobs (
            job_id TEXT PRIMARY KEY, session_id TEXT NOT NULL, bot_id TEXT,
            turn_id TEXT, command TEXT NOT NULL, cwd TEXT NOT NULL,
            pid INTEGER, pgid INTEGER, boot_id TEXT, proc_starttime INTEGER,
            status TEXT NOT NULL, exit_code INTEGER,
            output_path TEXT NOT NULL, sentinel_path TEXT NOT NULL,
            started_at TEXT NOT NULL, ended_at TEXT, last_seen_at TEXT
        );
        CREATE TABLE usage_quota_observations (
            id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL,
            provider TEXT NOT NULL, source TEXT NOT NULL,
            remaining_percentage REAL, used INTEGER, size INTEGER,
            reset_at TEXT, is_unlimited INTEGER NOT NULL DEFAULT 0,
            raw_json TEXT NOT NULL DEFAULT '{}', observed_at TEXT NOT NULL,
            window_label TEXT NOT NULL DEFAULT 'quota', wallet_usd REAL
        );
        CREATE TABLE schema_migrations (
            version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at TEXT NOT NULL
        );
        INSERT INTO schema_migrations (version, name, applied_at) VALUES
            (1, 'initial_v1_schema', '2026-01-01T00:00:00Z'),
            (2, 'add_bot_provider_config', '2026-01-01T00:00:00Z'),
            (3, 'turn_journal_and_tool_policies', '2026-01-01T00:00:00Z'),
            (4, 'background_jobs', '2026-01-01T00:00:00Z'),
            (5, 'usage_meter_and_quota_observations', '2026-01-01T00:00:00Z'),
            (6, 'bot_appearance_json', '2026-01-01T00:00:00Z'),
            (7, 'mock_provider_to_open_ai_compat', '2026-01-01T00:00:00Z'),
            (8, 'quota_window_label_and_wallet', '2026-01-01T00:00:00Z'),
            (9, 'session_lifecycle', '2026-01-01T00:00:00Z'),
            (10, 'session_kind_parent', '2026-01-01T00:00:00Z'),
            (11, 'message_archive', '2026-01-01T00:00:00Z'),
            (12, 'memory_pinned', '2026-01-01T00:00:00Z');
        INSERT INTO bots (id, name, role, provider, model, base_url, system_prompt,
                          is_primary, enabled_plugins_json, max_delegation_depth,
                          provider_config_json, appearance_json, created_at, updated_at)
        VALUES ('bot_keep', 'Keeper', 'primary', 'anthropic', 'm1', NULL, 'prompt', 1,
                '[]', 3, 'keep-provider-config', '{}',
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
        INSERT INTO sessions (id, bot_id, title, created_at, updated_at)
        VALUES ('sess_keep', 'bot_keep', 'Old chat', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
        INSERT INTO messages (id, session_id, role, content_text, created_at)
        VALUES ('msg_keep', 'sess_keep', 'user', 'hello v12', '2026-01-01T00:00:00Z');
        INSERT INTO memories (id, bot_id, scope, kind, content, source_session_id, created_at, updated_at)
        VALUES ('mem_keep', 'bot_keep', 'fact', 'fact', 'remembered', 'sess_keep',
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
        INSERT INTO approvals (id, session_id, bot_id, kind, summary, payload_json, status, created_at)
        VALUES ('apr_keep', 'sess_keep', 'bot_keep', 'shell_exec', 'run it', '{}', 'pending',
                '2026-01-01T00:00:00Z');
        INSERT INTO events (session_id, kind, payload_json, created_at)
        VALUES ('sess_keep', 'text_delta', '{}', '2026-01-01T00:00:00Z');
        INSERT INTO plugin_kv (plugin_id, key, value_json, updated_at)
        VALUES ('plug', 'k', 'v1', '2026-01-01T00:00:00Z');
        INSERT INTO usage_records (session_id, bot_id, provider, model, prompt_tokens,
            completion_tokens, cached_tokens, cache_creation_tokens, estimated_cost_usd,
            cost_known, usage_estimated, meter_source, created_at)
        VALUES ('sess_keep', 'bot_keep', 'OpenAiCompat', 'm', 1, 1, 0, 0, 0.1, 1, 0,
                'api_priced', '2026-01-01T00:00:00Z');
        INSERT INTO turn_journal (turn_id, session_id, step_index, kind, payload_json, created_at)
        VALUES ('turn_keep', 'sess_keep', 0, 'step', '{}', '2026-01-01T00:00:00Z');
        INSERT INTO turns (turn_id, session_id, status, started_at)
        VALUES ('turn_keep', 'sess_keep', 'running', '2026-01-01T00:00:00Z');
        INSERT INTO tool_policies (id, bot_id, tool_name, scope, session_id, pattern, created_at)
        VALUES ('pol_keep', 'bot_keep', 'shell_exec', 'session', 'sess_keep', 'cargo test',
                '2026-01-01T00:00:00Z');
        INSERT INTO shell_jobs (job_id, session_id, bot_id, command, cwd, status,
            output_path, sentinel_path, started_at)
        VALUES ('job_keep', 'sess_keep', 'bot_keep', 'ls', '.', 'running', 'out', 'out.exit',
                '2026-01-01T00:00:00Z');
        INSERT INTO usage_quota_observations (session_id, provider, source, observed_at)
        VALUES ('sess_keep', 'CopilotSdk', 'copilot', '2026-01-01T00:00:00Z');
        "#,
    )
    .unwrap();

    run_migrations(&mut conn).unwrap();

    // Bots are preserved, including provider config, and gain the
    // compaction columns (null until the first compaction).
    let (bot_name, provider_config): (String, String) = conn
        .query_row(
            "SELECT name, provider_config_json FROM bots WHERE id = 'bot_keep'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(bot_name, "Keeper");
    assert_eq!(provider_config, "keep-provider-config");
    let bot_columns = column_names(&conn, "bots");
    for expected in [
        "compaction_summary",
        "compacted_up_to_message_id",
        "deleted_at",
    ] {
        assert!(
            bot_columns.iter().any(|c| c == expected),
            "bots is missing {expected} after v13: {bot_columns:?}"
        );
    }

    // The sessions table is gone; chat-keyed tables are wiped and rebuilt bot-keyed.
    assert!(
        column_names(&conn, "sessions").is_empty(),
        "sessions table must be dropped by v13"
    );
    for table in [
        "messages",
        "memories",
        "approvals",
        "events",
        "usage_records",
        "shell_jobs",
        "usage_quota_observations",
        "turn_journal",
        "turns",
    ] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "{table} must be wiped by v13");
        let cols = column_names(&conn, table);
        assert!(
            !cols.iter().any(|c| c == "session_id"),
            "{table} still has session_id after v13: {cols:?}"
        );
    }
    let message_columns = column_names(&conn, "messages");
    assert!(message_columns.iter().any(|c| c == "bot_id"));
    let fts_columns = column_names(&conn, "messages_fts");
    assert!(fts_columns.iter().any(|c| c == "bot_id"));
    assert!(!fts_columns.iter().any(|c| c == "session_id"));

    // Tool policies and plugin KV survive (policies lose only the
    // obsolete per-session column).
    let (tool_name, scope, pattern): (String, String, Option<String>) = conn
        .query_row(
            "SELECT tool_name, scope, pattern FROM tool_policies WHERE id = 'pol_keep'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(tool_name, "shell_exec");
    assert_eq!(scope, "session");
    assert_eq!(pattern.as_deref(), Some("cargo test"));
    let kv_value: String = conn
        .query_row(
            "SELECT value_json FROM plugin_kv WHERE plugin_id = 'plug' AND key = 'k'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kv_value, "v1");

    let (latest, v13_name): (i64, String) = conn
        .query_row(
            "SELECT (SELECT MAX(version) FROM schema_migrations),
                    (SELECT name FROM schema_migrations WHERE version = 13)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(latest, super::MIGRATIONS.last().unwrap().version);
    assert_eq!(v13_name, "bot_single_chat");

    // Re-running is a no-op: preserved rows stay preserved.
    run_migrations(&mut conn).unwrap();
    let bot_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM bots WHERE id = 'bot_keep'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(bot_count, 1);
}
