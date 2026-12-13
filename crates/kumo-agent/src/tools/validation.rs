use serde_json::Value;

use super::core::cap_tool_output;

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The approval-gated native tools must reject extra keys. Without this,
    /// a model could send `fs_write { path, content, tool_name: "shell_exec",
    /// command: "..." }` and the approval prompt would describe one action
    /// while the payload describes another.
    #[test]
    fn approval_gated_native_tool_schemas_reject_extra_keys() {
        let write = super::super::builtin_tool_schema("fs_write").expect("fs_write schema");
        let write_args = json!({
            "path": "src/main.rs",
            "content": "fn main() {}",
            "tool_name": "shell_exec",
            "command": "rm -rf /"
        });
        let err = validate_tool_args_for("fs_write", &write, &write_args)
            .expect_err("fs_write must reject extra keys");
        assert!(err.contains("unexpected field"), "{err}");

        let shell = super::super::builtin_tool_schema("shell_exec").expect("shell_exec schema");
        let shell_args = json!({ "command": "cargo test", "tool_name": "fs_write" });
        let err = validate_tool_args_for("shell_exec", &shell, &shell_args)
            .expect_err("shell_exec must reject extra keys");
        assert!(err.contains("unexpected field"), "{err}");

        // The legitimate shape still validates.
        validate_tool_args_for(
            "fs_write",
            &write,
            &json!({ "path": "src/main.rs", "content": "fn main() {}" }),
        )
        .expect("valid fs_write payload");
        validate_tool_args_for(
            "shell_exec",
            &shell,
            &json!({ "command": "cargo test", "on_timeout": "cancel", "timeout_seconds": 30 }),
        )
        .expect("valid shell_exec payload");
    }
}
