//! `kumo.*` Luau Host API bindings (`on`, `tool`, `kv`, `memory`, `http`, `channel`, `ui`, `log`).


use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use kumo_proto::hooks::HookPoint;
use kumo_proto::plugin::PluginManifest;
use mlua::{Lua, LuaSerdeExt, RegistryKey, Value};
use serde::{Deserialize, Serialize};

use crate::bridge::LuauHostBridge;

mod channel;
mod http;
mod kv;
mod log;
mod memory;
mod registration;
mod ui;

use channel::install_channel_api;
use http::install_http_api;
use kv::install_kv_api;
use log::install_log_api;
use memory::install_memory_api;
use registration::{install_on_fn, install_tool_fn};
use ui::install_ui_api;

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

fn lua_value_to_json(lua: &Lua, val: Value) -> mlua::Result<serde_json::Value> {
    match val {
        Value::Nil => Ok(serde_json::Value::Null),
        other => lua.from_value(other),
    }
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
