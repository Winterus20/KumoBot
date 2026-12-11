//! Append-only event log used as the client sync cursor.

use chrono::Utc;
use kumo_proto::{EventEnvelope, EventKind};
use rusqlite::{params, Connection};

use super::{Db, StoreResult};

impl Db {
    // -------------------------------------------------------------------------
    // Events Log (cursor-based sync)
    // -------------------------------------------------------------------------

    pub async fn append_event(
        &self,
        bot_id: Option<&str>,
        kind: &EventKind,
    ) -> StoreResult<EventEnvelope> {
        let bot_id = bot_id.map(str::to_string);
        let kind = kind.clone();
        self.call(move |conn| append_event_sync(conn, bot_id.as_deref(), &kind))
            .await
    }

    pub async fn events_since(
        &self,
        since_event_id: i64,
        limit: Option<usize>,
    ) -> StoreResult<Vec<EventEnvelope>> {
        self.call(move |conn| events_since_sync(conn, since_event_id, limit))
            .await
    }

    pub async fn latest_event_id(&self) -> StoreResult<i64> {
        self.call(|conn| {
            let id: i64 =
                conn.query_row("SELECT COALESCE(MAX(event_id), 0) FROM events", [], |row| {
                    row.get(0)
                })?;
            Ok(id)
        })
        .await
    }
}

fn append_event_sync(
    conn: &mut Connection,
    bot_id: Option<&str>,
    kind: &EventKind,
) -> StoreResult<EventEnvelope> {
    let now = Utc::now().to_rfc3339();
    let payload_val = serde_json::to_value(kind)?;
    let kind_tag = payload_val
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let payload_json = serde_json::to_string(&payload_val)?;

    conn.execute(
        r#"
        INSERT INTO events (bot_id, kind, payload_json, created_at)
        VALUES (?1, ?2, ?3, ?4)
        "#,
        params![bot_id, kind_tag, payload_json, now],
    )?;
    let event_id = conn.last_insert_rowid();

    Ok(EventEnvelope {
        event_id,
        bot_id: bot_id.map(str::to_string),
        kind: kind.clone(),
        created_at: now,
    })
}

fn row_to_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventEnvelope> {
    let payload_json: String = row.get(2)?;
    let kind: EventKind = serde_json::from_str(&payload_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(EventEnvelope {
        event_id: row.get(0)?,
        bot_id: row.get(1)?,
        kind,
        created_at: row.get(3)?,
    })
}

fn events_since_sync(
    conn: &mut Connection,
    since_event_id: i64,
    limit: Option<usize>,
) -> StoreResult<Vec<EventEnvelope>> {
    let limit = limit.unwrap_or(1000).clamp(1, 10_000) as i64;
    let mut stmt = conn.prepare(
        r#"
        SELECT event_id, bot_id, payload_json, created_at
        FROM events
        WHERE event_id > ?1
        ORDER BY event_id ASC
        LIMIT ?2
        "#,
    )?;
    let rows = stmt.query_map(params![since_event_id, limit], row_to_event)?;
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for r in rows {
        match r {
            Ok(ev) => out.push(ev),
            // A single legacy/corrupt row must not poison the whole replay:
            // older payloads (e.g. the removed mock provider variant) can
            // fail to deserialize long after they were written. Skip them and
            // keep the rest of the history flowing — but count them, so the
            // loss is visible instead of silent.
            Err(_err) => skipped += 1,
        }
    }
    if skipped > 0 {
        tracing::warn!(
            skipped,
            since_event_id,
            "event replay skipped undecodable rows"
        );
    }
    Ok(out)
}
