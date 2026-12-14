use serde_json::{json, Value};

use kumo_provider::ChatToolDef;

/// Returns the static definitions for KumoBot's built-in core tools.
///
/// `fs_edit` is deliberately not included here: it is only usable once the
/// dispatcher routes `"fs_edit"` to [`super::exec_fs_edit`], so it ships opt-in via
/// [`builtin_tool_defs_including_fs_edit`] / [`fs_edit_tool_def`]. Advertising a
/// tool the dispatcher rejects would cost the model a wasted turn.
pub fn builtin_tool_defs() -> Vec<ChatToolDef> {
    builtin_tool_defs_internal(false)
}

/// [`builtin_tool_defs`] plus `fs_edit`. Use this from the dispatcher *after*
/// `"fs_edit"` is routed to [`super::exec_fs_edit`] behind the `FsWrite` approval.
pub fn builtin_tool_defs_including_fs_edit() -> Vec<ChatToolDef> {
    builtin_tool_defs_internal(true)
}

fn builtin_tool_defs_internal(include_fs_edit: bool) -> Vec<ChatToolDef> {
    let mut defs = vec![
        ChatToolDef {
            name: "fs_read".to_string(),
            description: "Read a UTF-8 text file inside the workspace directory, optionally by line range. The output starts (raw form) or ends (numbered form) with a `[path#hash]` anchor computed from the same pass that produced the text; pass that hash to `fs_edit` as `expect_hash` so an edit fails instead of landing on a revision you never read. Anchors read `hash-unavailable` when the read could not cover the whole file."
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
                    "content": { "type": "string", "description": "Full UTF-8 file contents" },
                    "allow_test_weakening": { "type": "boolean", "description": "Opt out of the test-weakening gate for this write: a test file may then lose assertions or gain #[ignore]/stub macros, and production code may gain todo!/unimplemented! stubs. Default false; the flag is visible in the approval prompt." },
                    "allow_protected_write": { "type": "boolean", "description": "Permit writing inside the operator-managed '.kumo' directory, which is read-only for the agent because commands recorded there later run as shell commands. Default false; requires an operator approval." }
                },
                "required": ["path", "content"],
                // Closed shape: extra keys (a forged `tool_name`/`command`)
                // must be rejected before the approval gate sees the call.
                "additionalProperties": false
            }),
        },
        ChatToolDef {
            name: "shell_exec".to_string(),
            description: "Run a shell command in its own process group (requires Approval Gate confirmation). Blocks until it exits or until `timeout_seconds` elapses. On the deadline, `on_timeout` decides what happens: \"cancel\" kills the whole process group and returns the output so far; \"background\" leaves it running and returns a job id. Prefer a short timeout plus on_timeout=\"background\" for long work: a backgrounded job does not hold the turn open. Credential paths (e.g. ~/.ssh, ~/.aws, ~/.netrc) and cloud metadata endpoints are refused before anything runs, and that refusal is not approvable: rewrite the command so such a path does not appear."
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
                "required": ["command"],
                // Closed shape: a payload key that is not part of the shell
                // call (e.g. a forged `tool_name`) is rejected up front.
                "additionalProperties": false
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
        description: "Switch the model (and optionally the provider rail) used for the rest of this turn. Takes effect on the next model call; the system prompt is unchanged. `provider` is a rail id or provider kind name: token_harbor, acp_opencode, acp_antigravity, copilot_sdk, codex_appserver, open_ai_compat, anthropic, openrouter, kilocode, xai_grok_api, cline_api, commandcode_api, acp_commandcode, cline, acp_claude_code, acp_kilocode, acp_grok, cursor_acp (omit to stay on the current rail and only change `model`). `base_url` is ignored: the catalog default base URL for the target rail is always used. Changing the rail requires user approval; changing only the model on the same rail does not. At most 2 switches per turn.".to_string(),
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

/// Tool definition for `fs_edit`, exposed separately so the dispatcher can
/// register/approve it without going through `builtin_tool_defs`.
pub fn fs_edit_tool_def() -> ChatToolDef {
    ChatToolDef {
        name: "fs_edit".to_string(),
        description:
            "Replace an exact snippet inside an existing UTF-8 file without rewriting the whole file (requires Approval Gate confirmation). Fails when `old_string` is not unique unless `replace_all` is true. Edits that weaken code are refused: new #[ignore]/cfg_attr(ignore), deleted assertions (including tautologies that replace them), a removed #[should_panic], and new todo!/unimplemented! stubs — in test files and in production sources. Writes inside the operator-managed '.kumo' directory are read-only for the agent."
                .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Relative path within workspace" },
                "old_string": { "type": "string", "description": "Exact text to replace; must occur exactly once unless replace_all is true" },
                "new_string": { "type": "string", "description": "Replacement text; must differ from old_string" },
                "replace_all": { "type": "boolean", "description": "Replace every occurrence instead of requiring a unique match (default false)" },
                "expect_hash": { "type": "string", "description": "Content hash from an fs_read anchor ([path#hash]), computed over the bytes that read returned. When set, the edit is refused if the file changed since that read: `stale anchor: expected #..., current #... — re-read the file`" },
                "allow_test_weakening": { "type": "boolean", "description": "Opt out of the test-weakening gate for this edit (default false). The flag is visible in the approval prompt." },
                "allow_protected_write": { "type": "boolean", "description": "Permit editing inside the operator-managed '.kumo' directory. Default false; requires an operator approval." }
            },
            "required": ["path", "old_string", "new_string"],
            "additionalProperties": false
        }),
    }
}
