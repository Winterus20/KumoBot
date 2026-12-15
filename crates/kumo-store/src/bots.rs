//! Bot profiles, appearance/provider config, archival, and compaction state.

use chrono::Utc;
use kumo_proto::{
    ArchivedBotSummary, BotAppearance, BotProfile, BotRole, ComputerConfig, CreateBotRequest,
    ProviderConfig, ProviderKind, UpdateBotRequest, APPEARANCE_BODY_IDS, APPEARANCE_HUE_PRESETS,
    APPEARANCE_IMAGE_MAX_CHARS,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{enum_to_str, Db, StoreError, StoreResult};

/// Compaction state of a bot's chat, stored on the bots row itself
/// (compaction_summary / compacted_up_to_message_id columns).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotCompactionState {
    pub bot_id: String,
    pub summary_markdown: Option<String>,
    pub compacted_up_to_message_id: Option<String>,
}

impl Db {
    // -------------------------------------------------------------------------
    // Bots CRUD
    // -------------------------------------------------------------------------

    pub async fn create_bot(&self, req: CreateBotRequest) -> StoreResult<BotProfile> {
        self.call(move |conn| create_bot_sync(conn, req)).await
    }

    pub async fn get_bot(&self, id: &str) -> StoreResult<Option<BotProfile>> {
        let id = id.to_string();
        self.call(move |conn| get_bot_sync(conn, &id)).await
    }

    pub async fn get_primary_bot(&self) -> StoreResult<Option<BotProfile>> {
        self.call(get_primary_bot_sync).await
    }

    pub async fn list_bots(&self) -> StoreResult<Vec<BotProfile>> {
        self.call(list_bots_sync).await
    }

    pub async fn update_bot(
        &self,
        id: &str,
        req: UpdateBotRequest,
    ) -> StoreResult<Option<BotProfile>> {
        let id = id.to_string();
        self.call(move |conn| update_bot_sync(conn, &id, req)).await
    }

    pub async fn set_primary_bot(&self, id: &str) -> StoreResult<Option<BotProfile>> {
        let id = id.to_string();
        self.call(move |conn| {
            update_bot_sync(
                conn,
                &id,
                UpdateBotRequest {
                    is_primary: Some(true),
                    ..Default::default()
                },
            )
        })
        .await
    }

    pub async fn delete_bot(&self, id: &str) -> StoreResult<bool> {
        let id = id.to_string();
        self.call(move |conn| {
            let primary: Option<i64> = conn
                .query_row(
                    "SELECT is_primary FROM bots WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(is_primary) = primary else {
                return Ok(false);
            };
            if is_primary != 0 {
                return Err(StoreError::CannotDeletePrimary(id));
            }
            let changed = conn.execute("DELETE FROM bots WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
        .await
    }

    /// Soft-deletes a bot: stamps deleted_at, archives its unarchived
    /// messages, returns how many messages were archived by this call.
    /// Primary bots are refused.
    pub async fn archive_bot(&self, bot_id: &str) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| archive_bot_sync(conn, &bot_id)).await
    }

    /// Permanently deletes a bot: all of its messages, its memories, and
    /// the bot row. Returns the archived-message count measured before
    /// deletion (for the delete response). Primary bots are refused.
    pub async fn hard_delete_bot(&self, bot_id: &str) -> StoreResult<u32> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| hard_delete_bot_sync(conn, &bot_id))
            .await
    }

    /// Lists soft-deleted bots with their archived-message counts,
    /// most recently deleted first.
    pub async fn list_archived_bots(&self) -> StoreResult<Vec<ArchivedBotSummary>> {
        self.call(list_archived_bots_sync).await
    }

    // -------------------------------------------------------------------------
    // Bot compaction state (stored on the bots row)
    // -------------------------------------------------------------------------

    /// Returns the compaction state of a bot's chat (summary + cutoff message),
    /// or None when no such bot exists. A bot that was never compacted returns
    /// a state whose fields are both None.
    pub async fn get_bot_compaction_state(
        &self,
        bot_id: &str,
    ) -> StoreResult<Option<BotCompactionState>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| get_bot_compaction_state_sync(conn, &bot_id))
            .await
    }

    /// Replaces a bot's compaction state. Passing None for both fields resets
    /// compaction (the clear flow calls this after archiving messages);
    /// passing Some values records a fresh compaction. Returns the new state,
    /// or None when no such bot exists.
    ///
    /// `updated_at` is deliberately left untouched: compaction rewrites chat
    /// bookkeeping, not the bot profile. Bumping the stamp here made an
    /// in-turn compaction look like a user profile edit to the agent's
    /// in-memory model-route overlay, which then dropped the user's
    /// `switch_model` choice on the next turn (silent revert to the DB
    /// profile's rail). Nothing lists bots by `updated_at`, so the stamp
    /// gains no meaning by moving.
    pub async fn update_bot_compaction(
        &self,
        bot_id: &str,
        summary_markdown: Option<&str>,
        compacted_up_to_message_id: Option<&str>,
    ) -> StoreResult<Option<BotCompactionState>> {
        let bot_id = bot_id.to_string();
        let summary_markdown = summary_markdown.map(str::to_string);
        let compacted_up_to_message_id = compacted_up_to_message_id.map(str::to_string);
        self.call(move |conn| {
            let changed = conn.execute(
                "UPDATE bots SET compaction_summary = ?1, compacted_up_to_message_id = ?2 WHERE id = ?3",
                params![summary_markdown, compacted_up_to_message_id, bot_id],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            get_bot_compaction_state_sync(conn, &bot_id)
        })
        .await
    }
}

fn serialize_provider_config(cfg: &Option<ProviderConfig>) -> StoreResult<String> {
    match cfg {
        Some(c) => Ok(serde_json::to_string(c)?),
        None => Ok("{}".to_string()),
    }
}

fn deserialize_provider_config(raw: &str) -> Result<Option<ProviderConfig>, serde_json::Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "null" {
        return Ok(None);
    }
    let cfg: ProviderConfig = serde_json::from_str(trimmed)?;
    if cfg == ProviderConfig::default() {
        Ok(None)
    } else {
        Ok(Some(cfg))
    }
}

fn serialize_appearance(appearance: &BotAppearance) -> StoreResult<String> {
    Ok(serde_json::to_string(appearance)?)
}

fn deserialize_appearance(raw: &str) -> Result<BotAppearance, serde_json::Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "null" {
        return Ok(BotAppearance::default());
    }
    serde_json::from_str(trimmed)
}

fn serialize_computer_config(computer: &ComputerConfig) -> StoreResult<String> {
    Ok(serde_json::to_string(computer)?)
}

fn deserialize_computer_config(raw: Option<&str>) -> Result<ComputerConfig, serde_json::Error> {
    let Some(raw) = raw else {
        return Ok(ComputerConfig::default());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "null" {
        return Ok(ComputerConfig::default());
    }
    serde_json::from_str(trimmed)
}

/// Normalize a computer config before persistence: MCP server names are
/// trimmed and empty entries dropped. Enum fields need no validation
/// beyond serde's closed variant set.
///
/// AUDIT-SEC #6 (allowlist shape): every surviving entry must match
/// `^[A-Za-z0-9_-]{1,64}$` — the same alphabet a server id needs to
/// round-trip through the exposed MCP tool name — otherwise the whole
/// config is refused with a `Validation` error instead of persisting a
/// malformed allowlist entry. Repeated ids are deduped (first
/// occurrence wins, order preserved): a duplicate entry carries no new
/// authority, so it is dropped during normalization rather than
/// failing an otherwise-valid write — including the internal ensure
/// allowlist writes, which must stay idempotent.
fn validate_computer_config(mut computer: ComputerConfig) -> StoreResult<ComputerConfig> {
    let mut seen = std::collections::HashSet::new();
    let mut servers = Vec::with_capacity(computer.mcp_servers.len());
    for server in computer.mcp_servers.iter().map(|s| s.trim().to_string()) {
        if server.is_empty() {
            continue;
        }
        let shape_ok = server.len() <= 64
            && server
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !shape_ok {
            return Err(StoreError::Validation(format!(
                "computer mcp_servers entry '{server}' must match ^[A-Za-z0-9_-]{{1,64}}$"
            )));
        }
        if seen.insert(server.clone()) {
            servers.push(server);
        }
    }
    computer.mcp_servers = servers;

    // O4: the approval wait is either indefinite (`None`) or a sane
    // finite window — a zero/tiny value would auto-deny prompts before
    // the user could read them, and an unbounded one is just `None`
    // spelled expensively.
    if let Some(secs) = computer.approval_timeout_secs {
        if !(5..=3600).contains(&secs) {
            return Err(StoreError::Validation(format!(
                "computer approval_timeout_secs {secs} must be None or within 5..=3600"
            )));
        }
    }
    Ok(computer)
}

/// Validate and normalize a bot appearance payload before persistence.
fn validate_appearance(mut appearance: BotAppearance) -> StoreResult<BotAppearance> {
    let body = appearance.body_id.trim().to_string();
    if body.is_empty() {
        appearance.body_id = String::new();
    } else if APPEARANCE_BODY_IDS.contains(&body.as_str()) {
        appearance.body_id = body;
    } else {
        return Err(StoreError::Validation(format!(
            "unknown appearance body_id '{body}'"
        )));
    }

    if let Some(hue) = appearance.hue {
        if !APPEARANCE_HUE_PRESETS.contains(&hue) {
            return Err(StoreError::Validation(format!(
                "appearance hue {hue} is not in the preset whitelist"
            )));
        }
    }

    if let Some(color) = appearance.custom_color.as_mut() {
        let normalized = color.trim().to_ascii_lowercase();
        if normalized.is_empty() {
            appearance.custom_color = None;
        } else {
            let hex_ok = normalized.len() == 7
                && normalized.starts_with('#')
                && normalized[1..].chars().all(|c| c.is_ascii_hexdigit());
            if !hex_ok {
                return Err(StoreError::Validation(format!(
                    "appearance custom_color must be lowercase #rrggbb, got '{color}'"
                )));
            }
            *color = normalized;
        }
    }

    if let Some(mood) = appearance.mood.as_mut() {
        let normalized = mood.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "" => appearance.mood = None,
            "neutral" | "happy" => *mood = normalized,
            other => {
                return Err(StoreError::Validation(format!(
                    "appearance mood must be 'neutral' or 'happy', got '{other}'"
                )));
            }
        }
    }

    if let Some(url) = appearance.image_data_url.as_mut() {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            appearance.image_data_url = None;
        } else {
            if trimmed.len() > APPEARANCE_IMAGE_MAX_CHARS {
                return Err(StoreError::Validation(format!(
                    "appearance image_data_url exceeds {APPEARANCE_IMAGE_MAX_CHARS} characters"
                )));
            }
            let ok_mime = trimmed.starts_with("data:image/png;base64,")
                || trimmed.starts_with("data:image/jpeg;base64,")
                || trimmed.starts_with("data:image/jpg;base64,")
                || trimmed.starts_with("data:image/webp;base64,")
                || trimmed.starts_with("data:image/gif;base64,");
            if !ok_mime {
                return Err(StoreError::Validation(
                    "appearance image_data_url must be a raster data URL (png/jpeg/webp/gif)"
                        .into(),
                ));
            }
            *url = trimmed.to_string();
        }
    }

    Ok(appearance)
}

fn create_bot_sync(conn: &mut Connection, req: CreateBotRequest) -> StoreResult<BotProfile> {
    let tx = conn.transaction()?;
    let id = format!("bot_{}", Uuid::new_v4().simple());
    let now = Utc::now().to_rfc3339();
    let role = req.role.unwrap_or(BotRole::Worker);
    let is_primary = req.is_primary.unwrap_or(role == BotRole::Primary);
    let enabled_plugins = req.enabled_plugins.unwrap_or_default();
    let max_delegation_depth = req.max_delegation_depth.unwrap_or(3);

    if is_primary {
        tx.execute("UPDATE bots SET is_primary = 0 WHERE is_primary = 1", [])?;
    }

    let role_str = enum_to_str(&role)?;
    let provider_str = enum_to_str(&req.provider)?;
    let plugins_json = serde_json::to_string(&enabled_plugins)?;
    let provider_config_json = serialize_provider_config(&req.provider_config)?;
    let appearance = validate_appearance(req.appearance.unwrap_or_default())?;
    let appearance_json = serialize_appearance(&appearance)?;
    let computer = validate_computer_config(req.computer.unwrap_or_default())?;
    let computer_json = serialize_computer_config(&computer)?;

    tx.execute(
        r#"
        INSERT INTO bots (
            id, name, role, provider, model, base_url, provider_config_json, system_prompt,
            is_primary, enabled_plugins_json, max_delegation_depth, appearance_json,
            created_at, updated_at, computer_json
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
        "#,
        params![
            id,
            req.name,
            role_str,
            provider_str,
            req.model,
            req.base_url,
            provider_config_json,
            req.system_prompt,
            if is_primary { 1 } else { 0 },
            plugins_json,
            max_delegation_depth as i64,
            appearance_json,
            now,
            now,
            computer_json
        ],
    )?;
    tx.commit()?;

    get_bot_sync(conn, &id)?
        .ok_or_else(|| StoreError::NotFound(format!("bot {id} missing after insert")))
}

fn row_to_bot(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotProfile> {
    let role_str: String = row.get(2)?;
    let provider_str: String = row.get(3)?;
    let provider_config_json: String = row.get(6)?;
    let is_primary_int: i64 = row.get(8)?;
    let plugins_json: String = row.get(9)?;
    let max_depth: i64 = row.get(10)?;
    let appearance_json: String = row.get(11)?;
    let computer_json: Option<String> = row.get(14)?;

    let role: BotRole =
        serde_json::from_value(serde_json::Value::String(role_str)).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?;
    let provider: ProviderKind = serde_json::from_value(serde_json::Value::String(provider_str))
        .map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?;
    let provider_config = deserialize_provider_config(&provider_config_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let enabled_plugins: Vec<String> = serde_json::from_str(&plugins_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(9, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let appearance = deserialize_appearance(&appearance_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(11, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let computer = deserialize_computer_config(computer_json.as_deref()).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(14, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(BotProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        role,
        provider,
        model: row.get(4)?,
        base_url: row.get(5)?,
        provider_config,
        system_prompt: row.get(7)?,
        is_primary: is_primary_int != 0,
        enabled_plugins,
        max_delegation_depth: max_depth.max(0) as u32,
        appearance,
        computer,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

const BOT_SELECT_COLUMNS: &str = r#"
    id, name, role, provider, model, base_url, provider_config_json, system_prompt,
    is_primary, enabled_plugins_json, max_delegation_depth, appearance_json,
    created_at, updated_at, computer_json
"#;

fn get_bot_sync(conn: &mut Connection, id: &str) -> StoreResult<Option<BotProfile>> {
    conn.query_row(
        &format!("SELECT {BOT_SELECT_COLUMNS} FROM bots WHERE id = ?1 AND deleted_at IS NULL"),
        params![id],
        row_to_bot,
    )
    .optional()
    .map_err(StoreError::from)
}

fn get_primary_bot_sync(conn: &mut Connection) -> StoreResult<Option<BotProfile>> {
    conn.query_row(
        &format!(
            "SELECT {BOT_SELECT_COLUMNS} FROM bots WHERE is_primary = 1 AND deleted_at IS NULL
             ORDER BY created_at ASC LIMIT 1"
        ),
        [],
        row_to_bot,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_bots_sync(conn: &mut Connection) -> StoreResult<Vec<BotProfile>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {BOT_SELECT_COLUMNS} FROM bots WHERE deleted_at IS NULL
         ORDER BY is_primary DESC, created_at ASC"
    ))?;
    let rows = stmt.query_map([], row_to_bot)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn update_bot_sync(
    conn: &mut Connection,
    id: &str,
    req: UpdateBotRequest,
) -> StoreResult<Option<BotProfile>> {
    let Some(mut bot) = get_bot_sync(conn, id)? else {
        return Ok(None);
    };

    let provider_changed = req.provider.is_some_and(|p| p != bot.provider);
    if provider_changed {
        if req.base_url.is_none() {
            bot.base_url = None;
        }
        if req.provider_config.is_none() {
            bot.provider_config = None;
        }
    }

    if let Some(name) = req.name {
        bot.name = name;
    }
    if let Some(role) = req.role {
        bot.role = role;
    }
    if let Some(provider) = req.provider {
        bot.provider = provider;
    }
    if let Some(model) = req.model {
        bot.model = model;
    }
    if let Some(base_url) = req.base_url {
        let trimmed = base_url.trim();
        bot.base_url = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(provider_config) = req.provider_config {
        bot.provider_config = if provider_config == ProviderConfig::default() {
            None
        } else {
            Some(provider_config)
        };
    }
    if let Some(system_prompt) = req.system_prompt {
        bot.system_prompt = system_prompt;
    }
    if let Some(is_primary) = req.is_primary {
        bot.is_primary = is_primary;
    }
    if let Some(enabled_plugins) = req.enabled_plugins {
        bot.enabled_plugins = enabled_plugins;
    }
    if let Some(max_depth) = req.max_delegation_depth {
        bot.max_delegation_depth = max_depth;
    }
    if let Some(appearance) = req.appearance {
        bot.appearance = validate_appearance(appearance)?;
    }
    if let Some(computer) = req.computer {
        bot.computer = validate_computer_config(computer)?;
    }
    bot.updated_at = Utc::now().to_rfc3339();

    let role_str = enum_to_str(&bot.role)?;
    let provider_str = enum_to_str(&bot.provider)?;
    let plugins_json = serde_json::to_string(&bot.enabled_plugins)?;
    let provider_config_json = serialize_provider_config(&bot.provider_config)?;
    let appearance_json = serialize_appearance(&bot.appearance)?;
    let computer_json = serialize_computer_config(&bot.computer)?;

    let tx = conn.transaction()?;
    if bot.is_primary {
        tx.execute(
            "UPDATE bots SET is_primary = 0 WHERE is_primary = 1 AND id != ?1",
            params![id],
        )?;
    }
    tx.execute(
        r#"
        UPDATE bots SET
            name = ?1,
            role = ?2,
            provider = ?3,
            model = ?4,
            base_url = ?5,
            provider_config_json = ?6,
            system_prompt = ?7,
            is_primary = ?8,
            enabled_plugins_json = ?9,
            max_delegation_depth = ?10,
            appearance_json = ?11,
            updated_at = ?12,
            computer_json = ?13
        WHERE id = ?14
        "#,
        params![
            bot.name,
            role_str,
            provider_str,
            bot.model,
            bot.base_url,
            provider_config_json,
            bot.system_prompt,
            if bot.is_primary { 1 } else { 0 },
            plugins_json,
            bot.max_delegation_depth as i64,
            appearance_json,
            bot.updated_at,
            computer_json,
            id
        ],
    )?;
    tx.commit()?;

    get_bot_sync(conn, id)
}

fn get_bot_compaction_state_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Option<BotCompactionState>> {
    conn.query_row(
        "SELECT id, compaction_summary, compacted_up_to_message_id FROM bots WHERE id = ?1 AND deleted_at IS NULL",
        params![bot_id],
        |row| {
            Ok(BotCompactionState {
                bot_id: row.get(0)?,
                summary_markdown: row.get(1)?,
                compacted_up_to_message_id: row.get(2)?,
            })
        },
    )
    .optional()
    .map_err(StoreError::from)
}

/// Loads a bot row regardless of soft-delete state, with its deleted_at.
/// row_to_bot reads the BOT_SELECT_COLUMNS prefix (indices 0..=14); the
/// deleted_at value rides along at index 15.
fn get_bot_including_deleted_sync(
    conn: &Connection,
    bot_id: &str,
) -> StoreResult<Option<(BotProfile, Option<String>)>> {
    conn.query_row(
        &format!("SELECT {BOT_SELECT_COLUMNS}, deleted_at FROM bots WHERE id = ?1"),
        params![bot_id],
        |row| {
            let bot = row_to_bot(row)?;
            let deleted_at: Option<String> = row.get(15)?;
            Ok((bot, deleted_at))
        },
    )
    .optional()
    .map_err(StoreError::from)
}

fn archive_bot_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<u32> {
    let Some((bot, deleted_at)) = get_bot_including_deleted_sync(conn, bot_id)? else {
        return Err(StoreError::NotFound(format!("bot {bot_id} not found")));
    };
    if bot.is_primary || bot.role == BotRole::Primary {
        return Err(StoreError::CannotDeletePrimary(bot_id.to_string()));
    }
    if deleted_at.is_some() {
        return Err(StoreError::NotFound(format!("bot {bot_id} not found")));
    }
    let now = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE bots SET deleted_at = ?1 WHERE id = ?2",
        params![now, bot_id],
    )?;
    let archived = tx.execute(
        "UPDATE messages SET archived_at = ?1 WHERE bot_id = ?2 AND archived_at IS NULL",
        params![now, bot_id],
    )?;
    tx.commit()?;
    Ok(u32::try_from(archived).unwrap_or(u32::MAX))
}

fn hard_delete_bot_sync(conn: &mut Connection, bot_id: &str) -> StoreResult<u32> {
    let Some((bot, _deleted_at)) = get_bot_including_deleted_sync(conn, bot_id)? else {
        return Err(StoreError::NotFound(format!("bot {bot_id} not found")));
    };
    if bot.is_primary || bot.role == BotRole::Primary {
        return Err(StoreError::CannotDeletePrimary(bot_id.to_string()));
    }
    let tx = conn.transaction()?;
    let archived_messages: i64 = tx.query_row(
        "SELECT COUNT(*) FROM messages WHERE bot_id = ?1 AND archived_at IS NOT NULL",
        params![bot_id],
        |row| row.get(0),
    )?;
    tx.execute("DELETE FROM messages WHERE bot_id = ?1", params![bot_id])?;
    tx.execute("DELETE FROM memories WHERE bot_id = ?1", params![bot_id])?;
    tx.execute("DELETE FROM bots WHERE id = ?1", params![bot_id])?;
    tx.commit()?;
    Ok(u32::try_from(archived_messages).unwrap_or(u32::MAX))
}

fn list_archived_bots_sync(conn: &mut Connection) -> StoreResult<Vec<ArchivedBotSummary>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT b.id, b.name, b.deleted_at,
               (SELECT COUNT(*) FROM messages m
                WHERE m.bot_id = b.id AND m.archived_at IS NOT NULL)
        FROM bots b
        WHERE b.deleted_at IS NOT NULL
        ORDER BY b.deleted_at DESC
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        let archived_raw: i64 = row.get(3)?;
        Ok(ArchivedBotSummary {
            id: row.get(0)?,
            name: row.get(1)?,
            deleted_at: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            archived_messages: u32::try_from(archived_raw).unwrap_or(u32::MAX),
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{
        BrowserProfileKind, CaptchaPolicy, ComputerMode, ComputerPermissionLevel, VmPlacement,
    };

    fn custom_computer() -> ComputerConfig {
        ComputerConfig {
            mode: ComputerMode::Browser,
            permission_level: ComputerPermissionLevel::Automatic,
            browser_profile: BrowserProfileKind::Real,
            captcha_policy: CaptchaPolicy::Handback,
            vm_placement: VmPlacement::Vps,
            mcp_servers: vec!["playwright".into(), "vision".into()],
            visual_input: true,
            approval_timeout_secs: Some(120),
            decision: None,
            flight: None,
        }
    }

    fn create_req(computer: Option<ComputerConfig>) -> CreateBotRequest {
        CreateBotRequest {
            name: "Computer Bot".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-model".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "hi".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(1),
            appearance: None,
            computer,
        }
    }

    #[test]
    fn computer_config_defaults_and_round_trips() {
        assert_eq!(
            ComputerConfig::default(),
            ComputerConfig {
                mode: ComputerMode::Computer,
                permission_level: ComputerPermissionLevel::Open,
                browser_profile: BrowserProfileKind::Isolated,
                captcha_policy: CaptchaPolicy::Try,
                vm_placement: VmPlacement::Local,
                mcp_servers: Vec::new(),
                visual_input: false,
                approval_timeout_secs: None,
                decision: None,
                flight: None,
            }
        );

        let custom = custom_computer();
        let json = serialize_computer_config(&custom).unwrap();
        assert_eq!(
            json,
            r#"{"mode":"browser","permission_level":"automatic","browser_profile":"real","captcha_policy":"handback","vm_placement":"vps","mcp_servers":["playwright","vision"],"visual_input":true,"approval_timeout_secs":120}"#
        );
        assert_eq!(
            deserialize_computer_config(Some(&json)).unwrap(),
            custom,
            "config must round-trip through its stored JSON"
        );

        for raw in [None, Some(""), Some("{}"), Some("null"), Some("  {}  ")] {
            assert_eq!(
                deserialize_computer_config(raw).unwrap(),
                ComputerConfig::default(),
                "missing/empty JSON {raw:?} must read as defaults"
            );
        }

        let partial: ComputerConfig =
            serde_json::from_str(r#"{"mode":"vm","mcp_servers":["playwright"]}"#).unwrap();
        assert_eq!(partial.mode, ComputerMode::Vm);
        assert_eq!(partial.permission_level, ComputerPermissionLevel::Open);
        assert_eq!(partial.mcp_servers, vec!["playwright".to_string()]);

        // A stored explicit Off always wins over the Computer default:
        // the default only fills missing/keyless configs, it never
        // silently rewrites a user's explicit choice. The legacy `siki`
        // level still decodes — folded onto `AskAll`, the branch it shared
        // with `sor` before the three modes existed.
        let stored_off: ComputerConfig = serde_json::from_str(
            r#"{"mode":"off","permission_level":"siki","browser_profile":"isolated","captcha_policy":"try","vm_placement":"local","mcp_servers":[],"visual_input":false}"#,
        )
        .unwrap();
        assert_eq!(stored_off.mode, ComputerMode::Off);
        assert_eq!(
            stored_off.permission_level,
            ComputerPermissionLevel::AskAll
        );
        assert_eq!(
            deserialize_computer_config(Some(&serde_json::to_string(&stored_off).unwrap()))
                .unwrap(),
            stored_off
        );
    }

    #[tokio::test]
    async fn bot_computer_config_round_trips_and_old_rows_default() {
        let db = Db::open_in_memory().unwrap();

        let created = db
            .create_bot(create_req(Some(custom_computer())))
            .await
            .unwrap();
        assert_eq!(created.computer, custom_computer());
        assert_eq!(
            db.get_bot(&created.id).await.unwrap().unwrap().computer,
            custom_computer()
        );

        let defaulted = db.create_bot(create_req(None)).await.unwrap();
        assert_eq!(defaulted.computer, ComputerConfig::default());

        // Explicitly stored Off stays Off after the default flip to
        // Computer: only a missing config takes the new default.
        let off_bot = db
            .create_bot(create_req(Some(ComputerConfig {
                mode: ComputerMode::Off,
                permission_level: ComputerPermissionLevel::AskAll,
                ..Default::default()
            })))
            .await
            .unwrap();
        assert_eq!(off_bot.computer.mode, ComputerMode::Off);
        assert_eq!(
            off_bot.computer.permission_level,
            ComputerPermissionLevel::AskAll
        );
        assert_eq!(
            db.get_bot(&off_bot.id).await.unwrap().unwrap().computer,
            off_bot.computer
        );

        let updated = db
            .update_bot(
                &defaulted.id,
                UpdateBotRequest {
                    computer: Some(ComputerConfig {
                        mode: ComputerMode::Computer,
                        permission_level: ComputerPermissionLevel::AskAll,
                        captcha_policy: CaptchaPolicy::Never,
                        vm_placement: VmPlacement::Cloud,
                        mcp_servers: vec!["  padded  ".into(), " ".into()],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.computer.mode, ComputerMode::Computer);
        assert_eq!(
            updated.computer.permission_level,
            ComputerPermissionLevel::AskAll
        );
        assert_eq!(updated.computer.captcha_policy, CaptchaPolicy::Never);
        assert_eq!(updated.computer.vm_placement, VmPlacement::Cloud);
        assert_eq!(updated.computer.mcp_servers, vec!["padded".to_string()]);

        // A row written before v18 (default `{}` JSON) reads as defaults,
        // and an update that leaves `computer` unset keeps it.
        db.with_conn_sync(|conn| {
            conn.execute(
                "UPDATE bots SET computer_json = '{}' WHERE id = ?1",
                params![defaulted.id],
            )?;
            Ok(())
        })
        .unwrap();
        let legacy = db.get_bot(&defaulted.id).await.unwrap().unwrap();
        assert_eq!(legacy.computer, ComputerConfig::default());
        let untouched = db
            .update_bot(
                &defaulted.id,
                UpdateBotRequest {
                    name: Some("Renamed".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(untouched.computer, ComputerConfig::default());
    }

    #[test]
    fn computer_mcp_server_ids_shape_checked_and_deduped() {
        // AUDIT-SEC #6: malformed allowlist entries are refused whole.
        for bad in ["bad id", "bad/id", "bad.id", "ünïcode", "a__b c"] {
            let config = ComputerConfig {
                mcp_servers: vec![bad.to_string()],
                ..Default::default()
            };
            let err = validate_computer_config(config).expect_err("malformed id must be rejected");
            assert!(
                matches!(err, StoreError::Validation(_)),
                "shape refusal is a Validation error: {err:?}"
            );
        }
        let long = "x".repeat(65);
        let config = ComputerConfig {
            mcp_servers: vec![long],
            ..Default::default()
        };
        assert!(
            validate_computer_config(config).is_err(),
            "65-char id exceeds the 1..=64 shape and must be rejected"
        );

        // Dedupe (first wins, order preserved) on top of the existing
        // trim / drop-empty normalization.
        let config = ComputerConfig {
            mcp_servers: vec![
                " alpha ".into(),
                "".into(),
                "alpha".into(),
                "beta-1".into(),
                " beta-1 ".into(),
            ],
            ..Default::default()
        };
        let normalized = validate_computer_config(config).unwrap();
        assert_eq!(
            normalized.mcp_servers,
            vec!["alpha".to_string(), "beta-1".to_string()]
        );
    }

    #[test]
    fn computer_approval_timeout_secs_range_checked() {
        // O4: indefinite (`None`) or a finite window — both bounds of
        // the accepted range are inclusive.
        for ok in [None, Some(5), Some(30), Some(3600)] {
            let config = ComputerConfig {
                approval_timeout_secs: ok,
                ..Default::default()
            };
            assert_eq!(
                validate_computer_config(config)
                    .unwrap()
                    .approval_timeout_secs,
                ok,
                "{ok:?} must be accepted unchanged"
            );
        }
        // Zero/tiny values would auto-deny before the prompt could be
        // read; anything past an hour is refused whole, like the
        // malformed allowlist entries above.
        for bad in [Some(0), Some(4), Some(3601), Some(u64::MAX)] {
            let config = ComputerConfig {
                approval_timeout_secs: bad,
                ..Default::default()
            };
            let err = validate_computer_config(config)
                .expect_err("out-of-range timeout must be rejected");
            assert!(
                matches!(err, StoreError::Validation(_)),
                "range refusal is a Validation error: {err:?}"
            );
        }
    }

    #[tokio::test]
    async fn compaction_state_writes_leave_the_profile_stamp_alone() {
        // Compaction is chat bookkeeping, not a bot profile edit: it must
        // never move `updated_at`, because the agent treats a newer stamp
        // as "the user rewrote the bot" and drops the in-memory model route.
        let db = Db::open_in_memory().unwrap();
        let bot = db.create_bot(create_req(None)).await.unwrap();
        let stamp = || {
            let db = db.clone();
            let id = bot.id.clone();
            async move { db.get_bot(&id).await.unwrap().unwrap().updated_at }
        };

        let before = stamp().await;
        db.update_bot_compaction(&bot.id, Some("ozet"), None)
            .await
            .unwrap()
            .expect("bot exists");
        assert_eq!(
            stamp().await,
            before,
            "compaction must not bump the profile stamp"
        );

        // A reset (clear flow) is the same write path: still no bump.
        db.update_bot_compaction(&bot.id, None, None)
            .await
            .unwrap()
            .expect("bot exists");
        assert_eq!(stamp().await, before, "a compaction reset must not bump it");

        // A real profile edit still moves the stamp; the fix narrowed the
        // write, it did not freeze the column.
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        db.update_bot(
            &bot.id,
            UpdateBotRequest {
                name: Some("Renamed".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .expect("bot exists");
        assert_ne!(
            stamp().await,
            before,
            "a profile edit must still move the stamp"
        );
    }
}
