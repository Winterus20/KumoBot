use rusqlite::{Connection, OptionalExtension};

use super::StoreResult;

/// One schema migration.
///
/// `sql` may contain `CREATE ... IF NOT EXISTS` statements and is re-runnable, but
/// `ALTER TABLE ... ADD COLUMN` is not, so every such column is declared in `add_columns`
/// instead and applied only when `PRAGMA table_info` says it is missing. That makes the
/// whole migration re-appliable for a database whose recorded schema drifted.
pub(crate) struct Migration {
    pub(crate) version: i64,
    pub(crate) name: &'static str,
    pub(crate) sql: &'static str,
    /// `(table, column, column definition)` triples applied idempotently around `sql`:
    /// first for tables that already exist (so `sql` may index a new column), then
    /// again after `sql` for tables `sql` itself creates.
    pub(crate) add_columns: &'static [(&'static str, &'static str, &'static str)],
}

pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "initial_v1_schema",
        sql: r#"
CREATE TABLE IF NOT EXISTS bots (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    role TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    base_url TEXT,
    system_prompt TEXT NOT NULL,
    is_primary INTEGER NOT NULL DEFAULT 0,
    enabled_plugins_json TEXT NOT NULL DEFAULT '[]',
    max_delegation_depth INTEGER NOT NULL DEFAULT 3,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_bots_is_primary ON bots(is_primary);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    summary_markdown TEXT,
    compacted_up_to_msg_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sessions_bot_id ON sessions(bot_id);
CREATE INDEX IF NOT EXISTS idx_sessions_updated_at ON sessions(updated_at);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    content_text TEXT NOT NULL,
    tool_calls_json TEXT NOT NULL DEFAULT '[]',
    tool_call_id TEXT,
    token_count INTEGER NOT NULL DEFAULT 0,
    is_pruned INTEGER NOT NULL DEFAULT 0,
    raw_artifact_path TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_messages_session_id ON messages(session_id);

CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
    message_id UNINDEXED,
    session_id UNINDEXED,
    content_text
);

CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts (message_id, session_id, content_text)
    VALUES (new.id, new.session_id, new.content_text);
END;

CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF content_text, session_id ON messages BEGIN
    DELETE FROM messages_fts WHERE message_id = old.id;
    INSERT INTO messages_fts (message_id, session_id, content_text)
    VALUES (new.id, new.session_id, new.content_text);
END;

CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
    DELETE FROM messages_fts WHERE message_id = old.id;
END;

CREATE TABLE IF NOT EXISTS memories (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    kind TEXT NOT NULL,
    content TEXT NOT NULL,
    source_session_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_memories_bot_id ON memories(bot_id);
CREATE INDEX IF NOT EXISTS idx_memories_scope ON memories(bot_id, scope);

CREATE VIRTUAL TABLE IF NOT EXISTS memories_fts USING fts5(
    memory_id UNINDEXED,
    bot_id UNINDEXED,
    content
);

CREATE TRIGGER IF NOT EXISTS memories_ai AFTER INSERT ON memories BEGIN
    INSERT INTO memories_fts (memory_id, bot_id, content)
    VALUES (new.id, new.bot_id, new.content);
END;

CREATE TRIGGER IF NOT EXISTS memories_au AFTER UPDATE OF content, bot_id ON memories BEGIN
    DELETE FROM memories_fts WHERE memory_id = old.id;
    INSERT INTO memories_fts (memory_id, bot_id, content)
    VALUES (new.id, new.bot_id, new.content);
END;

CREATE TRIGGER IF NOT EXISTS memories_ad AFTER DELETE ON memories BEGIN
    DELETE FROM memories_fts WHERE memory_id = old.id;
END;

CREATE TABLE IF NOT EXISTS approvals (
    id TEXT PRIMARY KEY,
    session_id TEXT,
    bot_id TEXT,
    kind TEXT NOT NULL,
    summary TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    status TEXT NOT NULL,
    decided_by TEXT,
    decided_at TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_approvals_status ON approvals(status);
CREATE INDEX IF NOT EXISTS idx_approvals_session_id ON approvals(session_id);

CREATE TABLE IF NOT EXISTS events (
    event_id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_events_session_id ON events(session_id);

CREATE TABLE IF NOT EXISTS plugin_kv (
    plugin_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (plugin_id, key)
);

CREATE TABLE IF NOT EXISTS usage_records (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT,
    bot_id TEXT,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    prompt_tokens INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    cached_tokens INTEGER NOT NULL DEFAULT 0,
    estimated_cost_usd REAL NOT NULL DEFAULT 0.0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_usage_records_session_id ON usage_records(session_id);
"#,
        add_columns: &[],
    },
    Migration {
        version: 2,
        name: "add_bot_provider_config",
        sql: "",
        add_columns: &[(
            "bots",
            "provider_config_json",
            "TEXT NOT NULL DEFAULT '{}'",
        )],
    },
    Migration {
        version: 3,
        name: "turn_journal_and_tool_policies",
        sql: r#"
CREATE TABLE IF NOT EXISTS turn_journal (
    turn_id      TEXT NOT NULL,
    session_id   TEXT NOT NULL,
    step_index   INTEGER NOT NULL,
    kind         TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    PRIMARY KEY (turn_id, step_index)
);

CREATE INDEX IF NOT EXISTS idx_turn_journal_session ON turn_journal(session_id, step_index);
CREATE INDEX IF NOT EXISTS idx_turn_journal_open ON turn_journal(kind);

CREATE TABLE IF NOT EXISTS turns (
    turn_id     TEXT PRIMARY KEY,
    session_id  TEXT NOT NULL,
    status      TEXT NOT NULL,
    stop_reason TEXT,
    started_at  TEXT NOT NULL,
    ended_at    TEXT
);

CREATE INDEX IF NOT EXISTS idx_turns_status ON turns(status);

CREATE TABLE IF NOT EXISTS tool_policies (
    id         TEXT PRIMARY KEY,
    bot_id     TEXT,
    tool_name  TEXT NOT NULL,
    scope      TEXT NOT NULL,
    session_id TEXT,
    pattern    TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tool_policies_lookup ON tool_policies(tool_name, bot_id);
"#,
        // This column lives in `add_columns` rather than inline in `sql` so the migration
        // stays re-appliable: `verify_and_apply_migration` re-runs a version whose recorded
        // name drifted, and a bare `ALTER TABLE ... ADD COLUMN` would then fail with
        // "duplicate column name" instead of converging.
        add_columns: &[(
            "usage_records",
            "cache_creation_tokens",
            "INTEGER NOT NULL DEFAULT 0",
        )],
    },
    Migration {
        version: 4,
        name: "background_jobs",
        sql: r#"
CREATE TABLE IF NOT EXISTS shell_jobs (
    job_id        TEXT PRIMARY KEY,
    session_id    TEXT NOT NULL,
    bot_id        TEXT,
    turn_id       TEXT,
    command       TEXT NOT NULL,
    cwd           TEXT NOT NULL,
    pid           INTEGER,
    pgid          INTEGER,
    boot_id       TEXT,                 -- /proc/sys/kernel/random/boot_id at spawn
    proc_starttime INTEGER,             -- /proc/<pid>/stat field 22, guards PID reuse
    status        TEXT NOT NULL,        -- 'running' | 'exited' | 'killed' | 'lost'
    exit_code     INTEGER,
    output_path   TEXT NOT NULL,
    sentinel_path TEXT NOT NULL,        -- '<output_path>.exit' written by the wrapper
    started_at    TEXT NOT NULL,
    ended_at      TEXT,
    last_seen_at  TEXT
);
CREATE INDEX IF NOT EXISTS idx_shell_jobs_status ON shell_jobs(status);
CREATE INDEX IF NOT EXISTS idx_shell_jobs_session ON shell_jobs(session_id);
CREATE INDEX IF NOT EXISTS idx_shell_jobs_turn ON shell_jobs(turn_id);
"#,
        add_columns: &[],
    },
    Migration {
        version: 5,
        name: "usage_meter_and_quota_observations",
        // Every default preserves the meaning of rows written before these columns existed.
        // Rows created earlier keep their original `estimated_cost_usd` (computed from the old
        // provider-agnostic $3/$15 table) and are marked `cost_known = 1` because that price
        // was always present; the per-turn cache split those rows were billed on was never
        // stored, so it cannot be re-derived here - they stay as written rather than being
        // retro-priced with a different formula. Pre-existing rows also carry
        // `cache_creation_tokens = 0` because the value was never recorded, so any session
        // total spanning old and new rows is a lower bound.
        //
        // `usage_quota_observations` is deliberately a separate table: a subscription quota
        // snapshot is an observation of remaining entitlement, not a charge, and mixing it
        // into `usage_records` would double-count it in every totals query.
        sql: r#"
CREATE TABLE IF NOT EXISTS usage_quota_observations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    source TEXT NOT NULL,
    remaining_percentage REAL,
    used INTEGER,
    size INTEGER,
    reset_at TEXT,
    is_unlimited INTEGER NOT NULL DEFAULT 0,
    raw_json TEXT NOT NULL DEFAULT '{}',
    observed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_usage_quota_observations_session_id
    ON usage_quota_observations(session_id, observed_at);
"#,
        // `cache_creation_tokens` is NOT new here: the agent-loop branch's v3 already adds it,
        // and it is listed below only so a database that ran our pre-rebase draft (which had
        // all four columns but recorded them under version 3 with our old migration name)
        // converges on the same schema. The name check in `verify_and_apply_migration`
        // re-applies v3 and v4 on such a database, then this migration adds the three
        // remaining columns and skips the one already present. Every entry is guarded by
        // `PRAGMA table_info`, so both paths end up identical.
        add_columns: &[
            ("usage_records", "cost_known", "INTEGER NOT NULL DEFAULT 1"),
            (
                "usage_records",
                "usage_estimated",
                "INTEGER NOT NULL DEFAULT 0",
            ),
            (
                "usage_records",
                "meter_source",
                "TEXT NOT NULL DEFAULT 'api_priced'",
            ),
            (
                "usage_records",
                "cache_creation_tokens",
                "INTEGER NOT NULL DEFAULT 0",
            ),
        ],
    },
    Migration {
        version: 6,
        name: "bot_appearance_json",
        // Empty `{}` keeps existing bots on UI-automatic appearance (cloud body +
        // hue from bot id hash). Validation of body_id / hue / image lives in the
        // store CRUD path, not in SQL.
        sql: "",
        add_columns: &[(
            "bots",
            "appearance_json",
            "TEXT NOT NULL DEFAULT '{}'",
        )],
    },
    Migration {
        version: 7,
        name: "mock_provider_to_open_ai_compat",
        // The Mock provider kind was removed; bots recorded with the legacy
        // 'mock' provider string move to open_ai_compat so their stored rows
        // keep deserializing. The UPDATE is idempotent and re-runnable.
        sql: "UPDATE bots SET provider = 'open_ai_compat' WHERE provider = 'mock';",
        add_columns: &[],
    },
    Migration {
        version: 8,
        name: "quota_window_label_and_wallet",
        // One provider can report several quota windows at once (a 5h allowance, a
        // weekly allowance, a wallet balance), so an observation now carries the
        // window it describes. `window_label` defaults to the legacy 'quota' so
        // rows written before this migration keep reading as the single global
        // window they were recorded under; `wallet_usd` stays NULL unless the
        // provider reported a wallet balance. The index is created in `sql` and
        // runs after the `add_columns` pass in `verify_and_apply_migration`, so
        // it can reference the columns this migration adds.
        sql: r#"
CREATE INDEX IF NOT EXISTS idx_usage_quota_observations_provider_window
    ON usage_quota_observations(provider, window_label, observed_at);
"#,
        add_columns: &[
            (
                "usage_quota_observations",
                "window_label",
                "TEXT NOT NULL DEFAULT 'quota'",
            ),
            ("usage_quota_observations", "wallet_usd", "REAL"),
        ],
    },
];

pub(crate) fn configure_pragmas(conn: &Connection, is_in_memory: bool) -> StoreResult<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    if !is_in_memory {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
    }
    Ok(())
}

/// Brings the database up to the schema declared by [`MIGRATIONS`].
///
/// A version number alone is NOT a trustworthy signal of schema state. This project is
/// developed on short-lived feature branches that each add a migration, so two branches
/// routinely claim the same version with different names and different SQL. Merging such a
/// branch leaves existing databases holding rows like `(3, 'usage_meter_...')` while the
/// merged code expects `(3, 'turn_journal_and_tool_policies')`. A purely numeric
/// `version > max(version)` gate then skips the real v3 forever, silently leaving
/// `turn_journal` missing and breaking the agent loop at runtime.
///
/// So every recorded version is also checked against the name this build declares:
///
/// - **same version, same name**: already applied, nothing to do;
/// - **same version, different name**: the database was migrated by a diverged branch. The
///   recorded name is rewritten to the declared one and the migration is re-applied.
///   Re-applying is safe because `sql` only contains `CREATE ... IF NOT EXISTS` statements
///   and every `ALTER TABLE ADD COLUMN` is declared in `add_columns`, which this function
///   guards with `PRAGMA table_info`. A loud failure would also be defensible here, but the
///   drift is a known, self-healing condition of the branch workflow, and the repair path is
///   covered by tests, so a crash on every developer's next `Db::open` would just be noise;
/// - **version newer than any declared migration**: the database was opened by a build from
///   the future. Fail loudly rather than run an older binary against a newer schema, which
///   could corrupt rows the older code does not understand.
fn verify_and_apply_migration(conn: &mut Connection, migration: &Migration) -> StoreResult<()> {
    let recorded_name: Option<String> = conn
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = ?1",
            rusqlite::params![migration.version],
            |row| row.get(0),
        )
        .optional()?;

    let needs_apply = match recorded_name.as_deref() {
        None => true,
        Some(name) if name == migration.name => false,
        Some(_diverged) => true,
    };
    if !needs_apply {
        return Ok(());
    }

    let tx = conn.transaction()?;
    // Columns first (for tables that already exist) so `sql` may reference them -
    // migration v8 creates an index over a column it adds in the same migration -
    // then `sql`, then the columns again for tables `sql` itself creates. Every
    // `ALTER` is guarded by `PRAGMA table_info`, so both passes are idempotent.
    apply_add_columns(&tx, migration)?;
    tx.execute_batch(migration.sql)?;
    apply_add_columns(&tx, migration)?;
    // `INSERT OR REPLACE` so a diverged row is corrected in place; the version is the
    // primary key and the fresh timestamp records when this build actually applied it.
    tx.execute(
        "INSERT OR REPLACE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
        rusqlite::params![
            migration.version,
            migration.name,
            chrono::Utc::now().to_rfc3339()
        ],
    )?;
    tx.commit()?;
    Ok(())
}

/// Applies every `add_columns` entry whose target table already exists.
///
/// Missing tables are skipped rather than failing the `ALTER`: the caller re-runs
/// this after `sql`, by which point a table created by that same migration exists.
fn apply_add_columns(conn: &Connection, migration: &Migration) -> StoreResult<()> {
    for (table, column, definition) in migration.add_columns {
        if !table_exists(conn, table)? {
            continue;
        }
        if !column_exists(conn, table, column)? {
            conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {definition};"
            ))?;
        }
    }
    Ok(())
}

/// True when a table named `table` exists in the database.
fn table_exists(conn: &Connection, table: &str) -> StoreResult<bool> {
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
            rusqlite::params![table],
            |row| row.get(0),
        )
        .optional()?;
    Ok(name.is_some())
}

/// True when `table` already has `column`, used to keep `ALTER TABLE ADD COLUMN` idempotent.
fn column_exists(conn: &Connection, table: &str, column: &str) -> StoreResult<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn run_migrations(conn: &mut Connection) -> StoreResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );
        "#,
    )?;

    let newest_declared = MIGRATIONS.iter().map(|m| m.version).max().unwrap_or(0);
    let current_version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current_version > newest_declared {
        let recorded: Vec<(i64, String)> = {
            let mut stmt =
                conn.prepare("SELECT version, name FROM schema_migrations ORDER BY version")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        return Err(super::StoreError::Validation(format!(
            "database schema is at version {current_version} but this build only knows \
             migrations up to {newest_declared} ({recorded:?}); the database was written by a \
             newer build - run that build, or start from a fresh data directory"
        )));
    }

    for migration in MIGRATIONS {
        verify_and_apply_migration(conn, migration)?;
    }

    // Final structural pass: converge every declared column regardless of what the version
    // or name rows claim. A recorded version can match this build's name and still lack a
    // column (a hand-edited or restored database, or a draft that shipped the name before
    // the column). Guarding on `PRAGMA table_info` makes this safe to run on every open and
    // turns a partial schema into a self-healing condition instead of a silent one.
    for migration in MIGRATIONS {
        if migration.add_columns.is_empty() {
            continue;
        }
        for (table, column, definition) in migration.add_columns {
            if !column_exists(conn, table, column)? {
                conn.execute_batch(&format!(
                    "ALTER TABLE {table} ADD COLUMN {column} {definition};"
                ))?;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

        // The cache-write column carries DEFAULT 0, so rows written before it existed read
        // back as zero rather than NULL (the value was never recorded, and a session total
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
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(latest, 8);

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
        assert_eq!(latest, 8);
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
             INSERT INTO usage_records (session_id, bot_id, provider, model, prompt_tokens,
                                        completion_tokens, cached_tokens, estimated_cost_usd,
                                        created_at)
             VALUES ('sess_old', 'bot_old', 'OpenAiCompat', 'legacy', 10, 5, 0, 0.001,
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
                "SELECT prompt_tokens, cache_creation_tokens FROM usage_records WHERE session_id = 'sess_old'",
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
            .query_row("SELECT provider FROM bots WHERE id = 'bot_mock'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(provider, "open_ai_compat");
        let latest: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(latest, 8);

        // Re-running stays a no-op for the migrated row.
        run_migrations(&mut conn).unwrap();
        let provider: String = conn
            .query_row("SELECT provider FROM bots WHERE id = 'bot_mock'", [], |r| r.get(0))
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
                 (session_id, provider, source, remaining_percentage, used, size,
                  reset_at, is_unlimited, raw_json, observed_at)
             VALUES ('sess_old', 'CopilotSdk', 'copilot', 62.5, 375, 1000, NULL, 0,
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
        assert!(index.is_some(), "migration v8 must create the provider/window index");

        // The pre-v8 row reads back under the legacy window label with no wallet.
        let (label, wallet): (String, Option<f64>) = conn
            .query_row(
                "SELECT window_label, wallet_usd FROM usage_quota_observations
                 WHERE session_id = 'sess_old'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(label, "quota");
        assert_eq!(wallet, None);
        let latest: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(latest, 8);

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
}
