use kumo_proto::ui::UiBlock;
use mlua::serde::DeserializeOptions;
use mlua::{Function, Lua, LuaSerdeExt, Value};
use serde::Deserialize;

use super::*;

use crate::host_api::{now_rfc3339, CpuDeadline, PluginRegistry};

pub(super) async fn execute_hook(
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

pub(super) async fn execute_tool(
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

pub(super) async fn execute_render_panel(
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

pub(super) fn map_lua_error(err: mlua::Error) -> LuauError {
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
