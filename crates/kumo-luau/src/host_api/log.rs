use super::*;
use mlua::{Table, Variadic};

pub(super) fn install_log_api(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let log_tbl = lua.create_table()?;

    for level in ["info", "warn", "error"] {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        let cpu = cpu.clone();
        log_tbl.set(
            level,
            lua.create_async_function(move |lua, args: Variadic<Value>| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    let message = format_log_args(&lua, args)?;
                    match level {
                        "info" => tracing::info!(plugin_id = %manifest.plugin.id, "{message}"),
                        "warn" => tracing::warn!(plugin_id = %manifest.plugin.id, "{message}"),
                        _ => tracing::error!(plugin_id = %manifest.plugin.id, "{message}"),
                    }
                    await_host_bridge(&cpu, bridge.log(&manifest.plugin.id, level, &message))
                        .await
                        .map_err(mlua::Error::external)?;
                    Ok(())
                }
            })?,
        )?;
    }

    log_tbl.set_readonly(true);
    kumo.set("log", log_tbl)?;
    Ok(())
}

fn format_log_args(lua: &Lua, args: Variadic<Value>) -> mlua::Result<String> {
    let mut parts = Vec::with_capacity(args.len());
    for arg in args {
        let s = match arg {
            Value::Nil => "nil".to_string(),
            Value::Boolean(b) => b.to_string(),
            Value::Integer(i) => i.to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.to_str()?.to_owned(),
            other => {
                let json: serde_json::Value = lua.from_value(other)?;
                serde_json::to_string(&json).unwrap_or_else(|_| "<table?>".to_string())
            }
        };
        parts.push(s);
    }
    Ok(parts.join(" "))
}
