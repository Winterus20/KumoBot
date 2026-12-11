use serde_json::Value;

use kumo_hooks::PluginManager;
use kumo_luau::parse_manifest;

use super::core::{cap_tool_output, DEFAULT_TOOL_OUTPUT_MAX_BYTES};

pub async fn exec_create_luau_plugin(
    plugin_manager: &PluginManager,
    args: &Value,
) -> Result<String, String> {
    let plugin_id = args
        .get("plugin_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "create_luau_plugin requires non-empty string 'plugin_id'".to_string())?;

    let script = args
        .get("script")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "create_luau_plugin requires string 'script'".to_string())?;

    let toml_content = if let Some(raw_toml) = args.get("kumo_toml").and_then(|v| v.as_str()) {
        raw_toml.to_string()
    } else {
        build_toml_from_args(plugin_id, args)
    };

    let manifest =
        parse_manifest(&toml_content).map_err(|e| format!("invalid kumo.toml manifest: {e}"))?;
    if manifest.plugin.id != plugin_id {
        return Err(format!(
            "manifest plugin.id '{}' must match plugin_id '{plugin_id}'",
            manifest.plugin.id
        ));
    }

    let plugin_dir = plugin_manager.plugins_dir().join(plugin_id);
    tokio::fs::create_dir_all(&plugin_dir)
        .await
        .map_err(|e| format!("failed to create plugin directory: {e}"))?;

    tokio::fs::write(plugin_dir.join("kumo.toml"), toml_content.as_bytes())
        .await
        .map_err(|e| format!("failed to write kumo.toml: {e}"))?;

    let entry_path = plugin_dir.join(&manifest.plugin.entry);
    if let Some(parent) = entry_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("failed to create script parent dir: {e}"))?;
    }
    tokio::fs::write(&entry_path, script.as_bytes())
        .await
        .map_err(|e| format!("failed to write plugin entry script: {e}"))?;

    // Stage via PluginManager with approve_permissions = false so it goes through ApprovalGate!
    let summary = plugin_manager
        .load_or_reload_plugin(plugin_id, false)
        .await
        .map_err(|e| format!("failed to stage plugin '{plugin_id}': {e}"))?;

    let pretty = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
    Ok(cap_tool_output(pretty, DEFAULT_TOOL_OUTPUT_MAX_BYTES))
}

fn build_toml_from_args(plugin_id: &str, args: &Value) -> String {
    let name = args
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(plugin_id);
    let version = args
        .get("version")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("0.1.0");
    let description = args.get("description").and_then(|v| v.as_str());

    let hooks = str_array_toml(args.get("hooks"));
    let override_hooks = str_array_toml(args.get("override_hooks"));
    let kv = args.get("kv").and_then(|v| v.as_str()).unwrap_or("none");
    let memory = args
        .get("memory")
        .and_then(|v| v.as_str())
        .unwrap_or("none");
    let http_domains = str_array_toml(args.get("http_domains"));
    let secrets = str_array_toml(args.get("secrets"));
    let ui = args.get("ui").and_then(|v| v.as_bool()).unwrap_or(false);

    let mut out = format!(
        "[plugin]\nid = {}\nname = {}\nversion = {}\nentry = \"init.luau\"\n",
        toml_quote(plugin_id),
        toml_quote(name),
        toml_quote(version)
    );
    if let Some(desc) = description {
        out.push_str(&format!("description = {}\n", toml_quote(desc)));
    }
    out.push_str("\n[limits]\nmemory_mb = 16\ncpu_ms_per_call = 500\n");
    out.push_str(&format!(
        "\n[permissions]\nhooks = {hooks}\noverride_hooks = {override_hooks}\nkv = {}\nmemory = {}\nhttp_domains = {http_domains}\nsecrets = {secrets}\nui = {ui}\n",
        toml_quote(kv),
        toml_quote(memory)
    ));
    out
}

fn str_array_toml(val: Option<&Value>) -> String {
    let items: Vec<String> = val
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .map(toml_quote)
                .collect()
        })
        .unwrap_or_default();
    format!("[{}]", items.join(", "))
}

fn toml_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}
