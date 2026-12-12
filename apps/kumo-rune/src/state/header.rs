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
/// How long a level probe may stay unanswered before the menu gives up.
pub const EFFORT_PROBE_TIMEOUT_MS: u64 = 30_000;

/// Whether a folded query asks for the free attribute specifically.
pub(super) fn is_free_query(folded_query: &str) -> bool {
    matches!(folded_query, "free" | "ücretsiz" | "ucretsiz")
}

impl AppState {
    /// Whether a model shows in the header model menu for a provider
    /// entry. No recorded selection means every live model shows (the
    /// pre-selection default); a recorded set is an allowlist.
    pub fn header_model_visible(&self, entry_id: &str, model_id: &str) -> bool {
        match self.header_visible_models.get(entry_id) {
            None => true,
            Some(set) => set.contains(model_id),
        }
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
            efforts: self.header_effort_memory.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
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
            self.header_effort_memory =
                prefs.efforts.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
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
        self.header_pinned_models
            .iter()
            .any(|(e, m)| e == entry_id && m == model_id)
    }

    pub fn toggle_header_pinned_model(&mut self, entry_id: &str, model_id: &str) {
        let key = (entry_id.to_string(), model_id.to_string());
        if let Some(pos) = self.header_pinned_models.iter().position(|existing| existing == &key) {
            self.header_pinned_models.remove(pos);
        } else {
            self.header_pinned_models.push(key);
        }
        self.persist_header_extra_prefs();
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
        let ids = self.header_custom_models.entry(entry_id.to_string()).or_default();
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
        let query = fold_tr(self.header_model_query.trim());
        let free_query = is_free_query(&query);
        self.header_pinned_models
            .iter()
            .filter(|(entry_id, model_id)| {
                if !self.header_model_visible(entry_id, model_id) {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                if free_query {
                    // The free rule is an attribute rule here too: a pinned
                    // model with no cached record cannot prove it is free.
                    return self
                        .provider_models
                        .get(entry_id)
                        .and_then(|models| models.iter().find(|m| &m.id == model_id))
                        .is_some_and(|m| m.is_free);
                }
                model_search_matches(
                    model_id,
                    self.cached_model_display_name(entry_id, model_id).as_deref(),
                    &query,
                )
            })
            .cloned()
            .collect()
    }

    fn cached_model_display_name(&self, entry_id: &str, model_id: &str) -> Option<String> {
        self.provider_models
            .get(entry_id)
            .and_then(|models| models.iter().find(|m| m.id == model_id))
            .and_then(|m| m.display_name.clone())
    }

    /// The picker's provider rail, top to bottom: the pinned pane (when
    /// anything is pinned), the cross-provider result pane while a query
    /// matches more than one provider, then one row per provider the menu can
    /// offer. The left column draws this; the keyboard steps it.
    pub fn header_rail(&self) -> Vec<HeaderRailEntry> {
        let groups = self.header_model_groups();
        let searching = !self.header_model_query.trim().is_empty();
        let mut rail = Vec::new();
        let pinned = self.header_pinned_rows();
        if !pinned.is_empty() {
            rail.push(HeaderRailEntry {
                id: PINNED_RAIL_ID.to_string(),
                label: "Sabitlenenler".to_string(),
                count: pinned.len(),
                is_current: false,
                is_pinned: true,
            });
        }
        if searching {
            let providers_with_rows = groups.iter().filter(|g| !g.models.is_empty()).count();
            if providers_with_rows > 1 {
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
            // with something to pick, not the whole catalog.
            let speaking = group.busy || group.error.is_some() || group.is_current;
            if group.models.is_empty() && (!speaking || searching) {
                continue;
            }
            rail.push(HeaderRailEntry {
                id: group.entry_id.clone(),
                label: group.label.clone(),
                count: group.models.len(),
                is_current: group.is_current,
                is_pinned: false,
            });
        }
        rail
    }

    /// Index the rail opens on: the stored choice while it still exists, else
    /// the cross-provider result pane while searching (a match can live in any
    /// provider), else the bot's own provider, else the first row that has
    /// rows at all.
    fn header_rail_resolution(&self, rail: &[HeaderRailEntry]) -> Option<usize> {
        if let Some(focus) = self.header_rail_focus.as_deref() {
            if let Some(i) = rail.iter().position(|e| e.id == focus) {
                return Some(i);
            }
        }
        if rail.is_empty() {
            return None;
        }
        if !self.header_model_query.trim().is_empty() {
            if let Some(i) = rail.iter().position(|e| e.id == ALL_RAIL_ID) {
                return Some(i);
            }
        }
        // Searching: a provider pane beats the pinned shortcut (the query
        // answered in that provider; the pinned pane is the fallback below).
        rail.iter()
            .position(|e| e.is_current && e.count > 0)
            .or_else(|| {
                rail.iter()
                    .position(|e| !e.is_pinned && e.count > 0)
            })
            .or_else(|| rail.iter().position(|e| e.count > 0))
            .or(Some(0))
    }

    /// The rail row the panes currently show (resolved from the stored focus).
    pub fn header_rail_selected(&self) -> Option<HeaderRailEntry> {
        let rail = self.header_rail();
        let idx = self.header_rail_resolution(&rail)?;
        rail.get(idx).cloned()
    }

    /// Pinned rows when the pinned pane is selected; empty otherwise.
    pub fn header_pane_pinned(&self) -> Vec<(String, String)> {
        match self.header_rail_selected() {
            Some(entry) if entry.is_pinned => self.header_pinned_rows(),
            _ => Vec::new(),
        }
    }

    /// Provider groups the right pane lists: the selected provider, every
    /// provider with rows for the cross-provider result pane, and nothing at
    /// all for the pinned pane.
    pub fn header_pane_groups(&self) -> Vec<HeaderModelGroup> {
        let Some(entry) = self.header_rail_selected() else {
            return Vec::new();
        };
        if entry.is_pinned {
            return Vec::new();
        }
        let groups = self.header_model_groups();
        if entry.id == ALL_RAIL_ID {
            return groups.into_iter().filter(|g| !g.models.is_empty()).collect();
        }
        groups.into_iter().filter(|g| g.entry_id == entry.id).collect()
    }

    /// Model rows of the active pane in render order: the pinned pane's rows,
    /// or every model of the selected pane's groups.
    pub fn header_pane_rows(&self) -> Vec<(String, String)> {
        let pinned = self.header_pane_pinned();
        if self.header_rail_selected().is_some_and(|e| e.is_pinned) {
            return pinned;
        }
        let mut rows = Vec::new();
        for group in self.header_pane_groups() {
            let entry_id = group.entry_id.clone();
            for model in group.models {
                rows.push((entry_id.clone(), model.id));
            }
        }
        rows
    }

    /// Step the provider rail (Tab / Alt+arrows): wraps around, and leaves the
    /// model cursor on the pane's first row.
    pub fn header_rail_move(&mut self, forward: bool) {
        let rail = self.header_rail();
        if rail.is_empty() {
            return;
        }
        let idx = self.header_rail_resolution(&rail).unwrap_or(0);
        let next = if forward {
            (idx + 1) % rail.len()
        } else {
            (idx + rail.len() - 1) % rail.len()
        };
        self.header_rail_focus = Some(rail[next].id.clone());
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
        !ids.is_empty() && ids.iter().any(|id| !self.header_model_visible(entry_id, id))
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
        // The rail opens on the bot's own provider, so the model the bot runs
        // is in view instead of wherever the catalog order happens to start.
        self.header_rail_focus = self.selected_bot_profile().and_then(|p| {
            let preset = p.provider_config.clone().unwrap_or_default().acp_preset;
            self.providers
                .iter()
                .find(|e| e.provider == p.provider && e.acp_preset == preset)
                .map(|e| e.id.clone())
        });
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
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let is_current = |e: &ProviderCatalogEntry| {
            e.provider == profile.provider && e.acp_preset == current_preset
        };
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
    }

    /// Flattened (entry_id, model_id) rows of the ACTIVE pane in render order
    /// (search and allowlist filtering already applied). The keyboard cursor
    /// indexes this list, so the render walk and this walk must agree.
    pub fn header_model_flat_rows(&self) -> Vec<(String, String)> {
        self.header_pane_rows()
    }

    fn header_model_current_index(&self) -> usize {
        let Some(profile) = self.selected_bot_profile() else {
            return 0;
        };
        let current_preset = profile
            .provider_config
            .clone()
            .unwrap_or_default()
            .acp_preset;
        let Some(entry) = self.providers.iter().find(|e| {
            e.provider == profile.provider && e.acp_preset == current_preset
        }) else {
            return 0;
        };
        let entry_id = entry.id.clone();
        let model_id = profile.model.clone();
        self.header_model_flat_rows()
            .iter()
            .position(|(eid, mid)| eid == &entry_id && mid == &model_id)
            .unwrap_or(0)
    }

    /// Arrow-key cursor move in the header model menu (palette_move
    /// pattern): clamped to the flattened rows, no wrap.
    pub fn header_model_move(&mut self, down: bool) {
        let n = self.header_model_flat_rows().len();
        if n == 0 {
            self.header_model_selected = 0;
            return;
        }
        self.header_model_selected = if down {
            (self.header_model_selected + 1).min(n - 1)
        } else {
            self.header_model_selected.saturating_sub(1)
        };
    }

    /// Enter in the menu search field: activate the cursor row through
    /// the same select path as a click (which closes the menu).
    pub fn header_model_activate_selected(&mut self) {
        let rows = self.header_model_flat_rows();
        if rows.is_empty() {
            return;
        }
        let idx = self.header_model_selected.min(rows.len() - 1);
        let (entry_id, model_id) = rows[idx].clone();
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

    /// Targeted reload that makes the daemon probe THIS model's levels (the
    /// model-list handler enriches only the named model). While the rail is
    /// busy the request is deferred: the in-flight prefetch landing re-fires
    /// it from resolve_header_effort_probe with the probe still pending.
    pub(super) fn queue_header_effort_probe(&mut self, entry_id: &str, model_id: &str) {
        if self.provider_busy_label(entry_id).is_some() {
            return;
        }
        let Some(entry) = self
            .providers
            .iter()
            .find(|e| e.id == entry_id)
            .cloned()
        else {
            return;
        };
        if !self.begin_provider_action(entry_id, "Modeller yükleniyor…") {
            return;
        }
        let profile = self.selected_bot_profile().cloned();
        let is_current = profile.as_ref().is_some_and(|p| {
            let preset = p.provider_config.clone().unwrap_or_default().acp_preset;
            p.provider == entry.provider && preset == entry.acp_preset
        });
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
        // Marked sent only once the command actually went out.
        self.header_model_effort_probe_sent = true;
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
        // Probed and level-less: the previous model's level must not stay
        // drafted against this model, so clear it (and commit the clear)
        // instead of only closing.
        self.clear_header_effort_probe();
        if !self.bot_edit.acp_effort.is_empty() {
            self.bot_edit.acp_effort.clear();
            if let Some(bot_id) = self.selected_bot.clone() {
                if let Some(edit) =
                    self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort"))
                {
                    edit.text.clear();
                    edit.anchor = 0;
                    edit.focus = 0;
                }
            }
            self.commit_provider_config();
        }
        self.header_model_menu_open = false;
        true
    }

    /// Poll guard: a probe whose answer never lands (dropped command,
    /// disconnected worker) must not hold the menu open forever.
    pub fn tick_header_effort_probe(&mut self) -> bool {
        if self.header_model_effort_probe.is_none() {
            return false;
        }
        let since = self.header_model_effort_probe_since_ms;
        if since != 0
            && super::helpers::epoch_ms().saturating_sub(since) > EFFORT_PROBE_TIMEOUT_MS
        {
            self.close_header_model_menu();
            return true;
        }
        false
    }

    /// What the picker currently lists: (models, providers with rows). The
    /// count line above the rows and the empty state read the same numbers,
    /// so neither can claim rows the list does not draw.
    pub fn header_model_counts(&self) -> (usize, usize) {
        // Pinned rows leave their provider group, so they count once - but
        // only when the dedupe is on (no query), or the same row counts twice.
        let pinned = if self.header_model_query.trim().is_empty() {
            self.header_pinned_rows().len()
        } else {
            0
        };
        let mut models = pinned;
        // A provider whose every model is pinned left its group but not the
        // count: providers = groups with rows PLUS pinned-only providers.
        let mut provider_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        if self.header_model_query.trim().is_empty() {
            for (entry_id, _model_id) in self.header_pinned_rows() {
                provider_ids.insert(entry_id);
            }
        }
        for group in self.header_model_groups() {
            if group.models.is_empty() {
                continue;
            }
            provider_ids.insert(group.entry_id.clone());
            models += group.models.len();
        }
        (models, provider_ids.len())
    }

    /// Empty-state action: drop the query so every model the allowlist shows
    /// comes back, the rail back on its resolved row and the cursor on the
    /// first row of its pane.
    pub fn clear_header_model_search(&mut self) {
        clear_edit(&mut self.header_model_edit);
        self.header_model_query.clear();
        self.header_rail_focus = None;
        self.header_model_selected = 0;
    }

    /// Provider-grouped projection for the header model menu: catalog
    /// order, cached live model lists, the bot's current model pinned at
    /// the top of its group even when the live list misses it (free-text
    /// models), and the search query applied across model id/display
    /// name. With a query active, groups without a match drop out.
    pub fn header_model_groups(&self) -> Vec<HeaderModelGroup> {
        let profile = self.selected_bot_profile();
        let current_preset = profile
            .and_then(|p| p.provider_config.clone())
            .unwrap_or_default()
            .acp_preset;
        let query = fold_tr(self.header_model_query.trim());
        let mut groups = Vec::new();
        for entry in &self.providers {
            let is_current = profile
                .map(|p| p.provider == entry.provider && current_preset == entry.acp_preset)
                .unwrap_or(false);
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
            if is_current {
                if let Some(p) = profile {
                    if !p.model.trim().is_empty() && !models.iter().any(|m| m.id == p.model) {
                        models.insert(0, ProviderModelInfo {
                            id: p.model.clone(),
                            display_name: None,
                            is_free: false,
                            context_window: None,
                            supported_efforts: Vec::new(),
                            default_effort: None,
                            ..Default::default()
                        });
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
                    if !models.iter().any(|m| m.id == cid) {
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
                let entry_id = entry.id.clone();
                models.retain(|m| !self.is_header_pinned(&entry_id, &m.id));
            }
            if !query.is_empty() {
                // A query that names an attribute selects by that attribute.
                // Without this split, "free" answers from the provider whose
                // label happens to say "Free Tier" and returns its paid list.
                let free_query = is_free_query(&query);
                // Typing a provider's own name ("copilot", "openai") keeps
                // that provider's whole list instead of dropping the group:
                // the group head is what the query matched. A free query is
                // an attribute rule only: the name matcher stays out, or a
                // paid model with "free" in its name leaks back in.
                let provider_match = !free_query && fold_tr(&entry.label).contains(&query);
                models.retain(|m| {
                    provider_match
                        || (free_query && m.is_free)
                        || (!free_query
                            && model_search_matches(&m.id, m.display_name.as_deref(), &query))
                });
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
                let matches =
                    query.is_empty() || fold_tr(&p.model).contains(&query);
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
        groups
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
        let entry_id =
            self.entry_id_for_model(profile.provider, current_preset, &profile.model)?;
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
        let selected = if !stored.is_empty()
            && info.supported_efforts.iter().any(|e| e == &stored)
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
            if let Some(entry_id) =
                self.entry_id_for_model(p.provider, preset, &p.model)
            {
                self.header_effort_memory
                    .remove(&format!("{entry_id}:{}", p.model));
                self.persist_header_extra_prefs();
            }
        }
        self.bot_edit.acp_effort.clear();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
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
            if let Some(entry_id) =
                self.entry_id_for_model(p.provider, preset, &p.model)
            {
                let model = p.model.clone();
                self.record_effort_memory(&entry_id, &model, effort);
            }
        }
        self.bot_edit.acp_effort = effort.to_string();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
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
        let selected = if !stored.is_empty()
            && info.supported_efforts.iter().any(|e| e == &stored)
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
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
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
            self.header_effort_memory.remove(&format!("{entry_id}:{model}"));
            self.persist_header_extra_prefs();
        }
        self.bot_edit.acp_effort.clear();
        if let Some(bot_id) = self.selected_bot.clone() {
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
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
                if let Some(memory) =
                    self.header_effort_memory.get(&format!("{cache_key}:{model_id}"))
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
    /// provider+model. Picking the already-active model only closes.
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
        if !provider_changed && profile.model == model_id {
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
            .or_else(|| {
                self.cached_model_default_effort(&format!("bot:{}", profile.id), model_id)
            });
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
            let unknown_acp =
                entry.provider == ProviderKind::AcpExternal && cached.is_none();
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
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
                edit.text = effort.clone();
                let end = edit.text.len();
                edit.anchor = end;
                edit.focus = end;
            }
        } else if effort_cleared {
            if let Some(edit) = self
                .form_edits
                .get_mut(&format!("bot:{bot_id}:acp_effort"))
            {
                edit.text.clear();
                edit.anchor = 0;
                edit.focus = 0;
            }
        }
        if provider_changed || effort_apply.is_some() || effort_cleared {
            self.commit_provider_config();
        }
        self.commit_bot_update(
            "model",
            UpdateBotRequest {
                provider: provider_changed.then_some(entry.provider),
                model: Some(model_id.to_string()),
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
            self.header_rail_focus = Some(entry.id.clone());
            self.header_model_selected = self
                .header_pane_rows()
                .iter()
                .position(|(eid, mid)| eid == entry_id && mid == model_id)
                .unwrap_or(0);
            if probe_levels {
                self.header_model_effort_probe =
                    Some((entry.id.clone(), model_id.to_string()));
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
