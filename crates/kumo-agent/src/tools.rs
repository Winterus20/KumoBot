use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use kumo_luau::parse_manifest;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use kumo_hooks::PluginManager;
use kumo_memory::MemoryEngine;
use kumo_provider::ChatToolDef;

/// Default byte budget for any single tool result that reaches the model.
pub const DEFAULT_TOOL_OUTPUT_MAX_BYTES: usize = 64 * 1024;
/// Default wall-clock limit for `shell_exec`.
///
/// Kept as the documented default even though the dispatcher now takes the timeout from
/// `AgentConfig`; tests and embedders use it as the reference value.
#[allow(dead_code)]
pub const DEFAULT_SHELL_TIMEOUT_SECS: u64 = 30;
/// Upper bound on how much of a file `fs_read` will scan while selecting lines.
/// Ranged reads of larger files get an explicit error pointing at
/// `shell_exec` (tail/sed/cut). This also bounds per-line memory, since a file
/// with no newlines is read as one line.
const MAX_FS_READ_SCAN_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TOOL_NAME_LEN: usize = 64;
/// Cap on how many extra lines `fs_read` will scan just to report a total.
const MAX_COUNT_LINES: usize = 1_000_000;

/// Runs a tool future under a wall-clock limit so a hung tool cannot wedge the
/// whole turn. Errors are phrased for the model to self-correct from.
pub async fn with_tool_timeout<F, T>(
    tool_name: &str,
    timeout: Duration,
    fut: F,
) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    match tokio::time::timeout(timeout, fut).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "{tool_name} timed out after {} ms. Narrow the request (smaller line range, simpler command) or split it into several calls.",
            timeout.as_millis()
        )),
    }
}

/// Truncates `text` to at most `max_bytes` bytes on a UTF-8 char boundary and
/// appends an explicit marker describing the loss. Never returns invalid UTF-8
/// and never truncates silently.
pub fn cap_tool_output(text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut cut = max_bytes;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let total = text.len();
    let mut out = String::with_capacity(cut + 160);
    out.push_str(&text[..cut]);
    append_truncation_marker(&mut out, cut, Some(total));
    out
}

/// Appends the truncation marker, using a blank-line separator only when the
/// body is non-empty (so a zero-byte body still starts with `[truncated:`).
fn append_truncation_marker(out: &mut String, kept_bytes: usize, total_bytes: Option<usize>) {
    let marker = truncation_marker(kept_bytes, total_bytes);
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(&marker);
}

fn truncation_marker(kept_bytes: usize, total_bytes: Option<usize>) -> String {
    match total_bytes {
        Some(total) => format!(
            "[truncated: kept {kept_bytes} of {total} bytes. Re-run with a narrower range or use recall_history for the stored output.]"
        ),
        None => format!(
            "[truncated: kept {kept_bytes} bytes; the remaining output was discarded. Re-run with a narrower range or use recall_history for the stored output.]"
        ),
    }
}

/// Returns the static definitions for KumoBot's built-in core tools.
///
/// `fs_edit` is deliberately not included here: it is only usable once the
/// dispatcher routes `"fs_edit"` to [`exec_fs_edit`], so it ships opt-in via
/// [`builtin_tool_defs_including_fs_edit`] / [`fs_edit_tool_def`]. Advertising a
/// tool the dispatcher rejects would cost the model a wasted turn.
pub fn builtin_tool_defs() -> Vec<ChatToolDef> {
    builtin_tool_defs_internal(false)
}

/// [`builtin_tool_defs`] plus `fs_edit`. Use this from the dispatcher *after*
/// `"fs_edit"` is routed to [`exec_fs_edit`] behind the `FsWrite` approval.
pub fn builtin_tool_defs_including_fs_edit() -> Vec<ChatToolDef> {
    builtin_tool_defs_internal(true)
}

fn builtin_tool_defs_internal(include_fs_edit: bool) -> Vec<ChatToolDef> {
    let mut defs = vec![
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
            description: "Run a shell command in its own process group (requires Approval Gate confirmation). Blocks until it exits or until `timeout_seconds` elapses. On the deadline, `on_timeout` decides what happens: \"cancel\" kills the whole process group and returns the output so far; \"background\" leaves it running and returns a job id. Prefer a short timeout plus on_timeout=\"background\" for long work: a backgrounded job does not hold the turn open."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to execute" },
                    "cwd": { "type": "string", "description": "Optional relative working directory" },
                    "timeout_seconds": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Deadline in seconds (default 30, ceiling enforced by the server). Values above the ceiling are clamped and the applied value is echoed back as timeout_applied_seconds."
                    },
                    "on_timeout": {
                        "type": "string",
                        "enum": ["cancel", "background"],
                        "description": "\"cancel\" (default) kills the process group at the deadline. \"background\" is for work you expect to outlive the call: builds, test suites, servers, downloads. It returns a job id you can inspect or stop with shell_job."
                    }
                },
                "required": ["command"]
            }),
        },
        ChatToolDef {
            name: "shell_job".to_string(),
            description: "Inspect or stop a job started by shell_exec with on_timeout=\"background\". Call action=\"status\" to collect output; pass wait_seconds>0 to block until there is new output or the job exits, which is much cheaper than calling this repeatedly."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "job_id": { "type": "string", "description": "Job id returned by shell_exec, e.g. \"sh-7f3a2c\"" },
                    "action": {
                        "type": "string",
                        "enum": ["status", "kill"],
                        "description": "\"status\" (default) reports state and recent output; \"kill\" stops the whole process group"
                    },
                    "wait_seconds": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 300,
                        "description": "Only for action=\"status\": block up to this long for new output or exit before returning. Default 0. Use 30-60 for a build; do not poll at 1s."
                    },
                    "tail_bytes": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 65536,
                        "description": "How much of the end of the log to return (default 8192). The full log stays on disk at output_path and is readable with fs_read."
                    }
                },
                "required": ["job_id"],
                "additionalProperties": false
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
    ];
    if include_fs_edit {
        defs.push(fs_edit_tool_def());
    }
    defs.push(fs_glob_tool_def());
    defs.push(fs_grep_tool_def());
    defs.push(switch_model_tool_def());
    defs
}

/// Lists files matching a glob, so the agent can discover paths instead of guessing.
pub fn fs_glob_tool_def() -> ChatToolDef {
    ChatToolDef {
        name: "fs_glob".to_string(),
        description:
            "List files inside the workspace matching a glob pattern such as `**/*.rs` or `src/**/*.ts`. Read-only and never requires approval. Use this to discover paths before reading them."
                .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string", "description": "Glob pattern relative to the workspace, e.g. `**/*.rs`" },
                "path": { "type": "string", "description": "Optional subdirectory to search from (default: workspace root)" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Maximum paths to return (default 200)" }
            },
            "required": ["pattern"],
            "additionalProperties": false
        }),
    }
}

/// Searches file contents, returning `path:line: text` matches.
pub fn fs_grep_tool_def() -> ChatToolDef {
    ChatToolDef {
        name: "fs_grep".to_string(),
        description:
            "Search file contents inside the workspace with a regular expression, returning `path:line: text` matches. Read-only and never requires approval. Prefer this over `shell_exec` with grep: it is bounded and needs no confirmation."
                .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string", "description": "Rust `regex` pattern to search for" },
                "path": { "type": "string", "description": "Optional subdirectory to search from (default: workspace root)" },
                "include": { "type": "string", "description": "Optional glob limiting which files are searched, e.g. `*.rs`" },
                "ignore_case": { "type": "boolean", "description": "Case-insensitive match (default false)" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Maximum matches to return (default 100)" }
            },
            "required": ["pattern"],
            "additionalProperties": false
        }),
    }
}

/// Switches this bot's model route for the rest of the turn (and, via a
/// stored bot route, later turns). Available to every bot, not only
/// Primary: a speaking Worker may move itself off an exhausted rail.
///
/// The host never accepts a model-supplied `base_url`: the catalog default
/// for the target rail is forced, so this tool cannot be used to point the
/// daemon at an arbitrary endpoint. `base_url` stays in the schema only so
/// a model that passes it gets an explicit "ignored" answer instead of a
/// validation error.
pub fn switch_model_tool_def() -> ChatToolDef {
    ChatToolDef {
        name: "switch_model".to_string(),
        description: "Switch the model (and optionally the provider rail) used for the rest of this turn. Takes effect on the next model call; the system prompt is unchanged. `provider` is a rail id or provider kind name: token_harbor, acp_opencode, acp_antigravity, copilot_sdk, open_ai_compat, anthropic (omit to stay on the current rail and only change `model`). `base_url` is ignored: the catalog default base URL for the target rail is always used. Changing the rail requires user approval; changing only the model on the same rail does not. At most 2 switches per turn.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "provider": { "type": "string", "description": "Target rail id or ProviderKind name (optional; defaults to the current rail)" },
                "model": { "type": "string", "description": "Model id to switch to" },
                "base_url": { "type": "string", "description": "Ignored by the host; the catalog default base URL is always used" }
            },
            "required": ["model"],
            "additionalProperties": false
        }),
    }
}
/// Returns the `input_schema` for a builtin tool so dispatchers can validate
/// arguments without re-deriving the schema from the definition list.
///
/// Resolves `fs_edit` too, so validation works before it is advertised.
pub fn builtin_tool_schema(name: &str) -> Option<Value> {
    builtin_tool_defs_including_fs_edit()
        .into_iter()
        .find(|def| def.name == name)
        .map(|def| def.input_schema)
}

/// Executes `fs_glob`: walks the workspace and returns paths matching the pattern.
///
/// Both reads are read-only, so neither requires the approval gate. The walk is bounded
/// by `limit` and skips `.git` and `target`, which would otherwise dominate results.
pub fn exec_fs_glob(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_glob requires string 'pattern'".to_string())?;
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Err("fs_glob requires a non-empty 'pattern'".to_string());
    }

    let base = match args.get("path").and_then(|v| v.as_str()) {
        Some(p) if !p.trim().is_empty() => resolve_workspace_path(workspace_root, p)?,
        _ => workspace_root.to_path_buf(),
    };
    if !base.is_dir() {
        return Err(format!("fs_glob: '{}' is not a directory", base.display()));
    }

    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(200)
        .clamp(1, 1000) as usize;

    let matcher = SimplePattern::new(pattern)?;
    let mut matches = Vec::new();
    let mut truncated = false;

    // Bound the walk itself, not just the result: the pattern may match only a few
    // files while the tree still holds hundreds of thousands.
    for path in collect_files(&base, 200_000) {
        let rel = path.strip_prefix(workspace_root).unwrap_or(&path);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if !matcher.matches(&rel_str) {
            continue;
        }
        if matches.len() >= limit {
            truncated = true;
            break;
        }
        matches.push(rel_str);
    }

    matches.sort();
    if matches.is_empty() {
        return Ok(format!("no files match '{pattern}'"));
    }

    let mut out = format!("{} file(s) matching '{pattern}':\n", matches.len());
    for m in &matches {
        out.push_str(m);
        out.push('\n');
    }
    if truncated {
        out.push_str(&format!(
            "\n[truncated at {limit} paths; narrow the pattern or raise 'limit']"
        ));
    }
    Ok(out)
}

/// Executes `fs_grep`: regex-searches file contents and returns `path:line: text`.
pub fn exec_fs_grep(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_grep requires string 'pattern'".to_string())?;

    let base = match args.get("path").and_then(|v| v.as_str()) {
        Some(p) if !p.trim().is_empty() => resolve_workspace_path(workspace_root, p)?,
        _ => workspace_root.to_path_buf(),
    };
    if !base.exists() {
        return Err(format!("fs_grep: '{}' does not exist", base.display()));
    }

    let ignore_case = args
        .get("ignore_case")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let re = regex::RegexBuilder::new(pattern)
        .case_insensitive(ignore_case)
        .build()
        .map_err(|e| format!("fs_grep: invalid pattern '{pattern}': {e}"))?;

    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(100)
        .clamp(1, 500) as usize;

    let include = match args.get("include").and_then(|v| v.as_str()) {
        Some(p) if !p.trim().is_empty() => Some(SimplePattern::new(p.trim())?),
        _ => None,
    };

    let mut out = String::new();
    let mut hits = 0usize;
    let mut truncated = false;

    let files = if base.is_file() {
        vec![base.clone()]
    } else {
        collect_files(&base, 200_000)
    };

    for path in files {
        let rel = path.strip_prefix(workspace_root).unwrap_or(&path);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if let Some(pat) = &include {
            if !pat.matches_path_or_name(&rel_str) {
                continue;
            }
        }

        // Skip anything that is clearly not text; a match inside a binary is noise.
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => continue,
        };
        if bytes.iter().take(8192).any(|b| *b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);

        for (idx, line) in text.lines().enumerate() {
            if !re.is_match(line) {
                continue;
            }
            if hits >= limit {
                truncated = true;
                break;
            }
            let trimmed: String = line.trim().chars().take(400).collect();
            out.push_str(&format!("{rel_str}:{}: {trimmed}\n", idx + 1));
            hits += 1;
        }
        if truncated {
            break;
        }
    }

    if hits == 0 {
        return Ok(format!("no matches for '{pattern}'"));
    }
    if truncated {
        out.push_str(&format!(
            "\n[truncated at {limit} matches; narrow the pattern or raise 'limit']"
        ));
    }
    Ok(out)
}

/// Collects regular files under `root`, skipping noise directories and never following
/// symlinks. Bounded by `max_files` so a pathological tree cannot exhaust memory.
fn collect_files(root: &Path, max_files: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= max_files {
            break;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            // A single unreadable directory must not abort the whole search.
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if !is_skipped_dir(&path) {
                    stack.push(path);
                }
            } else if meta.is_file() {
                out.push(path);
                if out.len() >= max_files {
                    break;
                }
            }
        }
    }
    out
}

/// Directories that never carry useful source and would swamp a walk.
fn is_skipped_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| matches!(n, ".git" | "target" | "node_modules" | ".kumo-data"))
}

/// Minimal glob supporting `*`, `?`, `**` and character classes.
///
/// Deliberately not a full glob crate: the workspace patterns that matter are the
/// `**/*.ext` and `dir/*.ext` forms, and this keeps the dependency surface flat.
struct SimplePattern {
    regex: regex::Regex,
}

impl SimplePattern {
    fn new(pattern: &str) -> Result<Self, String> {
        let mut out = String::from("^");
        let chars: Vec<char> = pattern.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '*' => {
                    if chars.get(i + 1) == Some(&'*') {
                        // `**/` spans directories, `**` alone matches anything.
                        if chars.get(i + 2) == Some(&'/') {
                            out.push_str("(?:[^/]+/)*");
                            i += 3;
                        } else {
                            out.push_str(".*");
                            i += 2;
                        }
                    } else {
                        out.push_str("[^/]*");
                        i += 1;
                    }
                }
                '?' => {
                    out.push_str("[^/]");
                    i += 1;
                }
                '[' => {
                    // Copy a character class through, closing on the first `]`.
                    let start = i;
                    i += 1;
                    if chars.get(i) == Some(&'!') {
                        i += 1;
                    }
                    while i < chars.len() && chars[i] != ']' {
                        i += 1;
                    }
                    if i >= chars.len() {
                        return Err(format!("fs pattern '{pattern}': unclosed '['"));
                    }
                    let mut class: String = chars[start + 1..i].iter().collect();
                    if let Some(rest) = class.strip_prefix('!') {
                        class = format!("^{rest}");
                    }
                    out.push('[');
                    out.push_str(&class);
                    out.push(']');
                    i += 1;
                }
                c => {
                    out.push_str(&regex::escape(&c.to_string()));
                    i += 1;
                }
            }
        }
        out.push('$');
        let regex = regex::Regex::new(&out).map_err(|e| format!("fs pattern '{pattern}': {e}"))?;
        Ok(Self { regex })
    }

    fn matches(&self, path: &str) -> bool {
        self.regex.is_match(path)
    }

    /// Include filters are conventionally written against the file name (`*.rs`), not the
    /// full relative path, so match either. Without this `include: "*.rs"` would silently
    /// skip every file in a subdirectory.
    fn matches_path_or_name(&self, path: &str) -> bool {
        if self.regex.is_match(path) {
            return true;
        }
        match path.rsplit_once('/') {
            Some((_, name)) => self.regex.is_match(name),
            None => false,
        }
    }
}

/// Tool definition for `fs_edit`, exposed separately so the dispatcher can
/// register/approve it without going through `builtin_tool_defs`.
pub fn fs_edit_tool_def() -> ChatToolDef {
    ChatToolDef {
        name: "fs_edit".to_string(),
        description:
            "Replace an exact snippet inside an existing UTF-8 file without rewriting the whole file (requires Approval Gate confirmation). Fails when `old_string` is not unique unless `replace_all` is true."
                .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Relative path within workspace" },
                "old_string": { "type": "string", "description": "Exact text to replace; must occur exactly once unless replace_all is true" },
                "new_string": { "type": "string", "description": "Replacement text; must differ from old_string" },
                "replace_all": { "type": "boolean", "description": "Replace every occurrence instead of requiring a unique match (default false)" }
            },
            "required": ["path", "old_string", "new_string"],
            "additionalProperties": false
        }),
    }
}

// ---------------------------------------------------------------------------
// JSON-Schema-lite validation
// ---------------------------------------------------------------------------

/// Validates `args` against the subset of JSON Schema used by KumoBot tool
/// definitions. Unknown schema keywords are ignored.
pub fn validate_tool_args(schema: &Value, args: &Value) -> Result<(), String> {
    validate_tool_args_for("tool", schema, args)
}

/// Same as [`validate_tool_args`] but names the tool in the failure message.
pub fn validate_tool_args_for(tool_name: &str, schema: &Value, args: &Value) -> Result<(), String> {
    match validate_schema_value(schema, args, "", 0) {
        Ok(()) => Ok(()),
        Err(detail) => {
            let compact = serde_json::to_string(schema).unwrap_or_else(|_| "{}".to_string());
            let schema_text = cap_tool_output(compact, 2048);
            Err(format!(
                "invalid arguments for {tool_name}: {detail}. Expected schema: {schema_text}"
            ))
        }
    }
}

fn validate_schema_value(
    schema: &Value,
    value: &Value,
    path: &str,
    depth: usize,
) -> Result<(), String> {
    if depth > 16 {
        return Ok(());
    }
    let Some(schema_obj) = schema.as_object() else {
        return Ok(());
    };

    if let Some(type_spec) = schema_obj.get("type") {
        if !json_type_matches(type_spec, value) {
            let expected = match type_spec {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            return Err(format!(
                "{} must be of type {expected} (got {})",
                describe_location(path),
                describe_json_value(value)
            ));
        }
    }

    if let Some(Value::Array(allowed)) = schema_obj.get("enum") {
        if !allowed.iter().any(|candidate| candidate == value) {
            let options = serde_json::to_string(&Value::Array(allowed.clone()))
                .unwrap_or_else(|_| "[]".to_string());
            return Err(format!(
                "{} must be one of {options} (got {})",
                describe_location(path),
                describe_json_value(value)
            ));
        }
    }

    if let Some(number) = value.as_f64() {
        if let Some(minimum) = schema_obj.get("minimum").and_then(Value::as_f64) {
            if number < minimum {
                return Err(format!(
                    "{} must be >= {} (got {})",
                    describe_location(path),
                    render_bound(&schema_obj["minimum"]),
                    describe_json_value(value)
                ));
            }
        }
        if let Some(maximum) = schema_obj.get("maximum").and_then(Value::as_f64) {
            if number > maximum {
                return Err(format!(
                    "{} must be <= {} (got {})",
                    describe_location(path),
                    render_bound(&schema_obj["maximum"]),
                    describe_json_value(value)
                ));
            }
        }
    }

    if let Some(obj) = value.as_object() {
        if let Some(Value::Array(required)) = schema_obj.get("required") {
            for key in required.iter().filter_map(Value::as_str) {
                if !obj.contains_key(key) {
                    return Err(format!("missing required field '{key}'"));
                }
            }
        }
        let properties = schema_obj.get("properties").and_then(Value::as_object);
        if let Some(properties) = properties {
            let required_keys: Vec<&str> = schema_obj
                .get("required")
                .and_then(Value::as_array)
                .map(|keys| keys.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            for (key, child_value) in obj {
                if let Some(child_schema) = properties.get(key) {
                    // Models routinely send an explicit null for an omitted
                    // optional field; treat it as absent, like the executors do.
                    if child_value.is_null() && !required_keys.contains(&key.as_str()) {
                        continue;
                    }
                    let child_path = join_path(path, key);
                    validate_schema_value(child_schema, child_value, &child_path, depth + 1)?;
                }
            }
        }
        if schema_obj.get("additionalProperties") == Some(&Value::Bool(false)) {
            let known: Vec<&str> = properties
                .map(|p| p.keys().map(String::as_str).collect())
                .unwrap_or_default();
            for key in obj.keys() {
                if !known.contains(&key.as_str()) {
                    let allowed = if known.is_empty() {
                        "none".to_string()
                    } else {
                        serde_json::to_string(&known).unwrap_or_default()
                    };
                    return Err(format!(
                        "unexpected field '{key}' (additionalProperties: false; allowed keys: {allowed})"
                    ));
                }
            }
        }
    }

    if let (Some(items_schema), Some(arr)) = (schema_obj.get("items"), value.as_array()) {
        for (idx, item) in arr.iter().enumerate() {
            let child_path = format!("{path}[{idx}]");
            validate_schema_value(items_schema, item, &child_path, depth + 1)?;
        }
    }

    Ok(())
}

fn join_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

fn describe_location(path: &str) -> String {
    if path.is_empty() {
        "arguments".to_string()
    } else {
        format!("'{path}'")
    }
}

fn describe_json_value(value: &Value) -> String {
    let rendered = serde_json::to_string(value).unwrap_or_else(|_| value.to_string());
    cap_tool_output(rendered, 512)
}

fn render_bound(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
}

fn json_type_matches(type_spec: &Value, value: &Value) -> bool {
    match type_spec {
        Value::String(name) => json_type_name_matches(name, value),
        Value::Array(names) => names
            .iter()
            .filter_map(Value::as_str)
            .any(|name| json_type_name_matches(name, value)),
        _ => true,
    }
}

fn json_type_name_matches(name: &str, value: &Value) -> bool {
    match name {
        "object" => value.is_object(),
        "string" => value.is_string(),
        "integer" => match value {
            Value::Number(n) => {
                n.is_i64() || n.is_u64() || n.as_f64().is_some_and(|f| f.fract() == 0.0)
            }
            _ => false,
        },
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "null" => value.is_null(),
        // Unknown type keywords are schema bugs, not caller errors.
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// Tool registry
// ---------------------------------------------------------------------------

/// Where a tool definition came from; drives name-collision precedence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolSource {
    Builtin,
    Management,
    Plugin(String),
    Mcp(String),
}

impl ToolSource {
    /// Builtin > Management > Plugin > Mcp.
    pub fn precedence(&self) -> u8 {
        match self {
            ToolSource::Builtin => 3,
            ToolSource::Management => 2,
            ToolSource::Plugin(_) => 1,
            ToolSource::Mcp(_) => 0,
        }
    }

    /// Human-readable origin used in collision diagnostics.
    pub fn describe(&self) -> String {
        match self {
            ToolSource::Builtin => "builtin".to_string(),
            ToolSource::Management => "management".to_string(),
            ToolSource::Plugin(id) => format!("plugin '{id}'"),
            ToolSource::Mcp(name) => format!("mcp '{name}'"),
        }
    }
}

#[derive(Debug)]
struct RegistryEntry {
    def: ChatToolDef,
    source: ToolSource,
}

/// Deterministically merges tool definitions from every source. Names are
/// unique after `insert`; `into_sorted_vec` yields a name-sorted vec so the
/// serialized tool block is byte-stable across iterations.
#[derive(Debug, Default)]
pub struct ToolRegistry {
    entries: BTreeMap<String, RegistryEntry>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Inserts `def`, resolving name collisions by source precedence.
    ///
    /// Returns `Err` only when two *different* registrations claim the same
    /// name at the same precedence (the incoming definition is the loser).
    pub fn insert(&mut self, def: ChatToolDef, source: ToolSource) -> Result<(), String> {
        if !is_valid_tool_name(&def.name) {
            return Err(format!(
                "invalid tool name '{}': must match ^[a-zA-Z0-9_-]{{1,{MAX_TOOL_NAME_LEN}}}$",
                def.name
            ));
        }
        let Some(existing) = self.entries.get(&def.name) else {
            self.entries
                .insert(def.name.clone(), RegistryEntry { def, source });
            return Ok(());
        };
        if existing.def == def && existing.source == source {
            return Ok(());
        }
        let existing_rank = existing.source.precedence();
        let incoming_rank = source.precedence();
        if incoming_rank > existing_rank {
            self.entries
                .insert(def.name.clone(), RegistryEntry { def, source });
            Ok(())
        } else if incoming_rank < existing_rank {
            Ok(())
        } else if existing.source == source {
            // Same source claiming a name twice (e.g. one plugin shipping two
            // tools with the same name): keep the first registration so the
            // result is deterministic, but surface the authoring bug.
            tracing::warn!(
                tool = %def.name,
                source = %source.describe(),
                "tool name registered twice by the same source; keeping the first definition"
            );
            Ok(())
        } else {
            Err(format!(
                "tool name collision for '{}': {} and {} have the same precedence; keeping the first registration ({}). Rename one of them.",
                def.name,
                existing.source.describe(),
                source.describe(),
                existing.source.describe()
            ))
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up a winning definition. Used by tests and by callers that validate before
    /// advertising the tool list.
    #[allow(dead_code)]
    pub fn get(&self, name: &str) -> Option<&ChatToolDef> {
        self.entries.get(name).map(|entry| &entry.def)
    }

    /// Consumes the registry and returns the winning definitions sorted by name.
    pub fn into_sorted_vec(self) -> Vec<ChatToolDef> {
        self.entries.into_values().map(|entry| entry.def).collect()
    }
}

/// Tool names must be provider-safe: `^[a-zA-Z0-9_-]{1,64}$`.
pub fn is_valid_tool_name(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_TOOL_NAME_LEN {
        return false;
    }
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

// ---------------------------------------------------------------------------
// Workspace paths
// ---------------------------------------------------------------------------

/// Resolves a user/model-supplied path strictly within `workspace_root`, rejecting traversal outside it.
pub fn resolve_workspace_path(workspace_root: &Path, raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("path must not be empty".to_string());
    }

    let candidate = Path::new(trimmed);
    let root_abs =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());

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
                    return Err(format!("path '{raw_path}' escapes workspace root via '..'"));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("invalid path prefix in '{raw_path}'"));
            }
        }
    }

    Ok(workspace_root.join(normalized))
}

// ---------------------------------------------------------------------------
// fs_read
// ---------------------------------------------------------------------------

/// Unbounded-budget variant kept for tests and embedders; the dispatcher calls the capped
/// form directly so a single tool result can never exceed the model's budget.
#[allow(dead_code)]
pub async fn exec_fs_read(workspace_root: &Path, args: &Value) -> Result<String, String> {
    exec_fs_read_capped(workspace_root, args, DEFAULT_TOOL_OUTPUT_MAX_BYTES).await
}

/// Reads a file with line selection applied *before* the byte budget, so line
/// ranges past the byte cap still work. Output is truncated on a char boundary
/// with an explicit marker carrying the file's total line count.
pub async fn exec_fs_read_capped(
    workspace_root: &Path,
    args: &Value,
    max_output_bytes: usize,
) -> Result<String, String> {
    let path_str = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_read requires string 'path'".to_string())?;
    let target = resolve_workspace_path(workspace_root, path_str)?;
    let start_line = parse_line_arg(args, "start_line")?;
    let end_line = parse_line_arg(args, "end_line")?;
    if let (Some(start), Some(end)) = (start_line, end_line) {
        if end < start {
            return Err(format!(
                "fs_read: end_line ({end}) must be >= start_line ({start})"
            ));
        }
    }

    let max_output_bytes = max_output_bytes.max(1);
    let meta = tokio::fs::metadata(&target)
        .await
        .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
    if meta.is_dir() {
        return Err(format!(
            "'{}' is a directory, not a file; use shell_exec to list it",
            target.display()
        ));
    }
    let file_len = meta.len();

    if start_line.is_none() && end_line.is_none() {
        if file_len <= max_output_bytes as u64 || file_len > MAX_FS_READ_SCAN_BYTES {
            // Fits as-is, or too large to line-scan: raw text with a byte marker.
            return read_whole_file_capped(&target, max_output_bytes, file_len).await;
        }
        // Would be truncated: switch to the numbered form so the model gets
        // line numbers, the total line count, and a range to continue from.
        return read_line_range(&target, path_str, Some(1), None, max_output_bytes, file_len).await;
    }
    read_line_range(
        &target,
        path_str,
        start_line,
        end_line,
        max_output_bytes,
        file_len,
    )
    .await
}

fn parse_line_arg(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let raw = value.as_u64().ok_or_else(|| {
                format!("fs_read: '{key}' must be a positive integer (got {value})")
            })?;
            if raw < 1 {
                return Err(format!("fs_read: '{key}' must be >= 1 (got {raw})"));
            }
            Ok(Some(raw as usize))
        }
    }
}

/// Returns the length of the longest prefix of `bytes` that does not end in an
/// incomplete UTF-8 sequence. Used so a byte-budget cut never emits a dangling
/// U+FFFD for a sequence we chopped in half.
fn utf8_safe_prefix_len(bytes: &[u8]) -> usize {
    let len = bytes.len();
    for back in 1..=len.min(4) {
        let idx = len - back;
        let b = bytes[idx];
        if b < 0x80 {
            return len;
        }
        if b & 0xC0 == 0x80 {
            continue;
        }
        let sequence_len = if b & 0xE0 == 0xC0 {
            2
        } else if b & 0xF0 == 0xE0 {
            3
        } else if b & 0xF8 == 0xF0 {
            4
        } else {
            return len;
        };
        return if back < sequence_len { idx } else { len };
    }
    len
}

async fn read_whole_file_capped(
    target: &Path,
    max_output_bytes: usize,
    file_len: u64,
) -> Result<String, String> {
    let file = tokio::fs::File::open(target)
        .await
        .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
    let mut reader = BufReader::new(file);
    let mut kept: Vec<u8> = Vec::with_capacity(max_output_bytes.min(1 << 20));
    let mut truncated = false;

    loop {
        let remaining = max_output_bytes.saturating_sub(kept.len());
        if remaining == 0 {
            let mut probe = [0u8; 1];
            let read = reader
                .read(&mut probe)
                .await
                .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
            truncated = read > 0;
            break;
        }
        let mut chunk = vec![0u8; remaining.min(8192)];
        let read = reader
            .read(&mut chunk)
            .await
            .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
        if read == 0 {
            break;
        }
        kept.extend_from_slice(&chunk[..read]);
    }

    // Trim a sequence the budget chopped in half, then decode lossily so real
    // invalid bytes inside the file still render instead of dropping the rest.
    if truncated {
        kept.truncate(utf8_safe_prefix_len(&kept));
    }
    let mut text = String::from_utf8_lossy(&kept).into_owned();
    if truncated {
        let kept_len = kept.len();
        append_truncation_marker(&mut text, kept_len, Some(file_len as usize));
    }
    Ok(text)
}

async fn read_line_range(
    target: &Path,
    path_str: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
    max_output_bytes: usize,
    file_len: u64,
) -> Result<String, String> {
    let start = start_line.unwrap_or(1);
    let end = end_line.unwrap_or(usize::MAX);
    if file_len > MAX_FS_READ_SCAN_BYTES {
        return Err(format!(
            "fs_read: '{}' is {file_len} bytes, which exceeds the {MAX_FS_READ_SCAN_BYTES}-byte line-scan limit; use shell_exec (e.g. `sed -n '{start},+200p' FILE` or `tail -n 200 FILE`) to read that range, or fs_read without start_line/end_line to read the head",
            target.display()
        ));
    }

    let file = tokio::fs::File::open(target)
        .await
        .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
    let mut reader = BufReader::new(file);

    let mut line = Vec::new();
    let mut line_no = 0usize;
    let mut total_lines = 0usize;
    let mut reached_eof = false;
    let mut last_shown = start.saturating_sub(1);
    let mut out = String::new();
    let mut truncated = false;
    let mut clipped_line: Option<(usize, usize, usize)> = None;

    loop {
        line.clear();
        let read = reader
            .read_until(b'\n', &mut line)
            .await
            .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
        if read == 0 {
            reached_eof = true;
            total_lines = line_no;
            break;
        }
        line_no += 1;
        if line_no > end {
            // Requested range is satisfied; no need to scan the rest of the file.
            break;
        }
        if line_no < start {
            continue;
        }
        let mut raw: &[u8] = &line;
        while let Some(last) = raw.last() {
            if *last == b'\n' || *last == b'\r' {
                raw = &raw[..raw.len() - 1];
            } else {
                break;
            }
        }
        // Splitting on '\n' guarantees a char boundary; lossy decoding per line
        // therefore never shreds a multi-byte character across lines.
        let text = String::from_utf8_lossy(raw).into_owned();
        let prefix_len = line_no.to_string().len() + 2; // "{line_no}: "
        let separator = if out.is_empty() { 0 } else { 1 };
        let remaining = max_output_bytes.saturating_sub(out.len() + separator);
        if prefix_len + text.len() <= remaining {
            if separator == 1 {
                out.push('\n');
            }
            out.push_str(&line_no.to_string());
            out.push_str(": ");
            out.push_str(&text);
            last_shown = line_no;
            if line_no >= end {
                break;
            }
            continue;
        }
        truncated = true;
        // The line does not fit whole. Clip its head only when the line itself is
        // larger than the whole budget (otherwise stopping before it is cleaner
        // and the model can just request the next line range).
        let available = remaining.saturating_sub(prefix_len);
        let line_needs_clipping = out.is_empty() || text.len() > max_output_bytes;
        if line_needs_clipping && available >= 16 {
            let mut cut = available.min(text.len());
            while cut > 0 && !text.is_char_boundary(cut) {
                cut -= 1;
            }
            if separator == 1 {
                out.push('\n');
            }
            out.push_str(&line_no.to_string());
            out.push_str(": ");
            out.push_str(&text[..cut]);
            last_shown = line_no;
            clipped_line = Some((line_no, cut, text.len()));
        }
        break;
    }

    let mut count_capped = false;
    if !reached_eof {
        if truncated {
            // The marker reports the total line count, so finish counting —
            // bounded, so a pathological file cannot stall the tool call.
            let (extra, complete) =
                count_remaining_lines(&mut reader, target, MAX_COUNT_LINES).await?;
            total_lines = line_no + extra;
            count_capped = !complete;
        } else {
            // Range satisfied early and nothing was lost: the exact total is
            // irrelevant, so skip scanning the rest of a potentially large file.
            total_lines = line_no;
        }
    }

    if start > total_lines && !truncated {
        return Err(format!(
            "fs_read: start_line {start} is beyond end of file: '{}' has {total_lines} lines",
            target.display()
        ));
    }

    let line_count_label = if count_capped {
        format!("more than {total_lines}")
    } else {
        total_lines.to_string()
    };

    if truncated {
        match clipped_line {
            Some((line_number, kept_bytes, full_len)) => out.push_str(&format!(
                "\n\n[truncated: line {line_number} is {full_len} bytes; only the first {kept_bytes} bytes are shown (output limit {max_output_bytes}; '{}' has {line_count_label} lines). Use shell_exec with cut/sed to read the rest, or start_line={} to continue after it.]",
                path_str,
                line_number + 1
            )),
            None => out.push_str(&format!(
                "\n\n[truncated: kept {} bytes (output limit {max_output_bytes}); '{}' has {line_count_label} lines, showing lines {start}-{last_shown}. Re-run with start_line={} to continue.]",
                out.len(),
                path_str,
                last_shown + 1
            )),
        }
    }

    Ok(out)
}

/// Counts the newline-terminated records left in `reader`, without buffering
/// them, up to `max_lines`. Returns `(counted, reached_eof)`.
async fn count_remaining_lines(
    reader: &mut BufReader<tokio::fs::File>,
    target: &Path,
    max_lines: usize,
) -> Result<(usize, bool), String> {
    let mut scratch = Vec::new();
    let mut count = 0usize;
    loop {
        if count >= max_lines {
            return Ok((count, false));
        }
        scratch.clear();
        let read = reader
            .read_until(b'\n', &mut scratch)
            .await
            .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
        if read == 0 {
            return Ok((count, true));
        }
        count += 1;
    }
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

// ---------------------------------------------------------------------------
// fs_edit
// ---------------------------------------------------------------------------

/// Replaces `old_string` with `new_string` in a single file. Returns a short
/// summary instead of the file contents, so a one-line change costs one line.
pub fn exec_fs_edit(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let path_str = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_edit requires string 'path'".to_string())?;
    let old_string = args
        .get("old_string")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_edit requires string 'old_string'".to_string())?;
    let new_string = args
        .get("new_string")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_edit requires string 'new_string'".to_string())?;
    let replace_all = match args.get("replace_all") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(other) => {
            return Err(format!(
                "fs_edit: 'replace_all' must be a boolean (got {other})"
            ))
        }
    };

    if old_string.is_empty() {
        return Err("fs_edit: 'old_string' must not be empty".to_string());
    }
    if old_string == new_string {
        return Err(
            "fs_edit: 'old_string' and 'new_string' are identical; nothing to change".to_string(),
        );
    }

    let target = resolve_workspace_path(workspace_root, path_str)?;
    let content = std::fs::read_to_string(&target).map_err(|e| {
        format!(
            "fs_edit: failed to read '{}' as UTF-8 text: {e}",
            target.display()
        )
    })?;

    let occurrences = content.match_indices(old_string).count();
    if occurrences == 0 {
        return Err(format!(
            "fs_edit: old_string not found in '{path_str}' (0 occurrences). {}. Provide the exact text including indentation.",
            differing_context(&content, old_string)
        ));
    }
    if occurrences > 1 && !replace_all {
        let first_line = line_of_offset(&content, content.find(old_string).unwrap_or(0));
        return Err(format!(
            "fs_edit: old_string occurs {occurrences} times in '{path_str}' (first at line {first_line}); include more surrounding context to make it unique, or set replace_all=true to replace all {occurrences} occurrences"
        ));
    }

    let first_match_line = line_of_offset(&content, content.find(old_string).unwrap_or(0));
    let updated = if replace_all {
        content.replace(old_string, new_string)
    } else {
        content.replacen(old_string, new_string, 1)
    };
    if updated == content {
        return Ok(format!("fs_edit: no changes applied to '{path_str}'"));
    }
    std::fs::write(&target, updated.as_bytes())
        .map_err(|e| format!("fs_edit: failed to write '{}': {e}", target.display()))?;

    if replace_all && occurrences > 1 {
        Ok(format!(
            "fs_edit: replaced {occurrences} occurrences of old_string in '{path_str}' (first at line {first_match_line}); file is now {} bytes",
            updated.len()
        ))
    } else {
        Ok(format!(
            "fs_edit: replaced 1 occurrence at line {first_match_line} in '{path_str}'; file is now {} bytes",
            updated.len()
        ))
    }
}

fn line_of_offset(content: &str, offset: usize) -> usize {
    content[..offset.min(content.len())]
        .bytes()
        .filter(|b| *b == b'\n')
        .count()
        + 1
}

/// Best-effort "nearest place the model probably meant" excerpt for a zero-match edit.
fn differing_context(content: &str, old_string: &str) -> String {
    let old_first_line = old_string.lines().next().unwrap_or("");
    let old_trimmed = old_first_line.trim();
    if !old_trimmed.is_empty() {
        if let Some(offset) = content.find(old_trimmed) {
            let line_no = line_of_offset(content, offset);
            return format!(
                "First differing context (line {line_no} matches the start of old_string): {}",
                excerpt_around_line(content, line_no, 2)
            );
        }
    }

    let trimmed_needle = old_string.trim();
    if !trimmed_needle.is_empty()
        && trimmed_needle != old_string
        && content.contains(trimmed_needle)
    {
        return "old_string matches only after trimming whitespace; check the indentation"
            .to_string();
    }

    if let Some((line_no, line, score)) = closest_line(content, old_trimmed) {
        if score >= 3 {
            let mut boundary = score.min(old_trimmed.len());
            while boundary > 0 && !old_trimmed.is_char_boundary(boundary) {
                boundary -= 1;
            }
            let shared_prefix = &old_trimmed[..boundary];
            return format!(
                "Closest line is {line_no}: `{}` which shares the prefix `{}` with old_string's first line `{old_trimmed}`; the remaining text differs. Context: {}",
                truncate_for_display(line, 200),
                truncate_for_display(shared_prefix, 120),
                excerpt_around_line(content, line_no, 1)
            );
        }
    }

    format!("File begins with: {}", excerpt_around_line(content, 1, 3))
}

/// Finds the line whose trimmed content shares the longest prefix with `needle`.
fn closest_line<'a>(content: &'a str, needle: &str) -> Option<(usize, &'a str, usize)> {
    if needle.is_empty() {
        return None;
    }
    let needle_bytes = needle.as_bytes();
    let mut best: Option<(usize, &str, usize)> = None;
    for (idx, line) in content.lines().enumerate() {
        let candidate = line.trim();
        let shared = candidate
            .bytes()
            .zip(needle_bytes.iter().copied())
            .take_while(|(a, b)| a == b)
            .count();
        if best.is_none_or(|(_, _, score)| shared > score) {
            best = Some((idx + 1, line, shared));
        }
    }
    best
}

fn truncate_for_display(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let clipped: String = text.chars().take(max_chars).collect();
    format!("{clipped}…")
}

fn excerpt_around_line(content: &str, line_no: usize, context: usize) -> String {
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return "<empty file>".to_string();
    }
    let first = line_no.saturating_sub(context).max(1);
    let last = (line_no + context).min(lines.len());
    let mut out = Vec::new();
    for number in first..=last {
        out.push(format!("{number}: {}", lines[number - 1]));
    }
    cap_tool_output(out.join("\n"), 1024)
}

// ---------------------------------------------------------------------------
// shell_exec
// ---------------------------------------------------------------------------

/// Structured result of a capped shell invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub timed_out: bool,
    pub duration_ms: u64,
}

/// Environment variables carried into tool shells. Everything else is dropped
/// by `Command::env_clear`; sensitive names are filtered even if allowlisted.
const SHELL_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "TMP",
    "TEMP",
    "PWD",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_NUMERIC",
    "LC_TIME",
    "TZ",
    "TERM",
    "COLORTERM",
    // Windows
    "SYSTEMROOT",
    "COMSPEC",
    "PATHEXT",
    "WINDIR",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMFILES",
    "PROGRAMDATA",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    // Toolchain locations (paths, never credentials)
    "CARGO_HOME",
    "RUSTUP_HOME",
];

/// Returns true when an environment variable name looks like a credential.
pub fn is_sensitive_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    if upper == "KUMO_MASTER_KEY" {
        return true;
    }
    const MARKERS: &[&str] = &[
        "SECRET",
        "TOKEN",
        "KEY",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
    ];
    MARKERS.iter().any(|marker| upper.contains(marker))
}

/// The explicit allowlist of inherited environment variables for tool shells.
pub fn sanitized_shell_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    for (key, value) in std::env::vars_os() {
        let Some(key) = key.to_str() else {
            continue;
        };
        if is_sensitive_env_name(key) {
            continue;
        }
        if !SHELL_ENV_ALLOWLIST
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(key))
        {
            continue;
        }
        env.push((key.to_string(), value.to_string_lossy().into_owned()));
    }
    env
}

/// Backwards-compatible wrapper around [`exec_shell_exec_capped`] using the
/// default timeout and output budget.
///
/// Both streams are capped at half the budget so the serialized result (which
/// carries `stdout` and `stderr` plus JSON framing and markers) still fits in
/// [`DEFAULT_TOOL_OUTPUT_MAX_BYTES`].
/// Fixed-budget wrapper used by tests and embedders; the dispatcher calls the capped form
/// with the timeout from `AgentConfig`.
#[allow(dead_code)]
pub async fn exec_shell_exec(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let budget = DEFAULT_TOOL_OUTPUT_MAX_BYTES;
    // Reserve room for JSON framing and one marker per stream.
    let per_stream = budget.saturating_sub(1024).max(2) / 2;
    let output = exec_shell_exec_capped(
        workspace_root,
        args,
        Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS),
        per_stream,
    )
    .await?;
    Ok(shell_output_to_json_capped(
        &output,
        budget,
        Some(Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS)),
    ))
}

/// Serializes a [`ShellOutput`] into the JSON tool result shape, echoing the deadline that
/// actually applied.
///
/// A request above the ceiling is clamped, so without this field the model would reason
/// about a timeout value that never took effect — the failure mode observed in Claude Code,
/// where clamping is silent and only a telemetry event records it.
pub fn shell_output_to_json(output: &ShellOutput, applied: Option<Duration>) -> String {
    let mut value = json!({
        "exit_code": output.exit_code,
        "success": output.exit_code == 0 && !output.timed_out,
        "stdout": output.stdout,
        "stderr": output.stderr,
        "truncated": output.truncated,
        "timed_out": output.timed_out,
        "duration_ms": output.duration_ms,
    });

    if let Some(obj) = value.as_object_mut() {
        if let Some(applied) = applied {
            obj.insert(
                "timeout_applied_seconds".to_string(),
                json!(applied.as_secs()),
            );
        }
        // Steer the next action: a timeout is a deadline the caller chose, not evidence
        // that the command is broken.
        obj.insert(
            "next".to_string(),
            json!(if output.timed_out {
                "The command was killed at its deadline. If it needed longer, call again with a larger timeout_seconds (a ceiling applies) or on_timeout=\"background\". Before re-running, check whether the killed command left a partial file, a held lock, or a half-written build directory."
            } else if output.exit_code == 0 {
                "Finished within its deadline."
            } else {
                "Finished with a non-zero exit code. Read stderr before changing anything."
            }),
        );
    }

    value.to_string()
}

/// Like [`shell_output_to_json`] but guarantees the result fits `budget` by
/// shrinking the streams *before* serialization, so the returned string stays
/// parseable JSON (and each shrunk stream carries its own truncation marker).
pub fn shell_output_to_json_capped(
    output: &ShellOutput,
    budget: usize,
    applied: Option<Duration>,
) -> String {
    let full = shell_output_to_json(output, applied);
    if full.len() <= budget {
        return full;
    }
    let mut limit = output.stdout.len().max(output.stderr.len());
    loop {
        limit /= 2;
        let shrunk = ShellOutput {
            stdout: cap_tool_output(output.stdout.clone(), limit),
            stderr: cap_tool_output(output.stderr.clone(), limit),
            truncated: output.truncated
                || output.stdout.len() > limit
                || output.stderr.len() > limit,
            ..output.clone()
        };
        let text = shell_output_to_json(&shrunk, applied);
        if text.len() <= budget {
            return text;
        }
        if limit < 512 {
            // JSON escaping (e.g. NUL -> "\\u0000") can outgrow the raw bytes,
            // so fall back to a marker-only result that is certainly parseable.
            return shell_output_to_json(
                &ShellOutput {
                    stdout: String::new(),
                    stderr: format!(
                        "[output omitted: stdout and stderr exceeded the {budget}-byte tool budget even after truncation. Redirect output to a file (e.g. `cmd > out.log 2>&1`) and read it with fs_read using a line range.]"
                    ),
                    truncated: true,
                    ..output.clone()
                },
                applied,
            );
        }
    }
}

#[derive(Debug, Default, Clone)]
struct CappedOutput {
    text: String,
    truncated: bool,
}

/// Runs a shell command with incremental, byte-capped output collection and a
/// hard timeout that kills the whole process group.
pub async fn exec_shell_exec_capped(
    workspace_root: &Path,
    args: &Value,
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<ShellOutput, String> {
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

    let max_output_bytes = max_output_bytes.max(1);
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
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);
    cmd.env_clear();
    for (key, value) in sanitized_shell_env() {
        cmd.env(key, value);
    }
    #[cfg(unix)]
    {
        // New process group so a timeout can kill grandchildren too.
        cmd.process_group(0);
    }

    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn shell command: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "failed to capture shell stdout".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "failed to capture shell stderr".to_string())?;

    // Drain both pipes concurrently so the child never blocks on a full pipe.
    let stdout_task = tokio::spawn(drain_capped(stdout, max_output_bytes));
    let stderr_task = tokio::spawn(drain_capped(stderr, max_output_bytes));

    let mut timed_out = false;
    let mut exit_status: Option<std::process::ExitStatus> = None;
    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => {
            exit_status =
                Some(status.map_err(|e| format!("failed to wait for shell command: {e}"))?);
        }
        Err(_) => {
            timed_out = true;
            kill_child_tree(&mut child).await;
        }
    }

    let duration_ms = started.elapsed().as_millis() as u64;
    // Pipes are closed now (child reaped / group killed), so draining ends at
    // EOF; the grace period only guards against a straggler that inherited the
    // pipe (e.g. `daemon &`) and would otherwise hang the tool call.
    let drain_grace = Duration::from_secs(2);
    let mut out = join_drain(stdout_task, drain_grace, "stdout").await;
    let err = join_drain(stderr_task, drain_grace, "stderr").await;

    if out.truncated {
        out.text
            .push_str(&stream_truncation_marker("stdout", max_output_bytes));
    }
    let mut stderr_out = err.text;
    if err.truncated {
        stderr_out.push_str(&stream_truncation_marker("stderr", max_output_bytes));
    }
    if timed_out {
        if !stderr_out.is_empty() {
            stderr_out.push('\n');
        }
        stderr_out.push_str(&format!(
            "[timed out after {duration_ms} ms; the command and its child processes were killed]"
        ));
    }

    let exit_code = exit_status.and_then(|status| status.code()).unwrap_or(-1);

    Ok(ShellOutput {
        exit_code,
        stdout: out.text,
        stderr: stderr_out,
        truncated: out.truncated || err.truncated,
        timed_out,
        duration_ms,
    })
}

// ---------------------------------------------------------------------------
// Background shell jobs
// ---------------------------------------------------------------------------

/// Generates a job id. Short enough to type, unique enough that a collision is not a
/// practical concern for a single daemon's job table.
pub fn new_job_id() -> String {
    format!("sh-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
}

/// Returns `(output_log_path, exit_sentinel_path)` for a job.
///
/// Both live under `artifacts/jobs` in the workspace so the model can read the full log
/// with `fs_read` instead of pulling it through a tool result.
pub fn job_paths(workspace_root: &Path, job_id: &str) -> (PathBuf, PathBuf) {
    let dir = workspace_root.join("artifacts").join("jobs");
    (
        dir.join(format!("{job_id}.log")),
        dir.join(format!("{job_id}.exit")),
    )
}

/// Handle returned when a command is detached instead of waited on.
pub struct JobSpawn {
    pub pid: Option<u32>,
    pub pgid: Option<i64>,
}

#[cfg(windows)]
fn ps_single_quoted(path: &Path) -> String {
    let raw = path.to_string_lossy().replace("'", "''");
    format!("'{raw}'")
}

/// Launches a command that must outlive the tool call.
///
/// Differences from [`exec_shell_exec_capped`], each load-bearing:
/// - `kill_on_drop(false)`: the child must not die when this function returns.
/// - stdout/stderr go to a **file the child owns**, not a pipe the daemon holds. A pipe
///   dies with the daemon and takes buffered bytes with it; a file does not.
/// - The command is wrapped so the shell writes its exit code to a sentinel file. That
///   file is the authoritative completion signal, and it survives a daemon restart because
///   the shell that writes it is the child's own process.
///
/// A detached task reaps the child while this daemon lives. If the daemon dies first the
/// child is reparented and reaped by init, and the sentinel still carries the exit code.
pub async fn spawn_background_shell(
    workspace_root: &Path,
    args: &Value,
    job_id: &str,
    output_path: &Path,
    sentinel_path: &Path,
) -> Result<JobSpawn, String> {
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

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create job dir {}: {e}", parent.display()))?;
    }
    // Remove a stale sentinel so a recycled id cannot report a previous run's exit code.
    let _ = std::fs::remove_file(sentinel_path);

    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(output_path)
        .map_err(|e| format!("failed to open job log {}: {e}", output_path.display()))?;
    let log_err = log
        .try_clone()
        .map_err(|e| format!("failed to duplicate job log handle: {e}"))?;

    // The wrapper records the exit code even when the command itself fails to parse: `sh`
    // exits non-zero and still reaches the sentinel write.
    //
    // The command runs in a *subshell* on purpose. Without it, a command containing `exit`
    // would terminate this shell before the sentinel was written, and the job would look
    // permanently "running" to every later probe. The subshell scopes that `exit`.
    #[cfg(not(windows))]
    let mut cmd = {
        let wrapped = format!(
            "(\n{command}\n)\n__kumo_rc=$?\nprintf '%s\\n' \"$__kumo_rc\" > \"$KUMO_JOB_SENTINEL\"\nexit $__kumo_rc"
        );
        let mut c = Command::new("sh");
        c.args(["-c", &wrapped]);
        c
    };

    // Windows has no subshell: `exit` inside a PowerShell scriptblock invoked with `&`
    // terminates the host process, so a sentinel write after it would never run
    // (verified on PowerShell 5.1 and 7.7). The isolation needs a process boundary:
    // the wrapper script runs the command script as a separate `powershell -File`
    // process, captures `$LASTEXITCODE`, writes the sentinel, and exits with the same
    // code. The command script ends with an explicit `exit $LASTEXITCODE` because a
    // bare `powershell -File` exits 0 when its last statement is a failing native
    // command. `-ExecutionPolicy Bypass` covers generated scripts on hosts whose
    // default policy refuses every `.ps1` file.
    #[cfg(windows)]
    let mut cmd = {
        let job_dir = sentinel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| workspace_root.join("artifacts").join("jobs"));
        std::fs::create_dir_all(&job_dir)
            .map_err(|e| format!("failed to create job dir {}: {e}", job_dir.display()))?;
        let inner_path = job_dir.join(format!("{job_id}.cmd.ps1"));
        let wrapper_path = job_dir.join(format!("{job_id}.wrapper.ps1"));
        let mut inner = String::with_capacity(command.len() + 64);
        inner.push_str(command);
        inner.push('\n');
        inner.push_str("if ($null -ne $LASTEXITCODE) { exit $LASTEXITCODE }");
        inner.push('\n');
        std::fs::write(&inner_path, inner).map_err(|e| {
            format!(
                "failed to write job command script {}: {e}",
                inner_path.display()
            )
        })?;
        let inner_literal = ps_single_quoted(&inner_path);
        let mut wrapper = String::with_capacity(inner_literal.len() + 256);
        wrapper.push_str(&format!(
            "& powershell -NoProfile -ExecutionPolicy Bypass -File {inner_literal}"
        ));
        wrapper.push('\n');
        wrapper.push_str("$__kumo_rc = $LASTEXITCODE");
        wrapper.push('\n');
        wrapper.push_str("if ($null -eq $__kumo_rc) { $__kumo_rc = 1 }");
        wrapper.push('\n');
        wrapper.push_str(&format!(
            "Remove-Item -LiteralPath {inner_literal} -ErrorAction SilentlyContinue"
        ));
        wrapper.push('\n');
        wrapper.push_str("$__kumo_rc | Out-File -FilePath $env:KUMO_JOB_SENTINEL -Encoding ascii");
        wrapper.push('\n');
        wrapper.push_str("exit $__kumo_rc");
        wrapper.push('\n');
        std::fs::write(&wrapper_path, wrapper).map_err(|e| {
            format!(
                "failed to write job wrapper script {}: {e}",
                wrapper_path.display()
            )
        })?;
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
        c.arg(&wrapper_path);
        c
    };
    cmd.current_dir(&cwd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::from(log));
    cmd.stderr(Stdio::from(log_err));
    // The whole point: this child must survive the tool call returning.
    cmd.kill_on_drop(false);
    cmd.env_clear();
    for (key, value) in sanitized_shell_env() {
        cmd.env(key, value);
    }
    cmd.env("KUMO_JOB_SENTINEL", sentinel_path);
    cmd.env("KUMO_JOB_ID", job_id);
    #[cfg(unix)]
    {
        // New process group so the job can be killed as a unit later.
        cmd.process_group(0);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn background command: {e}"))?;
    let pid = child.id();

    // Reap while we are alive so the child does not become a zombie. Detached on purpose:
    // the tool call must not wait for it.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });

    Ok(JobSpawn {
        pid,
        // `process_group(0)` makes the child its own group leader, so pgid == pid.
        pgid: pid.map(|p| p as i64),
    })
}

/// Outcome of inspecting a job without waiting on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobProbeStatus {
    /// Still alive; the sentinel has not been written.
    Running,
    /// Finished with this exit code.
    Exited(i32),
    /// No sentinel and no live process: it died without reporting, or the pid was reused.
    Lost,
}

/// A snapshot of a job's state, cheap enough to take on every poll.
#[derive(Debug, Clone)]
pub struct JobProbe {
    pub status: JobProbeStatus,
    pub tail: String,
    pub output_bytes: u64,
    /// How long since the log last grew. Distinguishes "working" from "hung", which are
    /// otherwise byte-identical from the outside.
    pub last_output_age: Option<Duration>,
}

/// Reads the current boot id, used to detect that a recorded pid belongs to a previous
/// boot and therefore cannot be trusted to identify the same process.
pub fn current_boot_id() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Identity token for a process, used together with the boot id to distinguish a live job
/// from a recycled pid. The token is only ever compared against a token recorded for the
/// same pid on the same OS, so equality (same process vs. pid reuse) is all that matters,
/// even though the units differ by platform:
///
/// - Unix: field 22 (`starttime`) of `/proc/<pid>/stat`, clock ticks since boot.
/// - Windows: the process creation time from `GetProcessTimes`, a `FILETIME` in 100ns
///   intervals since 1601-01-01, recombined into a single `i64`.
///
/// Returns `None` when no such process is running (or it cannot be inspected).
pub fn proc_starttime(pid: i64) -> Option<i64> {
    proc_starttime_impl(pid)
}

#[cfg(not(windows))]
fn proc_starttime_impl(pid: i64) -> Option<i64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // `comm` (field 2) may contain spaces and parentheses, so count from the last ')'.
    // Fields after comm begin at field 3, so starttime (22) is index 19.
    let close = stat.rfind(')')?;
    stat.get(close + 2..)?
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

#[cfg(windows)]
fn proc_starttime_impl(pid: i64) -> Option<i64> {
    // Windows pids are u32; a non-positive or out-of-range value cannot be a live process.
    if pid <= 0 {
        return None;
    }
    let pid = u32::try_from(pid).ok()?;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    // Declared directly against kernel32 so no extra crate dependency is needed:
    // `OpenProcess` with `PROCESS_QUERY_LIMITED_INFORMATION` is sufficient for
    // `GetProcessTimes`, and the creation time identifies the process instance.
    extern "system" {
        fn OpenProcess(
            desired_access: u32,
            inherit_handle: i32,
            process_id: u32,
        ) -> *mut std::ffi::c_void;
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    // SAFETY: `handle` is owned by this call and closed on every path below;
    // `creation` outlives the `GetProcessTimes` call that fills it.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut creation = FileTime { low: 0, high: 0 };
        let mut exit = FileTime { low: 0, high: 0 };
        let mut kernel = FileTime { low: 0, high: 0 };
        let mut user = FileTime { low: 0, high: 0 };
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let filetime = (u64::from(creation.high) << 32) | u64::from(creation.low);
        i64::try_from(filetime).ok()
    }
}

/// Returns true when `pid` is alive and, if a start time was recorded, is the same process.
pub fn pid_is_live(pid: i64, expected_starttime: Option<i64>) -> bool {
    match proc_starttime(pid) {
        // Live and, when we have a record, provably the same process.
        Some(actual) => expected_starttime.is_none_or(|expected| expected == actual),
        None => false,
    }
}

/// Reads the last `max_bytes` of a file on a char boundary.
fn read_tail(path: &Path, max_bytes: usize) -> (String, u64) {
    use std::io::{Read, Seek, SeekFrom};

    let Ok(mut file) = std::fs::File::open(path) else {
        return (String::new(), 0);
    };
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    if total == 0 {
        return (String::new(), 0);
    }
    let max_bytes = max_bytes.max(1) as u64;
    let start = total.saturating_sub(max_bytes);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return (String::new(), total);
    }
    let mut buf = Vec::with_capacity(max_bytes as usize);
    if file.read_to_end(&mut buf).is_err() {
        return (String::new(), total);
    }
    // A tail cut mid-sequence would render as U+FFFD; skip leading continuation bytes so
    // the output starts on a char boundary.
    if start > 0 {
        let skip = buf
            .iter()
            .position(|b| (*b & 0xC0) != 0x80)
            .unwrap_or(buf.len());
        buf.drain(..skip);
    }
    (String::from_utf8_lossy(&buf).into_owned(), total)
}

/// Inspects a job from its files and process identity, without needing the database.
pub fn probe_shell_job(
    output_path: &Path,
    sentinel_path: &Path,
    pid: Option<i64>,
    expected_starttime: Option<i64>,
    tail_bytes: usize,
) -> JobProbe {
    let (tail, output_bytes) = read_tail(output_path, tail_bytes);
    let last_output_age = std::fs::metadata(output_path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|m| std::time::SystemTime::now().duration_since(m).ok());

    // The sentinel is authoritative: the shell writes it whatever happens to the command,
    // and it survives a daemon restart because the child owns it.
    if let Some(code) = std::fs::read_to_string(sentinel_path)
        .ok()
        .and_then(|text| text.trim().parse::<i32>().ok())
    {
        return JobProbe {
            status: JobProbeStatus::Exited(code),
            tail,
            output_bytes,
            last_output_age,
        };
    }

    if let Some(pid) = pid {
        if pid_is_live(pid, expected_starttime) {
            return JobProbe {
                status: JobProbeStatus::Running,
                tail,
                output_bytes,
                last_output_age,
            };
        }
    }

    JobProbe {
        status: JobProbeStatus::Lost,
        tail,
        output_bytes,
        last_output_age,
    }
}

/// Sends a signal to a whole process group.
#[cfg(unix)]
async fn signal_group(pgid: i64, signal: &str) -> bool {
    let target = format!("-{pgid}");
    for kill_bin in ["/bin/kill", "/usr/bin/kill", "kill"] {
        if Command::new(kill_bin)
            .args([signal, "--", target.as_str()])
            .stderr(Stdio::null())
            .status()
            .await
            .is_ok_and(|status| status.success())
        {
            return true;
        }
    }
    false
}

/// Stops a background job: SIGTERM to the group, a grace period, then SIGKILL.
///
/// The grace period matters because a build tool flushing artifacts needs a chance to
/// finish; a bare SIGKILL leaves half-written output that the model then reasons about.
pub async fn kill_shell_job(pid: i64, grace: Duration) -> Result<(), String> {
    #[cfg(unix)]
    {
        let pgid = pid;
        if signal_group(pgid, "-TERM").await {
            let deadline = Instant::now() + grace;
            while Instant::now() < deadline {
                if proc_starttime(pid).is_none() {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        if signal_group(pgid, "-KILL").await {
            return Ok(());
        }
        Err(format!(
            "failed to signal process group {pgid}; the job may still be running"
        ))
    }
    #[cfg(not(unix))]
    {
        let _ = grace;
        Err(format!(
            "killing a background job is not supported on this platform (pid {pid})"
        ))
    }
}

async fn join_drain(
    task: tokio::task::JoinHandle<std::io::Result<CappedOutput>>,
    grace: Duration,
    stream: &str,
) -> CappedOutput {
    match tokio::time::timeout(grace, task).await {
        Ok(Ok(Ok(output))) => output,
        Ok(Ok(Err(err))) => {
            tracing::warn!(%err, stream, "shell_exec: failed to read {stream}");
            CappedOutput::default()
        }
        Ok(Err(join_err)) => {
            tracing::warn!(%join_err, stream, "shell_exec: drain task failed");
            CappedOutput::default()
        }
        Err(_) => CappedOutput {
            text: format!("[{stream} still open after the command exited; reader abandoned]"),
            truncated: false,
        },
    }
}

fn stream_truncation_marker(stream: &str, cap: usize) -> String {
    format!(
        "\n\n[truncated: {stream} capped at {cap} bytes; the remaining output was discarded. Redirect output to a file (e.g. `cmd > out.log 2>&1`) and read it with fs_read using a line range.]"
    )
}

/// Reads a child pipe to EOF, keeping at most `cap` bytes and draining the rest
/// so the child never blocks on a full pipe.
async fn drain_capped<R>(mut reader: R, cap: usize) -> std::io::Result<CappedOutput>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf = [0u8; 8192];
    let mut kept: Vec<u8> = Vec::with_capacity(cap.min(64 * 1024));
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buf).await?;
        if read == 0 {
            break;
        }
        let room = cap.saturating_sub(kept.len());
        if room == 0 {
            truncated = true;
            continue;
        }
        let take = room.min(read);
        kept.extend_from_slice(&buf[..take]);
        if take < read {
            truncated = true;
        }
    }

    // Trim a sequence the cap chopped in half, then decode lossily so real
    // invalid/binary bytes still render (as U+FFFD) instead of dropping the rest.
    if truncated {
        kept.truncate(utf8_safe_prefix_len(&kept));
    }
    let text = String::from_utf8_lossy(&kept).into_owned();
    Ok(CappedOutput { text, truncated })
}

async fn kill_child_tree(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Negative pid targets the whole process group created by process_group(0).
        let target = format!("-{pid}");
        let mut sent = false;
        for kill_bin in ["/bin/kill", "/usr/bin/kill", "kill"] {
            if Command::new(kill_bin)
                .args(["-KILL", "--", target.as_str()])
                .stderr(Stdio::null())
                .status()
                .await
                .is_ok_and(|status| status.success())
            {
                sent = true;
                break;
            }
        }
        if !sent {
            tracing::warn!(
                pid,
                "shell_exec: process-group kill failed; only the direct child will die"
            );
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

// ---------------------------------------------------------------------------
// recall_history / create_luau_plugin
// ---------------------------------------------------------------------------

pub async fn exec_recall_history(
    memory: &MemoryEngine,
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
        .recall_history(bot_id, query, limit)
        .await
        .map_err(|e| format!("recall_history failed: {e}"))?;

    let pretty = serde_json::to_string_pretty(&hits).map_err(|e| e.to_string())?;
    Ok(cap_tool_output(pretty, DEFAULT_TOOL_OUTPUT_MAX_BYTES))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempWorkspace {
        root: PathBuf,
    }

    impl TempWorkspace {
        fn new(label: &str) -> Self {
            let unique = format!(
                "kumo_tools_{label}_{}_{}",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            );
            let root = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn write(&self, name: &str, contents: &str) -> PathBuf {
            let path = self.root.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, contents).unwrap();
            path
        }
    }

    impl Drop for TempWorkspace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn tool(name: &str) -> ChatToolDef {
        ChatToolDef {
            name: name.to_string(),
            description: format!("{name} description"),
            input_schema: json!({ "type": "object" }),
        }
    }

    // ---- cap_tool_output ----

    #[tokio::test]
    async fn with_tool_timeout_passes_results_and_times_out_with_advice() {
        let ok = with_tool_timeout("fs_read", Duration::from_secs(5), async {
            Ok::<_, String>(7)
        })
        .await
        .unwrap();
        assert_eq!(ok, 7);
        let err = with_tool_timeout("fs_read", Duration::from_millis(20), async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok::<_, String>(())
        })
        .await
        .unwrap_err();
        assert!(err.contains("fs_read timed out after 20 ms"), "got {err}");
        assert!(err.contains("Narrow the request"), "got {err}");
    }
    #[test]
    fn cap_tool_output_truncates_on_char_boundary_with_marker() {
        let text = "€".repeat(40); // 120 bytes, every char 3 bytes
        let capped = cap_tool_output(text.clone(), 10);
        assert!(capped.starts_with("€€€"), "got {capped:?}");
        assert!(
            !capped.contains('\u{FFFD}'),
            "must not emit replacement chars"
        );
        assert!(
            capped.contains("[truncated: kept 9 of 120 bytes."),
            "got {capped:?}"
        );
        assert!(
            capped.contains("recall_history"),
            "marker must say how to get more"
        );
        let body = capped.split("\n\n[truncated").next().unwrap();
        assert_eq!(body.len(), 9);
        assert_eq!(body, &text[..9]);
    }

    #[test]
    fn cap_tool_output_leaves_short_text_untouched() {
        let text = "hello".to_string();
        assert_eq!(cap_tool_output(text.clone(), 32), text);
        assert_eq!(cap_tool_output(String::new(), 0), "");
    }

    #[test]
    fn cap_tool_output_handles_zero_budget() {
        let capped = cap_tool_output("abc".to_string(), 0);
        assert!(capped.starts_with("[truncated: kept 0 of 3 bytes."));
    }

    // ---- fs_read ----

    fn large_file(workspace: &TempWorkspace) -> String {
        let mut body = String::new();
        for i in 1..=12_000 {
            body.push_str(&format!("row {i} -- 0123456789abcdefghijklmnop\n"));
        }
        assert!(body.len() > 300 * 1024, "fixture must exceed 300 KiB");
        workspace.write("large.txt", &body);
        body
    }

    #[tokio::test]
    async fn fs_read_start_line_beyond_large_file_is_an_explicit_error() {
        let workspace = TempWorkspace::new("fs_read_beyond");
        large_file(&workspace);
        let err = exec_fs_read(
            &workspace.root,
            &json!({ "path": "large.txt", "start_line": 999_999 }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("beyond end of file"), "got {err}");
        assert!(err.contains("12000 lines"), "got {err}");
    }

    #[tokio::test]
    async fn fs_read_range_inside_large_file_returns_requested_lines() {
        let workspace = TempWorkspace::new("fs_read_range");
        large_file(&workspace);
        let out = exec_fs_read(
            &workspace.root,
            &json!({ "path": "large.txt", "start_line": 9_001, "end_line": 9_003 }),
        )
        .await
        .unwrap();
        assert_eq!(
            out,
            "9001: row 9001 -- 0123456789abcdefghijklmnop\n9002: row 9002 -- 0123456789abcdefghijklmnop\n9003: row 9003 -- 0123456789abcdefghijklmnop"
        );
    }

    #[tokio::test]
    async fn fs_read_truncation_reports_total_lines_and_next_range() {
        let workspace = TempWorkspace::new("fs_read_trunc");
        large_file(&workspace);
        // Whole-file read that would exceed the budget switches to the numbered
        // form so the model gets line numbers, the total line count, and a range.
        let out = exec_fs_read_capped(&workspace.root, &json!({ "path": "large.txt" }), 512)
            .await
            .unwrap();
        let body_len = out.split("\n\n[truncated").next().unwrap().len();
        assert!(body_len <= 512, "body must respect the budget: {body_len}");
        assert!(out.starts_with("1: row 1"), "got {out}");
        assert!(out.contains("[truncated:"), "got {out}");
        assert!(out.contains("has 12000 lines"), "got {out}");
        assert!(out.contains("Re-run with start_line="), "got {out}");

        let ranged = exec_fs_read_capped(
            &workspace.root,
            &json!({ "path": "large.txt", "start_line": 1 }),
            512,
        )
        .await
        .unwrap();
        assert!(ranged.contains("has 12000 lines"), "got {ranged}");
        assert!(ranged.contains("Re-run with start_line="), "got {ranged}");
        assert!(
            !ranged.contains('\u{FFFD}'),
            "must not emit replacement chars"
        );

        // The tail of the range is reachable and untruncated.
        let tail = exec_fs_read(
            &workspace.root,
            &json!({ "path": "large.txt", "start_line": 11_999, "end_line": 12_000 }),
        )
        .await
        .unwrap();
        assert_eq!(
            tail,
            "11999: row 11999 -- 0123456789abcdefghijklmnop\n12000: row 12000 -- 0123456789abcdefghijklmnop"
        );
    }

    #[tokio::test]
    async fn fs_read_clips_single_oversized_line_on_char_boundary() {
        let workspace = TempWorkspace::new("fs_read_longline");
        let body = format!("short\n{}\n", "€".repeat(2000));
        workspace.write("long.txt", &body);
        let out = exec_fs_read_capped(&workspace.root, &json!({ "path": "long.txt" }), 600)
            .await
            .unwrap();
        assert!(out.contains("line 2 is 6000 bytes"), "got {out}");
        assert!(out.contains("[truncated:"), "got {out}");
        assert!(!out.contains('\u{FFFD}'), "must not emit replacement chars");
        let head: String = out.chars().take(40).collect();
        assert!(head.starts_with("1: short\n2: €"), "got {head}");
    }

    #[test]
    fn utf8_safe_prefix_len_trims_only_incomplete_trailing_sequence() {
        // "€" is 3 bytes; cutting after 1 or 2 bytes must back off to the start.
        assert_eq!(utf8_safe_prefix_len(&[0xE2]), 0);
        assert_eq!(utf8_safe_prefix_len(&[0xE2, 0x82]), 0);
        assert_eq!(utf8_safe_prefix_len(&[0xE2, 0x82, 0xAC]), 3);
        assert_eq!(utf8_safe_prefix_len(b"ab\xE2\x82"), 2);
        assert_eq!(utf8_safe_prefix_len(b"abc"), 3);
        assert_eq!(utf8_safe_prefix_len(b""), 0);
        // 4-byte sequence chopped after 3 bytes.
        assert_eq!(utf8_safe_prefix_len("a😀".as_bytes()[..4].as_ref()), 1);
        assert_eq!(utf8_safe_prefix_len("a😀".as_bytes()), 5);
    }

    #[tokio::test]
    async fn fs_read_multibyte_cut_never_emits_replacement_char() {
        let workspace = TempWorkspace::new("fs_read_mb");
        // 4000 x '€' = 12000 bytes with no newlines: forces the byte budget to
        // cut in the middle of a 3-byte character.
        let path = workspace.write("mb.txt", &"€".repeat(4000));

        let raw = read_whole_file_capped(&path, 1000, 12_000).await.unwrap();
        assert!(
            raw.contains("[truncated: kept 999 of 12000 bytes."),
            "got {raw:.80}"
        );
        assert!(!raw.contains('\u{FFFD}'), "must not emit replacement chars");
        let body = raw.split("\n\n[truncated").next().unwrap();
        assert_eq!(body.len(), 999);
        assert!(body.chars().all(|c| c == '€'));

        // The dispatch path for the same file uses the numbered form; it must
        // be just as UTF-8 safe.
        let numbered = exec_fs_read_capped(&workspace.root, &json!({ "path": "mb.txt" }), 1000)
            .await
            .unwrap();
        assert!(numbered.starts_with("1: €"), "got {numbered:.60}");
        assert!(
            !numbered.contains('\u{FFFD}'),
            "must not emit replacement chars"
        );
        assert!(
            numbered.contains("line 1 is 12000 bytes"),
            "got {numbered:.400}"
        );
    }

    #[tokio::test]
    async fn fs_read_renders_invalid_middle_bytes_instead_of_dropping_the_rest() {
        let workspace = TempWorkspace::new("fs_read_invalid");
        let path = workspace.root.join("bin.txt");
        std::fs::write(&path, b"head\xFF\xFEtail\nsecond\n").unwrap();
        let out = exec_fs_read(&workspace.root, &json!({ "path": "bin.txt" }))
            .await
            .unwrap();
        assert!(
            out.contains("second"),
            "text after invalid bytes must survive: {out:?}"
        );
        assert!(out.contains("tail"), "got {out:?}");
    }

    #[tokio::test]
    async fn fs_read_range_on_oversized_file_points_at_shell_exec() {
        let workspace = TempWorkspace::new("fs_read_huge");
        let path = workspace.root.join("huge.txt");
        // Sparse-ish 20 MiB file: past the line-scan limit.
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(20 * 1024 * 1024).unwrap();
        drop(file);
        let err = exec_fs_read(
            &workspace.root,
            &json!({ "path": "huge.txt", "start_line": 5 }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("line-scan limit"), "got {err}");
        assert!(err.contains("shell_exec"), "got {err}");
        // The unbounded form still reads the head instead of failing.
        let head = exec_fs_read_capped(&workspace.root, &json!({ "path": "huge.txt" }), 64)
            .await
            .unwrap();
        assert!(head.contains("[truncated: kept"), "got {head:?}");
    }

    #[tokio::test]
    async fn fs_read_rejects_bad_ranges() {
        let workspace = TempWorkspace::new("fs_read_bad");
        workspace.write("small.txt", "a\nb\n");
        let err = exec_fs_read(
            &workspace.root,
            &json!({ "path": "small.txt", "start_line": 3, "end_line": 1 }),
        )
        .await
        .unwrap_err();
        assert!(
            err.contains("end_line (1) must be >= start_line (3)"),
            "got {err}"
        );
        let err = exec_fs_read(
            &workspace.root,
            &json!({ "path": "small.txt", "start_line": 0 }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("must be >= 1"), "got {err}");
    }

    // ---- fs_glob / fs_grep ----

    #[test]
    fn fs_glob_finds_matching_files_and_skips_noise_dirs() {
        let workspace = TempWorkspace::new("fs_glob");
        workspace.write("src/main.rs", "fn main() {}");
        workspace.write("src/nested/deep.rs", "// deep");
        workspace.write("src/notes.txt", "hello");
        workspace.write("target/debug/junk.rs", "// build output");
        workspace.write(".git/config.rs", "// not source");

        let out = exec_fs_glob(&workspace.root, &json!({ "pattern": "**/*.rs" })).unwrap();
        assert!(out.contains("src/main.rs"), "got {out}");
        assert!(out.contains("src/nested/deep.rs"), "got {out}");
        assert!(
            !out.contains("notes.txt"),
            "non-matching file leaked: {out}"
        );
        assert!(!out.contains("target/"), "target must be skipped: {out}");
        assert!(!out.contains(".git/"), ".git must be skipped: {out}");
    }

    #[test]
    fn fs_glob_reports_no_match_and_respects_limit() {
        let workspace = TempWorkspace::new("fs_glob_limit");
        for i in 0..5 {
            workspace.write(&format!("f{i}.txt"), "x");
        }
        let none = exec_fs_glob(&workspace.root, &json!({ "pattern": "**/*.rs" })).unwrap();
        assert!(none.contains("no files match"), "got {none}");

        let limited =
            exec_fs_glob(&workspace.root, &json!({ "pattern": "*.txt", "limit": 2 })).unwrap();
        assert!(limited.contains("truncated at 2"), "got {limited}");
    }

    #[test]
    fn fs_glob_rejects_an_escaping_path() {
        let workspace = TempWorkspace::new("fs_glob_escape");
        let err =
            exec_fs_glob(&workspace.root, &json!({ "pattern": "*", "path": "../.." })).unwrap_err();
        assert!(err.contains("escapes workspace"), "got {err}");
    }

    #[test]
    fn fs_grep_returns_path_and_line_matches() {
        let workspace = TempWorkspace::new("fs_grep");
        workspace.write("src/a.rs", "fn alpha() {}\nfn beta() {}\n");
        workspace.write("src/b.txt", "alpha in text\n");
        workspace.write("target/c.rs", "// alpha build artifact");

        let out = exec_fs_grep(&workspace.root, &json!({ "pattern": "alpha" })).unwrap();
        assert!(out.contains("src/a.rs:1:"), "got {out}");
        assert!(out.contains("src/b.txt:1:"), "got {out}");
        assert!(!out.contains("target/"), "target must be skipped: {out}");
    }

    #[test]
    fn fs_grep_honours_include_ignore_case_and_limit() {
        let workspace = TempWorkspace::new("fs_grep_opts");
        workspace.write("src/a.rs", "Hello\nhello\nHELLO\n");
        workspace.write("src/a.txt", "hello\n");

        let rs_only = exec_fs_grep(
            &workspace.root,
            &json!({ "pattern": "hello", "include": "*.rs", "ignore_case": true }),
        )
        .unwrap();
        assert!(rs_only.contains("src/a.rs:1:"), "got {rs_only}");
        assert!(
            !rs_only.contains("a.txt"),
            "include filter failed: {rs_only}"
        );

        let limited = exec_fs_grep(
            &workspace.root,
            &json!({ "pattern": "hello", "ignore_case": true, "limit": 1 }),
        )
        .unwrap();
        assert!(limited.contains("truncated at 1"), "got {limited}");
    }

    #[test]
    fn fs_grep_rejects_an_invalid_pattern() {
        let workspace = TempWorkspace::new("fs_grep_bad");
        let err = exec_fs_grep(&workspace.root, &json!({ "pattern": "[unclosed" })).unwrap_err();
        assert!(err.contains("invalid pattern"), "got {err}");
    }

    #[test]
    fn fs_grep_skips_binary_files() {
        let workspace = TempWorkspace::new("fs_grep_binary");
        let path = workspace.root.join("blob.bin");
        std::fs::write(&path, [0u8, 1, 2, b'n', b'e', b'e', b'd', b'l', b'e']).unwrap();
        workspace.write("src/a.rs", "needle here");

        let out = exec_fs_grep(&workspace.root, &json!({ "pattern": "needle" })).unwrap();
        assert!(out.contains("src/a.rs:1:"), "got {out}");
        assert!(!out.contains("blob.bin"), "binary file leaked: {out}");
    }

    // ---- background jobs ----

    #[test]
    fn read_tail_returns_the_end_of_a_file_on_a_char_boundary() {
        let workspace = TempWorkspace::new("job_tail");
        let path = workspace.write("out.log", "héllo wörld à la fin");
        let (tail, total) = read_tail(&path, 8);
        assert_eq!(total as usize, path.metadata().unwrap().len() as usize);
        assert!(tail.len() <= 8, "got {tail:?}");
        assert!(
            !tail.starts_with('\u{fffd}'),
            "tail must not start mid-character: {tail:?}"
        );
    }

    #[test]
    fn read_tail_of_a_missing_file_is_empty() {
        let workspace = TempWorkspace::new("job_tail_missing");
        let (tail, total) = read_tail(&workspace.root.join("nope.log"), 64);
        assert!(tail.is_empty());
        assert_eq!(total, 0);
    }

    #[test]
    fn job_paths_live_under_the_workspace() {
        let root = Path::new("/workspace");
        let (log, sentinel) = job_paths(root, "sh-abc123");
        assert!(log.starts_with("/workspace/artifacts/jobs"));
        assert_eq!(sentinel.extension().and_then(|e| e.to_str()), Some("exit"));
        assert!(log.to_string_lossy().contains("sh-abc123"));
    }

    #[test]
    fn probe_reports_exited_from_the_sentinel_even_without_a_pid() {
        let workspace = TempWorkspace::new("job_probe");
        let log = workspace.write("job.log", "build output");
        let sentinel = workspace.write("job.exit", "0\n");

        let probe = probe_shell_job(&log, &sentinel, None, None, 1024);
        assert_eq!(probe.status, JobProbeStatus::Exited(0));
        assert!(probe.tail.contains("build output"));
        assert!(probe.output_bytes > 0);
    }

    #[test]
    fn probe_reports_a_nonzero_exit_code() {
        let workspace = TempWorkspace::new("job_probe_fail");
        let log = workspace.write("job.log", "error: nope");
        let sentinel = workspace.write("job.exit", "101");

        let probe = probe_shell_job(&log, &sentinel, None, None, 1024);
        assert_eq!(probe.status, JobProbeStatus::Exited(101));
    }

    #[test]
    fn probe_reports_lost_when_there_is_no_sentinel_and_no_live_process() {
        let workspace = TempWorkspace::new("job_probe_lost");
        let log = workspace.write("job.log", "partial");

        // A pid that cannot be running: start time will not match, or /proc has no entry.
        let probe = probe_shell_job(
            &log,
            &workspace.root.join("job.exit"),
            Some(999_999),
            Some(1),
            1024,
        );
        assert_eq!(probe.status, JobProbeStatus::Lost);
        assert!(probe.tail.contains("partial"));
    }

    #[test]
    fn probe_reports_running_for_our_own_process() {
        let workspace = TempWorkspace::new("job_probe_running");
        let log = workspace.write("job.log", "working");
        let pid = std::process::id() as i64;
        let starttime = proc_starttime(pid);

        let probe = probe_shell_job(
            &log,
            &workspace.root.join("job.exit"),
            Some(pid),
            starttime,
            1024,
        );
        assert_eq!(
            probe.status,
            JobProbeStatus::Running,
            "the test process itself is alive and its starttime matches"
        );
    }

    #[test]
    fn pid_is_live_rejects_a_mismatched_starttime() {
        let pid = std::process::id() as i64;
        assert!(pid_is_live(pid, proc_starttime(pid)));
        // A wrong starttime means the pid was recycled: not the same process.
        assert!(!pid_is_live(pid, Some(1)));
    }

    #[tokio::test]
    async fn spawn_background_records_the_exit_code_in_the_sentinel() {
        let workspace = TempWorkspace::new("job_spawn");
        let job_id = new_job_id();
        let (log, sentinel) = job_paths(&workspace.root, &job_id);

        let spawned = spawn_background_shell(
            &workspace.root,
            &json!({ "command": "echo hello-from-job; exit 3" }),
            &job_id,
            &log,
            &sentinel,
        )
        .await
        .unwrap();
        assert!(spawned.pid.is_some());

        // Wait for the sentinel: the shell writes it whatever the command does.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut observed = None;
        while Instant::now() < deadline {
            let probe = probe_shell_job(&log, &sentinel, spawned.pid.map(|p| p as i64), None, 4096);
            if let JobProbeStatus::Exited(code) = probe.status {
                observed = Some((code, probe.tail));
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let (code, tail) = observed.expect("job should have written its exit sentinel");
        assert_eq!(
            code, 3,
            "the command's own exit code must survive the wrapper"
        );
        assert!(tail.contains("hello-from-job"), "got {tail:?}");
    }

    #[tokio::test]
    async fn spawn_background_writes_output_to_the_log_file_not_a_pipe() {
        let workspace = TempWorkspace::new("job_spawn_log");
        let job_id = new_job_id();
        let (log, sentinel) = job_paths(&workspace.root, &job_id);

        spawn_background_shell(
            &workspace.root,
            &json!({ "command": "printf 'line-a\\nline-b\\n'" }),
            &job_id,
            &log,
            &sentinel,
        )
        .await
        .unwrap();

        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if sentinel.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let content = std::fs::read_to_string(&log).unwrap();
        assert!(content.contains("line-a"), "got {content:?}");
        assert!(content.contains("line-b"), "got {content:?}");
    }

    #[test]
    fn simple_pattern_handles_star_star_and_question_mark() {
        let deep = SimplePattern::new("**/*.rs").unwrap();
        assert!(deep.matches("src/main.rs"));
        assert!(deep.matches("src/a/b/c.rs"));
        assert!(!deep.matches("src/main.ts"));

        let flat = SimplePattern::new("src/*.rs").unwrap();
        assert!(flat.matches("src/main.rs"));
        assert!(
            !flat.matches("src/a/main.rs"),
            "* must not cross directories"
        );

        let single = SimplePattern::new("src/?.rs").unwrap();
        assert!(single.matches("src/a.rs"));
        assert!(!single.matches("src/ab.rs"));
    }

    // ---- fs_edit ----

    #[test]
    fn fs_edit_replaces_unique_match() {
        let workspace = TempWorkspace::new("fs_edit_unique");
        workspace.write("app.txt", "alpha\nbeta\ngamma\n");
        let out = exec_fs_edit(
            &workspace.root,
            &json!({ "path": "app.txt", "old_string": "beta", "new_string": "BETA" }),
        )
        .unwrap();
        assert!(out.contains("replaced 1 occurrence at line 2"), "got {out}");
        let contents = std::fs::read_to_string(workspace.root.join("app.txt")).unwrap();
        assert_eq!(contents, "alpha\nBETA\ngamma\n");
        assert!(!out.contains("BETA"), "summary must not echo the file");
    }

    #[test]
    fn fs_edit_zero_matches_reports_count_and_context() {
        let workspace = TempWorkspace::new("fs_edit_zero");
        workspace.write("app.txt", "alpha\nbeta\ngamma\n");
        let err = exec_fs_edit(
            &workspace.root,
            &json!({ "path": "app.txt", "old_string": "betaX", "new_string": "x" }),
        )
        .unwrap_err();
        assert!(err.contains("0 occurrences"), "got {err}");
        assert!(err.contains("Closest line is 2"), "got {err}");
        assert!(err.contains("beta"), "got {err}");
    }

    #[test]
    fn fs_edit_multiple_matches_require_replace_all() {
        let workspace = TempWorkspace::new("fs_edit_multi");
        workspace.write("app.txt", "x\nx\nx\n");
        let err = exec_fs_edit(
            &workspace.root,
            &json!({ "path": "app.txt", "old_string": "x", "new_string": "y" }),
        )
        .unwrap_err();
        assert!(err.contains("occurs 3 times"), "got {err}");
        assert!(err.contains("replace_all=true"), "got {err}");

        let out = exec_fs_edit(
            &workspace.root,
            &json!({ "path": "app.txt", "old_string": "x", "new_string": "y", "replace_all": true }),
        )
        .unwrap();
        assert!(out.contains("replaced 3 occurrences"), "got {out}");
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("app.txt")).unwrap(),
            "y\ny\ny\n"
        );
    }

    #[test]
    fn fs_edit_rejects_identical_strings_and_empty_old_string() {
        let workspace = TempWorkspace::new("fs_edit_identical");
        workspace.write("app.txt", "hello\n");
        let err = exec_fs_edit(
            &workspace.root,
            &json!({ "path": "app.txt", "old_string": "hello", "new_string": "hello" }),
        )
        .unwrap_err();
        assert!(err.contains("identical"), "got {err}");
        let err = exec_fs_edit(
            &workspace.root,
            &json!({ "path": "app.txt", "old_string": "", "new_string": "x" }),
        )
        .unwrap_err();
        assert!(err.contains("must not be empty"), "got {err}");
    }

    #[test]
    fn fs_edit_tool_def_is_exported_and_valid() {
        let def = fs_edit_tool_def();
        assert_eq!(def.name, "fs_edit");
        assert_eq!(def.input_schema["additionalProperties"], false);
        assert_eq!(
            def.input_schema["required"],
            json!(["path", "old_string", "new_string"])
        );
        // The shipped definition must accept the documented happy path.
        validate_tool_args(
            &def.input_schema,
            &json!({ "path": "a.txt", "old_string": "a", "new_string": "b" }),
        )
        .unwrap();
    }

    // ---- shell_exec ----

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_honours_byte_cap_without_deadlock() {
        let workspace = TempWorkspace::new("shell_cap");
        let start = Instant::now();
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "head -c 3000000 /dev/zero" }),
            Duration::from_secs(20),
            4096,
        )
        .await
        .unwrap();
        assert!(!out.timed_out, "command should finish: {out:?}");
        assert_eq!(out.exit_code, 0);
        assert!(out.truncated, "3 MB through a 4 KiB cap must truncate");
        assert!(
            out.stdout.starts_with("[truncated") || out.stdout.starts_with('\u{0}'),
            "{:?}",
            out.stdout
        );
        assert!(out.stdout.len() >= 4096);
        assert!(out.stdout.len() <= 4096 + 512, "len {}", out.stdout.len());
        assert!(
            out.stdout
                .contains("[truncated: stdout capped at 4096 bytes"),
            "{:?}",
            out.stdout
        );
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_timeout_kills_process_group_quickly() {
        let workspace = TempWorkspace::new("shell_timeout");
        let start = Instant::now();
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "sleep 30" }),
            Duration::from_secs(1),
            4096,
        )
        .await
        .unwrap();
        let elapsed = start.elapsed();
        assert!(out.timed_out, "must report timeout: {out:?}");
        assert_eq!(out.exit_code, -1);
        assert!(!out.truncated);
        assert!(
            elapsed < Duration::from_secs(10),
            "timeout must not wait for the child (elapsed {elapsed:?})"
        );
        assert!(out.stderr.contains("timed out"), "{:?}", out.stderr);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_keeps_partial_output_before_timeout() {
        let workspace = TempWorkspace::new("shell_partial");
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "printf 'line-before-timeout\\n'; sleep 30" }),
            Duration::from_secs(1),
            4096,
        )
        .await
        .unwrap();
        assert!(out.timed_out, "{out:?}");
        assert_eq!(
            out.stdout, "line-before-timeout\n",
            "partial output must survive"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_timeout_kills_grandchildren() {
        let workspace = TempWorkspace::new("shell_grandchild");
        // The backgrounded `sleep` is a grandchild of our spawned `sh`.
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "sleep 300 & echo $! > grandchild.pid; wait" }),
            Duration::from_secs(1),
            4096,
        )
        .await
        .unwrap();
        assert!(out.timed_out, "{out:?}");
        let pid_text = std::fs::read_to_string(workspace.root.join("grandchild.pid")).unwrap();
        let pid = pid_text.trim().to_string();
        assert!(!pid.is_empty(), "pid file must be written");
        // Give the group kill a moment to land, then confirm the pid is gone.
        let mut alive = true;
        for _ in 0..20 {
            let status = std::process::Command::new("/bin/kill")
                .args(["-0", "--", pid.as_str()])
                .stderr(std::process::Stdio::null())
                .status()
                .expect("kill -0 must run");
            alive = status.success();
            if !alive {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(
            !alive,
            "grandchild pid {pid} survived the process-group kill"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_captures_stderr_and_exit_code() {
        let workspace = TempWorkspace::new("shell_stderr");
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "echo oops >&2; exit 7" }),
            Duration::from_secs(10),
            4096,
        )
        .await
        .unwrap();
        assert_eq!(out.exit_code, 7);
        assert_eq!(out.stderr, "oops\n");
        assert!(!out.timed_out);
        assert!(!out.truncated);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_ignores_stdin() {
        let workspace = TempWorkspace::new("shell_stdin");
        // `cat` must see EOF immediately instead of hanging on our stdin.
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "cat; echo done" }),
            Duration::from_secs(5),
            4096,
        )
        .await
        .unwrap();
        assert!(!out.timed_out, "{out:?}");
        assert_eq!(out.stdout, "done\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_scrubs_secret_environment() {
        std::env::set_var("KUMO_MASTER_KEY", "top-secret-value");
        std::env::set_var("MY_SECRET_TOKEN", "another-secret");
        let workspace = TempWorkspace::new("shell_env");
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "printf '%s|%s' \"$KUMO_MASTER_KEY\" \"$MY_SECRET_TOKEN\"" }),
            Duration::from_secs(10),
            4096,
        )
        .await
        .unwrap();
        assert_eq!(out.exit_code, 0, "{out:?}");
        assert_eq!(out.stdout, "|", "secrets leaked into the child env");

        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "printenv PATH" }),
            Duration::from_secs(10),
            4096,
        )
        .await
        .unwrap();
        assert!(!out.stdout.trim().is_empty(), "PATH must survive scrubbing");
    }

    #[test]
    fn sensitive_env_names_are_classified() {
        assert!(is_sensitive_env_name("KUMO_MASTER_KEY"));
        assert!(is_sensitive_env_name("OPENAI_API_KEY"));
        assert!(is_sensitive_env_name("GITHUB_TOKEN"));
        assert!(is_sensitive_env_name("db_password"));
        assert!(!is_sensitive_env_name("PATH"));
        assert!(!is_sensitive_env_name("HOME"));
        assert!(!is_sensitive_env_name("TMPDIR"));
    }

    /// The applied deadline must be echoed back. Without it a request above the ceiling is
    /// silently clamped and the model reasons about a timeout value that never applied.
    #[test]
    fn shell_result_echoes_the_applied_deadline() {
        let output = ShellOutput {
            exit_code: 0,
            stdout: "ok".into(),
            stderr: String::new(),
            truncated: false,
            timed_out: false,
            duration_ms: 12,
        };
        let json: Value = serde_json::from_str(&shell_output_to_json(
            &output,
            Some(Duration::from_secs(600)),
        ))
        .unwrap();
        assert_eq!(json["timeout_applied_seconds"], 600);
        assert_eq!(json["next"], "Finished within its deadline.");

        // Omitted when the caller did not supply a deadline (e.g. the legacy wrapper path).
        let no_deadline: Value =
            serde_json::from_str(&shell_output_to_json(&output, None)).unwrap();
        assert!(no_deadline.get("timeout_applied_seconds").is_none());
    }

    /// A timeout must not read as a broken command — the next action differs sharply.
    #[test]
    fn timed_out_result_steers_the_next_action() {
        let output = ShellOutput {
            exit_code: -1,
            stdout: "partial".into(),
            stderr: String::new(),
            truncated: false,
            timed_out: true,
            duration_ms: 30_000,
        };
        let json: Value = serde_json::from_str(&shell_output_to_json(
            &output,
            Some(Duration::from_secs(30)),
        ))
        .unwrap();
        assert_eq!(json["success"], false);
        let next = json["next"].as_str().unwrap();
        assert!(
            next.contains("deadline"),
            "must frame the timeout as a chosen deadline, got: {next}"
        );
        assert!(
            next.contains("background"),
            "must point at the escape hatch, got: {next}"
        );
        assert!(
            next.contains("partial file") || next.contains("held lock"),
            "must warn about side effects of a kill, got: {next}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_wrapper_returns_structured_json() {
        let workspace = TempWorkspace::new("shell_json");
        let out = exec_shell_exec(&workspace.root, &json!({ "command": "echo hi" }))
            .await
            .unwrap();
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["exit_code"], 0);
        assert_eq!(parsed["stdout"], "hi\n");
        assert_eq!(parsed["truncated"], false);
        assert_eq!(parsed["timed_out"], false);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_wrapper_respects_global_output_budget() {
        let workspace = TempWorkspace::new("shell_json_budget");
        // ~1 MB of output through the backwards-compatible wrapper.
        let out = exec_shell_exec(
            &workspace.root,
            &json!({ "command": "head -c 1000000 /dev/zero | tr '\\0' 'x'" }),
        )
        .await
        .unwrap();
        assert!(
            out.len() <= DEFAULT_TOOL_OUTPUT_MAX_BYTES,
            "wrapper leaked {} bytes past the {DEFAULT_TOOL_OUTPUT_MAX_BYTES}-byte budget",
            out.len()
        );
        assert!(out.contains("[truncated:"), "must say output was lost");
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["truncated"], true);
        assert_eq!(parsed["exit_code"], 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_wrapper_json_stays_parseable_with_binary_output() {
        let workspace = TempWorkspace::new("shell_json_nul");
        // NULs expand 6x under JSON escaping, which is the worst case for the
        // "shrink then serialize" path.
        let out = exec_shell_exec(
            &workspace.root,
            &json!({ "command": "head -c 200000 /dev/zero" }),
        )
        .await
        .unwrap();
        assert!(
            out.len() <= DEFAULT_TOOL_OUTPUT_MAX_BYTES,
            "leaked {} bytes",
            out.len()
        );
        let parsed: Value = serde_json::from_str(&out).expect("result must stay valid JSON");
        assert_eq!(parsed["truncated"], true);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shell_exec_capped_survives_yes_style_unbounded_output() {
        let workspace = TempWorkspace::new("shell_yes");
        // `yes` never exits on its own; the timeout must stop it and the cap
        // must keep memory bounded even while it streams.
        let out = exec_shell_exec_capped(
            &workspace.root,
            &json!({ "command": "yes kumo" }),
            Duration::from_secs(1),
            8192,
        )
        .await
        .unwrap();
        assert!(out.timed_out, "{out:?}");
        assert!(out.truncated, "stdout must report truncation");
        assert_eq!(
            out.stdout.len(),
            8192 + stream_truncation_marker("stdout", 8192).len()
        );
    }

    // ---- validate_tool_args ----

    #[test]
    fn validate_tool_args_rejects_missing_required() {
        let schema = builtin_tool_schema("fs_read").unwrap();
        let err =
            validate_tool_args_for("fs_read", &schema, &json!({ "start_line": 2 })).unwrap_err();
        assert!(err.contains("missing required field 'path'"), "got {err}");
        assert!(
            err.starts_with("invalid arguments for fs_read:"),
            "got {err}"
        );
    }

    #[test]
    fn validate_tool_args_rejects_wrong_type() {
        let schema = builtin_tool_schema("fs_read").unwrap();
        let err = validate_tool_args_for("fs_read", &schema, &json!({ "path": 5 })).unwrap_err();
        assert!(
            err.contains("'path' must be of type string (got 5)"),
            "got {err}"
        );
    }

    #[test]
    fn validate_tool_args_rejects_enum_violation() {
        let schema = builtin_tool_schema("create_luau_plugin").unwrap();
        let err = validate_tool_args_for(
            "create_luau_plugin",
            &schema,
            &json!({ "plugin_id": "p", "script": "return 1", "kv": "sometimes" }),
        )
        .unwrap_err();
        assert!(err.contains("'kv' must be one of"), "got {err}");
        assert!(err.contains("sometimes"), "got {err}");
    }

    #[test]
    fn validate_tool_args_rejects_minimum_and_maximum_violations() {
        let schema = builtin_tool_schema("fs_read").unwrap();
        let err = validate_tool_args_for(
            "fs_read",
            &schema,
            &json!({ "path": "a.txt", "start_line": 0 }),
        )
        .unwrap_err();
        assert!(
            err.contains("'start_line' must be >= 1 (got 0)"),
            "got {err}"
        );

        let schema = builtin_tool_schema("recall_history").unwrap();
        let err = validate_tool_args_for(
            "recall_history",
            &schema,
            &json!({ "query": "q", "limit": 99 }),
        )
        .unwrap_err();
        assert!(err.contains("'limit' must be <= 50 (got 99)"), "got {err}");
    }

    #[test]
    fn validate_tool_args_rejects_unknown_keys_when_closed() {
        let schema = json!({
            "type": "object",
            "properties": { "a": { "type": "string" } },
            "additionalProperties": false
        });
        let err = validate_tool_args(&schema, &json!({ "a": "x", "b": 1 })).unwrap_err();
        assert!(err.contains("unexpected field 'b'"), "got {err}");
    }

    #[test]
    fn validate_tool_args_accepts_valid_payload_and_ignores_unknown_keywords() {
        let schema = builtin_tool_schema("fs_read").unwrap();
        validate_tool_args(
            &schema,
            &json!({ "path": "a.txt", "start_line": 2, "end_line": 4 }),
        )
        .unwrap();

        let schema = json!({
            "$comment": "unknown keywords must be ignored",
            "type": "object",
            "x-internal": { "whatever": true },
            "properties": {
                "name": { "type": "string", "title": "ignored", "format": "hostname" }
            },
            "required": ["name"]
        });
        validate_tool_args(&schema, &json!({ "name": "kumo" })).unwrap();
    }

    #[test]
    fn builtin_defs_and_schemas_are_self_consistent() {
        let defs = builtin_tool_defs();
        let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "fs_read",
                "fs_write",
                "shell_exec",
                "shell_job",
                "recall_history",
                "create_luau_plugin",
                "fs_glob",
                "fs_grep",
                "switch_model"
            ],
            "builtin list changed; update the dispatcher alongside it"
        );
        for def in &defs {
            assert!(is_valid_tool_name(&def.name), "bad name {}", def.name);
            // Every builtin schema must be retrievable by name and identical.
            let by_name = builtin_tool_schema(&def.name).expect("schema lookup by name");
            assert_eq!(
                by_name, def.input_schema,
                "schema mismatch for {}",
                def.name
            );
            assert_eq!(def.input_schema["type"], "object", "{}", def.name);

            // An empty payload must be rejected whenever the schema requires fields.
            if let Some(required) = def.input_schema["required"].as_array() {
                if !required.is_empty() {
                    let err = validate_tool_args_for(&def.name, &def.input_schema, &json!({}))
                        .unwrap_err();
                    assert!(
                        err.contains("missing required field"),
                        "{}: {err}",
                        def.name
                    );
                }
            }
        }

        // `fs_edit` ships as an opt-in definition so a host that has not wired the
        // dispatcher arm can omit it.
        assert!(
            !names.contains(&"fs_edit"),
            "fs_edit is opt-in via fs_edit_tool_def()"
        );
        let fs_edit_schema = builtin_tool_schema("fs_edit").expect("fs_edit schema must resolve");
        assert_eq!(fs_edit_schema, fs_edit_tool_def().input_schema);

        let with_edit: Vec<String> = builtin_tool_defs_including_fs_edit()
            .into_iter()
            .map(|def| def.name)
            .collect();
        assert!(with_edit.contains(&"fs_edit".to_string()), "{with_edit:?}");
        assert_eq!(with_edit.len(), names.len() + 1);

        assert!(builtin_tool_schema("nope").is_none());
    }

    #[test]
    fn validate_tool_args_treats_null_optional_fields_as_absent() {
        let schema = builtin_tool_schema("fs_read").unwrap();
        validate_tool_args(&schema, &json!({ "path": "a.txt", "start_line": null })).unwrap();
        // A required field must still be present; null is not a substitute.
        let err = validate_tool_args(&schema, &json!({ "path": null })).unwrap_err();
        assert!(err.contains("'path' must be of type string"), "got {err}");
    }

    #[test]
    fn validate_tool_args_accepts_representative_valid_payloads() {
        let cases = [
            ("fs_read", json!({ "path": "a.txt", "start_line": 1 })),
            ("fs_write", json!({ "path": "a.txt", "content": "x" })),
            (
                "fs_edit",
                json!({ "path": "a.txt", "old_string": "a", "new_string": "b", "replace_all": false }),
            ),
            ("shell_exec", json!({ "command": "ls" })),
            ("recall_history", json!({ "query": "q", "limit": 5 })),
            (
                "create_luau_plugin",
                json!({
                    "plugin_id": "p",
                    "script": "return 1",
                    "hooks": ["on_message"],
                    "kv": "read",
                    "ui": true
                }),
            ),
        ];
        for (name, payload) in cases {
            let schema = builtin_tool_schema(name).unwrap();
            validate_tool_args_for(name, &schema, &payload)
                .unwrap_or_else(|e| panic!("{name} rejected a valid payload: {e}"));
        }

        // Nested array item types are enforced too.
        let schema = builtin_tool_schema("create_luau_plugin").unwrap();
        let err = validate_tool_args_for(
            "create_luau_plugin",
            &schema,
            &json!({ "plugin_id": "p", "script": "s", "hooks": ["ok", 3] }),
        )
        .unwrap_err();
        assert!(
            err.contains("'hooks[1]' must be of type string"),
            "got {err}"
        );
    }

    // ---- ToolRegistry ----

    #[test]
    fn tool_registry_builtin_beats_plugin() {
        let mut registry = ToolRegistry::new();
        registry
            .insert(tool("fs_read"), ToolSource::Builtin)
            .unwrap();
        registry
            .insert(
                ChatToolDef {
                    name: "fs_read".into(),
                    description: "plugin impostor".into(),
                    input_schema: json!({}),
                },
                ToolSource::Plugin("impostor".into()),
            )
            .unwrap();
        let defs = registry.into_sorted_vec();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].description, "fs_read description");
    }

    #[test]
    fn tool_registry_two_plugins_colliding_returns_error() {
        let mut registry = ToolRegistry::new();
        registry
            .insert(tool("deploy"), ToolSource::Plugin("alpha".into()))
            .unwrap();
        let err = registry
            .insert(tool("deploy"), ToolSource::Plugin("beta".into()))
            .unwrap_err();
        assert!(
            err.contains("tool name collision for 'deploy'"),
            "got {err}"
        );
        assert!(err.contains("plugin 'alpha'"), "got {err}");
        assert!(err.contains("plugin 'beta'"), "got {err}");
        assert_eq!(registry.len(), 1);
        assert_eq!(
            registry.get("deploy").unwrap().description,
            "deploy description"
        );
    }

    #[test]
    fn tool_registry_sorted_and_stable_across_builds() {
        let build = || {
            let mut registry = ToolRegistry::new();
            registry
                .insert(tool("zeta"), ToolSource::Mcp("srv".into()))
                .unwrap();
            registry.insert(tool("alpha"), ToolSource::Builtin).unwrap();
            registry
                .insert(tool("mike"), ToolSource::Management)
                .unwrap();
            registry
                .into_sorted_vec()
                .into_iter()
                .map(|def| def.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(build(), vec!["alpha", "mike", "zeta"]);
        assert_eq!(build(), build());
    }

    #[test]
    fn tool_registry_precedence_chain_and_shadowing() {
        let mut registry = ToolRegistry::new();
        registry
            .insert(tool("t"), ToolSource::Mcp("srv".into()))
            .unwrap();
        assert_eq!(registry.get("t").unwrap().description, "t description");
        registry
            .insert(
                ChatToolDef {
                    name: "t".into(),
                    description: "plugin".into(),
                    input_schema: json!({}),
                },
                ToolSource::Plugin("p".into()),
            )
            .unwrap();
        assert_eq!(registry.get("t").unwrap().description, "plugin");
        registry
            .insert(
                ChatToolDef {
                    name: "t".into(),
                    description: "management".into(),
                    input_schema: json!({}),
                },
                ToolSource::Management,
            )
            .unwrap();
        assert_eq!(registry.get("t").unwrap().description, "management");
        registry
            .insert(
                ChatToolDef {
                    name: "t".into(),
                    description: "builtin".into(),
                    input_schema: json!({}),
                },
                ToolSource::Builtin,
            )
            .unwrap();
        // A late, lower-precedence claim must not displace the builtin.
        registry
            .insert(tool("t"), ToolSource::Mcp("other".into()))
            .unwrap();
        let defs = registry.into_sorted_vec();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].description, "builtin");
    }

    #[test]
    fn tool_registry_same_source_duplicate_keeps_first_without_error() {
        let mut registry = ToolRegistry::new();
        registry
            .insert(
                ChatToolDef {
                    name: "dup".into(),
                    description: "first".into(),
                    input_schema: json!({}),
                },
                ToolSource::Plugin("one".into()),
            )
            .unwrap();
        // Not two *different* sources, so this is a warning, not a hard error.
        registry
            .insert(
                ChatToolDef {
                    name: "dup".into(),
                    description: "second".into(),
                    input_schema: json!({}),
                },
                ToolSource::Plugin("one".into()),
            )
            .unwrap();
        assert_eq!(registry.len(), 1);
        assert_eq!(registry.get("dup").unwrap().description, "first");
        // Identical re-registration is a no-op.
        let same = registry.get("dup").unwrap().clone();
        registry
            .insert(same, ToolSource::Plugin("one".into()))
            .unwrap();
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn tool_registry_rejects_invalid_names() {
        let mut registry = ToolRegistry::new();
        assert!(registry
            .insert(tool("bad name"), ToolSource::Builtin)
            .is_err());
        assert!(registry.insert(tool("bad!"), ToolSource::Builtin).is_err());
        assert!(registry.insert(tool(""), ToolSource::Builtin).is_err());
        let long = "a".repeat(65);
        assert!(registry.insert(tool(&long), ToolSource::Builtin).is_err());
        assert!(registry
            .insert(tool(&"a".repeat(64)), ToolSource::Builtin)
            .is_ok());
        assert!(is_valid_tool_name("fs_read-2"));
        assert!(!is_valid_tool_name("fs.read"));
    }
}
