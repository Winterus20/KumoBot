use rusqlite::Connection;

use super::StoreResult;

pub(crate) struct Migration {
    pub(crate) version: i64,
    pub(crate) name: &'static str,
    pub(crate) sql: &'static str,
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
    },
    Migration {
        version: 2,
        name: "add_bot_provider_config",
        sql: r#"
ALTER TABLE bots ADD COLUMN provider_config_json TEXT NOT NULL DEFAULT '{}';
"#,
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

ALTER TABLE usage_records ADD COLUMN cache_creation_tokens INTEGER NOT NULL DEFAULT 0;
"#,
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
    },
];

pub(crate) fn configure_pragmas(conn: &Connection, is_in_memory: bool) -> StoreResult<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    if !is_in_memory {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
    }
    Ok(())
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

    let current_version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    for migration in MIGRATIONS {
        if migration.version > current_version {
            let tx = conn.transaction()?;
            tx.execute_batch(migration.sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![
                    migration.version,
                    migration.name,
                    chrono::Utc::now().to_rfc3339()
                ],
            )?;
            tx.commit()?;
        }
    }

    Ok(())
}
