//! Unified Named-Pipe IPC handler (`DaemonComputerEngineHandler`) implementing
//! `kumo_computer::engine::ComputerEngineHandler` inside `kumod`.
//!
//! Single-authority enforcement for external and internal computer-use calls:
//! - Live `Bot` lookup from SQLite on every call (never spawn-frozen).
//! - `ComputerMode::Vm` fail-closed and `ComputerMode::Off` refusal.
//! - Allowlist + forbidden-tool gate (`proxy_call_refusal`).
//! - Flight-mode gate (`kumo_computer::flight`) BEFORE approval: `DryRun`
//!   refuses every mutating verb, `Guide` withholds every mutation and
//!   `Background` refuses the verbs that need the foreground — judged on the
//!   verbs the call actually names, not on the tool name alone.
//! - Flight-aware model surface: `list_tools` advertises the four semantic
//!   tools minus everything the live flight withholds.
//! - Three-mode approval gate (`AskAll` / `Automatic` / `Open`) with no 180s
//!   HTTP cap and fail-closed v22 durable audit logging — exactly one approval
//!   card and one audit row per executed call.
//! - Verified action replay for `computer_act` (schema v23
//!   `computer_action_replay`): a stored plan is reused only when the current
//!   read still satisfies `replay_predicate_holds`, and it is executed with
//!   fresh tokens, never with a stale selector.
//! - Takeover parking while the user holds control.
//! - Six-clocks telemetry recording (`DriverWiring::NamedPipeRpc`).
//!
//! Replay costs exactly one read-only observation read per `computer_act`:
//! the store side needs the element table the plan was planned against, and a
//! lookup needs the current picture to compare. A hit then spends zero
//! planner steps, which is the lever the cache exists for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use kumo_computer::clocks::{DriverWiring, SixClocksEntry, SixClocksSink};
use kumo_computer::engine::{ComputerEngineHandler, ComputerToolCall, ComputerToolResult};
use kumo_computer::flight::{flight_denial, flight_label};
use kumo_computer::normalize::{tokens_of, Key};
use kumo_computer::semantic::ActStep;
use kumo_computer::tree_signature;
use kumo_mcp::computer_middleware::augment_tools_list_response;
use kumo_mcp::computer_registration::computer_server_id;
use kumo_mcp::proxy::{proxy_call_refusal, proxy_tool_allowed};
use kumo_mcp::McpManager;
use kumo_proto::{
    is_computer_semantic_mutation_tool, is_computer_synthetic_read_tool,
    is_model_visible_computer_tool_for_flight, ApprovalKind, ApprovalStatus,
    ComputerControlHolder, ComputerFlightConfig, ComputerMode, ComputerPermissionLevel,
    EventEnvelope, McpServerSummary, COMPUTER_TOOL_ALLOWLIST,
};
use kumo_security::{ApprovalGate, Clearance, ComputerControl};
use kumo_store::{ComputerAuditGateKind, Db, NewComputerActionAudit, NewReplayEntry};
use serde_json::{json, Value};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use crate::computer::replay_wire::{self, ObservedTree, ReplayAttempt};
use crate::computer::ComputerSessionManager;

/// Reading prefix length of `COMPUTER_TOOL_ALLOWLIST` (first 17 entries are
/// read-only observation tools).
const COMPUTER_READING_SECTION_LEN: usize = 17;

/// Effectively unbounded approval wait when `bot.computer.approval_timeout_secs`
/// is `None` (no 180s HTTP timeout cap).
const UNBOUNDED_APPROVAL_WAIT: Duration = Duration::from_secs(365 * 24 * 3600);

/// Unified daemon-side `ComputerEngineHandler` served over the local Named Pipe
/// (Windows) / Unix Domain Socket (Unix).
#[derive(Clone)]
pub struct DaemonComputerEngineHandler {
    db: Db,
    mcp: McpManager,
    approval_gate: ApprovalGate,
    #[allow(dead_code)]
    computer_sessions: ComputerSessionManager,
    computer_control: Option<Arc<ComputerControl>>,
    clocks: Arc<SixClocksSink>,
    #[allow(dead_code)]
    event_tx: broadcast::Sender<EventEnvelope>,
    shutdown_rx: Option<watch::Receiver<bool>>,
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
            shutdown_rx: None,
        }
    }

    /// Attach a shutdown watch receiver so parked takeover calls abort
    /// immediately on daemon shutdown.
    pub fn with_shutdown(mut self, shutdown_rx: watch::Receiver<bool>) -> Self {
        self.shutdown_rx = Some(shutdown_rx);
        self
    }

    /// Read-only observation of the bot's bound window, through the internal
    /// (non-model) driver door.
    ///
    /// `get_window_state` never mutates the desktop; it is the current picture
    /// the replay predicate is checked against. No lock, no bound window or no
    /// structured read all yield `None`, and the caller then reuses nothing.
    async fn observe_tree(&self, server_id: &str, bot_id: &str) -> Option<ObservedTree> {
        let control = self.computer_control.as_ref()?;
        let observation = control.observation(bot_id)?;
        if observation.pid == 0 || observation.window_id == 0 {
            return None;
        }
        let read = self
            .mcp
            .call_computer_internal_tool(
                server_id,
                replay_wire::OBSERVATION_TOOL,
                json!({ "pid": observation.pid, "window_id": observation.window_id }),
            )
            .await
            .ok()?;
        if read.is_error {
            return None;
        }
        let structured = read.structured_json?;
        let elements = replay_wire::observation_elements(&structured);
        if elements.is_empty() {
            return None;
        }
        Some(ObservedTree {
            bot_id: bot_id.to_string(),
            app_id: replay_wire::app_id_from_observation(&structured),
            tree_sig: tree_signature(&elements),
            elements,
        })
    }

    /// Verified-replay decision for one `computer_act` call.
    ///
    /// Returns the decision plus the observation it was taken against, so a
    /// successful normal execution can store the plan under the very element
    /// table it was planned on. A `Skipped` attempt means no reuse decision was
    /// possible (not an `act`, nothing storable yet, no cached row) and is
    /// recorded as such rather than as a miss.
    async fn replay_attempt(
        &self,
        server_id: &str,
        bot_id: &str,
        req: &ComputerToolCall,
        steps: Option<&[ActStep]>,
    ) -> (ReplayAttempt, Option<ObservedTree>) {
        let Some(steps) = steps else {
            return (ReplayAttempt::Skipped("not_computer_act"), None);
        };
        let storable = replay_wire::plan_shape_storable(steps);
        let cached = match self.db.count_replay_entries(bot_id).await {
            Ok(count) => count,
            Err(err) => {
                tracing::warn!(bot_id = %bot_id, error = %err, "replay cache count failed");
                0
            }
        };
        if !storable && cached == 0 {
            return (ReplayAttempt::Skipped("nothing_to_reuse_or_store"), None);
        }

        let Some(tree) = self.observe_tree(server_id, bot_id).await else {
            return (ReplayAttempt::Miss("observation_unavailable"), None);
        };
        if cached == 0 {
            // Nothing to look up, but the read still describes the plan we are
            // about to execute, so it is handed back for storage.
            return (ReplayAttempt::Skipped("cache_empty"), Some(tree));
        }

        let key = replay_wire::replay_key(
            &tree,
            replay_wire::intent_for(&req.arguments, steps, &tree.elements),
        );
        let decision = match self
            .db
            .lookup_replay_entry(&key.bot_id, &key.app_id, &key.intent_norm, &key.tree_sig)
            .await
        {
            Ok(Some(entry)) => {
                match replay_wire::replay_steps_for_entry(
                    &entry.steps_json,
                    &tree.elements,
                    &entry.tree_sig,
                ) {
                    Ok(rebuilt) => ReplayAttempt::Hit {
                        steps: json!({ "steps": rebuilt }),
                        entry_id: entry.id,
                    },
                    Err(reason) => ReplayAttempt::Miss(reason),
                }
            }
            Ok(None) => ReplayAttempt::Miss("no_entry"),
            Err(err) => {
                tracing::warn!(bot_id = %bot_id, error = %err, "replay lookup failed");
                ReplayAttempt::Miss("lookup_error")
            }
        };
        (decision, Some(tree))
    }

    /// Store one verified plan, under the element table it was planned on.
    ///
    /// `stored_steps_json` applies `verify_before_store`, so a hard-class plan,
    /// a password target and a step whose content the cache cannot keep are all
    /// refused here and never reach the table.
    async fn store_replay(
        &self,
        arguments: &Value,
        steps: &[ActStep],
        tree: &ObservedTree,
        hard_class: bool,
    ) {
        let Some(steps_json) = replay_wire::stored_steps_json(steps, &tree.elements, hard_class)
        else {
            return;
        };
        let entry = NewReplayEntry {
            bot_id: tree.bot_id.clone(),
            app_id: tree.app_id.clone(),
            intent_norm: replay_wire::intent_for(arguments, steps, &tree.elements),
            tree_sig: tree.tree_sig.clone(),
            steps_json,
        };
        match self.db.upsert_replay_entry(&entry).await {
            Ok(stored) => tracing::debug!(
                bot_id = %stored.bot_id,
                app_id = %stored.app_id,
                intent = %stored.intent_norm,
                "stored a verified computer_act plan for replay"
            ),
            Err(err) => tracing::warn!(
                bot_id = %entry.bot_id,
                app_id = %entry.app_id,
                error = %err,
                "failed to store a verified computer_act plan"
            ),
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

/// Model-surface verdict of one advertised tool under the live flight.
///
/// The relay's own allowlist/visibility rule stays the floor
/// ([`proxy_tool_allowed`]); the flight adds exactly `Guide ⇒ no
/// `computer_act`` on top, through the single authority in `kumo-proto`, so
/// advertise and dispatch can never disagree.
fn model_tool_visible(
    server_id: &str,
    name: &str,
    flight: Option<&ComputerFlightConfig>,
) -> bool {
    proxy_tool_allowed(server_id, name)
        && is_model_visible_computer_tool_for_flight(server_id, name, flight)
}

/// The advertised model surface of one computer server under a live flight.
///
/// Split out of [`ComputerEngineHandler::list_tools`] so the four-name
/// (Drive/Computer) versus three-name (Guide) contract is a pure unit test
/// instead of something only a live driver could prove.
fn model_surface_tools(
    server_id: &str,
    summary: Option<McpServerSummary>,
    flight: Option<&ComputerFlightConfig>,
) -> Vec<Value> {
    let mut raw_tools: Vec<Value> = summary
        .into_iter()
        .flat_map(|s| s.tools)
        .filter(|tool| model_tool_visible(server_id, &tool.name, flight))
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": tool.input_schema,
            })
        })
        .collect();

    // `augment_tools_list_response` expects the JSON-RPC shape `{ "result": { "tools": [...] } }`;
    // passing a bare `{ "tools": [...] }` made it return early and drop all four semantic tools.
    let mut response = json!({ "result": { "tools": raw_tools } });
    augment_tools_list_response(&mut response, server_id);
    if let Some(arr) = response
        .get_mut("result")
        .and_then(|r| r.get_mut("tools"))
        .and_then(Value::as_array_mut)
    {
        arr.retain(|tool| {
            tool.get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| model_tool_visible(server_id, name, flight))
        });
        raw_tools = std::mem::take(arr);
    }
    raw_tools
}

/// The verbs a call must pass the flight gate with.
///
/// A semantic `computer_act` batch is judged per step — the batch's verbs are
/// what actually hits the desktop, so `Background` must refuse a `click` while
/// letting a `scroll` through. Every other tool is judged by its own name; an
/// unparsable batch falls back to the tool name (`computer_act`), which
/// classifies as a mutation and therefore fails closed.
fn flight_gate_verbs<'a>(tool_name: &'a str, steps: Option<&'a [ActStep]>) -> Vec<&'a str> {
    if is_computer_semantic_mutation_tool(tool_name) {
        if let Some(steps) = steps {
            if !steps.is_empty() {
                return steps.iter().map(|step| step.verb.as_str()).collect();
            }
        }
    }
    vec![tool_name]
}

/// Refusal reason for one call under one flight, if any.
fn flight_gate_denial(
    flight: Option<&ComputerFlightConfig>,
    tool_name: &str,
    steps: Option<&[ActStep]>,
) -> Option<String> {
    flight_gate_verbs(tool_name, steps)
        .into_iter()
        .find_map(|verb| flight_denial(flight, verb))
}

/// Stable telemetry token of a flight refusal: the code before the first `:`
/// (`dry_run_refused`, `background_foreground_unavailable`,
/// `guide_mutation_withheld`).
fn denial_outcome(reason: &str) -> String {
    match reason.split_once(':') {
        Some((code, _)) => code.trim().to_string(),
        None => "flight_refused".to_string(),
    }
}

fn collect_json_tokens(value: &Value, out: &mut Vec<Key>) {
    match value {
        Value::String(text) => {
            for token in tokens_of(text) {
                out.push(Key::new(&token));
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_json_tokens(item, out);
            }
        }
        Value::Object(map) => {
            for (key, val) in map {
                for token in tokens_of(key) {
                    out.push(Key::new(&token));
                }
                collect_json_tokens(val, out);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn detect_hard_class(tool_name: &str, args: &Value) -> Option<&'static str> {
    let lower_tool = Key::new(tool_name).ascii;
    if lower_tool.contains("shell") || lower_tool.contains("exec") || lower_tool.contains("script") {
        return Some("shell");
    }
    if lower_tool.contains("delete") || lower_tool.contains("remove") || lower_tool.contains("kill") {
        return Some("delete");
    }

    let mut arg_tokens = Vec::new();
    collect_json_tokens(args, &mut arg_tokens);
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
        let needle_key = Key::new(needle);
        if arg_tokens.iter().any(|token| token.same(&needle_key)) {
            return Some(class);
        }
    }
    None
}

async fn wait_for_shutdown(rx: &mut watch::Receiver<bool>) {
    while !*rx.borrow() {
        if rx.changed().await.is_err() {
            break;
        }
    }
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
        // Even when the driver MCP clone is not yet connected or was idle-evicted,
        // `ComputerMode::Computer` must still advertise the semantic tool surface
        // instead of returning `[]` — otherwise ACP clients (e.g. antigravity-cli)
        // cache an empty tool directory (`0` schema files) for the whole session.
        let summary = self.mcp.get_server(&server_id).await;
        if summary.is_none() {
            tracing::debug!(
                bot_id = %bot_id,
                server_id = %server_id,
                "computer driver clone not registered yet; advertising semantic tool surface"
            );
        }

        Ok(Value::Array(model_surface_tools(
            &server_id,
            summary,
            bot.computer.flight.as_ref(),
        )))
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

        let flight = bot.computer.flight.as_ref();
        let flight_mode = flight_label(flight);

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
        let is_act = is_computer_semantic_mutation_tool(&req.tool_name);
        let parsed_act: Option<Vec<ActStep>> = if is_act {
            kumo_computer::parse_act_steps(&req.arguments).ok()
        } else {
            None
        };

        // 4. Flight gate BEFORE approval: one refusal, one clocks row, no card.
        if let Some(reason) =
            flight_gate_denial(flight, &req.tool_name, parsed_act.as_deref())
        {
            self.clocks.record(&SixClocksEntry {
                timestamp: Utc::now().to_rfc3339(),
                bot_id: req.bot_id.clone(),
                turn_id: None,
                action_id,
                tool_name: req.tool_name.clone(),
                driver_wiring: DriverWiring::NamedPipeRpc,
                flight_mode: flight_mode.to_string(),
                outcome: denial_outcome(&reason),
                observe_ms: None,
                transport_ms: None,
                infer_ms: None,
                dispatch_ms: None,
                settle_ms: None,
                feedback_ms: None,
                approval_ms: Some(0),
                total_ms: Some(total_started.elapsed().as_millis() as u64),
            });
            return Ok(text_error(reason));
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

        // 6. Verified replay cache (computer_act only), after the user's
        //    decision: a reuse never bypasses the approval that produced the
        //    plan, and a hit still goes through the same dispatch path.
        let mut replay = ReplayAttempt::Skipped("not_computer_act");
        let mut observed_tree: Option<ObservedTree> = None;
        if approved && is_act {
            let (attempt, tree) = self
                .replay_attempt(&server_id, &req.bot_id, &req, parsed_act.as_deref())
                .await;
            if !attempt.is_hit() {
                if let Some(code) = attempt.code() {
                    // "A miss was recorded" is a log fact, not only an audit
                    // suffix.
                    tracing::debug!(
                        bot_id = %req.bot_id,
                        decision = attempt.token(),
                        code = code,
                        "replay cache did not reuse a plan"
                    );
                }
            }
            replay = attempt;
            observed_tree = tree;
        }

        let audit_row = NewComputerActionAudit {
            bot_id: req.bot_id.clone(),
            turn_id: String::new(),
            server_id: server_id.clone(),
            tool_name: format!("mcp__{server_id}__{}", req.tool_name),
            permission_level: permission_level_token(bot.computer.permission_level).to_string(),
            decision: decision.to_string(),
            // The documented token stays the prefix so nothing that reads it
            // has to learn a new vocabulary; the replay detail is appended
            // only when the cache was actually consulted.
            reason: replay.audit_reason(reason),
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

        // 7. Takeover holder park (no 180s HTTP limit), cancellable on
        //    shutdown or session stop.
        if let Some(ref cc) = self.computer_control {
            if cc.holder(&req.bot_id) != ComputerControlHolder::Bot {
                let admitted_epoch = cc.epoch(&req.bot_id);
                let mut shutdown_rx = self.shutdown_rx.clone();
                let clearance = match shutdown_rx.as_mut() {
                    Some(rx) => {
                        tokio::select! {
                            biased;
                            _ = wait_for_shutdown(rx) => None,
                            clearance = cc.wait_until_free(&req.bot_id, admitted_epoch) => Some(clearance),
                        }
                    }
                    None => Some(cc.wait_until_free(&req.bot_id, admitted_epoch).await),
                };
                match clearance {
                    Some(Clearance::Granted { .. }) => {}
                    Some(Clearance::Stopped { .. }) | None => {
                        let outcome = if clearance.is_none() {
                            "shutdown_cancelled"
                        } else {
                            "takeover_stopped"
                        };
                        self.clocks.record(&SixClocksEntry {
                            timestamp: Utc::now().to_rfc3339(),
                            bot_id: req.bot_id.clone(),
                            turn_id: None,
                            action_id,
                            tool_name: req.tool_name.clone(),
                            driver_wiring: DriverWiring::NamedPipeRpc,
                            flight_mode: flight_mode.to_string(),
                            outcome: outcome.to_string(),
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
                            "computer action '{}' cancelled while waiting for control ({outcome})",
                            req.tool_name
                        )));
                    }
                }
            }
        }

        // 8. Dispatch through McpManager and record six-clocks telemetry.
        //    A replay hit sends the rebuilt step batch through the very same
        //    middleware/manager door a planned call uses.
        let tool_fqn = format!("mcp__{server_id}__{}", req.tool_name);
        let replay_steps = replay.hit_steps().cloned();
        let dispatch_started = Instant::now();
        let call_res = match replay_steps {
            Some(steps) => self.mcp.call_tool_with_images(&tool_fqn, steps).await,
            None => self
                .mcp
                .call_tool_with_images(&tool_fqn, req.arguments.clone())
                .await,
        };
        let dispatch_ms = dispatch_started.elapsed().as_millis() as u64;
        let total_ms = total_started.elapsed().as_millis() as u64;

        match call_res {
            Ok(output) => {
                let is_hit = replay.is_hit();
                let outcome = match (is_hit, output.is_error) {
                    (true, false) => "replay_hit",
                    (true, true) => "replay_hit_tool_error",
                    (false, false) => "ok",
                    (false, true) => "tool_error",
                };
                self.clocks.record(&SixClocksEntry {
                    timestamp: Utc::now().to_rfc3339(),
                    bot_id: req.bot_id.clone(),
                    turn_id: None,
                    action_id,
                    tool_name: req.tool_name.clone(),
                    driver_wiring: DriverWiring::NamedPipeRpc,
                    flight_mode: flight_mode.to_string(),
                    outcome: outcome.to_string(),
                    observe_ms: None,
                    transport_ms: None,
                    // A verified hit spends zero planner steps; that zero is
                    // measured, not unknown, so it is recorded as such.
                    infer_ms: is_hit.then_some(0),
                    dispatch_ms: Some(dispatch_ms),
                    settle_ms: None,
                    feedback_ms: None,
                    approval_ms: Some(approval_ms),
                    total_ms: Some(total_ms),
                });

                if let ReplayAttempt::Hit { entry_id, .. } = &replay {
                    match self.db.touch_replay_entry(entry_id).await {
                        Ok(hits) => tracing::debug!(
                            bot_id = %req.bot_id,
                            replay_hits = hits,
                            "reused a verified computer_act plan"
                        ),
                        Err(err) => tracing::warn!(
                            bot_id = %req.bot_id,
                            entry_id = %entry_id,
                            error = %err,
                            "failed to record a replay hit"
                        ),
                    }
                } else if !output.is_error {
                    if let (Some(steps), Some(tree)) = (parsed_act.as_deref(), observed_tree.as_ref())
                    {
                        self.store_replay(
                            &req.arguments,
                            steps,
                            tree,
                            hard_class.is_some(),
                        )
                        .await;
                    }
                }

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
                    bot_id: req.bot_id.clone(),
                    turn_id: None,
                    action_id,
                    tool_name: req.tool_name.clone(),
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

#[cfg(test)]
mod tests;
