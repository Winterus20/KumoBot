use rusqlite::{Connection, OptionalExtension};

use super::migrations::{Migration, MIGRATIONS};
use crate::StoreResult;

/// Applies the destructive half of migration v13 (bot_single_chat).
///
/// A chat is now identified purely by its bot, so every table that formerly
/// keyed rows by a session id is dropped and recreated empty in its final
/// shape: messages (plus FTS), memories (plus FTS), approvals, events,
/// usage records, shell jobs, quota observations, turns and the turn
/// journal. The sessions table itself is dropped. Dropping and recreating
/// (rather than renaming a column per table) is safe precisely because v13
/// wipes this data anyway, and it converges a fresh database - whose v1
/// already creates the final shapes - and a v12 database in one code path.
///
/// Preserved across the migration: bots (their compaction columns arrive
/// through this migration's add_columns), plugin_kv, and tool_policies
/// rows. A pre-v13 tool_policies table carries the obsolete session
/// column, so it is rebuilt row-by-row without that column (grants keep
/// their bot/scope/pattern); a table already in the final shape is left
/// untouched.
fn apply_bot_single_chat(conn: &Connection) -> StoreResult<()> {
    if table_exists(conn, "tool_policies")? {
        if column_exists(conn, "tool_policies", "session_id")? {
            conn.execute_batch(
                r#"
                CREATE TABLE tool_policies_new (
                    id         TEXT PRIMARY KEY,
                    bot_id     TEXT,
                    tool_name  TEXT NOT NULL,
                    scope      TEXT NOT NULL,
                    pattern    TEXT,
                    created_at TEXT NOT NULL
                );
                INSERT INTO tool_policies_new (id, bot_id, tool_name, scope, pattern, created_at)
                SELECT id, bot_id, tool_name, scope, pattern, created_at FROM tool_policies;
                DROP TABLE tool_policies;
                ALTER TABLE tool_policies_new RENAME TO tool_policies;
                CREATE INDEX IF NOT EXISTS idx_tool_policies_lookup ON tool_policies(tool_name, bot_id);
                "#,
            )?;
        }
    } else {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS tool_policies (
                id         TEXT PRIMARY KEY,
                bot_id     TEXT,
                tool_name  TEXT NOT NULL,
                scope      TEXT NOT NULL,
                pattern    TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_tool_policies_lookup ON tool_policies(tool_name, bot_id);
            "#,
        )?;
    }

    conn.execute_batch(
        r#"
        DROP TABLE IF EXISTS messages;
        DROP TABLE IF EXISTS messages_fts;
        DROP TABLE IF EXISTS memories;
        DROP TABLE IF EXISTS memories_fts;
        DROP TABLE IF EXISTS approvals;
        DROP TABLE IF EXISTS events;
        DROP TABLE IF EXISTS usage_records;
        DROP TABLE IF EXISTS shell_jobs;
        DROP TABLE IF EXISTS usage_quota_observations;
        DROP TABLE IF EXISTS turn_journal;
        DROP TABLE IF EXISTS turns;
        DROP TABLE IF EXISTS sessions;

        CREATE TABLE messages (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            role TEXT NOT NULL,
            content_text TEXT NOT NULL,
            tool_calls_json TEXT NOT NULL DEFAULT '[]',
            tool_call_id TEXT,
            token_count INTEGER NOT NULL DEFAULT 0,
            is_pruned INTEGER NOT NULL DEFAULT 0,
            raw_artifact_path TEXT,
            archived_at TEXT,
            created_at TEXT NOT NULL
        );
        CREATE INDEX idx_messages_bot_id ON messages(bot_id);
        CREATE INDEX idx_messages_archived ON messages(archived_at);

        CREATE VIRTUAL TABLE messages_fts USING fts5(
            message_id UNINDEXED,
            bot_id UNINDEXED,
            content_text
        );
        CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
            INSERT INTO messages_fts (message_id, bot_id, content_text)
            VALUES (new.id, new.bot_id, new.content_text);
        END;
        CREATE TRIGGER messages_au AFTER UPDATE OF content_text, bot_id ON messages BEGIN
            DELETE FROM messages_fts WHERE message_id = old.id;
            INSERT INTO messages_fts (message_id, bot_id, content_text)
            VALUES (new.id, new.bot_id, new.content_text);
        END;
        CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
            DELETE FROM messages_fts WHERE message_id = old.id;
        END;

        CREATE TABLE memories (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            scope TEXT NOT NULL,
            kind TEXT NOT NULL,
            content TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            pinned INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX idx_memories_bot_id ON memories(bot_id);
        CREATE INDEX idx_memories_scope ON memories(bot_id, scope);
        CREATE INDEX idx_memories_bot_pinned ON memories(bot_id, pinned);

        CREATE VIRTUAL TABLE memories_fts USING fts5(
            memory_id UNINDEXED,
            bot_id UNINDEXED,
            content
        );
        CREATE TRIGGER memories_ai AFTER INSERT ON memories BEGIN
            INSERT INTO memories_fts (memory_id, bot_id, content)
            VALUES (new.id, new.bot_id, new.content);
        END;
        CREATE TRIGGER memories_au AFTER UPDATE OF content, bot_id ON memories BEGIN
            DELETE FROM memories_fts WHERE memory_id = old.id;
            INSERT INTO memories_fts (memory_id, bot_id, content)
            VALUES (new.id, new.bot_id, new.content);
        END;
        CREATE TRIGGER memories_ad AFTER DELETE ON memories BEGIN
            DELETE FROM memories_fts WHERE memory_id = old.id;
        END;

        CREATE TABLE approvals (
            id TEXT PRIMARY KEY,
            bot_id TEXT,
            kind TEXT NOT NULL,
            summary TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            status TEXT NOT NULL,
            decided_by TEXT,
            decided_at TEXT,
            created_at TEXT NOT NULL
        );
        CREATE INDEX idx_approvals_status ON approvals(status);
        CREATE INDEX idx_approvals_bot_id ON approvals(bot_id);

        CREATE TABLE events (
            event_id INTEGER PRIMARY KEY AUTOINCREMENT,
            bot_id TEXT,
            kind TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE INDEX idx_events_bot_id ON events(bot_id);

        CREATE TABLE usage_records (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            bot_id TEXT,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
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
        CREATE INDEX idx_usage_records_bot_id ON usage_records(bot_id);

        CREATE TABLE turn_journal (
            turn_id      TEXT NOT NULL,
            bot_id       TEXT NOT NULL,
            step_index   INTEGER NOT NULL,
            kind         TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            created_at   TEXT NOT NULL,
            PRIMARY KEY (turn_id, step_index)
        );
        CREATE INDEX idx_turn_journal_bot ON turn_journal(bot_id, step_index);
        CREATE INDEX idx_turn_journal_open ON turn_journal(kind);

        CREATE TABLE turns (
            turn_id     TEXT PRIMARY KEY,
            bot_id      TEXT NOT NULL,
            status      TEXT NOT NULL,
            stop_reason TEXT,
            started_at  TEXT NOT NULL,
            ended_at    TEXT
        );
        CREATE INDEX idx_turns_status ON turns(status);

        CREATE TABLE shell_jobs (
            job_id        TEXT PRIMARY KEY,
            bot_id        TEXT,
            turn_id       TEXT,
            command       TEXT NOT NULL,
            cwd           TEXT NOT NULL,
            pid           INTEGER,
            pgid          INTEGER,
            boot_id       TEXT,
            proc_starttime INTEGER,
            status        TEXT NOT NULL,
            exit_code     INTEGER,
            output_path   TEXT NOT NULL,
            sentinel_path TEXT NOT NULL,
            started_at    TEXT NOT NULL,
            ended_at      TEXT,
            last_seen_at  TEXT
        );
        CREATE INDEX idx_shell_jobs_status ON shell_jobs(status);
        CREATE INDEX idx_shell_jobs_bot ON shell_jobs(bot_id);
        CREATE INDEX idx_shell_jobs_turn ON shell_jobs(turn_id);

        CREATE TABLE usage_quota_observations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            bot_id TEXT NOT NULL,
            provider TEXT NOT NULL,
            source TEXT NOT NULL,
            remaining_percentage REAL,
            used INTEGER,
            size INTEGER,
            reset_at TEXT,
            is_unlimited INTEGER NOT NULL DEFAULT 0,
            raw_json TEXT NOT NULL DEFAULT '{}',
            observed_at TEXT NOT NULL,
            window_label TEXT NOT NULL DEFAULT 'quota',
            wallet_usd REAL
        );
        CREATE INDEX idx_usage_quota_observations_bot_id
            ON usage_quota_observations(bot_id, observed_at);
        CREATE INDEX idx_usage_quota_observations_provider_window
            ON usage_quota_observations(provider, window_label, observed_at);
        "#,
    )?;
    Ok(())
}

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
    if migration.version == 13 {
        apply_bot_single_chat(&tx)?;
    }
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
        return Err(crate::StoreError::Validation(format!(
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
