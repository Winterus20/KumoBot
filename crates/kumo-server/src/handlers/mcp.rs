use axum::extract::State;
use axum::Json;
use kumo_proto::{McpServerConfig, McpServerSummary};

use super::ApiError;
use crate::AppState;

/// Same rule the tool registry applies to advertised tool names
/// (`kumo-agent::tools::registry`: `^[a-zA-Z0-9_-]{1,64}$`). A server id is
/// embedded in the exposed name `mcp__<server_id>__<tool_name>`, so it must
/// obey that alphabet.
const MAX_MCP_SERVER_ID_LEN: usize = 64;

pub async fn list_mcp_servers(
    State(state): State<AppState>,
) -> Result<Json<Vec<McpServerSummary>>, ApiError> {
    Ok(Json(state.mcp_manager.list_servers().await))
}

pub async fn upsert_mcp_server(
    State(state): State<AppState>,
    Json(config): Json<McpServerConfig>,
) -> Result<Json<McpServerSummary>, ApiError> {
    validate_mcp_server_id(&config.id).map_err(ApiError::bad_request)?;
    Ok(Json(state.mcp_manager.add_or_update_server(config).await))
}

/// Rejects server ids that cannot round-trip through the exposed MCP tool
/// name (`mcp__<server_id>__<tool_name>`).
///
/// The registry admits only `^[a-zA-Z0-9_-]{1,64}$` tool names, and the double
/// underscore is the namespace separator (`kumo-agent::mcp_surface` splits on
/// it). A server id containing `__` makes the exposed names ambiguous (an id
/// such as `browser-x__evil` would be read as server `browser-x` plus a tool
/// named `evil`, sidestepping the computer-surface gate), so ids with `__`,
/// control characters or any character outside the registry alphabet are
/// refused at the border with a 400.
///
/// AUDIT-SEC #3/#6 (prefix reservation): the `browser-` and `computer-`
/// prefixes are reserved for the clone ensures — only they may register
/// those ids (`browser_server_id` / `computer_server_id` in `kumo-mcp`),
/// because the agent's surface gates key off exactly those prefixes. A
/// user upsert spoofing either prefix could smuggle arbitrary tools past
/// the browser/computer gates or shadow a bot's real clone, so prefixed
/// ids are refused here too. The ensures register through
/// `McpManager::add_or_update_server` directly and never pass through
/// this handler, so they are unaffected.
fn validate_mcp_server_id(id: &str) -> Result<(), String> {
    if id.trim().is_empty() {
        return Err("MCP server id cannot be empty".to_string());
    }
    if id.len() > MAX_MCP_SERVER_ID_LEN {
        return Err(format!(
            "MCP server id must match ^[a-zA-Z0-9_-]{{1,{MAX_MCP_SERVER_ID_LEN}}}$: \
             length {} exceeds {MAX_MCP_SERVER_ID_LEN} characters",
            id.len()
        ));
    }
    if id.chars().any(char::is_control) {
        return Err("MCP server id must not contain control characters".to_string());
    }
    if id.contains("__") {
        return Err(
            "MCP server id must not contain '__': it is the MCP tool-name namespace separator"
                .to_string(),
        );
    }
    if let Some(bad) = id
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || *c == '_' || *c == '-'))
    {
        return Err(format!(
            "MCP server id must match ^[a-zA-Z0-9_-]{{1,{MAX_MCP_SERVER_ID_LEN}}}$: \
             '{bad}' is not allowed"
        ));
    }
    if id.starts_with("browser-") || id.starts_with("computer-") {
        return Err(format!(
            "MCP server id '{id}' uses a reserved clone prefix ('browser-'/'computer-'): \
             only the per-bot clone ensure may register those servers"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_mcp_server_id;

    #[test]
    fn valid_server_ids_pass() {
        for id in ["handler-test-mcp", "my-browser-proxy", "github", "a_b-1"] {
            assert!(validate_mcp_server_id(id).is_ok(), "{id} must be accepted");
        }
    }

    #[test]
    fn reserved_clone_prefixes_are_refused() {
        // AUDIT-SEC #3/#6: only the clone ensures may register
        // `browser-`/`computer-` ids; a user upsert spoofing either
        // prefix would bypass the surface gates that key off them.
        for id in [
            "browser-ccddeeff",
            "browser-",
            "computer-12345678",
            "computer-x",
        ] {
            let err =
                validate_mcp_server_id(id).expect_err("reserved clone prefix must be rejected");
            assert!(err.contains("reserved"), "names the reservation: {err}");
        }
    }

    #[test]
    fn namespace_separator_is_refused() {
        for id in ["browser-a__evil", "__", "a__b"] {
            let err = validate_mcp_server_id(id)
                .expect_err("ids containing the separator must be rejected");
            assert!(
                err.contains("'__'") && err.contains("separator"),
                "honest reason: {err}"
            );
        }
    }

    #[test]
    fn registry_alphabet_is_enforced() {
        let err = validate_mcp_server_id("bad id").expect_err("space must be rejected");
        assert!(err.contains("^[a-zA-Z0-9_-]"), "names the rule: {err}");
        let err = validate_mcp_server_id("bad\nid").expect_err("newline must be rejected");
        assert!(err.contains("control"), "names the cause: {err}");
        let err = validate_mcp_server_id("ünïcode").expect_err("non-ASCII must be rejected");
        assert!(err.contains("^[a-zA-Z0-9_-]"), "names the rule: {err}");
        let long = "x".repeat(65);
        let err = validate_mcp_server_id(&long).expect_err("65 chars must be rejected");
        assert!(err.contains("exceeds 64"), "names the limit: {err}");
    }

    #[test]
    fn blank_id_keeps_the_existing_message() {
        let err = validate_mcp_server_id("   ").expect_err("blank must be rejected");
        assert_eq!(err, "MCP server id cannot be empty");
    }
}
