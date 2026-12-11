use std::sync::Arc;

use kumo_luau::{PluginActorHandle, RegisteredTool};
use kumo_proto::{
    EventKind, PluginLogEntry, PluginSummary, UiActionRequest, UiActionResponse, UiPanel,
};

use super::error::{HookError, HookResult};
use super::manager::PluginManager;

impl PluginManager {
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
}
