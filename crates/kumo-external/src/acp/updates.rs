use serde_json::Value;

use crate::{ExternalAgentEvent, OutputStream};

pub(super) fn parse_session_update_events(params: &Value) -> Vec<ExternalAgentEvent> {
    let mut out = Vec::new();
    let update = params.get("update").unwrap_or(params);
    let kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    match kind {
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
                    out.push(ExternalAgentEvent::ToolActivity {
                        name: "thought".to_string(),
                        summary: truncate_summary(summary, 240),
                    });
                }
            }
        }
        "tool_call" | "tool_call_update" => {
            let name = update
                .get("kind")
                .or_else(|| update.get("toolCallId"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            let title = update
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(&name);
            let status = update.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let summary = if status.is_empty() {
                title.to_string()
            } else {
                format!("{title} [{status}]")
            };
            out.push(ExternalAgentEvent::ToolActivity {
                name,
                summary: truncate_summary(&summary, 240),
            });
        }
        "usage_update" => {
            // ACP v1 `usage_update`: `used`/`size` are required uint64 context counters;
            // `cost` is optional and carries its own currency, which may be `credits`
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

/// Reads a JSON number (or numeric string) as `u64`.
fn json_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f as u64)
    })
}

/// Reads a JSON number (or numeric string) as `f64`.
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

fn truncate_summary(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push_str("...");
        out
    }
}
