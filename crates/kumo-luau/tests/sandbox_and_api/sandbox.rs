use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_luau::{LuauError, PluginActorHandle};

use super::*;

#[tokio::test]
async fn sandbox_blocks_fs_os_debug_secrets_and_global_mutation() {
    let manifest = manifest_with_permissions(
        r#"
[plugin]
id = "sandbox-probe"
name = "Sandbox Probe"
version = "0.1.0"
entry = "init.luau"
"#,
    );
    let bridge = Arc::new(MockHostBridge::new());
    let script = r#"
kumo.tool({
    name = "probe_sandbox",
    description = "Verify dangerous globals are absent or inert"
}, function(_args)
    local results = {
        io_nil = (io == nil),
        package_nil = (package == nil),
        loadfile_nil = (loadfile == nil),
        dofile_nil = (dofile == nil),
        require_nil = (require == nil),
        kumo_secrets_nil = (kumo.secrets == nil),
        os_execute_nil = (os == nil or os.execute == nil),
        os_getenv_nil = (os == nil or os.getenv == nil),
        os_remove_nil = (os == nil or os.remove == nil),
        debug_registry_nil = (debug == nil or debug.getregistry == nil),
        debug_upvalue_nil = (debug == nil or debug.getupvalue == nil),
    }
    local ok_require_fs = pcall(function()
        return require("/etc/passwd")
    end)
    results.require_fs_blocked = not ok_require_fs

    local ok_mutate_kumo = pcall(function()
        kumo.http.request = function() return "hijacked" end
    end)
    results.kumo_readonly = not ok_mutate_kumo

    local ok_mutate_string = pcall(function()
        string.sub = function() return "hijacked" end
    end)
    results.string_readonly = not ok_mutate_string

    return results
end)
"#;

    let actor = PluginActorHandle::load(manifest, script, bridge)
        .await
        .expect("sandbox probe should load");

    let out = actor
        .invoke_tool("probe_sandbox", serde_json::json!({}))
        .await
        .expect("probe tool should execute");

    let obj = out.as_object().expect("tool result must be object");
    for (k, v) in obj {
        assert_eq!(v.as_bool(), Some(true), "sandbox check failed for '{k}'");
    }

    actor.shutdown().await.unwrap();
}

#[tokio::test]
async fn memory_limit_returns_memory_error_without_crashing_host() {
    let manifest = manifest_with_permissions(
        r#"
[plugin]
id = "oom-test"
name = "OOM Test"
version = "0.1.0"
entry = "init.luau"

[limits]
memory_mb = 1
cpu_ms_per_call = 500
"#,
    );
    let bridge = Arc::new(MockHostBridge::new());
    let script = r#"
kumo.tool({
    name = "blow_memory",
    description = "Allocate more than 1MB"
}, function(_args)
    local chunks = {}
    local chunk = string.rep("A", 65536)
    for i = 1, 64 do
        chunks[i] = chunk .. tostring(i)
    end
    return { count = #chunks }
end)

kumo.tool({
    name = "ping",
    description = "Small healthy tool"
}, function(_args)
    return { pong = true }
end)
"#;

    let actor = PluginActorHandle::load(manifest, script, bridge)
        .await
        .expect("1MB plugin should load cleanly");

    let err = actor
        .invoke_tool("blow_memory", serde_json::json!({}))
        .await
        .expect_err("exceeding 1MB limit must fail");

    assert!(
        matches!(err, LuauError::Lua(mlua::Error::MemoryError(_))),
        "expected MemoryError, got {err:?}"
    );

    // Host and actor remain healthy after OOM
    let ping = actor
        .invoke_tool("ping", serde_json::json!({}))
        .await
        .expect("healthy call after OOM should succeed");
    assert_eq!(ping["pong"], true);

    actor.shutdown().await.unwrap();
}

#[tokio::test]
async fn infinite_loop_interrupted_within_cpu_budget() {
    let manifest = manifest_with_permissions(
        r#"
[plugin]
id = "cpu-hog"
name = "CPU Hog"
version = "0.1.0"
entry = "init.luau"

[limits]
memory_mb = 8
cpu_ms_per_call = 100
"#,
    );
    let bridge = Arc::new(MockHostBridge::new());
    let script = r#"
kumo.tool({
    name = "spin",
    description = "Infinite loop"
}, function(_args)
    while true do end
end)

kumo.tool({
    name = "spin_pcall",
    description = "Infinite loop wrapped in pcall inside loop"
}, function(_args)
    while true do
        pcall(function()
            while true do end
        end)
    end
end)
"#;

    let actor = PluginActorHandle::load(manifest, script, bridge)
        .await
        .expect("plugin should load");

    let start = Instant::now();
    let err = actor
        .invoke_tool("spin", serde_json::json!({}))
        .await
        .expect_err("infinite loop must be interrupted");
    let elapsed = start.elapsed();

    assert!(
        matches!(err, LuauError::CpuLimitExceeded { .. }),
        "expected CpuLimitExceeded, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "interrupt took too long: {elapsed:?}"
    );

    let start_pcall = Instant::now();
    let err_pcall = actor
        .invoke_tool("spin_pcall", serde_json::json!({}))
        .await
        .expect_err("pcall infinite loop must be interrupted");
    assert!(matches!(err_pcall, LuauError::CpuLimitExceeded { .. }));
    assert!(start_pcall.elapsed() < Duration::from_secs(2));

    actor.shutdown().await.unwrap();
}

#[tokio::test]
async fn top_level_infinite_loop_aborts_load() {
    let manifest = manifest_with_permissions(
        r#"
[plugin]
id = "top-loop"
name = "Top Loop"
version = "0.1.0"
entry = "init.luau"

[limits]
memory_mb = 8
cpu_ms_per_call = 80
"#,
    );
    let bridge = Arc::new(MockHostBridge::new());
    let start = Instant::now();
    let res = PluginActorHandle::load(manifest, "while true do end", bridge).await;
    assert!(matches!(res, Err(LuauError::CpuLimitExceeded { .. })));
    assert!(start.elapsed() < Duration::from_secs(2));
}
