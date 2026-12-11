use super::*;
use kumo_proto::plugin::MemoryPermission;
use mlua::Table;

use crate::bridge::LuauMemoryInput;
use crate::LuauError;

pub(super) fn install_memory_api(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let memory = lua.create_table()?;

    // kumo.memory.search(query, limit?)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        let cpu = cpu.clone();
        memory.set(
            "search",
            lua.create_async_function(move |lua, (query, limit): (String, Option<usize>)| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    if manifest.permissions.memory == MemoryPermission::None {
                        return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                            "memory search is not permitted for plugin '{}'",
                            manifest.plugin.id
                        ))));
                    }
                    let limit = limit.unwrap_or(10).clamp(1, 100);
                    let items = await_host_bridge(
                        &cpu,
                        bridge.memory_search(&manifest.plugin.id, &query, limit),
                    )
                    .await
                    .map_err(mlua::Error::external)?;
                    lua.to_value(&items)
                }
            })?,
        )?;
    }

    // kumo.memory.add(item)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        memory.set(
            "add",
            lua.create_async_function(move |lua, item: Value| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    if manifest.permissions.memory != MemoryPermission::ReadWrite {
                        return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                            "memory write requires 'read_write' permission for plugin '{}'",
                            manifest.plugin.id
                        ))));
                    }
                    let input = parse_memory_input(item)?;
                    let created =
                        await_host_bridge(&cpu, bridge.memory_add(&manifest.plugin.id, input))
                            .await
                            .map_err(mlua::Error::external)?;
                    lua.to_value(&created)
                }
            })?,
        )?;
    }

    memory.set_readonly(true);
    kumo.set("memory", memory)?;
    Ok(())
}

fn parse_memory_input(item: Value) -> mlua::Result<LuauMemoryInput> {
    match item {
        Value::String(s) => {
            let content = s.to_str()?.trim().to_string();
            if content.is_empty() {
                return Err(mlua::Error::RuntimeError(
                    "kumo.memory.add content must not be empty".into(),
                ));
            }
            Ok(LuauMemoryInput {
                bot_id: None,
                scope: None,
                kind: "note".to_string(),
                content,
            })
        }
        Value::Table(tbl) => {
            let content: String = tbl.get("content").map_err(|_| {
                mlua::Error::RuntimeError("kumo.memory.add requires string 'content'".into())
            })?;
            if content.trim().is_empty() {
                return Err(mlua::Error::RuntimeError(
                    "kumo.memory.add 'content' must not be empty".into(),
                ));
            }
            let kind = tbl
                .get::<Option<String>>("kind")?
                .unwrap_or_else(|| "note".to_string());
            let bot_id = tbl.get::<Option<String>>("bot_id")?;
            let scope = tbl.get::<Option<String>>("scope")?;
            Ok(LuauMemoryInput {
                bot_id,
                scope,
                kind,
                content,
            })
        }
        other => Err(mlua::Error::RuntimeError(format!(
            "kumo.memory.add expects string or table, got {}",
            other.type_name()
        ))),
    }
}
