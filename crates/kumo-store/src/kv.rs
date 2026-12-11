//! Plugin key-value storage.

use chrono::Utc;
use rusqlite::{params, OptionalExtension};

use super::{Db, StoreResult};

impl Db {
    // -------------------------------------------------------------------------
    // Plugin KV
    // -------------------------------------------------------------------------

    pub async fn kv_get(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> StoreResult<Option<serde_json::Value>> {
        let plugin_id = plugin_id.to_string();
        let key = key.to_string();
        self.call(move |conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT value_json FROM plugin_kv WHERE plugin_id = ?1 AND key = ?2",
                    params![plugin_id, key],
                    |row| row.get(0),
                )
                .optional()?;
            match raw {
                Some(s) => Ok(Some(serde_json::from_str(&s)?)),
                None => Ok(None),
            }
        })
        .await
    }

    pub async fn kv_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: &serde_json::Value,
    ) -> StoreResult<()> {
        let plugin_id = plugin_id.to_string();
        let key = key.to_string();
        let value_json = serde_json::to_string(value)?;
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                r#"
                INSERT INTO plugin_kv (plugin_id, key, value_json, updated_at)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(plugin_id, key) DO UPDATE SET
                    value_json = excluded.value_json,
                    updated_at = excluded.updated_at
                "#,
                params![plugin_id, key, value_json, now],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn kv_delete(&self, plugin_id: &str, key: &str) -> StoreResult<bool> {
        let plugin_id = plugin_id.to_string();
        let key = key.to_string();
        self.call(move |conn| {
            let changed = conn.execute(
                "DELETE FROM plugin_kv WHERE plugin_id = ?1 AND key = ?2",
                params![plugin_id, key],
            )?;
            Ok(changed > 0)
        })
        .await
    }

    pub async fn kv_list(&self, plugin_id: &str) -> StoreResult<Vec<(String, serde_json::Value)>> {
        let plugin_id = plugin_id.to_string();
        self.call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT key, value_json FROM plugin_kv WHERE plugin_id = ?1 ORDER BY key ASC",
            )?;
            let mut rows = stmt.query(params![plugin_id])?;
            let mut out = Vec::new();
            while let Some(row) = rows.next()? {
                let k: String = row.get(0)?;
                let v_str: String = row.get(1)?;
                out.push((k, serde_json::from_str(&v_str)?));
            }
            Ok(out)
        })
        .await
    }
}
