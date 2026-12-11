use super::*;
use kumo_proto::ui::UiPanel;
use mlua::{Function, Table};

use crate::LuauError;

pub(super) fn install_ui_api(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    registry: Arc<Mutex<PluginRegistry>>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let ui = lua.create_table()?;

    ui.set(
        "register_panel",
        lua.create_async_function(
            move |lua, (id, title, render_fn): (String, String, Function)| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let registry = Arc::clone(&registry);
                let cpu = cpu.clone();
                async move {
                    if !manifest.permissions.ui {
                        return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                            "ui is not permitted for plugin '{}'",
                            manifest.plugin.id
                        ))));
                    }
                    let id = id.trim().to_string();
                    let title = title.trim().to_string();
                    if id.is_empty() || title.is_empty() {
                        return Err(mlua::Error::RuntimeError(
                            "kumo.ui.register_panel requires non-empty 'id' and 'title'".into(),
                        ));
                    }

                    let func_key = lua.create_registry_value(render_fn)?;
                    let registered = RegisteredPanel {
                        id: id.clone(),
                        plugin_id: manifest.plugin.id.clone(),
                        title: title.clone(),
                    };

                    {
                        let mut reg = registry.lock().map_err(|_| {
                            mlua::Error::RuntimeError("plugin registry mutex poisoned".into())
                        })?;
                        reg.panels.insert(
                            id.clone(),
                            PanelEntry {
                                info: registered,
                                func: func_key,
                            },
                        );
                    }

                    let panel = UiPanel {
                        id,
                        plugin_id: manifest.plugin.id.clone(),
                        title,
                        blocks: Vec::new(),
                        updated_at: now_rfc3339(),
                    };
                    await_host_bridge(&cpu, bridge.register_ui_panel(&manifest.plugin.id, panel))
                        .await
                        .map_err(mlua::Error::external)?;
                    Ok(())
                }
            },
        )?,
    )?;

    ui.set_readonly(true);
    kumo.set("ui", ui)?;
    Ok(())
}
