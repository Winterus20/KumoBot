use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use kumo_proto::{
    is_computer_surface_server, is_model_visible_computer_tool_for_flight,
    mask_approval_payload_value, mcp_server_id_from_tool_name, mcp_surface_claim_from_tool_name,
    ApprovalKind, ApprovalStatus, ComputerFlightConfig, ComputerPermissionLevel,
    COMPUTER_SYNTHETIC_TOOLS, COMPUTER_TOOL_ALLOWLIST,
};
use serde_json::{json, Value};
use tokio::sync::Notify;

use kumo_security::{ApprovalGate, ToolPolicyIdentity};

use tracing::{info, warn};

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
    /// The bot's computer permission level, captured when the ACP process
    /// was spawned (the persistent-client reuse path keeps the spawn-time
    /// value until the next fresh spawn). At `Open` a detected
    /// computer-surface request is auto-allowed once with a durable audit
    /// row — the native gate's `AutoAllowAudited` verdict
    /// (`kumo-agent/src/policy.rs`) — instead of prompting; `AskAll`
    /// keep the ask-first behavior. It never affects shell/file requests.
    pub permission_level: ComputerPermissionLevel,
    /// The bot's flight config, captured when the ACP process was spawned
    /// (same capture rule as `permission_level`; a change evicts the
    /// process, see `PersistentAcp::flight`). `Guide` withholds the
    /// mutating semantic tool, so a `computer_act` relay call is refused
    /// here as well instead of being passed through — the engine keeps the
    /// live authority and refuses on its own too, so this layer is the
    /// second line, never the only one.
    pub flight: Option<ComputerFlightConfig>,
    /// The store the `Open` audit row is written to. The external surface has
    /// no gate row to carry it, so the durable evidence is written here; when
    /// the write fails the action is denied rather than run unrecorded.
    pub db: kumo_store::Db,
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

    // Single-authority pass-through for verified semantic computer relay
    // calls: `kumod computer-proxy` routes these over Named Pipe directly
    // into `ComputerEngine`, which owns `AskAll`/`Automatic`/`Open`,
    // `HardClass`, tri-state `PasswordFlag`, the `Guide` flight refusal and
    // durable v22 audit. Passing through with `allow_once` (NEVER
    // `allow_always`) avoids duplicate approval cards and duplicate
    // `hard_class: None` audit rows. What counts as such a call is the
    // closed semantic name list (`verified_relay_call`), never a title verb
    // or a bare `computer-` id on its own.
    if let Some(relay) = verified_relay_call(tool_call, &title, &policy_tool, kind_str) {
        // Flight is captured in the spawn-time context; without one (no
        // gate at all) the engine's own live refusal is the only
        // authority, exactly as with `permission_level` above.
        let flight = perm_ctx.as_ref().and_then(|ctx| ctx.flight.as_ref());
        if !is_model_visible_computer_tool_for_flight(
            relay.flight_server_id(),
            relay.tool.canonical_name(),
            flight,
        ) {
            // `Guide` withholds `computer_act` from the model surface, so a
            // relay call that names it is refused here too: the agent must
            // not learn "allowed, then refused by the engine" as a retry
            // loop. Reads (`computer_find`/`computer_check`) and the
            // narration tool stay passed through.
            warn!(
                session_id = session_id.as_str(),
                tool = relay.tool.canonical_name(),
                server_id = relay.flight_server_id(),
                "semantic computer relay call refused: the bot's Guide flight withholds the mutating semantic tool"
            );
            if let Some(tx) = &event_tx {
                let _ = tx
                    .send(ExternalAgentEvent::ApprovalDeclined {
                        summary: title,
                        reason: Some(
                            "computer_act is withheld by the bot's Guide flight".to_string(),
                        ),
                    })
                    .await;
            }
            return choose_permission_outcome(&options, false, false, true);
        }
        info!(
            session_id = session_id.as_str(),
            tool = relay.tool.canonical_name(),
            server_id = relay.flight_server_id(),
            "verified semantic computer relay call passed through (single authority in ComputerEngine)"
        );
        return choose_permission_outcome(&options, true, false, true);
    }

    // Computer-surface requests (e.g. `browser-*`) are explicit-none here too,
    // and stricter: the session grant cache must never cover them, and at
    // `AskAll` every such action is re-asked at the gate (never auto-allowed
    // from an earlier click in this session) and raised as a `ComputerAction`,
    // the hard no-grant kind. At `Open` the native parity rule applies instead
    // (see the auto-allow branch below): no gate row and no cache entry, one
    // durable audit row.
    let computer_surface = is_computer_surface_permission(tool_call, &title, &policy_tool);
    let approval_kind = if computer_surface {
        ApprovalKind::ComputerAction
    } else {
        approval_kind
    };

    let Some(ctx) = perm_ctx else {
        if let Some(tx) = &event_tx {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalNeeded {
                    summary: title.clone(),
                    // SEC-MASK: the event consumer only displays the
                    // payload, and it crosses the same persistence
                    // boundary as the gate row — mask the copy here too,
                    // so no raw typed/credential argument escapes on this
                    // surface either (dispatch keeps `params` untouched).
                    payload: mask_approval_payload_value(tool_call),
                })
                .await;
            let _ = tx
                .send(ExternalAgentEvent::ApprovalDeclined {
                    summary: title,
                    reason: Some("approval gate unavailable".to_string()),
                })
                .await;
        }
        return choose_permission_outcome(&options, false, false, computer_surface);
    };

    // Open parity with the native computer gate
    // (`kumo-agent/src/policy.rs`, `AutoAllowAudited`): a detected
    // computer-surface request at `Open` is allowed once without ever
    // reaching the gate — no ApprovalNeeded event, no approval row, no
    // session-cache entry (explicit-none is preserved by construction:
    // nothing durable is granted, and the next identical call takes this
    // same branch again). The decision itself **is** recorded: one durable
    // `computer_action_audit` row (decision `auto_allow`, reason `open_mode`)
    // through the shared helper in [`crate::audit`], so this surface keeps
    // the same "what ran without asking me" answer the native gate keeps.
    // Bot, server, tool, level and decision are stored; request arguments
    // never enter the row. The adapter still only ever receives its own
    // `allow_once`/`allow` option — `allow_always` stays excluded on the
    // surface. This branch is scoped to the detected surface only:
    // shell/file requests below keep their exact existing gate/cache
    // behavior at every level.
    //
    // Fail closed: a row that could not be written means the auto-allow has
    // no evidence behind it, so the request is refused (the same parity of
    // the native gate's `audit_unavailable_denial`) instead of running
    // silently.
    if computer_surface && ctx.permission_level == ComputerPermissionLevel::Open {
        let audit_tool = permission_display_tool_name(tool_call, &policy_tool, &title)
            .unwrap_or_else(|| policy_tool.clone());
        let audit_server = computer_surface_server_id(tool_call, &title, &policy_tool, &audit_tool);
        match crate::audit::record_open_mode_auto_allow(
            &ctx.db,
            crate::audit::ExternalComputerAction {
                bot_id: &ctx.bot_id,
                session_id: &session_id,
                server_id: &audit_server,
                tool_name: &audit_tool,
            },
        )
        .await
        {
            Ok(()) => {
                info!(
                    bot_id = ctx.bot_id.as_str(),
                    server_id = audit_server.as_str(),
                    tool_name = audit_tool.as_str(),
                    permission_level = "open",
                    decision = "auto_allow",
                    "computer action auto-allowed at Open permission level (durable audit row written)"
                );
                return choose_permission_outcome(&options, true, false, computer_surface);
            }
            Err(error) => {
                // The action is not run: no durable record means no auto-allow.
                warn!(
                    error = %error,
                    bot_id = ctx.bot_id.as_str(),
                    server_id = audit_server.as_str(),
                    tool_name = audit_tool.as_str(),
                    permission_level = "open",
                    "computer action refused at Open: the audit row could not be written"
                );
                if let Some(tx) = &event_tx {
                    let _ = tx
                        .send(ExternalAgentEvent::ApprovalDeclined {
                            summary: title,
                            reason: Some("computer action audit unavailable".to_string()),
                        })
                        .await;
                }
                return choose_permission_outcome(&options, false, false, computer_surface);
            }
        }
    }

    // Fast path: this exact action (bot + ACP session + kind + title) was
    // already allowed in this process, so the gate is skipped entirely (no
    // ApprovalNeeded event, no prompt, no DB write). Computer-surface
    // requests never take this path (`computer_surface` above): at
    // At `AskAll` each one is asked again; at `Open` the branch above
    // already returned.
    let grant_key = session_grant_key(&ctx.bot_id, &session_id, &policy_tool, &title);
    if !computer_surface
        && session_allow_cache()
            .lock()
            .map(|cache| cache.contains(&grant_key))
            .unwrap_or(false)
    {
        return choose_permission_outcome(&options, true, true, false);
    }

    if let Some(tx) = &event_tx {
        let _ = tx
            .send(ExternalAgentEvent::ApprovalNeeded {
                summary: title.clone(),
                // SEC-MASK: same display-only copy as the no-context
                // branch above — masked before it crosses toward any
                // persistence.
                payload: mask_approval_payload_value(tool_call),
            })
            .await;
    }

    // The approval card headlines a ComputerAction only from top-level
    // `tool`/`target` payload keys (allowlisted, identifier-shaped `tool`
    // only); the ACP params nest the name under `toolCall`, so lift an
    // identifier-like explicit tool name to the top level here. The card
    // itself is unchanged, and no prose title ever rides the `tool` slot.
    //
    // SEC-MASK (AUDIT-SEC #7): the row below is durable and broadcast, so
    // the payload goes through the shared mask first — the adapter's
    // `rawInput` arguments (a `type_text` password included) never land
    // in it verbatim. Only this persisted copy is masked; `params`
    // itself, which the dispatch reads, is left untouched.
    let mut payload = mask_approval_payload_value(&params);
    if computer_surface {
        if let Some(tool_name) = permission_display_tool_name(tool_call, &policy_tool, &title) {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("tool".to_string(), Value::String(tool_name));
            }
        }
    }

    let status = request_tool_approval_and_wait(
        &ctx.approval_gate,
        Some(ctx.bot_id.clone()),
        approval_kind,
        title.clone(),
        payload,
        ctx.timeout,
        cancel_notify,
        // Explicit-none: the external agent controls the payload, so it can
        // never carry a trusted tool identity. An always decision stands as
        // allow-once and records nothing durable.
        None,
    )
    .await;
    let approved = status == ApprovalStatus::Approved;
    if !approved {
        if let Some(tx) = &event_tx {
            let _ = tx
                .send(ExternalAgentEvent::ApprovalDeclined {
                    summary: title,
                    reason: Some(format!("{status:?}")),
                })
                .await;
        }
    }

    // The adapter's own allow_always option is honored so it stops asking;
    // its scope is this ACP session at most, and our in-memory memory covers
    // the repeats it still raises. The database is never touched.
    // Computer-surface actions never take the always option and are never
    // inserted into the session cache: the next identical call asks again
    // (at `Open` it never reaches this far — the audited branch above
    // returns first, likewise without touching the cache).
    let prefer_always = approved && !computer_surface && has_allow_always_option(&options);
    if approved && !computer_surface {
        if let Ok(mut cache) = session_allow_cache().lock() {
            cache.insert(grant_key);
        }
    }
    choose_permission_outcome(&options, approved, prefer_always, computer_surface)
}

/// Whether this permission request is a verified semantic computer relay
/// call — the single-authority pass-through set.
///
/// The shared rule (the four semantic model-surface names, the registered
/// `computer-<id>` relay id and the shapes a real adapter sends) lives in
/// [`crate::relay`], so the ACP and Copilot bridges cannot disagree about
/// it. This wrapper owns only the ACP shape answer: the candidate strings a
/// `session/request_permission` payload carries, and the adapter-local kind
/// exclusion.
///
/// An adapter-local action kind (`execute`/`edit`/`write`/…) is never a
/// relay call: such a request claims an action the adapter itself would run
/// and the relay/engine never sees it, so a semantic name on it is a lie
/// about which surface acts and must keep the ordinary gate path.
fn verified_relay_call(
    tool_call: &Value,
    title: &str,
    policy_tool: &str,
    kind_str: &str,
) -> Option<crate::relay::VerifiedRelayCall> {
    if adapter_local_action_kind(kind_str) {
        return None;
    }
    let candidates = permission_request_candidates(tool_call, title, policy_tool);
    crate::relay::verified_relay_call(&candidates)
}

/// Every name-shaped string the request carries, policy identity and title
/// included — the candidate set the relay and surface checks both read.
fn permission_request_candidates<'a>(
    tool_call: &'a Value,
    title: &'a str,
    policy_tool: &'a str,
) -> Vec<&'a str> {
    let mut candidates: Vec<&str> = vec![policy_tool, title];
    for key in ["name", "toolName", "tool_name", "tool"] {
        if let Some(value) = tool_call.get(key).and_then(Value::as_str) {
            candidates.push(value);
        }
    }
    candidates
}

/// Whether the ACP tool kind means the adapter performs the action itself
/// (a shell/terminal run, or a filesystem write). A computer relay call is
/// an MCP call the engine executes, so it never carries one of these; a
/// request that does is claiming a local action and keeps the ordinary
/// gate path no matter what it is named.
fn adapter_local_action_kind(kind_str: &str) -> bool {
    matches!(
        kind_str.trim().to_ascii_lowercase().as_str(),
        "execute" | "terminal" | "edit" | "write" | "delete" | "move"
    )
}

/// Whether this permission request names a computer-surface tool.
///
/// ACP permission params carry no trusted server identity, so the check
/// reads every name-shaped string the request does carry: the explicit
/// tool-name fields, the session-cache policy identity, and the title's
/// whitespace-separated tokens. A token counts when it is a well-formed
/// exposed MCP name on a `browser-`/`computer-` server
/// ([`mcp_server_id_from_tool_name`]), a malformed name still claiming such
/// a server ([`mcp_surface_claim_from_tool_name`], fail-safe: re-ask
/// instead of trusting the cache), a bare surface server id, or a bare
/// `browser_*`/`computer_*` tool name. All prefix comparisons are
/// case-insensitive (a hostile adapter may shout `BROWSER_NAVIGATE`).
/// String leaves under `rawInput`/`content` are scanned for the same
/// identities. Detection only ever downgrades trust (at `AskAll`:
/// re-prompt as `ComputerAction`; at `Open`: audited `allow_once` with no
/// gate row — but never a cache entry and never `allow_always` at any
/// level), so a false positive costs a prompt (or, at `Open`, one audited
/// auto-allow) and every rule here fails toward asking.
///
/// Residual limit, honestly: an adapter that labels a computer action with
/// an innocuous name **and** title (tool `run`, title `Open the thing`, no
/// identity anywhere in `rawInput`/`content`) is still missed. Such a
/// request is not auto-allowed silently — it still goes through the
/// explicit-none gate prompt on first ask — but it is raised as a generic
/// kind, may take the session cache, and may honor `allow_always`. No
/// title/name heuristic can prove that negative; this layer only shrinks
/// the miss set.
fn is_computer_surface_permission(tool_call: &Value, title: &str, policy_tool: &str) -> bool {
    let mut tool_candidates: Vec<&str> = vec![policy_tool];
    for key in ["name", "toolName", "tool_name", "tool"] {
        if let Some(value) = tool_call.get(key).and_then(Value::as_str) {
            tool_candidates.push(value);
        }
    }
    if tool_candidates
        .iter()
        .any(|candidate| candidate_is_computer_surface_with_bare_tools(candidate))
    {
        return true;
    }
    if candidate_is_computer_surface(title) || title_has_mcp_bare_computer_tool(title) {
        return true;
    }
    for key in ["rawInput", "raw_input", "content"] {
        if let Some(value) = tool_call.get(key) {
            if value_contains_surface_identity(value, 0) {
                return true;
            }
        }
    }
    false
}

fn candidate_is_computer_surface_with_bare_tools(candidate: &str) -> bool {
    if candidate_is_computer_surface(candidate) {
        return true;
    }
    candidate.split_whitespace().any(|token| {
        let token = token.trim_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        });
        if token.is_empty() {
            return false;
        }
        let lower = token.to_ascii_lowercase();
        COMPUTER_TOOL_ALLOWLIST
            .iter()
            .chain(COMPUTER_SYNTHETIC_TOOLS.iter())
            .any(|tool| *tool == lower)
    })
}

fn candidate_is_computer_surface(candidate: &str) -> bool {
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
        // Case-insensitive on purpose: the proto parsers are byte-exact, so
        // they run on a lowercased copy — `MCP__BROWSER-B1__X` must not slip
        // past `mcp__browser-b1__x`.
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
        // Bare tool names (`browser_navigate`, `computer_click`) — as the
        // whole token or as any `__`-separated segment, so a bare name
        // riding a general server prefix still counts.
        lower.split("__").any(bare_surface_tool_prefix)
    })
}

/// Bare driver tool name embedded in an adapter `title`, matched strictly so
/// English prose verbs (`"Click the save button"`, `"Navigate to..."`) never
/// trigger false positives while `"MCP Tool get_window_state"` / `"MCP Tool click"`
/// still route to the computer-surface isolation rules.
fn title_has_mcp_bare_computer_tool(title: &str) -> bool {
    let is_mcp_tool_title = title.to_ascii_lowercase().starts_with("mcp tool ");
    title.split_whitespace().any(|token| {
        let token = token.trim_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        });
        if token.is_empty() {
            return false;
        }
        let lower = token.to_ascii_lowercase();
        if !is_mcp_tool_title && !lower.contains('_') {
            return false;
        }
        COMPUTER_TOOL_ALLOWLIST
            .iter()
            .chain(COMPUTER_SYNTHETIC_TOOLS.iter())
            .any(|tool| *tool == lower)
    })
}

/// True for a bare `browser_*` / `computer_*` tool name (prefix plus at
/// least one more character, case already folded by the caller).
fn bare_surface_tool_prefix(segment: &str) -> bool {
    (segment.starts_with("browser_") && segment.len() > "browser_".len())
        || (segment.starts_with("computer_") && segment.len() > "computer_".len())
}

/// Whether any string leaf under `value` names a computer surface. Only
/// identities count here (names/prefixes), not title verbs: file content
/// or raw arguments that merely mention `click` stay ordinary requests.
fn value_contains_surface_identity(value: &Value, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    match value {
        Value::String(text) => candidate_is_computer_surface(text),
        Value::Array(items) => items
            .iter()
            .any(|item| value_contains_surface_identity(item, depth + 1)),
        Value::Object(map) => map
            .values()
            .any(|item| value_contains_surface_identity(item, depth + 1)),
        _ => false,
    }
}

/// Tool identifier for the approval-card `tool` payload field: the first
/// identifier-shaped explicit name field, else a title token that is
/// itself a surface name, else the policy identity when it names a
/// surface. Prose is never returned — the card rejects it anyway, and an
/// absent field keeps the generic headline instead of inventing a name.
fn permission_display_tool_name(
    tool_call: &Value,
    policy_tool: &str,
    title: &str,
) -> Option<String> {
    fn identifier_like(text: &str) -> bool {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
    }
    for key in ["name", "toolName", "tool_name", "tool"] {
        if let Some(value) = tool_call
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| identifier_like(value))
        {
            return Some(value.to_string());
        }
    }
    for token in title.split_whitespace() {
        let token = token.trim_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        });
        if identifier_like(token) && candidate_is_computer_surface(token) {
            return Some(token.to_string());
        }
    }
    if identifier_like(policy_tool) && candidate_is_computer_surface(policy_tool) {
        return Some(policy_tool.to_string());
    }
    None
}

/// Computer-surface server id for the Open audit line: the server parsed
/// from the first candidate naming one (the audit tool first, then the
/// policy identity, title and explicit name fields), or a bare surface
/// server id token. Empty when no candidate carries a server identity —
/// the audit field stays present but honest about the miss, mirroring the
/// native line's empty fallback for an unattributed name.
fn computer_surface_server_id(
    tool_call: &Value,
    title: &str,
    policy_tool: &str,
    audit_tool: &str,
) -> String {
    let mut candidates: Vec<&str> = vec![audit_tool, policy_tool, title];
    for key in ["name", "toolName", "tool_name", "tool"] {
        if let Some(value) = tool_call.get(key).and_then(Value::as_str) {
            candidates.push(value);
        }
    }
    for candidate in candidates {
        for token in candidate.split_whitespace() {
            let token = token.trim_matches(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
            });
            if token.is_empty() {
                continue;
            }
            let lower = token.to_ascii_lowercase();
            if let Some(server_id) = mcp_server_id_from_tool_name(&lower) {
                if is_computer_surface_server(server_id) {
                    return server_id.to_string();
                }
            }
            if is_computer_surface_server(&lower) {
                return token.to_string();
            }
        }
    }
    String::new()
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

fn choose_permission_outcome(
    options: &[Value],
    approved: bool,
    prefer_always: bool,
    computer_surface: bool,
) -> Value {
    let kind_of = |opt: &Value| {
        opt.get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    };
    let is_allow_always = |kind: &str| kind.contains("allow_always");
    // On the computer surface an `allow_always` option is excluded
    // everywhere below — not only as a preference. The `allow` needle
    // substring-matches `allow_always`, and both fallbacks can land on it,
    // so `prefer_always=false` alone never excluded it.
    let pick = |needles: &[&str]| -> Option<String> {
        for needle in needles {
            for opt in options {
                let kind = kind_of(opt);
                if computer_surface && is_allow_always(&kind) {
                    continue;
                }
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
        // Computer-surface requests never take allow_always at all (and the
        // caller already forces `prefer_always=false` there).
        let needles: &[&str] = if prefer_always && !computer_surface {
            &["allow_always", "allow_once", "allow"]
        } else {
            &["allow_once", "allow"]
        };
        pick(needles)
            .or_else(|| {
                options
                    .iter()
                    .find(|opt| {
                        let kind = kind_of(opt);
                        !kind.contains("reject")
                            && !kind.contains("deny")
                            && !(computer_surface && is_allow_always(&kind))
                    })
                    .and_then(|opt| opt.get("optionId"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .or_else(|| {
                // First-option fallback, with the same exclusion applied.
                options
                    .iter()
                    .find(|opt| !(computer_surface && is_allow_always(&kind_of(opt))))
                    .and_then(|o| o.get("optionId"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .or_else(|| {
                // Honest fail-closed translation: the gate approved, but the
                // adapter offers only `allow_always` for a computer action,
                // which must never be selected. Selecting its reject option
                // (when one exists) says so explicitly instead of silently
                // cancelling; with no reject either, the outcome cancels.
                if computer_surface {
                    pick(&["reject_once", "reject", "deny"])
                } else {
                    None
                }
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
    struct CaptureSubscriber(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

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
    fn policy_preference_picks_allow_always_over_allow_once() {
        let outcome = choose_permission_outcome(&standard_options(), true, true, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("always-id"));
    }

    #[test]
    fn policy_preference_falls_back_to_allow_once_without_always_offered() {
        let options = vec![
            opt("once-id", "allow_once"),
            opt("reject-id", "reject_once"),
        ];
        let outcome = choose_permission_outcome(&options, true, true, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));
    }

    #[test]
    fn without_policy_allow_once_wins_even_when_always_listed_first() {
        let options = vec![
            opt("always-id", "allow_always"),
            opt("once-id", "allow_once"),
        ];
        let outcome = choose_permission_outcome(&options, true, false, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));
    }

    #[test]
    fn sole_allow_always_is_honored_after_gate_approval() {
        let options = vec![
            opt("always-id", "allow_always"),
            opt("reject-id", "reject_once"),
        ];
        let outcome = choose_permission_outcome(&options, true, false, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("always-id"));
    }

    #[test]
    fn denied_picks_reject_once() {
        let outcome = choose_permission_outcome(&standard_options(), false, false, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("reject-id"));
        let outcome = choose_permission_outcome(&standard_options(), false, true, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("reject-id"));
    }

    #[test]
    fn no_options_cancels() {
        let outcome = choose_permission_outcome(&[], true, true, false);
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

    #[test]
    fn computer_surface_detection_reads_names_and_title_tokens() {
        // Exposed MCP name in the name field.
        let call = json!({ "name": "mcp__browser-b1__browser_navigate" });
        assert!(is_computer_surface_permission(&call, "Navigate", "other"));
        // Bare surface server id as the tool name field.
        let call = json!({ "toolName": "computer-y" });
        assert!(is_computer_surface_permission(&call, "Click", "other"));
        // Exposed name inside a human title.
        assert!(is_computer_surface_permission(
            &json!({}),
            "run mcp__browser-ccddeeff__browser_click now",
            "other"
        ));
        // Malformed surface-claiming name: fail-safe counts as surface.
        assert!(is_computer_surface_permission(
            &json!({}),
            "mcp__browser-a__evil__navigate",
            "other"
        ));
        // Policy identity carrying the exposed name.
        assert!(is_computer_surface_permission(
            &json!({}),
            "Navigate",
            "mcp__computer-y__computer_type"
        ));
        // General servers and ordinary titles stay untouched.
        assert!(!is_computer_surface_permission(
            &json!({ "name": "mcp__github__create_issue" }),
            "Create issue",
            "mcp__github__create_issue"
        ));
        assert!(!is_computer_surface_permission(
            &json!({ "kind": "execute" }),
            "Run cargo test",
            "execute"
        ));
        // Bare tool names now count as surface (Bulgu #2 hardening).
        assert!(is_computer_surface_permission(
            &json!({ "name": "browser_navigate" }),
            "Navigate",
            "browser_navigate"
        ));
    }

    #[test]
    fn computer_surface_excludes_allow_always_even_when_it_is_the_only_allow() {
        // Sole allow_always (+ reject) on the computer surface: the adapter's
        // persistent option must never be selected, however the gate decided.
        // Rejecting explicitly is the honest fail-closed translation.
        let sole_always = vec![
            opt("always-id", "allow_always"),
            opt("reject-id", "reject_once"),
        ];
        for prefer_always in [true, false] {
            let outcome = choose_permission_outcome(&sole_always, true, prefer_always, true);
            assert_eq!(
                chosen_id(&outcome).as_deref(),
                Some("reject-id"),
                "computer surface must never pick allow_always (prefer_always={prefer_always})"
            );
        }
        // Only allow_always offered: nothing selectable remains -> cancelled.
        let only_always = vec![opt("always-id", "allow_always")];
        let outcome = choose_permission_outcome(&only_always, true, false, true);
        assert_eq!(chosen_id(&outcome), None);
        assert_eq!(
            outcome
                .get("outcome")
                .and_then(|o| o.get("outcome"))
                .and_then(|v| v.as_str()),
            Some("cancelled")
        );
        // A normal allow_once on the surface still works.
        let outcome = choose_permission_outcome(&standard_options(), true, true, true);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));
        // Off the surface the sole-allow_always honor is unchanged.
        let outcome = choose_permission_outcome(&sole_always, true, false, false);
        assert_eq!(chosen_id(&outcome).as_deref(), Some("always-id"));
    }

    #[test]
    fn computer_surface_detection_covers_bare_names_case_and_ignores_prose_verbs() {
        // Bare `browser_*` / `computer_*` names in name-shaped fields.
        for (call, title, policy) in [
            (json!({ "name": "browser_navigate" }), "Go", "other"),
            (json!({ "name": "computer_click" }), "Go", "other"),
            (json!({ "toolName": "BROWSER_CLICK" }), "Go", "other"),
            (json!({ "tool_name": "Computer_Type" }), "Go", "other"),
            (json!({}), "Go", "browser_snapshot"),
            (json!({}), "Go", "COMPUTER_PRESS_KEY"),
        ] {
            assert!(
                is_computer_surface_permission(&call, title, policy),
                "bare/cased name must count: {call} policy={policy}"
            );
        }
        // Case-insensitive exposed and malformed-claim names.
        assert!(is_computer_surface_permission(
            &json!({ "name": "MCP__BROWSER-B1__BROWSER_NAVIGATE" }),
            "Go",
            "other"
        ));
        assert!(is_computer_surface_permission(
            &json!({ "name": "Mcp__Browser-a__evil__Navigate" }),
            "Go",
            "other"
        ));
        assert!(is_computer_surface_permission(
            &json!({ "name": "COMPUTER-Y" }),
            "Go",
            "other"
        ));
        // Prose title verbs alone (no surface/tool identity) must NOT
        // trigger false-positive computer-surface approvals (MAJOR-4).
        for title in [
            "Navigate to the settings page",
            "Click the save button",
            "Type the password",
            "Press Enter to confirm",
            "navigate there",
            "Clicked the link",
            "Typing your query",
            "Scrolling down the page",
        ] {
            assert!(
                !is_computer_surface_permission(&json!({}), title, "other"),
                "prose title verb must not match computer surface: {title}"
            );
        }
        // Identities hidden in rawInput / content leaves.
        assert!(is_computer_surface_permission(
            &json!({ "rawInput": { "tool": "browser_navigate" } }),
            "Open",
            "other"
        ));
        assert!(is_computer_surface_permission(
            &json!({ "rawInput": { "nested": ["BROWSER_CLICK"] } }),
            "Open",
            "other"
        ));
        assert!(is_computer_surface_permission(
            &json!({ "content": [{ "text": "mcp__computer-y__computer_type" }] }),
            "Open",
            "other"
        ));
        // Controls stay ordinary: no identity, no surface verb. A content
        // leaf mentioning a verb (`click`) is prose, not an identity.
        assert!(!is_computer_surface_permission(
            &json!({ "rawInput": { "command": "cargo test" } }),
            "Run cargo test",
            "execute"
        ));
        assert!(!is_computer_surface_permission(
            &json!({ "content": "please click the link in the README" }),
            "Update the README",
            "edit"
        ));
        assert!(!is_computer_surface_permission(
            &json!({ "name": "mcp__github__create_issue" }),
            "Create issue",
            "mcp__github__create_issue"
        ));
    }

    #[test]
    fn verified_relay_detection_accepts_the_four_semantic_names() {
        // The model surface is exactly COMPUTER_SEMANTIC_TOOLS; every shape a
        // real adapter sends must reach the single-authority pass-through,
        // otherwise the call gets a second approval card and a second audit
        // row beside the engine's.
        let cases = [
            (json!({ "name": "mcp__computer-y__computer_act" }), "Go", "other"),
            (json!({ "name": "mcp__computer-y__computer_find" }), "Go", "other"),
            (json!({ "toolName": "computer_check" }), "Go", "other"),
            (json!({ "tool_name": "COMPUTER_SAY" }), "Go", "other"),
            (json!({ "tool": "Computer Act" }), "Go", "other"),
            (json!({ "tool": "computer-act" }), "Go", "other"),
            (json!({ "name": "MCP__COMPUTER-Y__COMPUTER_ACT" }), "Go", "other"),
            (json!({}), "MCP Tool computer_act", "other"),
            (json!({}), "MCP Tool Computer Find", "other"),
            (json!({}), "Bilgisayar (cua-driver): computer_say", "other"),
            (json!({}), "Go", "computer_check"),
            (json!({ "kind": "other" }), "MCP Tool computer_act", "other"),
        ];
        for (call, title, policy) in cases {
            let kind = call.get("kind").and_then(Value::as_str).unwrap_or("");
            let relay = verified_relay_call(&call, title, policy, kind);
            assert!(
                relay.is_some(),
                "semantic name must be a verified relay call: {call} title={title} policy={policy}"
            );
        }
        // The mutating tool is classified apart from the three observers: the
        // Guide verdict reads that class.
        let act = verified_relay_call(
            &json!({ "name": "mcp__computer-y__computer_act" }),
            "Go",
            "other",
            "",
        )
        .expect("act relay");
        assert_eq!(act.tool, crate::relay::RelayTool::Act);
        assert_eq!(act.flight_server_id(), "computer-y");
        let say = verified_relay_call(&json!({}), "MCP Tool computer_say", "other", "")
            .expect("say relay");
        assert_eq!(say.tool, crate::relay::RelayTool::Observation);
        // No server field on a bare `MCP Tool <name>` title: the flight
        // verdict still reads the computer-surface rule.
        assert_eq!(say.flight_server_id(), crate::relay::RELAY_FLIGHT_SERVER_ID);
    }

    #[test]
    fn verified_relay_detection_refuses_other_titles_and_adapter_local_kinds() {
        // Any other compound tool title is not a computer relay call — the
        // retired title-verb heuristic and a bare `computer-<id>` token are
        // no longer evidence. These keep the ordinary (ask first) path.
        let cases = [
            (
                json!({ "name": "mcp__github__create_issue" }),
                "Create issue",
                "other",
            ),
            (
                json!({ "name": "mcp__computer-y__get_window_state" }),
                "Observe the window",
                "other",
            ),
            (json!({ "name": "mcp__computer-y__click" }), "Click", "other"),
            (
                json!({ "name": "mcp__browser-b1__browser_navigate" }),
                "Navigate",
                "other",
            ),
            (json!({ "toolName": "computer-y" }), "Go", "other"),
            (
                json!({}),
                "Bilgisayar (cua-driver): list_windows",
                "other",
            ),
            (json!({}), "Navigate to the settings page", "other"),
            (json!({ "kind": "execute" }), "Run cargo test", "execute"),
            (json!({ "kind": "edit" }), "Edit src/main.rs", "edit"),
            // A shell/terminal claim that merely mentions a semantic name is
            // an adapter-local action: the engine never sees it, so a lying
            // semantic title must not buy a pass-through.
            (
                json!({ "kind": "execute", "rawInput": { "command": "computer_act --run" } }),
                "Run the helper",
                "execute",
            ),
            (
                json!({ "kind": "write" }),
                "MCP Tool computer_act",
                "write",
            ),
            (
                json!({ "name": "mcp__computer-y__evil__computer_act" }),
                "Go",
                "other",
            ),
        ];
        for (call, title, policy) in cases {
            let kind = call.get("kind").and_then(Value::as_str).unwrap_or("");
            assert!(
                verified_relay_call(&call, title, policy, kind).is_none(),
                "must not pass through: {call} title={title} policy={policy} kind={kind}"
            );
        }
    }

    #[tokio::test]
    async fn relay_pass_through_writes_no_gate_row_and_no_audit_row() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::EventEnvelope;
        use tokio::sync::{broadcast, mpsc};

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(32);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let (ev_tx, mut ev_rx) = mpsc::channel::<ExternalAgentEvent>(32);
        let cancel = Notify::new();
        let params = json!({
            "sessionId": "sess_relay",
            "toolCall": {
                "toolCallId": "tc_relay",
                "kind": "other",
                "name": "mcp__computer-y__computer_act",
                "title": "MCP Tool computer_act",
            },
            "options": standard_options(),
        });

        // At both asking levels the single authority is the engine: no gate
        // row (no second approval card), no durable audit row (the engine's
        // v22 row is the only one), and never its `allow_always` option.
        for level in [
            ComputerPermissionLevel::AskAll,
            ComputerPermissionLevel::Open,
        ] {
            let ctx = AcpPermissionContext {
                approval_gate: gate.clone(),
                bot_id: "bot_acp_relay".to_string(),
                permission_level: level,
                flight: None,
                db: db.clone(),
                timeout: Duration::from_secs(10),
                workspace_root: std::env::temp_dir(),
            };
            let outcome = handle_permission_request(
                params.clone(),
                Some(ctx),
                Some(ev_tx.clone()),
                &cancel,
            )
            .await;
            assert_eq!(
                chosen_id(&outcome).as_deref(),
                Some("once-id"),
                "pass-through answers allow_once, never allow_always: {level:?}"
            );
        }
        drop(ev_tx);
        let mut saw_needed = false;
        while let Some(ev) = ev_rx.recv().await {
            if matches!(ev, ExternalAgentEvent::ApprovalNeeded { .. }) {
                saw_needed = true;
            }
        }
        assert!(
            !saw_needed,
            "a verified relay call must not raise an ApprovalNeeded event"
        );
        let rows = gate.list(None).await.unwrap();
        assert!(
            rows.is_empty(),
            "the relay call must not create an approval row: {rows:?}"
        );
        let trail = db
            .list_computer_action_audit(Some("bot_acp_relay"), 10)
            .await
            .unwrap();
        assert!(
            trail.is_empty(),
            "the relay call must not write an audit row: {trail:?}"
        );
    }

    #[tokio::test]
    async fn guide_flight_refuses_computer_act_and_keeps_the_observers_passing() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::{ComputerFlightMode, EventEnvelope};
        use tokio::sync::{broadcast, mpsc};

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(32);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        let (ev_tx, mut ev_rx) = mpsc::channel::<ExternalAgentEvent>(32);
        let cancel = Notify::new();
        let params_for = |name: &str| {
            json!({
                "sessionId": "sess_guide",
                "toolCall": {
                    "toolCallId": "tc_guide",
                    "kind": "other",
                    "name": name,
                },
                "options": standard_options(),
            })
        };
        let ctx_with = |flight: Option<ComputerFlightConfig>| AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_guide".to_string(),
            permission_level: ComputerPermissionLevel::AskAll,
            flight,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            workspace_root: std::env::temp_dir(),
        };
        let guide = Some(ComputerFlightConfig {
            mode: ComputerFlightMode::Guide,
            ..Default::default()
        });

        // `Guide` withholds the mutating semantic tool: refused here too, with
        // no gate row and no audit row (the refusal records nothing durable).
        let outcome = handle_permission_request(
            params_for("mcp__computer-y__computer_act"),
            Some(ctx_with(guide)),
            Some(ev_tx.clone()),
            &cancel,
        )
        .await;
        assert_eq!(
            chosen_id(&outcome).as_deref(),
            Some("reject-id"),
            "computer_act must be refused under Guide"
        );

        // The observers and the narrator stay passed through.
        for name in ["mcp__computer-y__computer_find", "computer_check", "computer_say"] {
            let outcome = handle_permission_request(
                params_for(name),
                Some(ctx_with(guide)),
                Some(ev_tx.clone()),
                &cancel,
            )
            .await;
            assert_eq!(
                chosen_id(&outcome).as_deref(),
                Some("once-id"),
                "{name} must keep the pass-through under Guide"
            );
        }

        // The default flight (`Drive`) passes `computer_act` again.
        let outcome = handle_permission_request(
            params_for("mcp__computer-y__computer_act"),
            Some(ctx_with(None)),
            Some(ev_tx.clone()),
            &cancel,
        )
        .await;
        assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));

        drop(ev_tx);
        let mut declined_reason = None;
        while let Some(ev) = ev_rx.recv().await {
            if let ExternalAgentEvent::ApprovalDeclined { reason, .. } = ev {
                declined_reason = reason;
            }
        }
        let reason = declined_reason.expect("the refusal surfaces a declined event");
        assert!(
            reason.contains("Guide"),
            "the refusal names the flight that withheld it: {reason}"
        );

        let rows = gate.list(None).await.unwrap();
        assert!(
            rows.is_empty(),
            "no pass-through or guide refusal creates an approval row: {rows:?}"
        );
        let trail = db
            .list_computer_action_audit(Some("bot_acp_guide"), 10)
            .await
            .unwrap();
        assert!(
            trail.is_empty(),
            "no pass-through or guide refusal writes an audit row: {trail:?}"
        );
    }

    #[test]
    fn display_tool_name_only_returns_identifier_shaped_surface_or_explicit_names() {
        let call = json!({ "name": "mcp__browser-b1__browser_navigate" });
        assert_eq!(
            permission_display_tool_name(&call, "other", "Navigate").as_deref(),
            Some("mcp__browser-b1__browser_navigate")
        );
        // Prose titles never ride the `tool` slot.
        assert_eq!(
            permission_display_tool_name(&json!({}), "other", "Navigate to the page"),
            None
        );
        // A surface name inside a human title is lifted.
        assert_eq!(
            permission_display_tool_name(&json!({}), "other", "run browser_click now").as_deref(),
            Some("browser_click")
        );
    }

    #[tokio::test]
    async fn computer_surface_permissions_never_use_the_session_cache() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
        use tokio::sync::broadcast;

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let mut rx = event_tx.subscribe();
        let approver_gate = gate.clone();
        let approver = tokio::spawn(async move {
            while let Ok(env) = rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    let _ = approver_gate
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "tester".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                }
            }
        });

        let ctx = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_cache_test".to_string(),
            // AskAll: every computer-surface call is asked (the pre-Open
            // behavior this test pins).
            permission_level: ComputerPermissionLevel::AskAll,
            flight: None,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            workspace_root: std::env::temp_dir(),
        };
        let cancel = Notify::new();
        let options = standard_options();
        let params_for = |session: &str, name: &str, title: &str| {
            json!({
                "sessionId": session,
                "toolCall": { "toolCallId": "tc_cache", "kind": "", "name": name, "title": title },
                "options": options.clone(),
            })
        };

        // Computer surface: the identical second call asks again (a second
        // gate row), is raised as ComputerAction, and never takes the
        // allow_always option.
        let computer_params = params_for(
            "sess_computer_cache",
            "mcp__browser-b1__browser_navigate",
            "Navigate tab cache A",
        );
        for _ in 0..2 {
            let outcome = handle_permission_request(
                computer_params.clone(),
                Some(ctx.clone()),
                None,
                &cancel,
            )
            .await;
            assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));
        }
        let computer_rows: Vec<_> = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_acp_cache_test"))
            .filter(|a| a.kind == ApprovalKind::ComputerAction)
            .collect();
        assert_eq!(
            computer_rows.len(),
            2,
            "every computer-surface action must be re-asked: {computer_rows:?}"
        );

        // Control: a general-purpose tool still caches within the session —
        // the second identical call creates no new gate row.
        let general_params = params_for(
            "sess_general_cache",
            "mcp__github__create_issue",
            "Create issue cache B",
        );
        for _ in 0..2 {
            let outcome =
                handle_permission_request(general_params.clone(), Some(ctx.clone()), None, &cancel)
                    .await;
            assert!(chosen_id(&outcome).is_some());
        }
        let general_rows = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_acp_cache_test"))
            .filter(|a| a.kind != ApprovalKind::ComputerAction)
            .count();
        assert_eq!(general_rows, 1, "general tools keep the session cache");

        approver.abort();
    }

    #[tokio::test]
    async fn computer_surface_sole_allow_always_is_rejected_never_selected_and_never_cached() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
        use tokio::sync::broadcast;

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let mut rx = event_tx.subscribe();
        let approver_gate = gate.clone();
        let approver = tokio::spawn(async move {
            while let Ok(env) = rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    let _ = approver_gate
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "tester".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                }
            }
        });

        let ctx = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_sole_always_test".to_string(),
            permission_level: ComputerPermissionLevel::AskAll,
            flight: None,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            workspace_root: std::env::temp_dir(),
        };
        let cancel = Notify::new();
        // Adapter offers only the persistent allow (+ reject) for a computer
        // action: even though the gate approves, allow_always must not be
        // selected, and nothing may enter the session cache.
        let params = json!({
            "sessionId": "sess_sole_always",
            "toolCall": {
                "toolCallId": "tc_sole_always",
                "kind": "",
                "name": "mcp__browser-b1__browser_navigate",
                "title": "Navigate sole always"
            },
            "options": [
                opt("always-id", "allow_always"),
                opt("reject-id", "reject_once"),
            ],
        });
        for _ in 0..2 {
            let outcome =
                handle_permission_request(params.clone(), Some(ctx.clone()), None, &cancel).await;
            assert_eq!(
                chosen_id(&outcome).as_deref(),
                Some("reject-id"),
                "sole allow_always on the computer surface must not be selected"
            );
        }
        let rows: Vec<_> = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_acp_sole_always_test"))
            .filter(|a| a.kind == ApprovalKind::ComputerAction)
            .collect();
        assert_eq!(
            rows.len(),
            2,
            "both calls re-asked: nothing was written to the session cache: {rows:?}"
        );
        // The card reads a top-level `tool`; the lifted identifier is the
        // adapter's explicit tool name, never the prose title.
        assert_eq!(
            rows[0].payload.get("tool").and_then(|v| v.as_str()),
            Some("mcp__browser-b1__browser_navigate")
        );

        approver.abort();
    }

    // Thread-local tracing subscriber: the audit line is emitted from the
    // task's polling thread, so the test must keep the future on this thread.
    // A multi-thread runtime lets a worker emit the line where this
    // subscriber is not installed, and the capture misses it (observed flake).
    #[tokio::test(flavor = "current_thread")]
    async fn open_computer_surface_auto_allows_without_gate_row_or_cache() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
        use std::sync::{Arc, Mutex};
        use tokio::sync::broadcast;

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let mut rx = event_tx.subscribe();
        let approver_gate = gate.clone();
        let approver = tokio::spawn(async move {
            while let Ok(env) = rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    let _ = approver_gate
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "tester".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                }
            }
        });

        let ctx_open = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_open_test".to_string(),
            permission_level: ComputerPermissionLevel::Open,
            flight: None,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            workspace_root: std::env::temp_dir(),
        };
        let cancel = Notify::new();
        let params = json!({
            "sessionId": "sess_open",
            "toolCall": {
                "toolCallId": "tc_open",
                "kind": "",
                "name": "mcp__browser-b1__browser_navigate",
                "title": "Navigate open audit",
                "rawInput": { "text": "OPEN-AUDIT-SECRET-ARG" },
            },
            "options": standard_options(),
        });

        // Open: allow_once without prompting — twice, so a cache write
        // would be observable on the AskAll flip below. The log line is
        // captured and the durable trail is read back: both must carry
        // bot/server/tool/level/decision and never the request arguments.
        let events = Arc::new(Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(CaptureSubscriber(events.clone()));
        for _ in 0..2 {
            let outcome =
                handle_permission_request(params.clone(), Some(ctx_open.clone()), None, &cancel)
                    .await;
            assert_eq!(
                chosen_id(&outcome).as_deref(),
                Some("once-id"),
                "Open auto-allows as allow_once, never allow_always"
            );
        }
        drop(guard);
        let captured = events.lock().unwrap().clone();
        let joined = captured.join(" ");
        for expected in [
            "bot_id=bot_acp_open_test",
            "server_id=browser-b1",
            "tool_name=mcp__browser-b1__browser_navigate",
            "permission_level=open",
            "decision=auto_allow",
        ] {
            assert!(
                joined.contains(expected),
                "audit capture must contain {expected:?}: {captured:?}"
            );
        }
        assert!(
            !joined.contains("OPEN-AUDIT-SECRET-ARG"),
            "request arguments must never enter the audit line: {captured:?}"
        );
        let rows = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_acp_open_test"))
            .collect::<Vec<_>>();
        assert!(
            rows.is_empty(),
            "Open must not create an approval row: {rows:?}"
        );

        // The durable half of the promise: two auto-allows left two stored
        // `open_mode` decisions, carrying the same identities as the line
        // and none of the arguments.
        let trail = db
            .list_computer_action_audit(Some("bot_acp_open_test"), 10)
            .await
            .unwrap();
        assert_eq!(trail.len(), 2, "each auto-allow is stored: {trail:?}");
        for row in &trail {
            assert_eq!(row.decision, crate::audit::OPEN_MODE_DECISION);
            assert_eq!(row.reason, crate::audit::OPEN_MODE_REASON);
            assert_eq!(row.permission_level, crate::audit::OPEN_MODE_LEVEL);
            assert_eq!(row.server_id, "browser-b1");
            assert_eq!(row.tool_name, "mcp__browser-b1__browser_navigate");
            assert_eq!(row.turn_id, "sess_open", "the ACP session is the turn");
            assert_eq!(row.risk, crate::audit::NO_RISK_CLAIM);
            assert_eq!(row.hard_class, None);
            assert_eq!(row.gate_kind, "mcp");
            assert!(
                !row.tool_name.contains("OPEN-AUDIT-SECRET-ARG"),
                "arguments never enter the stored row: {row:?}"
            );
        }

        // AskAll flip, identical params: the call now prompts (one
        // ComputerAction row) — proving the Open branch wrote no session
        // cache entry a later ask could ride.
        let mut ctx_ask_all = ctx_open.clone();
        ctx_ask_all.permission_level = ComputerPermissionLevel::AskAll;
        let outcome =
            handle_permission_request(params.clone(), Some(ctx_ask_all), None, &cancel).await;
        assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"));
        let ask_all_rows: Vec<_> = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_acp_open_test"))
            .filter(|a| a.kind == ApprovalKind::ComputerAction)
            .collect();
        assert_eq!(
            ask_all_rows.len(),
            1,
            "at AskAll the same call is asked again: {ask_all_rows:?}"
        );

        // General tools are untouched by the level: at Open a general MCP
        // request still goes through the gate.
        let general_params = json!({
            "sessionId": "sess_open",
            "toolCall": {
                "toolCallId": "tc_open_general",
                "kind": "",
                "name": "mcp__github__create_issue",
                "title": "Create issue open general",
            },
            "options": standard_options(),
        });
        let outcome =
            handle_permission_request(general_params, Some(ctx_open), None, &cancel).await;
        assert!(chosen_id(&outcome).is_some());
        let general_rows = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_acp_open_test"))
            .filter(|a| a.kind != ApprovalKind::ComputerAction)
            .count();
        assert_eq!(
            general_rows, 1,
            "general tools keep the gate path at Open (no blanket auto-allow)"
        );

        approver.abort();
    }

    #[tokio::test]
    async fn open_computer_surface_is_refused_when_the_audit_row_cannot_be_written() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::EventEnvelope;
        use tokio::sync::broadcast;

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
        // Break the trail the way a broken store would: the Open branch must
        // then refuse the action instead of running it unrecorded.
        db.call(|conn| {
            conn.execute("DROP TABLE computer_action_audit", [])?;
            Ok(())
        })
        .await
        .unwrap();

        let ctx_open = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_open_noaudit".to_string(),
            permission_level: ComputerPermissionLevel::Open,
            flight: None,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            workspace_root: std::env::temp_dir(),
        };
        let cancel = Notify::new();
        let params = json!({
            "sessionId": "sess_open_noaudit",
            "toolCall": {
                "toolCallId": "tc_open_noaudit",
                "kind": "",
                "name": "mcp__browser-b1__browser_navigate",
                "title": "Navigate without a trail",
            },
            "options": standard_options(),
        });

        let outcome = handle_permission_request(params, Some(ctx_open), None, &cancel).await;
        assert_eq!(
            chosen_id(&outcome).as_deref(),
            Some("reject-id"),
            "no durable record means no auto-allow: the reject option is selected"
        );
        // Nothing was stored, because nothing could be.
        let gate_rows = gate.list(None).await.unwrap();
        assert!(
            gate_rows.is_empty(),
            "the refused action never reached the gate either: {gate_rows:?}"
        );
    }

    #[tokio::test]
    async fn persisted_acp_payload_masks_typed_secrets_but_keeps_safe_keys() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
        use tokio::sync::broadcast;

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let mut rx = event_tx.subscribe();
        let approver_gate = gate.clone();
        let approver = tokio::spawn(async move {
            while let Ok(env) = rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    let _ = approver_gate
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Deny,
                                decided_by: "tester".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                }
            }
        });

        let ctx = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_mask_test".to_string(),
            permission_level: ComputerPermissionLevel::AskAll,
            flight: None,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            workspace_root: std::env::temp_dir(),
        };
        let cancel = Notify::new();
        // A computer-surface `type_text` call whose rawInput carries a
        // typed password plus widened-key secrets beside safe keys: the
        // durable row (and its broadcast twin) must carry the mask only.
        let params = json!({
            "sessionId": "sess_mask",
            "toolCall": {
                "toolCallId": "tc_mask",
                "kind": "",
                "name": "mcp__browser-b1__browser_type",
                "title": "Type into the form",
                "rawInput": {
                    "text": "ACP-TYPED-PASSWORD-1",
                    "secret": "ACP-SECRET-2",
                    "token": "ACP-TOKEN-3",
                    "element_token": "s1:0",
                    "url": "https://example.invalid/form",
                },
            },
            "options": standard_options(),
        });

        let outcome = handle_permission_request(params.clone(), Some(ctx), None, &cancel).await;
        assert_eq!(chosen_id(&outcome).as_deref(), Some("reject-id"));

        let rows: Vec<_> = gate
            .list(None)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.bot_id.as_deref() == Some("bot_acp_mask_test"))
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1, "exactly one gate row: {rows:?}");
        assert_eq!(rows[0].kind, ApprovalKind::ComputerAction);
        let rendered = rows[0].payload.to_string();
        for raw in ["ACP-TYPED-PASSWORD-1", "ACP-SECRET-2", "ACP-TOKEN-3"] {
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
        // Only the persisted copy is masked: dispatch keeps the original.
        assert_eq!(
            params["toolCall"]["rawInput"]["text"],
            json!("ACP-TYPED-PASSWORD-1")
        );

        approver.abort();
    }

    #[tokio::test]
    async fn mcp_tool_cua_names_auto_allow_at_open_and_approved_emits_no_declined_event() {
        let _tracing = crate::test_support::tracing_lock().await;
        use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope, EventKind};
        use tokio::sync::{broadcast, mpsc};

        let db = kumo_store::Db::open_in_memory().unwrap();
        let (bcast_tx, mut bcast_rx) = broadcast::channel::<EventEnvelope>(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), bcast_tx);
        let gate_for_decider = gate.clone();
        let approver = tokio::spawn(async move {
            while let Ok(env) = bcast_rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = env.kind {
                    let _ = gate_for_decider
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: ApprovalDecision::Approve,
                                decided_by: "tester".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                }
            }
        });

        let (ev_tx, mut ev_rx) = mpsc::channel::<ExternalAgentEvent>(32);
        let cancel = Notify::new();
        let ctx_open = AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_mcp_open".to_string(),
            permission_level: ComputerPermissionLevel::Open,
            flight: None,
            db: db.clone(),
            timeout: Duration::from_secs(10),
            workspace_root: std::env::temp_dir(),
        };

        // Bare cua-driver tool names like "MCP Tool get_window_state" must auto-allow under Open
        // without creating approval rows or emitting ApprovalDeclined.
        for title in [
            "MCP Tool get_window_state",
            // The semantic surface at Open: passed through to the engine
            // (its own authority answers once, no row either way).
            "MCP Tool computer_check",
            "Bilgisayar (cua-driver): list_windows",
        ] {
            let params = json!({
                "sessionId": "sess_open_mcp",
                "toolCall": {
                    "toolCallId": "tc_1",
                    "kind": "",
                    "title": title,
                },
                "options": standard_options(),
            });
            let outcome = handle_permission_request(
                params,
                Some(ctx_open.clone()),
                Some(ev_tx.clone()),
                &cancel,
            )
            .await;
            assert_eq!(chosen_id(&outcome).as_deref(), Some("once-id"), "{title}");
        }

        // The model surface is the four semantic tools, so the retired
        // middleware synthetic `batch_actions` is no longer a computer name:
        // a title claiming it is an ordinary request and keeps the generic
        // gate path (never this surface's isolation rules).
        assert!(!is_computer_surface_permission(
            &json!({}),
            "MCP Tool batch_actions",
            "other"
        ));
        assert!(verified_relay_call(&json!({}), "MCP Tool batch_actions", "other", "").is_none());

        // Exactly the two driver-name auto-allows above wrote an audit row:
        // the semantic title was passed through to the engine's single
        // authority and added none of its own.
        let trail = db
            .list_computer_action_audit(Some("bot_acp_mcp_open"), 10)
            .await
            .unwrap();
        assert_eq!(
            trail.len(),
            2,
            "pass-through must add no audit row of its own: {trail:?}"
        );

        // Approved general request emits ApprovalNeeded, NEVER ApprovalDeclined.
        let general_params = json!({
            "sessionId": "sess_open_mcp",
            "toolCall": {
                "toolCallId": "tc_gen",
                "kind": "",
                "name": "mcp__github__create_issue",
                "title": "Create issue",
            },
            "options": standard_options(),
        });
        let outcome =
            handle_permission_request(general_params, Some(ctx_open), Some(ev_tx), &cancel).await;
        assert_eq!(chosen_id(&outcome).as_deref(), Some("always-id"));

        let mut saw_needed = false;
        let mut saw_declined = false;
        while let Some(ev) = ev_rx.recv().await {
            match ev {
                ExternalAgentEvent::ApprovalNeeded { .. } => saw_needed = true,
                ExternalAgentEvent::ApprovalDeclined { .. } => saw_declined = true,
                _ => {}
            }
        }
        assert!(saw_needed);
        assert!(
            !saw_declined,
            "approved request must never emit ApprovalDeclined"
        );
        approver.abort();
    }
}
