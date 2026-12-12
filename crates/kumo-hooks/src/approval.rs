use std::collections::HashSet;
use std::sync::{Arc, Weak};

use chrono::Utc;
use tokio::sync::broadcast;

use kumo_luau::PluginActorHandle;
use kumo_proto::{
    ApprovalDecision, ApprovalKind, ApprovalRequest, ApprovalStatus, DecideApprovalRequest,
    EventEnvelope, EventKind, PluginManifest, PluginPermissions, PluginStatus, PluginSummary,
};

use super::error::{HookError, HookResult};
use super::manager::{
    ApprovedPermissionsRecord, PluginManager, PluginManagerInner, PluginRecord,
    APPROVED_PERMISSIONS_KV_NAMESPACE,
};

impl PluginManager {
    pub(crate) fn spawn_approval_listener(&self, event_tx: broadcast::Sender<EventEnvelope>) {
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
                                &EventKind::PluginReloaded {
                                    plugin: Box::new(summary),
                                },
                            )
                            .await;
                    }
                }
            }
            ApprovalStatus::Pending => {}
        }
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
                        always: false,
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
                                    always: false,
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

    pub(crate) async fn stage_pending_approval(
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
                    plugin: Box::new(summary.clone()),
                },
            )
            .await;

        Ok(summary)
    }

    pub(crate) async fn check_override_conflicts(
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

    pub(crate) async fn load_approved_permissions(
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

    pub(crate) async fn save_approved_permissions(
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
}
