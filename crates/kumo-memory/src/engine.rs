use std::path::PathBuf;

use tokio::sync::broadcast;

use kumo_hooks::PluginManager;
use kumo_proto::EventEnvelope;
use kumo_store::Db;

use super::config::MemoryConfig;

/// Default Rust Memory & Compaction Engine.
#[derive(Clone)]
pub struct MemoryEngine {
    pub(crate) db: Db,
    pub(crate) plugin_manager: PluginManager,
    pub(crate) event_tx: broadcast::Sender<EventEnvelope>,
    pub(crate) config: MemoryConfig,
}

impl MemoryEngine {
    pub fn new(
        db: Db,
        plugin_manager: PluginManager,
        event_tx: broadcast::Sender<EventEnvelope>,
        config: MemoryConfig,
    ) -> Self {
        Self {
            db,
            plugin_manager,
            event_tx,
            config,
        }
    }

    pub fn config(&self) -> &MemoryConfig {
        &self.config
    }

    /// Overrides the workspace root used for `artifacts/tool_output` offloads.
    ///
    /// The process cwd is a poor default for a daemon, so the orchestrator should set the same
    /// workspace root it hands to the tool executor.
    pub fn with_workspace_root(mut self, workspace_root: impl Into<PathBuf>) -> Self {
        self.config.workspace_root = Some(workspace_root.into());
        self
    }
}
