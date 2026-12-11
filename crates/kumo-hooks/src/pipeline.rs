use std::future::Future;
use std::sync::Arc;

use chrono::Utc;
use kumo_luau::{hook_point_name, PluginActorHandle, RegisteredHook};
use kumo_proto::{
    HookDecision, HookPoint, KvPermission, MemoryPermission, PluginLogEntry, PluginPermissions,
};

use super::bridge::HostSharedState;
use super::error::{HookError, HookResult};
use super::manager::PluginManager;

impl PluginManager {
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
