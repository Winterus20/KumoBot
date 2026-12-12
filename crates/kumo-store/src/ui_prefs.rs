//! Daemon-persisted UI preferences keyed by `(scope, key)`.

use chrono::Utc;
use rusqlite::{params, OptionalExtension};

use super::{Db, StoreResult};

impl Db {
    /// Stored preference JSON for `(scope, key)`, or `None` when unset.
    pub async fn get_ui_pref(
        &self,
        scope: &str,
        key: &str,
    ) -> StoreResult<Option<String>> {
        let scope = scope.to_string();
        let key = key.to_string();
        self.call(move |conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT value_json FROM ui_prefs WHERE scope = ?1 AND key = ?2",
                    params![scope, key],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(raw)
        })
        .await
    }

    /// Upsert a preference JSON document, stamping `updated_at` with now.
    pub async fn set_ui_pref(
        &self,
        scope: &str,
        key: &str,
        value_json: &str,
    ) -> StoreResult<()> {
        let scope = scope.to_string();
        let key = key.to_string();
        let value_json = value_json.to_string();
        self.call(move |conn| {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                r#"
                INSERT INTO ui_prefs (scope, key, value_json, updated_at)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(scope, key) DO UPDATE SET
                    value_json = excluded.value_json,
                    updated_at = excluded.updated_at
                "#,
                params![scope, key, value_json, now],
            )?;
            Ok(())
        })
        .await
    }
}
