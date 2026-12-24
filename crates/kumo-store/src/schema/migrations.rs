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
    provider_config_json TEXT NOT NULL DEFAULT '{}',
    appearance_json TEXT NOT NULL DEFAULT '{}',
    computer_json TEXT NOT NULL DEFAULT '{}',
    compaction_summary TEXT,
    compacted_up_to_message_id TEXT,
    deleted_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_bots_is_primary ON bots(is_primary);

CREATE TABLE IF NOT EXISTS messages (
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

CREATE INDEX IF NOT EXISTS idx_messages_bot_id ON messages(bot_id);

CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
    message_id UNINDEXED,
    bot_id UNINDEXED,
    content_text
);

CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts (message_id, bot_id, content_text)
    VALUES (new.id, new.bot_id, new.content_text);
END;

CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF content_text, bot_id ON messages BEGIN
    DELETE FROM messages_fts WHERE message_id = old.id;
    INSERT INTO messages_fts (message_id, bot_id, content_text)
    VALUES (new.id, new.bot_id, new.content_text);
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
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0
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
CREATE INDEX IF NOT EXISTS idx_approvals_bot_id ON approvals(bot_id);

CREATE TABLE IF NOT EXISTS events (
    event_id INTEGER PRIMARY KEY AUTOINCREMENT,
    bot_id TEXT,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_events_bot_id ON events(bot_id);

CREATE TABLE IF NOT EXISTS plugin_kv (
    plugin_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (plugin_id, key)
);

CREATE TABLE IF NOT EXISTS usage_records (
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

CREATE INDEX IF NOT EXISTS idx_usage_records_bot_id ON usage_records(bot_id);
"#,
        add_columns: &[],
    },
    Migration {
        version: 2,
        name: "add_bot_provider_config",
        sql: "",
        add_columns: &[("bots", "provider_config_json", "TEXT NOT NULL DEFAULT '{}'")],
    },
    Migration {
        version: 3,
        name: "turn_journal_and_tool_policies",
        sql: r#"
CREATE TABLE IF NOT EXISTS turn_journal (
    turn_id      TEXT NOT NULL,
    bot_id       TEXT NOT NULL,
    step_index   INTEGER NOT NULL,
    kind         TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    PRIMARY KEY (turn_id, step_index)
);

CREATE INDEX IF NOT EXISTS idx_turn_journal_bot ON turn_journal(bot_id, step_index);
CREATE INDEX IF NOT EXISTS idx_turn_journal_open ON turn_journal(kind);

CREATE TABLE IF NOT EXISTS turns (
    turn_id     TEXT PRIMARY KEY,
    bot_id      TEXT NOT NULL,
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
CREATE INDEX IF NOT EXISTS idx_shell_jobs_bot ON shell_jobs(bot_id);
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
        // `cache_creation_tokens = 0` because the value was never recorded, so any bot
        // total spanning old and new rows is a lower bound.
        //
        // `usage_quota_observations` is deliberately a separate table: a subscription quota
        // snapshot is an observation of remaining entitlement, not a charge, and mixing it
        // into `usage_records` would double-count it in every totals query.
        sql: r#"
CREATE TABLE IF NOT EXISTS usage_quota_observations (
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
    observed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_usage_quota_observations_bot_id
    ON usage_quota_observations(bot_id, observed_at);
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
        add_columns: &[("bots", "appearance_json", "TEXT NOT NULL DEFAULT '{}'")],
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
    Migration {
        version: 9,
        name: "session_lifecycle",
        // Retired by migration v13 (bot_single_chat): the sessions table no
        // longer exists, so the lifecycle columns this migration used to add
        // have nowhere to land. The version and name are kept so databases
        // recorded at v9+ still match and skip this step; the body is a no-op
        // (an add_columns entry against the dropped table would also break
        // the final structural pass in run_migrations).
        sql: "",
        add_columns: &[],
    },
    Migration {
        version: 10,
        name: "session_kind_parent",
        // Retired by migration v13 (bot_single_chat) together with v9: side
        // chats and parent links lived on the sessions table, which no longer
        // exists. Version and name are kept for recorded-database matching;
        // the body is a no-op.
        sql: "",
        add_columns: &[],
    },
    Migration {
        version: 11,
        name: "message_archive",
        // Clearing a bot's chat archives its messages instead of deleting them:
        // they leave the active conversation but stay searchable in the
        // per-bot vault until the bot owner permanently deletes the archive.
        sql: r#"
CREATE INDEX IF NOT EXISTS idx_messages_archived ON messages(archived_at);
"#,
        add_columns: &[("messages", "archived_at", "TEXT")],
    },
    Migration {
        version: 12,
        name: "memory_pinned",
        // Pinned memories are always recalled into context ahead of
        // relevance-ranked recall for their bot.
        sql: r#"
CREATE INDEX IF NOT EXISTS idx_memories_bot_pinned ON memories(bot_id, pinned);
"#,
        add_columns: &[("memories", "pinned", "INTEGER NOT NULL DEFAULT 0")],
    },
    Migration {
        version: 13,
        name: "bot_single_chat",
        // The bot itself is the chat: there is exactly one conversation per
        // bot and no separate session entity. This migration is destructive
        // by design - every table that keyed rows by chat identity is wiped
        // and rebuilt in its final bot-keyed shape (see
        // apply_bot_single_chat, which runs inside this migration's
        // transaction). Bots (including provider config), the plugin KV
        // store and tool policies are preserved; tool policies keep their
        // rows and only lose the obsolete per-session column.
        sql: "",
        add_columns: &[
            ("bots", "compaction_summary", "TEXT"),
            ("bots", "compacted_up_to_message_id", "TEXT"),
        ],
    },
    Migration {
        version: 14,
        name: "bot_deleted_at",
        // Soft-delete for bots: archiving a bot stamps deleted_at and
        // archives its messages; the row stays so the archived list and
        // the vault remain queryable until a permanent (complete) delete.
        sql: r#"
CREATE INDEX IF NOT EXISTS idx_bots_deleted_at ON bots(deleted_at);
"#,
        add_columns: &[("bots", "deleted_at", "TEXT")],
    },
    Migration {
        version: 15,
        name: "message_attachments",
        // Files uploaded from the composer live on disk under the workspace
        // (artifacts/uploads/<id>/<filename>); this table only carries the
        // metadata and the binding to the user message that referenced the
        // upload. Unbound rows (message_id NULL) are orphans from drafts
        // that were never sent and are swept at startup.
        sql: r#"
CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY,
    bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE,
    message_id TEXT REFERENCES messages(id) ON DELETE CASCADE,
    filename TEXT NOT NULL,
    rel_path TEXT NOT NULL,
    content_type TEXT,
    size_bytes INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_attachments_bot_id ON attachments(bot_id);
CREATE INDEX IF NOT EXISTS idx_attachments_message_id ON attachments(message_id);
"#,
        add_columns: &[],
    },
    Migration {
        version: 16,
        name: "external_sessions",
        // One persistent ACP session per bot: the daemon remembers which
        // ACP-side session belongs to which bot so a restarted daemon (or a
        // respawned ACP process) can reload it instead of starting the
        // external agent cold. Keyed by bot with cascade delete, mirroring
        // the one-chat-per-bot shape of the rest of the schema.
        sql: r#"
CREATE TABLE IF NOT EXISTS external_sessions (
    bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
    preset TEXT NOT NULL,
    session_id TEXT NOT NULL,
    cwd TEXT NOT NULL,
    model TEXT NOT NULL,
    effort TEXT,
    updated_at TEXT NOT NULL
);
"#,
        add_columns: &[],
    },
    Migration {
        version: 17,
        name: "ui_prefs",
        // Daemon-persisted UI preferences (currently the header model
        // picker state) as scope/key JSON rows, so every UI surface reads
        // the same values instead of per-client local storage. Mirrors the
        // plugin_kv shape; values are opaque JSON validated by the server.
        sql: r#"
CREATE TABLE IF NOT EXISTS ui_prefs (
    scope TEXT NOT NULL,
    key TEXT NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(scope, key)
);
"#,
        add_columns: &[],
    },
    Migration {
        version: 18,
        name: "bot_computer_json",
        // Empty `{}` keeps existing bots on the all-default computer config
        // (mode off). Field values are validated in the store CRUD path,
        // not in SQL.
        sql: "",
        add_columns: &[("bots", "computer_json", "TEXT NOT NULL DEFAULT '{}'")],
    },
    Migration {
        version: 19,
        name: "approval_policy_identity",
        // A durable "allow always" grant must be keyed by an identity the
        // approval gate produced from validated tool arguments, not by the
        // model-supplied payload. The gate writes both columns at request
        // time: an identity `(tool, candidate)`, or empty strings meaning
        // "this request can never become a durable grant". NULL in both
        // columns therefore only marks rows written before v19; migration v20
        // expires those while they are still pending, and no fallback reads
        // them afterwards.
        //
        // `always` is the audit echo of the decision that took effect (1 only
        // when this row transitioned to Approved with an explicit always
        // request). Replay never rewrites it.
        sql: "",
        add_columns: &[
            ("approvals", "policy_tool", "TEXT"),
            ("approvals", "policy_candidate", "TEXT"),
            ("approvals", "always", "INTEGER NOT NULL DEFAULT 0"),
        ],
    },
    Migration {
        version: 20,
        name: "approvals_expire_legacy_pending",
        // V7/M1: the pre-v19 kind-native fallback is gone, so an approval row
        // that was still pending across the upgrade can never become a grant
        // again. Expiring it is the honest state: the asking turn has already
        // timed out or will re-prompt with the new identity. Only `pending`
        // rows are touched; decided rows keep their audit status.
        sql: "UPDATE approvals SET status = 'expired' WHERE status = 'pending';",
        add_columns: &[],
    },
    Migration {
        version: 21,
        name: "computer_action_audit",
        // Durable audit trail for the three-mode computer approval policy
        // (HerŞeyiSor / Otomatik / Açık): one row per gate decision, including
        // the ones that never asked. No foreign key on purpose — the trail
        // must outlive a deleted bot.
        sql: r#"
CREATE TABLE IF NOT EXISTS computer_action_audit (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    turn_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    tool_name TEXT NOT NULL,
    permission_level TEXT NOT NULL,
    decision TEXT NOT NULL,
    reason TEXT NOT NULL,
    risk TEXT NOT NULL,
    hard_class TEXT,
    profile_kind TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_computer_action_audit_bot_id
    ON computer_action_audit(bot_id, created_at);
CREATE INDEX IF NOT EXISTS idx_computer_action_audit_created_at
    ON computer_action_audit(created_at);
"#,
        add_columns: &[],
    },
    Migration {
        version: 22,
        name: "computer_action_audit_gate_kind_and_indexes",
        // Two things a v21 trail cannot express:
        //
        // 1. `gate_kind` (`builtin` | `mcp`): the gate's own kind, stored
        //    instead of inferred from `server_id = ""`. v21 rows are
        //    backfilled from exactly that old rule (`server_id` empty or
        //    blank -> `builtin`, anything else -> `mcp`). The column starts
        //    at `''` (not at a guessed default) so the backfill is
        //    idempotent: only still-unclassified rows are touched, and every
        //    insert after this migration writes an explicit token. Re-running
        //    the migration therefore cannot re-label a row that was written
        //    with a deliberate kind.
        //
        // 2. Ordering indexes that actually serve the reads. Both read
        //    queries order by `created_at DESC, rowid DESC`
        //    (`Db::list_computer_action_audit`), where the rowid is the
        //    tiebreak that makes two rows written in the same clock tick
        //    deterministic. `rowid` cannot be an index column at all: SQLite
        //    rejects it with `no such column: rowid`. It does not need to be
        //    one either - every index on a rowid table already carries the
        //    rowid as its final key, ascending. Walking such an index
        //    backwards therefore yields `created_at DESC, rowid DESC` exactly,
        //    which is what the reads ask for.
        //
        //    Hence both indexes declare their columns in the default (ASC)
        //    direction. Spelling `created_at DESC` would flip only the
        //    declared column while the implicit rowid tail stays ASC, so the
        //    read would have to settle the tiebreak with a
        //    `USE TEMP B-TREE FOR ORDER BY` sort - measured, and asserted by
        //    `v22_adds_gate_kind_backfills_v21_rows_and_reapplies_cleanly`.
        //    The bot-scoped index keeps `bot_id` first (the bot-scoped read
        //    filters on it) with the same ASC direction, same reason.
        //
        //    Dropped first: the v21 names, and the ``..._rowid`` names a
        //    v22 draft may have written on a diverged database, so the final
        //    state is the two indexes below rather than a leftover whose name
        //    lies about its columns. `DROP ... IF EXISTS` + `CREATE ... IF
        //    NOT EXISTS` keeps re-applying this migration a no-op.
        sql: r#"
UPDATE computer_action_audit
   SET gate_kind = CASE WHEN TRIM(server_id) = '' THEN 'builtin' ELSE 'mcp' END
 WHERE gate_kind = '';

DROP INDEX IF EXISTS idx_computer_action_audit_created_at_rowid;
DROP INDEX IF EXISTS idx_computer_action_audit_bot_created_at_rowid;
DROP INDEX IF EXISTS idx_computer_action_audit_created_at;
DROP INDEX IF EXISTS idx_computer_action_audit_bot_id;

CREATE INDEX IF NOT EXISTS idx_computer_action_audit_created_at_order
    ON computer_action_audit(created_at);
CREATE INDEX IF NOT EXISTS idx_computer_action_audit_bot_created_at_order
    ON computer_action_audit(bot_id, created_at);
"#,
        add_columns: &[(
            "computer_action_audit",
            "gate_kind",
            "TEXT NOT NULL DEFAULT ''",
        )],
    },
    Migration {
        version: 23,
        name: "computer_action_replay",
        // Verified action-replay cache: one row per identical
        // `(bot, app, normalized intent, tree signature)` tuple, holding the
        // step list that a human already approved for that exact screen state.
        // A hit is a *reuse* of a verified plan, never a new approval, so the
        // row stores what ran plus a hit counter instead of any policy state.
        //
        // No foreign key on purpose, same reason as the v21 audit trail: a
        // cached plan outlives a deleted bot, and the unique key already
        // prevents a duplicate entry per tuple.
        //
        // `hits` defaults to 0 so a freshly stored plan starts unused, and
        // `last_hit_at` stays NULL until the first reuse (`touch`) stamps it.
        sql: r#"
CREATE TABLE IF NOT EXISTS computer_action_replay (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    app_id TEXT NOT NULL,
    intent_norm TEXT NOT NULL,
    tree_sig TEXT NOT NULL,
    steps_json TEXT NOT NULL,
    hits INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    last_hit_at TEXT
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_computer_action_replay_key
    ON computer_action_replay (bot_id, app_id, intent_norm, tree_sig);
CREATE INDEX IF NOT EXISTS idx_computer_action_replay_bot
    ON computer_action_replay (bot_id, created_at);
"#,
        add_columns: &[],
    },
    Migration {
        version: 24,
        name: "turn_checkpoints",
        // Rewind checkpoints: one row per turn, created right after the user
        // message is persisted. `status` starts at 'none' and moves to
        // 'ready' | 'skipped' | 'failed' once the lazy workspace snapshot is
        // attempted. `snapshot_dir` is the turn id (relative subdir under the
        // checkpoint root) and is NULL until a snapshot is ready. The bot FK
        // cascades on permanent bot deletion; the explicit per-bot purge path
        // removes rows (and snapshot dirs) on clear.
        sql: r#"
CREATE TABLE IF NOT EXISTS turn_checkpoints (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    user_message_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'none',
    snapshot_dir TEXT,
    note TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_turn_checkpoints_bot_user ON turn_checkpoints(bot_id, user_message_id);
CREATE INDEX IF NOT EXISTS idx_turn_checkpoints_created ON turn_checkpoints(created_at, status);
"#,
        add_columns: &[],
    },
];

#[cfg(test)]
mod tests {
    use super::MIGRATIONS;
    use rusqlite::Connection;

    fn column_names(conn: &Connection, table: &str) -> Vec<String> {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap();
        let rows = stmt.query_map([], |row| row.get::<_, String>(1)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    #[test]
    fn v18_declares_bot_computer_json_idempotently() {
        let migration = MIGRATIONS
            .iter()
            .find(|m| m.version == 18)
            .expect("migration v18 exists");
        assert_eq!(migration.name, "bot_computer_json");
        assert_eq!(
            migration.add_columns,
            &[("bots", "computer_json", "TEXT NOT NULL DEFAULT '{}'")]
        );
        assert_eq!(MIGRATIONS.last().unwrap().version, 24);
        let mut versions: Vec<i64> = MIGRATIONS.iter().map(|m| m.version).collect();
        versions.sort_unstable();
        versions.dedup();
        assert_eq!(versions.len(), MIGRATIONS.len(), "versions stay unique");
    }

    #[test]
    fn v19_declares_approval_policy_identity_idempotently() {
        let migration = MIGRATIONS
            .iter()
            .find(|m| m.version == 19)
            .expect("migration v19 exists");
        assert_eq!(migration.name, "approval_policy_identity");
        assert_eq!(
            migration.add_columns,
            &[
                ("approvals", "policy_tool", "TEXT"),
                ("approvals", "policy_candidate", "TEXT"),
                ("approvals", "always", "INTEGER NOT NULL DEFAULT 0"),
            ]
        );
        assert_eq!(MIGRATIONS.last().unwrap().version, 24);
    }

    #[test]
    fn v20_expires_every_pending_approval_at_upgrade() {
        let migration = MIGRATIONS
            .iter()
            .find(|m| m.version == 20)
            .expect("migration v20 exists");
        assert_eq!(migration.name, "approvals_expire_legacy_pending");
        assert_eq!(
            migration.sql,
            "UPDATE approvals SET status = 'expired' WHERE status = 'pending';"
        );
        assert!(migration.add_columns.is_empty());

        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::run_migrations(&mut conn).unwrap();

        // A pending row (stale ACP shell row from a previous daemon) and an
        // already-decided row, then simulate the v20 upgrade path.
        conn.execute_batch(
            "DELETE FROM schema_migrations WHERE version >= 20;
             INSERT INTO approvals (id, bot_id, kind, summary, payload_json, status, created_at)
             VALUES ('apr_pending', 'bot_1', 'shell_exec', 'Running cargo test',
                     '{\"toolCall\":{\"title\":\"Running cargo test\",\"kind\":\"execute\"}}',
                     'pending', '2026-01-01T00:00:00Z');
             INSERT INTO approvals (id, bot_id, kind, summary, payload_json, status, created_at)
             VALUES ('apr_approved', 'bot_1', 'shell_exec', 'Running cargo build',
                     '{\"command\":\"cargo build\"}', 'approved', '2026-01-01T00:00:00Z');",
        )
        .unwrap();

        crate::schema::run_migrations(&mut conn).unwrap();

        let (pending_status, approved_status): (String, String) = conn
            .query_row(
                "SELECT (SELECT status FROM approvals WHERE id = 'apr_pending'),
                        (SELECT status FROM approvals WHERE id = 'apr_approved')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(pending_status, "expired");
        assert_eq!(approved_status, "approved");
        let latest: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(latest, 24);
    }

    #[test]
    fn v19_applies_to_a_pre_v19_database_and_reapplies_cleanly() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::run_migrations(&mut conn).unwrap();

        // Rewind to a pre-v19 shape: the approval columns are gone, but a
        // pending row written by the old schema still exists (in flight).
        conn.execute_batch(
            "ALTER TABLE approvals DROP COLUMN policy_tool;
             ALTER TABLE approvals DROP COLUMN policy_candidate;
             ALTER TABLE approvals DROP COLUMN always;
             DELETE FROM schema_migrations WHERE version >= 19;
             INSERT INTO approvals (id, bot_id, kind, summary, payload_json, status, created_at)
             VALUES ('apr_legacy', 'bot_legacy', 'shell_exec', 'Run cargo test',
                     '{\"command\":\"cargo test\"}', 'pending', '2026-01-01T00:00:00Z');",
        )
        .unwrap();
        assert!(!column_names(&conn, "approvals")
            .iter()
            .any(|c| c == "policy_tool"));

        crate::schema::run_migrations(&mut conn).unwrap();

        for column in ["policy_tool", "policy_candidate", "always"] {
            assert_eq!(
                column_names(&conn, "approvals")
                    .iter()
                    .filter(|c| *c == column)
                    .count(),
                1,
                "migration v19 must add approvals.{column} exactly once"
            );
        }
        let (name, latest): (String, i64) = conn
            .query_row(
                "SELECT (SELECT name FROM schema_migrations WHERE version = 19),
                        (SELECT MAX(version) FROM schema_migrations)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "approval_policy_identity");
        assert_eq!(latest, 24);
        // The pre-v19 row keeps NULL policy columns; migration v20 expires it
        // and the removed kind-native fallback never reads it again.
        let (policy_tool, policy_candidate, always): (Option<String>, Option<String>, i64) = conn
            .query_row(
                "SELECT policy_tool, policy_candidate, always FROM approvals \
                 WHERE id = 'apr_legacy'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(policy_tool, None);
        assert_eq!(policy_candidate, None);
        assert_eq!(always, 0);

        crate::schema::run_migrations(&mut conn).unwrap();
        for column in ["policy_tool", "policy_candidate", "always"] {
            assert_eq!(
                column_names(&conn, "approvals")
                    .iter()
                    .filter(|c| *c == column)
                    .count(),
                1,
                "re-running migrations must stay a no-op"
            );
        }
    }

    #[test]
    fn v18_applies_to_a_pre_v18_database_and_reapplies_cleanly() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::run_migrations(&mut conn).unwrap();

        // Rewind to a pre-v18 shape: no computer_json column, but a bot row
        // written by the old schema.
        conn.execute_batch(
            "ALTER TABLE bots DROP COLUMN computer_json;
             DELETE FROM schema_migrations WHERE version >= 18;
             INSERT INTO bots (id, name, role, provider, model, system_prompt, created_at, updated_at)
             VALUES ('bot_legacy', 'Legacy', 'worker', 'open_ai_compat', 'm', 'p',
                     '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
        )
        .unwrap();
        assert!(!column_names(&conn, "bots")
            .iter()
            .any(|c| c == "computer_json"));

        crate::schema::run_migrations(&mut conn).unwrap();

        assert_eq!(
            column_names(&conn, "bots")
                .iter()
                .filter(|c| *c == "computer_json")
                .count(),
            1,
            "migration v18 must add bots.computer_json exactly once"
        );
        let (name, latest): (String, i64) = conn
            .query_row(
                "SELECT (SELECT name FROM schema_migrations WHERE version = 18),
                        (SELECT MAX(version) FROM schema_migrations)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "bot_computer_json");
        // Pinned to the newest migration rather than a literal, so adding a
        // later migration does not make the v18 upgrade test stale.
        assert_eq!(latest, MIGRATIONS.last().unwrap().version);
        let computer_json: String = conn
            .query_row(
                "SELECT computer_json FROM bots WHERE id = 'bot_legacy'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(computer_json, "{}");

        crate::schema::run_migrations(&mut conn).unwrap();
        assert_eq!(
            column_names(&conn, "bots")
                .iter()
                .filter(|c| *c == "computer_json")
                .count(),
            1,
            "re-running migrations must stay a no-op"
        );
    }

    #[test]
    fn v21_creates_the_computer_action_audit_table_and_reapplies_cleanly() {
        let migration = MIGRATIONS
            .iter()
            .find(|m| m.version == 21)
            .expect("migration v21 exists");
        assert_eq!(migration.name, "computer_action_audit");
        assert!(migration.add_columns.is_empty());

        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::run_migrations(&mut conn).unwrap();

        assert_eq!(
            column_names(&conn, "computer_action_audit"),
            vec![
                "id",
                "bot_id",
                "turn_id",
                "server_id",
                "tool_name",
                "permission_level",
                "decision",
                "reason",
                "risk",
                "hard_class",
                "profile_kind",
                "created_at",
                // v22 appends the gate kind (see the v22 test below).
                "gate_kind",
            ]
        );
        let (name, latest): (String, i64) = conn
            .query_row(
                "SELECT (SELECT name FROM schema_migrations WHERE version = 21),
                        (SELECT MAX(version) FROM schema_migrations)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "computer_action_audit");
        assert_eq!(latest, MIGRATIONS.last().unwrap().version);

        // The trail has no foreign key to bots: a deleted bot's decisions
        // must stay answerable.
        let fk_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_foreign_key_list('computer_action_audit')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fk_count, 0, "audit rows outlive their bot");

        crate::schema::run_migrations(&mut conn).unwrap();
        assert_eq!(
            column_names(&conn, "computer_action_audit").len(),
            13,
            "re-running migrations must stay a no-op"
        );
    }

    /// Index names on one table, as SQLite reports them.
    fn index_names(conn: &Connection, table: &str) -> Vec<String> {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = ?1 \
                 AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .unwrap();
        let rows = stmt.query_map([table], |row| row.get::<_, String>(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    #[test]
    fn v22_adds_gate_kind_backfills_v21_rows_and_reapplies_cleanly() {
        let migration = MIGRATIONS
            .iter()
            .find(|m| m.version == 22)
            .expect("migration v22 exists");
        assert_eq!(migration.name, "computer_action_audit_gate_kind_and_indexes");
        assert_eq!(
            migration.add_columns,
            &[(
                "computer_action_audit",
                "gate_kind",
                "TEXT NOT NULL DEFAULT ''"
            )]
        );

        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::run_migrations(&mut conn).unwrap();

        // Shape a v21 trail: drop the column and the migration record, then
        // write rows the old schema could have written (one per gate kind).
        conn.execute_batch(
            "ALTER TABLE computer_action_audit DROP COLUMN gate_kind;
             DELETE FROM schema_migrations WHERE version >= 22;
             INSERT INTO computer_action_audit (
                 id, bot_id, turn_id, server_id, tool_name, permission_level,
                 decision, reason, risk, hard_class, profile_kind, created_at
             ) VALUES
                 ('aud_old_builtin', 'bot_1', 'turn_1', '', 'shell_exec', 'open',
                  'auto_allow', 'open_mode', 'none', 'shell', 'isolated',
                  '2026-01-01T00:00:00+00:00'),
                 ('aud_old_blank', 'bot_1', 'turn_1', '   ', 'shell_exec', 'open',
                  'auto_allow', 'open_mode', 'none', NULL, 'isolated',
                  '2026-01-01T00:00:02+00:00'),
                 ('aud_old_mcp', 'bot_1', 'turn_1', 'browser-b1',
                  'mcp__browser-b1__browser_click', 'automatic',
                  'auto_allow', 'automatic_low_risk', 'low', NULL, 'isolated',
                  '2026-01-01T00:00:01+00:00');",
        )
        .unwrap();
        assert!(!column_names(&conn, "computer_action_audit")
            .iter()
            .any(|c| c == "gate_kind"));

        crate::schema::run_migrations(&mut conn).unwrap();

        assert_eq!(
            column_names(&conn, "computer_action_audit")
                .iter()
                .filter(|c| *c == "gate_kind")
                .count(),
            1,
            "v22 must add computer_action_audit.gate_kind exactly once"
        );
        // Backfill from the only identity v21 had: an empty server id.
        let (builtin, blank, mcp): (String, String, String) = conn
            .query_row(
                "SELECT (SELECT gate_kind FROM computer_action_audit \
                          WHERE id = 'aud_old_builtin'),
                        (SELECT gate_kind FROM computer_action_audit \
                          WHERE id = 'aud_old_blank'),
                        (SELECT gate_kind FROM computer_action_audit \
                          WHERE id = 'aud_old_mcp')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(builtin, "builtin", "server_id = '' was the builtin gate");
        assert_eq!(
            blank, "builtin",
            "a blank server id names no server, so it is builtin too"
        );
        assert_eq!(mcp, "mcp", "a named server was an MCP tool");

        // The read ordering's indexes: plain columns, rowid only implicit.
        // The v21 names and the `..._rowid` draft names are gone so writes are
        // not paid twice for one ordering.
        let indexes = index_names(&conn, "computer_action_audit");
        assert_eq!(
            indexes,
            vec![
                "idx_computer_action_audit_bot_created_at_order".to_string(),
                "idx_computer_action_audit_created_at_order".to_string(),
            ]
        );
        let bot_index_sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = \
                 'idx_computer_action_audit_bot_created_at_order'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            bot_index_sql.contains("bot_id, created_at"),
            "the bot-scoped index keeps its prefix: {bot_index_sql}"
        );
        assert!(
            !bot_index_sql.to_lowercase().contains("rowid"),
            "rowid is implicit in every index on a rowid table, never a column: {bot_index_sql}"
        );

        // The indexes have to serve `ORDER BY created_at DESC, rowid DESC`
        // without a blocking sort; the ASC direction is what makes the
        // backwards scan line up with the reads (a declared DESC column would
        // leave the implicit ASC rowid tail out of order and force a b-tree).
        for query in [
            "EXPLAIN QUERY PLAN SELECT id FROM computer_action_audit \
             ORDER BY created_at DESC, rowid DESC LIMIT 10",
            "EXPLAIN QUERY PLAN SELECT id FROM computer_action_audit \
             WHERE bot_id = 'bot_1' ORDER BY created_at DESC, rowid DESC LIMIT 10",
        ] {
            let mut stmt = conn.prepare(query).unwrap();
            let detail: String = stmt
                .query_map([], |r| r.get::<_, String>(3))
                .unwrap()
                .map(|r| r.unwrap())
                .collect::<Vec<_>>()
                .join(" | ");
            assert!(
                !detail.contains("TEMP B-TREE"),
                "the v22 indexes must satisfy the read ordering: {query} -> {detail}"
            );
        }

        // Re-running is a no-op: the column stays single and the deliberate
        // `mcp` token is never re-labelled by the backfill.
        conn.execute(
            "INSERT INTO computer_action_audit (
                 id, bot_id, turn_id, server_id, tool_name, permission_level,
                 decision, reason, risk, hard_class, profile_kind, gate_kind, created_at
             ) VALUES ('aud_explicit', 'bot_2', 'turn_2', '', 'browser_read', 'open',
                       'auto_allow', 'open_mode', 'none', NULL, 'unknown', 'mcp',
                       '2026-01-02T00:00:00+00:00')",
            [],
        )
        .unwrap();
        crate::schema::run_migrations(&mut conn).unwrap();
        assert_eq!(
            column_names(&conn, "computer_action_audit")
                .iter()
                .filter(|c| *c == "gate_kind")
                .count(),
            1,
            "re-running migrations must stay a no-op"
        );
        let explicit: String = conn
            .query_row(
                "SELECT gate_kind FROM computer_action_audit WHERE id = 'aud_explicit'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(explicit, "mcp", "an explicit token is never re-derived");

        // A diverged-name database re-applies `sql` directly, so it must
        // converge a second time by itself: still exactly two ordering
        // indexes and the explicit token untouched.
        conn.execute_batch(migration.sql).unwrap();
        assert_eq!(
            index_names(&conn, "computer_action_audit"),
            vec![
                "idx_computer_action_audit_bot_created_at_order".to_string(),
                "idx_computer_action_audit_created_at_order".to_string(),
            ],
            "re-applying the v22 SQL must not duplicate or re-add an index"
        );
        let explicit_again: String = conn
            .query_row(
                "SELECT gate_kind FROM computer_action_audit WHERE id = 'aud_explicit'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(explicit_again, "mcp");
    }
}
