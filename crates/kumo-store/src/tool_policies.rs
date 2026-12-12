//! Durable tool permission policies (`allow always` / `allow for chat`).

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Db, StoreResult};

/// Durable tool permission policy (`allow always` / `allow for chat`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolPolicy {
    pub id: String,
    pub bot_id: Option<String>,
    pub tool_name: String,
    pub scope: String,
    pub pattern: Option<String>,
    pub created_at: String,
}

impl Db {
    // -------------------------------------------------------------------------
    // Durable tool permission policies ("allow always" / "allow for chat")
    // -------------------------------------------------------------------------

    /// Inserts (or replaces in place) the policy matching `(tool_name, bot_id, scope)`.
    pub async fn upsert_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
        scope: &str,
        pattern: Option<&str>,
    ) -> StoreResult<()> {
        let bot_id = bot_id.map(str::to_string);
        let tool_name = tool_name.to_string();
        let scope = scope.to_string();
        let pattern = pattern.map(str::to_string);
        self.call(move |conn| {
            upsert_tool_policy_sync(
                conn,
                bot_id.as_deref(),
                &tool_name,
                &scope,
                pattern.as_deref(),
            )
        })
        .await
    }

    /// Resolves the applicable policy: bot-chat-scoped exact match, then bot-scoped `always`,
    /// then global `always` (`bot_id IS NULL`).
    pub async fn find_tool_policy(
        &self,
        bot_id: Option<&str>,
        tool_name: &str,
    ) -> StoreResult<Option<ToolPolicy>> {
        let bot_id = bot_id.map(str::to_string);
        let tool_name = tool_name.to_string();
        self.call(move |conn| find_tool_policy_sync(conn, bot_id.as_deref(), &tool_name))
            .await
    }

    /// Deletes policies for one tool (or all tools when `None`). Returns rows deleted.
    pub async fn clear_tool_policies(&self, tool_name: Option<&str>) -> StoreResult<usize> {
        let tool_name = tool_name.map(str::to_string);
        self.call(move |conn| {
            let deleted = match tool_name.as_deref() {
                Some(name) => conn.execute(
                    "DELETE FROM tool_policies WHERE tool_name = ?1",
                    params![name],
                )?,
                None => conn.execute("DELETE FROM tool_policies", [])?,
            };
            Ok(deleted)
        })
        .await
    }

    /// Lists the durable policies that actually apply to `bot_id`: the
    /// bot-scoped `session` and `always` rows, newest first. Global rows
    /// (`bot_id IS NULL`) are deliberately out of scope — revoking one from
    /// a single bot's settings would silently widen every other bot.
    pub async fn list_tool_policies(&self, bot_id: &str) -> StoreResult<Vec<ToolPolicy>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_tool_policies_sync(conn, &bot_id))
            .await
    }

    /// Deletes one bot-scoped grant identified by `(tool_name, pattern)`
    /// (either scope). Returns rows deleted; a mismatch deletes nothing.
    pub async fn delete_tool_policy(
        &self,
        bot_id: &str,
        tool_name: &str,
        pattern: Option<&str>,
    ) -> StoreResult<usize> {
        let bot_id = bot_id.to_string();
        let tool_name = tool_name.to_string();
        let pattern = pattern.map(str::to_string);
        self.call(move |conn| {
            let deleted = conn.execute(
                r#"
                DELETE FROM tool_policies
                WHERE bot_id = ?1 AND tool_name = ?2 AND pattern IS ?3
                "#,
                params![bot_id, tool_name, pattern],
            )?;
            Ok(deleted)
        })
        .await
    }
}

fn list_tool_policies_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<Vec<ToolPolicy>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, bot_id, tool_name, scope, pattern, created_at
        FROM tool_policies
        WHERE bot_id = ?1
        ORDER BY created_at DESC, rowid DESC
        "#,
    )?;
    let rows = stmt.query_map(params![bot_id], row_to_tool_policy)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn upsert_tool_policy_sync(
    conn: &mut Connection,
    bot_id: Option<&str>,
    tool_name: &str,
    scope: &str,
    pattern: Option<&str>,
) -> StoreResult<()> {
    // A policy is identified by (tool_name, bot_id, scope); re-granting the same
    // combination refreshes the matcher instead of piling up duplicate grants.
    let existing: Option<String> = conn
        .query_row(
            r#"
            SELECT id FROM tool_policies
            WHERE tool_name = ?1
              AND bot_id IS ?2
              AND scope = ?3
            LIMIT 1
            "#,
            params![tool_name, bot_id, scope],
            |row| row.get(0),
        )
        .optional()?;

    match existing {
        Some(id) => {
            conn.execute(
                "UPDATE tool_policies SET pattern = ?1 WHERE id = ?2",
                params![pattern, id],
            )?;
        }
        None => {
            conn.execute(
                r#"
                INSERT INTO tool_policies (
                    id, bot_id, tool_name, scope, pattern, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                "#,
                params![
                    format!("pol_{}", Uuid::new_v4().simple()),
                    bot_id,
                    tool_name,
                    scope,
                    pattern,
                    Utc::now().to_rfc3339()
                ],
            )?;
        }
    }
    Ok(())
}

fn row_to_tool_policy(row: &rusqlite::Row<'_>) -> rusqlite::Result<ToolPolicy> {
    Ok(ToolPolicy {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        tool_name: row.get(2)?,
        scope: row.get(3)?,
        pattern: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn find_tool_policy_sync(
    conn: &mut Connection,
    bot_id: Option<&str>,
    tool_name: &str,
) -> StoreResult<Option<ToolPolicy>> {
    const SELECT: &str = r#"
        SELECT id, bot_id, tool_name, scope, pattern, created_at
        FROM tool_policies
        WHERE tool_name = ?1
    "#;

    // 1. Chat-scoped grant for this bot wins. The scope value is the legacy
    //    'session'; with one chat per bot it is simply bot-scoped now, and
    //    rows preserved by migration v13 keep working under it.
    if let Some(bid) = bot_id {
        let found = conn
            .query_row(
                &format!("{SELECT} AND bot_id = ?2 AND scope = 'session' ORDER BY created_at DESC LIMIT 1"),
                params![tool_name, bid],
                row_to_tool_policy,
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }

    // 2. Bot-scoped "always" grant.
    if let Some(bid) = bot_id {
        let found = conn
            .query_row(
                &format!("{SELECT} AND bot_id = ?2 AND scope = 'always' ORDER BY created_at DESC LIMIT 1"),
                params![tool_name, bid],
                row_to_tool_policy,
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }

    // 3. Global "always" grant (bot_id IS NULL).
    let found = conn
        .query_row(
            &format!(
                "{SELECT} AND bot_id IS NULL AND scope = 'always' ORDER BY created_at DESC LIMIT 1"
            ),
            params![tool_name],
            row_to_tool_policy,
        )
        .optional()?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn list_returns_only_this_bots_rows_newest_first() {
        let db = Db::open_in_memory().unwrap();
        db.upsert_tool_policy(Some("bot_1"), "shell_exec", "always", Some("cargo test"))
            .await
            .unwrap();
        db.upsert_tool_policy(Some("bot_1"), "fs_write", "session", Some("src/main.rs"))
            .await
            .unwrap();
        db.upsert_tool_policy(Some("bot_2"), "shell_exec", "always", Some("git push"))
            .await
            .unwrap();
        db.upsert_tool_policy(None, "read", "always", None)
            .await
            .unwrap();

        let rows = db.list_tool_policies("bot_1").await.unwrap();
        assert_eq!(rows.len(), 2, "bot_2 and global rows stay out of the list");
        let tools: Vec<&str> = rows.iter().map(|p| p.tool_name.as_str()).collect();
        assert!(tools.contains(&"shell_exec"));
        assert!(tools.contains(&"fs_write"));
        assert!(rows.iter().all(|p| p.bot_id.as_deref() == Some("bot_1")));
        assert!(db
            .list_tool_policies("bot_missing")
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn delete_matches_tool_and_pattern_exactly() {
        let db = Db::open_in_memory().unwrap();
        db.upsert_tool_policy(Some("bot_1"), "shell_exec", "always", Some("cargo test"))
            .await
            .unwrap();
        db.upsert_tool_policy(Some("bot_1"), "fs_write", "always", None)
            .await
            .unwrap();

        // A different pattern or a different bot never removes the grant.
        assert_eq!(
            db.delete_tool_policy("bot_1", "shell_exec", Some("cargo build"))
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            db.delete_tool_policy("bot_2", "shell_exec", Some("cargo test"))
                .await
                .unwrap(),
            0
        );
        assert_eq!(db.list_tool_policies("bot_1").await.unwrap().len(), 2);

        // The exact pair removes the always grant; the NULL-pattern grant
        // is addressed by `pattern: None`, not by an empty string.
        assert_eq!(
            db.delete_tool_policy("bot_1", "shell_exec", Some("cargo test"))
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            db.delete_tool_policy("bot_1", "fs_write", Some(""))
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            db.delete_tool_policy("bot_1", "fs_write", None)
                .await
                .unwrap(),
            1
        );
        assert!(db.list_tool_policies("bot_1").await.unwrap().is_empty());
        assert!(db
            .find_tool_policy(Some("bot_1"), "shell_exec")
            .await
            .unwrap()
            .is_none());
    }
}
