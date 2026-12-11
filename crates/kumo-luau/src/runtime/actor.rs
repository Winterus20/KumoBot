use mlua::{Lua, Value, VmState};

use super::execute::{execute_hook, execute_render_panel, execute_tool, map_lua_error};
use super::*;

use crate::host_api::{install_kumo_api, CpuDeadline, PluginRegistry};

pub(super) fn run_plugin_actor(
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
                    let res = execute_tool(&lua, &registry, &cpu, cpu_limit_ms, &name, args).await;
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

fn collect_registry_metadata(registry: &Arc<Mutex<PluginRegistry>>) -> Result<InitMetadata> {
    let reg = registry
        .lock()
        .map_err(|_| LuauError::Bridge("plugin registry mutex poisoned".into()))?;
    let hooks = reg.hooks.iter().map(|h| h.info.clone()).collect();
    let tools = reg.tools.values().map(|t| t.info.clone()).collect();
    let panels = reg.panels.values().map(|p| p.info.clone()).collect();
    Ok((hooks, tools, panels))
}
