use super::*;
use mlua::{Function, Table};

use crate::manifest::parse_hook_point;
use crate::LuauError;

pub(super) fn install_on_fn(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    registry: Arc<Mutex<PluginRegistry>>,
) -> crate::Result<()> {
    let on_fn = lua.create_function(
        move |lua, (hook_name, second, third): (String, Value, Option<Value>)| {
            let hook_point = parse_hook_point(&hook_name).map_err(mlua::Error::external)?;

            let (opts_table, handler_fn): (Option<Table>, Function) = match (second, third) {
                (Value::Function(f), None) => (None, f),
                (Value::Table(opts), Some(Value::Function(f))) => (Some(opts), f),
                (Value::Nil, Some(Value::Function(f))) => (None, f),
                _ => {
                    return Err(mlua::Error::RuntimeError(
                        "kumo.on expects (hook_name, [opts], fn)".into(),
                    ));
                }
            };

            let (priority, is_override) = if let Some(opts) = opts_table {
                let priority = opts.get::<Option<i32>>("priority")?.unwrap_or(0);
                let is_override = opts.get::<Option<bool>>("override")?.unwrap_or(false);
                (priority, is_override)
            } else {
                (0, false)
            };

            if is_override {
                if !manifest.permissions.override_hooks.contains(&hook_point) {
                    return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                        "override_hooks does not permit '{hook_name}' for plugin '{}'",
                        manifest.plugin.id
                    ))));
                }
            } else if !manifest.permissions.hooks.contains(&hook_point) {
                return Err(mlua::Error::external(LuauError::PermissionDenied(format!(
                    "hooks does not permit '{hook_name}' for plugin '{}'",
                    manifest.plugin.id
                ))));
            }

            let func_key = lua.create_registry_value(handler_fn)?;
            let mut reg = registry
                .lock()
                .map_err(|_| mlua::Error::RuntimeError("plugin registry mutex poisoned".into()))?;
            reg.hooks.push(HookEntry {
                info: RegisteredHook {
                    plugin_id: manifest.plugin.id.clone(),
                    hook_point,
                    priority,
                    is_override,
                },
                func: func_key,
            });
            Ok(())
        },
    )?;

    kumo.set("on", on_fn)?;
    Ok(())
}

pub(super) fn install_tool_fn(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    registry: Arc<Mutex<PluginRegistry>>,
) -> crate::Result<()> {
    let tool_fn = lua.create_function(move |lua, (schema, handler_fn): (Table, Function)| {
        let name: String = schema.get("name").map_err(|_| {
            mlua::Error::RuntimeError("kumo.tool schema requires string 'name'".into())
        })?;
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(mlua::Error::RuntimeError(
                "kumo.tool schema 'name' must not be empty".into(),
            ));
        }

        let description = schema
            .get::<Option<String>>("description")?
            .unwrap_or_default();

        let params_val: Value = match schema.get::<Value>("parameters")? {
            Value::Nil => schema.get::<Value>("input_schema")?,
            v => v,
        };
        let parameters = match params_val {
            Value::Nil => serde_json::json!({
                "type": "object",
                "properties": {}
            }),
            other => lua.from_value::<serde_json::Value>(other)?,
        };

        let func_key = lua.create_registry_value(handler_fn)?;
        let mut reg = registry
            .lock()
            .map_err(|_| mlua::Error::RuntimeError("plugin registry mutex poisoned".into()))?;
        if reg.tools.contains_key(&name) {
            return Err(mlua::Error::RuntimeError(format!(
                "duplicate tool '{name}' in plugin '{}'",
                manifest.plugin.id
            )));
        }

        reg.tools.insert(
            name.clone(),
            ToolEntry {
                info: RegisteredTool {
                    plugin_id: manifest.plugin.id.clone(),
                    name,
                    description,
                    parameters,
                },
                func: func_key,
            },
        );
        Ok(())
    })?;

    kumo.set("tool", tool_fn)?;
    Ok(())
}
