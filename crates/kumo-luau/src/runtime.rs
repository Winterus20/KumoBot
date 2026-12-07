//! Sandboxed Luau VM actor runtime with memory limits and CPU deadline interrupts.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use kumo_proto::hooks::{HookDecision, HookPoint};
use kumo_proto::plugin::PluginManifest;
use kumo_proto::ui::{UiActionRequest, UiBlock, UiPanel};
use mlua::serde::DeserializeOptions;
use mlua::{Function, Lua, LuaSerdeExt, Value, VmState};
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot};

pub use crate::host_api::{RegisteredHook, RegisteredPanel, RegisteredTool};

use crate::bridge::LuauHostBridge;
use crate::host_api::{install_kumo_api, now_rfc3339, CpuDeadline, PluginRegistry};
use crate::manifest::validate_manifest;
use crate::{LuauError, Result};

const ACTOR_QUEUE_CAPACITY: usize = 64;

type InitMetadata = (Vec<RegisteredHook>, Vec<RegisteredTool>, Vec<RegisteredPanel>);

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

fn run_plugin_actor(
    manifest: Arc<PluginManifest>,
    script_source: String,
    bridge: Arc<dyn LuauHostBridge>,
    mut rx: mpsc::Receiver<ActorCommand>,
    init_tx: oneshot::Sender<Result<InitMetadata>>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            let _ = init_tx.send(Err(LuauError::Io(err)));
            return;
        }
    };

    rt.block_on(async move {
        let lua = Lua::new();
        let registry = Arc::new(Mutex::new(PluginRegistry::default()));
        let cpu = CpuDeadline::new();

        if let Err(err) = install_kumo_api(
            &lua,
            Arc::clone(&manifest),
            Arc::clone(&bridge),
            Arc::clone(&registry),
            cpu.clone(),
        ) {
            let _ = init_tx.send(Err(err));
            return;
        }

        // Defense-in-depth: strip any filesystem/module loaders (e.g. mlua's default `require`)
        // before freezing globals via `lua.sandbox(true)`.
        {
            let globals = lua.globals();
            for dangerous in ["io", "package", "loadfile", "dofile", "require"] {
                if let Err(err) = globals.set(dangerous, Value::Nil) {
                    let _ = init_tx.send(Err(LuauError::Lua(err)));
                    return;
                }
            }
        }

        if let Err(err) = lua.sandbox(true) {
            let _ = init_tx.send(Err(LuauError::Lua(err)));
            return;
        }

        let memory_limit_bytes = (manifest.limits.memory_mb as usize) * 1024 * 1024;
        if let Err(err) = lua.set_memory_limit(memory_limit_bytes) {
            let _ = init_tx.send(Err(LuauError::Lua(err)));
            return;
        }

        let cpu_limit_ms = manifest.limits.cpu_ms_per_call;
        let plugin_id_for_interrupt = manifest.plugin.id.clone();
        let cpu_for_interrupt = cpu.clone();
        lua.set_interrupt(move |_lua| {
            if cpu_for_interrupt.is_expired() {
                return Err(mlua::Error::external(LuauError::CpuLimitExceeded {
                    plugin_id: plugin_id_for_interrupt.clone(),
                    cpu_ms: cpu_limit_ms,
                }));
            }
            Ok(VmState::Continue)
        });

        let chunk_name = format!("@{}", manifest.plugin.entry);
        cpu.arm(cpu_limit_ms);
        let load_res = lua
            .load(&script_source)
            .set_name(chunk_name)
            .exec_async()
            .await;
        cpu.disarm();

        if let Err(err) = load_res {
            let _ = init_tx.send(Err(map_lua_error(err)));
            return;
        }

        let metadata = match collect_registry_metadata(&registry) {
            Ok(meta) => meta,
            Err(err) => {
                let _ = init_tx.send(Err(err));
                return;
            }
        };

        if init_tx.send(Ok(metadata)).is_err() {
            return;
        }

        while let Some(cmd) = rx.recv().await {
            match cmd {
                ActorCommand::InvokeHook {
                    hook_point,
                    payload,
                    reply,
                } => {
                    let res =
                        execute_hook(&lua, &registry, &cpu, cpu_limit_ms, hook_point, payload)
                            .await;
                    let _ = reply.send(res);
                }
                ActorCommand::InvokeTool { name, args, reply } => {
                    let res =
                        execute_tool(&lua, &registry, &cpu, cpu_limit_ms, &name, args).await;
                    let _ = reply.send(res);
                }
                ActorCommand::RenderPanel {
                    panel_id,
                    action,
                    reply,
                } => {
                    let res = execute_render_panel(
                        &lua,
                        &registry,
                        &cpu,
                        cpu_limit_ms,
                        &manifest.plugin.id,
                        &panel_id,
                        action,
                    )
                    .await;
                    let _ = reply.send(res);
                }
                ActorCommand::Shutdown { reply } => {
                    let _ = reply.send(());
                    break;
                }
            }
        }
    });
}

fn collect_registry_metadata(
    registry: &Arc<Mutex<PluginRegistry>>,
) -> Result<InitMetadata> {
    let reg = registry
        .lock()
        .map_err(|_| LuauError::Bridge("plugin registry mutex poisoned".into()))?;
    let hooks = reg.hooks.iter().map(|h| h.info.clone()).collect();
    let tools = reg.tools.values().map(|t| t.info.clone()).collect();
    let panels = reg.panels.values().map(|p| p.info.clone()).collect();
    Ok((hooks, tools, panels))
}

async fn execute_hook(
    lua: &Lua,
    registry: &Arc<Mutex<PluginRegistry>>,
    cpu: &CpuDeadline,
    cpu_limit_ms: u64,
    hook_point: HookPoint,
    initial_payload: serde_json::Value,
) -> Result<HookDecision> {
    let matching_funcs: Vec<Function> = {
        let reg = registry
            .lock()
            .map_err(|_| LuauError::Bridge("plugin registry mutex poisoned".into()))?;
        let mut entries: Vec<(i32, usize, Function)> = Vec::new();
        for (idx, entry) in reg.hooks.iter().enumerate() {
            if entry.info.hook_point == hook_point {
                let func = lua.registry_value::<Function>(&entry.func)?;
                entries.push((entry.info.priority, idx, func));
            }
        }
        entries.sort_by_key(|(priority, idx, _)| (*priority, *idx));
        entries.into_iter().map(|(_, _, f)| f).collect()
    };

    if matching_funcs.is_empty() {
        return Ok(HookDecision::Continue);
    }

    let mut current_payload = initial_payload;
    let mut was_modified = false;

    for func in matching_funcs {
        let lua_payload = lua.to_value(&current_payload)?;
        cpu.arm(cpu_limit_ms);
        let res = func.call_async::<Value>(lua_payload).await;
        cpu.disarm();

        let val = match res {
            Ok(v) => v,
            Err(err) => {
                let _ = lua.gc_collect();
                return Err(map_lua_error(err));
            }
        };

        let decision = parse_hook_decision(lua, val)?;
        match decision {
            HookDecision::Continue => {}
            HookDecision::Block { reason } => {
                return Ok(HookDecision::Block { reason });
            }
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

fn parse_hook_decision(lua: &Lua, val: Value) -> Result<HookDecision> {
    match val {
        Value::Nil => Ok(HookDecision::Continue),
        other => {
            let decision: HookDecision = lua.from_value(other)?;
            Ok(decision)
        }
    }
}

async fn execute_tool(
    lua: &Lua,
    registry: &Arc<Mutex<PluginRegistry>>,
    cpu: &CpuDeadline,
    cpu_limit_ms: u64,
    name: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value> {
    let func = {
        let reg = registry
            .lock()
            .map_err(|_| LuauError::Bridge("plugin registry mutex poisoned".into()))?;
        let entry = reg
            .tools
            .get(name)
            .ok_or_else(|| LuauError::ToolNotFound(name.to_string()))?;
        lua.registry_value::<Function>(&entry.func)?
    };

    let lua_args = lua.to_value(&args)?;
    cpu.arm(cpu_limit_ms);
    let res = func.call_async::<Value>(lua_args).await;
    cpu.disarm();

    let val = match res {
        Ok(v) => v,
        Err(err) => {
            let _ = lua.gc_collect();
            return Err(map_lua_error(err));
        }
    };

    match val {
        Value::Nil => Ok(serde_json::Value::Null),
        other => Ok(lua.from_value::<serde_json::Value>(other)?),
    }
}

#[derive(Deserialize)]
struct PanelRenderTable {
    title: Option<String>,
    blocks: Vec<UiBlock>,
}

async fn execute_render_panel(
    lua: &Lua,
    registry: &Arc<Mutex<PluginRegistry>>,
    cpu: &CpuDeadline,
    cpu_limit_ms: u64,
    plugin_id: &str,
    panel_id: &str,
    action: Option<UiActionRequest>,
) -> Result<UiPanel> {
    let (default_title, func) = {
        let reg = registry
            .lock()
            .map_err(|_| LuauError::Bridge("plugin registry mutex poisoned".into()))?;
        let entry = reg
            .panels
            .get(panel_id)
            .ok_or_else(|| LuauError::PanelNotFound(panel_id.to_string()))?;
        let func = lua.registry_value::<Function>(&entry.func)?;
        (entry.info.title.clone(), func)
    };

    let lua_action = match action {
        Some(act) => lua.to_value(&act)?,
        None => Value::Nil,
    };

    cpu.arm(cpu_limit_ms);
    let res = func.call_async::<Value>(lua_action).await;
    cpu.disarm();

    let val = match res {
        Ok(v) => v,
        Err(err) => {
            let _ = lua.gc_collect();
            return Err(map_lua_error(err));
        }
    };

    let (title, blocks) = match val {
        Value::Nil => (default_title, Vec::new()),
        Value::Table(tbl) => {
            let opts = DeserializeOptions::new().encode_empty_tables_as_array(true);
            if tbl.contains_key("blocks")? {
                let parsed: PanelRenderTable = lua.from_value_with(Value::Table(tbl), opts)?;
                (parsed.title.unwrap_or(default_title), parsed.blocks)
            } else {
                let blocks: Vec<UiBlock> = lua.from_value_with(Value::Table(tbl), opts)?;
                (default_title, blocks)
            }
        }
        other => {
            return Err(LuauError::Lua(mlua::Error::RuntimeError(format!(
                "panel render_fn must return a block array or {{ blocks = ... }}, got {}",
                other.type_name()
            ))));
        }
    };

    Ok(UiPanel {
        id: panel_id.to_string(),
        plugin_id: plugin_id.to_string(),
        title,
        blocks,
        updated_at: now_rfc3339(),
    })
}

fn map_lua_error(err: mlua::Error) -> LuauError {
    let mut cur: &mlua::Error = &err;
    while let mlua::Error::CallbackError { cause, .. } = cur {
        cur = cause.as_ref();
    }
    if let mlua::Error::ExternalError(ref arc_err) = cur {
        if let Some(luau_err) = arc_err.downcast_ref::<LuauError>() {
            return match luau_err {
                LuauError::PermissionDenied(msg) => LuauError::PermissionDenied(msg.clone()),
                LuauError::InvalidUrl(msg) => LuauError::InvalidUrl(msg.clone()),
                LuauError::DomainNotAllowed { plugin_id, host } => LuauError::DomainNotAllowed {
                    plugin_id: plugin_id.clone(),
                    host: host.clone(),
                },
                LuauError::CpuLimitExceeded { plugin_id, cpu_ms } => LuauError::CpuLimitExceeded {
                    plugin_id: plugin_id.clone(),
                    cpu_ms: *cpu_ms,
                },
                LuauError::Bridge(msg) => LuauError::Bridge(msg.clone()),
                LuauError::ManifestValidation(msg) => LuauError::ManifestValidation(msg.clone()),
                other => LuauError::Bridge(other.to_string()),
            };
        }
    }
    if let mlua::Error::MemoryError(msg) = cur {
        return LuauError::Lua(mlua::Error::MemoryError(msg.clone()));
    }
    LuauError::Lua(err)
}
