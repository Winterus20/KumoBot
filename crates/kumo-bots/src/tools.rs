use kumo_provider::ChatToolDef;
use serde_json::json;

/// Management tool schemas injected ONLY when the active bot has `BotRole::Primary`.
pub fn primary_management_tool_defs() -> Vec<ChatToolDef> {
    vec![
        ChatToolDef {
            name: "bot_list".to_string(),
            description: "List all configured bots, their roles (primary/worker), models, and primary status."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ChatToolDef {
            name: "bot_delegate".to_string(),
            description: "Delegate a focused sub-task to another bot by bot_id or name and return its result. With role=\"qa\" the target bot instead runs a fixed, read-only verification pass: it may use read tools and shell_exec only (a write, edit, plugin or MCP call voids the verdict), runs the declared verification command through the normal Approval Gate, and returns a structured verdict {\"verdict\":\"pass|fail\",\"command\":…,\"exit_code\":…,\"reason\":…,\"evidence\":…}. A pass is only accepted when that sub-turn actually observed the command exit 0; a fail verdict comes back as repair guidance — re-run that same command after fixing it, the work is not done until it passes. A QA pass costs one extra full model turn and stays inside the same iteration/timeout budget as any other delegation."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "target_bot": {
                        "type": "string",
                        "description": "Target bot ID or name"
                    },
                    "prompt": {
                        "type": "string",
                        "description": "Task instructions for the target bot; for role=\"qa\", the declaration of what changed and what must be verified"
                    },
                    "role": {
                        "type": "string",
                        "enum": ["qa"],
                        "description": "Optional delegate role. \"qa\" runs a verification pass instead of a normal sub-task and answers with a structured verdict; omit for a plain delegation"
                    },
                    "changed_files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Only for role=\"qa\": files the caller claims to have changed"
                    },
                    "verify_command": {
                        "type": "string",
                        "description": "Only for role=\"qa\" (required there): the verification command that must pass; the QA pass runs exactly this command and its observed exit code decides the verdict"
                    }
                },
                "required": ["target_bot", "prompt"]
            }),
        },
        ChatToolDef {
            name: "bot_stop".to_string(),
            description: "Stop/cancel an active running turn for a bot ID."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot_id": {
                        "type": "string",
                        "description": "Active bot ID whose turn to cancel"
                    }
                },
                "required": ["bot_id"]
            }),
        },
        ChatToolDef {
            name: "bot_set_primary".to_string(),
            description: "Transfer Primary Bot role (1-click handoff) to another bot profile."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "bot_id": {
                        "type": "string",
                        "description": "Target bot ID or name to promote to Primary"
                    }
                },
                "required": ["bot_id"]
            }),
        },
    ]
}
