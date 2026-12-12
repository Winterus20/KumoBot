use serde_json::Value;

use crate::{AvailableCommand, ExternalAgentEvent, OutputStream, PlanEntry};

pub(super) fn parse_session_update_events(params: &Value) -> Vec<ExternalAgentEvent> {
    let mut out = Vec::new();
    let update = params.get("update").unwrap_or(params);
    let kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    // Provider retry signals ride in _meta on any update kind (OpenCode sends
    // them as session_info_update); surface them before kind dispatch so no
    // variant carrying the marker is missed. A null marker clears the retry
    // status and intentionally emits nothing (there is no buffered state here).
    if let Some(event) = retry_event_from_meta(update) {
        out.push(event);
    }

    match kind {
        "user_message_chunk" => {
            if let Some(text) = extract_text_from_update(update) {
                if !text.is_empty() {
                    out.push(ExternalAgentEvent::UserMessage { text });
                }
            }
        }
        "agent_message_chunk" => {
            if let Some(text) = extract_text_from_update(update) {
                if !text.is_empty() {
                    out.push(ExternalAgentEvent::OutputChunk {
                        stream: OutputStream::Stdout,
                        text,
                    });
                }
            }
        }
        "agent_thought_chunk" => {
            if let Some(text) = extract_text_from_update(update) {
                let summary = text.trim();
                if !summary.is_empty() {
                    // No child-session prefix here: downstream thought
                    // coalescing keys on the exact name "thought".
                    out.push(ExternalAgentEvent::ToolActivity {
                        name: "thought".to_string(),
                        summary: truncate_summary(summary, 240),
                    });
                }
            }
        }
        "tool_call" | "tool_call_update" => {
            // ACP name is the programmatic tool name; kind is only a coarse
            // presentation category, so prefer name and fall back to kind,
            // then the opaque call id.
            let mut name = update
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| update.get("kind").and_then(|v| v.as_str()))
                .or_else(|| update.get("toolCallId").and_then(|v| v.as_str()))
                .unwrap_or("tool")
                .to_string();
            if let Some(prefix) = child_session_prefix(update) {
                name = format!("{prefix}:{name}");
            }
            let title = update
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(&name);
            let status = update.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let base = if status.is_empty() {
                title.to_string()
            } else {
                format!("{title} [{status}]")
            };
            let extras = tool_call_extras(update);
            let summary = if extras.is_empty() {
                base
            } else {
                format!("{base}: {}", extras.join("; "))
            };
            out.push(ExternalAgentEvent::ToolActivity {
                name,
                summary: truncate_summary(&summary, 240),
            });
        }
        "plan" => {
            out.push(ExternalAgentEvent::Plan {
                entries: extract_plan_entries(update.get("entries")),
            });
        }
        "plan_update" => {
            // Identified plans replace one checklist wholesale. Item plans carry
            // entries; markdown plans carry content and are represented as a
            // single pending entry holding the complete markdown document.
            let plan = update.get("plan").unwrap_or(update);
            let entries = if plan.get("entries").is_some() {
                extract_plan_entries(plan.get("entries"))
            } else if let Some(content) = plan.get("content") {
                let text = content_blocks_text(content);
                if text.trim().is_empty() {
                    Vec::new()
                } else {
                    vec![PlanEntry {
                        content: text,
                        status: "pending".to_string(),
                        priority: None,
                    }]
                }
            } else {
                Vec::new()
            };
            out.push(ExternalAgentEvent::Plan { entries });
        }
        "plan_removed" => {
            // Removal is an empty replacement checklist: downstream replaces
            // the plan wholesale, so empty entries are the removal signal.
            out.push(ExternalAgentEvent::Plan {
                entries: Vec::new(),
            });
        }
        "compaction_update" => {
            let summary_text = update
                .get("summary")
                .map(content_blocks_text)
                .unwrap_or_default();
            let summary = (!summary_text.trim().is_empty())
                .then(|| summary_text.trim().to_string())
                .or_else(|| {
                    update
                        .get("error")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                });
            out.push(ExternalAgentEvent::Compaction { summary });
        }
        "compaction_summary_chunk" => {
            let text = update
                .get("content")
                .map(content_blocks_text)
                .unwrap_or_default();
            if !text.is_empty() {
                out.push(ExternalAgentEvent::Compaction {
                    summary: Some(text),
                });
            }
        }
        "notice" => {
            // ACP notice carries severity + title + optional description; the
            // event variant keeps only the combined message (severity is a
            // presentation hint and is dropped here).
            let title = update.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let description = update
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let message = match (title.trim(), description.trim()) {
                (t, d) if !t.is_empty() && !d.is_empty() => format!("{t}: {d}"),
                (t, "") if !t.is_empty() => t.to_string(),
                ("", d) if !d.is_empty() => d.to_string(),
                _ => update
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string(),
            };
            if !message.is_empty() {
                out.push(ExternalAgentEvent::Notice { message });
            }
        }
        "available_commands_update" => {
            if let Some(commands) = update.get("availableCommands").and_then(|v| v.as_array()) {
                out.push(ExternalAgentEvent::AvailableCommands {
                    commands: commands
                        .iter()
                        .map(|c| AvailableCommand {
                            name: c
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            description: c
                                .get("description")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                        })
                        .collect(),
                });
            }
        }
        "current_mode_update" => {
            if let Some(mode_id) = update
                .get("currentModeId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.push(ExternalAgentEvent::ModeChanged {
                    mode_id: mode_id.to_string(),
                });
            }
        }
        "config_option_update" => {
            // ACP sends the complete option list, not a diff. This parser is
            // stateless and cannot tell which option changed, so it emits one
            // ConfigChanged per option carrying its current value.
            if let Some(options) = update.get("configOptions").and_then(|v| v.as_array()) {
                for option in options {
                    let Some(config_id) = option
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let value = option
                        .get("currentValue")
                        .or_else(|| option.get("value"))
                        .map(config_value_string)
                        .unwrap_or_default();
                    out.push(ExternalAgentEvent::ConfigChanged {
                        config_id: config_id.to_string(),
                        value,
                    });
                }
            }
        }
        "session_info_update" => {
            // OpenCode compaction marker: clients without session.compaction
            // support receive progress as this _meta marker instead of
            // compaction_update. It carries status (+ error) but no summary.
            if let Some(event) = compaction_marker_event(update) {
                out.push(event);
            }
            // Patch semantics: only emit when the title key is present.
            // A string sets the title, explicit null clears it.
            match update.get("title") {
                Some(Value::String(text)) => {
                    out.push(ExternalAgentEvent::SessionInfo {
                        title: Some(text.clone()),
                    });
                }
                Some(Value::Null) => {
                    out.push(ExternalAgentEvent::SessionInfo { title: None });
                }
                _ => {}
            }
        }
        "usage_update" => {
            // ACP v1 usage_update: used/size are required uint64 context counters;
            // cost is optional and carries its own currency, which may be credits
            // rather than an ISO 4217 code. We forward both verbatim and let the meter
            // decide that a non-USD cost must not be rendered as dollars.
            let used_context = update
                .get("used")
                .or_else(|| update.get("usedTokens"))
                .and_then(json_u64);
            let context_size = update
                .get("size")
                .or_else(|| update.get("sizeTokens"))
                .and_then(json_u64);
            let cost_block = update.get("cost");
            let cost = cost_block
                .and_then(|c| c.get("amount").or(Some(c)))
                .and_then(json_f64);
            let currency = cost_block
                .and_then(|c| c.get("currency"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            if used_context.is_some()
                || context_size.is_some()
                || cost.is_some()
                || currency.is_some()
            {
                out.push(ExternalAgentEvent::Usage {
                    normalized: None,
                    used_context,
                    context_size,
                    cost,
                    currency,
                    remaining_pct: None,
                    reset_at: None,
                    unlimited: None,
                    source: "acp".to_string(),
                });
            }
        }
        _ => {}
    }

    out
}

/// Reads a JSON number (or numeric string) as u64.
fn json_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f as u64)
    })
}

/// Reads a JSON number (or numeric string) as f64.
fn json_f64(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| {
        v.as_str()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|f| f.is_finite())
    })
}

fn extract_text_from_update(update: &Value) -> Option<String> {
    if let Some(content) = update.get("content") {
        if let Some(s) = content.as_str() {
            return Some(s.to_string());
        }
        if let Some(s) = content.get("text").and_then(|v| v.as_str()) {
            return Some(s.to_string());
        }
        if let Some(arr) = content.as_array() {
            let mut joined = String::new();
            for item in arr {
                if let Some(s) = item.get("text").and_then(|v| v.as_str()) {
                    joined.push_str(s);
                }
            }
            if !joined.is_empty() {
                return Some(joined);
            }
        }
    }
    update
        .get("delta")
        .or_else(|| update.get("text"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// Extracts display text from a content block, an array of blocks, or a plain
/// string. Handles ACP wrappers such as type "content" with a nested block.
fn content_blocks_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(content_block_text).collect(),
        _ => content_block_text(value),
    }
}

fn content_block_text(item: &Value) -> String {
    if let Some(s) = item.as_str() {
        return s.to_string();
    }
    if let Some(s) = item.get("text").and_then(|v| v.as_str()) {
        return s.to_string();
    }
    if let Some(inner) = item.get("content") {
        return content_blocks_text(inner);
    }
    String::new()
}

fn extract_plan_entries(value: Option<&Value>) -> Vec<PlanEntry> {
    let Some(entries) = value.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    entries
        .iter()
        .map(|entry| PlanEntry {
            content: entry
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            status: entry
                .get("status")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("pending")
                .to_string(),
            priority: entry
                .get("priority")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        })
        .collect()
}

/// Short per-item extras appended to a tool-call summary: diff paths, terminal
/// ids, linked sessions, text content, and file locations. The caller applies
/// the existing 240-char summary truncation, so extras never grow unbounded.
fn tool_call_extras(update: &Value) -> Vec<String> {
    let mut extras = Vec::new();
    if let Some(content) = update.get("content").and_then(|v| v.as_array()) {
        for item in content {
            match item.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                "diff" => {
                    let path = item.get("path").and_then(|v| v.as_str()).unwrap_or("?");
                    extras.push(format!("diff:{path}"));
                }
                "terminal" => {
                    let terminal_id = item
                        .get("terminalId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("?");
                    extras.push(format!("terminal:{terminal_id}"));
                }
                "session" => {
                    let session_id = item
                        .get("sessionId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("?");
                    extras.push(format!("session:{session_id}"));
                }
                _ => {
                    let text = content_block_text(item);
                    let text = text.trim();
                    if !text.is_empty() {
                        extras.push(text.to_string());
                    }
                }
            }
        }
    }
    if let Some(locations) = update.get("locations").and_then(|v| v.as_array()) {
        for location in locations {
            let Some(path) = location.get("path").and_then(|v| v.as_str()) else {
                continue;
            };
            match location.get("line").and_then(json_u64) {
                Some(line) => extras.push(format!("{path}:{line}")),
                None => extras.push(path.to_string()),
            }
        }
    }
    extras
}

/// Prefix for tool activity originating from a child (subagent) session.
/// OpenCode marks those updates with _meta opencode/child-session carrying
/// the child id and optional title. Standard ACP announces subagents with
/// subagent_update instead, which this parser does not rewrite.
fn child_session_prefix(update: &Value) -> Option<String> {
    let meta = update.get("_meta")?.get("opencode/child-session")?;
    if meta.is_null() {
        return None;
    }
    let label = meta
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            meta.get("id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    Some(match label {
        Some(label) => format!("subagent:{label}"),
        None => "subagent".to_string(),
    })
}

/// OpenCode retry status: _meta opencode/retry on a session update.
/// The marker disappears (sent as null) when the retry starts; that clear
/// signal emits no event.
fn retry_event_from_meta(update: &Value) -> Option<ExternalAgentEvent> {
    let retry = update.get("_meta")?.get("opencode/retry")?;
    if retry.is_null() {
        return None;
    }
    let attempt = retry.get("attempt").and_then(json_u64);
    let error = retry.get("error");
    let error_message = error
        .and_then(|e| e.get("message"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let error_status = error.and_then(|e| e.get("status")).and_then(json_u64);
    let next_retry_at = retry
        .get("nextRetryAt")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut message = String::new();
    if let Some(attempt) = attempt {
        message.push_str(&format!("attempt {attempt}"));
    }
    if let Some(error_message) = error_message {
        if !message.is_empty() {
            message.push_str(": ");
        }
        message.push_str(error_message);
    }
    if let Some(status) = error_status {
        message.push_str(&format!(" (status {status})"));
    }
    if let Some(next_retry_at) = next_retry_at {
        message.push_str(&format!("; next attempt at {next_retry_at}"));
    }
    if message.is_empty() {
        message.push_str("provider retry scheduled");
    }
    Some(ExternalAgentEvent::Retry { message })
}

/// OpenCode compaction marker: _meta opencode/compaction on a
/// session_info_update. Unlike compaction_update it has no summary text,
/// so terminal states get a synthesized one-liner and started stays bare.
fn compaction_marker_event(update: &Value) -> Option<ExternalAgentEvent> {
    let marker = update.get("_meta")?.get("opencode/compaction")?;
    if marker.is_null() {
        return None;
    }
    let status = marker.get("status").and_then(|v| v.as_str()).unwrap_or("");
    let summary = match status {
        "completed" => Some("compaction completed".to_string()),
        "failed" => {
            let detail = marker
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown error");
            Some(format!("compaction failed: {detail}"))
        }
        _ => None,
    };
    Some(ExternalAgentEvent::Compaction { summary })
}

fn config_value_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn truncate_summary(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push_str("...");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(params: Value) -> Vec<ExternalAgentEvent> {
        parse_session_update_events(&params)
    }

    #[test]
    fn user_message_chunk_maps_to_user_message_event() {
        let events = parse(json!({
            "sessionId": "sess_1",
            "update": {
                "sessionUpdate": "user_message_chunk",
                "content": { "type": "text", "text": "Please review this" }
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::UserMessage {
                text: "Please review this".into()
            }]
        );
    }

    #[test]
    fn plan_variants_map_to_plan_events() {
        let events = parse(json!({
            "update": {
                "sessionUpdate": "plan",
                "entries": [
                    { "content": "Analyze codebase", "priority": "high", "status": "in_progress" },
                    { "content": "Add tests", "status": "pending" }
                ]
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Plan {
                entries: vec![
                    PlanEntry {
                        content: "Analyze codebase".into(),
                        status: "in_progress".into(),
                        priority: Some("high".into()),
                    },
                    PlanEntry {
                        content: "Add tests".into(),
                        status: "pending".into(),
                        priority: None,
                    },
                ]
            }]
        );

        // Markdown plan_update becomes a single pending entry with the document.
        let events = parse(json!({
            "update": {
                "sessionUpdate": "plan_update",
                "plan": {
                    "type": "markdown",
                    "planId": "implementation-plan",
                    "content": "## Steps\n- [ ] Refactor module"
                }
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Plan {
                entries: vec![PlanEntry {
                    content: "## Steps\n- [ ] Refactor module".into(),
                    status: "pending".into(),
                    priority: None,
                }]
            }]
        );

        // Removal is an empty replacement checklist.
        let events = parse(json!({
            "update": { "sessionUpdate": "plan_removed", "planId": "plan-1" }
        }));
        assert_eq!(events, vec![ExternalAgentEvent::Plan { entries: vec![] }]);
    }

    #[test]
    fn compaction_variants_map_to_compaction_events() {
        let events = parse(json!({
            "update": {
                "sessionUpdate": "compaction_update",
                "compactionId": "cmp_001",
                "status": "completed",
                "summary": [
                    { "type": "text", "text": "## Retained context\n\n" },
                    { "type": "text", "text": "The user is updating the schema." }
                ]
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Compaction {
                summary: Some("## Retained context\n\nThe user is updating the schema.".into())
            }]
        );

        let events = parse(json!({
            "update": {
                "sessionUpdate": "compaction_summary_chunk",
                "compactionId": "cmp_001",
                "content": { "type": "text", "text": "partial summary" }
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Compaction {
                summary: Some("partial summary".into())
            }]
        );

        // Bare lifecycle ping without summary text still surfaces.
        let events = parse(json!({
            "update": {
                "sessionUpdate": "compaction_update",
                "compactionId": "cmp_001",
                "status": "in_progress"
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Compaction { summary: None }]
        );

        // OpenCode marker (session_info_update + _meta) without summary support.
        let events = parse(json!({
            "update": {
                "sessionUpdate": "session_info_update",
                "_meta": {
                    "opencode/compaction": {
                        "status": "failed",
                        "messageId": "msg_123",
                        "error": { "message": "summarizer unavailable" }
                    }
                }
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Compaction {
                summary: Some("compaction failed: summarizer unavailable".into())
            }]
        );
    }

    #[test]
    fn notice_combines_title_and_description() {
        let events = parse(json!({
            "update": {
                "sessionUpdate": "notice",
                "severity": "warning",
                "title": "MCP server unavailable",
                "description": "Continuing without it."
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Notice {
                message: "MCP server unavailable: Continuing without it.".into()
            }]
        );

        let events = parse(json!({
            "update": {
                "sessionUpdate": "notice",
                "severity": "info",
                "title": "All done"
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::Notice {
                message: "All done".into()
            }]
        );
    }

    #[test]
    fn available_commands_mode_config_and_session_info_map() {
        let events = parse(json!({
            "update": {
                "sessionUpdate": "available_commands_update",
                "availableCommands": [
                    { "name": "compact", "description": "Compact the session" },
                    { "name": "web" }
                ]
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::AvailableCommands {
                commands: vec![
                    AvailableCommand {
                        name: "compact".into(),
                        description: "Compact the session".into(),
                    },
                    AvailableCommand {
                        name: "web".into(),
                        description: String::new(),
                    },
                ]
            }]
        );

        let events = parse(json!({
            "update": { "sessionUpdate": "current_mode_update", "currentModeId": "code" }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::ModeChanged {
                mode_id: "code".into()
            }]
        );

        // config_option_update carries the complete list: one event per option,
        // with boolean current values stringified.
        let events = parse(json!({
            "update": {
                "sessionUpdate": "config_option_update",
                "configOptions": [
                    { "id": "mode", "type": "select", "currentValue": "code" },
                    { "id": "brave_mode", "type": "boolean", "currentValue": true }
                ]
            }
        }));
        assert_eq!(
            events,
            vec![
                ExternalAgentEvent::ConfigChanged {
                    config_id: "mode".into(),
                    value: "code".into(),
                },
                ExternalAgentEvent::ConfigChanged {
                    config_id: "brave_mode".into(),
                    value: "true".into(),
                },
            ]
        );

        let events = parse(json!({
            "update": {
                "sessionUpdate": "session_info_update",
                "title": "Implement user authentication"
            }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::SessionInfo {
                title: Some("Implement user authentication".into())
            }]
        );

        // Explicit null title clears it; a missing title key emits nothing.
        let events = parse(json!({
            "update": { "sessionUpdate": "session_info_update", "title": null }
        }));
        assert_eq!(
            events,
            vec![ExternalAgentEvent::SessionInfo { title: None }]
        );
        let events = parse(json!({
            "update": { "sessionUpdate": "session_info_update", "updatedAt": "2025-10-27T15:30:00Z" }
        }));
        assert!(events.is_empty());
    }

    #[test]
    fn retry_meta_maps_to_retry_event_and_null_clears() {
        let events = parse(json!({
            "update": {
                "sessionUpdate": "session_info_update",
                "_meta": {
                    "opencode/retry": {
                        "attempt": 2,
                        "nextRetryAt": "2026-10-02T12:00:05.000Z",
                        "error": {
                            "type": "provider.rate-limit",
                            "message": "Rate limit exceeded",
                            "status": 429
                        }
                    }
                }
            }
        }));
        assert_eq!(events.len(), 1);
        match &events[0] {
            ExternalAgentEvent::Retry { message } => {
                assert!(message.contains("attempt 2"), "{message}");
                assert!(message.contains("Rate limit exceeded"), "{message}");
                assert!(message.contains("429"), "{message}");
                assert!(message.contains("2026-10-02T12:00:05.000Z"), "{message}");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let events = parse(json!({
            "update": {
                "sessionUpdate": "session_info_update",
                "_meta": { "opencode/retry": null }
            }
        }));
        assert!(events.is_empty());
    }

    #[test]
    fn child_session_meta_prefixes_tool_activity_name() {
        let events = parse(json!({
            "update": {
                "sessionUpdate": "tool_call",
                "toolCallId": "ses_child:call_1",
                "title": "src/app.ts",
                "name": "read_file",
                "kind": "read",
                "status": "pending",
                "_meta": {
                    "opencode/child-session": {
                        "id": "ses_child",
                        "parentID": "ses_123",
                        "depth": 1,
                        "title": "Explore the codebase"
                    }
                }
            }
        }));
        assert_eq!(events.len(), 1);
        match &events[0] {
            ExternalAgentEvent::ToolActivity { name, .. } => {
                assert_eq!(name, "subagent:Explore the codebase:read_file");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Without a title the child session id is used instead.
        let events = parse(json!({
            "update": {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "ses_child:call_2",
                "title": "Running tests",
                "status": "in_progress",
                "_meta": {
                    "opencode/child-session": { "id": "ses_child", "parentID": "ses_123" }
                }
            }
        }));
        match &events[0] {
            ExternalAgentEvent::ToolActivity { name, .. } => {
                assert!(name.starts_with("subagent:ses_child:"), "{name}");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn tool_call_extras_land_in_summary_within_truncation_limit() {
        let events = parse(json!({
            "update": {
                "sessionUpdate": "tool_call",
                "toolCallId": "call_001",
                "title": "Editing config",
                "kind": "edit",
                "status": "completed",
                "content": [
                    { "type": "diff", "path": "/home/user/project/src/config.json", "newText": "{}" },
                    { "type": "terminal", "terminalId": "term_xyz789" },
                    {
                        "type": "content",
                        "content": { "type": "text", "text": "Updated debug flag" }
                    }
                ],
                "locations": [
                    { "path": "/home/user/project/src/config.json", "line": 4 }
                ]
            }
        }));
        assert_eq!(events.len(), 1);
        match &events[0] {
            ExternalAgentEvent::ToolActivity { summary, .. } => {
                assert!(summary.contains("Editing config [completed]"), "{summary}");
                assert!(
                    summary.contains("diff:/home/user/project/src/config.json"),
                    "{summary}"
                );
                assert!(summary.contains("terminal:term_xyz789"), "{summary}");
                assert!(summary.contains("Updated debug flag"), "{summary}");
                assert!(
                    summary.contains("/home/user/project/src/config.json:4"),
                    "{summary}"
                );
                assert!(
                    summary.chars().count() <= 243,
                    "len={}",
                    summary.chars().count()
                );
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
