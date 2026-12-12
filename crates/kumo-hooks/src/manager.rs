use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::{broadcast, mpsc, Mutex, RwLock};

use kumo_luau::{load_manifest_from_file, LuauChannelMessage, LuauError, PluginActorHandle};
use kumo_proto::{
    EventEnvelope, EventKind, PluginManifest, PluginPermissions, PluginStatus, PluginSummary,
    UiPanel,
};
use serde::{Deserialize, Serialize};

use kumo_security::{ApprovalGate, Vault};
use kumo_store::Db;

use super::bridge::{CoreLuauHostBridge, HostSharedState};
use super::error::{HookError, HookResult};
use super::pipeline::permissions_expanded;
use super::scope::PluginScope;

pub(crate) const APPROVED_PERMISSIONS_KV_NAMESPACE: &str = "__kumo_approved_permissions__";

#[derive(Debug, Clone)]
pub(crate) struct PluginRecord {
    pub(crate) summary: PluginSummary,
    pub(crate) pending_approval_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ApprovedPermissionsRecord {
    pub(crate) permissions: PluginPermissions,
    pub(crate) approved_at: String,
}

pub(crate) struct PluginManagerInner {
    pub(crate) plugins_dir: PathBuf,
    pub(crate) shared: Arc<HostSharedState>,
    pub(crate) scopes: RwLock<HashMap<String, PluginScope>>,
    pub(crate) records: RwLock<HashMap<String, PluginRecord>>,
    pub(crate) reload_lock: Mutex<()>,
}

/// Manages Luau plugin discovery, manifest/permission gating, hot-reload with rollback,
/// Server-Driven UI panels, and the override-aware hook pipeline.
#[derive(Clone)]
pub struct PluginManager {
    pub(crate) inner: Arc<PluginManagerInner>,
}

impl PluginManager {
    pub fn new(
        plugins_dir: impl Into<PathBuf>,
        db: Db,
        vault: Vault,
        approval_gate: ApprovalGate,
        event_tx: broadcast::Sender<EventEnvelope>,
    ) -> Self {
        let shared = Arc::new(HostSharedState::new(
            db,
            vault,
            approval_gate,
            event_tx.clone(),
        ));
        let inner = Arc::new(PluginManagerInner {
            plugins_dir: plugins_dir.into(),
            shared,
            scopes: RwLock::new(HashMap::new()),
            records: RwLock::new(HashMap::new()),
            reload_lock: Mutex::new(()),
        });

        let mgr = Self { inner };
        mgr.spawn_approval_listener(event_tx);
        mgr
    }

    pub fn plugins_dir(&self) -> &Path {
        &self.inner.plugins_dir
    }

    /// Registers an optional sink for `kumo.channel.emit_message` calls from channel plugins.
    pub fn set_channel_sender(&self, tx: mpsc::Sender<LuauChannelMessage>) {
        if let Ok(mut guard) = self.inner.shared.channel_tx.write() {
            *guard = Some(tx);
        }
    }

    /// Discovers and loads every subdirectory containing `kumo.toml` under `plugins_dir`.
    pub async fn load_all_from_dir(
        &self,
        auto_approve_builtin: bool,
    ) -> HookResult<Vec<PluginSummary>> {
        if !self.inner.plugins_dir.exists() {
            return Ok(Vec::new());
        }

        let mut dir_names = BTreeSet::new();
        for entry in std::fs::read_dir(&self.inner.plugins_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() && path.join("kumo.toml").is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    dir_names.insert(name.to_string());
                }
            }
        }

        let mut summaries = Vec::new();
        for plugin_id in dir_names {
            match self
                .load_or_reload_plugin(&plugin_id, auto_approve_builtin)
                .await
            {
                Ok(summary) => summaries.push(summary),
                Err(err) => {
                    // Record failure without aborting startup of other plugins.
                    let records = self.inner.records.read().await;
                    if let Some(rec) = records.get(&plugin_id) {
                        summaries.push(rec.summary.clone());
                    } else {
                        tracing::warn!(plugin_id = %plugin_id, error = %err, "failed to load plugin");
                    }
                }
            }
        }
        Ok(summaries)
    }

    /// Loads or hot-reloads a plugin by directory name/ID.
    ///
    /// - Validates `kumo.toml` and script compilation/execution before swapping active scopes.
    /// - Checks `PluginPermission` expansion against persisted approved permissions; if new or
    ///   expanded and `!approve_permissions`, queues an `ApprovalRequest` and sets status to
    ///   `PendingApproval`.
    /// - On any load/override error during reload, keeps the previous working `PluginActorHandle`
    ///   active (automatic rollback) and returns the error.
    pub async fn load_or_reload_plugin(
        &self,
        plugin_id: &str,
        approve_permissions: bool,
    ) -> HookResult<PluginSummary> {
        let _guard = self.inner.reload_lock.lock().await;
        self.load_or_reload_locked(plugin_id, approve_permissions)
            .await
    }

    pub(crate) async fn load_or_reload_locked(
        &self,
        plugin_id: &str,
        approve_permissions: bool,
    ) -> HookResult<PluginSummary> {
        let plugin_dir = self.inner.plugins_dir.join(plugin_id);
        let manifest_path = plugin_dir.join("kumo.toml");
        if !manifest_path.is_file() {
            return Err(HookError::PluginNotFound(plugin_id.to_string()));
        }

        let manifest = match load_manifest_from_file(&manifest_path) {
            Ok(m) => m,
            Err(err) => {
                self.record_load_error(plugin_id, None, err.to_string())
                    .await;
                return Err(HookError::Luau(err));
            }
        };

        if manifest.plugin.id != plugin_id {
            let msg = format!(
                "plugin directory '{plugin_id}' does not match manifest plugin.id '{}'",
                manifest.plugin.id
            );
            self.record_load_error(plugin_id, Some(&manifest), msg.clone())
                .await;
            return Err(HookError::Luau(LuauError::ManifestValidation(msg)));
        }

        let entry_path = plugin_dir.join(&manifest.plugin.entry);
        let script_source = match std::fs::read_to_string(&entry_path) {
            Ok(s) => s,
            Err(err) => {
                self.record_load_error(plugin_id, Some(&manifest), err.to_string())
                    .await;
                return Err(HookError::Io(err));
            }
        };

        // Permission check against previously approved permissions in SQLite.
        let previously_approved = self.load_approved_permissions(plugin_id).await?;
        let needs_approval = match &previously_approved {
            None => true,
            Some(old_perms) => permissions_expanded(old_perms, &manifest.permissions),
        };

        if needs_approval && !approve_permissions {
            return self
                .stage_pending_approval(plugin_id, manifest, previously_approved.is_some())
                .await;
        }

        // Snapshot existing panels owned by this plugin so a failed reload leaves them intact.
        let panel_snapshot: HashMap<String, UiPanel> = self
            .inner
            .shared
            .panels
            .read()
            .map(|guard| {
                guard
                    .iter()
                    .filter(|(_, p)| p.plugin_id == plugin_id)
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();

        // Remove stale panels for this plugin temporarily while loading the new script;
        // restore snapshot on any error.
        if let Ok(mut guard) = self.inner.shared.panels.write() {
            guard.retain(|_, p| p.plugin_id != plugin_id);
        }

        let bridge = Arc::new(CoreLuauHostBridge::new(
            manifest.clone(),
            Arc::downgrade(&self.inner.shared),
        ));

        let handle = match PluginActorHandle::load(manifest.clone(), script_source, bridge).await {
            Ok(h) => h,
            Err(err) => {
                self.restore_panel_snapshot(plugin_id, panel_snapshot);
                self.record_load_error(plugin_id, Some(&manifest), err.to_string())
                    .await;
                return Err(HookError::Luau(err));
            }
        };

        // Check override conflicts against all other active scopes AND within this plugin itself.
        if let Err(conflict) = self.check_override_conflicts(plugin_id, &handle).await {
            let _ = handle.shutdown().await;
            self.restore_panel_snapshot(plugin_id, panel_snapshot);
            self.record_load_error(plugin_id, Some(&manifest), conflict.to_string())
                .await;
            return Err(conflict);
        }

        // Persist approved permissions now that load succeeded.
        if needs_approval && approve_permissions {
            self.save_approved_permissions(plugin_id, &manifest.permissions)
                .await?;
        }

        // Render any registered panels so live blocks are immediately available.
        let registered_panels = handle.registered_panels().to_vec();
        for panel_meta in &registered_panels {
            if let Ok(rendered) = handle.render_panel(&panel_meta.id, None).await {
                if let Ok(mut guard) = self.inner.shared.panels.write() {
                    guard.insert(rendered.id.clone(), rendered.clone());
                }
                self.inner
                    .shared
                    .emit_persisted_event(None, &EventKind::UiPanelUpdated { panel: rendered })
                    .await;
            }
        }

        let new_scope = PluginScope::from_handle(manifest.clone(), handle);
        let summary = PluginSummary {
            id: manifest.plugin.id.clone(),
            name: manifest.plugin.name.clone(),
            version: manifest.plugin.version.clone(),
            description: manifest.plugin.description.clone(),
            status: PluginStatus::Active,
            permissions: manifest.permissions.clone(),
            limits: manifest.limits.clone(),
            registered_tools: new_scope
                .registered_tools
                .iter()
                .map(|t| t.name.clone())
                .collect(),
            registered_panels: new_scope
                .registered_panels
                .iter()
                .map(|p| p.id.clone())
                .collect(),
            error_message: None,
            loaded_at: Some(new_scope.loaded_at.clone()),
        };

        if let Ok(mut manifests) = self.inner.shared.manifests.write() {
            manifests.insert(plugin_id.to_string(), manifest.clone());
        }

        let old_scope = {
            let mut scopes = self.inner.scopes.write().await;
            scopes.insert(plugin_id.to_string(), new_scope)
        };

        if let Some(old) = old_scope {
            let _ = old.dispose().await;
        }

        {
            let mut records = self.inner.records.write().await;
            records.insert(
                plugin_id.to_string(),
                PluginRecord {
                    summary: summary.clone(),
                    pending_approval_id: None,
                },
            );
        }

        self.inner
            .shared
            .emit_persisted_event(
                None,
                &EventKind::PluginReloaded {
                    plugin: Box::new(summary.clone()),
                },
            )
            .await;

        Ok(summary)
    }

    async fn record_load_error(
        &self,
        plugin_id: &str,
        manifest_opt: Option<&PluginManifest>,
        error_msg: String,
    ) {
        let has_active_scope = self.inner.scopes.read().await.contains_key(plugin_id);
        let mut records = self.inner.records.write().await;

        if has_active_scope {
            // Keep previous working PluginActorHandle active (automatic rollback) and attach error note.
            if let Some(existing) = records.get_mut(plugin_id) {
                existing.summary.status = PluginStatus::Active;
                existing.summary.error_message =
                    Some(format!("Reload failed (rolled back): {error_msg}"));
                let summary = existing.summary.clone();
                drop(records);
                self.inner
                    .shared
                    .emit_persisted_event(
                        None,
                        &EventKind::PluginReloaded {
                            plugin: Box::new(summary),
                        },
                    )
                    .await;
            }
            return;
        }

        let summary = match manifest_opt {
            Some(m) => PluginSummary {
                id: m.plugin.id.clone(),
                name: m.plugin.name.clone(),
                version: m.plugin.version.clone(),
                description: m.plugin.description.clone(),
                status: PluginStatus::Error,
                permissions: m.permissions.clone(),
                limits: m.limits.clone(),
                registered_tools: Vec::new(),
                registered_panels: Vec::new(),
                error_message: Some(error_msg),
                loaded_at: None,
            },
            None => PluginSummary {
                id: plugin_id.to_string(),
                name: plugin_id.to_string(),
                version: "0.0.0".to_string(),
                description: None,
                status: PluginStatus::Error,
                permissions: PluginPermissions::default(),
                limits: Default::default(),
                registered_tools: Vec::new(),
                registered_panels: Vec::new(),
                error_message: Some(error_msg),
                loaded_at: None,
            },
        };

        records.insert(
            plugin_id.to_string(),
            PluginRecord {
                summary: summary.clone(),
                pending_approval_id: None,
            },
        );
        drop(records);
        self.inner
            .shared
            .emit_persisted_event(
                None,
                &EventKind::PluginReloaded {
                    plugin: Box::new(summary),
                },
            )
            .await;
    }

    fn restore_panel_snapshot(&self, plugin_id: &str, snapshot: HashMap<String, UiPanel>) {
        if let Ok(mut guard) = self.inner.shared.panels.write() {
            guard.retain(|_, p| p.plugin_id != plugin_id);
            for (k, v) in snapshot {
                guard.insert(k, v);
            }
        }
    }

    /// Unloads an active plugin and cleans up its `PluginScope` and panels.
    pub async fn unload_plugin(&self, plugin_id: &str) -> HookResult<bool> {
        let _guard = self.inner.reload_lock.lock().await;
        let removed = {
            let mut scopes = self.inner.scopes.write().await;
            scopes.remove(plugin_id)
        };
        if let Ok(mut manifests) = self.inner.shared.manifests.write() {
            manifests.remove(plugin_id);
        }
        if let Ok(mut guard) = self.inner.shared.panels.write() {
            guard.retain(|_, p| p.plugin_id != plugin_id);
        }
        if let Some(scope) = removed {
            let _ = scope.dispose().await;
            let mut records = self.inner.records.write().await;
            if let Some(rec) = records.get_mut(plugin_id) {
                rec.summary.status = PluginStatus::Disabled;
                rec.summary.registered_tools.clear();
                rec.summary.registered_panels.clear();
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }
}
