use super::*;
use std::collections::HashMap;

use mlua::Table;

use crate::bridge::LuauHttpRequest;
use crate::manifest::validate_http_url;

pub(super) fn install_http_api(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let http = lua.create_table()?;

    http.set(
        "request",
        lua.create_async_function(move |lua, req_tbl: Table| {
            let manifest = Arc::clone(&manifest);
            let bridge = Arc::clone(&bridge);
            let cpu = cpu.clone();
            async move {
                let url: String = req_tbl.get("url").map_err(|_| {
                    mlua::Error::RuntimeError("kumo.http.request requires string 'url'".into())
                })?;

                // Enforce strict URL & http_domains allowlist BEFORE passing to bridge.
                validate_http_url(
                    &url,
                    &manifest.plugin.id,
                    &manifest.permissions.http_domains,
                )
                .map_err(mlua::Error::external)?;

                let method = req_tbl
                    .get::<Option<String>>("method")?
                    .unwrap_or_else(|| "GET".to_string())
                    .trim()
                    .to_ascii_uppercase();
                if method.is_empty() || !method.bytes().all(|b| b.is_ascii_alphabetic()) {
                    return Err(mlua::Error::RuntimeError(format!(
                        "invalid HTTP method '{method}'"
                    )));
                }

                let headers = match req_tbl.get::<Value>("headers")? {
                    Value::Nil => HashMap::new(),
                    Value::Table(tbl) => {
                        let mut map = HashMap::new();
                        for pair in tbl.pairs::<String, Value>() {
                            let (k, v) = pair?;
                            let s = match v {
                                Value::String(s) => s.to_str()?.to_owned(),
                                Value::Integer(i) => i.to_string(),
                                Value::Number(n) => n.to_string(),
                                Value::Boolean(b) => b.to_string(),
                                other => {
                                    return Err(mlua::Error::RuntimeError(format!(
                                        "HTTP header '{k}' must be a scalar, got {}",
                                        other.type_name()
                                    )));
                                }
                            };
                            map.insert(k, s);
                        }
                        map
                    }
                    other => {
                        return Err(mlua::Error::RuntimeError(format!(
                            "kumo.http.request 'headers' must be a table, got {}",
                            other.type_name()
                        )));
                    }
                };

                let body = match req_tbl.get::<Value>("body")? {
                    Value::Nil => None,
                    Value::String(s) => Some(s.to_str()?.to_owned()),
                    Value::Table(t) => {
                        let json: serde_json::Value = lua.from_value(Value::Table(t))?;
                        Some(serde_json::to_string(&json).map_err(mlua::Error::external)?)
                    }
                    other => {
                        return Err(mlua::Error::RuntimeError(format!(
                            "kumo.http.request 'body' must be a string or table, got {}",
                            other.type_name()
                        )));
                    }
                };

                let timeout_ms = req_tbl.get::<Option<u64>>("timeout_ms")?;

                // Pass raw `{{secret:...}}` templates untouched to the host bridge;
                // secret resolution happens strictly inside the trusted host boundary.
                let req = LuauHttpRequest {
                    method,
                    url,
                    headers,
                    body,
                    timeout_ms,
                };

                let resp = await_host_bridge(&cpu, bridge.http_request(&manifest.plugin.id, req))
                    .await
                    .map_err(mlua::Error::external)?;

                let out = lua.create_table()?;
                out.set("status", resp.status)?;
                out.set("headers", lua.to_value(&resp.headers)?)?;
                out.set("body", resp.body)?;
                Ok(out)
            }
        })?,
    )?;

    http.set_readonly(true);
    kumo.set("http", http)?;
    Ok(())
}
