//! Durable computer-action audit log for the three-mode approval policy.
//!
//! The gate in `kumo-agent/src/policy.rs` writes one row per decision —
//! including the decisions that never asked anyone (`Açık` mode and
//! `Otomatik` with a low-risk claim) — so "the bot did something without
//! prompting me" always has a stored answer. The external agent surfaces
//! (`kumo-external`'s ACP and Copilot bridges) write the same row shape for
//! their own `Açık`-mode auto-allows, through the shared helper in
//! `kumo-external/src/audit.rs`. The table deliberately has no foreign key to
//! `bots`: the audit trail outlives a deleted bot, which is the whole point of
//! keeping it.
//!
//! Because nothing bounds that growth on its own, the table ships its own
//! retention: [`Db::prune_computer_action_audit`] drops rows older than a
//! cutoff wholesale, and [`Db::sweep_computer_action_audit`] compacts the
//! repeat-heavy "read was exempt" rows into one row per identical group. Both
//! are plain store APIs; the write path never calls them, so an insert can
//! never silently delete history behind the caller's back.

use chrono::Utc;
use rusqlite::params;
use uuid::Uuid;

use super::{Db, StoreError, StoreResult};

/// Which gate produced the row: the native builtin gate (a tool the agent
/// process itself owns) or an MCP server tool.
///
/// Stored as its own column instead of being inferred from
/// `server_id = ""`, so "the builtin gate could not name a server" and "an
/// external surface could not attribute a provider" stay distinguishable
/// instead of collapsing onto one empty string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputerAuditGateKind {
    /// The native builtin gate (shell/file/other local tools).
    Builtin,
    /// A tool proxied from an MCP server.
    Mcp,
}

impl ComputerAuditGateKind {
    /// The token stored in `gate_kind`.
    pub fn token(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Mcp => "mcp",
        }
    }

    /// The pre-v22 identity rule, for rows written without an explicit kind:
    /// an empty `server_id` marked the builtin gate.
    pub fn from_server_id(server_id: &str) -> Self {
        if server_id.trim().is_empty() {
            Self::Builtin
        } else {
            Self::Mcp
        }
    }
}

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
    /// `isolated` or `real` browser profile kind at decision time. A surface
    /// with no profile knowledge of its own (the external agent bridges)
    /// stores `unknown` instead of claiming one.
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
    /// `builtin` or `mcp` ([`ComputerAuditGateKind`]); schema v22.
    pub gate_kind: String,
    pub created_at: String,
}

impl Db {
    /// Appends one audit row and returns it as stored.
    ///
    /// The gate kind is derived from `server_id` (the pre-v22 rule), so every
    /// existing caller keeps its exact signature and still writes the new
    /// column. A surface that knows better — an external agent bridge that
    /// proxied an MCP tool but could not name the server — uses
    /// [`Db::insert_computer_action_audit_with_gate_kind`].
    pub async fn insert_computer_action_audit(
        &self,
        audit: &NewComputerActionAudit,
    ) -> StoreResult<ComputerActionAudit> {
        self.insert_computer_action_audit_with_gate_kind(audit, None)
            .await
    }

    /// Appends one audit row with an explicit gate kind; `None` falls back to
    /// the derivation [`ComputerAuditGateKind::from_server_id`] applies.
    pub async fn insert_computer_action_audit_with_gate_kind(
        &self,
        audit: &NewComputerActionAudit,
        gate_kind: Option<ComputerAuditGateKind>,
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
            gate_kind: gate_kind
                .unwrap_or_else(|| ComputerAuditGateKind::from_server_id(&audit.server_id))
                .token()
                .to_string(),
            created_at,
        };
        let stored = row.clone();
        self.call(move |conn| {
            conn.execute(
                r#"
                INSERT INTO computer_action_audit (
                    id, bot_id, turn_id, server_id, tool_name, permission_level,
                    decision, reason, risk, hard_class, profile_kind, gate_kind, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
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
                    row.gate_kind,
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
    /// returns an unbounded table. The ordering (`created_at DESC, rowid
    /// DESC`) is exactly what the v22 indexes serve: `(created_at, rowid)`
    /// for the trail-wide read and `(bot_id, created_at, rowid)` for the
    /// bot-scoped read, each scanned backwards.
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
                               decision, reason, risk, hard_class, profile_kind, gate_kind,
                               created_at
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
                               decision, reason, risk, hard_class, profile_kind, gate_kind,
                               created_at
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

    /// Retention: deletes every audit row created before `before_created_at`,
    /// returning how many rows went away.
    ///
    /// `before_created_at` must be the same RFC3339 UTC shape the store
    /// stamps (`Utc::now().to_rfc3339()`); with a fixed offset and format a
    /// lexicographic string comparison *is* a chronological one, which is
    /// why the column takes the plain `<` and needs no date parsing in SQL.
    /// An empty cutoff is rejected rather than read as "delete nothing" or,
    /// worse, as a wildcard.
    pub async fn prune_computer_action_audit(
        &self,
        before_created_at: &str,
    ) -> StoreResult<u64> {
        let cutoff = validated_cutoff(before_created_at)?;
        self.call(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM computer_action_audit WHERE created_at < ?1",
                params![cutoff],
            )?;
            Ok(deleted as u64)
        })
        .await
    }

    /// Compaction: collapses the repeated "the read was exempt" rows older
    /// than `before_created_at` down to one row per identical group,
    /// returning how many rows were folded away.
    ///
    /// A read-exempt step is the noisiest row the trail writes — the same
    /// bot reading the same page through the same tool at the same level
    /// again and again. Keeping the **newest** row of each such group
    /// preserves the fact ("this bot read that page through this tool") while
    /// dropping the repetition; every other reason is left untouched, so a
    /// sent/paid/deleted action is never compacted away. The API is
    /// deliberately separate from the write path: when it runs is the
    /// caller's decision, not a side effect of an insert.
    pub async fn sweep_computer_action_audit(
        &self,
        before_created_at: &str,
    ) -> StoreResult<u64> {
        let cutoff = validated_cutoff(before_created_at)?;
        self.call(move |conn| {
            let deleted = conn.execute(
                r#"
                DELETE FROM computer_action_audit
                 WHERE created_at < ?1
                   AND reason = 'read_exempt'
                   AND rowid NOT IN (
                       SELECT MAX(rowid)
                         FROM computer_action_audit
                        WHERE created_at < ?1
                          AND reason = 'read_exempt'
                        GROUP BY bot_id, server_id, tool_name, permission_level,
                                 decision, reason, profile_kind, gate_kind
                   )
                "#,
                params![cutoff],
            )?;
            Ok(deleted as u64)
        })
        .await
    }
}

/// Rejects a blank retention cutoff; returns the trimmed value otherwise.
fn validated_cutoff(before_created_at: &str) -> StoreResult<String> {
    let cutoff = before_created_at.trim();
    if cutoff.is_empty() {
        return Err(StoreError::Validation(
            "audit retention cutoff cannot be empty".to_string(),
        ));
    }
    Ok(cutoff.to_string())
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
        gate_kind: row.get(11)?,
        created_at: row.get(12)?,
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
        assert_eq!(stored.gate_kind, "mcp", "a named server is an MCP tool");
        assert!(!stored.created_at.is_empty());

        let listed = db.list_computer_action_audit(Some("bot_1"), 10).await.unwrap();
        assert_eq!(listed, vec![stored]);
    }

    #[tokio::test]
    async fn gate_kind_is_derived_for_legacy_callers_and_overridable_when_known() {
        let db = Db::open_in_memory().unwrap();
        // The pre-v22 rule: no server id meant the builtin gate.
        let mut builtin = row("bot_1", "auto_allow", "open_mode", None);
        builtin.server_id = String::new();
        builtin.tool_name = "shell_exec".to_string();
        let stored = db.insert_computer_action_audit(&builtin).await.unwrap();
        assert_eq!(stored.gate_kind, "builtin");

        // An external surface that proxied an MCP tool but could not name the
        // provider still says `mcp`: the empty server id is an unattributed
        // server, not a builtin tool.
        let mut unattributed = row("bot_1", "auto_allow", "open_mode", None);
        unattributed.server_id = String::new();
        let stored = db
            .insert_computer_action_audit_with_gate_kind(
                &unattributed,
                Some(ComputerAuditGateKind::Mcp),
            )
            .await
            .unwrap();
        assert_eq!(stored.gate_kind, "mcp");

        // The derivation is a pure function of the stored server id.
        assert_eq!(ComputerAuditGateKind::from_server_id(""), ComputerAuditGateKind::Builtin);
        assert_eq!(
            ComputerAuditGateKind::from_server_id("   "),
            ComputerAuditGateKind::Builtin
        );
        assert_eq!(
            ComputerAuditGateKind::from_server_id("browser-b1"),
            ComputerAuditGateKind::Mcp
        );
        assert_eq!(ComputerAuditGateKind::Builtin.token(), "builtin");
        assert_eq!(ComputerAuditGateKind::Mcp.token(), "mcp");

        // Both stored shapes stay readable from the trail-wide query.
        let all = db.list_computer_action_audit(None, 10).await.unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|row| row.gate_kind == "builtin"));
        assert!(all.iter().any(|row| row.gate_kind == "mcp"));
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

    /// Rewrites one row's stamped timestamp so a retention cutoff has
    /// something to compare against (the store always stamps "now").
    async fn backdate(db: &Db, id: &str, created_at: &str) {
        let id = id.to_string();
        let created_at = created_at.to_string();
        db.call(move |conn| {
            conn.execute(
                "UPDATE computer_action_audit SET created_at = ?2 WHERE id = ?1",
                params![id, created_at],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn prune_drops_rows_older_than_the_cutoff_and_rejects_a_blank_one() {
        let db = Db::open_in_memory().unwrap();
        let old = db
            .insert_computer_action_audit(&row("bot_1", "auto_allow", "open_mode", None))
            .await
            .unwrap();
        let fresh = db
            .insert_computer_action_audit(&row("bot_1", "asked_approved", "ask_all_action", None))
            .await
            .unwrap();
        backdate(&db, &old.id, "2026-01-01T00:00:00+00:00").await;
        backdate(&db, &fresh.id, "2026-06-01T00:00:00+00:00").await;

        let deleted = db
            .prune_computer_action_audit("2026-03-01T00:00:00+00:00")
            .await
            .unwrap();
        assert_eq!(deleted, 1, "only the pre-cutoff row goes");
        let remaining = db.list_computer_action_audit(None, 10).await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, fresh.id);

        // A blank cutoff is refused instead of read as a wildcard.
        for blank in ["", "   "] {
            let err = db.prune_computer_action_audit(blank).await.unwrap_err();
            assert!(
                matches!(err, StoreError::Validation(_)),
                "blank cutoff {blank:?}: {err}"
            );
        }
        // Nothing else was deleted by the rejected calls.
        assert_eq!(db.list_computer_action_audit(None, 10).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn sweep_folds_repeated_exempt_reads_and_leaves_every_other_decision() {
        let db = Db::open_in_memory().unwrap();
        let cutoff = "2026-03-01T00:00:00+00:00";
        let old = "2026-01-01T00:00:00+00:00";

        // Three identical exempt reads, all pre-cutoff: they collapse to one.
        let mut read_ids = Vec::new();
        for _ in 0..3 {
            let mut read = row("bot_1", "auto_allow", "read_exempt", None);
            read.tool_name = "mcp__browser-b1__browser_read".to_string();
            read.permission_level = "open".to_string();
            let stored = db.insert_computer_action_audit(&read).await.unwrap();
            backdate(&db, &stored.id, old).await;
            read_ids.push(stored.id);
        }
        // A newer exempt read survives the cutoff untouched.
        let mut fresh_read = row("bot_1", "auto_allow", "read_exempt", None);
        fresh_read.tool_name = "mcp__browser-b1__browser_read".to_string();
        fresh_read.permission_level = "open".to_string();
        let fresh = db.insert_computer_action_audit(&fresh_read).await.unwrap();
        backdate(&db, &fresh.id, "2026-06-01T00:00:00+00:00").await;

        // A hard-class decision in the same window is never compacted.
        let mut hard = row("bot_1", "asked_denied", "hard_class", Some("send"));
        hard.tool_name = "mcp__browser-b1__browser_send".to_string();
        let hard_stored = db.insert_computer_action_audit(&hard).await.unwrap();
        backdate(&db, &hard_stored.id, old).await;

        // A different tool's exempt read is its own group and stays.
        let mut other_read = row("bot_1", "auto_allow", "read_exempt", None);
        other_read.tool_name = "mcp__browser-b1__browser_snapshot".to_string();
        other_read.permission_level = "open".to_string();
        let other = db.insert_computer_action_audit(&other_read).await.unwrap();
        backdate(&db, &other.id, old).await;

        let folded = db.sweep_computer_action_audit(cutoff).await.unwrap();
        assert_eq!(folded, 2, "three identical old reads fold down to one");

        let remaining = db.list_computer_action_audit(None, 100).await.unwrap();
        let ids: Vec<&str> = remaining.iter().map(|row| row.id.as_str()).collect();
        let newest_old_read = read_ids.last().unwrap();
        assert!(ids.contains(&newest_old_read.as_str()), "the newest of the group stays");
        assert!(!ids.contains(&read_ids[0].as_str()), "the older repeats are gone");
        assert!(!ids.contains(&read_ids[1].as_str()));
        assert!(ids.contains(&fresh.id.as_str()), "a post-cutoff read is untouched");
        assert!(ids.contains(&hard_stored.id.as_str()), "hard-class rows never compact");
        assert!(ids.contains(&other.id.as_str()), "another tool is another group");

        // A blank cutoff is refused here too.
        assert!(matches!(
            db.sweep_computer_action_audit(" ").await.unwrap_err(),
            StoreError::Validation(_)
        ));
    }
}
