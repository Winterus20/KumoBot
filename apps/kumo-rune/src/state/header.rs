//! Header model menu: visibility allowlists and their on-disk prefs,
//! recents/pins/custom models, grouped rows, keyboard cursor, effort.

use super::*;

/// Rail id of the pinned pane (never a provider entry id).
pub const PINNED_RAIL_ID: &str = "#pinned";
/// Rail id of the cross-provider result pane, shown only while a query
/// matches more than one provider.
pub const ALL_RAIL_ID: &str = "";
/// Rail id of the synthetic current-model group (no catalog yet).
pub const CURRENT_RAIL_ID: &str = "#current";

/// Same-product dual rails the picker (and the Providers screen) present
/// as ONE product: an API/Gateway catalog entry plus its CLI (ACP) twin —
/// "Kilo Code CLI var, bir de Kilo Code Gateway var — birleştirebiliriz tek
/// seçenekte". The catalog itself is NOT merged (a frozen-contract entry
/// carries exactly one provider/preset/base route, and the bot panel's
/// separate entry list still needs each source named); the merge lives at
/// presentation level: one rail row / one providers card per product,
/// models from both sources in one pane, each model row keeping its real
/// entry id so a pick writes that source's route (gateway: OpenAiCompat +
/// catalog base; CLI: AcpExternal + preset). Rows are
/// (api entry, cli entry, product label, api source tag); the CLI tag is
/// always "CLI".
pub(crate) const PRODUCT_PAIRS: &[(&str, &str, &str, &str)] = &[
    ("kilocode", "acp_kilocode", "Kilo Code", "Gateway"),
    ("cline_api", "cline", "Cline", "API"),
    ("commandcode_api", "acp_commandcode", "Command Code", "API"),
    ("xai_grok_api", "acp_grok", "xAI Grok", "API"),
];

/// The pair an entry belongs to, as (api entry, cli entry, product label,
/// api source tag). None for unpaired entries (shown exactly as before).
fn product_pair_for(
    entry_id: &str,
) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    for pair in PRODUCT_PAIRS.iter() {
        let (api, cli, _, _) = *pair;
        if api == entry_id || cli == entry_id {
            return Some(*pair);
        }
    }
    None
}

/// Rail/card id of a product: the API entry id for a pair member (the
/// merged rail row and the merged providers card key on it), the entry's
/// own id otherwise. Pseudo ids (#pinned, "", #current) pass through.
fn product_primary_id(entry_id: &str) -> &str {
    match product_pair_for(entry_id) {
        Some((api, _, _, _)) => api,
        None => entry_id,
    }
}

/// Display label of a product row: the shared product name for a pair
/// member, the entry's own label otherwise.
fn product_label_for<'a>(entry_id: &str, fallback: &'a str) -> &'a str {
    match product_pair_for(entry_id) {
        Some((_, _, product, _)) => product,
        None => fallback,
    }
}

/// Quiet source tag of one pair member's models ("Gateway"/"API"/"CLI");
/// None for unpaired entries, whose pane needs no second source named.
fn product_source_label(entry_id: &str) -> Option<&'static str> {
    match product_pair_for(entry_id) {
        Some((api, _, _, api_source)) => {
            if entry_id == api {
                Some(api_source)
            } else {
                Some("CLI")
            }
        }
        None => None,
    }
}
/// How long a level probe may stay unanswered before the menu gives up
/// and falls back to a level-less selection. The probe is one daemon
/// spawn whose late answer the server cache keeps (60 s), so a slow
/// first answer still warms the next open after this gives up — holding
/// the menu open longer than this only reads as a hang.
pub const EFFORT_PROBE_TIMEOUT_MS: u64 = 10_000;

/// Whether a folded query asks for the free attribute specifically.
pub(super) fn is_free_query(folded_query: &str) -> bool {
    matches!(folded_query, "free" | "ücretsiz" | "ucretsiz")
}

/// How long typed search text waits before it becomes the applied query
/// (poll-clock seconds on the `last_poll_secs` basis).
pub const HEADER_QUERY_DEBOUNCE_SECS: f64 = 0.2;

/// Model rows the cross-provider ("all results") pane lists before the
/// rest fold behind an overflow row.
pub const HEADER_ALL_PANE_LIMIT: usize = 50;

/// One row of the picker pane's virtual list: a model, a group/section
/// head, an honest state line, or the all-results overflow fold. Names
/// and metadata are resolved once at projection build, so a mounted row
/// never rescans the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerRow {
    Model {
        key: String,
        entry_id: String,
        model_id: String,
        primary: String,
        meta: String,
        /// Quiet source tag for a merged-product row ("Gateway" / "API" /
        /// "CLI"): set only when the row's entry is one member of a
        /// same-product pair (see PRODUCT_PAIRS), so the two sources stay
        /// distinguishable inside the one pane. The row still carries its
        /// real entry id, so the pick routes through that source.
        source: Option<&'static str>,
        pinned: bool,
        /// Index into `HeaderProjection::flat_rows` (the keyboard cursor).
        flat_idx: usize,
    },
    GroupHead {
        key: String,
        label: String,
        count: usize,
    },
    SectionHead {
        key: String,
        label: String,
    },
    StateLine {
        key: String,
        text: String,
        kind: PickerStateKind,
    },
    Overflow {
        key: String,
        hidden: usize,
    },
}

impl PickerRow {
    pub fn key(&self) -> &str {
        match self {
            PickerRow::Model { key, .. }
            | PickerRow::GroupHead { key, .. }
            | PickerRow::SectionHead { key, .. }
            | PickerRow::StateLine { key, .. }
            | PickerRow::Overflow { key, .. } => key,
        }
    }
}

/// Which honest placeholder a model-less group shows in the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerStateKind {
    Error,
    Busy,
    Empty,
    Detail,
    NotReady,
}

/// Shortcut row resolved once at projection build (pinned pane and the
/// recents section): ids plus the already-resolved name/meta/provider.
struct ResolvedShortcutRow {
    entry_id: String,
    model_id: String,
    primary: String,
    meta: String,
}

/// Content stamp of everything the header projection derives from.
/// Recomputed from the live fields on every access, so writes that
/// bypass header methods — model lists landing in events.rs, direct
/// field edits in tests — invalidate the cache on their own. The stamp
/// mixes hashes FNV-style; a collision costs one stale frame, never a
/// wrong row set beyond it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderProjectionKey {
    query: String,
    rail_focus: Option<String>,
    selected_bot: Option<String>,
    profile_provider: String,
    profile_preset: String,
    profile_model: String,
    providers_stamp: u64,
    models_stamp: u64,
    visible_stamp: u64,
    pinned_stamp: u64,
    recents_stamp: u64,
    customs_stamp: u64,
    busy_stamp: u64,
    errors_stamp: u64,
    providers_loading: bool,
    providers_error: Option<String>,
}

/// The picker's whole projection: provider groups, rail, counts, the
/// active pane's virtual rows and keyboard rows, and O(1) pin/info
/// indexes — built once per content change and shared by the overlay,
/// the keyboard paths and the legacy accessors.
pub struct HeaderProjection {
    pub key: HeaderProjectionKey,
    /// Every provider group (query and allowlist applied), catalog order.
    pub groups: Vec<HeaderModelGroup>,
    /// Rail rows top to bottom: pinned pane, all-results, providers.
    pub rail: Vec<HeaderRailEntry>,
    /// Index into `rail` the panes show.
    pub selected_rail: Option<usize>,
    /// (models, providers) behind the count line.
    pub counts: (usize, usize),
    /// All pinned (entry, model) pairs.
    pub pinned_set: HashSet<(String, String)>,
    /// Pinned ids by entry, for &str pin checks without a key allocation.
    pub pinned_by_entry: HashMap<String, HashSet<String>>,
    /// Pinned rows after visibility/query filtering (`header_pinned_rows`).
    pub pinned_rows: Vec<(String, String)>,
    /// Indices into `groups` the active pane lists.
    pub pane_group_idx: Vec<usize>,
    /// Whether any group in the active pane is still loading.
    pub pane_refreshing: bool,
    /// The active pane's virtual-list rows (heads/state rows included).
    pub render_rows: Vec<PickerRow>,
    /// Keyboard rows of the active pane in render order; the
    /// all-results pane is capped at HEADER_ALL_PANE_LIMIT.
    pub flat_rows: Vec<(String, String)>,
    /// Element keys parallel to `flat_rows` (cursor reveal).
    pub flat_keys: Vec<String>,
    /// (entry, model) -> flat row index, for cursor placement.
    pub flat_index: HashMap<(String, String), usize>,
    /// (entry, model) -> (group index, model index) into `groups`.
    pub model_index: HashMap<(String, String), (usize, usize)>,
    /// Matching rows folded behind the all-results overflow row.
    pub all_overflow: usize,
}

fn stamp_bytes(hash: &mut u64, bytes: &[u8]) {
    // FNV-1a mixing: order-sensitive, allocation-free.
    for &b in bytes {
        *hash ^= b as u64;
        *hash = hash.wrapping_mul(0x100_0000_01b3);
    }
}

fn stamp_str(hash: &mut u64, text: &str) {
    stamp_bytes(hash, text.as_bytes());
}

fn stamp_u64(hash: &mut u64, value: u64) {
    stamp_bytes(hash, &value.to_le_bytes());
}

fn stamp_opt_u64(hash: &mut u64, value: Option<u64>) {
    match value {
        None => stamp_bytes(hash, &[0]),
        Some(v) => {
            stamp_bytes(hash, &[1]);
            stamp_u64(hash, v);
        }
    }
}

fn stamp_opt_str(hash: &mut u64, value: Option<&str>) {
    match value {
        None => stamp_bytes(hash, &[0]),
        Some(text) => {
            stamp_bytes(hash, &[1]);
            stamp_str(hash, text);
        }
    }
}

fn stamp_opt_bool(hash: &mut u64, value: Option<bool>) {
    stamp_bytes(
        hash,
        &[match value {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        }],
    );
}

/// Order-sensitive stamp of a pin/recents pair list (display order is
/// part of the projection, so the sequence mixes in as-is).
fn stamp_pairs(rows: &Vec<(String, String)>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    stamp_u64(&mut hash, rows.len() as u64);
    for (entry, model) in rows {
        stamp_str(&mut hash, entry);
        stamp_bytes(&mut hash, &[0]);
        stamp_str(&mut hash, model);
    }
    hash
}

impl AppState {
    /// The same-product pair (see PRODUCT_PAIRS) a catalog entry belongs
    /// to, as (api entry, cli entry, product label, api source tag).
    /// The Providers screen merges pairs through this one table, so the
    /// header rail and the providers card can never disagree on what a
    /// product is.
    pub fn product_pair_for_entry(
        &self,
        entry_id: &str,
    ) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
        product_pair_for(entry_id)
    }

    /// The catalog entry the selected bot currently runs on, resolved by
    /// RAIL identity — not by kind+preset alone. Several OpenAiCompat
    /// cards (OpenAI, OpenRouter, Kilo Gateway, Cline API, …) share one
    /// kind+preset, so a kind match marks every one of them "current":
    /// the pick then wrote no base (same kind), and every group's model
    /// list loaded through the bot's one base/key. Resolution: among the
    /// kind+preset candidates, the entry whose catalog base equals the
    /// bot's base (trailing slash aside); with an empty or custom base
    /// (matching no card), the entry whose cache holds the bot's model
    /// (levels first, then any hold — `entry_id_for_model`), else the
    /// first candidate, which keeps a custom-endpoint bot's own entry
    /// loadable through its base exactly once instead of five times.
    pub(crate) fn selected_bot_current_entry_id(&self) -> Option<String> {
        let profile = self.selected_bot_profile()?;
        let preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let candidates: Vec<&ProviderCatalogEntry> = self
            .providers
            .iter()
            .filter(|e| e.provider == profile.provider && e.acp_preset == preset)
            .collect();
        if candidates.is_empty() {
            return None;
        }
        if candidates.len() == 1 {
            return Some(candidates[0].id.clone());
        }
        let bot_base = profile
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(bot_base) = bot_base {
            let wanted = bot_base.trim_end_matches('/');
            for entry in &candidates {
                let base = entry
                    .default_base_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.trim_end_matches('/'));
                if base == Some(wanted) {
                    return Some(entry.id.clone());
                }
            }
        }
        self.entry_id_for_model(profile.provider, preset, &profile.model)
    }

    /// Whether a model shows in the header model menu for a provider
    /// entry. No recorded selection means every live model shows (the
    /// pre-selection default); a recorded set is an allowlist.
    pub fn header_model_visible(&self, entry_id: &str, model_id: &str) -> bool {
        match self.header_visible_models.get(entry_id) {
            None => true,
            Some(set) => set.contains(model_id),
        }
    }

    /// The query the projection filters by: the pending (debounced) text
    /// once ~200 ms of poll time passed since it was last written, else
    /// the applied query. A pure derivation, so the `&AppState` render
    /// path sees the flip on the first frame after the deadline.
    pub fn header_effective_model_query(&self) -> &str {
        if let Some(pending) = &self.header_model_pending_query {
            if self.last_poll_secs - self.header_model_pending_since_poll
                >= HEADER_QUERY_DEBOUNCE_SECS
            {
                return pending.as_str();
            }
        }
        self.header_model_query.as_str()
    }

    /// Promote a due pending query into the applied one. Called at the
    /// top of the keyboard paths so a settled query is the applied field
    /// again before the cursor walks the new rows.
    fn settle_header_model_query(&mut self) {
        let due = self.header_model_pending_query.is_some()
            && self.last_poll_secs - self.header_model_pending_since_poll
                >= HEADER_QUERY_DEBOUNCE_SECS;
        if due {
            self.header_model_query = self.header_model_pending_query.take().unwrap_or_default();
        }
    }

    /// Content stamp of the projection inputs, recomputed per access
    /// (hashing ids and scalar metadata only — no clones, no folding).
    fn header_projection_key(&self) -> HeaderProjectionKey {
        const SEED: u64 = 0xcbf2_9ce4_8422_2325;
        let profile = self.selected_bot_profile();

        let mut providers_stamp = SEED;
        for entry in &self.providers {
            stamp_str(&mut providers_stamp, &entry.id);
            stamp_str(&mut providers_stamp, &entry.label);
            stamp_bytes(&mut providers_stamp, &[entry.available as u8]);
            stamp_str(&mut providers_stamp, &format!("{:?}", entry.provider));
            stamp_str(&mut providers_stamp, &format!("{:?}", entry.acp_preset));
            stamp_opt_str(&mut providers_stamp, entry.status_detail.as_deref());
        }

        let mut models_stamp = SEED;
        let mut cache_keys: Vec<&String> = self.provider_models.keys().collect();
        cache_keys.sort();
        for cache_key in cache_keys {
            let models = &self.provider_models[cache_key];
            stamp_str(&mut models_stamp, cache_key);
            stamp_u64(&mut models_stamp, models.len() as u64);
            for m in models {
                stamp_str(&mut models_stamp, &m.id);
                stamp_opt_str(&mut models_stamp, m.display_name.as_deref());
                stamp_bytes(&mut models_stamp, &[m.is_free as u8]);
                stamp_opt_u64(&mut models_stamp, m.context_window);
                stamp_opt_u64(&mut models_stamp, m.price_input_micro_per_mtok);
                stamp_opt_u64(&mut models_stamp, m.price_output_micro_per_mtok);
                stamp_opt_bool(&mut models_stamp, m.supports_vision);
                stamp_opt_bool(&mut models_stamp, m.supports_tools);
                stamp_bytes(&mut models_stamp, &[m.supports_reasoning as u8]);
                stamp_u64(&mut models_stamp, m.supported_efforts.len() as u64);
                for effort in &m.supported_efforts {
                    stamp_str(&mut models_stamp, effort);
                }
                stamp_opt_str(&mut models_stamp, m.default_effort.as_deref());
            }
        }

        // Allowlist sets are unordered: sum per-entry hashes so the stamp
        // does not depend on HashSet iteration order.
        let mut visible_stamp = 0u64;
        for (entry, set) in &self.header_visible_models {
            let mut entry_hash = SEED;
            stamp_str(&mut entry_hash, entry);
            stamp_u64(&mut entry_hash, set.len() as u64);
            for id in set {
                let mut id_hash = SEED;
                stamp_str(&mut id_hash, id);
                visible_stamp = visible_stamp.wrapping_add(id_hash);
            }
            visible_stamp = visible_stamp.wrapping_add(entry_hash);
        }

        let pairs_stamp = stamp_pairs;

        let mut customs_stamp = SEED;
        let mut custom_entries: Vec<&String> = self.header_custom_models.keys().collect();
        custom_entries.sort();
        for entry_id in custom_entries {
            let ids = &self.header_custom_models[entry_id];
            stamp_str(&mut customs_stamp, entry_id);
            stamp_u64(&mut customs_stamp, ids.len() as u64);
            for id in ids {
                stamp_str(&mut customs_stamp, id);
            }
        }

        let mut busy_stamp = 0u64;
        for (id, label) in &self.provider_busy {
            let mut entry_hash = SEED;
            stamp_str(&mut entry_hash, id);
            stamp_str(&mut entry_hash, label);
            busy_stamp = busy_stamp.wrapping_add(entry_hash);
        }

        let mut errors_stamp = 0u64;
        for (id, error) in &self.provider_errors {
            let mut entry_hash = SEED;
            stamp_str(&mut entry_hash, id);
            stamp_str(&mut entry_hash, error);
            errors_stamp = errors_stamp.wrapping_add(entry_hash);
        }

        HeaderProjectionKey {
            query: self.header_effective_model_query().to_string(),
            rail_focus: self.header_rail_focus.clone(),
            selected_bot: self.selected_bot.clone(),
            profile_provider: profile
                .map(|p| format!("{:?}", p.provider))
                .unwrap_or_default(),
            profile_preset: profile
                .and_then(|p| p.provider_config.clone())
                .map(|c| format!("{:?}", c.acp_preset))
                .unwrap_or_default(),
            profile_model: profile.map(|p| p.model.clone()).unwrap_or_default(),
            providers_stamp,
            models_stamp,
            visible_stamp,
            pinned_stamp: pairs_stamp(&self.header_pinned_models),
            recents_stamp: pairs_stamp(&self.header_recents),
            customs_stamp,
            busy_stamp,
            errors_stamp,
            providers_loading: self.providers_loading,
            providers_error: self.providers_error.clone(),
        }
    }

    fn header_projection_cached_for(
        &self,
        key: &HeaderProjectionKey,
    ) -> Option<std::sync::Arc<HeaderProjection>> {
        let cache = self.header_projection.borrow();
        cache
            .as_ref()
            .filter(|(_, proj)| &proj.key == key)
            .map(|(_, proj)| proj.clone())
    }

    /// The one projection the overlay, the keyboard paths and the legacy
    /// accessors share: rebuilt only when the content stamp moved
    /// (models landed, prefs changed, query/focus changed).
    pub fn header_projection(&self) -> std::sync::Arc<HeaderProjection> {
        let key = self.header_projection_key();
        if let Some(proj) = self.header_projection_cached_for(&key) {
            return proj;
        }
        let proj = std::sync::Arc::new(self.build_header_projection(key));
        let mut cache = self.header_projection.borrow_mut();
        let version = cache.as_ref().map(|(v, _)| v.wrapping_add(1)).unwrap_or(1);
        *cache = Some((version, proj.clone()));
        proj
    }

    /// Version of the cached projection (0 before the first build);
    /// feeds `virtual_rows_version` so unchanged rows skip the rekey.
    pub fn header_projection_version_now(&self) -> u64 {
        self.header_projection
            .borrow()
            .as_ref()
            .map(|(v, _)| *v)
            .unwrap_or(0)
    }

    /// Mirror the cached version into the plain field (mutating calls).
    fn sync_header_projection_version(&mut self) {
        let _ = self.header_projection();
        self.header_projection_version = self.header_projection_version_now();
    }

    /// Load the persisted header-menu model selection once (native only:
    /// cursor_dir/header-menu-models.json, next to the resume cursor).
    /// Runs from poll_app; on wasm the selection stays in-memory.
    pub fn ensure_header_model_prefs_loaded(&mut self) {
        if self.header_models_prefs_loaded {
            return;
        }
        self.header_models_prefs_loaded = true;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = crate::cursor_dir().join("header-menu-models.json");
            self.header_models_path = Some(path.clone());
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(serde_json::Value::Object(map)) =
                    serde_json::from_slice::<serde_json::Value>(raw.as_bytes())
                {
                    for (entry, ids) in map {
                        if let Some(arr) = ids.as_array() {
                            let set: HashSet<String> = arr
                                .iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect();
                            self.header_visible_models.insert(entry, set);
                        }
                    }
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let prefs_path = crate::cursor_dir().join("header-model-prefs.json");
            self.header_prefs_path = Some(prefs_path.clone());
            if let Ok(raw) = std::fs::read_to_string(&prefs_path) {
                if let Ok(serde_json::Value::Object(map)) =
                    serde_json::from_slice::<serde_json::Value>(raw.as_bytes())
                {
                    let pairs = |key: &str| -> Vec<(String, String)> {
                        map.get(key)
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|pair| {
                                        let pair = pair.as_array()?;
                                        Some((
                                            pair.first()?.as_str()?.to_string(),
                                            pair.get(1)?.as_str()?.to_string(),
                                        ))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    };
                    self.header_recents = pairs("recents");
                    self.header_pinned_models = pairs("pinned");
                    if let Some(serde_json::Value::Object(efforts)) = map.get("efforts") {
                        for (key, value) in efforts {
                            if let Some(effort) = value.as_str() {
                                self.header_effort_memory
                                    .insert(key.clone(), effort.to_string());
                            }
                        }
                    }
                    if let Some(serde_json::Value::Object(custom)) = map.get("custom") {
                        for (entry, ids) in custom {
                            if let Some(arr) = ids.as_array() {
                                let models: Vec<String> = arr
                                    .iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect();
                                if !models.is_empty() {
                                    self.header_custom_models.insert(entry.clone(), models);
                                }
                            }
                        }
                    }
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = &self.header_models_path;
        #[cfg(target_arch = "wasm32")]
        let _ = &self.header_prefs_path;
        // Server mirror: request the shared prefs once after the local
        // files landed. The reply (UiModelPrefsLoaded) replaces the
        // local sets when the server holds any, or migrates the local
        // sets up when the server is still empty. On wasm the server
        // copy is the only persistence, so the request runs there too.
        if !self.header_prefs_server_requested {
            self.header_prefs_server_requested = true;
            self.send_command(UiCommand::LoadUiModelPrefs);
        }
    }

    /// The current local header prefs as the server document
    /// (visible allowlists sorted for a stable shape, pinned/recents
    /// as ModelRefs, effort memory verbatim, custom models per entry).
    pub fn assembled_ui_model_prefs(&self) -> UiModelPrefs {
        let mut visible = std::collections::BTreeMap::new();
        for (entry, set) in &self.header_visible_models {
            let mut ids: Vec<String> = set.iter().cloned().collect();
            ids.sort();
            visible.insert(entry.clone(), ids);
        }
        let refs = |rows: &Vec<(String, String)>| -> Vec<ModelRef> {
            rows.iter()
                .map(|(entry, model)| ModelRef {
                    entry_id: entry.clone(),
                    model_id: model.clone(),
                })
                .collect()
        };
        UiModelPrefs {
            visible,
            pinned: refs(&self.header_pinned_models),
            recents: refs(&self.header_recents),
            efforts: self
                .header_effort_memory
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            custom: self
                .header_custom_models
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    /// Push the assembled prefs to the server (best-effort). Gated on
    /// the server load having returned, so an early local toggle can
    /// never clobber a server set this client has not seen yet.
    fn enqueue_ui_model_prefs_save(&self) {
        if !self.header_prefs_server_loaded {
            return;
        }
        let prefs = self.assembled_ui_model_prefs();
        self.send_command(UiCommand::SaveUiModelPrefs { prefs });
    }

    /// Apply the server load result. A failed load (None) keeps the
    /// local prefs untouched and stays silent; a non-empty server
    /// document replaces every set (then mirrors back to the local
    /// files); an empty server document migrates the current local
    /// sets up once.
    pub fn apply_ui_model_prefs_loaded(&mut self, loaded: Option<UiModelPrefs>) {
        self.header_prefs_server_loaded = true;
        let Some(prefs) = loaded else {
            return;
        };
        let non_empty = !prefs.visible.is_empty()
            || !prefs.pinned.is_empty()
            || !prefs.recents.is_empty()
            || !prefs.efforts.is_empty()
            || !prefs.custom.is_empty();
        if non_empty {
            self.header_visible_models = prefs
                .visible
                .iter()
                .map(|(entry, ids)| (entry.clone(), ids.iter().cloned().collect()))
                .collect();
            let pairs = |rows: &Vec<ModelRef>| -> Vec<(String, String)> {
                rows.iter()
                    .map(|r| (r.entry_id.clone(), r.model_id.clone()))
                    .collect()
            };
            self.header_pinned_models = pairs(&prefs.pinned);
            self.header_recents = pairs(&prefs.recents);
            self.header_effort_memory = prefs
                .efforts
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            self.header_custom_models = prefs
                .custom
                .iter()
                .filter(|(_, ids)| !ids.is_empty())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            self.persist_header_model_prefs();
            self.persist_header_extra_prefs();
        } else {
            let local = self.assembled_ui_model_prefs();
            let local_non_empty = !local.visible.is_empty()
                || !local.pinned.is_empty()
                || !local.recents.is_empty()
                || !local.efforts.is_empty()
                || !local.custom.is_empty();
            if local_non_empty {
                self.send_command(UiCommand::SaveUiModelPrefs { prefs: local });
            }
        }
    }

    fn persist_header_model_prefs(&self) {
        let _ = &self.header_models_path;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.header_models_path {
            let mut map = serde_json::Map::new();
            for (entry, set) in &self.header_visible_models {
                let mut ids: Vec<&str> = set.iter().map(String::as_str).collect();
                ids.sort();
                map.insert(
                    entry.clone(),
                    serde_json::Value::Array(
                        ids.iter()
                            .map(|id| serde_json::Value::String((*id).to_string()))
                            .collect(),
                    ),
                );
            }
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, serde_json::Value::Object(map).to_string());
        }
        self.enqueue_ui_model_prefs_save();
    }

    /// Persist recents/pinned/effort-memory/custom models next to the
    /// visible-models file (native only; wasm keeps them in-session).
    fn persist_header_extra_prefs(&self) {
        let _ = &self.header_prefs_path;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &self.header_prefs_path {
            let pairs = |rows: &Vec<(String, String)>| {
                serde_json::Value::Array(
                    rows.iter()
                        .map(|(entry, model)| {
                            serde_json::Value::Array(vec![
                                serde_json::Value::String(entry.clone()),
                                serde_json::Value::String(model.clone()),
                            ])
                        })
                        .collect(),
                )
            };
            let mut efforts = serde_json::Map::new();
            for (key, value) in &self.header_effort_memory {
                efforts.insert(key.clone(), serde_json::Value::String(value.clone()));
            }
            let mut custom = serde_json::Map::new();
            for (entry, ids) in &self.header_custom_models {
                custom.insert(
                    entry.clone(),
                    serde_json::Value::Array(
                        ids.iter()
                            .map(|id| serde_json::Value::String(id.clone()))
                            .collect(),
                    ),
                );
            }
            let mut root = serde_json::Map::new();
            root.insert("recents".to_string(), pairs(&self.header_recents));
            root.insert("pinned".to_string(), pairs(&self.header_pinned_models));
            root.insert("efforts".to_string(), serde_json::Value::Object(efforts));
            root.insert("custom".to_string(), serde_json::Value::Object(custom));
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, serde_json::Value::Object(root).to_string());
        }
        self.enqueue_ui_model_prefs_save();
    }

    /// Record a model pick at the front of the recents list (deduped,
    /// capped at 5) and persist. Empty keys are ignored.
    pub fn record_header_recent(&mut self, entry_id: &str, model_id: &str) {
        if entry_id.is_empty() || model_id.trim().is_empty() {
            return;
        }
        let key = (entry_id.to_string(), model_id.to_string());
        self.header_recents.retain(|existing| existing != &key);
        self.header_recents.insert(0, key);
        self.header_recents.truncate(5);
        self.persist_header_extra_prefs();
    }

    pub fn is_header_pinned(&self, entry_id: &str, model_id: &str) -> bool {
        // Hot path (providers-screen rows call this per row): the
        // projection's per-entry set when its pin stamp still matches
        // the live pin list (a handful of pairs — cheap to re-stamp),
        // the plain record scan otherwise. A pin check never triggers
        // a rebuild by itself.
        if let Some((_, proj)) = self.header_projection.borrow().as_ref() {
            if proj.key.pinned_stamp == stamp_pairs(&self.header_pinned_models) {
                return proj
                    .pinned_by_entry
                    .get(entry_id)
                    .is_some_and(|set| set.contains(model_id));
            }
        }
        self.header_pinned_models
            .iter()
            .any(|(e, m)| e == entry_id && m == model_id)
    }

    pub fn toggle_header_pinned_model(&mut self, entry_id: &str, model_id: &str) {
        let key = (entry_id.to_string(), model_id.to_string());
        if let Some(pos) = self
            .header_pinned_models
            .iter()
            .position(|existing| existing == &key)
        {
            self.header_pinned_models.remove(pos);
        } else {
            self.header_pinned_models.push(key);
        }
        self.persist_header_extra_prefs();
        self.sync_header_projection_version();
    }

    /// Add a manually entered model id to a provider entry's custom list
    /// (shown in the header menu after the live models). Returns false
    /// for blank or duplicate ids.
    pub fn add_header_custom_model(&mut self, entry_id: &str, model_id: &str) -> bool {
        let model_id = model_id.trim();
        if entry_id.is_empty() || model_id.is_empty() {
            return false;
        }
        // ACP catalog entries list models live from the CLI handshake; a
        // typed-in id could only fail at send time, so manual entry is
        // refused for them. HTTP rails keep it (custom ids are real there).
        if self
            .providers
            .iter()
            .find(|p| p.id == entry_id)
            .is_some_and(|p| p.provider == ProviderKind::AcpExternal)
        {
            return false;
        }
        // An id the live list already carries would duplicate the row
        // (and the manual entry is not visibility-toggleable through
        // the live path), so reject it here.
        let in_live = self
            .provider_models
            .get(entry_id)
            .map(|ms| ms.iter().any(|m| m.id == model_id))
            .unwrap_or(false);
        if in_live {
            return false;
        }
        let ids = self
            .header_custom_models
            .entry(entry_id.to_string())
            .or_default();
        if ids.iter().any(|id| id == model_id) {
            return false;
        }
        ids.push(model_id.to_string());
        self.persist_header_extra_prefs();
        true
    }

    pub fn remove_header_custom_model(&mut self, entry_id: &str, model_id: &str) {
        if let Some(ids) = self.header_custom_models.get_mut(entry_id) {
            ids.retain(|id| id != model_id);
        }
        if self
            .header_custom_models
            .get(entry_id)
            .map(|ids| ids.is_empty())
            .unwrap_or(false)
        {
            self.header_custom_models.remove(entry_id);
        }
        self.persist_header_extra_prefs();
    }

    fn record_effort_memory(&mut self, entry_id: &str, model_id: &str, effort: &str) {
        if entry_id.is_empty() || model_id.trim().is_empty() || effort.trim().is_empty() {
            return;
        }
        self.header_effort_memory
            .insert(format!("{entry_id}:{model_id}"), effort.to_string());
        self.persist_header_extra_prefs();
    }

    /// Pinned rows the picker may list right now: the visibility allowlist
    /// and the search query both narrow them; the pin records themselves stay,
    /// so unhiding or clearing the query brings the rows back.
    pub fn header_pinned_rows(&self) -> Vec<(String, String)> {
        self.header_projection().pinned_rows.clone()
    }

    /// The picker's provider rail, top to bottom: the pinned pane (when
    /// anything is pinned), the cross-provider result pane while a query
    /// matches more than one provider, then one row per provider the menu can
    /// offer. The left column draws this; the keyboard steps it.
    pub fn header_rail(&self) -> Vec<HeaderRailEntry> {
        self.header_projection().rail.clone()
    }

    /// Index the rail opens on: the stored choice while it still exists, else
    /// the cross-provider result pane while searching (a match can live in any
    /// provider), else the bot's own provider, else the first row that has
    /// rows at all.
    fn header_rail_resolution(&self, rail: &[HeaderRailEntry]) -> Option<usize> {
        if let Some(focus) = self.header_rail_focus.as_deref() {
            // A stored focus may name either member of a merged product
            // (the bot's own CLI entry, a pick made before the merge);
            // the rail carries one row per product, keyed on the primary.
            let focus = product_primary_id(focus);
            if let Some(i) = rail.iter().position(|e| e.id == focus) {
                return Some(i);
            }
        }
        if rail.is_empty() {
            return None;
        }
        if !self.header_effective_model_query().trim().is_empty() {
            if let Some(i) = rail.iter().position(|e| e.id == ALL_RAIL_ID) {
                return Some(i);
            }
        }
        // Searching: a provider pane beats the pinned shortcut (the query
        // answered in that provider; the pinned pane is the fallback below).
        rail.iter()
            .position(|e| e.is_current && e.count > 0)
            .or_else(|| rail.iter().position(|e| !e.is_pinned && e.count > 0))
            .or_else(|| rail.iter().position(|e| e.count > 0))
            .or(Some(0))
    }

    /// The rail row the panes currently show (resolved from the stored focus).
    pub fn header_rail_selected(&self) -> Option<HeaderRailEntry> {
        let proj = self.header_projection();
        proj.selected_rail.and_then(|i| proj.rail.get(i).cloned())
    }

    /// Pinned rows when the pinned pane is selected; empty otherwise.
    pub fn header_pane_pinned(&self) -> Vec<(String, String)> {
        let proj = self.header_projection();
        let pinned_selected = proj
            .selected_rail
            .and_then(|i| proj.rail.get(i))
            .is_some_and(|e| e.is_pinned);
        if pinned_selected {
            proj.pinned_rows.clone()
        } else {
            Vec::new()
        }
    }

    /// Provider groups the right pane lists: the selected provider, every
    /// provider with rows for the cross-provider result pane, and nothing at
    /// all for the pinned pane.
    pub fn header_pane_groups(&self) -> Vec<HeaderModelGroup> {
        let proj = self.header_projection();
        proj.pane_group_idx
            .iter()
            .map(|&i| proj.groups[i].clone())
            .collect()
    }

    /// Model rows of the active pane in render order: the pinned pane's
    /// rows (plus its recents section), or every listed model of the
    /// selected pane's groups. The all-results pane stops at
    /// HEADER_ALL_PANE_LIMIT rows — what is not listed is not walked.
    pub fn header_pane_rows(&self) -> Vec<(String, String)> {
        self.header_projection().flat_rows.clone()
    }

    /// Step the provider rail (Tab / Alt+arrows): wraps around, and leaves the
    /// model cursor on the pane's first row.
    pub fn header_rail_move(&mut self, forward: bool) {
        self.settle_header_model_query();
        let proj = self.header_projection();
        if proj.rail.is_empty() {
            return;
        }
        let idx = self.header_rail_resolution(&proj.rail).unwrap_or(0);
        let next = if forward {
            (idx + 1) % proj.rail.len()
        } else {
            (idx + proj.rail.len() - 1) % proj.rail.len()
        };
        self.header_rail_focus = Some(proj.rail[next].id.clone());
        self.header_model_selected = 0;
    }

    /// The full id universe visibility toggles reason over: cached
    /// live ids plus manually added ones (a manual model must be
    /// hideable too, without materializing a record that would hide
    /// future live additions — selecting back to this full set drops
    /// the record again).
    fn visibility_universe(&self, entry_id: &str) -> Vec<String> {
        let mut all: Vec<String> = self
            .provider_models
            .get(entry_id)
            .map(|ms| ms.iter().map(|m| m.id.clone()).collect())
            .unwrap_or_default();
        if let Some(customs) = self.header_custom_models.get(entry_id) {
            for cid in customs {
                if !all.contains(cid) {
                    all.push(cid.clone());
                }
            }
        }
        all
    }

    /// Toggle one model's header-menu visibility (providers screen).
    /// From the implicit all-visible default, hiding a model
    /// materializes the allowlist from the cached live list; selecting
    /// back to the full set drops the record (back to the default).
    pub fn toggle_header_visible_model(&mut self, entry_id: &str, model_id: &str) {
        let all = self.visibility_universe(entry_id);
        if all.is_empty() {
            return;
        }
        let mut set: HashSet<String> = self
            .header_visible_models
            .get(entry_id)
            .cloned()
            .unwrap_or_else(|| all.iter().cloned().collect());
        if !set.remove(model_id) {
            set.insert(model_id.to_string());
        }
        if set.len() == all.len() && all.iter().all(|id| set.contains(id)) {
            self.header_visible_models.remove(entry_id);
        } else {
            self.header_visible_models.insert(entry_id.to_string(), set);
        }
        // A single toggle invalidates this card's pending bulk undo.
        self.bulk_restore.remove(entry_id);
        self.persist_header_model_prefs();
    }

    /// Drop a provider's recorded selection: every live model shows again.
    pub fn show_all_header_models(&mut self, entry_id: &str) {
        self.header_visible_models.remove(entry_id);
        self.persist_header_model_prefs();
    }

    /// Provider card view: cached live models in catalog order passing
    /// the card's search query, capability chip, and visibility chip.
    /// The single filter source for the Providers screen card and its
    /// bulk actions.
    pub fn provider_card_model_ids(&self, entry_id: &str) -> Vec<String> {
        let Some(models) = self.provider_models.get(entry_id) else {
            return Vec::new();
        };
        let query = self
            .provider_model_query
            .get(entry_id)
            .map(String::as_str)
            .unwrap_or("");
        let capability = self
            .provider_capability_filter
            .get(entry_id)
            .cloned()
            .flatten();
        let view = self
            .provider_view_filter
            .get(entry_id)
            .copied()
            .unwrap_or_default();
        models
            .iter()
            .filter(|m| model_search_matches(&m.id, m.display_name.as_deref(), query))
            .filter(|m| match capability.as_deref() {
                Some("vision") => m.supports_vision == Some(true),
                Some("tools") => m.supports_tools == Some(true),
                Some("reasoning") => m.supports_reasoning || !m.supported_efforts.is_empty(),
                _ => true,
            })
            .filter(|m| match view {
                ProviderViewFilter::All => true,
                ProviderViewFilter::VisibleOnly => self.header_model_visible(entry_id, &m.id),
                ProviderViewFilter::HiddenOnly => !self.header_model_visible(entry_id, &m.id),
            })
            .map(|m| m.id.clone())
            .collect()
    }

    /// Number of models matching the card's current view.
    pub fn provider_view_count(&self, entry_id: &str) -> usize {
        self.provider_card_model_ids(entry_id).len()
    }

    /// Bulk-select availability: a non-empty view holding at least one
    /// hidden id to bring back into the menu.
    pub fn provider_select_available(&self, entry_id: &str) -> bool {
        let ids = self.provider_card_model_ids(entry_id);
        !ids.is_empty()
            && ids
                .iter()
                .any(|id| !self.header_model_visible(entry_id, id))
    }

    /// Bulk-hide availability: at least one visible id in the view.
    pub fn provider_hide_available(&self, entry_id: &str) -> bool {
        self.provider_card_model_ids(entry_id)
            .iter()
            .any(|id| self.header_model_visible(entry_id, id))
    }

    /// Bulk-select the card's current view into the allowlist: union the
    /// view ids with the existing record (or the implicit all-visible
    /// set); the record drops when the union covers every live model
    /// (the single toggle's full-set rule). The pre-action record is
    /// snapshotted for the single-shot undo strip.
    pub fn select_view_header_models(&mut self, entry_id: &str) {
        let all = self.visibility_universe(entry_id);
        let view_ids = self.provider_card_model_ids(entry_id);
        if all.is_empty() || view_ids.is_empty() {
            return;
        }
        let record = self.header_visible_models.get(entry_id).cloned();
        self.bulk_restore
            .insert(entry_id.to_string(), record.clone());
        let mut set: HashSet<String> = record.unwrap_or_else(|| all.iter().cloned().collect());
        set.extend(view_ids);
        if set.len() == all.len() && all.iter().all(|id| set.contains(id)) {
            self.header_visible_models.remove(entry_id);
        } else {
            self.header_visible_models.insert(entry_id.to_string(), set);
        }
        self.persist_header_model_prefs();
    }

    /// Bulk-hide the card's current view: subtract the view ids from the
    /// record (or the implicit all-visible set) and write the record even
    /// when it becomes empty — a persistent all-hidden state, unlike the
    /// full-set drop of the select path. Snapshotted for undo.
    pub fn hide_view_header_models(&mut self, entry_id: &str) {
        let all = self.visibility_universe(entry_id);
        let view_ids = self.provider_card_model_ids(entry_id);
        if all.is_empty() || view_ids.is_empty() {
            return;
        }
        let record = self.header_visible_models.get(entry_id).cloned();
        self.bulk_restore
            .insert(entry_id.to_string(), record.clone());
        let mut set: HashSet<String> = record.unwrap_or_else(|| all.iter().cloned().collect());
        for id in &view_ids {
            set.remove(id);
        }
        self.header_visible_models.insert(entry_id.to_string(), set);
        self.persist_header_model_prefs();
    }

    /// Single-shot undo of one card's bulk select/hide: restore its
    /// snapshotted record (rewriting it, or dropping the record when the
    /// card had none). Any single model toggle clears that card's
    /// snapshot; other cards keep theirs.
    pub fn undo_last_bulk_header_models(&mut self, entry_id: &str) {
        let Some(record) = self.bulk_restore.remove(entry_id) else {
            return;
        };
        match record {
            Some(set) => {
                self.header_visible_models.insert(entry_id.to_string(), set);
            }
            None => {
                self.header_visible_models.remove(entry_id);
            }
        }
        self.persist_header_model_prefs();
    }

    /// Clear one card's model search: drop the query and empty the
    /// TextInput buffer (the "Aramayı temizle" button and the Escape key).
    pub fn clear_provider_card_search(&mut self, entry_id: &str) {
        self.provider_model_query.remove(entry_id);
        let edit = self
            .provider_model_edits
            .entry(entry_id.to_string())
            .or_default();
        clear_edit(edit);
    }

    /// Header model pill: toggle the provider-grouped model menu. Opening
    /// clears any previous search and starts the model loads (current
    /// provider first, then the rest of the available catalog in order);
    /// the serial worker fills each group as its list lands. Opening also
    /// loads the provider catalog when it never landed (first open from
    /// the Chat tab, before the Providers tab): the ProvidersLoaded
    /// handler then queues the model loads while the menu stays open.
    pub fn toggle_header_model_menu(&mut self) {
        if self.header_model_menu_open {
            self.header_model_menu_open = false;
            self.clear_header_effort_probe();
            return;
        }
        if self.selected_bot_profile().is_none() {
            return;
        }
        self.header_model_menu_open = true;
        // A probe from a previous open must not resolve into this one.
        self.clear_header_effort_probe();
        clear_edit(&mut self.header_model_edit);
        self.header_model_query.clear();
        self.header_model_pending_query = None;
        // The rail opens on the bot's own provider, so the model the bot runs
        // is in view instead of wherever the catalog order happens to start.
        self.header_rail_focus = self
            .selected_bot_current_entry_id()
            .map(|id| product_primary_id(&id).to_string());
        self.ensure_providers_loaded();
        self.queue_header_model_loads();
        // Keyboard cursor starts on the bot's current model when its row
        // is already cached, else the first row (palette pattern).
        self.header_model_selected = self.header_model_current_index();
    }

    /// Queue live model loads for every uncached available catalog entry
    /// (the bot's current provider first, then the rest in catalog
    /// order; the serial worker fills each group as its list lands).
    /// Called on menu open and again when ProvidersLoaded lands while
    /// the menu is open.
    pub(super) fn queue_header_model_loads(&mut self) {
        let entries: Vec<ProviderCatalogEntry> = self.providers.clone();
        let Some(profile) = self.selected_bot_profile().cloned() else {
            return;
        };
        // Rail identity, not kind+preset: same-kind cards load through
        // their own catalog bases; only the bot's own entry loads through
        // the bot's base/key (below).
        let current_entry_id = self.selected_bot_current_entry_id();
        let is_current =
            |e: &ProviderCatalogEntry| current_entry_id.as_deref() == Some(e.id.as_str());
        let mut ordered: Vec<&ProviderCatalogEntry> = entries
            .iter()
            .filter(|e| e.available || is_current(e))
            .collect();
        ordered.sort_by_key(|e| !is_current(e));
        for entry in ordered {
            // A fresh cached list is the answer: the picker draws it without
            // waiting on the provider handshake. Only missing or stale lists
            // are fetched, and a fetch never blocks the rows already shown.
            if self.provider_busy_label(&entry.id).is_some()
                || !self.provider_models_stale(&entry.id)
            {
                continue;
            }
            if !self.begin_provider_action(&entry.id, "Modeller yükleniyor…") {
                continue;
            }
            // The bot's own entry loads with the bot's endpoint and
            // bot-scoped vault key (the panel's rule), so a custom
            // `base_url` bot sees its real list here too; other entries
            // keep the catalog defaults. The named model only enriches
            // that model's effort data server-side now.
            let current = is_current(entry);
            let base_url = if current {
                profile
                    .base_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| entry.default_base_url.clone())
            } else {
                entry.default_base_url.clone()
            };
            self.send_command(UiCommand::LoadProviderModels {
                rail_id: entry.id.clone(),
                provider: entry.provider,
                acp_preset: entry.acp_preset,
                base_url,
                bot_id: current.then(|| profile.id.clone()),
                model: if current {
                    let m = profile.model.trim();
                    if m.is_empty() {
                        entry.default_model.clone()
                    } else {
                        Some(m.to_string())
                    }
                } else {
                    entry.default_model.clone()
                },
                open_models: false,
            });
        }
        // The list loads above name the selected bot's model, but a fresh
        // cached list skips them entirely — warm that model's levels too
        // when the cache carries none, so picking it never waits cold.
        self.queue_selected_model_effort_prefetch();
    }

    /// Flattened (entry_id, model_id) rows of the ACTIVE pane in render order
    /// (search and allowlist filtering already applied). The keyboard cursor
    /// indexes this list, so the render walk and this walk must agree.
    pub fn header_model_flat_rows(&self) -> Vec<(String, String)> {
        self.header_projection().flat_rows.clone()
    }

    /// The cursor row without cloning the whole flat list (arrow-key path).
    pub fn header_cursor_row(&self) -> Option<(String, String)> {
        let proj = self.header_projection();
        proj.flat_rows.get(self.header_model_selected).cloned()
    }

    /// Element key of the cursor row (reveal path; the key exists in the
    /// projection whether or not the virtual list has the row mounted).
    pub fn header_cursor_row_key(&self) -> Option<String> {
        let proj = self.header_projection();
        proj.flat_keys.get(self.header_model_selected).cloned()
    }

    /// Flat row index of one (entry, model) in the active pane.
    pub fn header_flat_index_of(&self, entry_id: &str, model_id: &str) -> Option<usize> {
        self.header_projection()
            .flat_index
            .get(&(entry_id.to_string(), model_id.to_string()))
            .copied()
    }

    fn header_model_current_index(&self) -> usize {
        let Some(profile) = self.selected_bot_profile() else {
            return 0;
        };
        let Some(entry_id) = self.selected_bot_current_entry_id() else {
            return 0;
        };
        let model_id = profile.model.clone();
        self.header_flat_index_of(&entry_id, &model_id).unwrap_or(0)
    }

    /// Arrow-key cursor move in the header model menu (palette_move
    /// pattern): clamped to the flattened rows, no wrap.
    pub fn header_model_move(&mut self, down: bool) {
        self.settle_header_model_query();
        let n = self.header_projection().flat_rows.len();
        if n == 0 {
            self.header_model_selected = 0;
            return;
        }
        self.header_model_selected = if down {
            (self.header_model_selected + 1).min(n - 1)
        } else {
            self.header_model_selected.saturating_sub(1)
        };
        self.sync_header_projection_version();
    }

    /// Enter in the menu search field: activate the cursor row through
    /// the same select path as a click (which closes the menu).
    pub fn header_model_activate_selected(&mut self) {
        self.settle_header_model_query();
        let proj = self.header_projection();
        if proj.flat_rows.is_empty() {
            return;
        }
        let idx = self.header_model_selected.min(proj.flat_rows.len() - 1);
        let (entry_id, model_id) = proj.flat_rows[idx].clone();
        drop(proj);
        self.select_header_model(&entry_id, &model_id);
    }

    pub fn close_header_model_menu(&mut self) {
        self.header_model_menu_open = false;
        self.clear_header_effort_probe();
    }

    pub(super) fn clear_header_effort_probe(&mut self) {
        self.header_model_effort_probe = None;
        self.header_model_effort_probe_sent = false;
    }

    /// Send one targeted model load naming `model_id`: the daemon handler
    /// enriches only that model's levels in its answer. Returns false
    /// while the rail is busy (a load naming this model may already be in
    /// flight) or the entry left the catalog; the caller decides what a
    /// pending pick does with a deferred send.
    fn send_header_model_load(&mut self, entry_id: &str, model_id: &str) -> bool {
        if self.provider_busy_label(entry_id).is_some() {
            return false;
        }
        let Some(entry) = self.providers.iter().find(|e| e.id == entry_id).cloned() else {
            return false;
        };
        if !self.begin_provider_action(entry_id, "Modeller yükleniyor…") {
            return false;
        }
        let profile = self.selected_bot_profile().cloned();
        let is_current = self.selected_bot_current_entry_id().as_deref() == Some(entry.id.as_str());
        let base_url = if is_current {
            profile
                .as_ref()
                .and_then(|p| p.base_url.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| entry.default_base_url.clone())
        } else {
            entry.default_base_url.clone()
        };
        let bot_id = if is_current {
            profile.as_ref().map(|p| p.id.clone())
        } else {
            None
        };
        self.send_command(UiCommand::LoadProviderModels {
            rail_id: entry.id.clone(),
            provider: entry.provider,
            acp_preset: entry.acp_preset,
            base_url,
            bot_id,
            model: Some(model_id.to_string()),
            open_models: false,
        });
        true
    }

    /// Targeted reload that makes the daemon probe THIS model's levels (the
    /// model-list handler enriches only the named model). While the rail is
    /// busy the request is deferred: the in-flight prefetch landing re-fires
    /// it from resolve_header_effort_probe with the probe still pending.
    pub(super) fn queue_header_effort_probe(&mut self, entry_id: &str, model_id: &str) {
        // Marked sent only once the command actually went out.
        if self.send_header_model_load(entry_id, model_id) {
            self.header_model_effort_probe_sent = true;
        }
    }

    /// Menu-open prefetch of the selected bot's own model levels: when the
    /// cached list already carries the model but no levels for it (the
    /// list load that brought it named another model), queue one targeted
    /// load now — the worker keeps it off the UI thread and the daemon
    /// answers from its 60 s probe cache when warm. This never arms a
    /// pick probe: it only fills the cache, and a busy rail (the list
    /// load above already names this model) makes it a no-op.
    fn queue_selected_model_effort_prefetch(&mut self) {
        let Some(profile) = self.selected_bot_profile().cloned() else {
            return;
        };
        if profile.provider != ProviderKind::AcpExternal {
            return;
        }
        let model_id = profile.model.trim();
        if model_id.is_empty()
            || model_id.eq_ignore_ascii_case("auto")
            || model_id.eq_ignore_ascii_case("default")
        {
            return;
        }
        let preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let Some(entry_id) = self.entry_id_for_model(profile.provider, preset, model_id) else {
            return;
        };
        let bot_key = format!("bot:{}", profile.id);
        let cached_levels = [&entry_id, &bot_key].iter().any(|key| {
            self.provider_models.get(*key).is_some_and(|models| {
                models
                    .iter()
                    .any(|m| m.id == model_id && !m.supported_efforts.is_empty())
            })
        });
        if cached_levels {
            return;
        }
        let _ = self.send_header_model_load(&entry_id, model_id);
    }

    /// Level-less fallback shared by the probed-empty and timed-out probe
    /// resolutions: the previous model's level must not stay drafted
    /// against this model, so clear it (panel field in step) and commit
    /// the clear.
    fn clear_draft_effort_for_levelless_pick(&mut self) {
        if self.bot_edit.acp_effort.is_empty() {
            return;
        }
        self.bot_edit.acp_effort.clear();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort")) {
                edit.text.clear();
                edit.anchor = 0;
                edit.focus = 0;
            }
        }
        self.commit_provider_config();
    }

    /// A model list landed for a pending effort probe: resolve it. Levels
    /// present -> apply the model's default when the draft effort is not one
    /// of them and keep the menu open for the pick. Still none after the
    /// targeted probe -> the model is level-less, close. Still none and the
    /// targeted probe was never sent (this landing was the prefetch) ->
    /// send it now. Returns true when a probe was pending for this rail.
    pub(super) fn resolve_header_effort_probe(&mut self, rail_id: &str) -> bool {
        let Some((entry_id, model_id)) = self.header_model_effort_probe.clone() else {
            return false;
        };
        if entry_id != rail_id {
            return false;
        }
        // Stale probe: a newer pick replaced the draft model meanwhile. Its
        // landing must neither write its default into the current draft nor
        // close the newer pick's menu.
        if self.bot_edit.model.trim() != model_id {
            self.clear_header_effort_probe();
            return true;
        }
        if self.draft_effort_choices().is_some() {
            if let Some(def) = self.draft_model_default_effort(&model_id) {
                let cur = self.bot_edit.acp_effort.trim().to_string();
                let supported = self
                    .draft_effort_choices()
                    .is_some_and(|c| c.supported.iter().any(|e| e == &cur));
                if !supported && self.bot_edit.acp_effort != def {
                    self.bot_edit.acp_effort = def.clone();
                    if let Some(bot_id) = self.selected_bot.clone() {
                        if let Some(edit) =
                            self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort"))
                        {
                            edit.text = def.clone();
                            let end = edit.text.len();
                            edit.anchor = end;
                            edit.focus = end;
                        }
                    }
                    self.commit_provider_config();
                }
            }
            self.clear_header_effort_probe();
            return true;
        }
        if !self.header_model_effort_probe_sent {
            self.queue_header_effort_probe(&entry_id, &model_id);
            return true;
        }
        // Probed and level-less: clear the stale level (and commit the
        // clear) instead of only closing.
        self.clear_header_effort_probe();
        self.clear_draft_effort_for_levelless_pick();
        self.header_model_menu_open = false;
        true
    }

    /// Poll guard: a probe whose answer never lands (dropped command,
    /// disconnected worker) must not hold the menu in its loading state
    /// forever — nor close it silently. On timeout the probe is marked
    /// failed (`since_ms` back to its zero sentinel, which this guard
    /// already reads as unarmed): the stale level is cleared and
    /// committed exactly like the probed level-less fallback, but the
    /// menu STAYS OPEN on the effort slot's failure line (chat.rs),
    /// whose retry re-arms the probe. The pick itself already
    /// committed; only its levels are unknown. A late landing still
    /// resolves normally — the probe is retained, so levels arriving
    /// after the timeout apply and clear the failure, and a level-less
    /// answer completes the pick as before.
    pub fn tick_header_effort_probe(&mut self) -> bool {
        if self.header_model_effort_probe.is_none() {
            return false;
        }
        let since = self.header_model_effort_probe_since_ms;
        if since != 0 && super::helpers::epoch_ms().saturating_sub(since) > EFFORT_PROBE_TIMEOUT_MS
        {
            self.header_model_effort_probe_since_ms = 0;
            self.clear_draft_effort_for_levelless_pick();
            return true;
        }
        false
    }

    /// Whether the pending effort probe timed out and now waits on its
    /// failure line (see tick_header_effort_probe). The failed state
    /// rides the existing fields — probe retained, `since_ms` at the
    /// zero sentinel — so a late landing resolves through the same
    /// path as an on-time one and no second state field is needed.
    pub fn header_effort_probe_failed(&self) -> bool {
        self.header_model_effort_probe.is_some() && self.header_model_effort_probe_since_ms == 0
    }

    /// Retry a timed-out effort probe from its failure line: re-arm the
    /// clock and queue the targeted load again (deferred while the rail
    /// is busy, exactly like the first send — the landing re-fires it).
    /// No-op unless the probe is in the failed state.
    pub fn retry_header_effort_probe(&mut self) -> bool {
        if !self.header_effort_probe_failed() {
            return false;
        }
        let Some((entry_id, model_id)) = self.header_model_effort_probe.clone() else {
            return false;
        };
        self.header_model_effort_probe_sent = false;
        self.header_model_effort_probe_since_ms = super::helpers::epoch_ms();
        self.queue_header_effort_probe(&entry_id, &model_id);
        true
    }

    /// What the picker currently lists: (models, providers with rows). The
    /// count line above the rows and the empty state read the same numbers,
    /// so neither can claim rows the list does not draw.
    pub fn header_model_counts(&self) -> (usize, usize) {
        self.header_projection().counts
    }

    /// Empty-state action: drop the query so every model the allowlist shows
    /// comes back, the rail back on its resolved row and the cursor on the
    /// first row of its pane.
    pub fn clear_header_model_search(&mut self) {
        clear_edit(&mut self.header_model_edit);
        self.header_model_query.clear();
        self.header_model_pending_query = None;
        self.header_rail_focus = None;
        self.header_model_selected = 0;
        self.sync_header_projection_version();
    }

    /// Provider-grouped projection for the header model menu: catalog
    /// order, cached live model lists, the bot's current model pinned at
    /// the top of its group even when the live list misses it (free-text
    /// models), and the search query applied across model id/display
    /// name. With a query active, groups without a match drop out.
    pub fn header_model_groups(&self) -> Vec<HeaderModelGroup> {
        self.header_projection().groups.clone()
    }

    /// Build the projection from the live fields (see HeaderProjection):
    /// one pass settles groups (allowlist, customs, pin dedup, query),
    /// the rail, the counts and the active pane's rows. Per-model search
    /// texts fold once here when a query is active, shortcut rows
    /// resolve their provider record exactly once, and pin dedup reads
    /// the per-entry set instead of rescanning per row.
    fn build_header_projection(&self, key: HeaderProjectionKey) -> HeaderProjection {
        let profile = self.selected_bot_profile();
        // Rail identity (see selected_bot_current_entry_id): exactly one
        // entry is current, never every same-kind card.
        let current_entry_id = self.selected_bot_current_entry_id();
        let raw_query = key.query.clone();
        let searching = !raw_query.trim().is_empty();
        let query = fold_tr(raw_query.trim());
        let query_norm = normalized_search_text(&query);
        let free_query = is_free_query(&query);

        let find_info = |entry_id: &str, model_id: &str| -> Option<&ProviderModelInfo> {
            self.provider_models
                .get(entry_id)
                .and_then(|models| models.iter().find(|m| m.id == model_id))
        };
        let provider_label_for = |entry_id: &str, model_id: &str| -> String {
            self.providers
                .iter()
                .find(|e| e.id == entry_id)
                .map(|e| e.label.clone())
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| human_model_label(model_id))
        };

        // Pins: the O(1) sets plus the resolved shortcut rows. The
        // visibility allowlist and the query narrow the rows; the pin
        // records themselves stay, so unhiding brings them back.
        let mut pinned_set: HashSet<(String, String)> = HashSet::new();
        let mut pinned_by_entry: HashMap<String, HashSet<String>> = HashMap::new();
        for (entry_id, model_id) in &self.header_pinned_models {
            pinned_set.insert((entry_id.clone(), model_id.clone()));
            pinned_by_entry
                .entry(entry_id.clone())
                .or_default()
                .insert(model_id.clone());
        }
        let mut pinned_resolved: Vec<ResolvedShortcutRow> = Vec::new();
        let mut pinned_rows: Vec<(String, String)> = Vec::new();
        for (entry_id, model_id) in &self.header_pinned_models {
            if !self.header_model_visible(entry_id, model_id) {
                continue;
            }
            let info = find_info(entry_id, model_id);
            if !query.is_empty() {
                if free_query {
                    // The free rule is an attribute rule here too: a pinned
                    // model with no cached record cannot prove it is free.
                    if !info.is_some_and(|m| m.is_free) {
                        continue;
                    }
                } else {
                    let folded_display = info.and_then(|m| m.display_name.as_deref()).map(fold_tr);
                    let matched = model_search_matches_folded(
                        &fold_tr(model_id),
                        folded_display.as_deref(),
                        &normalized_search_text(model_id),
                        &query,
                        &query_norm,
                    );
                    if !matched {
                        continue;
                    }
                }
            }
            let label = provider_label_for(entry_id, model_id);
            pinned_resolved.push(ResolvedShortcutRow {
                entry_id: entry_id.clone(),
                model_id: model_id.clone(),
                primary: model_row_primary(info, model_id),
                meta: model_row_meta(info, Some(label.as_str())),
            });
            pinned_rows.push((entry_id.clone(), model_id.clone()));
        }

        // Provider groups: catalog order, cached live lists, the bot's
        // current model pinned at the top of its group, manuals after
        // the live list, pin dedup out, query applied last.
        let mut groups: Vec<HeaderModelGroup> = Vec::new();
        for entry in &self.providers {
            let is_current = current_entry_id.as_deref() == Some(entry.id.as_str());
            // A provider that cannot serve a model has nothing to pick here:
            // it is set up on the providers screen, not in this menu. The
            // bot's own provider stays whatever its state, so the model the
            // bot actually runs never disappears from its picker.
            if !entry.available && !is_current {
                continue;
            }
            let mut models = self
                .provider_models
                .get(&entry.id)
                .cloned()
                .unwrap_or_default();
            // Recorded menu selection narrows the group; the
            // current-model pin below still surfaces the bot's active
            // model even when the user hid it here.
            if let Some(visible) = self.header_visible_models.get(&entry.id) {
                models.retain(|m| visible.contains(&m.id));
            }
            // entry -> model id index for this group: the current-model
            // pin and the manual appends below dedup through the set
            // instead of rescanning the list per insertion.
            let mut id_index: HashSet<String> = models.iter().map(|m| m.id.clone()).collect();
            if is_current {
                if let Some(p) = profile {
                    if !p.model.trim().is_empty() && !id_index.contains(&p.model) {
                        models.insert(
                            0,
                            ProviderModelInfo {
                                id: p.model.clone(),
                                display_name: None,
                                is_free: false,
                                context_window: None,
                                supported_efforts: Vec::new(),
                                default_effort: None,
                                ..Default::default()
                            },
                        );
                        id_index.insert(p.model.clone());
                    }
                }
            }
            // Manually added models (providers screen) ride along after
            // the live list; the filters below still apply to them.
            // A recorded allowlist hides manual models too (the card's
            // manual rows toggle the same record); the bot's current
            // model stays pinned above regardless.
            // ACP entries never carry manual models (see
            // add_header_custom_model); the filter keeps any legacy
            // customs out of the picker instead of showing dead rows.
            let customs = if entry.provider == ProviderKind::AcpExternal {
                None
            } else {
                self.header_custom_models.get(&entry.id).cloned()
            };
            if let Some(customs) = customs {
                let current_model = if is_current {
                    profile.map(|p| p.model.as_str())
                } else {
                    None
                };
                for cid in customs {
                    let hidden = self
                        .header_visible_models
                        .get(&entry.id)
                        .is_some_and(|set| !set.contains(&cid))
                        && current_model != Some(cid.as_str());
                    if hidden {
                        continue;
                    }
                    if !id_index.contains(&cid) {
                        id_index.insert(cid.clone());
                        models.push(ProviderModelInfo {
                            id: cid,
                            ..Default::default()
                        });
                    }
                }
            }
            // Pinned models live in the shortcuts section above the
            // groups, so they leave their provider group (no duplicate
            // rows, one flat keyboard row). With a search query the
            // sections hide, so the group rows must keep them instead.
            let had_models = !models.is_empty();
            let dedup_pinned = query.is_empty();
            if dedup_pinned {
                if let Some(pinned_ids) = pinned_by_entry.get(&entry.id) {
                    models.retain(|m| !pinned_ids.contains(&m.id));
                }
            }
            if !query.is_empty() {
                // A query that names an attribute selects by that attribute.
                // Without this split, "free" answers from the provider whose
                // label happens to say "Free Tier" and returns its paid list.
                // Typing a provider's own name ("copilot", "openai") keeps
                // that provider's whole list instead of dropping the group:
                // the group head is what the query matched. A free query is
                // an attribute rule only: the name matcher stays out, or a
                // paid model with "free" in its name leaks back in.
                let provider_match = !free_query && fold_tr(&entry.label).contains(&query);
                let mut kept: Vec<ProviderModelInfo> = Vec::with_capacity(models.len());
                for m in models {
                    // Folded once per model per build; the matcher itself
                    // allocates nothing.
                    let matched = provider_match
                        || (free_query && m.is_free)
                        || (!free_query
                            && model_search_matches_folded(
                                &fold_tr(&m.id),
                                m.display_name.as_deref().map(fold_tr).as_deref(),
                                &normalized_search_text(&m.id),
                                &query,
                                &query_norm,
                            ));
                    if matched {
                        kept.push(m);
                    }
                }
                models = kept;
                if models.is_empty() {
                    continue;
                }
            }

            // A group left empty only because every model is pinned
            // drops out entirely; the pinned section carries the rows.
            if dedup_pinned && had_models && models.is_empty() {
                continue;
            }
            groups.push(HeaderModelGroup {
                entry_id: entry.id.clone(),
                label: entry.label.clone(),
                available: entry.available,
                status_detail: entry.status_detail.clone(),
                is_current,
                busy: self.provider_busy_label(&entry.id).is_some(),
                error: self.provider_errors.get(&entry.id).cloned(),
                models,
            });
        }
        if groups.is_empty() && self.providers.is_empty() {
            if let Some(p) = profile {
                let matches = query.is_empty() || fold_tr(&p.model).contains(&query);
                groups.push(HeaderModelGroup {
                    // Sentinel distinct from ALL_RAIL_ID (""), which is the
                    // cross-provider result pane.
                    entry_id: CURRENT_RAIL_ID.to_string(),
                    label: crate::bot_panel::provider_kind_label(p.provider).to_string(),
                    available: true,
                    status_detail: None,
                    is_current: true,
                    busy: self.providers_loading,
                    error: if self.providers_loading {
                        None
                    } else {
                        self.providers_error.clone()
                    },
                    models: if matches {
                        vec![ProviderModelInfo {
                            id: p.model.clone(),
                            display_name: None,
                            is_free: false,
                            context_window: None,
                            supported_efforts: Vec::new(),
                            default_effort: None,
                            ..Default::default()
                        }]
                    } else {
                        Vec::new()
                    },
                });
            }
        }

        // Rail: pinned pane when anything is pinned, cross-provider
        // results while searching across providers, then one row per
        // provider the menu can offer.
        let mut rail: Vec<HeaderRailEntry> = Vec::new();
        if !pinned_rows.is_empty() {
            rail.push(HeaderRailEntry {
                id: PINNED_RAIL_ID.to_string(),
                label: "Sabitlenenler".to_string(),
                count: pinned_rows.len(),
                is_current: false,
                is_pinned: true,
            });
        }
        if searching {
            // Merged products count once: two pair members with rows are
            // one provider the user can see, not two.
            let mut products_with_rows: HashSet<String> = HashSet::new();
            for g in &groups {
                if !g.models.is_empty() {
                    products_with_rows.insert(product_primary_id(&g.entry_id).to_string());
                }
            }
            if products_with_rows.len() > 1 {
                rail.push(HeaderRailEntry {
                    id: ALL_RAIL_ID.to_string(),
                    label: "Tüm sonuçlar".to_string(),
                    count: groups.iter().map(|g| g.models.len()).sum(),
                    is_current: false,
                    is_pinned: false,
                });
            }
        }
        for group in &groups {
            // An empty provider is a dead end unless it is still loading, has
            // an error to show, or is the bot's own: the rail lists places
            // with something to pick, not the whole catalog. Pair members
            // fold into the one product row (created at the first member
            // that earns a row, at that member's position): counts add up,
            // the bot's-own mark sticks if either member is current.
            let primary_id = product_primary_id(&group.entry_id).to_string();
            let mut existing_idx: Option<usize> = None;
            for (i, e) in rail.iter().enumerate() {
                if !e.is_pinned && !e.id.is_empty() && e.id == primary_id {
                    existing_idx = Some(i);
                    break;
                }
            }
            if let Some(i) = existing_idx {
                rail[i].count += group.models.len();
                rail[i].is_current = rail[i].is_current || group.is_current;
                continue;
            }
            // First member seen for this product: the empty-row rule
            // judges the product as a whole (either member's models or
            // either member speaking earns the row).
            let mut total = 0usize;
            let mut any_speaking = false;
            for other in &groups {
                if product_primary_id(&other.entry_id) == primary_id.as_str() {
                    total += other.models.len();
                    any_speaking =
                        any_speaking || other.busy || other.error.is_some() || other.is_current;
                }
            }
            if total == 0 && (!any_speaking || searching) {
                continue;
            }
            rail.push(HeaderRailEntry {
                id: primary_id,
                label: product_label_for(&group.entry_id, &group.label).to_string(),
                count: group.models.len(),
                is_current: group.is_current,
                is_pinned: false,
            });
        }
        let selected_rail = self.header_rail_resolution(&rail);

        // Counts: pinned rows count once when the dedupe is on (no
        // query); a provider whose every model is pinned left its group
        // but not the count.
        let counts = {
            let mut models = if searching { 0 } else { pinned_rows.len() };
            let mut provider_ids: HashSet<String> = HashSet::new();
            if !searching {
                for (entry_id, _) in &pinned_rows {
                    provider_ids.insert(product_primary_id(entry_id).to_string());
                }
            }
            for group in &groups {
                if group.models.is_empty() {
                    continue;
                }
                provider_ids.insert(product_primary_id(&group.entry_id).to_string());
                models += group.models.len();
            }
            (models, provider_ids.len())
        };

        // Active pane: virtual rows and keyboard rows in one walk, so
        // the render order and the cursor order cannot disagree.
        let mut render_rows: Vec<PickerRow> = Vec::new();
        let mut flat_rows: Vec<(String, String)> = Vec::new();
        let mut flat_keys: Vec<String> = Vec::new();
        let mut pane_group_idx: Vec<usize> = Vec::new();
        let mut pane_refreshing = false;
        let mut all_overflow = 0usize;
        let selected_entry = selected_rail.and_then(|i| rail.get(i)).cloned();
        if let Some(entry) = &selected_entry {
            if entry.is_pinned {
                fn push_shortcut(
                    row: &ResolvedShortcutRow,
                    render_rows: &mut Vec<PickerRow>,
                    flat_rows: &mut Vec<(String, String)>,
                    flat_keys: &mut Vec<String>,
                ) {
                    let key = format!("header-model-pinned-{}-{}", row.entry_id, row.model_id);
                    let flat_idx = flat_rows.len();
                    flat_rows.push((row.entry_id.clone(), row.model_id.clone()));
                    flat_keys.push(key.clone());
                    render_rows.push(PickerRow::Model {
                        key,
                        entry_id: row.entry_id.clone(),
                        model_id: row.model_id.clone(),
                        primary: row.primary.clone(),
                        meta: row.meta.clone(),
                        // Shortcut rows already name their provider in
                        // the meta line; no second source tag rides here.
                        source: None,
                        pinned: true,
                        flat_idx,
                    });
                }
                for row in &pinned_resolved {
                    push_shortcut(row, &mut render_rows, &mut flat_rows, &mut flat_keys);
                }
                // Recents section: most-recent picks under the pins,
                // hidden while searching (the query answers in the
                // provider panes then), deduped against the pin section
                // above and narrowed by the same allowlist.
                if !searching {
                    let mut recents_resolved: Vec<ResolvedShortcutRow> = Vec::new();
                    for (entry_id, model_id) in &self.header_recents {
                        let pair = (entry_id.clone(), model_id.clone());
                        if pinned_set.contains(&pair) {
                            continue;
                        }
                        if !self.header_model_visible(entry_id, model_id) {
                            continue;
                        }
                        let info = find_info(entry_id, model_id);
                        let label = provider_label_for(entry_id, model_id);
                        recents_resolved.push(ResolvedShortcutRow {
                            entry_id: entry_id.clone(),
                            model_id: model_id.clone(),
                            primary: model_row_primary(info, model_id),
                            meta: model_row_meta(info, Some(label.as_str())),
                        });
                    }
                    if !recents_resolved.is_empty() {
                        render_rows.push(PickerRow::SectionHead {
                            key: "header-model-pane-recents-head".to_string(),
                            label: "Son kullanılanlar".to_string(),
                        });
                        for row in &recents_resolved {
                            push_shortcut(row, &mut render_rows, &mut flat_rows, &mut flat_keys);
                        }
                    }
                }
            } else if entry.id == ALL_RAIL_ID {
                // Display groups: pair members share one head (product
                // label, combined count) at the first member's position,
                // while every model row keeps its real entry id (and its
                // source tag) so a pick still routes to its own source.
                let mut display: Vec<(String, String, Vec<usize>)> = Vec::new();
                for (gi, g) in groups.iter().enumerate() {
                    if g.models.is_empty() {
                        continue;
                    }
                    let primary_id = product_primary_id(&g.entry_id).to_string();
                    let mut found_idx: Option<usize> = None;
                    for (di, (p, _, _)) in display.iter().enumerate() {
                        if p.as_str() == primary_id.as_str() {
                            found_idx = Some(di);
                            break;
                        }
                    }
                    match found_idx {
                        Some(di) => display[di].2.push(gi),
                        None => display.push((
                            primary_id,
                            product_label_for(&g.entry_id, &g.label).to_string(),
                            vec![gi],
                        )),
                    }
                }
                pane_group_idx = display
                    .iter()
                    .flat_map(|(_, _, idxs)| idxs.iter().copied())
                    .collect();
                pane_refreshing = pane_group_idx.iter().any(|&i| groups[i].busy);
                let total: usize = pane_group_idx.iter().map(|&i| groups[i].models.len()).sum();
                let mut shown = 0usize;
                for (primary_id, label, idxs) in &display {
                    if shown >= HEADER_ALL_PANE_LIMIT {
                        break;
                    }
                    let count: usize = idxs.iter().map(|&i| groups[i].models.len()).sum();
                    render_rows.push(PickerRow::GroupHead {
                        key: format!("header-model-pane-group-{primary_id}"),
                        label: label.clone(),
                        count,
                    });
                    for &gi in idxs {
                        let group = &groups[gi];
                        // A group's failed refresh speaks above its
                        // (stale but pickable) rows here too — the same
                        // strip the single-provider pane shows.
                        if shown < HEADER_ALL_PANE_LIMIT {
                            if let Some(err) = &group.error {
                                render_rows.push(PickerRow::StateLine {
                                    key: format!("header-model-pane-error-{}", group.entry_id),
                                    text: err.clone(),
                                    kind: PickerStateKind::Error,
                                });
                            }
                        }
                        for m in &group.models {
                            if shown >= HEADER_ALL_PANE_LIMIT {
                                break;
                            }
                            let key = format!("header-model-{}-{}", group.entry_id, m.id);
                            flat_rows.push((group.entry_id.clone(), m.id.clone()));
                            flat_keys.push(key.clone());
                            render_rows.push(PickerRow::Model {
                                key,
                                entry_id: group.entry_id.clone(),
                                model_id: m.id.clone(),
                                primary: model_row_primary(Some(m), &m.id),
                                meta: model_row_meta(Some(m), None),
                                source: product_source_label(&group.entry_id),
                                pinned: pinned_by_entry
                                    .get(&group.entry_id)
                                    .is_some_and(|set| set.contains(&m.id)),
                                flat_idx: shown,
                            });
                            shown += 1;
                        }
                    }
                }
                all_overflow = total.saturating_sub(shown);
                if all_overflow > 0 {
                    render_rows.push(PickerRow::Overflow {
                        key: "header-model-pane-overflow".to_string(),
                        hidden: all_overflow,
                    });
                }
            } else {
                // One rail row may name a merged product: its pane lists
                // every member group present (API member first, then the
                // CLI member), each model keeping its real entry id so
                // the pick writes that source's route, with the source
                // tag naming where it came from. Unpaired entries are the
                // one-member case, unchanged.
                let member_ids: Vec<String> = match product_pair_for(&entry.id) {
                    Some((api, cli, _, _)) => vec![api.to_string(), cli.to_string()],
                    None => vec![entry.id.clone()],
                };
                for member_id in &member_ids {
                    if let Some(gi) = groups.iter().position(|g| &g.entry_id == member_id) {
                        pane_group_idx.push(gi);
                    }
                }
                if !pane_group_idx.is_empty() {
                    pane_refreshing = pane_group_idx.iter().any(|&i| groups[i].busy);
                    let total_models: usize =
                        pane_group_idx.iter().map(|&i| groups[i].models.len()).sum();
                    if total_models == 0 {
                        // The honest state line speaks for the member that
                        // has something to say (error first, then busy),
                        // else the first member present.
                        let gi = pane_group_idx
                            .iter()
                            .copied()
                            .find(|&i| groups[i].error.is_some())
                            .or_else(|| pane_group_idx.iter().copied().find(|&i| groups[i].busy))
                            .unwrap_or(pane_group_idx[0]);
                        let group = &groups[gi];
                        let (text, kind) = if let Some(err) = &group.error {
                            (err.clone(), PickerStateKind::Error)
                        } else if group.busy {
                            ("Modeller yükleniyor…".to_string(), PickerStateKind::Busy)
                        } else if group.available {
                            ("Model bulunamadı".to_string(), PickerStateKind::Empty)
                        } else if let Some(detail) = &group.status_detail {
                            (detail.clone(), PickerStateKind::Detail)
                        } else {
                            (
                                "Sağlayıcı hazır değil".to_string(),
                                PickerStateKind::NotReady,
                            )
                        };
                        render_rows.push(PickerRow::StateLine {
                            key: format!("header-model-pane-state-{}", entry.id),
                            text,
                            kind,
                        });
                    } else {
                        // A stale list stays pickable when its refresh
                        // failed, but the failure still speaks — above
                        // the rows it could not refresh, one strip per
                        // erroring member, directly over that member's
                        // rows (the providers screen's
                        // refresh-error-over-list pattern).
                        for &gi in &pane_group_idx {
                            let group = &groups[gi];
                            if let Some(err) = &group.error {
                                render_rows.push(PickerRow::StateLine {
                                    key: format!("header-model-pane-error-{}", group.entry_id),
                                    text: err.clone(),
                                    kind: PickerStateKind::Error,
                                });
                            }
                            for m in &group.models {
                                let key = format!("header-model-{}-{}", group.entry_id, m.id);
                                let flat_idx = flat_rows.len();
                                flat_rows.push((group.entry_id.clone(), m.id.clone()));
                                flat_keys.push(key.clone());
                                render_rows.push(PickerRow::Model {
                                    key,
                                    entry_id: group.entry_id.clone(),
                                    model_id: m.id.clone(),
                                    primary: model_row_primary(Some(m), &m.id),
                                    meta: model_row_meta(Some(m), None),
                                    source: product_source_label(&group.entry_id),
                                    pinned: pinned_by_entry
                                        .get(&group.entry_id)
                                        .is_some_and(|set| set.contains(&m.id)),
                                    flat_idx,
                                });
                            }
                        }
                    }
                }
            }
        }

        let mut flat_index: HashMap<(String, String), usize> =
            HashMap::with_capacity(flat_rows.len());
        for (i, pair) in flat_rows.iter().enumerate() {
            flat_index.entry(pair.clone()).or_insert(i);
        }
        let mut model_index: HashMap<(String, String), (usize, usize)> = HashMap::new();
        for (gi, group) in groups.iter().enumerate() {
            for (mi, m) in group.models.iter().enumerate() {
                model_index
                    .entry((group.entry_id.clone(), m.id.clone()))
                    .or_insert((gi, mi));
            }
        }

        HeaderProjection {
            key,
            groups,
            rail,
            selected_rail,
            counts,
            pinned_set,
            pinned_by_entry,
            pinned_rows,
            pane_group_idx,
            pane_refreshing,
            render_rows,
            flat_rows,
            flat_keys,
            flat_index,
            model_index,
            all_overflow,
        }
    }

    /// Effort choices for the selected bot's current model, from the
    /// cached live model list (never a static list): the entry matching
    /// the bot's provider+preset, its model info, and that info's
    /// supported efforts. None hides the row: no such entry/model in
    /// the cache (pinned synthetic current model included) or an empty
    /// effort list. The effective selection is the stored effort —
    /// the draft mirrored from provider_config.acp_effort on bot
    /// select, which is also what chip picks update while a commit is
    /// in flight — when the model still supports it; otherwise the
    /// model's default effort. That fallback matches what backends
    /// apply for an unset effort (the session/provider default), so
    /// the shown chip never contradicts the applied value.
    /// Whether the bot-panel draft (provider/preset/model) has moved away
    /// from the saved profile: after a header pick the draft is the model
    /// being configured and the effort row must follow it, not the profile
    /// the server has not echoed back yet.
    fn header_draft_differs(&self) -> bool {
        let Some(profile) = self.selected_bot_profile() else {
            return false;
        };
        let preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        self.bot_edit.provider != profile.provider
            || self.bot_edit.acp_preset != preset
            || self.bot_edit.model != profile.model
    }

    pub fn header_effort(&self) -> Option<HeaderEffort> {
        if self.header_draft_differs() {
            return self.draft_effort_choices();
        }
        let profile = self.selected_bot_profile()?;
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let entry_id = self.entry_id_for_model(profile.provider, current_preset, &profile.model)?;
        let info = self
            .provider_models
            .get(&entry_id)?
            .iter()
            .find(|m| m.id == profile.model)?;
        if info.supported_efforts.is_empty() {
            return None;
        }
        let draft = self.bot_edit.acp_effort.trim();
        let stored = if !draft.is_empty() {
            draft.to_string()
        } else {
            profile
                .provider_config
                .as_ref()
                .and_then(|c| c.acp_effort.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_default()
                .to_string()
        };
        let selected = if !stored.is_empty() && info.supported_efforts.iter().any(|e| e == &stored)
        {
            Some(stored)
        } else {
            info.default_effort
                .clone()
                .filter(|d| info.supported_efforts.iter().any(|e| e == d))
        };
        Some(HeaderEffort {
            supported: info.supported_efforts.clone(),
            // Nothing effectively selected (unset, or a stored level the
            // model no longer supports) reads as the provider default.
            uses_default: selected.is_none(),
            selected,
        })
    }

    /// Clear the stored effort: the pick becomes the provider/session
    /// default again (the "Varsayılan" chip). Draft, panel field edit
    /// and effort memory follow, then an immediate config commit.
    pub fn select_header_effort_default(&mut self) {
        if self.header_draft_differs() {
            self.select_draft_effort_default();
            return;
        }
        if let Some(p) = self.selected_bot_profile().cloned() {
            let preset = p.provider_config.clone().unwrap_or_default().acp_preset;
            if let Some(entry_id) = self.entry_id_for_model(p.provider, preset, &p.model) {
                self.header_effort_memory
                    .remove(&format!("{entry_id}:{}", p.model));
                self.persist_header_extra_prefs();
            }
        }
        self.bot_edit.acp_effort.clear();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort")) {
                edit.text.clear();
                edit.anchor = 0;
                edit.focus = 0;
            }
        }
        self.commit_provider_config();
    }

    /// Apply an effort chip pick: draft sync (the panel's Efor field
    /// edit kept in step) and an immediate provider-config commit.
    /// The menu stays open; unsupported levels are ignored.
    pub fn select_header_effort(&mut self, effort: &str) {
        if self.header_draft_differs() {
            self.select_draft_effort(effort);
            return;
        }
        let Some(current) = self.header_effort() else {
            return;
        };
        if !current.supported.iter().any(|e| e == effort) {
            return;
        }
        if let Some(p) = self.selected_bot_profile().cloned() {
            let preset = p.provider_config.clone().unwrap_or_default().acp_preset;
            if let Some(entry_id) = self.entry_id_for_model(p.provider, preset, &p.model) {
                let model = p.model.clone();
                self.record_effort_memory(&entry_id, &model, effort);
            }
        }
        self.bot_edit.acp_effort = effort.to_string();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort")) {
                edit.text = effort.to_string();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        }
        self.commit_provider_config();
    }

    /// Catalog entry that owns a model for a provider+preset: among matching
    /// entries, the first whose cache holds it with levels, else the first
    /// holding it, else the first match. A plain find-by-provider is wrong
    /// when two entries share a preset: the first may hold no list for it.
    fn draft_entry_id_for_model(&self, model_id: &str) -> Option<String> {
        self.entry_id_for_model(self.bot_edit.provider, self.bot_edit.acp_preset, model_id)
    }

    /// Catalog entry that owns a model for a given provider+preset: among the
    /// matching entries, the first whose cache holds the model with levels,
    /// else the first holding it at all, else the first match.
    pub(crate) fn entry_id_for_model(
        &self,
        provider: ProviderKind,
        preset: Option<AcpPreset>,
        model_id: &str,
    ) -> Option<String> {
        let matching: Vec<&ProviderCatalogEntry> = self
            .providers
            .iter()
            .filter(|e| e.provider == provider && e.acp_preset == preset)
            .collect();
        let has_model = |e: &ProviderCatalogEntry, with_efforts: bool| {
            self.provider_models.get(&e.id).is_some_and(|models| {
                models
                    .iter()
                    .any(|m| m.id == model_id && (!with_efforts || !m.supported_efforts.is_empty()))
            })
        };
        matching
            .iter()
            .find(|e| has_model(e, true))
            .or_else(|| matching.iter().find(|e| has_model(e, false)))
            .or_else(|| matching.first())
            .map(|e| e.id.clone())
    }

    /// Effort choices for the panel's drafted model (bot_edit), from the
    /// cached live list of the owning catalog entry, then the bot panel's
    /// own load cache. Same selection rule as header_effort: the draft
    /// value when supported, else the model's default.
    pub fn draft_effort_choices(&self) -> Option<HeaderEffort> {
        // Catalog cache first, then the bot panel's own "bot:{id}"
        // load cache — including when no catalog entry matches the
        // draft provider (the bot cache must not be unreachable).
        let model_id = self.bot_edit.model.trim();
        let entry_id = self.draft_entry_id_for_model(model_id);
        let catalog_info = entry_id
            .as_deref()
            .and_then(|id| self.provider_models.get(id))
            .and_then(|models| models.iter().find(|m| m.id == model_id));
        let bot_info = self.selected_bot.as_deref().and_then(|bot_id| {
            self.provider_models
                .get(&format!("bot:{bot_id}"))
                .and_then(|models| models.iter().find(|m| m.id == model_id))
        });
        // A level-less catalog record must not shadow a levelled bot-panel
        // record for the same model (and vice versa): prefer whichever
        // carries levels, then either record.
        let info = catalog_info
            .filter(|m| !m.supported_efforts.is_empty())
            .or_else(|| bot_info.filter(|m| !m.supported_efforts.is_empty()))
            .or(catalog_info)
            .or(bot_info)?;
        if info.supported_efforts.is_empty() {
            return None;
        }
        let stored = self.bot_edit.acp_effort.trim().to_string();
        let selected = if !stored.is_empty() && info.supported_efforts.iter().any(|e| e == &stored)
        {
            Some(stored)
        } else {
            info.default_effort
                .clone()
                .filter(|d| info.supported_efforts.iter().any(|e| e == d))
        };
        Some(HeaderEffort {
            supported: info.supported_efforts.clone(),
            // Nothing effectively selected (unset, or a stored level the
            // model no longer supports) reads as the provider default.
            uses_default: selected.is_none(),
            selected,
        })
    }

    /// Panel effort chip pick: same contract as select_header_effort
    /// (draft sync + panel field edit in step + immediate commit),
    /// against the drafted model. Unsupported levels are ignored.
    pub fn select_draft_effort(&mut self, effort: &str) {
        let Some(current) = self.draft_effort_choices() else {
            return;
        };
        if !current.supported.iter().any(|e| e == effort) {
            return;
        }
        // Memory keys on the owning entry; a model only the bot-panel cache
        // knows keys on that cache, so the remembered level survives until
        // the catalog list lands.
        let model = self.bot_edit.model.trim().to_string();
        let memory_key = self
            .draft_entry_id_for_model(&model)
            .unwrap_or_else(|| format!("bot:{}", self.selected_bot.as_deref().unwrap_or_default()));
        self.record_effort_memory(&memory_key, &model, effort);
        self.bot_edit.acp_effort = effort.to_string();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort")) {
                edit.text = effort.to_string();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        }
        self.commit_provider_config();
    }

    /// Panel counterpart of select_header_effort_default: clear the
    /// drafted effort (and its memory) so the provider default applies.
    pub fn select_draft_effort_default(&mut self) {
        if let Some(entry_id) = self.draft_entry_id_for_model(self.bot_edit.model.trim()) {
            let model = self.bot_edit.model.trim().to_string();
            self.header_effort_memory
                .remove(&format!("{entry_id}:{model}"));
            self.persist_header_extra_prefs();
        }
        self.bot_edit.acp_effort.clear();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort")) {
                edit.text.clear();
                edit.anchor = 0;
                edit.focus = 0;
            }
        }
        self.commit_provider_config();
    }

    /// Effort to store for `model_id` from a cached live model list:
    /// the model's default effort (cleared when the list has no usable
    /// default) so the applied value never contradicts the menu row.
    /// None — model missing from the cache or an empty effort list —
    /// leaves the stored effort untouched.
    fn cached_model_default_effort(&self, cache_key: &str, model_id: &str) -> Option<String> {
        self.provider_models
            .get(cache_key)
            .and_then(|models| models.iter().find(|m| m.id == model_id))
            .filter(|m| !m.supported_efforts.is_empty())
            .map(|m| {
                // A previously picked effort for this exact model wins
                // over its default; unsupported memories are ignored.
                if let Some(memory) = self
                    .header_effort_memory
                    .get(&format!("{cache_key}:{model_id}"))
                {
                    if m.supported_efforts.iter().any(|e| e == memory) {
                        return memory.clone();
                    }
                }
                m.default_effort
                    .clone()
                    .filter(|d| m.supported_efforts.iter().any(|e| e == d))
                    .unwrap_or_default()
            })
    }

    /// Same lookup against the draft's provider: the matching catalog
    /// entry's cached list first, then the bot panel's own load cache
    /// ("bot:{id}"), so a panel pick and a header pick land on the same
    /// stored effort.
    pub(super) fn draft_model_default_effort(&self, model_id: &str) -> Option<String> {
        if let Some(entry_id) = self.draft_entry_id_for_model(model_id) {
            if let Some(effort) = self.cached_model_default_effort(&entry_id, model_id) {
                return Some(effort);
            }
        }
        let bot_key = self.selected_bot.as_ref().map(|id| format!("bot:{id}"))?;
        self.cached_model_default_effort(&bot_key, model_id)
    }

    /// Apply a menu pick to the selected bot: draft sync (provider,
    /// preset, model; the panel's model field edit kept in step), a
    /// provider-config commit first when the provider/preset changes (the
    /// bot panel's select_provider order), then one UpdateBot with
    /// provider+model (+ the target card's catalog base whenever the
    /// rail changes, same-kind cards included). Picking the already-active
    /// model on the already-current card only closes.
    /// Picking a model that carries reasoning levels keeps the menu open:
    /// the level pick is the second half of the same choice, and the effort
    /// row below the panes now targets the drafted model.
    pub fn select_header_model(&mut self, entry_id: &str, model_id: &str) {
        // Every pick starts a fresh probe story: a stale probe from an
        // earlier pick must never resolve into this one.
        self.clear_header_effort_probe();
        let Some(entry) = self.providers.iter().find(|p| p.id == entry_id).cloned() else {
            return;
        };
        let Some(profile) = self.selected_bot_profile().cloned() else {
            return;
        };
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let provider_changed =
            profile.provider != entry.provider || current_preset != entry.acp_preset;
        // Rail identity decides the route, not kind+preset alone: the
        // OpenAiCompat cards share one kind+preset, so picking across
        // them is a route change even though the kind stays put — the
        // target card's catalog base must be written (B1), in the merged
        // pane by the picked model's own source entry.
        let current_entry_id = self.selected_bot_current_entry_id();
        let card_changed = current_entry_id.as_deref() != Some(entry.id.as_str());
        let route_changed = provider_changed || card_changed;
        if !route_changed && profile.model == model_id {
            self.header_model_menu_open = false;
            self.clear_header_effort_probe();
            return;
        }
        self.record_header_recent(entry_id, model_id);
        // The new model's cached effort list decides the stored effort
        // (see cached_model_default_effort). Known level-less models (and
        // non-ACP cache misses) clear a stale level below; an ACP cache
        // miss stays unknown until its probe resolves.
        let effort_apply = self
            .cached_model_default_effort(entry_id, model_id)
            .or_else(|| self.cached_model_default_effort(&format!("bot:{}", profile.id), model_id));
        self.bot_edit.provider = entry.provider;
        self.bot_edit.acp_preset = entry.acp_preset;
        self.bot_edit.model = model_id.to_string();
        let mut effort_cleared = false;
        if let Some(effort) = &effort_apply {
            self.bot_edit.acp_effort = effort.clone();
        } else {
            let cached = self
                .provider_models
                .get(entry_id)
                .and_then(|ms| ms.iter().find(|m| m.id == model_id))
                .or_else(|| {
                    self.provider_models
                        .get(&format!("bot:{}", profile.id))
                        .and_then(|ms| ms.iter().find(|m| m.id == model_id))
                });
            let unknown_acp = entry.provider == ProviderKind::AcpExternal && cached.is_none();
            if !unknown_acp && !self.bot_edit.acp_effort.is_empty() {
                self.bot_edit.acp_effort.clear();
                effort_cleared = true;
            }
        }
        let bot_id = profile.id.clone();
        if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:model")) {
            edit.text = model_id.to_string();
            let end = edit.text.len();
            edit.anchor = end;
            edit.focus = end;
        }
        if let Some(effort) = &effort_apply {
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort")) {
                edit.text = effort.clone();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        } else if effort_cleared {
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort")) {
                edit.text.clear();
                edit.anchor = 0;
                edit.focus = 0;
            }
        }
        if provider_changed || effort_apply.is_some() || effort_cleared {
            self.commit_provider_config();
        }
        // B1: when the header pick changes rail (kind, preset, or the
        // same-kind card — see route_changed above), persist the target
        // card's catalog default base unconditionally, so chat-time
        // resolution matches the models list path (B2). Same-card picks
        // keep the bot's base untouched (a custom endpoint survives
        // model switches inside its own entry).
        let catalog_base = entry.default_base_url.clone().unwrap_or_default();
        if route_changed {
            self.bot_edit.base_url = catalog_base.clone();
            if let Some(edit) = self.form_edits.get_mut(&format!("bot:{bot_id}:base_url")) {
                edit.text = catalog_base.clone();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        }
        self.commit_bot_update(
            "model",
            UpdateBotRequest {
                provider: provider_changed.then_some(entry.provider),
                model: Some(model_id.to_string()),
                base_url: route_changed.then_some(catalog_base),
                ..Default::default()
            },
        );
        // Stay open on the picked provider with the cursor on the picked
        // row, so the level chips under the panes are the next click. ACP
        // lists only carry levels for the model the daemon probed (the
        // bot's previous one), so an ACP pick without cached levels is
        // unknown rather than level-less: probe this model, then decide.
        let known_levels = self.draft_effort_choices().is_some();
        let probe_levels = !known_levels && entry.provider == ProviderKind::AcpExternal;
        if known_levels || probe_levels {
            self.header_model_menu_open = true;
            self.header_rail_focus = Some(product_primary_id(&entry.id).to_string());
            self.header_model_selected = self.header_flat_index_of(entry_id, model_id).unwrap_or(0);
            if probe_levels {
                self.header_model_effort_probe = Some((entry.id.clone(), model_id.to_string()));
                self.header_model_effort_probe_sent = false;
                self.header_model_effort_probe_since_ms = super::helpers::epoch_ms();
                self.queue_header_effort_probe(&entry.id, model_id);
            }
        } else {
            self.header_model_menu_open = false;
            self.clear_header_effort_probe();
        }
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    use crate::state::AppState;
    use kumo_proto::ProviderModelInfo;

    /// Two available OpenAiCompat entries sharing the demo bot's
    /// kind+preset (rail-resolved current is the first, bench-a, only)
    /// with `n` synthetic models each. Demo pins,
    /// recents and cached lists are reset to the pre-menu baseline.
    fn two_provider_state(models_a: usize, models_b: usize) -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        let template = s
            .providers
            .iter()
            .find(|e| e.id == "open_ai_compat")
            .expect("demo entry")
            .clone();
        let mut a = template.clone();
        a.id = "bench-a".to_string();
        a.label = "BenchA".to_string();
        a.available = true;
        let mut b = template;
        b.id = "bench-b".to_string();
        b.label = "BenchB".to_string();
        b.available = true;
        s.providers = vec![a, b];
        s.providers_loaded = true;
        s.providers_loading = false;
        s.providers_error = None;
        s.header_pinned_models.clear();
        s.header_recents.clear();
        s.provider_models.clear();
        let mk = |prefix: &str, n: usize| -> Vec<ProviderModelInfo> {
            (0..n)
                .map(|i| ProviderModelInfo {
                    id: format!("{prefix}/model-{i}"),
                    ..Default::default()
                })
                .collect()
        };
        s.provider_models
            .insert("bench-a".to_string(), mk("bench-a", models_a));
        s.provider_models
            .insert("bench-b".to_string(), mk("bench-b", models_b));
        s
    }

    #[test]
    fn projection_cache_hit_skips_rebuild_and_invalidation_rebuilds_once() {
        let mut s = two_provider_state(3, 2);
        let p1 = s.header_projection();
        let v1 = s.header_projection_version_now();
        let p2 = s.header_projection();
        assert!(
            std::sync::Arc::ptr_eq(&p1, &p2),
            "second call reuses the projection"
        );
        assert_eq!(v1, s.header_projection_version_now(), "no rebuild, no bump");

        // A landed list (written outside header methods, as events.rs
        // does) moves the content stamp and rebuilds exactly once.
        s.provider_models
            .get_mut("bench-a")
            .unwrap()
            .push(ProviderModelInfo {
                id: "bench-a/model-99".to_string(),
                ..Default::default()
            });
        let p3 = s.header_projection();
        assert!(!std::sync::Arc::ptr_eq(&p1, &p3), "stamp moved: rebuilt");
        assert_eq!(s.header_projection_version_now(), v1 + 1);
        assert!(
            p3.flat_rows.iter().any(|(_, m)| m == "bench-a/model-99"),
            "the new row is listed"
        );
        let p4 = s.header_projection();
        assert!(std::sync::Arc::ptr_eq(&p3, &p4), "then it is cached again");
    }

    #[test]
    fn pin_lookup_agrees_with_projection_set() {
        let mut s = two_provider_state(3, 0);
        assert!(!s.is_header_pinned("bench-a", "bench-a/model-1"));
        s.toggle_header_pinned_model("bench-a", "bench-a/model-1");
        assert!(s.is_header_pinned("bench-a", "bench-a/model-1"));
        let proj = s.header_projection();
        assert!(proj
            .pinned_set
            .contains(&("bench-a".to_string(), "bench-a/model-1".to_string())));
        assert!(proj
            .pinned_by_entry
            .get("bench-a")
            .is_some_and(|set| set.contains("bench-a/model-1")));
        drop(proj);
        s.toggle_header_pinned_model("bench-a", "bench-a/model-1");
        assert!(!s.is_header_pinned("bench-a", "bench-a/model-1"));
    }

    #[test]
    fn all_results_pane_caps_at_limit_with_overflow_row() {
        let mut s = two_provider_state(40, 40);
        s.header_model_query = "model-".to_string();
        let proj = s.header_projection();
        let all_count = proj
            .rail
            .iter()
            .find(|e| e.id == ALL_RAIL_ID)
            .expect("all-results rail row")
            .count;
        assert!(
            all_count > HEADER_ALL_PANE_LIMIT,
            "fixture exceeds the cap: {all_count}"
        );
        assert_eq!(proj.flat_rows.len(), HEADER_ALL_PANE_LIMIT);
        assert_eq!(proj.all_overflow, all_count - HEADER_ALL_PANE_LIMIT);
        assert!(
            matches!(proj.render_rows.last(), Some(PickerRow::Overflow { hidden, .. }) if *hidden == proj.all_overflow),
            "the fold row closes the pane"
        );
    }

    #[test]
    fn debounce_drives_the_projection_key() {
        let mut s = two_provider_state(2, 0);
        s.last_poll_secs = 10.0;
        let p1 = s.header_projection();
        let v1 = s.header_projection_version_now();

        // Typed text waits: same stamp, same projection.
        s.header_model_pending_query = Some("model-1".to_string());
        s.header_model_pending_since_poll = s.last_poll_secs;
        let p2 = s.header_projection();
        assert!(
            std::sync::Arc::ptr_eq(&p1, &p2),
            "pending query is not due yet"
        );

        // Past the deadline the effective query flips and rebuilds once.
        s.last_poll_secs += 1.0;
        assert_eq!(s.header_effective_model_query(), "model-1");
        let p3 = s.header_projection();
        assert!(!std::sync::Arc::ptr_eq(&p1, &p3), "due query rebuilds");
        assert_eq!(s.header_projection_version_now(), v1 + 1);

        // The keyboard path settles it into the applied field; the same
        // effective query then hits the cache instead of rebuilding.
        s.header_model_move(true);
        assert_eq!(s.header_model_query, "model-1");
        assert!(s.header_model_pending_query.is_none());
        let p4 = s.header_projection();
        assert!(std::sync::Arc::ptr_eq(&p3, &p4), "same query, no rebuild");
    }

    #[test]
    fn virtual_render_space_carries_group_heads_in_flat_order() {
        let mut s = two_provider_state(3, 2);
        s.header_model_query = "model-".to_string();
        let proj = s.header_projection();
        let kinds: Vec<&str> = proj
            .render_rows
            .iter()
            .map(|r| match r {
                PickerRow::GroupHead { .. } => "head",
                PickerRow::Model { .. } => "model",
                _ => "other",
            })
            .collect();
        // Only the current group (bench-a, rail-resolved) leads with the
        // synthetic current-model pin ("demo-model" matches "model-")
        // ahead of its live rows; bench-b lists its live rows only.
        assert_eq!(
            kinds,
            vec!["head", "model", "model", "model", "model", "head", "model", "model"]
        );

        // Render model order and flat (keyboard) order are one walk.
        let render_ids: Vec<(String, String)> = proj
            .render_rows
            .iter()
            .filter_map(|r| match r {
                PickerRow::Model {
                    entry_id, model_id, ..
                } => Some((entry_id.clone(), model_id.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(render_ids, proj.flat_rows);
        for (i, row) in proj.render_rows.iter().enumerate() {
            if let PickerRow::Model { key, flat_idx, .. } = row {
                assert_eq!(proj.flat_keys[*flat_idx], *key, "row {i} key agrees");
            }
        }
        assert_eq!(
            s.header_flat_index_of("bench-b", "bench-b/model-1"),
            Some(5),
            "second group's rows continue the flat walk"
        );
    }

    #[test]
    fn recents_section_lists_under_pins_and_hides_while_searching() {
        let mut s = two_provider_state(3, 0);
        s.toggle_header_pinned_model("bench-a", "bench-a/model-0");
        s.header_recents = vec![("bench-a".to_string(), "bench-a/model-2".to_string())];
        s.header_rail_focus = Some(PINNED_RAIL_ID.to_string());

        let proj = s.header_projection();
        assert!(proj.render_rows.iter().any(|r| matches!(
            r,
            PickerRow::SectionHead { label, .. } if label == "Son kullanılanlar"
        )));
        assert!(
            proj.flat_rows
                .iter()
                .any(|pair| pair == &("bench-a".to_string(), "bench-a/model-2".to_string())),
            "the recent is keyboard-reachable in the pinned pane"
        );
        drop(proj);

        s.header_model_query = "model-".to_string();
        let proj = s.header_projection();
        assert!(
            !proj
                .render_rows
                .iter()
                .any(|r| matches!(r, PickerRow::SectionHead { .. })),
            "searching hides the recents section"
        );
    }

    /// Demo state whose selected bot runs an ACP model cached without
    /// levels ("oc-plain" on the synthetic "acp-oc" entry).
    fn acp_selected_state(with_levels: bool) -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        let mut entry = s
            .providers
            .iter()
            .find(|e| e.id == "open_ai_compat")
            .expect("demo entry")
            .clone();
        entry.id = "acp-oc".to_string();
        entry.label = "OpenCode".to_string();
        entry.provider = ProviderKind::AcpExternal;
        entry.acp_preset = None;
        entry.available = true;
        s.providers = vec![entry];
        s.providers_loaded = true;
        s.providers_loading = false;
        s.providers_error = None;
        s.header_pinned_models.clear();
        s.header_recents.clear();
        s.provider_models.clear();
        s.provider_models.insert(
            "acp-oc".to_string(),
            vec![ProviderModelInfo {
                id: "oc-plain".to_string(),
                supported_efforts: if with_levels {
                    vec!["low".to_string()]
                } else {
                    Vec::new()
                },
                ..Default::default()
            }],
        );
        let bot_id = s.selected_bot.clone().expect("demo bot selected");
        if let Some(bot) = s.bots.iter_mut().find(|b| b.id == bot_id) {
            bot.provider = ProviderKind::AcpExternal;
            bot.model = "oc-plain".to_string();
            bot.provider_config = None;
        }
        s
    }

    #[test]
    fn menu_open_prefetches_selected_model_levels_when_cache_has_none() {
        let mut s = acp_selected_state(false);
        // Fresh list: the ordinary queue skips it, so only the prefetch
        // can warm the selected model's levels before a pick.
        s.stamp_provider_models_fetched("acp-oc");
        s.toggle_header_model_menu();
        assert!(s.header_model_menu_open);
        assert!(
            s.provider_busy_label("acp-oc").is_some(),
            "menu open queues the effort prefetch load"
        );
        assert!(
            s.header_model_effort_probe.is_none(),
            "a prefetch must not arm a pick probe"
        );
    }

    #[test]
    fn menu_open_prefetch_skips_when_levels_already_cached() {
        let mut s = acp_selected_state(true);
        s.stamp_provider_models_fetched("acp-oc");
        s.toggle_header_model_menu();
        assert!(
            s.provider_busy_label("acp-oc").is_none(),
            "cached levels need no prefetch load"
        );
    }

    /// Kilo pair state: the gateway entry ("kilocode", OpenAiCompat) and
    /// its CLI twin ("acp_kilocode", AcpExternal/KiloCode), both available,
    /// with overlapping model ids in the two caches so a pick proves which
    /// source it routed through. The demo bot runs Anthropic, so neither
    /// member reads as current and no synthetic current-model pin joins.
    fn kilo_pair_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        let template = s
            .providers
            .iter()
            .find(|e| e.id == "open_ai_compat")
            .expect("demo entry")
            .clone();
        let mut api = template.clone();
        api.id = "kilocode".to_string();
        api.label = "Kilo Code Gateway (API Key)".to_string();
        api.provider = ProviderKind::OpenAiCompat;
        api.acp_preset = None;
        api.available = true;
        api.default_base_url = Some("https://gateway.example/v1".to_string());
        let mut cli = template;
        cli.id = "acp_kilocode".to_string();
        cli.label = "Kilo Code CLI (ACP)".to_string();
        cli.provider = ProviderKind::AcpExternal;
        cli.acp_preset = Some(AcpPreset::KiloCode);
        cli.available = true;
        cli.default_base_url = None;
        s.providers = vec![api, cli];
        s.providers_loaded = true;
        s.providers_loading = false;
        s.providers_error = None;
        s.header_pinned_models.clear();
        s.header_recents.clear();
        s.header_custom_models.clear();
        s.header_visible_models.clear();
        s.provider_models.clear();
        let info = |id: &str| ProviderModelInfo {
            id: id.to_string(),
            ..Default::default()
        };
        s.provider_models.insert(
            "kilocode".to_string(),
            vec![info("kilo/gpt-x"), info("kilo/claude-y")],
        );
        s.provider_models.insert(
            "acp_kilocode".to_string(),
            vec![info("kilo-cli/auto"), info("kilo/gpt-x")],
        );
        let bot_id = s.selected_bot.clone().expect("demo bot selected");
        if let Some(bot) = s.bots.iter_mut().find(|b| b.id == bot_id) {
            bot.provider = ProviderKind::Anthropic;
            bot.model = "demo-model".to_string();
            bot.provider_config = None;
        }
        s
    }

    fn owned_rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|(e, m)| (e.to_string(), m.to_string()))
            .collect()
    }

    /// Same-kind state: two OpenAiCompat cards with distinct catalog
    /// bases. The demo bot runs OpenAiCompat with a CUSTOM base (matching
    /// neither card) and model "gpt-old", cached only under the first
    /// card — so rail-resolved current is that first card, exactly one.
    fn same_kind_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        let template = s
            .providers
            .iter()
            .find(|e| e.id == "open_ai_compat")
            .expect("demo entry")
            .clone();
        let mut a = template.clone();
        a.id = "openai-compat".to_string();
        a.label = "OpenAI".to_string();
        a.provider = ProviderKind::OpenAiCompat;
        a.acp_preset = None;
        a.available = true;
        a.default_base_url = Some("https://api.openai.example/v1".to_string());
        let mut b = template;
        b.id = "openrouter".to_string();
        b.label = "OpenRouter".to_string();
        b.provider = ProviderKind::OpenAiCompat;
        b.acp_preset = None;
        b.available = true;
        b.default_base_url = Some("https://openrouter.example/api/v1".to_string());
        s.providers = vec![a, b];
        s.providers_loaded = true;
        s.providers_loading = false;
        s.providers_error = None;
        s.header_pinned_models.clear();
        s.header_recents.clear();
        s.header_custom_models.clear();
        s.header_visible_models.clear();
        s.provider_models.clear();
        let info = |id: &str| ProviderModelInfo {
            id: id.to_string(),
            ..Default::default()
        };
        s.provider_models.insert(
            "openai-compat".to_string(),
            vec![info("gpt-old"), info("gpt-new")],
        );
        s.provider_models
            .insert("openrouter".to_string(), vec![info("or-model")]);
        let bot_id = s.selected_bot.clone().expect("demo bot selected");
        if let Some(bot) = s.bots.iter_mut().find(|b| b.id == bot_id) {
            bot.provider = ProviderKind::OpenAiCompat;
            bot.provider_config = None;
            bot.model = "gpt-old".to_string();
            bot.base_url = Some("https://bot-custom.example/v1".to_string());
        }
        s
    }

    #[test]
    fn same_kind_current_is_one_rail_by_base_then_cache() {
        let s = same_kind_state();
        let proj = s.header_projection();
        let a = proj
            .groups
            .iter()
            .find(|g| g.entry_id == "openai-compat")
            .unwrap();
        let b = proj
            .groups
            .iter()
            .find(|g| g.entry_id == "openrouter")
            .unwrap();
        assert!(a.is_current, "the bot's own card is current");
        assert!(!b.is_current, "a same-kind sibling is not current");
        let currents = proj.rail.iter().filter(|e| e.is_current).count();
        assert_eq!(currents, 1, "exactly one current rail row");
        drop(proj);

        // A catalog base wins over the cache fallback: pointing the bot
        // at the openrouter base makes that card current even though
        // its model cache sits under the other card.
        let mut s = same_kind_state();
        let bot_id = s.selected_bot.clone().expect("demo bot selected");
        if let Some(bot) = s.bots.iter_mut().find(|b| b.id == bot_id) {
            bot.base_url = Some("https://openrouter.example/api/v1/".to_string());
        }
        assert_eq!(
            s.selected_bot_current_entry_id().as_deref(),
            Some("openrouter"),
            "trailing-slash-insensitive base identity"
        );
    }

    #[test]
    fn same_kind_pick_writes_target_catalog_base() {
        let mut s = same_kind_state();
        s.select_header_model("openrouter", "or-model");
        assert_eq!(s.bot_edit.provider, ProviderKind::OpenAiCompat);
        assert_eq!(s.bot_edit.acp_preset, None);
        assert_eq!(s.bot_edit.model, "or-model");
        assert_eq!(
            s.bot_edit.base_url, "https://openrouter.example/api/v1",
            "intra-kind card switch persists the target card's base (B1)"
        );
        assert_eq!(
            s.bot_edit.bot_pending_field.as_deref(),
            Some("model"),
            "the model commit carrying the base was sent"
        );
    }

    #[test]
    fn same_kind_loads_only_current_uses_bot_base() {
        let mut s = same_kind_state();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        s.cmd_tx = Some(tx);
        s.toggle_header_model_menu();
        let mut loads: Vec<(String, Option<String>, bool)> = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            if let UiCommand::LoadProviderModels {
                rail_id,
                base_url,
                bot_id,
                ..
            } = cmd
            {
                loads.push((rail_id, base_url, bot_id.is_some()));
            }
        }
        assert!(
            loads.contains(&(
                "openai-compat".to_string(),
                Some("https://bot-custom.example/v1".to_string()),
                true
            )),
            "the current card loads through the bot base/key: {loads:?}"
        );
        assert!(
            loads.contains(&(
                "openrouter".to_string(),
                Some("https://openrouter.example/api/v1".to_string()),
                false
            )),
            "a same-kind sibling loads through its own catalog base: {loads:?}"
        );
    }

    #[test]
    fn merged_product_rail_is_one_row_with_combined_count() {
        let s = kilo_pair_state();
        let proj = s.header_projection();
        assert_eq!(proj.rail.len(), 1, "one row for the whole product");
        assert_eq!(proj.rail[0].id, "kilocode");
        assert_eq!(proj.rail[0].label, "Kilo Code");
        assert_eq!(proj.rail[0].count, 4, "gateway + CLI models in one count");
        assert_eq!(proj.counts, (4, 1), "the count line speaks products");
    }

    #[test]
    fn merged_pane_keeps_per_source_route_and_tag() {
        let mut s = kilo_pair_state();
        // A focus naming the CLI twin (stored before the merge, or the
        // bot's own CLI entry) resolves onto the one product row.
        s.header_rail_focus = Some("acp_kilocode".to_string());
        let proj = s.header_projection();
        assert_eq!(
            proj.flat_rows,
            owned_rows(&[
                ("kilocode", "kilo/gpt-x"),
                ("kilocode", "kilo/claude-y"),
                ("acp_kilocode", "kilo-cli/auto"),
                ("acp_kilocode", "kilo/gpt-x"),
            ]),
            "API member first, then CLI; entry ids stay per-source"
        );
        let sources: Vec<Option<&str>> = proj
            .render_rows
            .iter()
            .filter_map(|r| match r {
                PickerRow::Model { source, .. } => Some(*source),
                _ => None,
            })
            .collect();
        assert_eq!(
            sources,
            vec![Some("Gateway"), Some("Gateway"), Some("CLI"), Some("CLI")]
        );
        drop(proj);

        // The CLI pick writes the ACP route even for a model id the
        // gateway list also carries.
        s.select_header_model("acp_kilocode", "kilo/gpt-x");
        assert_eq!(s.bot_edit.provider, ProviderKind::AcpExternal);
        assert_eq!(s.bot_edit.acp_preset, Some(AcpPreset::KiloCode));
        assert_eq!(s.bot_edit.model, "kilo/gpt-x");

        // The gateway pick writes OpenAiCompat plus the catalog base.
        s.select_header_model("kilocode", "kilo/gpt-x");
        assert_eq!(s.bot_edit.provider, ProviderKind::OpenAiCompat);
        assert_eq!(s.bot_edit.acp_preset, None);
        assert_eq!(s.bot_edit.base_url, "https://gateway.example/v1");
        assert_eq!(s.bot_edit.model, "kilo/gpt-x");
    }

    #[test]
    fn merged_rail_survives_when_only_cli_member_available() {
        let mut s = kilo_pair_state();
        s.providers[0].available = false;
        let proj = s.header_projection();
        assert_eq!(proj.rail.len(), 1);
        assert_eq!(proj.rail[0].id, "kilocode");
        assert_eq!(proj.rail[0].label, "Kilo Code");
        assert_eq!(proj.rail[0].count, 2);
        assert_eq!(
            proj.flat_rows,
            owned_rows(&[
                ("acp_kilocode", "kilo-cli/auto"),
                ("acp_kilocode", "kilo/gpt-x")
            ])
        );
    }

    #[test]
    fn merged_product_shares_one_head_in_all_results() {
        let mut s = kilo_pair_state();
        let mut bench = s.providers[0].clone();
        bench.id = "bench-c".to_string();
        bench.label = "BenchC".to_string();
        bench.default_base_url = None;
        s.providers.push(bench);
        s.provider_models.insert(
            "bench-c".to_string(),
            vec![ProviderModelInfo {
                id: "kilo/gpt-z".to_string(),
                ..Default::default()
            }],
        );
        s.header_model_query = "kilo/gpt".to_string();
        let proj = s.header_projection();
        let heads: Vec<(&str, usize)> = proj
            .render_rows
            .iter()
            .filter_map(|r| match r {
                PickerRow::GroupHead { label, count, .. } => Some((label.as_str(), *count)),
                _ => None,
            })
            .collect();
        assert_eq!(heads, vec![("Kilo Code", 2), ("BenchC", 1)]);
        assert!(
            proj.flat_rows
                .contains(&("kilocode".to_string(), "kilo/gpt-x".to_string())),
            "gateway row survives the shared head"
        );
        assert!(
            proj.flat_rows
                .contains(&("acp_kilocode".to_string(), "kilo/gpt-x".to_string())),
            "CLI row survives under the same head"
        );
    }

    #[test]
    fn pane_error_strip_speaks_above_a_cached_list() {
        let mut s = two_provider_state(3, 2);
        s.provider_errors.insert(
            "bench-a".to_string(),
            "Bağlantı zaman aşımına uğradı.".to_string(),
        );
        s.header_rail_focus = Some("bench-a".to_string());
        let proj = s.header_projection();
        let strip_pos = proj
            .render_rows
            .iter()
            .position(|r| {
                matches!(
                    r,
                    PickerRow::StateLine {
                        kind: PickerStateKind::Error,
                        ..
                    }
                )
            })
            .expect("the refresh failure gets its strip even with cached models");
        let strip_text = match &proj.render_rows[strip_pos] {
            PickerRow::StateLine { text, .. } => text.clone(),
            _ => unreachable!(),
        };
        assert_eq!(strip_text, "Bağlantı zaman aşımına uğradı.");
        let first_model_pos = proj
            .render_rows
            .iter()
            .position(|r| matches!(r, PickerRow::Model { .. }))
            .expect("cached models stay listed");
        assert!(
            strip_pos < first_model_pos,
            "the strip speaks before the rows it failed to refresh"
        );
        // bench-a is the current entry, so the demo bot's model joins
        // its three cached rows as the synthetic current-model pin;
        // the strip itself is render-only and never enters flat_rows.
        assert_eq!(
            proj.flat_rows
                .iter()
                .filter(|(_, model)| model.starts_with("bench-a/model-"))
                .count(),
            3,
            "the cached rows stay pickable under the strip"
        );
        assert_eq!(
            proj.render_rows
                .iter()
                .filter(|r| matches!(r, PickerRow::Model { .. }))
                .count(),
            proj.flat_rows.len(),
            "flat rows are model rows alone, the strip included"
        );
        drop(proj);

        s.provider_errors.remove("bench-a");
        let proj = s.header_projection();
        assert!(
            !proj
                .render_rows
                .iter()
                .any(|r| matches!(r, PickerRow::StateLine { .. })),
            "no strip once the error clears"
        );
    }

    #[test]
    fn all_results_error_strip_rides_with_its_group() {
        let mut s = two_provider_state(2, 2);
        s.provider_errors
            .insert("bench-b".to_string(), "Yetkisiz erişim.".to_string());
        s.header_model_query = "model-0".to_string();
        let proj = s.header_projection();
        assert!(
            proj.render_rows.iter().any(|r| matches!(
                r,
                PickerRow::StateLine { text, kind: PickerStateKind::Error, .. }
                if text.as_str() == "Yetkisiz erişim."
            )),
            "the failing group's strip rides in the cross-provider pane: {:?}",
            proj.render_rows
        );
        assert_eq!(
            proj.flat_rows.len(),
            2,
            "both providers' matches stay listed"
        );
    }

    #[test]
    fn effort_probe_timeout_shows_failure_and_retry_rearms() {
        let mut s = acp_selected_state(false);
        s.stamp_provider_models_fetched("acp-oc");
        s.toggle_header_model_menu();
        // A pick whose probe never lands: since_ms=1 is past any timeout.
        s.header_model_effort_probe = Some(("acp-oc".to_string(), "oc-plain".to_string()));
        s.header_model_effort_probe_sent = true;
        s.header_model_effort_probe_since_ms = 1;
        s.bot_edit.acp_effort = "high".to_string();
        assert!(s.tick_header_effort_probe(), "timeout fires the guard");
        assert!(
            s.header_model_menu_open,
            "a failed probe keeps the menu open on its failure line, never a silent close"
        );
        assert!(
            s.header_effort_probe_failed(),
            "the probe is marked failed (retained, clock at its sentinel), not dropped"
        );
        assert_eq!(
            s.header_model_effort_probe,
            Some(("acp-oc".to_string(), "oc-plain".to_string())),
            "the failed probe is retained so a late landing still resolves"
        );
        assert!(
            s.bot_edit.acp_effort.is_empty(),
            "the previous model's stale level must not stay drafted"
        );
        assert!(
            !s.tick_header_effort_probe(),
            "the failed state does not re-fire every poll"
        );

        // Retry re-arms from the failure line: loading again, and the
        // targeted load goes out on the free rail.
        s.provider_busy.remove("acp-oc");
        assert!(
            s.retry_header_effort_probe(),
            "retry accepts a failed probe"
        );
        assert!(
            !s.header_effort_probe_failed(),
            "retry clears the failure state"
        );
        assert!(
            s.header_model_effort_probe_sent,
            "the retried load went out on the free rail"
        );
        assert!(
            !s.tick_header_effort_probe(),
            "a fresh probe is inside its timeout"
        );
        assert!(
            !s.retry_header_effort_probe(),
            "retry is a no-op while a probe is pending"
        );
    }
}
