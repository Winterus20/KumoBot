//! Verified action-replay cache.
//!
//! A computer-use run that a human already approved is expensive to repeat
//! blindly: the model re-plans the same intent on the same screen every time.
//! This store keeps that verified step list keyed by the exact identity it was
//! approved for — `(bot_id, app_id, intent_norm, tree_sig)` — so a later run
//! can reuse it only when the tuple is identical. Any change to the app,
//! the normalized intent or the UI tree signature is a different row, which is
//! the whole safety property: a cached plan is never applied to a screen state
//! nobody verified it on.
//!
//! The table deliberately has no foreign key to `bots` (same reason as the
//! v21 audit trail): a verified plan outlives a deleted bot. It also carries no
//! policy state — a hit is a *reuse*, never a new approval, so the hit
//! counter records evidence instead of granting anything.
//!
//! `steps_json` is replay input, not free text: [`Db::upsert_replay_entry`]
//! refuses anything that does not parse as a JSON array, so a corrupted
//! cache can never hand a non-step payload to the replay driver.

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use super::{Db, StoreError, StoreResult};

/// Columns every read returns, in the order [`row_to_entry`] expects.
const REPLAY_COLUMNS: &str =
    "id, bot_id, app_id, intent_norm, tree_sig, steps_json, hits, created_at, last_hit_at";

/// One verified plan a caller wants cached; the store stamps `id`,
/// `created_at` and the hit bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReplayEntry {
    pub bot_id: String,
    pub app_id: String,
    /// The normalized intent (`Db` never normalizes; the caller does).
    pub intent_norm: String,
    /// Signature of the UI tree the steps were verified against.
    pub tree_sig: String,
    /// The verified step list as a JSON array.
    pub steps_json: String,
}

/// One stored replay entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayEntry {
    pub id: String,
    pub bot_id: String,
    pub app_id: String,
    pub intent_norm: String,
    pub tree_sig: String,
    pub steps_json: String,
    /// How often this exact plan was reused; starts at 0.
    pub hits: u32,
    pub created_at: String,
    /// Stamped by the first [`Db::touch_replay_entry`]; `None` until then.
    pub last_hit_at: Option<String>,
}

impl Db {
    /// Stores a verified plan under its identity tuple and returns it as
    /// stored.
    ///
    /// Re-storing the same tuple is idempotent in the only way that matters
    /// here: the step list is replaced with the newly verified one, while
    /// `id`, `created_at`, `hits` and `last_hit_at` are kept. A plan that
    /// already earned hits does not lose its history because it was verified
    /// again, and the row keeps its identity (`rpl_<uuid>` is only minted for
    /// a row this call actually creates).
    ///
    /// Rejected with [`StoreError::Validation`] when a key field is blank (a
    /// blank token would silently merge unrelated intents into one entry)
    /// or when `steps_json` is not a JSON array.
    pub async fn upsert_replay_entry(&self, entry: &NewReplayEntry) -> StoreResult<ReplayEntry> {
        validate_new_entry(entry)?;
        let id = format!("rpl_{}", Uuid::new_v4().simple());
        let created_at = Utc::now().to_rfc3339();
        let bot_id = entry.bot_id.clone();
        let app_id = entry.app_id.clone();
        let intent_norm = entry.intent_norm.clone();
        let tree_sig = entry.tree_sig.clone();
        let steps_json = entry.steps_json.clone();
        self.call(move |conn| {
            // `hits` and `last_hit_at` are absent from the insert column list
            // and from the update set, so the schema defaults apply to a fresh
            // row and the stored bookkeeping survives a re-store untouched.
            let sql = format!(
                "INSERT INTO computer_action_replay \
                 (id, bot_id, app_id, intent_norm, tree_sig, steps_json, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                 ON CONFLICT (bot_id, app_id, intent_norm, tree_sig) \
                 DO UPDATE SET steps_json = excluded.steps_json \
                 RETURNING {REPLAY_COLUMNS}"
            );
            let stored = conn.query_row(
                &sql,
                params![id, bot_id, app_id, intent_norm, tree_sig, steps_json, created_at],
                row_to_entry,
            )?;
            Ok(stored)
        })
        .await
    }

    /// Looks one entry up by its full identity tuple.
    ///
    /// Every component must match exactly; a blank component simply has no
    /// row, so the lookup answers `Ok(None)` instead of failing.
    pub async fn lookup_replay_entry(
        &self,
        bot_id: &str,
        app_id: &str,
        intent_norm: &str,
        tree_sig: &str,
    ) -> StoreResult<Option<ReplayEntry>> {
        let bot_id = bot_id.to_string();
        let app_id = app_id.to_string();
        let intent_norm = intent_norm.to_string();
        let tree_sig = tree_sig.to_string();
        self.call(move |conn| {
            let sql = format!(
                "SELECT {REPLAY_COLUMNS} FROM computer_action_replay \
                 WHERE bot_id = ?1 AND app_id = ?2 AND intent_norm = ?3 AND tree_sig = ?4"
            );
            let found = conn
                .query_row(
                    &sql,
                    params![bot_id, app_id, intent_norm, tree_sig],
                    row_to_entry,
                )
                .optional()?;
            Ok(found)
        })
        .await
    }

    /// Records one reuse: increments `hits`, stamps `last_hit_at` and returns
    /// the new hit count.
    ///
    /// A missing row is [`StoreError::NotFound`] rather than a silent zero:
    /// "this plan was reused" must not be reported for a plan that is gone
    /// (a concurrent prune, a wrong id). A blank id is
    /// [`StoreError::Validation`] for the same reason.
    pub async fn touch_replay_entry(&self, id: &str) -> StoreResult<u32> {
        if id.trim().is_empty() {
            return Err(StoreError::Validation(
                "replay entry id cannot be empty".to_string(),
            ));
        }
        let id = id.to_string();
        let id_for_error = id.clone();
        let hit_at = Utc::now().to_rfc3339();
        self.call(move |conn| {
            let hits = conn
                .query_row(
                    "UPDATE computer_action_replay \
                     SET hits = hits + 1, last_hit_at = ?2 \
                     WHERE id = ?1 \
                     RETURNING hits",
                    params![id, hit_at],
                    |row| row.get::<_, u32>(0),
                )
                .optional()?;
            hits.ok_or_else(|| StoreError::NotFound(format!("replay entry '{id_for_error}' not found")))
        })
        .await
    }

    /// Retention for one bot: keeps the newest `keep` entries by
    /// `created_at` (newest insert first on a tie) and deletes the rest,
    /// returning how many rows went away.
    ///
    /// `keep = 0` empties that bot's cache on purpose. Another bot's entries
    /// are never touched, so one busy bot cannot evict another's verified
    /// plans. A blank `bot_id` is refused instead of read as a wildcard.
    pub async fn prune_replay_entries(&self, bot_id: &str, keep: u32) -> StoreResult<u32> {
        if bot_id.trim().is_empty() {
            return Err(StoreError::Validation(
                "replay entry bot_id cannot be empty".to_string(),
            ));
        }
        let bot_id = bot_id.to_string();
        self.call(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM computer_action_replay \
                 WHERE bot_id = ?1 AND id NOT IN ( \
                     SELECT id FROM computer_action_replay \
                      WHERE bot_id = ?1 \
                      ORDER BY created_at DESC, rowid DESC \
                      LIMIT ?2 \
                 )",
                params![bot_id, keep],
            )?;
            Ok(deleted as u32)
        })
        .await
    }

    /// How many entries that bot has cached.
    pub async fn count_replay_entries(&self, bot_id: &str) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| {
            let count = conn.query_row(
                "SELECT COUNT(*) FROM computer_action_replay WHERE bot_id = ?1",
                params![bot_id],
                |row| row.get::<_, u32>(0),
            )?;
            Ok(count)
        })
        .await
    }
}

/// Rejects a blank identity token; returns `()` for a usable one.
fn require_non_empty(field: &'static str, value: &str) -> StoreResult<()> {
    if value.trim().is_empty() {
        return Err(StoreError::Validation(format!(
            "replay entry {field} cannot be empty"
        )));
    }
    Ok(())
}

/// Rejects `steps_json` unless it parses as a JSON array.
///
/// The column is replay input, so it is validated on write instead of trusted
/// as text; a scalar, an object or malformed JSON is a caller bug that would
/// otherwise surface as a confusing failure inside the replay driver.
fn validate_steps_json(steps_json: &str) -> StoreResult<()> {
    serde_json::from_str::<Vec<serde_json::Value>>(steps_json).map_err(|err| {
        StoreError::Validation(format!(
            "replay entry steps_json must be a JSON array of steps: {err}"
        ))
    })?;
    Ok(())
}

fn validate_new_entry(entry: &NewReplayEntry) -> StoreResult<()> {
    require_non_empty("bot_id", &entry.bot_id)?;
    require_non_empty("app_id", &entry.app_id)?;
    require_non_empty("intent_norm", &entry.intent_norm)?;
    require_non_empty("tree_sig", &entry.tree_sig)?;
    validate_steps_json(&entry.steps_json)
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReplayEntry> {
    Ok(ReplayEntry {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        app_id: row.get(2)?,
        intent_norm: row.get(3)?,
        tree_sig: row.get(4)?,
        steps_json: row.get(5)?,
        hits: row.get(6)?,
        created_at: row.get(7)?,
        last_hit_at: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        bot_id: &str,
        app_id: &str,
        intent_norm: &str,
        tree_sig: &str,
        steps_json: &str,
    ) -> NewReplayEntry {
        NewReplayEntry {
            bot_id: bot_id.to_string(),
            app_id: app_id.to_string(),
            intent_norm: intent_norm.to_string(),
            tree_sig: tree_sig.to_string(),
            steps_json: steps_json.to_string(),
        }
    }

    /// One plausible verified plan: click Save on a known screen state.
    fn sample(bot_id: &str, intent_norm: &str) -> NewReplayEntry {
        entry(
            bot_id,
            "app_notepad",
            intent_norm,
            "tree_save_dialog",
            r#"[{"action":"click","target":"Save"}]"#,
        )
    }

    /// Rewrites one row's stamped timestamp so retention has something to
    /// order (the store always stamps "now").
    async fn backdate(db: &Db, id: &str, created_at: &str) {
        let id = id.to_string();
        let created_at = created_at.to_string();
        db.call(move |conn| {
            conn.execute(
                "UPDATE computer_action_replay SET created_at = ?2 WHERE id = ?1",
                params![id, created_at],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn upsert_then_lookup_round_trips_a_verified_plan() {
        let db = Db::open_in_memory().unwrap();
        let new = sample("bot_1", "save_file");
        let stored = db.upsert_replay_entry(&new).await.unwrap();

        assert!(stored.id.starts_with("rpl_"), "id: {}", stored.id);
        assert_eq!(stored.bot_id, "bot_1");
        assert_eq!(stored.app_id, "app_notepad");
        assert_eq!(stored.intent_norm, "save_file");
        assert_eq!(stored.tree_sig, "tree_save_dialog");
        assert_eq!(stored.steps_json, new.steps_json);
        assert_eq!(stored.hits, 0, "a fresh entry starts unused");
        assert_eq!(stored.last_hit_at, None, "nothing has hit it yet");
        assert!(!stored.created_at.is_empty());

        let found = db
            .lookup_replay_entry("bot_1", "app_notepad", "save_file", "tree_save_dialog")
            .await
            .unwrap();
        assert_eq!(found.as_ref(), Some(&stored));
        assert_eq!(db.count_replay_entries("bot_1").await.unwrap(), 1);

        // Every component of the tuple is load-bearing.
        for (bot, app, intent, tree) in [
            ("bot_2", "app_notepad", "save_file", "tree_save_dialog"),
            ("bot_1", "app_other", "save_file", "tree_save_dialog"),
            ("bot_1", "app_notepad", "save_as", "tree_save_dialog"),
            ("bot_1", "app_notepad", "save_file", "tree_other"),
        ] {
            assert!(
                db.lookup_replay_entry(bot, app, intent, tree)
                    .await
                    .unwrap()
                    .is_none(),
                "a changed tuple must not match: {bot}/{app}/{intent}/{tree}"
            );
        }
    }

    #[tokio::test]
    async fn re_upsert_replaces_steps_and_keeps_hits_and_created_at() {
        let db = Db::open_in_memory().unwrap();
        let first = db.upsert_replay_entry(&sample("bot_1", "save_file")).await.unwrap();
        assert_eq!(db.touch_replay_entry(&first.id).await.unwrap(), 1);

        let mut reverified = sample("bot_1", "save_file");
        reverified.steps_json = r#"[{"action":"press","keys":["Ctrl","S"]}]"#.to_string();
        let second = db.upsert_replay_entry(&reverified).await.unwrap();

        assert_eq!(second.id, first.id, "the tuple keeps its row identity");
        assert_eq!(second.created_at, first.created_at, "creation time is kept");
        assert_eq!(second.hits, 1, "re-storing never resets the hit count");
        assert!(
            second.last_hit_at.is_some(),
            "the hit stamp survives a re-store"
        );
        assert_eq!(second.steps_json, reverified.steps_json, "steps are replaced");
        assert_eq!(db.count_replay_entries("bot_1").await.unwrap(), 1);
    }

    #[tokio::test]
    async fn touch_increments_hits_and_stamps_last_hit_at() {
        let db = Db::open_in_memory().unwrap();
        let stored = db.upsert_replay_entry(&sample("bot_1", "save_file")).await.unwrap();

        for expected in 1..=3 {
            assert_eq!(db.touch_replay_entry(&stored.id).await.unwrap(), expected);
        }
        let after = db
            .lookup_replay_entry("bot_1", "app_notepad", "save_file", "tree_save_dialog")
            .await
            .unwrap()
            .expect("the touched entry is still there");
        assert_eq!(after.hits, 3);
        assert!(after.last_hit_at.is_some(), "touch stamps the time");
        assert_eq!(after.steps_json, stored.steps_json, "touch never rewrites steps");

        // A missing plan is reported, never counted as a reuse.
        assert!(matches!(
            db.touch_replay_entry("rpl_missing").await.unwrap_err(),
            StoreError::NotFound(_)
        ));
        for blank in ["", "   "] {
            assert!(matches!(
                db.touch_replay_entry(blank).await.unwrap_err(),
                StoreError::Validation(_)
            ));
        }
    }

    #[tokio::test]
    async fn prune_keeps_the_newest_n_per_bot() {
        let db = Db::open_in_memory().unwrap();

        let mut bot_1 = Vec::new();
        for (intent, created_at) in [
            ("intent_a", "2026-01-01T00:00:00+00:00"),
            ("intent_b", "2026-02-01T00:00:00+00:00"),
            ("intent_c", "2026-03-01T00:00:00+00:00"),
            ("intent_d", "2026-04-01T00:00:00+00:00"),
        ] {
            let stored = db.upsert_replay_entry(&sample("bot_1", intent)).await.unwrap();
            backdate(&db, &stored.id, created_at).await;
            bot_1.push(stored);
        }
        for intent in ["intent_x", "intent_y"] {
            db.upsert_replay_entry(&sample("bot_2", intent)).await.unwrap();
        }
        assert_eq!(db.count_replay_entries("bot_1").await.unwrap(), 4);
        assert_eq!(db.count_replay_entries("bot_2").await.unwrap(), 2);

        let deleted = db.prune_replay_entries("bot_1", 2).await.unwrap();
        assert_eq!(deleted, 2, "the two oldest bot_1 entries go");
        assert_eq!(db.count_replay_entries("bot_1").await.unwrap(), 2);
        assert_eq!(
            db.count_replay_entries("bot_2").await.unwrap(),
            2,
            "another bot's cache is untouched"
        );
        for intent in ["intent_c", "intent_d"] {
            assert!(
                db.lookup_replay_entry("bot_1", "app_notepad", intent, "tree_save_dialog")
                    .await
                    .unwrap()
                    .is_some(),
                "{intent} is among the newest two and must survive"
            );
        }
        for intent in ["intent_a", "intent_b"] {
            assert!(
                db.lookup_replay_entry("bot_1", "app_notepad", intent, "tree_save_dialog")
                    .await
                    .unwrap()
                    .is_none(),
                "{intent} is older than the kept window"
            );
        }
        // The kept rows are the original ones, not re-created copies.
        for kept in ["intent_c", "intent_d"] {
            let id: String = db
                .call({
                    let intent = kept.to_string();
                    move |conn| {
                        let row = conn.query_row(
                            "SELECT id FROM computer_action_replay \
                             WHERE bot_id = 'bot_1' AND intent_norm = ?1",
                            params![intent],
                            |row| row.get(0),
                        )?;
                        Ok(row)
                    }
                })
                .await
                .unwrap();
            let original = bot_1
                .iter()
                .find(|entry| entry.intent_norm == kept)
                .expect("the kept entry was inserted above");
            assert_eq!(id, original.id, "{kept} is the row inserted above");
        }

        // `keep = 0` empties the bot's cache on purpose.
        assert_eq!(db.prune_replay_entries("bot_1", 0).await.unwrap(), 2);
        assert_eq!(db.count_replay_entries("bot_1").await.unwrap(), 0);
        assert_eq!(db.count_replay_entries("bot_2").await.unwrap(), 2);

        // A blank bot id is refused instead of read as a wildcard.
        for blank in ["", "   "] {
            assert!(matches!(
                db.prune_replay_entries(blank, 2).await.unwrap_err(),
                StoreError::Validation(_)
            ));
        }
        assert_eq!(db.count_replay_entries("bot_2").await.unwrap(), 2);
    }

    #[tokio::test]
    async fn validation_rejects_blank_fields_and_non_array_steps() {
        let db = Db::open_in_memory().unwrap();

        let cases = [
            ("bot_id", entry("", "app_notepad", "save_file", "tree", "[]")),
            ("bot_id", entry("   ", "app_notepad", "save_file", "tree", "[]")),
            ("app_id", entry("bot_1", "", "save_file", "tree", "[]")),
            ("intent_norm", entry("bot_1", "app_notepad", "", "tree", "[]")),
            ("tree_sig", entry("bot_1", "app_notepad", "save_file", "", "[]")),
        ];
        for (field, candidate) in cases {
            match db.upsert_replay_entry(&candidate).await.unwrap_err() {
                StoreError::Validation(message) => {
                    assert!(
                        message.contains(field),
                        "the message must name {field}: {message}"
                    );
                }
                other => panic!("blank {field} must be a validation error, got {other:?}"),
            }
        }

        for steps_json in ["", "   ", "{}", "null", "\"steps\"", "[", "not json"] {
            match db
                .upsert_replay_entry(&entry(
                    "bot_1",
                    "app_notepad",
                    "save_file",
                    "tree",
                    steps_json,
                ))
                .await
                .unwrap_err()
            {
                StoreError::Validation(message) => {
                    assert!(
                        message.contains("steps_json"),
                        "the message must name steps_json: {message}"
                    );
                }
                other => panic!("steps_json {steps_json:?} must be rejected, got {other:?}"),
            }
        }

        // Nothing above reached the table.
        assert_eq!(db.count_replay_entries("bot_1").await.unwrap(), 0);
        assert!(db
            .lookup_replay_entry("bot_1", "app_notepad", "save_file", "tree")
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_touches_serialise_on_one_row() {
        let db = Db::open_in_memory().unwrap();
        let stored = db.upsert_replay_entry(&sample("bot_1", "save_file")).await.unwrap();

        let mut handles = Vec::new();
        for _ in 0..8 {
            let db = db.clone();
            let id = stored.id.clone();
            handles.push(tokio::spawn(async move { db.touch_replay_entry(&id).await }));
        }
        let mut observed = Vec::new();
        for handle in handles {
            observed.push(handle.await.expect("touch task panicked").unwrap());
        }
        observed.sort_unstable();
        assert_eq!(
            observed,
            (1..=8).collect::<Vec<u32>>(),
            "every concurrent touch must observe a distinct hit count"
        );

        let after = db
            .lookup_replay_entry("bot_1", "app_notepad", "save_file", "tree_save_dialog")
            .await
            .unwrap()
            .expect("the entry survives concurrent touches");
        assert_eq!(after.hits, 8);
        assert!(after.last_hit_at.is_some());
    }
}
