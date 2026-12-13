//! Durable computer-action audit log for the three-mode approval policy.
//!
//! The gate in `kumo-agent/src/policy.rs` writes one row per decision —
//! including the decisions that never asked anyone (`Açık` mode and
//! `Otomatik` with a low-risk claim) — so "the bot did something without
//! prompting me" always has a stored answer. The table deliberately has no
//! foreign key to `bots`: the audit trail outlives a deleted bot, which is
//! the whole point of keeping it.

use chrono::Utc;
use rusqlite::params;
use uuid::Uuid;

use super::{Db, StoreResult};

/// Fields the gate supplies for one audit row; the store stamps `id` and
/// `created_at` on insert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewComputerActionAudit {
    pub bot_id: String,
    pub turn_id: String,
    /// `browser-b1`, `computer-y`, or empty for a non-MCP (builtin) gate.
    pub server_id: String,
    /// Exposed tool name (`mcp__<server>__<tool>`) or the builtin name.
    pub tool_name: String,
    /// Approval mode in force: `ask_all`, `automatic` or `open`.
    pub permission_level: String,
    /// What happened: `auto_allow`, `asked_approved`, `asked_denied` or
    /// `ask_interrupted`.
    pub decision: String,
    /// Why the gate reached that decision: `open_mode`, `read_exempt`,
    /// `automatic_low_risk`, `ask_all_action`, `automatic_high_risk` or
    /// `hard_class`.
    pub reason: String,
    /// The model's own risk claim: `low`, `high` or `none` (no claim).
    pub risk: String,
    /// Sert sınıf class when the tool name carried one (`send`, `delete`,
    /// `pay`, `share`, `publish`, `identity_change`, `shell`).
    pub hard_class: Option<String>,
    /// `isolated` or `real` browser profile kind at decision time.
    pub profile_kind: String,
}

/// One stored audit row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerActionAudit {
    pub id: String,
    pub bot_id: String,
    pub turn_id: String,
    pub server_id: String,
    pub tool_name: String,
    pub permission_level: String,
    pub decision: String,
    pub reason: String,
    pub risk: String,
    pub hard_class: Option<String>,
    pub profile_kind: String,
    pub created_at: String,
}

impl Db {
    /// Appends one audit row and returns it as stored.
    pub async fn insert_computer_action_audit(
        &self,
        audit: &NewComputerActionAudit,
    ) -> StoreResult<ComputerActionAudit> {
        let id = format!("aud_{}", Uuid::new_v4().simple());
        let created_at = Utc::now().to_rfc3339();
        let row = ComputerActionAudit {
            id,
            bot_id: audit.bot_id.clone(),
            turn_id: audit.turn_id.clone(),
            server_id: audit.server_id.clone(),
            tool_name: audit.tool_name.clone(),
            permission_level: audit.permission_level.clone(),
            decision: audit.decision.clone(),
            reason: audit.reason.clone(),
            risk: audit.risk.clone(),
            hard_class: audit.hard_class.clone(),
            profile_kind: audit.profile_kind.clone(),
            created_at,
        };
        let stored = row.clone();
        self.call(move |conn| {
            conn.execute(
                r#"
                INSERT INTO computer_action_audit (
                    id, bot_id, turn_id, server_id, tool_name, permission_level,
                    decision, reason, risk, hard_class, profile_kind, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                "#,
                params![
                    row.id,
                    row.bot_id,
                    row.turn_id,
                    row.server_id,
                    row.tool_name,
                    row.permission_level,
                    row.decision,
                    row.reason,
                    row.risk,
                    row.hard_class,
                    row.profile_kind,
                    row.created_at,
                ],
            )?;
            Ok(())
        })
        .await?;
        Ok(stored)
    }

    /// Newest-first audit rows, optionally scoped to one bot.
    ///
    /// `limit` is clamped to `1..=1000`; an audit query never silently
    /// returns an unbounded table.
    pub async fn list_computer_action_audit(
        &self,
        bot_id: Option<&str>,
        limit: u32,
    ) -> StoreResult<Vec<ComputerActionAudit>> {
        let bot_id = bot_id.map(str::to_string);
        let limit = limit.clamp(1, 1000);
        self.call(move |conn| {
            let mut out = Vec::new();
            match bot_id {
                Some(bot_id) => {
                    let mut stmt = conn.prepare(
                        r#"
                        SELECT id, bot_id, turn_id, server_id, tool_name, permission_level,
                               decision, reason, risk, hard_class, profile_kind, created_at
                        FROM computer_action_audit
                        WHERE bot_id = ?1
                        ORDER BY created_at DESC, rowid DESC
                        LIMIT ?2
                        "#,
                    )?;
                    let rows = stmt.query_map(params![bot_id, limit], row_to_audit)?;
                    for row in rows {
                        out.push(row?);
                    }
                }
                None => {
                    let mut stmt = conn.prepare(
                        r#"
                        SELECT id, bot_id, turn_id, server_id, tool_name, permission_level,
                               decision, reason, risk, hard_class, profile_kind, created_at
                        FROM computer_action_audit
                        ORDER BY created_at DESC, rowid DESC
                        LIMIT ?1
                        "#,
                    )?;
                    let rows = stmt.query_map(params![limit], row_to_audit)?;
                    for row in rows {
                        out.push(row?);
                    }
                }
            }
            Ok(out)
        })
        .await
    }
}

fn row_to_audit(row: &rusqlite::Row<'_>) -> rusqlite::Result<ComputerActionAudit> {
    Ok(ComputerActionAudit {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        turn_id: row.get(2)?,
        server_id: row.get(3)?,
        tool_name: row.get(4)?,
        permission_level: row.get(5)?,
        decision: row.get(6)?,
        reason: row.get(7)?,
        risk: row.get(8)?,
        hard_class: row.get(9)?,
        profile_kind: row.get(10)?,
        created_at: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        bot_id: &str,
        decision: &str,
        reason: &str,
        hard_class: Option<&str>,
    ) -> NewComputerActionAudit {
        NewComputerActionAudit {
            bot_id: bot_id.to_string(),
            turn_id: "turn_1".to_string(),
            server_id: "browser-b1".to_string(),
            tool_name: "mcp__browser-b1__browser_click".to_string(),
            permission_level: "automatic".to_string(),
            decision: decision.to_string(),
            reason: reason.to_string(),
            risk: "low".to_string(),
            hard_class: hard_class.map(str::to_string),
            profile_kind: "isolated".to_string(),
        }
    }

    #[tokio::test]
    async fn insert_stamps_id_and_time_and_keeps_every_field() {
        let db = Db::open_in_memory().unwrap();
        let stored = db
            .insert_computer_action_audit(&row("bot_1", "auto_allow", "automatic_low_risk", None))
            .await
            .unwrap();

        assert!(stored.id.starts_with("aud_"), "id: {}", stored.id);
        assert_eq!(stored.bot_id, "bot_1");
        assert_eq!(stored.turn_id, "turn_1");
        assert_eq!(stored.server_id, "browser-b1");
        assert_eq!(stored.tool_name, "mcp__browser-b1__browser_click");
        assert_eq!(stored.permission_level, "automatic");
        assert_eq!(stored.decision, "auto_allow");
        assert_eq!(stored.reason, "automatic_low_risk");
        assert_eq!(stored.risk, "low");
        assert_eq!(stored.hard_class, None);
        assert_eq!(stored.profile_kind, "isolated");
        assert!(!stored.created_at.is_empty());

        let listed = db.list_computer_action_audit(Some("bot_1"), 10).await.unwrap();
        assert_eq!(listed, vec![stored]);
    }

    #[tokio::test]
    async fn reads_are_newest_first_bot_scoped_and_limited() {
        let db = Db::open_in_memory().unwrap();
        for (bot, decision, hard) in [
            ("bot_1", "auto_allow", None),
            ("bot_1", "asked_denied", Some("send")),
            ("bot_2", "asked_approved", None),
        ] {
            db.insert_computer_action_audit(&row(bot, decision, "hard_class", hard))
                .await
                .unwrap();
        }

        // Newest first: the last insert is the first row.
        let all = db.list_computer_action_audit(None, 10).await.unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].bot_id, "bot_2");
        assert_eq!(all[2].bot_id, "bot_1");

        // Bot scope never mixes in another bot's rows.
        let bot_1 = db.list_computer_action_audit(Some("bot_1"), 10).await.unwrap();
        assert_eq!(bot_1.len(), 2);
        assert!(bot_1.iter().all(|row| row.bot_id == "bot_1"));
        assert_eq!(bot_1[0].decision, "asked_denied");
        assert_eq!(bot_1[0].hard_class.as_deref(), Some("send"));

        // The limit clamps to at least one row, never to zero.
        let none = db.list_computer_action_audit(None, 0).await.unwrap();
        assert_eq!(none.len(), 1);
        assert!(db
            .list_computer_action_audit(Some("bot_missing"), 10)
            .await
            .unwrap()
            .is_empty());
    }
}
