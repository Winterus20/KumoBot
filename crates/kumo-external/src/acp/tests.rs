use super::build_acp_command;
use super::command::normalize_absolute_cwd;
use super::models::extract_models_from_session_new;
use super::permission::AcpPermissionContext;
use super::updates::parse_session_update_events;
use super::{AcpClient, SessionNewParams};
use crate::ExternalAgentEvent;
use kumo_proto::{AcpPreset, ProviderConfig};
use kumo_proto::{ApprovalDecision, DecideApprovalRequest, EventEnvelope};
use kumo_provider::resolve_cli_binary;
use kumo_security::ApprovalGate;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast;
use uuid::Uuid;

use kumo_store::Db;

#[test]
fn antigravity_command_never_passes_model_effort_or_mode_cli_flags() {
    if resolve_cli_binary("agy").is_none() {
        return;
    }
    let cfg = ProviderConfig {
        acp_preset: Some(AcpPreset::Antigravity),
        acp_effort: Some("high".into()),
        acp_sandbox: Some(true),
        acp_agent: Some("coder".into()),
        ..Default::default()
    };
    let (_bin, args) = build_acp_command(AcpPreset::Antigravity, Some(&cfg)).unwrap();
    assert_eq!(args[0], "acp");
    assert!(args.contains(&"--sandbox".to_string()));
    assert!(args.contains(&"--agent".to_string()));
    assert!(!args
        .iter()
        .any(|a| a == "--model" || a == "--effort" || a == "--mode"));
}

#[test]
fn commandcode_command_uses_acp_arg() {
    if resolve_cli_binary("command-code").is_none() && resolve_cli_binary("cmdc").is_none() {
        return;
    }
    let (bin, args) = build_acp_command(AcpPreset::CommandCode, None).unwrap();
    assert_eq!(args, vec!["acp".to_string()]);
    let name = bin.file_name().unwrap().to_string_lossy().to_lowercase();
    assert!(
        !name.starts_with("cmd."),
        "bare cmd must never resolve: {name}"
    );
    assert!(
        !name.eq_ignore_ascii_case("cmd.exe"),
        "cmd.exe must never resolve"
    );
}

#[test]
fn cline_command_uses_acp_flag_without_auto_approve() {
    if resolve_cli_binary("cline").is_none() {
        return;
    }
    let (_bin, args) = build_acp_command(AcpPreset::Cline, None).unwrap();
    assert_eq!(args, vec!["--acp".to_string()]);
    assert!(!args.iter().any(|a| a.contains("auto-approve")));
}

#[test]
fn claude_code_command_uses_adapter_binary_without_args() {
    if resolve_cli_binary("claude-agent-acp").is_none() {
        return;
    }
    let (_bin, args) = build_acp_command(AcpPreset::ClaudeCode, None).unwrap();
    assert!(
        args.is_empty(),
        "adapter defaults, no claude --acp flag: {args:?}"
    );
}

#[tokio::test]
async fn acp_client_handles_handshake_model_fallback_streaming_permissions_and_cancel() {
    let Some(node_bin) = resolve_cli_binary("node") else {
        return;
    };

    let temp_dir = std::env::temp_dir().join(format!("kumo_acp_test_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let script_path = temp_dir.join("mock_acp.mjs");
    let mock_script = r#"
import readline from "node:readline";

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
let pendingPerm = null;
let slowTimer = null;

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);

  if (msg.id !== undefined && !msg.method) {
    // Response to server-initiated session/request_permission
    if (pendingPerm && msg.id === pendingPerm.id) {
      const outcome = msg.result?.outcome ?? {};
      const selected = outcome.optionId || outcome.outcome || "unknown";
      send({
        jsonrpc: "2.0",
        method: "session/update",
        params: {
          sessionId: "acp_sess_1",
          update: {
            sessionUpdate: "agent_message_chunk",
            content: { type: "text", text: `perm=${selected} ` }
          }
        }
      });
      const promptReqId = pendingPerm.promptReqId;
      pendingPerm = null;
      send({ jsonrpc: "2.0", id: promptReqId, result: { stopReason: "end_turn" } });
    }
    return;
  }

  if (msg.method === "initialize") {
    send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: 1 } });
  } else if (msg.method === "session/new") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        sessionId: "acp_sess_1",
        availableModels: [
          { modelId: "opencode/free-coder:free", name: "Free Coder" },
          { modelId: "gemini-4-neon", name: "Gemini 4 Neon" }
        ]
      }
    });
  } else if (msg.method === "session/set_config_option") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32601, message: "Method not found" }
    });
  } else if (msg.method === "session/set_model") {
    send({ jsonrpc: "2.0", id: msg.id, result: { modelId: msg.params?.modelId } });
  } else if (msg.method === "session/prompt") {
    const text = msg.params?.prompt?.[0]?.text ?? "";
    if (text === "slow") {
      slowTimer = setTimeout(() => {
        send({ jsonrpc: "2.0", id: msg.id, result: { stopReason: "end_turn" } });
      }, 15000);
      return;
    }
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_sess_1",
        update: {
          sessionUpdate: "usage_update",
          used: 4210,
          size: 200000,
          cost: { amount: 0.0134, currency: "USD" }
        }
      }
    });
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_sess_1",
        update: {
          sessionUpdate: "tool_call",
          toolCallId: "tc_1",
          kind: "execute",
          title: "Run unit test",
          status: "in_progress"
        }
      }
    });
    pendingPerm = { id: 9001, promptReqId: msg.id };
    send({
      jsonrpc: "2.0",
      id: 9001,
      method: "session/request_permission",
      params: {
        sessionId: "acp_sess_1",
        toolCall: { toolCallId: "tc_1", kind: "execute", title: "Run cargo test" },
        options: [
          { optionId: "allow_once", kind: "allow_once", name: "Allow" },
          { optionId: "reject_once", kind: "reject_once", name: "Reject" }
        ]
      }
    });
  } else if (msg.method === "session/cancel") {
    if (slowTimer) clearTimeout(slowTimer);
    process.exit(0);
  }
});
"#;
    std::fs::write(&script_path, mock_script).unwrap();

    let db = Db::open_in_memory().unwrap();
    let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(64);
    let gate = ApprovalGate::with_broadcaster(db, event_tx);

    // Auto-approve the incoming approval request from the mock ACP agent
    let gate_approver = gate.clone();
    let approver_task = tokio::spawn(async move {
        while let Ok(env) = event_rx.recv().await {
            if let kumo_proto::EventKind::ApprovalRequested { approval } = env.kind {
                gate_approver
                    .decide(
                        &approval.id,
                        DecideApprovalRequest {
                            decision: ApprovalDecision::Approve,
                            decided_by: "test-user".into(),
                            reason: None,
                        },
                    )
                    .await
                    .unwrap();
                break;
            }
        }
    });

    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let args = vec![script_path.to_string_lossy().to_string()];
    let client = AcpClient::spawn(
        "mock-acp",
        &node_bin,
        &args,
        Some(&temp_dir),
        &BTreeMap::new(),
        Some(tx),
        Some(AcpPermissionContext {
            approval_gate: gate.clone(),
            bot_id: "bot_acp_1".into(),
            timeout: Duration::from_secs(10),
            workspace_root: temp_dir.clone(),
        }),
        temp_dir.clone(),
    )
    .await
    .unwrap();

    let _init = client.initialize().await.unwrap();
    let sess = client
        .session_new(&SessionNewParams::new(temp_dir.clone()))
        .await
        .unwrap();
    assert_eq!(sess.models.len(), 2);
    assert!(sess.models[0].is_free);

    client
        .configure_session(&sess, "opencode/free-coder:free", None)
        .await;

    let _prompt_res = client.prompt(&sess.session_id, "run check").await.unwrap();
    let _ = approver_task.await;
    // Detach the event sink instead of terminating: the receiver channel must
    // close (turn loops end on channel close) even though the process lives.
    client.set_event_sink(None);

    let mut chunks = String::new();
    let mut saw_tool = false;
    let mut saw_approval = false;
    let mut saw_usage = None;
    while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
        match ev {
            ExternalAgentEvent::OutputChunk { text, .. } => chunks.push_str(&text),
            ExternalAgentEvent::ToolActivity { .. } => saw_tool = true,
            ExternalAgentEvent::ApprovalNeeded { .. } => saw_approval = true,
            ExternalAgentEvent::Usage {
                used_context,
                context_size,
                cost,
                currency,
                source,
                ..
            } => saw_usage = Some((used_context, context_size, cost, currency, source)),
            _ => {}
        }
    }
    assert!(saw_tool);
    assert!(saw_approval);
    assert!(chunks.contains("perm=allow_once"));

    // ACP v1 `usage_update` must surface as ExternalAgentEvent::Usage with the
    // context counters and the agent-reported cost plus its currency.
    let (used, size, cost, currency, source) = saw_usage.expect("usage_update event");
    assert_eq!(used, Some(4210));
    assert_eq!(size, Some(200_000));
    assert_eq!(cost, Some(0.0134));
    assert_eq!(currency.as_deref(), Some("USD"));
    assert_eq!(source, "acp");
    assert!(
        matches!(
            tokio::time::timeout(Duration::from_secs(2), rx.recv()).await,
            Ok(None)
        ),
        "event channel must close once the sink is detached, without terminate"
    );
    client.terminate().await;

    // Verify cancel path on slow prompt
    let client2 = AcpClient::spawn(
        "mock-acp-cancel",
        &node_bin,
        &args,
        Some(&temp_dir),
        &BTreeMap::new(),
        None,
        None,
        temp_dir.clone(),
    )
    .await
    .unwrap();
    let _ = client2.initialize().await.unwrap();
    let sess2 = client2
        .session_new(&SessionNewParams::new(temp_dir.clone()))
        .await
        .unwrap();
    let c2_clone = client2.clone();
    let sid2 = sess2.session_id.clone();
    let prompt_handle = tokio::spawn(async move { c2_clone.prompt(&sid2, "slow").await });
    tokio::time::sleep(Duration::from_millis(80)).await;
    client2.cancel(&sess2.session_id).await;
    let slow_res = prompt_handle.await.unwrap();
    assert!(slow_res.is_err());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn normalize_absolute_cwd_resolves_dot_without_verbatim_prefix() {
    let normalized = normalize_absolute_cwd(Path::new("."));
    assert!(
        normalized.is_absolute(),
        "expected absolute path, got: {}",
        normalized.display()
    );
    let text = normalized.to_string_lossy();
    assert!(!text.ends_with('.'), "trailing dot remained: {text}");
    assert!(
        !text.starts_with(r"\\?\"),
        "unexpected verbatim prefix in: {text}"
    );
}

#[test]
fn extract_models_collapses_agy_effort_variants_onto_base_models() {
    let res = serde_json::json!({
        "availableModels": [
            { "modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)" },
            { "modelId": "gemini-4-neon-xhigh", "name": "Gemini 4 Neon (XHigh)" },
            { "modelId": "gemini-4-neon-medium", "name": "Gemini 4 Neon (Medium)" },
            { "modelId": "gemini-4-neon-low", "name": "Gemini 4 Neon (Low)" },
            { "modelId": "gemini-4-carbon-high", "name": "Gemini 4 Carbon (High)" },
            { "modelId": "gemini-4-carbon-low", "name": "Gemini 4 Carbon (Low)" },
            { "modelId": "gemini-pro-orchestrator", "name": "Orchestrator (Carbon)" }
        ],
        "configOptions": [
            {
                "id": "model",
                "category": "model",
                "currentValue": "gemini-4-neon",
                "options": [
                    { "value": "gemini-4-neon", "name": "Gemini 4 Neon" },
                    { "value": "gemini-4-carbon", "name": "Gemini 4 Carbon" },
                    { "value": "gemini-pro-orchestrator", "name": "Orchestrator (Carbon)" }
                ]
            },
            {
                "id": "thought_level",
                "category": "thought_level",
                "currentValue": "high",
                "options": [
                    { "value": "low", "name": "Low" },
                    { "value": "medium", "name": "Medium" },
                    { "value": "high", "name": "High" },
                    { "value": "xhigh", "name": "Extra" }
                ]
            }
        ]
    });

    let (models, model_cfg, effort_cfg) = extract_models_from_session_new(&res);
    assert_eq!(model_cfg.as_deref(), Some("model"));
    assert_eq!(effort_cfg.as_deref(), Some("thought_level"));
    assert_eq!(models.len(), 3);

    let neon = models.iter().find(|m| m.id == "gemini-4-neon").unwrap();
    assert_eq!(
        neon.supported_efforts,
        vec!["low", "medium", "high", "xhigh"]
    );
    assert_eq!(neon.default_effort.as_deref(), Some("high"));

    let carbon = models.iter().find(|m| m.id == "gemini-4-carbon").unwrap();
    assert_eq!(carbon.supported_efforts, vec!["low", "high"]);
    assert_eq!(carbon.default_effort, None);

    let orch = models
        .iter()
        .find(|m| m.id == "gemini-pro-orchestrator")
        .unwrap();
    assert!(orch.supported_efforts.is_empty());
}

#[test]
fn extract_models_attaches_opencode_effort_to_current_model() {
    let res = serde_json::json!({
        "availableModels": [],
        "configOptions": [
            {
                "id": "model",
                "category": "model",
                "currentValue": "opencode/grok-code",
                "options": [
                    { "value": "opencode/grok-code", "name": "OpenCode / Grok Code Fast" },
                    { "value": "commandcode/qwen3", "name": "CommandCode / Qwen3" }
                ]
            },
            {
                "id": "effort",
                "category": "thought_level",
                "currentValue": "default",
                "options": [
                    { "value": "high", "name": "High" },
                    { "value": "max", "name": "Max" },
                    { "value": "default", "name": "Default" }
                ]
            }
        ]
    });

    let (models, _m, eff_cfg) = extract_models_from_session_new(&res);
    assert_eq!(eff_cfg.as_deref(), Some("effort"));
    let grok = models
        .iter()
        .find(|m| m.id == "opencode/grok-code")
        .unwrap();
    assert_eq!(grok.supported_efforts, vec!["high", "max"]);
    assert_eq!(grok.default_effort, None);

    let qwen = models.iter().find(|m| m.id == "commandcode/qwen3").unwrap();
    assert!(qwen.supported_efforts.is_empty());
}

#[test]
fn usage_update_reports_context_and_cost_in_its_own_currency() {
    let usd = serde_json::json!({
        "sessionId": "acp_sess_1",
        "update": {
            "sessionUpdate": "usage_update",
            "used": 4210,
            "size": 200000,
            "cost": { "amount": 0.0134, "currency": "USD" }
        }
    });
    let events = parse_session_update_events(&usd);
    assert_eq!(events.len(), 1);
    match &events[0] {
        ExternalAgentEvent::Usage {
            normalized,
            used_context,
            context_size,
            cost,
            currency,
            remaining_pct,
            reset_at,
            unlimited,
            source,
        } => {
            assert!(
                normalized.is_none(),
                "ACP reports context, not token buckets"
            );
            assert_eq!(*used_context, Some(4210));
            assert_eq!(*context_size, Some(200_000));
            assert_eq!(*cost, Some(0.0134));
            assert_eq!(currency.as_deref(), Some("USD"));
            assert!(remaining_pct.is_none());
            assert!(reset_at.is_none());
            assert!(unlimited.is_none());
            assert_eq!(source, "acp");
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // A non-USD currency is carried verbatim so the meter knows not to print dollars.
    let credits = serde_json::json!({
        "update": {
            "sessionUpdate": "usage_update",
            "used": 100,
            "size": 1000,
            "cost": { "amount": 12.5, "currency": "credits" }
        }
    });
    let events = parse_session_update_events(&credits);
    match &events[0] {
        ExternalAgentEvent::Usage { cost, currency, .. } => {
            assert_eq!(*cost, Some(12.5));
            assert_eq!(currency.as_deref(), Some("credits"));
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // No cost block: context fill only, and cost stays absent rather than zero.
    let no_cost = serde_json::json!({
        "update": { "sessionUpdate": "usage_update", "used": 10, "size": 20 }
    });
    match &parse_session_update_events(&no_cost)[0] {
        ExternalAgentEvent::Usage {
            cost,
            currency,
            used_context,
            context_size,
            ..
        } => {
            assert_eq!(*cost, None);
            assert_eq!(*currency, None);
            assert_eq!(*used_context, Some(10));
            assert_eq!(*context_size, Some(20));
        }
        other => panic!("unexpected event: {other:?}"),
    }
}
