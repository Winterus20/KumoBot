use super::*;
use kumo_proto::plugin::KvPermission;
use mlua::Table;

use crate::LuauError;

pub(super) fn install_kv_api(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let kv = lua.create_table()?;

    // kumo.kv.get(key)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        let cpu = cpu.clone();
        kv.set(
            "get",
            lua.create_async_function(move |lua, key: String| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    if manifest.permissions.kv == KvPermission::None {
                        return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                            "kv read is not permitted for plugin '{}'",
                            manifest.plugin.id
                        ))));
                    }
                    let val = await_host_bridge(&cpu, bridge.kv_get(&manifest.plugin.id, &key))
                        .await
                        .map_err(mlua::Error::external)?;
                    match val {
                        Some(json) => lua.to_value(&json),
                        None => Ok(Value::Nil),
                    }
                }
            })?,
        )?;
    }

    // kumo.kv.set(key, val)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        let cpu = cpu.clone();
        kv.set(
            "set",
            lua.create_async_function(move |lua, (key, val): (String, Value)| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    if manifest.permissions.kv != KvPermission::ReadWrite {
                        return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                            "kv write requires 'read_write' permission for plugin '{}'",
                            manifest.plugin.id
                        ))));
                    }
                    let json_val = lua_value_to_json(&lua, val)?;
                    await_host_bridge(&cpu, bridge.kv_set(&manifest.plugin.id, &key, json_val))
                        .await
                        .map_err(mlua::Error::external)?;
                    Ok(())
                }
            })?,
        )?;
    }

    // kumo.kv.delete(key)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        kv.set(
            "delete",
            lua.create_async_function(move |_lua, key: String| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    if manifest.permissions.kv != KvPermission::ReadWrite {
                        return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                            "kv delete requires 'read_write' permission for plugin '{}'",
                            manifest.plugin.id
                        ))));
                    }
                    let deleted =
                        await_host_bridge(&cpu, bridge.kv_delete(&manifest.plugin.id, &key))
                            .await
                            .map_err(mlua::Error::external)?;
                    Ok(deleted)
                }
            })?,
        )?;
    }

    kv.set_readonly(true);
    kumo.set("kv", kv)?;
    Ok(())
}
