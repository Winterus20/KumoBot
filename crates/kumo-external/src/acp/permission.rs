use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use kumo_proto::{ApprovalKind, ApprovalStatus};
use serde_json::{json, Value};
use tokio::sync::Notify;

use kumo_security::{ApprovalGate, ToolPolicyIdentity};

use tracing::warn;

use crate::ExternalAgentEvent;

use super::transport::ACP_APPROVAL_TIMEOUT;

/// One in-memory "allow for this session" grant: bot, ACP session id,
/// approval-kind bucket and the exact title. Deriving `Hash`/`Eq` keeps the
/// set lookup a single exact comparison with no prefix widening.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SessionGrantKey {
    bot_id: String,
    session_id: String,
    tool: String,
    title: String,
}

type SessionGrantCache = Mutex<HashSet<SessionGrantKey>>;

/// In-memory "allow for this ACP session" memory.
///
/// An external agent has no provenance for a durable grant: every request it
/// raises is created explicit-none at the gate, so an "always" click in the
/// Approval Center can never write a `tool_policies` row. A title-scoped
/// allowance may still exist, but only here: nothing is persisted, so a
/// restart forgets every grant, and an identical title from a different
/// session or bot still prompts.
fn session_allow_cache() -> &'static SessionGrantCache {
    static CACHE: OnceLock<SessionGrantCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn session_grant_key(bot_id: &str, session_id: &str, tool: &str, title: &str) -> SessionGrantKey {
    SessionGrantKey {
        bot_id: bot_id.to_string(),
        session_id: session_id.to_string(),
        tool: tool.to_string(),
        title: title.to_string(),
    }
}

/// Creates a pending approval request and waits for its decision.
///
/// `policy` is the gate-produced identity derived from validated arguments
/// ([`ToolPolicyIdentity::from_gated_args`]). `None` marks the row
/// explicit-none, which is the only shape external-agent requests may use:
/// their payload carries no trusted tool name, so an always decision must
/// stand as allow-once. The gate's broadcaster is private, so this waits by
/// polling `get`, mirroring the gate's own no-broadcaster path.
#[allow(clippy::too_many_arguments)]
pub(super) async fn request_tool_approval_and_wait(
    gate: &ApprovalGate,
    bot_id: Option<String>,
    kind: ApprovalKind,
    summary: String,
    payload: Value,
    timeout: Duration,
    cancel_notify: &Notify,
    policy: Option<&ToolPolicyIdentity>,
) -> ApprovalStatus {
    let timeout = if timeout.is_zero() {
        ACP_APPROVAL_TIMEOUT
    } else {
        timeout
    };
    let request = match gate
        .request_tool_approval(bot_id, kind, summary, payload, policy)
        .await
    {
        Ok(request) => request,
        Err(err) => {
            warn!(error = %err, "failed to create external-agent approval request");
            return ApprovalStatus::Denied;
        }
    };

    if let Ok(Some(existing)) = gate.get(&request.id).await {
        if existing.status != ApprovalStatus::Pending {
            return existing.status;
        }
    }

    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = cancel_notify.notified() => {
                let _ = gate.expire(&request.id, "cancelled").await;
                return ApprovalStatus::Expired;
            }
            _ = &mut deadline => {
                let _ = gate.expire(&request.id, "timeout").await;
                return ApprovalStatus::Expired;
            }
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                match gate.get(&request.id).await {
                    Ok(Some(latest)) if latest.status != ApprovalStatus::Pending => {
                        return latest.status;
                    }
                    Ok(_) => {}
                    Err(err) => {
                        // Fail closed: an unreadable approval must never act
                        // as an allow.
                        warn!(error = %err, "failed to read external-agent approval status");
                        return ApprovalStatus::Denied;
                    }
                }
            }
        }
    }
}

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
    let session_id = params
        .get("sessionId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // Session-scoped allowance identity: approval-kind bucket (fallback: tool
    // name) plus the exact title. This is in-memory only; the durable grant
    // path is closed for external agents because their approvals are
    // explicit-none at the gate.
    let policy_tool = policy_tool_name(tool_call, kind_str);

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

    // Fast path: this exact action (bot + ACP session + kind + title) was
    // already allowed in this process, so the gate is skipped entirely (no
    // ApprovalNeeded event, no prompt, no DB write).
    let grant_key = session_grant_key(&ctx.bot_id, &session_id, &policy_tool, &title);
    if session_allow_cache()
        .lock()
        .map(|cache| cache.contains(&grant_key))
        .unwrap_or(false)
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

    let status = request_tool_approval_and_wait(
        &ctx.approval_gate,
        Some(ctx.bot_id.clone()),
        approval_kind,
        title,
        params.clone(),
        ctx.timeout,
        cancel_notify,
        // Explicit-none: the external agent controls the payload, so it can
        // never carry a trusted tool identity. An always decision stands as
        // allow-once and records nothing durable.
        None,
    )
    .await;
    let approved = status == ApprovalStatus::Approved;

    // The adapter's own allow_always option is honored so it stops asking;
    // its scope is this ACP session at most, and our in-memory memory covers
    // the repeats it still raises. The database is never touched.
    let prefer_always = approved && has_allow_always_option(&options);
    if approved {
        if let Ok(mut cache) = session_allow_cache().lock() {
            cache.insert(grant_key);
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
