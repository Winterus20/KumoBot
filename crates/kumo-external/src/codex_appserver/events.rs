//! Mapping from codex app-server notifications to ExternalAgentEvent, plus
//! model/list parsing. Wire shapes are verified against openai/codex
//! `app-server-protocol` (2026-12-12; see `schema/README.md`). When
//! `codex app-server generate-json-schema` is available locally, re-pin
//! fixtures there; this environment may run without the CLI on PATH.

use std::collections::HashSet;

use kumo_proto::ProviderModelInfo;
use kumo_provider::NormalizedUsage;
use serde_json::Value;

use crate::{ExternalAgentEvent, OutputStream, PlanEntry};

fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Streamed delta text. Verified: openai/codex `AgentMessageDeltaNotification`
/// (and sibling *DeltaNotification types) expose a required `delta` string;
/// `text` is kept as a compat fallback only.
pub(super) fn delta_text(params: &Value) -> Option<String> {
    params
        .get("delta")
        .and_then(Value::as_str)
        .or_else(|| params.get("text").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn thought_event(delta: &str) -> Option<ExternalAgentEvent> {
    let trimmed = delta.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(ExternalAgentEvent::ToolActivity {
            name: "thought".to_string(),
            summary: truncate_chars(trimmed, 200),
        })
    }
}

fn item_activity(item: &Value, completed: bool) -> Option<ExternalAgentEvent> {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    let status = str_field(item, "status").unwrap_or("");
    let tool =
        |fallback: &str| -> String { str_field(item, "tool").unwrap_or(fallback).to_string() };
    let activity = |name: String, summary: String| -> Option<ExternalAgentEvent> {
        Some(ExternalAgentEvent::ToolActivity { name, summary })
    };
    match item_type {
        // Deltas carry the text; the completed agentMessage is only a
        // fallback for turns where no delta ever arrived (turn loop).
        "agentMessage" | "userMessage" | "reasoning" => None,
        "commandExecution" => {
            if completed {
                let exit = item.get("exitCode").and_then(Value::as_i64);
                activity(
                    "command".to_string(),
                    match exit {
                        Some(code) => format!("Command {status} (exit {code})"),
                        None => format!("Command {status}"),
                    },
                )
            } else {
                let command = item
                    .get("command")
                    .and_then(|c| {
                        c.as_str().map(str::to_string).or_else(|| {
                            c.as_array().map(|parts| {
                                parts
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            })
                        })
                    })
                    .unwrap_or_default();
                activity(
                    "command".to_string(),
                    format!("Running {}", truncate_chars(command.trim(), 200)),
                )
            }
        }
        "fileChange" => {
            let count = item
                .get("changes")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            activity(
                "fileChange".to_string(),
                format!("{count} file change(s) {status}"),
            )
        }
        "mcpToolCall" => {
            let server = str_field(item, "server").unwrap_or("");
            let name = tool("mcpToolCall");
            activity(
                name.clone(),
                format!("{server}/{name} {status}").trim().to_string(),
            )
        }
        "dynamicToolCall" | "collabToolCall" => {
            let name = tool(item_type);
            activity(name.clone(), format!("{name} {status}"))
        }
        "webSearch" => activity(
            "webSearch".to_string(),
            truncate_chars(str_field(item, "query").unwrap_or(""), 200),
        ),
        "imageView" => activity(
            "imageView".to_string(),
            truncate_chars(str_field(item, "path").unwrap_or(""), 200),
        ),
        "plan" => activity(
            "plan".to_string(),
            truncate_chars(str_field(item, "text").unwrap_or(""), 200),
        ),
        "enteredReviewMode" | "exitedReviewMode" => activity(
            "review".to_string(),
            truncate_chars(str_field(item, "review").unwrap_or(""), 200),
        ),
        "contextCompaction" => Some(ExternalAgentEvent::Compaction { summary: None }),
        _ => None,
    }
}

/// Final agent text carried by a turn/completed payload, used only when
/// no agentMessage delta was ever emitted for the turn.
pub(super) fn completed_agent_text(params: &Value) -> Option<String> {
    let items = params.pointer("/turn/items")?.as_array()?;
    items
        .iter()
        .rev()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("agentMessage"))
        .and_then(|item| item.get("text").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn find_u64(params: &Value, keys: &[&str]) -> Option<u64> {
    // Nested holders win over the params root (MINOR-3): a stray root
    // field must not shadow the real usage counters inside them.
    let mut holders: Vec<&Value> = Vec::new();
    if let Some(usage) = params.get("usage") {
        holders.push(usage);
    }
    if let Some(token_usage) = params.get("tokenUsage") {
        if let Some(total) = token_usage.get("total") {
            holders.push(total);
        }
        if let Some(last) = token_usage.get("last") {
            holders.push(last);
        }
        holders.push(token_usage);
    }
    holders.push(params);
    for holder in holders {
        if let Some(found) = keys
            .iter()
            .find_map(|k| holder.get(*k).and_then(Value::as_u64))
        {
            return Some(found);
        }
    }
    None
}

/// Parse a `thread/tokenUsage/updated` notification. Canonical shape:
/// `{ tokenUsage: { total: TokenUsageBreakdown, last: ... } }` (openai/codex
/// `ThreadTokenUsageUpdatedNotification`). Flat counters are still accepted
/// for older/alternate payloads; unknown shapes yield None.
pub(super) fn parse_token_usage(params: &Value) -> Option<ExternalAgentEvent> {
    let input = find_u64(params, &["inputTokens", "input_tokens", "promptTokens"]);
    let output = find_u64(
        params,
        &["outputTokens", "output_tokens", "completionTokens"],
    );
    let total = find_u64(params, &["totalTokens", "total_tokens"]);
    if input.is_none() && output.is_none() && total.is_none() {
        return None;
    }
    let cached = find_u64(
        params,
        &["cachedInputTokens", "cacheReadTokens", "cached_tokens"],
    )
    .unwrap_or(0);
    let cache_write = find_u64(params, &["cacheWriteInputTokens", "cacheWriteTokens"]).unwrap_or(0);
    let normalized = NormalizedUsage {
        uncached_input: input.unwrap_or(0).saturating_sub(cached),
        cache_read: cached,
        cache_write,
        output: output.unwrap_or(0),
    };
    Some(ExternalAgentEvent::Usage {
        normalized: Some(normalized),
        used_context: total.or(input),
        context_size: params
            .get("tokenUsage")
            .and_then(|u| u.get("modelContextWindow"))
            .and_then(Value::as_u64),
        cost: None,
        currency: None,
        remaining_pct: None,
        reset_at: None,
        unlimited: None,
        source: "codex_appserver".to_string(),
    })
}

/// Translate one app-server notification into zero or more events the
/// ExternalAgentEvent consumers already understand. turn/completed is
/// handled by the turn loop itself (it ends the turn), not here.
pub(super) fn map_notification(method: &str, params: &Value) -> Vec<ExternalAgentEvent> {
    match method {
        "item/agentMessage/delta" => delta_text(params)
            .map(|text| ExternalAgentEvent::OutputChunk {
                stream: OutputStream::Stdout,
                text,
            })
            .into_iter()
            .collect(),
        "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => delta_text(params)
            .and_then(|d| thought_event(&d))
            .into_iter()
            .collect(),
        "item/plan/delta" => delta_text(params)
            .filter(|d| !d.trim().is_empty())
            .map(|d| ExternalAgentEvent::ToolActivity {
                name: "plan".to_string(),
                summary: truncate_chars(d.trim(), 200),
            })
            .into_iter()
            .collect(),
        // Raw command output must never enter the assistant transcript
        // (MAJOR-7): surface it as a tool-activity summary instead.
        "item/commandExecution/outputDelta" => delta_text(params)
            .filter(|d| !d.trim().is_empty())
            .map(|d| ExternalAgentEvent::ToolActivity {
                name: "command output".to_string(),
                summary: truncate_chars(d.trim(), 200),
            })
            .into_iter()
            .collect(),
        "item/started" => params
            .get("item")
            .and_then(|item| item_activity(item, false))
            .into_iter()
            .collect(),
        "item/completed" => params
            .get("item")
            .and_then(|item| item_activity(item, true))
            .into_iter()
            .collect(),
        "turn/plan/updated" => {
            let entries: Vec<PlanEntry> = params
                .get("plan")
                .and_then(Value::as_array)
                .map(|plan| {
                    plan.iter()
                        .filter_map(|step| {
                            let content = str_field(step, "step")?;
                            Some(PlanEntry {
                                content: content.to_string(),
                                status: str_field(step, "status").unwrap_or("pending").to_string(),
                                priority: None,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            if entries.is_empty() {
                Vec::new()
            } else {
                vec![ExternalAgentEvent::Plan { entries }]
            }
        }
        "model/rerouted" => str_field(params, "toModel")
            .map(|model| ExternalAgentEvent::ModelResolved {
                model: model.to_string(),
            })
            .into_iter()
            .collect(),
        "warning" => str_field(params, "message")
            .map(|message| ExternalAgentEvent::Warning {
                message: message.to_string(),
            })
            .into_iter()
            .collect(),
        "configWarning" => str_field(params, "summary")
            .map(|message| ExternalAgentEvent::Warning {
                message: message.to_string(),
            })
            .into_iter()
            .collect(),
        "error" => {
            // Documented shape: params.error.message plus willRetry. A
            // will-retry error keeps the turn alive (Warning); otherwise
            // the turn ends failed via turn/completed right after.
            let message = params
                .pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| str_field(params, "message"))
                .unwrap_or("codex app-server error")
                .to_string();
            if params
                .get("willRetry")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                vec![ExternalAgentEvent::Warning { message }]
            } else {
                vec![ExternalAgentEvent::Failed { error: message }]
            }
        }
        "thread/tokenUsage/updated" => parse_token_usage(params).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Pagination cursor of a model/list result (`nextCursor`). Request-side
/// continuation uses the same opaque string on `ModelListParams.cursor`
/// (verified in openai/codex `protocol/v2/model.rs`).
pub(super) fn parse_next_cursor(result: &Value) -> Option<String> {
    result
        .get("nextCursor")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Parse a model/list result. Verified shape: result.data[] entries with
/// id and model (both the slug; 'model' preferred, 'id' fallback),
/// displayName, hidden, defaultReasoningEffort, supportedReasoningEfforts
/// [{reasoningEffort, description}], inputModalities, isDefault. Hidden
/// entries are dropped client-side as a belt-and-braces measure.
pub(super) fn parse_codex_models(result: &Value) -> Vec<ProviderModelInfo> {
    let items = result
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for item in items {
        if item.get("hidden").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let Some(slug) = str_field(&item, "model")
            .or_else(|| str_field(&item, "id"))
            .map(str::to_string)
        else {
            continue;
        };
        if !seen.insert(slug.clone()) {
            continue;
        }
        let supported_efforts: Vec<String> = item
            .get("supportedReasoningEfforts")
            .and_then(Value::as_array)
            .map(|efforts| {
                efforts
                    .iter()
                    .filter_map(|e| {
                        e.as_str()
                            .map(str::to_string)
                            .or_else(|| str_field(e, "reasoningEffort").map(str::to_string))
                    })
                    .filter(|s| !s.trim().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let default_effort = str_field(&item, "defaultReasoningEffort").map(str::to_string);
        let supports_vision = item
            .get("inputModalities")
            .and_then(Value::as_array)
            .map(|mods| mods.iter().any(|m| m.as_str() == Some("image")));
        models.push(ProviderModelInfo {
            id: slug,
            display_name: str_field(&item, "displayName").map(str::to_string),
            is_free: false,
            context_window: None,
            supported_efforts: supported_efforts.clone(),
            default_effort: default_effort.clone(),
            price_input_micro_per_mtok: None,
            price_output_micro_per_mtok: None,
            supports_vision,
            supports_tools: None,
            supports_reasoning: !supported_efforts.is_empty() || default_effort.is_some(),
        });
    }
    models
}
