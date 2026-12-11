use serde_json::Value;

use kumo_memory::MemoryEngine;

use super::core::{cap_tool_output, DEFAULT_TOOL_OUTPUT_MAX_BYTES};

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
