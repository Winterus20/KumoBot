//! Unified Named-Pipe IPC handler (`DaemonComputerEngineHandler`) implementing
//! `kumo_computer::engine::ComputerEngineHandler` inside `kumod`.
//!
//! Single-authority enforcement for external and internal computer-use calls:
//! - Live `Bot` lookup from SQLite on every call (never spawn-frozen).
//! - `ComputerMode::Vm` fail-closed and `ComputerMode::Off` refusal.
//! - Allowlist + forbidden-tool gate (`proxy_call_refusal`).
//! - Dry-run flight refusal BEFORE approval for mutating tools.
//! - Three-mode approval gate (`AskAll` / `Automatic` / `Open`) with no 180s
//!   HTTP cap and fail-closed v22 durable audit logging.
//! - Takeover parking while the user holds control.
//! - Six-clocks telemetry recording (`DriverWiring::NamedPipeRpc`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use kumo_computer::clocks::{DriverWiring, SixClocksEntry, SixClocksSink};
use kumo_computer::engine::{ComputerEngineHandler, ComputerToolCall, ComputerToolResult};
use kumo_mcp::computer_middleware::augment_tools_list_response;
use kumo_mcp::computer_registration::computer_server_id;
use kumo_mcp::proxy::{proxy_call_refusal, proxy_tool_allowed};
use kumo_mcp::McpManager;
use kumo_proto::{
    is_computer_synthetic_read_tool, ApprovalKind, ApprovalStatus, ComputerControlHolder,
    ComputerMode, ComputerPermissionLevel, EventEnvelope, COMPUTER_TOOL_ALLOWLIST,
};
use kumo_security::{ApprovalGate, ComputerControl};
use kumo_store::{ComputerAuditGateKind, Db, NewComputerActionAudit};
use serde_json::{json, Value};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::computer::ComputerSessionManager;

/// Reading prefix length of `COMPUTER_TOOL_ALLOWLIST` (first 17 entries are
/// read-only observation tools).
const COMPUTER_READING_SECTION_LEN: usize = 17;

/// Effectively unbounded approval wait when `bot.computer.approval_timeout_secs`
/// is `None` (no 180s HTTP timeout cap).
const UNBOUNDED_APPROVAL_WAIT: Duration = Duration::from_secs(365 * 24 * 3600);

/// Poll interval while parked on an active user takeover.
const TAKEOVER_PARK_STEP: Duration = Duration::from_millis(50);

/// Unified daemon-side `ComputerEngineHandler` served over the local Named Pipe
/// (Windows) / Unix Domain Socket (Unix).
#[derive(Clone)]
pub struct DaemonComputerEngineHandler {
    db: Db,
    mcp: McpManager,
    approval_gate: ApprovalGate,
    computer_sessions: ComputerSessionManager,
    computer_control: Option<Arc<ComputerControl>>,
    clocks: Arc<SixClocksSink>,
    #[allow(dead_code)]
    event_tx: broadcast::Sender<EventEnvelope>,
}

impl DaemonComputerEngineHandler {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: Db,
        mcp: McpManager,
        approval_gate: ApprovalGate,
        computer_sessions: ComputerSessionManager,
        computer_control: Option<Arc<ComputerControl>>,
        clocks: Arc<SixClocksSink>,
        event_tx: broadcast::Sender<EventEnvelope>,
    ) -> Self {
        Self {
            db,
            mcp,
            approval_gate,
            computer_sessions,
            computer_control,
            clocks,
            event_tx,
        }
    }
}

fn is_computer_read_tool(tool_name: &str) -> bool {
    if is_computer_synthetic_read_tool(tool_name) {
        return true;
    }
    COMPUTER_TOOL_ALLOWLIST
        .iter()
        .take(COMPUTER_READING_SECTION_LEN)
        .any(|&allowed| allowed == tool_name)
}

fn detect_hard_class(tool_name: &str, args: &Value) -> Option<&'static str> {
    let lower_tool = tool_name.to_ascii_lowercase();
    if lower_tool.contains("shell") || lower_tool.contains("exec") || lower_tool.contains("script") {
        return Some("shell");
    }
    if lower_tool.contains("delete") || lower_tool.contains("remove") || lower_tool.contains("kill") {
        return Some("delete");
    }

    let haystack = args.to_string().to_ascii_lowercase();
    for (needle, class) in [
        ("password", "identity_change"),
        ("şifre", "identity_change"),
        ("parola", "identity_change"),
        ("pay", "pay"),
        ("checkout", "pay"),
        ("öde", "pay"),
        ("purchase", "pay"),
        ("send", "send"),
        ("gönder", "send"),
        ("publish", "publish"),
        ("yayınla", "publish"),
        ("share", "share"),
        ("paylaş", "share"),
        ("delete", "delete"),
        ("sil", "delete"),
    ] {
        if haystack.contains(needle) {
            return Some(class);
        }
    }
    None
}

fn permission_level_token(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::AskAll => "ask_all",
        ComputerPermissionLevel::Automatic => "automatic",
        ComputerPermissionLevel::Open => "open",
    }
}

fn declared_risk(args: &Value) -> (&'static str, bool) {
    match args.get("risk").and_then(Value::as_str).map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("low") => ("low", true),
        Some(s) if s.eq_ignore_ascii_case("high") => ("high", false),
        _ => ("none", false),
    }
}

fn text_error(msg: impl Into<String>) -> ComputerToolResult {
    ComputerToolResult {
        content: json!([{ "type": "text", "text": msg.into() }]),
        is_error: true,
    }
}

#[async_trait]
impl ComputerEngineHandler for DaemonComputerEngineHandler {
    async fn list_tools(&self, bot_id: &str) -> Result<Value, String> {
        let bot = self
            .db
            .get_bot(bot_id)
            .await
            .map_err(|err| format!("failed to load bot '{bot_id}': {err}"))?
            .ok_or_else(|| format!("bot '{bot_id}' not found"))?;

        match bot.computer.mode {
            ComputerMode::Vm => {
                return Err(
                    "VM supervisor is not provisioned yet; refusing to drive host desktop"
                        .to_string(),
                );
            }
            ComputerMode::Off | ComputerMode::Browser => return Ok(json!([])),
            ComputerMode::Computer => {}
        }

        let server_id = computer_server_id(bot_id);
        let Some(summary) = self.mcp.get_server(&server_id).await else {
            return Ok(json!([]));
        };

        let mut raw_tools: Vec<Value> = summary
            .tools
            .into_iter()
            .filter(|t| proxy_tool_allowed(&server_id, &t.name))
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "inputSchema": t.input_schema,
                })
            })
            .collect();

        let mut response = json!({ "tools": raw_tools });
        augment_tools_list_response(&mut response, &server_id);
        if let Some(arr) = response.get_mut("tools").and_then(Value::as_array_mut) {
            arr.retain(|t| {
                t.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|n| proxy_tool_allowed(&server_id, n))
            });
            raw_tools = std::mem::take(arr);
        }
        Ok(Value::Array(raw_tools))
    }

    async fn call_tool(&self, req: ComputerToolCall) -> Result<ComputerToolResult, String> {
        let total_started = Instant::now();
        let action_id = req
            .action_id
            .clone()
            .unwrap_or_else(|| format!("act_{}", Uuid::new_v4().simple()));

        // 1. Live bot load (never spawn-frozen).
        let bot = self
            .db
            .get_bot(&req.bot_id)
            .await
            .map_err(|err| format!("failed to load bot '{}': {err}", req.bot_id))?
            .ok_or_else(|| format!("bot '{}' not found", req.bot_id))?;

        let flight_mode = if bot
            .computer
            .flight
            .as_ref()
            .is_some_and(|f| f.is_dry_run())
        {
            "dry_run"
        } else {
            "live"
        };

        // 2. ComputerMode enforcement.
        match bot.computer.mode {
            ComputerMode::Vm => {
                return Err(
                    "VM supervisor is not provisioned yet; refusing to drive host desktop"
                        .to_string(),
                );
            }
            ComputerMode::Off | ComputerMode::Browser => {
                return Ok(text_error(
                    "computer mode is off for this bot; refusing tool execution",
                ));
            }
            ComputerMode::Computer => {}
        }

        // 3. Surface allowlist + forbidden-tool gate.
        let server_id = computer_server_id(&req.bot_id);
        if let Some(refusal) = proxy_call_refusal(&server_id, &req.tool_name) {
            return Ok(text_error(refusal));
        }

        let is_read = is_computer_read_tool(&req.tool_name);

        // 4. Dry-run flight refusal BEFORE approval for mutating tools.
        if !is_read && flight_mode == "dry_run" {
            self.clocks.record(&SixClocksEntry {
                timestamp: Utc::now().to_rfc3339(),
                bot_id: req.bot_id.clone(),
                turn_id: None,
                action_id,
                tool_name: req.tool_name.clone(),
                driver_wiring: DriverWiring::NamedPipeRpc,
                flight_mode: flight_mode.to_string(),
                outcome: "dry_run_refused".to_string(),
                observe_ms: None,
                transport_ms: None,
                infer_ms: None,
                dispatch_ms: None,
                settle_ms: None,
                feedback_ms: None,
                approval_ms: Some(0),
                total_ms: Some(total_started.elapsed().as_millis() as u64),
            });
            return Ok(text_error(format!(
                "dry-run flight mode is active: mutating tool '{}' was refused before approval",
                req.tool_name
            )));
        }

        // 5. Single-authority approval + v22 durable audit (fail-closed on audit write failure).
        let (risk_token, risk_is_low) = declared_risk(&req.arguments);
        let hard_class = if is_read {
            None
        } else {
            detect_hard_class(&req.tool_name, &req.arguments)
        };

        let (need_approval, reason) = if is_read {
            (false, "read_exempt")
        } else {
            match bot.computer.permission_level {
                ComputerPermissionLevel::Open => (false, "open_mode"),
                ComputerPermissionLevel::AskAll => {
                    if hard_class.is_some() {
                        (true, "hard_class")
                    } else {
                        (true, "ask_all_action")
                    }
                }
                ComputerPermissionLevel::Automatic => {
                    if hard_class.is_some() {
                        (true, "hard_class")
                    } else if risk_is_low {
                        (false, "automatic_low_risk")
                    } else if risk_token == "high" {
                        (true, "automatic_high_risk")
                    } else {
                        (true, "automatic_unclaimed_risk")
                    }
                }
            }
        };

        let approval_started = Instant::now();
        let (decision, approved) = if !need_approval {
            ("auto_allow", true)
        } else {
            let timeout = bot
                .computer
                .approval_timeout_secs
                .map(Duration::from_secs)
                .unwrap_or(UNBOUNDED_APPROVAL_WAIT);
            let summary = format!("Computer action: {}", req.tool_name);
            let payload = json!({
                "tool": req.tool_name,
                "server_id": server_id,
                "arguments": req.arguments,
                "reason": reason,
                "hard_class": hard_class,
                "action_id": action_id,
            });
            match self
                .approval_gate
                .request_and_wait(
                    Some(req.bot_id.clone()),
                    ApprovalKind::ComputerAction,
                    summary,
                    payload,
                    timeout,
                    None,
                )
                .await
            {
                Ok(ApprovalStatus::Approved) => ("asked_approved", true),
                Ok(ApprovalStatus::Denied) => ("asked_denied", false),
                Ok(ApprovalStatus::Expired) | Ok(ApprovalStatus::Pending) => {
                    ("ask_interrupted", false)
                }
                Err(err) => {
                    return Err(format!("approval gate error: {err}"));
                }
            }
        };
        let approval_ms = approval_started.elapsed().as_millis() as u64;

        let audit_row = NewComputerActionAudit {
            bot_id: req.bot_id.clone(),
            turn_id: String::new(),
            server_id: server_id.clone(),
            tool_name: format!("mcp__{server_id}__{}", req.tool_name),
            permission_level: permission_level_token(bot.computer.permission_level).to_string(),
            decision: decision.to_string(),
            reason: reason.to_string(),
            risk: risk_token.to_string(),
            hard_class: hard_class.map(str::to_string),
            profile_kind: "unknown".to_string(),
        };

        if let Err(err) = self
            .db
            .insert_computer_action_audit_with_gate_kind(
                &audit_row,
                Some(ComputerAuditGateKind::Mcp),
            )
            .await
        {
            return Err(format!(
                "refusing computer action '{}': failed to persist v22 audit row: {err}",
                req.tool_name
            ));
        }

        if !approved {
            self.clocks.record(&SixClocksEntry {
                timestamp: Utc::now().to_rfc3339(),
                bot_id: req.bot_id.clone(),
                turn_id: None,
                action_id,
                tool_name: req.tool_name.clone(),
                driver_wiring: DriverWiring::NamedPipeRpc,
                flight_mode: flight_mode.to_string(),
                outcome: decision.to_string(),
                observe_ms: None,
                transport_ms: None,
                infer_ms: None,
                dispatch_ms: None,
                settle_ms: None,
                feedback_ms: None,
                approval_ms: Some(approval_ms),
                total_ms: Some(total_started.elapsed().as_millis() as u64),
            });
            return Ok(text_error(format!(
                "computer action '{}' was not approved ({decision})",
                req.tool_name
            )));
        }

        // 6. Takeover holder park (no 180s HTTP limit).
        let _ = &self.computer_sessions;
        if let Some(ref cc) = self.computer_control {
            if cc.holder(&req.bot_id) != ComputerControlHolder::Bot {
                let _parked = cc.note_parked(&req.bot_id);
                while cc.holder(&req.bot_id) != ComputerControlHolder::Bot {
                    tokio::time::sleep(TAKEOVER_PARK_STEP).await;
                }
            }
        }

        // 7. Dispatch through McpManager and record six-clocks telemetry.
        let tool_fqn = format!("mcp__{server_id}__{}", req.tool_name);
        let dispatch_started = Instant::now();
        let call_res = self
            .mcp
            .call_tool_with_images(&tool_fqn, req.arguments)
            .await;
        let dispatch_ms = dispatch_started.elapsed().as_millis() as u64;
        let total_ms = total_started.elapsed().as_millis() as u64;

        match call_res {
            Ok(output) => {
                let outcome = if output.is_error { "tool_error" } else { "ok" };
                self.clocks.record(&SixClocksEntry {
                    timestamp: Utc::now().to_rfc3339(),
                    bot_id: req.bot_id,
                    turn_id: None,
                    action_id,
                    tool_name: req.tool_name,
                    driver_wiring: DriverWiring::NamedPipeRpc,
                    flight_mode: flight_mode.to_string(),
                    outcome: outcome.to_string(),
                    observe_ms: None,
                    transport_ms: None,
                    infer_ms: None,
                    dispatch_ms: Some(dispatch_ms),
                    settle_ms: None,
                    feedback_ms: None,
                    approval_ms: Some(approval_ms),
                    total_ms: Some(total_ms),
                });

                let mut blocks = Vec::new();
                if !output.text.is_empty() {
                    blocks.push(json!({ "type": "text", "text": output.text }));
                }
                for img in output.images {
                    blocks.push(json!({
                        "type": "image",
                        "data": img.data_base64,
                        "mimeType": img.mime,
                    }));
                }
                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "" }));
                }
                Ok(ComputerToolResult {
                    content: Value::Array(blocks),
                    is_error: output.is_error,
                })
            }
            Err(err) => {
                self.clocks.record(&SixClocksEntry {
                    timestamp: Utc::now().to_rfc3339(),
                    bot_id: req.bot_id,
                    turn_id: None,
                    action_id,
                    tool_name: req.tool_name,
                    driver_wiring: DriverWiring::NamedPipeRpc,
                    flight_mode: flight_mode.to_string(),
                    outcome: "dispatch_error".to_string(),
                    observe_ms: None,
                    transport_ms: None,
                    infer_ms: None,
                    dispatch_ms: Some(dispatch_ms),
                    settle_ms: None,
                    feedback_ms: None,
                    approval_ms: Some(approval_ms),
                    total_ms: Some(total_ms),
                });
                Ok(text_error(format!("computer tool dispatch failed: {err}")))
            }
        }
    }
}
