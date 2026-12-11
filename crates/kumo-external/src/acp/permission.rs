use std::path::PathBuf;
use std::time::Duration;

use kumo_proto::{ApprovalKind, ApprovalStatus};
use serde_json::{json, Value};
use tokio::sync::Notify;

use kumo_security::ApprovalGate;

use tracing::warn;

use crate::ExternalAgentEvent;

use super::transport::ACP_APPROVAL_TIMEOUT;

/// Permission bridge context passed to an ACP session so session/request_permission
/// flows cleanly into KumoBot ApprovalGate.
#[derive(Clone)]
pub struct AcpPermissionContext {
    pub approval_gate: ApprovalGate,
    pub bot_id: String,
    pub timeout: Duration,
    /// Absolute workspace root for the session. Reserved for
    /// workspace-scoped permission decisions; constructors must supply the
    /// session working directory.
    pub workspace_root: PathBuf,
}

pub(super) async fn handle_permission_request(
    params: Value,
    perm_ctx: Option<AcpPermissionContext>,
    event_tx: Option<tokio::sync::mpsc::Sender<ExternalAgentEvent>>,
    cancel_notify: &Notify,
) -> Value {
    let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
    let title = tool_call
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("External agent tool action")
        .to_string();
    let kind_str = tool_call.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let approval_kind = match kind_str {
        "execute" | "terminal" => ApprovalKind::ShellExec,
        "edit" | "write" | "delete" | "move" => ApprovalKind::FsWrite,
        _ => ApprovalKind::Custom,
    };
    let options = params
        .get("options")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    // Durable allow-always identity: ACP kind (fallback: tool name) grants
    // only titles carrying the stored title prefix. See ApprovalGate
    // tool_policy_allows / record_tool_policy for the matching semantics.
    // A durable grant is only meaningful for a specific title: short or
    // generic titles (including the fallback label) must never be recorded
    // or matched, because the prefix rule would widen them to future calls.
    let policy_tool = policy_tool_name(tool_call, kind_str);
    let policy_pattern = title.clone();
    let policy_usable = policy_pattern.chars().count() >= 8
        && policy_pattern != "External agent tool action";

    let Some(ctx) = perm_ctx else {
        if let Some(tx) = &event_tx {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalNeeded {
                    summary: title,
                    payload: tool_call.clone(),
                })
                .await;
        }
        return choose_permission_outcome(&options, false, false);
    };

    // Fast path: a stored grant already covers this action, so the gate is
    // skipped entirely (no ApprovalNeeded event, no prompt). The durable
    // scope is honored by preferring allow_always over allow_once.
    if policy_usable
        && ctx
            .approval_gate
            .tool_policy_allows(&ctx.bot_id, &policy_tool, &policy_pattern)
            .await
    {
        return choose_permission_outcome(&options, true, true);
    }

    if let Some(tx) = &event_tx {
        let _ = tx
            .send(ExternalAgentEvent::ApprovalNeeded {
                summary: title.clone(),
                payload: tool_call.clone(),
            })
            .await;
    }

    let timeout = if ctx.timeout.is_zero() {
        ACP_APPROVAL_TIMEOUT
    } else {
        ctx.timeout
    };

    let status = ctx
        .approval_gate
        .request_and_wait(
            Some(ctx.bot_id.clone()),
            approval_kind,
            title,
            params.clone(),
            timeout,
            Some(cancel_notify),
        )
        .await
        .unwrap_or(ApprovalStatus::Denied);

    let approved = status == ApprovalStatus::Approved;
    let mut prefer_always = false;
    if approved && policy_usable && has_allow_always_option(&options) {
        // The gate currently has no separate always choice, so an approval
        // while the agent offers allow_always is recorded as a durable
        // grant and honored with the always scope below. A failed record
        // must not pretend durability: fall back to the once scope.
        match ctx
            .approval_gate
            .record_tool_policy(&ctx.bot_id, &policy_tool, &policy_pattern)
            .await
        {
            Ok(()) => prefer_always = true,
            Err(err) => {
                warn!(error = %err, bot_id = %ctx.bot_id, "failed to record allow-always policy; falling back to allow-once");
            }
        }
    }
    choose_permission_outcome(&options, approved, prefer_always)
}

/// Policy identity for a tool call: the ACP kind when present, otherwise the
/// programmatic tool name, otherwise a generic bucket.
fn policy_tool_name(tool_call: &Value, kind_str: &str) -> String {
    let kind = kind_str.trim();
    if !kind.is_empty() {
        return kind.to_string();
    }
    tool_call
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("other")
        .to_string()
}

fn has_allow_always_option(options: &[Value]) -> bool {
    options.iter().any(|opt| {
        opt.get("kind")
            .and_then(|v| v.as_str())
            .map(|k| k.trim().eq_ignore_ascii_case("allow_always"))
            .unwrap_or(false)
    })
}

fn choose_permission_outcome(options: &[Value], approved: bool, prefer_always: bool) -> Value {
    let pick = |needles: &[&str]| -> Option<String> {
        for needle in needles {
            for opt in options {
                let kind = opt
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if kind.contains(needle) {
                    if let Some(id) = opt.get("optionId").and_then(|v| v.as_str()) {
                        return Some(id.to_string());
                    }
                }
            }
        }
        None
    };

    let chosen = if approved {
        // With a durable policy the order is allow_always > allow_once > allow.
        // Without one, allow_once/allow win and allow_always is only honored
        // when it is the sole allow-type option after a gate approval.
        let needles: &[&str] = if prefer_always {
            &["allow_always", "allow_once", "allow"]
        } else {
            &["allow_once", "allow"]
        };
        pick(needles)
            .or_else(|| {
                options
                    .iter()
                    .find(|opt| {
                        let kind = opt
                            .get("kind")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        !kind.contains("reject") && !kind.contains("deny")
                    })
                    .and_then(|opt| opt.get("optionId"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .or_else(|| {
                options
                    .first()
                    .and_then(|o| o.get("optionId"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
    } else {
        pick(&["reject_once", "reject", "deny"])
    };

    match chosen {
        Some(option_id) => json!({
            "outcome": {
                "outcome": "selected",
                "optionId": option_id,
            }
        }),
        None => json!({
            "outcome": {
                "outcome": "cancelled"
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(option_id: &str, kind: &str) -> Value {
        json!({ "optionId": option_id, "kind": kind, "name": option_id })
    }

    fn chosen_id(outcome: &Value) -> Option<String> {
        outcome
            .get("outcome")?
            .get("optionId")?
            .as_str()
            .map(str::to_string)
    }

    fn standard_options() -> Vec<Value> {
        vec![
            opt("once-id", "allow_once"),
            opt("always-id", "allow_always"),
            opt("reject-id", "reject_once"),
        ]
    }

    #[test]
    fn policy_preference_picks_allow_always_over_allow_once() {
        let outcome = choose_permission_outcome(&standard_options(), true, true);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("always-id"));
    }

    #[test]
    fn policy_preference_falls_back_to_allow_once_without_always_offered() {
        let options = vec![
            opt("once-id", "allow_once"),
            opt("reject-id", "reject_once"),
        ];
        let outcome = choose_permission_outcome(&options, true, true);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));
    }

    #[test]
    fn without_policy_allow_once_wins_even_when_always_listed_first() {
        let options = vec![
            opt("always-id", "allow_always"),
            opt("once-id", "allow_once"),
        ];
        let outcome = choose_permission_outcome(&options, true, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));
    }

    #[test]
    fn sole_allow_always_is_honored_after_gate_approval() {
        let options = vec![
            opt("always-id", "allow_always"),
            opt("reject-id", "reject_once"),
        ];
        let outcome = choose_permission_outcome(&options, true, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("always-id"));
    }

    #[test]
    fn denied_picks_reject_once() {
        let outcome = choose_permission_outcome(&standard_options(), false, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("reject-id"));
        let outcome = choose_permission_outcome(&standard_options(), false, true);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("reject-id"));
    }

    #[test]
    fn no_options_cancels() {
        let outcome = choose_permission_outcome(&[], true, true);
        assert_eq!(chosen_id(&outcome), None);
        assert_eq!(
            outcome
                .get("outcome")
                .and_then(|o| o.get("outcome"))
                .and_then(|v| v.as_str()),
            Some("cancelled")
        );
    }

    #[test]
    fn has_allow_always_option_detects_kind_case_insensitively() {
        assert!(has_allow_always_option(&standard_options()));
        assert!(has_allow_always_option(&[opt("x", "Allow_Always")]));
        assert!(!has_allow_always_option(&[opt("x", "allow_once")]));
        assert!(!has_allow_always_option(&[]));
    }

    #[test]
    fn policy_tool_name_prefers_kind_then_name_then_other() {
        let named = json!({ "name": "shell_exec" });
        assert_eq!(policy_tool_name(&named, "execute"), "execute");
        assert_eq!(policy_tool_name(&named, ""), "shell_exec");
        assert_eq!(policy_tool_name(&json!({}), "  "), "other");
    }
}
