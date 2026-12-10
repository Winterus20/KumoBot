//! `kumo.*` Luau Host API bindings (`on`, `tool`, `kv`, `memory`, `http`, `channel`, `ui`, `log`).

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use kumo_proto::approval::ApprovalDecision;
use kumo_proto::hooks::HookPoint;
use kumo_proto::plugin::{KvPermission, MemoryPermission, PluginManifest};
use kumo_proto::ui::UiPanel;
use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, Table, Value, Variadic};
use serde::{Deserialize, Serialize};

use crate::bridge::{LuauChannelMessage, LuauHostBridge, LuauHttpRequest, LuauMemoryInput};
use crate::manifest::{parse_hook_point, validate_http_url};
use crate::LuauError;

/// Metadata for a hook handler registered by a plugin via `kumo.on`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredHook {
    pub plugin_id: String,
    pub hook_point: HookPoint,
    pub priority: i32,
    pub is_override: bool,
}

/// Metadata for a tool registered by a plugin via `kumo.tool`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegisteredTool {
    pub plugin_id: String,
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

/// Metadata for a Server-Driven UI panel registered via `kumo.ui.register_panel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredPanel {
    pub id: String,
    pub plugin_id: String,
    pub title: String,
}

pub(crate) struct HookEntry {
    pub(crate) info: RegisteredHook,
    pub(crate) func: RegistryKey,
}

pub(crate) struct ToolEntry {
    pub(crate) info: RegisteredTool,
    pub(crate) func: RegistryKey,
}

pub(crate) struct PanelEntry {
    pub(crate) info: RegisteredPanel,
    pub(crate) func: RegistryKey,
}

#[derive(Default)]
pub(crate) struct PluginRegistry {
    pub(crate) hooks: Vec<HookEntry>,
    pub(crate) tools: HashMap<String, ToolEntry>,
    pub(crate) panels: HashMap<String, PanelEntry>,
}

/// Shared monotonic CPU deadline state checked by Luau `set_interrupt`.
#[derive(Clone)]
pub(crate) struct CpuDeadline {
    pub(crate) origin: Instant,
    pub(crate) deadline_ms: Arc<AtomicU64>,
}

impl CpuDeadline {
    pub(crate) fn new() -> Self {
        Self {
            origin: Instant::now(),
            deadline_ms: Arc::new(AtomicU64::new(u64::MAX)),
        }
    }

    pub(crate) fn now_ms(&self) -> u64 {
        self.origin.elapsed().as_millis().min(u64::MAX as u128) as u64
    }

    pub(crate) fn arm(&self, budget_ms: u64) {
        let dl = self.now_ms().saturating_add(budget_ms);
        self.deadline_ms.store(dl, Ordering::Release);
    }

    pub(crate) fn disarm(&self) {
        self.deadline_ms.store(u64::MAX, Ordering::Release);
    }

    pub(crate) fn is_expired(&self) -> bool {
        let dl = self.deadline_ms.load(Ordering::Acquire);
        self.now_ms() > dl
    }
}

struct PauseCpuGuard<'a> {
    cpu: &'a CpuDeadline,
    remaining_ms: Option<u64>,
}

impl<'a> PauseCpuGuard<'a> {
    fn pause(cpu: &'a CpuDeadline) -> Self {
        let now = cpu.now_ms();
        let prev = cpu.deadline_ms.swap(u64::MAX, Ordering::AcqRel);
        let remaining_ms = if prev == u64::MAX {
            None
        } else {
            Some(prev.saturating_sub(now))
        };
        Self { cpu, remaining_ms }
    }
}

impl Drop for PauseCpuGuard<'_> {
    fn drop(&mut self) {
        if let Some(rem) = self.remaining_ms {
            let new_dl = self.cpu.now_ms().saturating_add(rem);
            self.cpu.deadline_ms.store(new_dl, Ordering::Release);
        }
    }
}

/// Runs an async host bridge future while pausing the Luau CPU deadline for I/O wait time.
async fn await_host_bridge<F, T>(cpu: &CpuDeadline, fut: F) -> T
where
    F: Future<Output = T>,
{
    let _guard = PauseCpuGuard::pause(cpu);
    fut.await
}

/// Installs the sandboxed `kumo` global table and sub-APIs into `lua`.
///
/// Intentionally does NOT expose `kumo.secrets`; plaintext secrets are never readable
/// from Luau. All tables are marked read-only prior to `lua.sandbox(true)`.
pub(crate) fn install_kumo_api(
    lua: &Lua,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    registry: Arc<Mutex<PluginRegistry>>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let kumo = lua.create_table()?;

    install_on_fn(lua, &kumo, Arc::clone(&manifest), Arc::clone(&registry))?;
    install_tool_fn(lua, &kumo, Arc::clone(&manifest), Arc::clone(&registry))?;
    install_kv_api(
        lua,
        &kumo,
        Arc::clone(&manifest),
        Arc::clone(&bridge),
        cpu.clone(),
    )?;
    install_memory_api(
        lua,
        &kumo,
        Arc::clone(&manifest),
        Arc::clone(&bridge),
        cpu.clone(),
    )?;
    install_http_api(
        lua,
        &kumo,
        Arc::clone(&manifest),
        Arc::clone(&bridge),
        cpu.clone(),
    )?;
    install_channel_api(
        lua,
        &kumo,
        Arc::clone(&manifest),
        Arc::clone(&bridge),
        cpu.clone(),
    )?;
    install_ui_api(
        lua,
        &kumo,
        Arc::clone(&manifest),
        Arc::clone(&bridge),
        Arc::clone(&registry),
        cpu.clone(),
    )?;
    install_log_api(lua, &kumo, Arc::clone(&manifest), Arc::clone(&bridge), cpu)?;

    kumo.set_readonly(true);
    lua.globals().set("kumo", kumo)?;

    Ok(())
}

fn install_on_fn(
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

fn install_tool_fn(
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

fn install_kv_api(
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

fn install_memory_api(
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

fn install_http_api(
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

fn install_channel_api(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let channel = lua.create_table()?;

    // kumo.channel.emit_message(msg)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        let cpu = cpu.clone();
        channel.set(
            "emit_message",
            lua.create_async_function(move |lua, msg_tbl: Table| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    let channel_name = msg_tbl
                        .get::<Option<String>>("channel")?
                        .unwrap_or_else(|| manifest.plugin.id.clone());
                    let external_user_id: String =
                        msg_tbl.get("external_user_id").map_err(|_| {
                            mlua::Error::RuntimeError(
                                "kumo.channel.emit_message requires 'external_user_id'".into(),
                            )
                        })?;
                    let content: String = msg_tbl.get("content").map_err(|_| {
                        mlua::Error::RuntimeError(
                            "kumo.channel.emit_message requires 'content'".into(),
                        )
                    })?;
                    let external_chat_id = msg_tbl.get::<Option<String>>("external_chat_id")?;
                    let bot_id = msg_tbl.get::<Option<String>>("bot_id")?;
                    let metadata = match msg_tbl.get::<Value>("metadata")? {
                        Value::Nil => serde_json::json!({}),
                        other => lua_value_to_json(&lua, other)?,
                    };

                    let msg = LuauChannelMessage {
                        channel: channel_name,
                        external_user_id,
                        external_chat_id,
                        bot_id,
                        content,
                        metadata,
                    };

                    await_host_bridge(&cpu, bridge.emit_channel_message(&manifest.plugin.id, msg))
                        .await
                        .map_err(mlua::Error::external)?;
                    Ok(())
                }
            })?,
        )?;
    }

    // kumo.channel.submit_approval(approval_id, decision, opts?)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        channel.set(
            "submit_approval",
            lua.create_async_function(
                move |_lua, (approval_id, decision_str, opts): (String, String, Option<Table>)| {
                    let manifest = Arc::clone(&manifest);
                    let bridge = Arc::clone(&bridge);
                    let cpu = cpu.clone();
                    async move {
                        if approval_id.trim().is_empty() {
                            return Err(mlua::Error::RuntimeError(
                                "kumo.channel.submit_approval requires non-empty 'approval_id'"
                                    .into(),
                            ));
                        }
                        let decision = match decision_str.trim().to_ascii_lowercase().as_str() {
                            "approve" | "approved" => ApprovalDecision::Approve,
                            "deny" | "denied" => ApprovalDecision::Deny,
                            other => {
                                return Err(mlua::Error::RuntimeError(format!(
                                    "invalid approval decision '{other}'; expected 'approve' or 'deny'"
                                )));
                            }
                        };

                        let (decided_by, reason) = if let Some(opts) = opts {
                            (
                                opts.get::<Option<String>>("decided_by")?,
                                opts.get::<Option<String>>("reason")?,
                            )
                        } else {
                            (None, None)
                        };

                        await_host_bridge(
                            &cpu,
                            bridge.submit_approval(
                                &manifest.plugin.id,
                                &approval_id,
                                decision,
                                decided_by,
                                reason,
                            ),
                        )
                        .await
                        .map_err(mlua::Error::external)?;
                        Ok(())
                    }
                },
            )?,
        )?;
    }

    channel.set_readonly(true);
    kumo.set("channel", channel)?;
    Ok(())
}

fn install_ui_api(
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

fn install_log_api(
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

fn lua_value_to_json(lua: &Lua, val: Value) -> mlua::Result<serde_json::Value> {
    match val {
        Value::Nil => Ok(serde_json::Value::Null),
        other => lua.from_value(other),
    }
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

/// Formats current UTC time as an RFC 3339 timestamp without external date crates.
pub(crate) fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = sod / 3_600;
    let min = (sod % 3_600) / 60;
    let sec = sod % 60;

    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}
