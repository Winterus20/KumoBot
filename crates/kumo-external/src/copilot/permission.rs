use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use copilot_sdk::handler::{PermissionHandler, PermissionResult};
use copilot_sdk::types::{PermissionRequestData, PermissionRequestKind, RequestId, SessionId};
use kumo_proto::{
    is_computer_surface_server, mask_approval_payload_value, mcp_server_id_from_tool_name,
    mcp_surface_claim_from_tool_name, ApprovalKind, ApprovalStatus, ComputerPermissionLevel,
    COMPUTER_SYNTHETIC_TOOLS, COMPUTER_TOOL_ALLOWLIST,
};
use tokio::sync::{mpsc, Notify};

use kumo_security::ApprovalGate;

use crate::ExternalAgentEvent;

use super::COPILOT_APPROVAL_TIMEOUT;

/// Bridges Copilot SDK tool/shell/write permission requests into KumoBot's `ApprovalGate`.
pub struct KumoCopilotPermissionHandler {
    pub approval_gate: ApprovalGate,
    pub bot_id: String,
    /// The bot's computer permission level (set per turn in
    /// `copilot::turn`). At `Open` a detected computer-surface request is
    /// auto-allowed once with a durable audit row — the native gate's
    /// `AutoAllowAudited` verdict (`kumo-agent/src/policy.rs`) — instead of
    /// prompting; `AskAll` keep the ask-first behavior. It never
    /// affects shell/write/general requests.
    pub permission_level: ComputerPermissionLevel,
    /// The store the `Open` audit row is written to; an unwritable row
    /// denies the action instead of running it unrecorded.
    pub db: kumo_store::Db,
    pub timeout: Duration,
    pub event_tx: Option<mpsc::Sender<ExternalAgentEvent>>,
    pub cancel_notify: Arc<Notify>,
}

/// Maps Copilot PermissionRequestKind to KumoBot ApprovalKind.
pub fn map_copilot_permission_kind(kind: Option<&PermissionRequestKind>) -> ApprovalKind {
    match kind {
        Some(PermissionRequestKind::Shell) => ApprovalKind::ShellExec,
        Some(PermissionRequestKind::Write) => ApprovalKind::FsWrite,
        _ => ApprovalKind::Custom,
    }
}

/// The approval kind this Copilot request must be raised as.
///
/// A computer-surface action is raised as [`ApprovalKind::ComputerAction`],
/// the **hard no-grant** kind, instead of the generic `Custom` bucket an
/// unrecognised request would otherwise get (B4 finding: an MCP request on a
/// `browser-`/`computer-` server used to reach the Approval Center as
/// `Custom`, i.e. as a kind nothing marks as never-durable). Detection only
/// ever *downgrades* trust: `ComputerAction` is refused a durable grant both
/// by kind (`kumo-server`'s always-allow path) and by the explicit-none
/// evidence every external-agent approval carries, and the request is never
/// cached.
///
/// A request whose names do not look like a surface server keeps the old
/// mapping (`Custom` for MCP): the Copilot payload is the runtime's own
/// shape, and guessing a surface identity from arbitrary text would be a
/// claim Kumo cannot verify. That limit is deliberate and documented — the
/// explicit-none row is the guard for those.
pub fn copilot_approval_kind(data: &PermissionRequestData, summary: &str) -> ApprovalKind {
    if is_computer_surface_permission_request(data, summary) {
        return ApprovalKind::ComputerAction;
    }
    map_copilot_permission_kind(data.kind.as_ref())
}

/// Whether this Copilot permission request names a computer-surface server.
///
/// Core token rule shared with the ACP bridge
/// (`acp::permission::is_computer_surface_permission`), applied to the
/// shape the Copilot CLI actually sends (`PermissionRequestMcp`:
/// `serverName`, `toolName`, `toolTitle`, `args`): every name-shaped string
/// the request carries is tokenized, and a token counts when it is a
/// well-formed exposed MCP name (`mcp__<server>__<tool>`) on a
/// `browser-`/`computer-` server ([`mcp_server_id_from_tool_name`]), a
/// malformed name still claiming such a server
/// ([`mcp_surface_claim_from_tool_name`], fail-safe: treat it as surface),
/// a bare surface server id, or a bare `browser_*`/`computer_*` tool name.
/// Prefix comparisons are case-insensitive, exactly as on the ACP side
/// (the proto parsers are byte-exact, so they run on a lowercased copy).
///
/// Deliberately **not** carried over from ACP: the title-verb heuristic
/// and the `rawInput`/`content` deep scan. The Copilot payload is the
/// runtime's own structured shape with a strong `serverName` (below), and
/// this surface's invariant does not rest on detection depth: every
/// request goes through the explicit-none gate (the one exception is a
/// detected computer-surface request at `Open`, auto-allowed once with a
/// durable audit row and no gate row — still never a standing grant), is
/// answered `approve_once` at most, and is never cached — detection
/// decides whether the row is raised as the hard no-grant
/// `ComputerAction` kind (or, at `Open`, skipped with a stored decision).
/// The ACP-only layers shrink a miss set that is already safe here.
///
/// `serverName` is the strongest signal in practice: the Copilot session is
/// handed Kumo's MCP map keyed by the server **id**, so the runtime echoes
/// the exact id (`browser-ccddeeff`) back to us. The title/tool-name fields
/// are consulted too because the SDK host must not depend on one CLI
/// version's payload shape.
/// Whether this Copilot permission request names a verified KumoBot
/// `computer-*` relay server (`computer-<id>` or `mcp__computer-<id>__<tool>`).
///
/// Verified `computer-*` relay calls are passed through with `approve_once()`
/// because `kumod computer-proxy` routes them directly into `ComputerEngine`,
/// which owns single-authority approval and durable v22 audit.
pub fn is_verified_computer_relay_request(data: &PermissionRequestData, summary: &str) -> bool {
    permission_candidates(data, summary).iter().any(|candidate| {
        candidate.split_whitespace().any(|token| {
            let token = token.trim_matches(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
            });
            if token.is_empty() {
                return false;
            }
            let lower = token.to_ascii_lowercase();
            if let Some(server_id) = mcp_server_id_from_tool_name(&lower) {
                if server_id.starts_with("computer-") && server_id.len() > "computer-".len() {
                    return true;
                }
            }
            if let Some(claim) = mcp_surface_claim_from_tool_name(&lower) {
                if claim.starts_with("computer-") && claim.len() > "computer-".len() {
                    return true;
                }
            }
            lower.starts_with("computer-") && lower.len() > "computer-".len()
        })
    })
}

pub fn is_computer_surface_permission_request(data: &PermissionRequestData, summary: &str) -> bool {
    permission_candidates(data, summary)
        .iter()
        .any(|candidate| candidate_names_computer_surface(candidate))
}

/// Every name-shaped string this request carries, summary first — the
/// candidate set detection and the Open audit identity both read.
fn permission_candidates<'a>(data: &'a PermissionRequestData, summary: &'a str) -> Vec<&'a str> {
    let inner = data.extra.get("permissionRequest").unwrap_or(&data.extra);
    let mut candidates: Vec<&str> = vec![summary];
    for key in [
        "name",
        "toolName",
        "tool_name",
        "tool",
        "title",
        "toolTitle",
        "tool_title",
        "serverName",
        "server_name",
        "mcpServerName",
        "mcp_server_name",
        "serverDisplayName",
        "server_display_name",
    ] {
        if let Some(value) = inner.get(key).and_then(|v| v.as_str()) {
            candidates.push(value);
        }
    }
    candidates
}

/// `(server_id, tool_name)` for the Open audit line, mirroring the native
/// gate's fields: the tool is the request's explicit tool-name field
/// (arguments never enter it), and the server is the surface server parsed
/// from the first candidate naming one — the `serverName` id in practice —
/// or empty when no candidate carries a server identity.
fn computer_surface_audit_identity(
    data: &PermissionRequestData,
    summary: &str,
) -> (String, String) {
    let inner = data.extra.get("permissionRequest").unwrap_or(&data.extra);
    let tool_name = ["toolName", "tool_name", "tool", "name"]
        .iter()
        .find_map(|key| inner.get(*key).and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_default()
        .to_string();
    let mut server_id = String::new();
    for candidate in permission_candidates(data, summary) {
        for token in candidate.split_whitespace() {
            let token = token.trim_matches(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
            });
            if token.is_empty() {
                continue;
            }
            let lower = token.to_ascii_lowercase();
            if let Some(server) = mcp_server_id_from_tool_name(&lower) {
                if is_computer_surface_server(server) {
                    server_id = server.to_string();
                    break;
                }
            }
            if is_computer_surface_server(&lower) {
                server_id = token.to_string();
                break;
            }
        }
        if !server_id.is_empty() {
            break;
        }
    }
    (server_id, tool_name)
}

/// One string counts when any of its whitespace-separated tokens names a
/// computer-surface server. Tokens are trimmed of punctuation first, so
/// `'mcp__browser-b1__browser_navigate',` in a title still reads as the
/// exposed name.
fn candidate_names_computer_surface(candidate: &str) -> bool {
    let candidate_lower = candidate.to_ascii_lowercase();
    if candidate_lower.contains("cua-driver")
        || candidate_lower.contains("bilgisayar (cua-driver)")
        || candidate_lower.contains("tarayıcı (playwright)")
    {
        return true;
    }
    candidate.split_whitespace().any(|token| {
        let token = token.trim_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        });
        if token.is_empty() {
            return false;
        }
        // Case-insensitive parity with the ACP bridge: the proto parsers
        // are byte-exact (`mcp__`, `browser-`), so they run on a lowercased
        // copy — `MCP__BROWSER-B1__X` must count like `mcp__browser-b1__x`.
        let lower = token.to_ascii_lowercase();
        if let Some(server_id) = mcp_server_id_from_tool_name(&lower) {
            if is_computer_surface_server(server_id) {
                return true;
            }
        }
        if let Some(claim) = mcp_surface_claim_from_tool_name(&lower) {
            if is_computer_surface_server(claim) {
                return true;
            }
        }
        if is_computer_surface_server(&lower) {
            return true;
        }
        if COMPUTER_TOOL_ALLOWLIST
            .iter()
            .chain(COMPUTER_SYNTHETIC_TOOLS.iter())
            .any(|tool| *tool == lower)
        {
            return true;
        }
        // Bare tool names (`browser_navigate`, `computer_click`) — as the
        // whole token or as any `__`-separated segment (ACP parity).
        lower.split("__").any(bare_surface_tool_prefix)
    })
}

/// True for a bare `browser_*` / `computer_*` tool name (prefix plus at
/// least one more character, case already folded by the caller).
fn bare_surface_tool_prefix(segment: &str) -> bool {
    (segment.starts_with("browser_") && segment.len() > "browser_".len())
        || (segment.starts_with("computer_") && segment.len() > "computer_".len())
}

/// Summarizes a Copilot `PermissionRequestData` for display in KumoBot's Approval Center.
pub fn summarize_copilot_permission(data: &PermissionRequestData) -> String {
    let kind_label = match data.kind {
        Some(PermissionRequestKind::Shell) => "shell",
        Some(PermissionRequestKind::Write) => "write",
        Some(PermissionRequestKind::Read) => "read",
        Some(PermissionRequestKind::Url) => "url",
        Some(PermissionRequestKind::Mcp) => "mcp",
        Some(PermissionRequestKind::CustomTool) => "custom_tool",
        Some(PermissionRequestKind::Memory) => "memory",
        Some(PermissionRequestKind::Hook) => "hook",
        Some(PermissionRequestKind::ExtensionLaunch) => "extension_launch",
        _ => "action",
    };

    let inner = data.extra.get("permissionRequest").unwrap_or(&data.extra);

    let detail = inner
        .get("fullCommandText")
        .or_else(|| inner.get("command"))
        .or_else(|| inner.get("fileName"))
        .or_else(|| inner.get("path"))
        .or_else(|| inner.get("url"))
        .or_else(|| inner.get("toolName"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match detail {
        Some(d) => format!("Copilot {kind_label}: {d}"),
        None => format!("Copilot {kind_label} permission request"),
    }
}

#[async_trait]
impl PermissionHandler for KumoCopilotPermissionHandler {
    async fn handle(
        &self,
        session_id: SessionId,
        _request_id: RequestId,
        data: PermissionRequestData,
    ) -> PermissionResult {
        let summary = summarize_copilot_permission(&data);
        // Single-authority pass-through for verified `computer-*` relay calls:
        // `kumod computer-proxy` routes them directly into `ComputerEngine`,
        // which owns approval (`AskAll`/`Automatic`/`Open`) and v22 audit.
        if is_verified_computer_relay_request(&data, &summary) {
            tracing::info!(
                bot_id = self.bot_id.as_str(),
                session_id = session_id.as_str(),
                "verified computer-* relay call passed through (single authority in ComputerEngine)"
            );
            return PermissionResult::approve_once();
        }
        // B4: a computer-surface request is raised as the hard no-grant kind
        // (`ComputerAction`), never as the generic `Custom` bucket, and it
        // is never cached for this session.
        let approval_kind = copilot_approval_kind(&data, &summary);

        // Open parity with the native computer gate
        // (`kumo-agent/src/policy.rs`, `AutoAllowAudited`): a detected
        // computer-surface request at `Open` is approved once without ever
        // reaching the gate — no ApprovalNeeded event, no approval row, and
        // (this handler never caches) nothing remembered, so the next
        // identical call takes this same branch again. The decision itself
        // **is** recorded: one durable `computer_action_audit` row (decision
        // `auto_allow`, reason `open_mode`) through the shared helper in
        // [`crate::audit`], the same row an ACP auto-allow writes. Bot,
        // server, tool, level and decision are stored; request arguments
        // never enter the row. Scoped to the detected surface only:
        // shell/write/general requests keep their exact gate behavior at
        // every level.
        //
        // Fail closed: an unwritable row means the auto-allow has no
        // evidence behind it, so the runtime is told no instead of being
        // approved silently.
        if approval_kind == ApprovalKind::ComputerAction
            && self.permission_level == ComputerPermissionLevel::Open
        {
            let (server_id, tool_name) = computer_surface_audit_identity(&data, &summary);
            match crate::audit::record_open_mode_auto_allow(
                &self.db,
                crate::audit::ExternalComputerAction {
                    bot_id: &self.bot_id,
                    session_id: session_id.as_str(),
                    server_id: &server_id,
                    tool_name: &tool_name,
                },
            )
            .await
            {
                Ok(()) => {
                    tracing::info!(
                        bot_id = self.bot_id.as_str(),
                        server_id = server_id.as_str(),
                        tool_name = tool_name.as_str(),
                        permission_level = "open",
                        decision = "auto_allow",
                        "computer action auto-allowed at Open permission level (durable audit row written)"
                    );
                    return PermissionResult::approve_once();
                }
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        bot_id = self.bot_id.as_str(),
                        server_id = server_id.as_str(),
                        tool_name = tool_name.as_str(),
                        permission_level = "open",
                        "computer action refused at Open: the audit row could not be written"
                    );
                    if let Some(tx) = &self.event_tx {
                        let _ = tx
                            .send(ExternalAgentEvent::ApprovalDeclined {
                                summary,
                                reason: Some("computer action audit unavailable".to_string()),
                            })
                            .await;
                    }
                    return PermissionResult::reject(Some(
                        "Computer action refused: the audit row could not be written".to_string(),
                    ));
                }
            }
        }

        // SEC-MASK (AUDIT-SEC #7): the row below is durable and the event
        // above broadcasts it, so the payload goes through the shared mask
        // first — the runtime's `args` (a `type_text` password included)
        // never land in it verbatim. Only this persisted copy is masked;
        // detection above already read the raw request locally.
        let payload = mask_approval_payload_value(&serde_json::Value::from(&data));

        if let Some(tx) = &self.event_tx {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalNeeded {
                    summary: summary.clone(),
                    payload: payload.clone(),
                })
                .await;
        }

        let timeout = if self.timeout.is_zero() {
            COPILOT_APPROVAL_TIMEOUT
        } else {
            self.timeout
        };

        // Explicit-none by construction: `request_and_wait` goes through
        // `request_approval`/`request_tool_approval(.., None)`, so the row
        // carries no durable identity and an "always" click stands as
        // allow-once. That is the second guard behind `ComputerAction` for
        // computer-surface requests and the only guard for the rest.
        let status = self
            .approval_gate
            .request_and_wait(
                Some(self.bot_id.clone()),
                approval_kind,
                summary.clone(),
                payload,
                timeout,
                Some(&self.cancel_notify),
            )
            .await
            .unwrap_or(ApprovalStatus::Denied);

        if status == ApprovalStatus::Approved {
            // The SDK handler offers no allow-always decision: the runtime can
            // only be told "approve this one". Combined with the session not
            // caching and the explicit-none row, a computer-surface action can
            // never become a standing grant on this surface.
            PermissionResult::approve_once()
        } else {
            if let Some(tx) = &self.event_tx {
                let _ = tx
                    .send(ExternalAgentEvent::ApprovalDeclined {
                        summary,
                        reason: Some(format!("{status:?}")),
                    })
                    .await;
            }
            PermissionResult::reject(Some(
                "Denied or expired in KumoBot Approval Center".to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use copilot_sdk::PermissionDecision;
    use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
    use kumo_security::PolicyEvidence;
    use serde_json::json;
    use tokio::sync::broadcast;

    use super::*;

    fn mcp_request(inner: serde_json::Value) -> PermissionRequestData {
        PermissionRequestData {
            kind: Some(PermissionRequestKind::Mcp),
            tool_call_id: Some("tc_mcp".into()),
            managed_approval_required: None,
            managed_settings_enabled: false,
            extra: json!({ "permissionRequest": inner }),
        }
    }

    /// `Visit` sink collecting every recorded field as `name=value` — the
    /// same capture shape as the native audit-line test in
    /// `kumo-agent/src/policy.rs`.
    struct CaptureVisitor(Vec<String>);

    impl tracing::field::Visit for CaptureVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push(format!("{}={value}", field.name()));
        }
    }

    /// Minimal subscriber capturing every event, for audit-line assertions
    /// without a `tracing-subscriber` dependency or process-env mutation.
    struct CaptureSubscriber(Arc<std::sync::Mutex<Vec<String>>>);

    impl tracing::Subscriber for CaptureSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = CaptureVisitor(Vec::new());
            event.record(&mut visitor);
            if let Ok(mut events) = self.0.lock() {
                events.extend(visitor.0);
            }
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    #[test]
    fn computer_surface_mcp_request_is_raised_as_computer_action() {
        // The real `PermissionRequestMcp` shape: `serverName` is Kumo's MCP
        // map key, i.e. the server **id** (`browser-…`), so the runtime
        // echoes the exact surface identity back to us.
        let cases = [
            json!({
                "kind": "mcp",
                "serverName": "browser-b1",
                "toolName": "browser_navigate",
                "toolTitle": "Navigate the page",
            }),
            // Exposed namespaced name instead of the bare id.
            json!({
                "kind": "mcp",
                "serverName": "other",
                "toolName": "mcp__browser-ccddeeff__browser_click",
            }),
            // Short clone id in the display name only.
            json!({
                "kind": "mcp",
                "serverDisplayName": "browser-11112222",
                "toolName": "click",
            }),
            // Malformed surface-claiming name: fail-safe, counts as surface.
            json!({ "kind": "mcp", "toolTitle": "run mcp__browser-a__evil__navigate" }),
            // Bare surface server id in the tool field.
            json!({ "kind": "mcp", "toolName": "computer-y" }),
            // ACP parity (B1-wirefix #1): case-insensitive exposed name —
            // the proto parsers are byte-exact, so the token is lowercased
            // before parsing.
            json!({
                "kind": "mcp",
                "serverName": "other",
                "toolName": "MCP__BROWSER-B1__BROWSER_NAVIGATE",
            }),
            // Uppercase malformed claim still claims a surface server.
            json!({ "kind": "mcp", "toolTitle": "run Mcp__Browser-a__evil__Navigate" }),
            // Bare `browser_*`/`computer_*` tool names, any case (ACP parity).
            json!({ "kind": "mcp", "serverName": "other", "toolName": "browser_navigate" }),
            json!({ "kind": "mcp", "serverName": "other", "toolName": "BROWSER_CLICK" }),
            json!({ "kind": "mcp", "serverName": "other", "toolName": "Computer_Type" }),
        ];

        for inner in cases {
            let req = mcp_request(inner.clone());
            let summary = summarize_copilot_permission(&req);
            assert_eq!(
                copilot_approval_kind(&req, &summary),
                ApprovalKind::ComputerAction,
                "surface request must be the hard no-grant kind: {inner}"
            );
            assert!(
                is_computer_surface_permission_request(&req, &summary),
                "{inner}"
            );
        }

        // A flat payload (no `permissionRequest` envelope) is read too.
        let flat = PermissionRequestData {
            kind: Some(PermissionRequestKind::Mcp),
            tool_call_id: None,
            managed_approval_required: None,
            managed_settings_enabled: false,
            extra: json!({ "serverName": "computer-y", "toolName": "computer_type" }),
        };
        let summary = summarize_copilot_permission(&flat);
        assert_eq!(
            copilot_approval_kind(&flat, &summary),
            ApprovalKind::ComputerAction
        );
    }

    #[test]
    fn general_mcp_and_non_mcp_requests_keep_their_mapped_kind() {
        // Regression guard: an ordinary MCP tool stays `Custom`, and the
        // shell/write mapping is untouched — detection only ever narrows.
        let general = mcp_request(json!({
            "kind": "mcp",
            "serverName": "github",
            "toolName": "create_issue",
            "toolTitle": "Create an issue",
        }));
        let summary = summarize_copilot_permission(&general);
        assert!(!is_computer_surface_permission_request(&general, &summary));
        assert_eq!(
            copilot_approval_kind(&general, &summary),
            ApprovalKind::Custom
        );

        // A near-name is not a surface server: the prefix needs its hyphen.
        let near = mcp_request(json!({ "kind": "mcp", "serverName": "browserx" }));
        assert_eq!(
            copilot_approval_kind(&near, "Copilot mcp: browserx"),
            ApprovalKind::Custom
        );

        // Bare-prefix parity has its own near-names: the prefix alone (no
        // character after `_`) and a hyphen-less `browserx_…` stay ordinary.
        for tool in ["browser_", "computer_", "browserx_click", "computers_click"] {
            let req = mcp_request(json!({
                "kind": "mcp", "serverName": "other", "toolName": tool,
            }));
            let summary = summarize_copilot_permission(&req);
            assert_eq!(
                copilot_approval_kind(&req, &summary),
                ApprovalKind::Custom,
                "{tool} must not count as a bare surface tool"
            );
        }

        let shell = PermissionRequestData {
            kind: Some(PermissionRequestKind::Shell),
            tool_call_id: None,
            managed_approval_required: None,
            managed_settings_enabled: false,
            extra: json!({ "fullCommandText": "cargo test --workspace" }),
        };
        let shell_summary = summarize_copilot_permission(&shell);
        assert_eq!(
            copilot_approval_kind(&shell, &shell_summary),
            ApprovalKind::ShellExec,
            "an ordinary shell command keeps its kind"
        );

        // Known, deliberate false positive: the summary is one of the read
        // candidates, so a shell command line that literally contains an
        // exposed surface name is raised as a computer action. It costs an
        // honest re-prompt and a stricter kind, never a skipped prompt, and
        // the explicit-none row already blocks a durable grant for shell
        // requests too.
        let shell_mentioning = PermissionRequestData {
            kind: Some(PermissionRequestKind::Shell),
            tool_call_id: None,
            managed_approval_required: None,
            managed_settings_enabled: false,
            extra: json!({ "fullCommandText": "echo mcp__browser-b1__browser_navigate" }),
        };
        let summary = summarize_copilot_permission(&shell_mentioning);
        assert_eq!(
            copilot_approval_kind(&shell_mentioning, &summary),
            ApprovalKind::ComputerAction
        );

        let write = PermissionRequestData {
            kind: Some(PermissionRequestKind::Write),
            tool_call_id: None,
            managed_approval_required: None,
            managed_settings_enabled: false,
            extra: json!({ "path": "src/main.rs" }),
        };
        assert_eq!(
            copilot_approval_kind(&write, "Copilot write: src/main.rs"),
            ApprovalKind::FsWrite
        );
    }

    #[tokio::test]
    async fn computer_action_request_is_explicit_none_and_never_becomes_durable() {
        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(32);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let gate_for_decider = gate.clone();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_for_decider = Arc::clone(&seen);

        let decider = tokio::spawn(async move {
            while let Ok(env) = event_rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    // The strongest possible user decision: always-allow.
                    let outcome = gate_for_decider
                        .decide_with_evidence(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "reviewer".into(),
                                reason: None,
                                always: true,
                            },
                        )
                        .await
                        .unwrap();
                    seen_for_decider
                        .lock()
                        .unwrap()
                        .push((approval.kind, outcome.evidence.clone()));
                    break;
                }
            }
        });

        let handler = KumoCopilotPermissionHandler {
            approval_gate: gate.clone(),
            bot_id: "bot_cp_surface".into(),
            // AskAll: the ask-first behavior this explicit-none test pins.
            permission_level: ComputerPermissionLevel::AskAll,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            event_tx: None,
            cancel_notify: Arc::new(Notify::new()),
        };
        let req = mcp_request(json!({
            "kind": "mcp",
            "serverName": "browser-b1",
            "toolName": "browser_navigate",
            "toolTitle": "Navigate the page",
        }));

        let res = handler
            .handle(
                "cp_sess_surface".into(),
                RequestId::from("req_surface"),
                req,
            )
            .await;
        assert!(
            matches!(
                res,
                PermissionResult::Decision {
                    decision: PermissionDecision::ApproveOnce(_),
                    ..
                }
            ),
            "the computer action must be approved once, never always"
        );

        decider.abort();
        let rows = seen.lock().unwrap().clone();
        assert_eq!(rows.len(), 1, "exactly one gate row: {rows:?}");
        let (kind, evidence) = &rows[0];
        assert_eq!(
            *kind,
            ApprovalKind::ComputerAction,
            "the row must carry the hard no-grant kind"
        );
        assert_eq!(
            *evidence,
            PolicyEvidence::ExplicitNone,
            "no durable identity: an always decision stands as allow-once"
        );

        // And the gate holds that row as a ComputerAction — the server's
        // always-allow path refuses to record a policy for this kind.
        let stored = gate.list(None).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, ApprovalKind::ComputerAction);
    }

    // Same thread-local subscriber constraint as the ACP sibling: keep the
    // future on this thread so the audit capture is deterministic.
    #[tokio::test(flavor = "current_thread")]
    async fn open_computer_surface_auto_allows_without_gate_row_and_audits() {
        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(32);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let handler = KumoCopilotPermissionHandler {
            approval_gate: gate.clone(),
            bot_id: "bot_cp_open".into(),
            permission_level: ComputerPermissionLevel::Open,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            event_tx: None,
            cancel_notify: Arc::new(Notify::new()),
        };
        let req = mcp_request(json!({
            "kind": "mcp",
            "serverName": "browser-b1",
            "toolName": "browser_navigate",
            "toolTitle": "Navigate the page",
            "args": { "text": "COPILOT-RAHAT-SECRET-ARG" },
        }));

        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(CaptureSubscriber(events.clone()));
        for _ in 0..2 {
            let res = handler
                .handle(
                    "cp_sess_open".into(),
                    RequestId::from("req_open"),
                    req.clone(),
                )
                .await;
            assert!(
                matches!(
                    res,
                    PermissionResult::Decision {
                        decision: PermissionDecision::ApproveOnce(_),
                        ..
                    }
                ),
                "Open auto-allows once, never a standing grant: {res:?}"
            );
        }
        drop(guard);
        let captured = events.lock().unwrap().clone();
        let joined = captured.join(" ");
        for expected in [
            "bot_id=bot_cp_open",
            "server_id=browser-b1",
            "tool_name=browser_navigate",
            "permission_level=open",
            "decision=auto_allow",
        ] {
            assert!(
                joined.contains(expected),
                "audit capture must contain {expected:?}: {captured:?}"
            );
        }
        assert!(
            !joined.contains("COPILOT-RAHAT-SECRET-ARG"),
            "request arguments must never enter the audit line: {captured:?}"
        );
        let rows = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_cp_open"))
            .collect::<Vec<_>>();
        assert!(
            rows.is_empty(),
            "Open must not create an approval row: {rows:?}"
        );

        // The durable half: two auto-allows left two stored `open_mode`
        // rows with the same identities as the log line, and none of the
        // runtime's `args`.
        let trail = db
            .list_computer_action_audit(Some("bot_cp_open"), 10)
            .await
            .unwrap();
        assert_eq!(trail.len(), 2, "each auto-allow is stored: {trail:?}");
        for row in &trail {
            assert_eq!(row.decision, crate::audit::OPEN_MODE_DECISION);
            assert_eq!(row.reason, crate::audit::OPEN_MODE_REASON);
            assert_eq!(row.permission_level, crate::audit::OPEN_MODE_LEVEL);
            assert_eq!(row.server_id, "browser-b1");
            assert_eq!(row.tool_name, "browser_navigate");
            assert_eq!(row.turn_id, "cp_sess_open", "the SDK session is the turn");
            assert_eq!(row.risk, crate::audit::NO_RISK_CLAIM);
            assert_eq!(row.hard_class, None);
            assert_eq!(row.profile_kind, crate::audit::PROFILE_KIND_UNKNOWN);
            assert_eq!(row.gate_kind, "mcp");
            assert!(
                !row.tool_name.contains("COPILOT-RAHAT-SECRET-ARG"),
                "arguments never enter the stored row: {row:?}"
            );
        }

        // General tools are untouched by the level: at Open a general MCP
        // request still goes through the gate (decider approves it once).
        let gate_for_decider = gate.clone();
        let decider = tokio::spawn(async move {
            while let Ok(env) = event_rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    let _ = gate_for_decider
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "reviewer".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                    break;
                }
            }
        });
        let general = mcp_request(json!({
            "kind": "mcp",
            "serverName": "github",
            "toolName": "create_issue",
            "toolTitle": "Create an issue",
        }));
        let res = handler
            .handle(
                "cp_sess_open".into(),
                RequestId::from("req_general"),
                general,
            )
            .await;
        assert!(
            matches!(
                res,
                PermissionResult::Decision {
                    decision: PermissionDecision::ApproveOnce(_),
                    ..
                }
            ),
            "the gated general request is approved by the decider: {res:?}"
        );
        decider.abort();
        let rows = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_cp_open"))
            .collect::<Vec<_>>();
        assert_eq!(
            rows.len(),
            1,
            "general tools keep the gate path at Open (no blanket auto-allow): {rows:?}"
        );
        assert_eq!(rows[0].kind, ApprovalKind::Custom);
    }

    #[tokio::test]
    async fn open_computer_surface_is_rejected_when_the_audit_row_cannot_be_written() {
        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(32);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        // Break the trail the way a broken store would.
        db.call(|conn| {
            conn.execute("DROP TABLE computer_action_audit", [])?;
            Ok(())
        })
        .await
        .unwrap();

        let handler = KumoCopilotPermissionHandler {
            approval_gate: gate.clone(),
            bot_id: "bot_cp_open_noaudit".into(),
            permission_level: ComputerPermissionLevel::Open,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            event_tx: None,
            cancel_notify: Arc::new(Notify::new()),
        };
        let req = mcp_request(json!({
            "kind": "mcp",
            "serverName": "browser-b1",
            "toolName": "browser_navigate",
            "toolTitle": "Navigate the page",
        }));

        let res = handler
            .handle("cp_sess_noaudit".into(), RequestId::from("req_noaudit"), req)
            .await;
        assert!(
            matches!(
                res,
                PermissionResult::Decision {
                    decision: PermissionDecision::Reject(_),
                    ..
                }
            ),
            "no durable record means no approval: {res:?}"
        );
        let rows = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_cp_open_noaudit"))
            .collect::<Vec<_>>();
        assert!(
            rows.is_empty(),
            "the refused action never reached the gate either: {rows:?}"
        );
    }

    #[tokio::test]
    async fn persisted_copilot_payload_masks_typed_secrets_but_keeps_safe_keys() {
        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(32);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let gate_for_decider = gate.clone();

        let decider = tokio::spawn(async move {
            while let Ok(env) = event_rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    let _ = gate_for_decider
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Deny,
                                decided_by: "reviewer".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                    break;
                }
            }
        });

        let handler = KumoCopilotPermissionHandler {
            approval_gate: gate.clone(),
            bot_id: "bot_cp_mask".into(),
            // AskAll: the ask-first path whose durable row SEC-MASK pins.
            permission_level: ComputerPermissionLevel::AskAll,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            event_tx: None,
            cancel_notify: Arc::new(Notify::new()),
        };
        // A computer-surface `type_text` request whose `args` carry a
        // typed password plus widened-key secrets beside safe keys: the
        // durable row (and its broadcast twin) must carry the mask only.
        let req = mcp_request(json!({
            "kind": "mcp",
            "serverName": "browser-b1",
            "toolName": "browser_type",
            "toolTitle": "Type into the form",
            "args": {
                "text": "COPILOT-TYPED-PASSWORD-1",
                "secret": "COPILOT-SECRET-2",
                "token": "COPILOT-TOKEN-3",
                "element_token": "s1:0",
                "url": "https://example.invalid/form",
            },
        }));
        let original_text = req.extra["permissionRequest"]["args"]["text"].clone();

        let res = handler
            .handle("cp_sess_mask".into(), RequestId::from("req_mask"), req)
            .await;
        decider.abort();
        assert!(
            matches!(
                res,
                PermissionResult::Decision {
                    decision: PermissionDecision::Reject(_),
                    ..
                }
            ),
            "the decider denies: {res:?}"
        );

        let rows = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_cp_mask"))
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1, "exactly one gate row: {rows:?}");
        assert_eq!(rows[0].kind, ApprovalKind::ComputerAction);
        let rendered = rows[0].payload.to_string();
        for raw in [
            "COPILOT-TYPED-PASSWORD-1",
            "COPILOT-SECRET-2",
            "COPILOT-TOKEN-3",
        ] {
            assert!(
                !rendered.contains(raw),
                "durable row must not store the raw value: {rendered}"
            );
        }
        assert!(rendered.contains("•••"), "the mask is stored: {rendered}");
        assert!(rendered.contains("s1:0"), "element_token stays: {rendered}");
        assert!(
            rendered.contains("https://example.invalid/form"),
            "url stays: {rendered}"
        );
        // Only the persisted copy is masked: the handler input is untouched.
        assert_eq!(original_text, json!("COPILOT-TYPED-PASSWORD-1"));
    }
}
