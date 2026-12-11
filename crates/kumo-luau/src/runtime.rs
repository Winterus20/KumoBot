//! Sandboxed Luau VM actor runtime with memory limits and CPU deadline interrupts.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use kumo_proto::hooks::{HookDecision, HookPoint};
use kumo_proto::plugin::PluginManifest;
use kumo_proto::ui::{UiActionRequest, UiPanel};
use tokio::sync::{mpsc, oneshot};

pub use crate::host_api::{RegisteredHook, RegisteredPanel, RegisteredTool};

use crate::bridge::LuauHostBridge;
use crate::manifest::validate_manifest;
use crate::{LuauError, Result};

mod actor;
mod execute;

use actor::run_plugin_actor;

const ACTOR_QUEUE_CAPACITY: usize = 64;

type InitMetadata = (
    Vec<RegisteredHook>,
    Vec<RegisteredTool>,
    Vec<RegisteredPanel>,
);

enum ActorCommand {
    InvokeHook {
        hook_point: HookPoint,
        payload: serde_json::Value,
        reply: oneshot::Sender<Result<HookDecision>>,
    },
    InvokeTool {
        name: String,
        args: serde_json::Value,
        reply: oneshot::Sender<Result<serde_json::Value>>,
    },
    RenderPanel {
        panel_id: String,
        action: Option<UiActionRequest>,
        reply: oneshot::Sender<Result<UiPanel>>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

/// Handle to an isolated Luau plugin actor running on its own dedicated OS thread.
///
/// Each handle owns exactly one `mlua::Lua` VM that is never shared concurrently across
/// Tokio tasks; all calls are serialized through an `mpsc` actor mailbox.
pub struct PluginActorHandle {
    manifest: Arc<PluginManifest>,
    hooks: Vec<RegisteredHook>,
    tools: Vec<RegisteredTool>,
    panels: Vec<RegisteredPanel>,
    tx: mpsc::Sender<ActorCommand>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl PluginActorHandle {
    /// Validates `manifest`, spawns an isolated OS thread with a sandboxed Luau VM,
    /// installs `kumo.*`, executes `script_source`, and returns a handle ready for invocations.
    pub async fn load(
        manifest: PluginManifest,
        script_source: impl Into<String>,
        bridge: Arc<dyn LuauHostBridge>,
    ) -> Result<Self> {
        validate_manifest(&manifest)?;
        let manifest = Arc::new(manifest);
        let script_source = script_source.into();

        let (tx, rx) = mpsc::channel::<ActorCommand>(ACTOR_QUEUE_CAPACITY);
        let (init_tx, init_rx) = oneshot::channel::<Result<InitMetadata>>();

        let thread_name = format!("kumo-luau-{}", manifest.plugin.id);
        let actor_manifest = Arc::clone(&manifest);

        let join_handle = std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                run_plugin_actor(actor_manifest, script_source, bridge, rx, init_tx);
            })?;

        let (hooks, tools, panels) = match init_rx.await {
            Ok(Ok(meta)) => meta,
            Ok(Err(err)) => {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = join_handle.join();
                })
                .await;
                return Err(err);
            }
            Err(_) => {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = join_handle.join();
                })
                .await;
                return Err(LuauError::ActorClosed);
            }
        };

        Ok(Self {
            manifest,
            hooks,
            tools,
            panels,
            tx,
            join_handle: Mutex::new(Some(join_handle)),
        })
    }

    /// Returns the validated manifest for this plugin.
    pub fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    /// Returns the plugin identifier (`manifest.plugin.id`).
    pub fn plugin_id(&self) -> &str {
        &self.manifest.plugin.id
    }

    /// Returns all hooks registered by this plugin during initialization.
    pub fn registered_hooks(&self) -> &[RegisteredHook] {
        &self.hooks
    }

    /// Returns all LLM-callable tools registered by this plugin during initialization.
    pub fn registered_tools(&self) -> &[RegisteredTool] {
        &self.tools
    }

    /// Returns all Server-Driven UI panels registered by this plugin during initialization.
    pub fn registered_panels(&self) -> &[RegisteredPanel] {
        &self.panels
    }

    /// Invokes all handlers registered by this plugin for `hook_point` in priority order.
    pub async fn invoke_hook(
        &self,
        hook_point: HookPoint,
        payload: serde_json::Value,
    ) -> Result<HookDecision> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::InvokeHook {
                hook_point,
                payload,
                reply: reply_tx,
            })
            .await
            .map_err(|_| LuauError::ActorClosed)?;
        reply_rx.await.map_err(|_| LuauError::ActorClosed)?
    }

    /// Invokes a tool registered by this plugin via `kumo.tool`.
    pub async fn invoke_tool(
        &self,
        name: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::InvokeTool {
                name: name.to_string(),
                args,
                reply: reply_tx,
            })
            .await
            .map_err(|_| LuauError::ActorClosed)?;
        reply_rx.await.map_err(|_| LuauError::ActorClosed)?
    }

    /// Renders a UI panel registered via `kumo.ui.register_panel`, optionally handling a client action.
    pub async fn render_panel(
        &self,
        panel_id: &str,
        action_opt: Option<UiActionRequest>,
    ) -> Result<UiPanel> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::RenderPanel {
                panel_id: panel_id.to_string(),
                action: action_opt,
                reply: reply_tx,
            })
            .await
            .map_err(|_| LuauError::ActorClosed)?;
        reply_rx.await.map_err(|_| LuauError::ActorClosed)?
    }

    /// Gracefully shuts down the plugin actor thread and destroys its Luau VM.
    pub async fn shutdown(&self) -> Result<()> {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(ActorCommand::Shutdown { reply: reply_tx })
            .await
            .is_ok()
        {
            let _ = reply_rx.await;
        }

        let handle = self
            .join_handle
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = handle.join();
            })
            .await;
        }
        Ok(())
    }
}
