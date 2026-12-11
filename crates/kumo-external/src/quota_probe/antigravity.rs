use std::process::Stdio;

use serde_json::Value;
use tracing::debug;

use kumo_provider::resolve_cli_binary;

use crate::acp::build_os_command;

use super::{
    clamp_pct, epoch_to_rfc3339, get_f64, get_str, get_u64, probe_result, QuotaProbeResult,
    AGY_USAGE_TIMEOUT, RAIL_ANTIGRAVITY,
};

// Antigravity (agy CLI) probe and parser.

const AGY_GROUP_KEYS: &[&str] = &[
    "group",
    "modelGroup",
    "name",
    "model_group",
    "groupName",
    "group_name",
];
const AGY_REMAINING_PCT_KEYS: &[&str] = &[
    "remainingPercent",
    "remaining_pct",
    "remainingPercentRemaining",
    "remaining_percentage",
    "remainingPercentage",
];
const AGY_REMAINING_COUNT_KEYS: &[&str] = &["remainingCount", "count", "remaining_count"];
const AGY_RESET_KEYS: &[&str] = &[
    "resetsAt",
    "reset_at",
    "resetAtEpoch",
    "resetAt",
    "resets_at",
];
const AGY_WINDOW_KEYS: &[&str] = &[
    "window",
    "period",
    "limitType",
    "limit_type",
    "windowLabel",
    "window_label",
    "label",
];
const AGY_CONTAINER_KEYS: &[&str] = &[
    "usage", "groups", "limits", "models", "data", "items", "results", "quotas", "windows",
    "entries",
];

fn agy_window_kind(entry: &Value) -> Option<&'static str> {
    for key in AGY_WINDOW_KEYS {
        let Some(text) = entry.get(*key).and_then(|v| v.as_str()) else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        if lower.contains("5h")
            || lower.contains("5-hour")
            || lower.contains("5 hour")
            || lower.contains("five")
        {
            return Some("5h");
        }
        if lower.contains("week") {
            return Some("weekly");
        }
        if lower.contains("month") {
            return Some("monthly");
        }
    }
    None
}

fn agy_reset_at(entry: &Value) -> Option<String> {
    for key in AGY_RESET_KEYS {
        let Some(value) = entry.get(*key) else {
            continue;
        };
        if let Some(text) = value.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(text.to_string());
        }
        if let Some(epoch) = value.as_i64().or_else(|| value.as_f64().map(|f| f as i64)) {
            let secs = if epoch > 10_000_000_000 {
                epoch / 1_000
            } else {
                epoch
            };
            return Some(epoch_to_rfc3339(secs));
        }
    }
    None
}

fn parse_agy_entry(entry: &Value) -> Option<QuotaProbeResult> {
    if !entry.is_object() {
        return None;
    }
    let unlimited = [
        "isUnlimited",
        "is_unlimited",
        "unlimited",
        "isUnlimitedEntitlement",
    ]
    .iter()
    .any(|key| entry.get(*key).and_then(|v| v.as_bool()) == Some(true));
    let remaining_pct = get_f64(entry, AGY_REMAINING_PCT_KEYS).map(clamp_pct);
    let remaining_count = get_u64(entry, AGY_REMAINING_COUNT_KEYS);
    if remaining_pct.is_none() && remaining_count.is_none() && !unlimited {
        return None;
    }
    let group = get_str(entry, AGY_GROUP_KEYS);
    let kind = agy_window_kind(entry);
    let window_label = match (group.as_deref(), kind) {
        (Some(group), Some(kind)) => format!("{group} {kind}"),
        (Some(group), None) => format!("{group} quota"),
        (None, Some(kind)) => kind.to_string(),
        (None, None) => "quota".to_string(),
    };
    let mut result = probe_result(
        RAIL_ANTIGRAVITY,
        &window_label,
        remaining_pct,
        agy_reset_at(entry),
        "",
    );
    result.unlimited = unlimited;
    Some(result)
}

fn agy_entry_like(obj: &serde_json::Map<String, Value>) -> bool {
    AGY_REMAINING_PCT_KEYS
        .iter()
        .chain(AGY_REMAINING_COUNT_KEYS.iter())
        .chain(AGY_GROUP_KEYS.iter())
        .chain(AGY_WINDOW_KEYS.iter())
        .any(|key| obj.contains_key(*key))
}

fn collect_agy_entries(value: &Value, out: &mut Vec<Value>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_agy_entries(item, out);
            }
        }
        Value::Object(map) => {
            if agy_entry_like(map) {
                out.push(value.clone());
                return;
            }
            for key in AGY_CONTAINER_KEYS {
                let Some(container) = map.get(*key) else {
                    continue;
                };
                match container {
                    Value::Array(items) => {
                        for item in items {
                            collect_agy_entries(item, out);
                        }
                        return;
                    }
                    Value::Object(named) => {
                        for (name, item) in named {
                            if item.is_object() {
                                let mut entry = item.clone();
                                let has_group =
                                    AGY_GROUP_KEYS.iter().any(|k| entry.get(*k).is_some());
                                if !has_group {
                                    if let Some(obj) = entry.as_object_mut() {
                                        obj.insert(
                                            "group".to_string(),
                                            Value::String(name.clone()),
                                        );
                                    }
                                }
                                out.push(entry);
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
            out.push(value.clone());
        }
        _ => {}
    }
}

/// Parses agy usage --json output defensively.
///
/// The exact shape is not pinned down, so the whole output is first read
/// as a single JSON value (array or object, possibly a container object);
/// failing that, each line is parsed as NDJSON and unparseable lines are
/// skipped. The verbatim output is attached to the first result only.
pub(crate) fn parse_agy_usage_output(output: &str) -> Vec<QuotaProbeResult> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        collect_agy_entries(&value, &mut entries);
    } else {
        for line in trimmed.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(line) {
                Ok(value) => collect_agy_entries(&value, &mut entries),
                Err(_) => continue,
            }
        }
    }
    let mut out: Vec<QuotaProbeResult> = entries.iter().filter_map(parse_agy_entry).collect();
    if let Some(first) = out.first_mut() {
        first.raw_json = output.to_string();
    }
    out
}

/// Probes Antigravity quota by running agy usage with --json and a short timeout.
pub async fn probe_antigravity() -> Vec<QuotaProbeResult> {
    let Some(binary) = resolve_cli_binary("agy") else {
        debug!("Antigravity quota probe skipped: agy CLI not found on PATH");
        return Vec::new();
    };
    let args = vec!["usage".to_string(), "--json".to_string()];
    let mut cmd = build_os_command(&binary, &args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let output = match tokio::time::timeout(AGY_USAGE_TIMEOUT, cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => {
            debug!(error = %err, "Antigravity quota probe: agy usage failed to run");
            return Vec::new();
        }
        Err(_) => {
            debug!("Antigravity quota probe: agy usage timed out");
            return Vec::new();
        }
    };
    if !output.status.success() {
        debug!(status = %output.status, "Antigravity quota probe: agy usage not successful (signed in?)");
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_agy_usage_output(&stdout)
}
