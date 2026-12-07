use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use kumo_luau::parse_manifest;
use serde_json::{Value, json};
use tokio::process::Command;

use crate::hooks::PluginManager;
use crate::memory::MemoryEngine;
use crate::provider::ChatToolDef;

const MAX_READ_BYTES: usize = 256 * 1024;
const DEFAULT_SHELL_TIMEOUT_SECS: u64 = 30;

/// Returns the static definitions for KumoBot's built-in core tools.
pub fn builtin_tool_defs() -> Vec<ChatToolDef> {
    vec![
        ChatToolDef {
            name: "fs_read".to_string(),
            description: "Read a UTF-8 text file inside the workspace directory, optionally by line range."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path within workspace" },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "end_line": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        },
        ChatToolDef {
            name: "fs_write".to_string(),
            description: "Write or overwrite a text file inside the workspace (requires Approval Gate confirmation)."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path within workspace" },
                    "content": { "type": "string", "description": "Full UTF-8 file contents" }
                },
                "required": ["path", "content"]
            }),
        },
        ChatToolDef {
            name: "shell_exec".to_string(),
            description: "Execute a shell command in the workspace directory (requires Approval Gate confirmation)."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to execute" },
                    "cwd": { "type": "string", "description": "Optional relative working directory" }
                },
                "required": ["command"]
            }),
        },
        ChatToolDef {
            name: "recall_history".to_string(),
            description: "Search full unpruned conversation history and long-term memories via SQLite FTS5."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Keywords or message ID (e.g. msg_...)" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                },
                "required": ["query"]
            }),
        },
        ChatToolDef {
            name: "create_luau_plugin".to_string(),
            description: "Create or update a sandboxed Luau plugin under plugins_dir and stage it for permission approval."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "plugin_id": { "type": "string", "description": "Lowercase plugin identifier" },
                    "name": { "type": "string", "description": "Display name" },
                    "version": { "type": "string", "description": "Semver version (default 0.1.0)" },
                    "description": { "type": "string" },
                    "kumo_toml": { "type": "string", "description": "Optional full kumo.toml manifest content" },
                    "script": { "type": "string", "description": "Luau script source for entry file (init.luau)" },
                    "hooks": { "type": "array", "items": { "type": "string" } },
                    "override_hooks": { "type": "array", "items": { "type": "string" } },
                    "kv": { "type": "string", "enum": ["none", "read", "read_write"] },
                    "memory": { "type": "string", "enum": ["none", "read", "read_write"] },
                    "http_domains": { "type": "array", "items": { "type": "string" } },
                    "secrets": { "type": "array", "items": { "type": "string" } },
                    "ui": { "type": "boolean" }
                },
                "required": ["plugin_id", "script"]
            }),
        },
    ]
}

/// Resolves a user/model-supplied path strictly within `workspace_root`, rejecting traversal outside it.
pub fn resolve_workspace_path(workspace_root: &Path, raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("path must not be empty".to_string());
    }

    let candidate = Path::new(trimmed);
    let root_abs = std::fs::canonicalize(workspace_root)
        .unwrap_or_else(|_| workspace_root.to_path_buf());

    let rel = if candidate.is_absolute() {
        let cand_abs = std::fs::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());
        if cand_abs.starts_with(&root_abs) {
            cand_abs
                .strip_prefix(&root_abs)
                .map_err(|e| format!("invalid path: {e}"))?
                .to_path_buf()
        } else {
            return Err(format!(
                "path '{raw_path}' escapes workspace root '{}'",
                workspace_root.display()
            ));
        }
    } else {
        candidate.to_path_buf()
    };

    let mut normalized = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => normalized.push(seg),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err(format!(
                        "path '{raw_path}' escapes workspace root via '..'"
                    ));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("invalid path prefix in '{raw_path}'"));
            }
        }
    }

    Ok(workspace_root.join(normalized))
}

pub async fn exec_fs_read(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let path_str = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_read requires string 'path'".to_string())?;
    let target = resolve_workspace_path(workspace_root, path_str)?;

    let bytes = tokio::fs::read(&target)
        .await
        .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
    let clipped = if bytes.len() > MAX_READ_BYTES {
        &bytes[..MAX_READ_BYTES]
    } else {
        &bytes[..]
    };
    let text = String::from_utf8_lossy(clipped).into_owned();

    let start_line = args
        .get("start_line")
        .and_then(|v| v.as_u64())
        .map(|n| n.max(1) as usize);
    let end_line = args
        .get("end_line")
        .and_then(|v| v.as_u64())
        .map(|n| n.max(1) as usize);

    if start_line.is_none() && end_line.is_none() {
        return Ok(text);
    }

    let start = start_line.unwrap_or(1);
    let end = end_line.unwrap_or(usize::MAX);
    let selected: Vec<String> = text
        .lines()
        .enumerate()
        .filter_map(|(idx, line)| {
            let line_no = idx + 1;
            if line_no >= start && line_no <= end {
                Some(format!("{line_no}: {line}"))
            } else {
                None
            }
        })
        .collect();
    Ok(selected.join("\n"))
}

pub async fn exec_fs_write(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let path_str = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_write requires string 'path'".to_string())?;
    let content = args
        .get("content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_write requires string 'content'".to_string())?;

    let target = resolve_workspace_path(workspace_root, path_str)?;
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("failed to create parent directory: {e}"))?;
    }
    tokio::fs::write(&target, content.as_bytes())
        .await
        .map_err(|e| format!("failed to write '{}': {e}", target.display()))?;

    Ok(json!({
        "ok": true,
        "path": path_str,
        "bytes_written": content.len(),
    })
    .to_string())
}

pub async fn exec_shell_exec(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let command = args
        .get("command")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "shell_exec requires non-empty string 'command'".to_string())?;

    let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
        Some(rel) if !rel.trim().is_empty() => resolve_workspace_path(workspace_root, rel)?,
        _ => workspace_root.to_path_buf(),
    };

    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    cmd.current_dir(&cwd);

    let output = tokio::time::timeout(
        Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS),
        cmd.output(),
    )
    .await
    .map_err(|_| format!("shell_exec timed out after {DEFAULT_SHELL_TIMEOUT_SECS}s"))?
    .map_err(|e| format!("failed to spawn shell command: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let exit_code = output.status.code().unwrap_or(-1);

    Ok(json!({
        "exit_code": exit_code,
        "success": output.status.success(),
        "stdout": stdout,
        "stderr": stderr,
    })
    .to_string())
}

pub async fn exec_recall_history(
    memory: &MemoryEngine,
    session_id: &str,
    bot_id: &str,
    args: &Value,
) -> Result<String, String> {
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "recall_history requires string 'query'".to_string())?;
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(8)
        .clamp(1, 50) as usize;

    let hits = memory
        .recall_history(session_id, bot_id, query, limit)
        .await
        .map_err(|e| format!("recall_history failed: {e}"))?;

    serde_json::to_string_pretty(&hits).map_err(|e| e.to_string())
}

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

    let manifest = parse_manifest(&toml_content)
        .map_err(|e| format!("invalid kumo.toml manifest: {e}"))?;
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

    serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())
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
    let kv = args
        .get("kv")
        .and_then(|v| v.as_str())
        .unwrap_or("none");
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
