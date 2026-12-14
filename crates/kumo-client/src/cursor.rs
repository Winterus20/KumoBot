//! Persistent event-cursor storage, the native counterpart of storage.ts
//! `loadEventCursor` / `saveEventCursor` / `clearEventCursor`.
//!
//! The cursor is keyed by normalized base URL (empty base URL uses the
//! "same-origin" key, exactly like the web client), so switching between
//! the local daemon and a tunnel does not mix resume positions. The file
//! location is configurable: callers pass the directory to
//! [`FileCursorStore::new`]. On wasm32-unknown-unknown the directory
//! argument is ignored and the cursor lives in browser localStorage
//! instead (same keying, see the wasm CursorStore impl); the public API
//! is identical. Writes are atomic (temp file + rename) and,
//! like the web client, storage failures are logged and swallowed rather
//! than failing the stream.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::config::normalize_base_url;

/// Storage backend for the `event_id` resume cursor.
pub trait CursorStore: Send + Sync {
    /// Stored cursor for `base_url`, or 0 when none/corrupt.
    fn load(&self, base_url: &str) -> i64;
    /// Persists `event_id` (clamped to >= 0) for `base_url`.
    fn save(&self, base_url: &str, event_id: i64);
    /// Forgets the stored cursor for `base_url`.
    fn clear(&self, base_url: &str);
}

/// The storage key for a base URL, mirroring storage.ts:
/// normalized base URL, or "same-origin" when empty.
pub fn cursor_key(base_url: &str) -> String {
    let normalized = normalize_base_url(base_url);
    if normalized.is_empty() {
        "same-origin".to_string()
    } else {
        normalized
    }
}

/// In-memory store: useful for tests and for embedders that persist the
/// cursor themselves via [`crate::KumoWsClient::cursor`].
#[derive(Debug, Default)]
pub struct InMemoryCursorStore {
    cursors: Mutex<HashMap<String, i64>>,
}

impl InMemoryCursorStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CursorStore for InMemoryCursorStore {
    fn load(&self, base_url: &str) -> i64 {
        self.cursors
            .lock()
            .ok()
            .and_then(|map| map.get(&cursor_key(base_url)).copied())
            .unwrap_or(0)
    }

    fn save(&self, base_url: &str, event_id: i64) {
        if let Ok(mut map) = self.cursors.lock() {
            map.insert(cursor_key(base_url), event_id.max(0));
        }
    }

    fn clear(&self, base_url: &str) {
        if let Ok(mut map) = self.cursors.lock() {
            map.remove(&cursor_key(base_url));
        }
    }
}

/// Parses a stored cursor the way storage.ts does: finite numbers are
/// floored and clamped to >= 0, anything else reads as 0.
pub fn parse_cursor_text(text: &str) -> i64 {
    let trimmed = text.trim();
    if let Ok(value) = trimmed.parse::<i64>() {
        return value.max(0);
    }
    if let Ok(value) = trimmed.parse::<f64>() {
        if value.is_finite() && value > 0.0 {
            return value.floor() as i64;
        }
    }
    0
}

/// File-backed store: one small text file per base URL inside a
/// caller-chosen directory, written atomically via a temp sibling + rename.
#[derive(Debug, Clone)]
pub struct FileCursorStore {
    dir: PathBuf,
}

impl FileCursorStore {
    /// Creates a store persisting cursor files under `dir` (created on
    /// first save). The path is fully caller-configurable. On wasm32 the
    /// path is ignored and cursors are stored in localStorage instead.
    pub fn new(dir: impl AsRef<Path>) -> Self {
        Self {
            dir: dir.as_ref().to_path_buf(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn file_for(&self, base_url: &str) -> PathBuf {
        self.dir.join(cursor_file_name(&cursor_key(base_url)))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl CursorStore for FileCursorStore {
    fn load(&self, base_url: &str) -> i64 {
        match std::fs::read_to_string(self.file_for(base_url)) {
            Ok(text) => parse_cursor_text(&text),
            Err(_) => 0,
        }
    }

    fn save(&self, base_url: &str, event_id: i64) {
        let value = event_id.max(0);
        if let Err(err) = self.write_atomic(&self.file_for(base_url), &value.to_string()) {
            tracing::warn!(error = %err, base_url, "failed to persist event cursor");
        }
    }

    fn clear(&self, base_url: &str) {
        let path = self.file_for(base_url);
        if path.exists() {
            if let Err(err) = std::fs::remove_file(&path) {
                tracing::warn!(error = %err, base_url, "failed to clear event cursor");
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl FileCursorStore {
    fn write_atomic(&self, target: &Path, contents: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = target.with_extension(format!("tmp-{}", std::process::id()));
        std::fs::write(&tmp, contents)?;
        match std::fs::rename(&tmp, target) {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = std::fs::remove_file(&tmp);
                Err(err)
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// Stable file name for a cursor key: sanitized base URL plus a short FNV-1a
/// hash so distinct URLs never collide after sanitization.
fn cursor_file_name(key: &str) -> String {
    let mut slug = String::with_capacity(key.len().min(48));
    for ch in key.chars() {
        if slug.len() >= 48 {
            break;
        }
        let safe = ch.is_ascii_alphanumeric() || ch == '-' || ch == '.' || ch == '_';
        slug.push(if safe { ch } else { '-' });
    }
    format!("event-cursor-{slug}-{:08x}.txt", fnv1a(key))
}

#[cfg(not(target_arch = "wasm32"))]
fn fnv1a(text: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// wasm32 cursor storage: browser localStorage, keyed exactly like the
/// native file store (normalized base URL, or "same-origin" when empty;
/// see cursor_key). The dir passed to FileCursorStore::new is ignored on
/// this target. Storage failures are logged and swallowed, mirroring the
/// file-backed behavior (a failing store must never stall the stream).
#[cfg(target_arch = "wasm32")]
impl CursorStore for FileCursorStore {
    fn load(&self, base_url: &str) -> i64 {
        match local_storage() {
            Some(storage) => storage
                .get_item(&cursor_storage_key(base_url))
                .ok()
                .flatten()
                .map(|text| parse_cursor_text(&text))
                .unwrap_or(0),
            None => 0,
        }
    }

    fn save(&self, base_url: &str, event_id: i64) {
        let value = event_id.max(0);
        if let Some(storage) = local_storage() {
            if let Err(err) = storage.set_item(&cursor_storage_key(base_url), &value.to_string()) {
                tracing::warn!(error = ?err, base_url, "failed to persist event cursor");
            }
        }
    }

    fn clear(&self, base_url: &str) {
        if let Some(storage) = local_storage() {
            if let Err(err) = storage.remove_item(&cursor_storage_key(base_url)) {
                tracing::warn!(error = ?err, base_url, "failed to clear event cursor");
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn cursor_storage_key(base_url: &str) -> String {
    format!("kumo-client:event-cursor:{}", cursor_key(base_url))
}

#[cfg(target_arch = "wasm32")]
fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("kumo-client-cursor-{tag}-{nanos}"))
    }

    #[test]
    fn parse_cursor_text_mirrors_storage_floor_and_clamp() {
        assert_eq!(parse_cursor_text("42"), 42);
        assert_eq!(parse_cursor_text(" 42 \n"), 42);
        assert_eq!(parse_cursor_text("42.7"), 42);
        assert_eq!(parse_cursor_text("-3"), 0);
        assert_eq!(parse_cursor_text("abc"), 0);
        assert_eq!(parse_cursor_text(""), 0);
        assert_eq!(parse_cursor_text("NaN"), 0);
    }

    #[test]
    fn cursor_key_uses_same_origin_for_empty_base() {
        assert_eq!(cursor_key(""), "same-origin");
        assert_eq!(cursor_key("  "), "same-origin");
        assert_eq!(
            cursor_key("http://127.0.0.1:8787/"),
            "http://127.0.0.1:8787"
        );
    }

    #[test]
    fn in_memory_store_roundtrips_per_base_url() {
        let store = InMemoryCursorStore::new();
        assert_eq!(store.load("http://a:1"), 0);
        store.save("http://a:1/", 9);
        assert_eq!(store.load("http://a:1"), 9);
        assert_eq!(store.load("http://b:2"), 0);
        store.save("http://b:2", -5);
        assert_eq!(store.load("http://b:2"), 0);
        store.clear("http://a:1");
        assert_eq!(store.load("http://a:1"), 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn file_store_persists_across_instances_and_clears() {
        let dir = temp_dir("roundtrip");
        let first = FileCursorStore::new(&dir);
        assert_eq!(first.load("http://127.0.0.1:8787"), 0);
        first.save("http://127.0.0.1:8787", 123);
        // A fresh instance over the same directory sees the cursor (restart resume).
        let second = FileCursorStore::new(&dir);
        assert_eq!(second.load("http://127.0.0.1:8787"), 123);
        assert_eq!(second.load("https://tunnel.example"), 0);
        second.clear("http://127.0.0.1:8787");
        assert_eq!(second.load("http://127.0.0.1:8787"), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn file_store_corrupt_file_reads_as_zero() {
        let dir = temp_dir("corrupt");
        let store = FileCursorStore::new(&dir);
        store.save("http://h:1", 5);
        let file = store.file_for("http://h:1");
        std::fs::write(&file, "not-a-number").unwrap();
        assert_eq!(store.load("http://h:1"), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn file_names_do_not_collide_after_sanitization() {
        let dir = temp_dir("names");
        let store = FileCursorStore::new(&dir);
        store.save("http://a/b", 1);
        store.save("http://a-b", 2);
        assert_eq!(store.load("http://a/b"), 1);
        assert_eq!(store.load("http://a-b"), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
