//! Persistent ACP session bindings: one external (ACP-side) session per bot.

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Db, StoreResult};

/// The ACP-side session bound to a bot, persisted across daemon restarts.
///
/// `preset` is the `AcpPreset` serde name (`opencode` / `antigravity` /
/// `custom`), `cwd` the absolute working directory the session was created
/// in, and `effort` the optional effort setting applied to it. `updated_at`
/// is stamped by [`Db::upsert_external_session`]; the value on a record
/// passed to that method is ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalSessionRecord {
    pub bot_id: String,
    pub preset: String,
    pub session_id: String,
    pub cwd: String,
    pub model: String,
    pub effort: Option<String>,
    pub updated_at: String,
}

impl Db {
    // -------------------------------------------------------------------------
    // Persistent external (ACP) sessions (one per bot)
    // -------------------------------------------------------------------------

    /// Inserts the bot's external session binding, replacing any previous one.
    ///
    /// `updated_at` is stamped here (not taken from `record`) so callers do
    /// not need a clock. The foreign key requires the bot row to exist.
    pub async fn upsert_external_session(
        &self,
        record: &ExternalSessionRecord,
    ) -> StoreResult<()> {
        let record = record.clone();
        self.call(move |conn| upsert_external_session_sync(conn, &record))
            .await
    }

    /// Returns the bot's external session binding, if one was persisted.
    pub async fn get_external_session(
        &self,
        bot_id: &str,
    ) -> StoreResult<Option<ExternalSessionRecord>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| get_external_session_sync(conn, &bot_id))
            .await
    }

    /// Deletes the bot's external session binding. Returns true when a row existed.
    pub async fn delete_external_session(&self, bot_id: &str) -> StoreResult<bool> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM external_sessions WHERE bot_id = ?1",
                params![bot_id],
            )?;
            Ok(deleted > 0)
        })
        .await
    }
}

fn upsert_external_session_sync(
    conn: &mut Connection,
    record: &ExternalSessionRecord,
) -> StoreResult<()> {
    conn.execute(
        r#"
        INSERT INTO external_sessions (
            bot_id, preset, session_id, cwd, model, effort, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        ON CONFLICT(bot_id) DO UPDATE SET
            preset = excluded.preset,
            session_id = excluded.session_id,
            cwd = excluded.cwd,
            model = excluded.model,
            effort = excluded.effort,
            updated_at = excluded.updated_at
        "#,
        params![
            record.bot_id,
            record.preset,
            record.session_id,
            record.cwd,
            record.model,
            record.effort,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

fn get_external_session_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Option<ExternalSessionRecord>> {
    let found = conn
        .query_row(
            r#"
            SELECT bot_id, preset, session_id, cwd, model, effort, updated_at
            FROM external_sessions
            WHERE bot_id = ?1
            "#,
            params![bot_id],
            row_to_external_session,
        )
        .optional()?;
    Ok(found)
}

fn row_to_external_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExternalSessionRecord> {
    Ok(ExternalSessionRecord {
        bot_id: row.get(0)?,
        preset: row.get(1)?,
        session_id: row.get(2)?,
        cwd: row.get(3)?,
        model: row.get(4)?,
        effort: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    async fn setup_bot_with_external_session(db: &Db) -> ExternalSessionRecord {
        db.with_conn_sync(|conn| {
            conn.execute(
                r#"
                INSERT INTO bots (
                    id, name, role, provider, model, system_prompt, created_at, updated_at
                ) VALUES ('bot_ext_1', 'External', 'worker', 'acp_external', 'auto',
                          'You are external.', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')
                "#,
                [],
            )?;
            Ok(())
        })
        .unwrap();

        ExternalSessionRecord {
            bot_id: "bot_ext_1".into(),
            preset: "opencode".into(),
            session_id: "ses_1".into(),
            cwd: "C:/work".into(),
            model: "opencode/free".into(),
            effort: Some("high".into()),
            updated_at: String::new(),
        }
    }

    #[tokio::test]
    async fn external_session_crud_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let record = setup_bot_with_external_session(&db).await;

        assert_eq!(db.get_external_session("bot_ext_1").await.unwrap(), None);

        db.upsert_external_session(&record).await.unwrap();
        let stored = db
            .get_external_session("bot_ext_1")
            .await
            .unwrap()
            .expect("session persisted");
        assert_eq!(stored.bot_id, record.bot_id);
        assert_eq!(stored.preset, record.preset);
        assert_eq!(stored.session_id, record.session_id);
        assert_eq!(stored.cwd, record.cwd);
        assert_eq!(stored.model, record.model);
        assert_eq!(stored.effort, record.effort);
        assert!(!stored.updated_at.is_empty(), "updated_at is stamped on upsert");

        // Re-upserting the same bot replaces the binding in place.
        let replacement = ExternalSessionRecord {
            session_id: "ses_2".into(),
            model: "opencode/other".into(),
            effort: None,
            ..record.clone()
        };
        db.upsert_external_session(&replacement).await.unwrap();
        let stored = db.get_external_session("bot_ext_1").await.unwrap().unwrap();
        assert_eq!(stored.session_id, "ses_2");
        assert_eq!(stored.model, "opencode/other");
        assert_eq!(stored.effort, None);
        let count: i64 = db
            .with_conn_sync(|conn| {
                conn.query_row("SELECT COUNT(*) FROM external_sessions", [], |r| r.get(0))
                    .map_err(crate::StoreError::from)
            })
            .unwrap();
        assert_eq!(count, 1);

        assert!(db.delete_external_session("bot_ext_1").await.unwrap());
        assert_eq!(db.get_external_session("bot_ext_1").await.unwrap(), None);
        assert!(!db.delete_external_session("bot_ext_1").await.unwrap());
    }

    #[tokio::test]
    async fn external_session_cascades_on_bot_delete() {
        let db = Db::open_in_memory().unwrap();
        let record = setup_bot_with_external_session(&db).await;
        db.upsert_external_session(&record).await.unwrap();

        db.with_conn_sync(|conn| {
            conn.execute(
                "DELETE FROM bots WHERE id = ?1",
                params!["bot_ext_1"],
            )?;
            Ok(())
        })
        .unwrap();

        assert_eq!(db.get_external_session("bot_ext_1").await.unwrap(), None);
    }
}
