//! Override-aware hook pipeline, `PluginManager`, and Cordis-style `PluginScope` lifecycle.

mod bridge;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

pub use bridge::CoreLuauHostBridge;
use bridge::HostSharedState;
use chrono::Utc;
use kumo_luau::{
    hook_point_name, load_manifest_from_file, LuauChannelMessage, LuauError, PluginActorHandle,
    RegisteredHook, RegisteredPanel, RegisteredTool,
};
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest,
    EventEnvelope, EventKind, HookDecision, HookPoint, KvPermission, MemoryPermission,
    PluginLogEntry, PluginManifest, PluginPermissions, PluginStatus, PluginSummary,
    UiActionRequest, UiActionResponse, UiPanel,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{broadcast, mpsc, Mutex, RwLock};

use kumo_security::{ApprovalGate, SecurityError, Vault};
use kumo_store::{Db, StoreError};

const APPROVED_PERMISSIONS_KV_NAMESPACE: &str = "__kumo_approved_permissions__";

/// Errors returned by the hook pipeline and Luau plugin manager.
#[derive(Debug, Error)]
pub enum HookError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("security error: {0}")]
    Security(#[from] SecurityError),
    #[error("luau runtime error: {0}")]
    Luau(#[from] LuauError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("plugin '{0}' not found")]
    PluginNotFound(String),
    #[error("plugin '{0}' has no registered tool '{1}'")]
    ToolNotFound(String, String),
    #[error("ui panel '{0}' not found")]
    PanelNotFound(String),
    #[error("override conflict on hook '{hook_point:?}': '{existing_plugin}' already overrides it; rejected '{new_plugin}'")]
    OverrideConflict {
        hook_point: HookPoint,
        existing_plugin: String,
        new_plugin: String,
    },
    #[error("plugin '{0}' is pending permission approval (approval_id={1})")]
    PendingApproval(String, String),
    #[error("hook pipeline handler failed: {0}")]
    HandlerFailed(String),
}

pub type HookResult<T> = Result<T, HookError>;

/// Cordis-style resource scope owning a single active [`PluginActorHandle`] and its registrations.
///
/// When replaced or unloaded, `dispose()` removes stale UI panels and cleanly shuts down
/// the dedicated Luau OS actor thread.
pub struct PluginScope {
    pub plugin_id: String,
    pub manifest: PluginManifest,
    pub handle: Arc<PluginActorHandle>,
    pub registered_tools: Vec<RegisteredTool>,
    pub registered_panels: Vec<RegisteredPanel>,
    pub registered_hooks: Vec<RegisteredHook>,
    pub loaded_at: String,
}

impl PluginScope {
    fn from_handle(manifest: PluginManifest, handle: PluginActorHandle) -> Self {
        let registered_tools = handle.registered_tools().to_vec();
        let registered_panels = handle.registered_panels().to_vec();
        let registered_hooks = handle.registered_hooks().to_vec();
        Self {
            plugin_id: manifest.plugin.id.clone(),
            manifest,
            handle: Arc::new(handle),
            registered_tools,
            registered_panels,
            registered_hooks,
            loaded_at: Utc::now().to_rfc3339(),
        }
    }

    /// Gracefully shuts down the actor VM and returns panel IDs owned by this scope.
    pub async fn dispose(self) -> Vec<String> {
        let panel_ids: Vec<String> = self
            .registered_panels
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let _ = self.handle.shutdown().await;
        panel_ids
    }
}

#[derive(Debug, Clone)]
struct PluginRecord {
    summary: PluginSummary,
    pending_approval_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ApprovedPermissionsRecord {
    permissions: PluginPermissions,
    approved_at: String,
}

struct PluginManagerInner {
    plugins_dir: PathBuf,
    shared: Arc<HostSharedState>,
    scopes: RwLock<HashMap<String, PluginScope>>,
    records: RwLock<HashMap<String, PluginRecord>>,
    reload_lock: Mutex<()>,
}

/// Manages Luau plugin discovery, manifest/permission gating, hot-reload with rollback,
/// Server-Driven UI panels, and the override-aware hook pipeline.
#[derive(Clone)]
pub struct PluginManager {
    inner: Arc<PluginManagerInner>,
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

    fn spawn_approval_listener(&self, event_tx: broadcast::Sender<EventEnvelope>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let weak: Weak<PluginManagerInner> = Arc::downgrade(&self.inner);
        let mut rx = event_tx.subscribe();
        runtime.spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(env) => {
                        if let EventKind::ApprovalResolved { approval } = env.kind {
                            if approval.kind == ApprovalKind::PluginPermission {
                                let Some(inner) = weak.upgrade() else {
                                    break;
                                };
                                let mgr = PluginManager { inner };
                                mgr.handle_approval_resolved(&approval).await;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    async fn handle_approval_resolved(&self, approval: &ApprovalRequest) {
        let Some(plugin_id) = approval
            .payload
            .get("plugin_id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
        else {
            return;
        };

        match approval.status {
            ApprovalStatus::Approved => {
                let _ = self.activate_with_approval(&plugin_id).await;
            }
            ApprovalStatus::Denied | ApprovalStatus::Expired => {
                let mut records = self.inner.records.write().await;
                if let Some(rec) = records.get_mut(&plugin_id) {
                    if rec.summary.status == PluginStatus::PendingApproval {
                        rec.summary.status = PluginStatus::Disabled;
                        rec.pending_approval_id = None;
                        rec.summary.error_message =
                            Some(format!("Permission request {:?}", approval.status));
                        let summary = rec.summary.clone();
                        drop(records);
                        self.inner
                            .shared
                            .emit_persisted_event(
                                None,
                                &EventKind::PluginReloaded { plugin: summary },
                            )
                            .await;
                    }
                }
            }
            ApprovalStatus::Pending => {}
        }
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

    /// Approves pending permissions for `plugin_id` (resolving any open `ApprovalGate` entry)
    /// and loads/activates the plugin immediately.
    pub async fn approve_plugin(&self, plugin_id: &str) -> HookResult<PluginSummary> {
        let _guard = self.inner.reload_lock.lock().await;

        let pending_id = {
            let records = self.inner.records.read().await;
            records
                .get(plugin_id)
                .and_then(|r| r.pending_approval_id.clone())
        };

        if let Some(apr_id) = pending_id {
            let _ = self
                .inner
                .shared
                .approval_gate
                .decide(
                    &apr_id,
                    DecideApprovalRequest {
                        decision: ApprovalDecision::Approve,
                        decided_by: "plugin_manager".to_string(),
                        reason: Some(format!("Approved permissions for plugin '{plugin_id}'")),
                    },
                )
                .await;
        } else {
            // Also check DB for any open PluginPermission approval targeting this plugin.
            if let Ok(pending) = self
                .inner
                .shared
                .approval_gate
                .list(Some(ApprovalStatus::Pending))
                .await
            {
                for apr in pending {
                    if apr.kind == ApprovalKind::PluginPermission
                        && apr.payload.get("plugin_id").and_then(|v| v.as_str()) == Some(plugin_id)
                    {
                        let _ = self
                            .inner
                            .shared
                            .approval_gate
                            .decide(
                                &apr.id,
                                DecideApprovalRequest {
                                    decision: ApprovalDecision::Approve,
                                    decided_by: "plugin_manager".to_string(),
                                    reason: Some(format!(
                                        "Approved permissions for plugin '{plugin_id}'"
                                    )),
                                },
                            )
                            .await;
                    }
                }
            }
        }

        self.load_or_reload_locked(plugin_id, true).await
    }

    async fn activate_with_approval(&self, plugin_id: &str) -> HookResult<PluginSummary> {
        let _guard = self.inner.reload_lock.lock().await;
        self.load_or_reload_locked(plugin_id, true).await
    }

    async fn load_or_reload_locked(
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
                    plugin: summary.clone(),
                },
            )
            .await;

        Ok(summary)
    }

    async fn stage_pending_approval(
        &self,
        plugin_id: &str,
        manifest: PluginManifest,
        is_expansion: bool,
    ) -> HookResult<PluginSummary> {
        let existing_pending_id = {
            let records = self.inner.records.read().await;
            records
                .get(plugin_id)
                .filter(|r| r.summary.status == PluginStatus::PendingApproval)
                .and_then(|r| r.pending_approval_id.clone())
        };

        let approval_id = if let Some(id) = existing_pending_id {
            id
        } else {
            let summary_text = if is_expansion {
                format!(
                    "Plugin '{}' ({}) requests expanded permissions",
                    manifest.plugin.name, plugin_id
                )
            } else {
                format!(
                    "Approve permissions for plugin '{}' ({})",
                    manifest.plugin.name, plugin_id
                )
            };
            let apr = self
                .inner
                .shared
                .approval_gate
                .request_approval(
                    None,
                    ApprovalKind::PluginPermission,
                    summary_text,
                    serde_json::json!({
                        "plugin_id": plugin_id,
                        "version": manifest.plugin.version,
                        "is_expansion": is_expansion,
                        "permissions": manifest.permissions,
                        "limits": manifest.limits,
                    }),
                )
                .await?;
            apr.id
        };

        let has_active_scope = self.inner.scopes.read().await.contains_key(plugin_id);
        let summary = PluginSummary {
            id: manifest.plugin.id.clone(),
            name: manifest.plugin.name.clone(),
            version: manifest.plugin.version.clone(),
            description: manifest.plugin.description.clone(),
            status: PluginStatus::PendingApproval,
            permissions: manifest.permissions.clone(),
            limits: manifest.limits.clone(),
            registered_tools: Vec::new(),
            registered_panels: Vec::new(),
            error_message: if has_active_scope {
                Some(
                    "New version awaiting permission approval; previous version remains active"
                        .into(),
                )
            } else {
                None
            },
            loaded_at: None,
        };

        {
            let mut records = self.inner.records.write().await;
            records.insert(
                plugin_id.to_string(),
                PluginRecord {
                    summary: summary.clone(),
                    pending_approval_id: Some(approval_id),
                },
            );
        }

        self.inner
            .shared
            .emit_persisted_event(
                None,
                &EventKind::PluginReloaded {
                    plugin: summary.clone(),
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
                    .emit_persisted_event(None, &EventKind::PluginReloaded { plugin: summary })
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
            .emit_persisted_event(None, &EventKind::PluginReloaded { plugin: summary })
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

    async fn check_override_conflicts(
        &self,
        plugin_id: &str,
        handle: &PluginActorHandle,
    ) -> HookResult<()> {
        let mut new_overrides = HashSet::new();
        for hook in handle.registered_hooks() {
            if hook.is_override && !new_overrides.insert(hook.hook_point) {
                return Err(HookError::OverrideConflict {
                    hook_point: hook.hook_point,
                    existing_plugin: plugin_id.to_string(),
                    new_plugin: plugin_id.to_string(),
                });
            }
        }

        if new_overrides.is_empty() {
            return Ok(());
        }

        let scopes = self.inner.scopes.read().await;
        for (other_id, scope) in scopes.iter() {
            if other_id == plugin_id {
                continue;
            }
            for existing_hook in &scope.registered_hooks {
                if existing_hook.is_override && new_overrides.contains(&existing_hook.hook_point) {
                    return Err(HookError::OverrideConflict {
                        hook_point: existing_hook.hook_point,
                        existing_plugin: other_id.clone(),
                        new_plugin: plugin_id.to_string(),
                    });
                }
            }
        }

        Ok(())
    }

    async fn load_approved_permissions(
        &self,
        plugin_id: &str,
    ) -> HookResult<Option<PluginPermissions>> {
        let val = self
            .inner
            .shared
            .db
            .kv_get(APPROVED_PERMISSIONS_KV_NAMESPACE, plugin_id)
            .await?;
        match val {
            Some(v) => {
                let parsed: ApprovedPermissionsRecord = serde_json::from_value(v)?;
                Ok(Some(parsed.permissions))
            }
            None => Ok(None),
        }
    }

    async fn save_approved_permissions(
        &self,
        plugin_id: &str,
        permissions: &PluginPermissions,
    ) -> HookResult<()> {
        let record = ApprovedPermissionsRecord {
            permissions: permissions.clone(),
            approved_at: Utc::now().to_rfc3339(),
        };
        let val = serde_json::to_value(record)?;
        self.inner
            .shared
            .db
            .kv_set(APPROVED_PERMISSIONS_KV_NAMESPACE, plugin_id, &val)
            .await?;
        Ok(())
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

    pub async fn list_plugins(&self) -> Vec<PluginSummary> {
        let records = self.inner.records.read().await;
        let mut out: Vec<PluginSummary> = records.values().map(|r| r.summary.clone()).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub async fn active_plugin_count(&self) -> u32 {
        self.inner.scopes.read().await.len() as u32
    }

    pub fn list_logs(&self, plugin_id_opt: Option<&str>) -> Vec<PluginLogEntry> {
        let Ok(guard) = self.inner.shared.logs.lock() else {
            return Vec::new();
        };
        match plugin_id_opt {
            Some(pid) => guard
                .iter()
                .filter(|entry| entry.plugin_id == pid)
                .cloned()
                .collect(),
            None => guard.iter().cloned().collect(),
        }
    }

    pub async fn list_panels(&self) -> Vec<UiPanel> {
        let panel_targets: Vec<(String, Arc<PluginActorHandle>)> = {
            let scopes = self.inner.scopes.read().await;
            let mut targets = Vec::new();
            for scope in scopes.values() {
                for p in &scope.registered_panels {
                    targets.push((p.id.clone(), Arc::clone(&scope.handle)));
                }
            }
            targets
        };

        for (panel_id, handle) in panel_targets {
            if let Ok(rendered) = handle.render_panel(&panel_id, None).await {
                if let Ok(mut guard) = self.inner.shared.panels.write() {
                    guard.insert(rendered.id.clone(), rendered);
                }
            }
        }

        let mut panels: Vec<UiPanel> = self
            .inner
            .shared
            .panels
            .read()
            .map(|guard| guard.values().cloned().collect())
            .unwrap_or_default();
        panels.sort_by(|a, b| a.id.cmp(&b.id));
        panels
    }

    pub async fn dispatch_panel_action(
        &self,
        panel_id: &str,
        req: UiActionRequest,
    ) -> HookResult<UiActionResponse> {
        let handle = {
            let scopes = self.inner.scopes.read().await;
            scopes
                .values()
                .find(|s| s.registered_panels.iter().any(|p| p.id == panel_id))
                .map(|s| Arc::clone(&s.handle))
        };

        let Some(handle) = handle else {
            return Err(HookError::PanelNotFound(panel_id.to_string()));
        };

        let updated = handle.render_panel(panel_id, Some(req)).await?;
        if let Ok(mut guard) = self.inner.shared.panels.write() {
            guard.insert(updated.id.clone(), updated.clone());
        }
        self.inner
            .shared
            .emit_persisted_event(
                None,
                &EventKind::UiPanelUpdated {
                    panel: updated.clone(),
                },
            )
            .await;

        Ok(UiActionResponse {
            ok: true,
            message: None,
            panel: Some(updated),
        })
    }

    pub async fn list_plugin_tools(&self) -> Vec<RegisteredTool> {
        let scopes = self.inner.scopes.read().await;
        let mut tools = Vec::new();
        for scope in scopes.values() {
            tools.extend(scope.registered_tools.iter().cloned());
        }
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        tools
    }

    pub async fn invoke_plugin_tool(
        &self,
        name: &str,
        args: serde_json::Value,
    ) -> HookResult<serde_json::Value> {
        let handle = {
            let scopes = self.inner.scopes.read().await;
            scopes
                .values()
                .find(|s| s.registered_tools.iter().any(|t| t.name == name))
                .map(|s| Arc::clone(&s.handle))
        };

        let Some(handle) = handle else {
            return Err(HookError::ToolNotFound("any".into(), name.to_string()));
        };

        Ok(handle.invoke_tool(name, args).await?)
    }

    /// Executes the override-capable hook pipeline for `hook_point`:
    /// - Handlers with `priority < 0` execute before priority `0`.
    /// - At priority `0`, an active `override = true` Luau plugin replaces `default_rust_fn`.
    /// - Handlers with `priority >= 0` execute after priority `0`.
    /// - Any `Block { reason }` short-circuits immediately.
    /// - Any `Modify { payload }` passes the updated payload downstream.
    pub async fn invoke_hook_pipeline<F, Fut>(
        &self,
        hook_point: HookPoint,
        payload: serde_json::Value,
        default_rust_fn: F,
    ) -> HookResult<HookDecision>
    where
        F: FnOnce(serde_json::Value) -> Fut + Send,
        Fut: Future<Output = HookResult<HookDecision>> + Send,
    {
        struct PluginHookTarget {
            plugin_id: String,
            priority: i32,
            is_override: bool,
            handle: Arc<PluginActorHandle>,
        }

        let targets: Vec<PluginHookTarget> = {
            let scopes = self.inner.scopes.read().await;
            let mut list = Vec::new();
            for scope in scopes.values() {
                let matching: Vec<&RegisteredHook> = scope
                    .registered_hooks
                    .iter()
                    .filter(|h| h.hook_point == hook_point)
                    .collect();
                if matching.is_empty() {
                    continue;
                }
                let is_override = matching.iter().any(|h| h.is_override);
                let min_priority = matching.iter().map(|h| h.priority).min().unwrap_or(0);
                list.push(PluginHookTarget {
                    plugin_id: scope.plugin_id.clone(),
                    priority: min_priority,
                    is_override,
                    handle: Arc::clone(&scope.handle),
                });
            }
            list
        };

        let mut override_targets = Vec::new();
        let mut pre_targets = Vec::new();
        let mut post_targets = Vec::new();

        for t in targets {
            if t.is_override {
                override_targets.push(t);
            } else if t.priority < 0 {
                pre_targets.push(t);
            } else {
                post_targets.push(t);
            }
        }

        if override_targets.len() > 1 {
            return Err(HookError::OverrideConflict {
                hook_point,
                existing_plugin: override_targets[0].plugin_id.clone(),
                new_plugin: override_targets[1].plugin_id.clone(),
            });
        }

        pre_targets.sort_by(|a, b| (a.priority, &a.plugin_id).cmp(&(b.priority, &b.plugin_id)));
        post_targets.sort_by(|a, b| (a.priority, &a.plugin_id).cmp(&(b.priority, &b.plugin_id)));

        let mut current_payload = payload;
        let mut was_modified = false;

        // 1. Pre-hooks (priority < 0)
        for t in pre_targets {
            match run_plugin_hook(
                &t.handle,
                &t.plugin_id,
                hook_point,
                current_payload.clone(),
                &self.inner.shared,
            )
            .await?
            {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => return Ok(HookDecision::Block { reason }),
                HookDecision::Modify { payload } => {
                    current_payload = payload;
                    was_modified = true;
                }
            }
        }

        // 2. Priority 0: either overriding Luau plugin OR default Rust handler
        if let Some(override_target) = override_targets.into_iter().next() {
            match run_plugin_hook(
                &override_target.handle,
                &override_target.plugin_id,
                hook_point,
                current_payload.clone(),
                &self.inner.shared,
            )
            .await?
            {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => return Ok(HookDecision::Block { reason }),
                HookDecision::Modify { payload } => {
                    current_payload = payload;
                    was_modified = true;
                }
            }
        } else {
            match default_rust_fn(current_payload.clone()).await? {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => return Ok(HookDecision::Block { reason }),
                HookDecision::Modify { payload } => {
                    current_payload = payload;
                    was_modified = true;
                }
            }
        }

        // 3. Post-hooks (priority >= 0)
        for t in post_targets {
            match run_plugin_hook(
                &t.handle,
                &t.plugin_id,
                hook_point,
                current_payload.clone(),
                &self.inner.shared,
            )
            .await?
            {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => return Ok(HookDecision::Block { reason }),
                HookDecision::Modify { payload } => {
                    current_payload = payload;
                    was_modified = true;
                }
            }
        }

        if was_modified {
            Ok(HookDecision::Modify {
                payload: current_payload,
            })
        } else {
            Ok(HookDecision::Continue)
        }
    }
}

async fn run_plugin_hook(
    handle: &PluginActorHandle,
    plugin_id: &str,
    hook_point: HookPoint,
    payload: serde_json::Value,
    shared: &HostSharedState,
) -> HookResult<HookDecision> {
    match handle.invoke_hook(hook_point, payload).await {
        Ok(decision) => Ok(decision),
        Err(err) => {
            shared.push_log(PluginLogEntry {
                plugin_id: plugin_id.to_string(),
                level: "error".to_string(),
                message: format!("hook '{}' failed: {err}", hook_point_name(hook_point)),
                created_at: Utc::now().to_rfc3339(),
            });
            Err(HookError::Luau(err))
        }
    }
}

/// Returns `true` if `new` requests any capability not already granted in `old`.
pub fn permissions_expanded(old: &PluginPermissions, new: &PluginPermissions) -> bool {
    if new.hooks.iter().any(|h| !old.hooks.contains(h)) {
        return true;
    }
    if new
        .override_hooks
        .iter()
        .any(|h| !old.override_hooks.contains(h))
    {
        return true;
    }
    if kv_rank(new.kv) > kv_rank(old.kv) {
        return true;
    }
    if memory_rank(new.memory) > memory_rank(old.memory) {
        return true;
    }
    if new
        .http_domains
        .iter()
        .any(|d| !old.http_domains.contains(d))
    {
        return true;
    }
    if new.secrets.iter().any(|s| !old.secrets.contains(s)) {
        return true;
    }
    if new.ui && !old.ui {
        return true;
    }
    false
}

fn kv_rank(p: KvPermission) -> u8 {
    match p {
        KvPermission::None => 0,
        KvPermission::Read => 1,
        KvPermission::ReadWrite => 2,
    }
}

fn memory_rank(p: MemoryPermission) -> u8 {
    match p {
        MemoryPermission::None => 0,
        MemoryPermission::Read => 1,
        MemoryPermission::ReadWrite => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::SetVaultKeyRequest;
    use std::sync::atomic::{AtomicBool, Ordering};
    use uuid::Uuid;

    struct TestEnv {
        dir: PathBuf,
        plugins_dir: PathBuf,
        db: Db,
        vault: Vault,
        gate: ApprovalGate,
        mgr: PluginManager,
    }

    impl TestEnv {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("kumo_hooks_{label}_{}", Uuid::new_v4().simple()));
            let plugins_dir = dir.join("plugins");
            std::fs::create_dir_all(&plugins_dir).unwrap();
            let db = Db::open_in_memory().unwrap();
            let vault =
                Vault::open(dir.join("vault.json"), Some("test-master-passphrase")).unwrap();
            let (tx, _rx) = broadcast::channel(64);
            let gate = ApprovalGate::with_broadcaster(db.clone(), tx.clone());
            let mgr = PluginManager::new(&plugins_dir, db.clone(), vault.clone(), gate.clone(), tx);
            Self {
                dir,
                plugins_dir,
                db,
                vault,
                gate,
                mgr,
            }
        }

        fn write_plugin(&self, id: &str, toml: &str, script: &str) {
            let pdir = self.plugins_dir.join(id);
            std::fs::create_dir_all(&pdir).unwrap();
            std::fs::write(pdir.join("kumo.toml"), toml).unwrap();
            std::fs::write(pdir.join("init.luau"), script).unwrap();
        }
    }

    impl Drop for TestEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn override_hook_replaces_default_rust_and_rejects_dual_overrides() {
        let env = TestEnv::new("override");

        env.write_plugin(
            "pre-hook",
            r#"
[plugin]
id = "pre-hook"
name = "Pre Hook"
version = "0.1.0"
entry = "init.luau"

[permissions]
hooks = ["on_before_compact"]
"#,
            r#"
kumo.on("on_before_compact", { priority = -10 }, function(payload)
    payload.trace = (payload.trace or "") .. "pre>"
    return { action = "modify", payload = payload }
end)
"#,
        );

        env.write_plugin(
            "override-one",
            r#"
[plugin]
id = "override-one"
name = "Override One"
version = "0.1.0"
entry = "init.luau"

[permissions]
override_hooks = ["on_before_compact"]
"#,
            r#"
kumo.on("on_before_compact", { override = true }, function(payload)
    payload.trace = (payload.trace or "") .. "override>"
    return { action = "modify", payload = payload }
end)
"#,
        );

        env.write_plugin(
            "post-hook",
            r#"
[plugin]
id = "post-hook"
name = "Post Hook"
version = "0.1.0"
entry = "init.luau"

[permissions]
hooks = ["on_before_compact"]
"#,
            r#"
kumo.on("on_before_compact", { priority = 10 }, function(payload)
    payload.trace = (payload.trace or "") .. "post"
    return { action = "modify", payload = payload }
end)
"#,
        );

        env.mgr
            .load_or_reload_plugin("pre-hook", true)
            .await
            .unwrap();
        env.mgr
            .load_or_reload_plugin("override-one", true)
            .await
            .unwrap();
        env.mgr
            .load_or_reload_plugin("post-hook", true)
            .await
            .unwrap();

        let default_called = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&default_called);

        let decision = env
            .mgr
            .invoke_hook_pipeline(
                HookPoint::OnBeforeCompact,
                serde_json::json!({ "trace": "" }),
                move |mut p| async move {
                    flag.store(true, Ordering::SeqCst);
                    p["trace"] =
                        serde_json::json!(format!("{}rust>", p["trace"].as_str().unwrap_or("")));
                    Ok(HookDecision::Modify { payload: p })
                },
            )
            .await
            .unwrap();

        assert!(!default_called.load(Ordering::SeqCst));
        match decision {
            HookDecision::Modify { payload } => {
                assert_eq!(payload["trace"], "pre>override>post");
            }
            other => panic!("expected Modify, got {other:?}"),
        }

        // Second plugin attempting override = true on the same hook must be rejected cleanly
        env.write_plugin(
            "override-two",
            r#"
[plugin]
id = "override-two"
name = "Override Two"
version = "0.1.0"
entry = "init.luau"

[permissions]
override_hooks = ["on_before_compact"]
"#,
            r#"
kumo.on("on_before_compact", { override = true }, function(payload)
    return { action = "continue" }
end)
"#,
        );

        let err = env
            .mgr
            .load_or_reload_plugin("override-two", true)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            HookError::OverrideConflict {
                hook_point: HookPoint::OnBeforeCompact,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn hot_reload_rollback_keeps_previous_working_handle_active() {
        let env = TestEnv::new("rollback");

        env.write_plugin(
            "greeter",
            r#"
[plugin]
id = "greeter"
name = "Greeter"
version = "0.1.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
"#,
            r#"
kumo.tool({
    name = "greet_version",
    description = "Returns version",
    parameters = { type = "object", properties = {} }
}, function(_args)
    return { version = "v1" }
end)

kumo.ui.register_panel("greeter-panel", "Greeter Panel", function(_action)
    return {
        blocks = {
            { type = "badge", label = "v1", tone = "success" }
        }
    }
end)
"#,
        );

        let v1 = env
            .mgr
            .load_or_reload_plugin("greeter", true)
            .await
            .unwrap();
        assert_eq!(v1.status, PluginStatus::Active);

        let out1 = env
            .mgr
            .invoke_plugin_tool("greet_version", serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(out1["version"], "v1");

        // Break the plugin script with a syntax error
        env.write_plugin(
            "greeter",
            r#"
[plugin]
id = "greeter"
name = "Greeter"
version = "0.2.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
"#,
            "this is invalid luau syntax !!! ((",
        );

        let reload_err = env.mgr.load_or_reload_plugin("greeter", true).await;
        assert!(reload_err.is_err());

        // Previous v1 handle and panel MUST remain active!
        let out_after = env
            .mgr
            .invoke_plugin_tool("greet_version", serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(out_after["version"], "v1");

        let panels = env.mgr.list_panels().await;
        assert_eq!(panels.len(), 1);
        assert_eq!(panels[0].id, "greeter-panel");

        let plugins = env.mgr.list_plugins().await;
        assert_eq!(plugins[0].status, PluginStatus::Active);
        assert!(plugins[0]
            .error_message
            .as_deref()
            .unwrap()
            .contains("rolled back"));
    }

    #[tokio::test]
    async fn permission_gate_and_core_bridge_kv_and_panels_work() {
        let env = TestEnv::new("perms");
        env.vault
            .set_secret(SetVaultKeyRequest {
                key_name: "demo_token".into(),
                secret_value: "secret-123456".into(),
                provider_hint: None,
            })
            .unwrap();

        env.write_plugin(
            "counter",
            r#"
[plugin]
id = "counter"
name = "Counter"
version = "0.1.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
"#,
            r#"
kumo.ui.register_panel("counter-panel", "Counter", function(action)
    local cur = kumo.kv.get("count") or 0
    if action and action.action_id == "inc" then
        cur = cur + 1
        kumo.kv.set("count", cur)
        kumo.log.info("incremented count to " .. tostring(cur))
    end
    return {
        blocks = {
            { type = "stat", label = "Count", value = tostring(cur), tone = "info" },
            { type = "button", action_id = "inc", label = "+1", tone = "success" }
        }
    }
end)
"#,
        );

        // Without approve_permissions=true, new plugin goes to PendingApproval and creates an ApprovalRequest
        let pending = env
            .mgr
            .load_or_reload_plugin("counter", false)
            .await
            .unwrap();
        assert_eq!(pending.status, PluginStatus::PendingApproval);
        assert!(env.mgr.list_panels().await.is_empty());

        let approvals = env.gate.list(Some(ApprovalStatus::Pending)).await.unwrap();
        assert_eq!(approvals.len(), 1);
        assert_eq!(approvals[0].kind, ApprovalKind::PluginPermission);

        // Approve via PluginManager
        let active = env.mgr.approve_plugin("counter").await.unwrap();
        assert_eq!(active.status, PluginStatus::Active);

        // Dispatch UI action and check KV persistence + logs
        let res = env
            .mgr
            .dispatch_panel_action(
                "counter-panel",
                UiActionRequest {
                    panel_id: "counter-panel".into(),
                    action_id: "inc".into(),
                    payload: serde_json::json!({}),
                },
            )
            .await
            .unwrap();
        assert!(res.ok);
        assert_eq!(
            env.db.kv_get("counter", "count").await.unwrap(),
            Some(serde_json::json!(1))
        );
        let logs = env.mgr.list_logs(Some("counter"));
        assert_eq!(logs.len(), 1);
        assert!(logs[0].message.contains("incremented count to 1"));

        // Expanding permissions in manifest triggers PendingApproval again when reloaded without approval
        env.write_plugin(
            "counter",
            r#"
[plugin]
id = "counter"
name = "Counter"
version = "0.2.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
http_domains = ["api.example.com"]
"#,
            r#"
kumo.ui.register_panel("counter-panel", "Counter", function(_action)
    return { blocks = {} }
end)
"#,
        );

        let expanded = env
            .mgr
            .load_or_reload_plugin("counter", false)
            .await
            .unwrap();
        assert_eq!(expanded.status, PluginStatus::PendingApproval);
    }
}
