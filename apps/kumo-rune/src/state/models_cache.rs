//! Provider model-list cache: the lists the daemon last reported, kept on
//! disk so the picker opens with rows instead of a spinner, and a restart does
//! not pay the provider handshake (ACP/CLI rails answer slowly) again.
//!
//! The lists are hints, never truth: a landed network answer overwrites them,
//! and nothing on the render path waits on this file.

use super::*;

/// Age past which a cached list is refreshed in the background, measured from
/// its fetch stamp. Opening the picker refreshes stale entries only; their
/// cached rows stay on screen while the request runs.
pub const MODEL_CACHE_TTL_MS: u64 = 10 * 60 * 1000;

/// Minimum gap between cache file writes during a prefetch burst.
const CACHE_WRITE_DEBOUNCE_MS: u64 = 2_000;

/// How far into the future a stamp may sit before it counts as stale (clock
/// skew allowance); beyond it the entry refreshes like any old one.
const FUTURE_STAMP_TOLERANCE_MS: u64 = 60_000;

impl AppState {
    /// Read the model cache once per session (native only; the web build keeps
    /// its lists in memory).
    pub fn ensure_provider_model_cache_loaded(&mut self) {
        if self.model_cache_loaded {
            return;
        }
        self.model_cache_loaded = true;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = crate::cursor_dir().join("provider-models-cache.json");
            if let Ok(raw) = std::fs::read_to_string(&path) {
                self.apply_provider_model_cache(&raw);
            }
            self.model_cache_path = Some(path);
        }
    }

    /// Fold a cache document into the state. A list this session already
    /// fetched wins over the file; stamps are kept either way, so a stale
    /// cache still knows how old it is.
    pub fn apply_provider_model_cache(&mut self, raw: &str) {
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(raw) else {
            return;
        };
        // A newer schema than this build understands is left alone rather
        // than read blind (the next write would also drop its unknown bits).
        if doc.get("version").and_then(|value| value.as_u64()).unwrap_or(1) > 1 {
            return;
        }
        let Some(entries) = doc.get("entries").and_then(|value| value.as_object()) else {
            return;
        };
        for (entry_id, entry) in entries {
            // No stamp: the rows still load, stamped 0 (always stale, so the
            // prefetch refreshes them in the background).
            let fetched_ms = entry
                .get("fetched_ms")
                .and_then(|value| value.as_u64())
                .unwrap_or(0);
            let models: Vec<ProviderModelInfo> = entry
                .get("models")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default();
            if models.is_empty() {
                continue;
            }
            // A list this session already fetched wins over the file, stamp
            // included: the stamp must describe the list it sits beside.
            if !self.provider_models.contains_key(entry_id) {
                self.provider_models_fetched_ms
                    .insert(entry_id.clone(), fetched_ms);
                self.provider_models.insert(entry_id.clone(), models);
            }
        }
    }

    /// The document this session would write: every list it knows plus the
    /// fetch stamp the staleness check reads.
    pub fn provider_model_cache_json(&self) -> serde_json::Value {
        let mut entries = serde_json::Map::new();
        for (entry_id, models) in &self.provider_models {
            let Ok(models) = serde_json::to_value(models) else {
                continue;
            };
            let fetched_ms = self
                .provider_models_fetched_ms
                .get(entry_id)
                .copied()
                .unwrap_or_default();
            let mut entry = serde_json::Map::new();
            entry.insert("fetched_ms".to_string(), serde_json::Value::from(fetched_ms));
            entry.insert("models".to_string(), models);
            entries.insert(entry_id.clone(), serde_json::Value::Object(entry));
        }
        let mut root = serde_json::Map::new();
        root.insert("version".to_string(), serde_json::Value::from(1));
        root.insert("entries".to_string(), serde_json::Value::Object(entries));
        serde_json::Value::Object(root)
    }

    /// Write the cache back after a list lands (native only). Debounced: a
    /// prefetch burst rewrites the small document at most every 2 s and the
    /// tail lands from the poll flush. The write is atomic (temp + rename),
    /// so a crash mid-write cannot leave a torn file behind.
    pub fn persist_provider_model_cache(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let now = super::helpers::epoch_ms();
            if self.model_cache_last_write_ms != 0
                && now.saturating_sub(self.model_cache_last_write_ms) < CACHE_WRITE_DEBOUNCE_MS
            {
                self.model_cache_dirty = true;
                return;
            }
            self.write_provider_model_cache_now(now);
        }
    }

    /// Poll-side flush: land a debounced write whose window has passed.
    pub fn flush_provider_model_cache(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.model_cache_dirty {
            let now = super::helpers::epoch_ms();
            if now.saturating_sub(self.model_cache_last_write_ms) >= CACHE_WRITE_DEBOUNCE_MS {
                self.write_provider_model_cache_now(now);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn write_provider_model_cache_now(&mut self, now: u64) {
        let Some(path) = self.model_cache_path.clone() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, self.provider_model_cache_json().to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
        self.model_cache_last_write_ms = now;
        self.model_cache_dirty = false;
    }

    /// Drop one entry everywhere (sign-out): memory, stamps, diff badges and
    /// the on-disk document, so the old account's rows cannot resurface.
    pub fn invalidate_provider_models(&mut self, entry_id: &str) {
        self.provider_models.remove(entry_id);
        self.provider_models_fetched_ms.remove(entry_id);
        self.provider_new_model_counts.remove(entry_id);
        self.provider_new_model_ids.remove(entry_id);
        self.persist_provider_model_cache();
    }

    /// Whether an entry needs a refresh: no list yet, no stamp, or a stamp
    /// older than the cache TTL.
    pub fn provider_models_stale(&self, entry_id: &str) -> bool {
        match self.provider_models.get(entry_id) {
            // An empty landing is not a fresh answer: it must not suppress
            // the retry for a whole TTL.
            None => return true,
            Some(models) if models.is_empty() => return true,
            Some(_) => {}
        }
        match self.provider_models_fetched_ms.get(entry_id) {
            Some(ms) => {
                let now = super::helpers::epoch_ms();
                *ms > now.saturating_add(FUTURE_STAMP_TOLERANCE_MS)
                    || now.saturating_sub(*ms) > MODEL_CACHE_TTL_MS
            }
            None => true,
        }
    }

    /// Stamp a list as fetched now: this is what the TTL measures.
    pub(super) fn stamp_provider_models_fetched(&mut self, entry_id: &str) {
        self.provider_models_fetched_ms
            .insert(entry_id.to_string(), super::helpers::epoch_ms());
    }
}
