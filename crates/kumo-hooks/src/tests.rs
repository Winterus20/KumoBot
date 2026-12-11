use super::*;
use kumo_proto::{
    ApprovalKind, ApprovalStatus, HookDecision, HookPoint, PluginStatus, SetVaultKeyRequest,
    UiActionRequest,
};
use kumo_security::{ApprovalGate, Vault};
use kumo_store::Db;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

struct TestEnv {
    dir: PathBuf,
    plugins_dir: PathBuf,
    db: Db,
    vault: Vault,
    gate: ApprovalGate,
    mgr: PluginManager,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir()
            .join(format!("kumo_hooks_{label}_{}", Uuid::new_v4().simple()));
        let plugins_dir = dir.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let db = Db::open_in_memory().unwrap();
        let vault =
            Vault::open(dir.join("vault.json"), Some("test-master-passphrase")).unwrap();
        let (tx, _rx) = broadcast::channel(64);
        let gate = ApprovalGate::with_broadcaster(db.clone(), tx.clone());
        let mgr = PluginManager::new(&plugins_dir, db.clone(), vault.clone(), gate.clone(), tx);
        Self {
            dir,
            plugins_dir,
            db,
            vault,
            gate,
            mgr,
        }
    }

    fn write_plugin(&self, id: &str, toml: &str, script: &str) {
        let pdir = self.plugins_dir.join(id);
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("kumo.toml"), toml).unwrap();
        std::fs::write(pdir.join("init.luau"), script).unwrap();
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn override_hook_replaces_default_rust_and_rejects_dual_overrides() {
    let env = TestEnv::new("override");

    env.write_plugin(
        "pre-hook",
        r#"
[plugin]
id = "pre-hook"
name = "Pre Hook"
version = "0.1.0"
entry = "init.luau"

[permissions]
hooks = ["on_before_compact"]
"#,
        r#"
kumo.on("on_before_compact", { priority = -10 }, function(payload)
payload.trace = (payload.trace or "") .. "pre>"
return { action = "modify", payload = payload }
end)
"#,
    );

    env.write_plugin(
        "override-one",
        r#"
[plugin]
id = "override-one"
name = "Override One"
version = "0.1.0"
entry = "init.luau"

[permissions]
override_hooks = ["on_before_compact"]
"#,
        r#"
kumo.on("on_before_compact", { override = true }, function(payload)
payload.trace = (payload.trace or "") .. "override>"
return { action = "modify", payload = payload }
end)
"#,
    );

    env.write_plugin(
        "post-hook",
        r#"
[plugin]
id = "post-hook"
name = "Post Hook"
version = "0.1.0"
entry = "init.luau"

[permissions]
hooks = ["on_before_compact"]
"#,
        r#"
kumo.on("on_before_compact", { priority = 10 }, function(payload)
payload.trace = (payload.trace or "") .. "post"
return { action = "modify", payload = payload }
end)
"#,
    );

    env.mgr
        .load_or_reload_plugin("pre-hook", true)
        .await
        .unwrap();
    env.mgr
        .load_or_reload_plugin("override-one", true)
        .await
        .unwrap();
    env.mgr
        .load_or_reload_plugin("post-hook", true)
        .await
        .unwrap();

    let default_called = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&default_called);

    let decision = env
        .mgr
        .invoke_hook_pipeline(
            HookPoint::OnBeforeCompact,
            serde_json::json!({ "trace": "" }),
            move |mut p| async move {
                flag.store(true, Ordering::SeqCst);
                p["trace"] =
                    serde_json::json!(format!("{}rust>", p["trace"].as_str().unwrap_or("")));
                Ok(HookDecision::Modify { payload: p })
            },
        )
        .await
        .unwrap();

    assert!(!default_called.load(Ordering::SeqCst));
    match decision {
        HookDecision::Modify { payload } => {
            assert_eq!(payload["trace"], "pre>override>post");
        }
        other => panic!("expected Modify, got {other:?}"),
    }

    // Second plugin attempting override = true on the same hook must be rejected cleanly
    env.write_plugin(
        "override-two",
        r#"
[plugin]
id = "override-two"
name = "Override Two"
version = "0.1.0"
entry = "init.luau"

[permissions]
override_hooks = ["on_before_compact"]
"#,
        r#"
kumo.on("on_before_compact", { override = true }, function(payload)
return { action = "continue" }
end)
"#,
    );

    let err = env
        .mgr
        .load_or_reload_plugin("override-two", true)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        HookError::OverrideConflict {
            hook_point: HookPoint::OnBeforeCompact,
            ..
        }
    ));
}

#[tokio::test]
async fn hot_reload_rollback_keeps_previous_working_handle_active() {
    let env = TestEnv::new("rollback");

    env.write_plugin(
        "greeter",
        r#"
[plugin]
id = "greeter"
name = "Greeter"
version = "0.1.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
"#,
        r#"
kumo.tool({
name = "greet_version",
description = "Returns version",
parameters = { type = "object", properties = {} }
}, function(_args)
return { version = "v1" }
end)

kumo.ui.register_panel("greeter-panel", "Greeter Panel", function(_action)
return {
    blocks = {
        { type = "badge", label = "v1", tone = "success" }
    }
}
end)
"#,
    );

    let v1 = env
        .mgr
        .load_or_reload_plugin("greeter", true)
        .await
        .unwrap();
    assert_eq!(v1.status, PluginStatus::Active);

    let out1 = env
        .mgr
        .invoke_plugin_tool("greet_version", serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(out1["version"], "v1");

    // Break the plugin script with a syntax error
    env.write_plugin(
        "greeter",
        r#"
[plugin]
id = "greeter"
name = "Greeter"
version = "0.2.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
"#,
        "this is invalid luau syntax !!! ((",
    );

    let reload_err = env.mgr.load_or_reload_plugin("greeter", true).await;
    assert!(reload_err.is_err());

    // Previous v1 handle and panel MUST remain active!
    let out_after = env
        .mgr
        .invoke_plugin_tool("greet_version", serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(out_after["version"], "v1");

    let panels = env.mgr.list_panels().await;
    assert_eq!(panels.len(), 1);
    assert_eq!(panels[0].id, "greeter-panel");

    let plugins = env.mgr.list_plugins().await;
    assert_eq!(plugins[0].status, PluginStatus::Active);
    assert!(plugins[0]
        .error_message
        .as_deref()
        .unwrap()
        .contains("rolled back"));
}

#[tokio::test]
async fn permission_gate_and_core_bridge_kv_and_panels_work() {
    let env = TestEnv::new("perms");
    env.vault
        .set_secret(SetVaultKeyRequest {
            key_name: "demo_token".into(),
            secret_value: "secret-123456".into(),
            provider_hint: None,
        })
        .unwrap();

    env.write_plugin(
        "counter",
        r#"
[plugin]
id = "counter"
name = "Counter"
version = "0.1.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
"#,
        r#"
kumo.ui.register_panel("counter-panel", "Counter", function(action)
local cur = kumo.kv.get("count") or 0
if action and action.action_id == "inc" then
    cur = cur + 1
    kumo.kv.set("count", cur)
    kumo.log.info("incremented count to " .. tostring(cur))
end
return {
    blocks = {
        { type = "stat", label = "Count", value = tostring(cur), tone = "info" },
        { type = "button", action_id = "inc", label = "+1", tone = "success" }
    }
}
end)
"#,
    );

    // Without approve_permissions=true, new plugin goes to PendingApproval and creates an ApprovalRequest
    let pending = env
        .mgr
        .load_or_reload_plugin("counter", false)
        .await
        .unwrap();
    assert_eq!(pending.status, PluginStatus::PendingApproval);
    assert!(env.mgr.list_panels().await.is_empty());

    let approvals = env.gate.list(Some(ApprovalStatus::Pending)).await.unwrap();
    assert_eq!(approvals.len(), 1);
    assert_eq!(approvals[0].kind, ApprovalKind::PluginPermission);

    // Approve via PluginManager
    let active = env.mgr.approve_plugin("counter").await.unwrap();
    assert_eq!(active.status, PluginStatus::Active);

    // Dispatch UI action and check KV persistence + logs
    let res = env
        .mgr
        .dispatch_panel_action(
            "counter-panel",
            UiActionRequest {
                panel_id: "counter-panel".into(),
                action_id: "inc".into(),
                payload: serde_json::json!({}),
            },
        )
        .await
        .unwrap();
    assert!(res.ok);
    assert_eq!(
        env.db.kv_get("counter", "count").await.unwrap(),
        Some(serde_json::json!(1))
    );
    let logs = env.mgr.list_logs(Some("counter"));
    assert_eq!(logs.len(), 1);
    assert!(logs[0].message.contains("incremented count to 1"));

    // Expanding permissions in manifest triggers PendingApproval again when reloaded without approval
    env.write_plugin(
        "counter",
        r#"
[plugin]
id = "counter"
name = "Counter"
version = "0.2.0"
entry = "init.luau"

[permissions]
kv = "read_write"
ui = true
http_domains = ["api.example.com"]
"#,
        r#"
kumo.ui.register_panel("counter-panel", "Counter", function(_action)
return { blocks = {} }
end)
"#,
    );

    let expanded = env
        .mgr
        .load_or_reload_plugin("counter", false)
        .await
        .unwrap();
    assert_eq!(expanded.status, PluginStatus::PendingApproval);
}
