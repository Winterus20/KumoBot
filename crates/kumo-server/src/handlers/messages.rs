use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use futures_util::StreamExt;
use kumo_proto::{AttachmentDto, MessageDto, SendMessageRequest, SendMessageResponse};
use kumo_store::NewAttachment;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;

use super::ApiError;
use crate::AppState;

/// Optional paging for the bot messages endpoint: a limit opts into the paged
/// form (latest page, or the page ending before the before message id); without
/// it the historical full list is returned.
#[derive(Debug, Default, Deserialize)]
pub struct ListMessagesQuery {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub before: Option<String>,
}

/// In-chat full-text search: the FTS5 terms plus an optional result cap.
/// `limit` defaults to 20 and is clamped to 1..=50; a blank query is a 400,
/// because an empty search box is a UI state, not a search.
#[derive(Debug, Default, Deserialize)]
pub struct SearchMessagesQuery {
    #[serde(default)]
    pub q: String,
    /// Signed so a client-sent negative value clamps instead of failing
    /// serde with a plain-text 400.
    #[serde(default)]
    pub limit: Option<i64>,
}

/// Decodes the percent-encoded `x-upload-filename` header value.
fn decode_percent(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reduces a client-supplied file name to one safe path component: no
/// directory traversal, no Windows-reserved stems, no trailing dots/spaces.
fn sanitize_upload_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let mut cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        return "file".into();
    }
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: [&str; 13] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9",
    ];
    let mut cleaned = if RESERVED.contains(&stem.as_str()) {
        match cleaned.rfind('.') {
            Some(pos) if pos > 0 => format!("{}_.{}", &cleaned[..pos], &cleaned[pos + 1..]),
            _ => format!("{cleaned}_"),
        }
    } else {
        cleaned
    };
    if cleaned.len() > 180 {
        let mut end = 180;
        while !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        cleaned.truncate(end);
    }
    cleaned
}

fn new_upload_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("att_{nanos:x}{:x}{n:x}", std::process::id())
}

/// Best-effort removal of uploaded files (and their per-upload directory).
pub(crate) async fn remove_attachment_files(state: &AppState, rel_paths: &[String]) {
    let root = state.agent_loop.workspace_root().to_path_buf();
    for rel in rel_paths {
        let path = root.join(rel);
        let _ = tokio::fs::remove_file(&path).await;
        if let Some(parent) = path.parent() {
            let _ = tokio::fs::remove_dir(parent).await;
        }
    }
}

/// Sweeps uploads that were never bound to a message (drafts abandoned
/// before sending). Called once at daemon startup; returns how many rows
/// were removed. Bound attachments are never touched here.
pub async fn cleanup_unbound_uploads(state: &AppState) -> usize {
    let Ok(unbound) = state.db.list_unbound_attachments().await else {
        return 0;
    };
    let mut removed = 0;
    for att in &unbound {
        if let Ok(Some(_)) = state.db.delete_attachment(&att.id).await {
            remove_attachment_files(state, std::slice::from_ref(&att.rel_path)).await;
            removed += 1;
        }
    }
    removed
}

/// Streams one uploaded file to `artifacts/uploads/<id>/<filename>` under
/// the workspace root and registers it as an unbound attachment. The file
/// name rides in the percent-encoded `x-upload-filename` header; there is
/// intentionally no size limit — the body streams straight to disk.
pub async fn upload_attachment(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<AttachmentDto>, ApiError> {
    let raw_name = headers
        .get("x-upload-filename")
        .and_then(|v| v.to_str().ok())
        .map(decode_percent)
        .unwrap_or_default();
    let filename = sanitize_upload_filename(&raw_name);
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let upload_id = new_upload_id();
    let rel_dir = format!("artifacts/uploads/{upload_id}");
    let abs_dir = state.agent_loop.workspace_root().join(&rel_dir);
    let server_err = |msg: String| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, msg);
    if let Err(err) = tokio::fs::create_dir_all(&abs_dir).await {
        return Err(server_err(format!("upload directory failed: {err}")));
    }
    let abs_path = abs_dir.join(&filename);
    let mut file = match tokio::fs::File::create(&abs_path).await {
        Ok(file) => file,
        Err(err) => {
            let _ = tokio::fs::remove_dir(&abs_dir).await;
            let message = format!("upload file failed: {err}");
            return Err(server_err(message));
        }
    };

    let mut stream = body.into_data_stream();
    let mut size_bytes: u64 = 0;
    let mut failure: Option<String> = None;
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(data) => {
                size_bytes += data.len() as u64;
                if let Err(err) = file.write_all(&data).await {
                    failure = Some(format!("upload write failed: {err}"));
                    break;
                }
            }
            Err(err) => {
                failure = Some(format!("upload stream failed: {err}"));
                break;
            }
        }
    }
    if failure.is_none() {
        if let Err(err) = file.flush().await {
            failure = Some(format!("upload flush failed: {err}"));
        }
    }
    drop(file);
    if let Some(message) = failure {
        let _ = tokio::fs::remove_file(&abs_path).await;
        let _ = tokio::fs::remove_dir(&abs_dir).await;
        return Err(server_err(message));
    }

    let rel_path = format!("{rel_dir}/{filename}");
    match state
        .db
        .create_attachment(NewAttachment {
            id: Some(upload_id),
            filename,
            rel_path,
            content_type,
            size_bytes,
        })
        .await
    {
        Ok(dto) => Ok(Json(dto)),
        Err(err) => {
            let _ = tokio::fs::remove_file(&abs_path).await;
            let _ = tokio::fs::remove_dir(&abs_dir).await;
            Err(err.into())
        }
    }
}

pub async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ListMessagesQuery>,
) -> Result<Json<Vec<MessageDto>>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    // Paged form (?limit=100&before=<id>) is opt-in: without a limit parameter the
    // historical full-list response is preserved for existing clients.
    if let Some(limit) = query.limit {
        let limit = limit.clamp(1, 500);
        let before = query.before.filter(|value| !value.trim().is_empty());
        return Ok(Json(
            state.db.list_messages_paged(&id, before, limit).await?,
        ));
    }
    Ok(Json(state.db.list_messages(&id).await?))
}

/// FTS5 search over the bot's active chat, newest-relevance first. The bot
/// check keeps an unknown id a 404 instead of an empty result set; archived
/// messages stay in the vault and never come back here (the row the user
/// searched for must exist in the timeline the focus view opens).
pub async fn search_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<SearchMessagesQuery>,
) -> Result<Json<Vec<MessageDto>>, ApiError> {
    if state.bot_manager.get_bot(&id).await?.is_none() {
        return Err(ApiError::not_found(format!("bot '{id}' not found")));
    }
    let terms = query.q.trim();
    if terms.is_empty() {
        return Err(ApiError::bad_request("search query cannot be empty"));
    }
    // Every term becomes a quoted FTS expression and the store tries the AND
    // form before the OR fallback, so an unbounded query is unbounded work:
    // 256 characters is far past any real search and still cheap.
    if terms.chars().count() > 256 {
        return Err(ApiError::bad_request("search query is too long"));
    }
    // The cap is a UI hit-list bound; the store clamps to 500 on its own.
    let limit = query.limit.unwrap_or(20).clamp(1, 50) as usize;
    Ok(Json(state.db.search_messages(&id, terms, limit).await?))
}

pub async fn send_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SendMessageRequest>,
) -> Result<Json<SendMessageResponse>, ApiError> {
    if req.content.trim().is_empty() && req.attachment_ids.is_empty() {
        return Err(ApiError::bad_request(
            "message content cannot be empty without attachments",
        ));
    }
    if !req.attachment_ids.is_empty() {
        let found = state.db.get_attachments(&req.attachment_ids).await?;
        let all_unbound =
            found.len() == req.attachment_ids.len() && found.iter().all(|a| a.message_id.is_none());
        if !all_unbound {
            return Err(ApiError::bad_request(
                "attachment ids must reference existing unbound uploads",
            ));
        }
    }
    let ack = if req.attachment_ids.is_empty() {
        state.agent_loop.start_turn(&id, &req.content).await?
    } else {
        state
            .agent_loop
            .start_turn_with_attachments(&id, &req.content, &req.attachment_ids)
            .await?
    };
    Ok(Json(ack))
}
