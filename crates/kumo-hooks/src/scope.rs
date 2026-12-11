use std::sync::Arc;

use chrono::Utc;
use kumo_luau::{PluginActorHandle, RegisteredHook, RegisteredPanel, RegisteredTool};
use kumo_proto::PluginManifest;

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
    pub(crate) fn from_handle(manifest: PluginManifest, handle: PluginActorHandle) -> Self {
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
