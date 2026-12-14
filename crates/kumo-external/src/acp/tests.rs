use super::command::normalize_absolute_cwd;
use super::models::extract_models_from_session_new;
use super::permission::{handle_permission_request, AcpPermissionContext};
use super::updates::parse_session_update_events;
use super::{build_acp_command, build_acp_command_with, plan_acp_command, spawn_acp_child};
use super::{AcpClient, SessionNewParams};
use crate::manager::ExternalAgentManager;
use crate::ExternalAgentEvent;
use kumo_mcp::McpManager;
use kumo_proto::{
    AcpPreset, ApprovalDecision, BotProfile, BotRole, ComputerConfig, ComputerMode,
    ComputerPermissionLevel, CreateBotRequest, DecideApprovalRequest, EventEnvelope, EventKind,
    McpServerConfig, ProviderConfig, ProviderKind,
};
use kumo_provider::resolve_cli_binary;
use kumo_security::{ApprovalGate, PolicyEvidence, Vault};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, Notify};
use uuid::Uuid;

use kumo_store::Db;

#[test]
fn plan_acp_command_covers_every_builtin_preset_without_path() {
    // PATH-independent spawn shapes (audit 2026-12-12 MAJOR-2): the old
    // preset tests early-returned on hosts without the binaries, so a clean
    // CI host ran zero assertions for this whole block.
    let opencode = plan_acp_command(AcpPreset::OpenCode, None).unwrap();
    assert_eq!(opencode.primary, "opencode");
    assert_eq!(opencode.args, vec!["acp".to_string()]);
    assert!(opencode.fallbacks.is_empty());

    let commandcode = plan_acp_command(AcpPreset::CommandCode, None).unwrap();
    assert_eq!(commandcode.primary, "command-code");
    assert_eq!(commandcode.fallbacks, vec!["cmdc".to_string()]);
    assert_eq!(commandcode.args, vec!["acp".to_string()]);

    let cline = plan_acp_command(AcpPreset::Cline, None).unwrap();
    assert_eq!(cline.primary, "cline");
    assert_eq!(cline.args, vec!["--acp".to_string()]);
    assert!(!cline.args.iter().any(|a| a.contains("auto-approve")));

    let claude = plan_acp_command(AcpPreset::ClaudeCode, None).unwrap();
    assert_eq!(claude.primary, "claude-agent-acp");
    assert!(
        claude.args.is_empty(),
        "adapter defaults, no claude --acp flag: {:?}",
        claude.args
    );

    let kilo = plan_acp_command(AcpPreset::KiloCode, None).unwrap();
    assert_eq!(kilo.primary, "kilo");
    assert_eq!(kilo.args, vec!["acp".to_string()]);

    let grok = plan_acp_command(AcpPreset::Grok, None).unwrap();
    assert_eq!(grok.primary, "grok");
    assert_eq!(grok.args, vec!["agent".to_string(), "stdio".to_string()]);

    let cursor = plan_acp_command(AcpPreset::Cursor, None).unwrap();
    assert_eq!(cursor.primary, "cursor-agent");
    assert_eq!(cursor.args, vec!["acp".to_string()]);
    assert!(cursor.fallbacks.is_empty(), "only cursor-agent is resolved");
}

#[test]
fn antigravity_plan_never_passes_model_effort_or_mode_cli_flags() {
    let cfg = ProviderConfig {
        acp_preset: Some(AcpPreset::Antigravity),
        acp_effort: Some("high".into()),
        acp_sandbox: Some(true),
        acp_agent: Some("coder".into()),
        ..Default::default()
    };
    let plan = plan_acp_command(AcpPreset::Antigravity, Some(&cfg)).unwrap();
    assert_eq!(plan.primary, "agy");
    assert_eq!(plan.args[0], "acp");
    assert!(plan.args.contains(&"--sandbox".to_string()));
    assert!(plan.args.contains(&"--agent".to_string()));
    assert!(plan.args.contains(&"coder".to_string()));
    assert!(!plan
        .args
        .iter()
        .any(|a| a == "--model" || a == "--effort" || a == "--mode"));
}

#[test]
fn commandcode_resolution_prefers_command_code_over_cmdc() {
    // Both resolvable: the full name wins — this fixture proves the
    // priority order, not merely that the resolved name is not bare cmd.
    let both = |name: &str| -> Option<PathBuf> {
        match name {
            "command-code" => Some(PathBuf::from("/fake/command-code")),
            "cmdc" => Some(PathBuf::from("/fake/cmdc")),
            _ => None,
        }
    };
    let (bin, args) = build_acp_command_with(AcpPreset::CommandCode, None, &both).unwrap();
    assert_eq!(bin, PathBuf::from("/fake/command-code"));
    assert_eq!(args, vec!["acp".to_string()]);

    // Only the Windows alias: the fallback fires, still never bare cmd.
    let only_cmdc =
        |name: &str| -> Option<PathBuf> { (name == "cmdc").then(|| PathBuf::from("/fake/cmdc")) };
    let (bin, _) = build_acp_command_with(AcpPreset::CommandCode, None, &only_cmdc).unwrap();
    assert_eq!(bin, PathBuf::from("/fake/cmdc"));

    // Neither resolvable: the per-preset error, not a resolution guess.
    let none = |_: &str| -> Option<PathBuf> { None };
    let err = build_acp_command_with(AcpPreset::CommandCode, None, &none).unwrap_err();
    assert!(
        err.to_string().contains("command-code"),
        "error must name the missing CLI: {err}"
    );
}

#[test]
fn custom_plan_requires_and_passes_through_the_configured_command() {
    let cfg = ProviderConfig {
        acp_command: Some(" my-agent ".into()),
        acp_args: Some(vec!["--flag".into(), "value".into()]),
        ..Default::default()
    };
    let plan = plan_acp_command(AcpPreset::Custom, Some(&cfg)).unwrap();
    assert_eq!(plan.primary, "my-agent");
    assert_eq!(plan.args, vec!["--flag".to_string(), "value".to_string()]);

    // Blank/missing acp_command is an error before any PATH work.
    assert!(plan_acp_command(AcpPreset::Custom, None).is_err());
    let blank = ProviderConfig {
        acp_command: Some("   ".into()),
        ..Default::default()
    };
    assert!(plan_acp_command(AcpPreset::Custom, Some(&blank)).is_err());
}

#[test]
fn custom_plan_rejects_the_windows_shell_as_a_command() {
    // Bare cmd/cmd.exe (any case, optional path) is the Windows shell:
    // spawning it could only hang until the initialize timeout.
    for cmd in ["cmd", "cmd.exe", "CMD.EXE", r"C:\Windows\System32\cmd.exe"] {
        let cfg = ProviderConfig {
            acp_command: Some(cmd.into()),
            ..Default::default()
        };
        let err = plan_acp_command(AcpPreset::Custom, Some(&cfg)).unwrap_err();
        assert!(err.to_string().contains("Windows shell"), "{cmd}: {err}");
    }
}

#[test]
fn spawn_acp_child_rejects_a_missing_working_dir() {
    // codex audit MINOR-9: a missing cwd used to silently spawn in the
    // daemon's current_dir, diverging from the cwd the session reports.
    let missing = std::env::temp_dir().join("kumo-acp-missing-cwd-check");
    let _ = std::fs::remove_dir_all(&missing);
    let binary = std::env::temp_dir().join("kumo-acp-does-not-exist");
    let err = spawn_acp_child(&binary, &[], Some(&missing), &BTreeMap::new()).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn resolved_preset_commands_match_the_expected_binaries_when_present() {
    // Spawn-level smoke only: the plan shape above is PATH-independent; these
    // arms prove the real resolver finds the expected executable when the
    // host has it (and stay silent on a clean CI host by design).
    if let Some(expected) = resolve_cli_binary("agy") {
        let (bin, args) = build_acp_command(AcpPreset::Antigravity, None).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(args, vec!["acp".to_string()]);
    }
    if let Some(expected) = resolve_cli_binary("grok") {
        let (bin, args) = build_acp_command(AcpPreset::Grok, None).unwrap();
        assert_eq!(bin, expected);
        assert_eq!(args, vec!["agent".to_string(), "stdio".to_string()]);
        let name = bin.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(
            name.starts_with("grok"),
            "resolved binary must be the grok CLI: {name}"
        );
    }
    if let Some(expected) =
        resolve_cli_binary("command-code").or_else(|| resolve_cli_binary("cmdc"))
    {
        let (bin, args) = build_acp_command(AcpPreset::CommandCode, None).unwrap();
        assert_eq!(bin, expected);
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
    let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);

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
                            always: false,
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
            permission_level: ComputerPermissionLevel::AskAll,
            db: db.clone(),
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

    // set_config_option is rejected by the mock, session/set_model accepts:
    // configure succeeds with no warnings.
    let configure_warnings = client
        .configure_session(&sess, "opencode/free-coder:free", None)
        .await
        .unwrap();
    assert!(configure_warnings.is_empty());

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

#[tokio::test]
async fn acp_initialize_authenticates_non_terminal_method_before_prompt() {
    // Regression: the `authenticate` seam used to be dead (callers drop the
    // InitializeInfo). initialize() must itself drive the first advertised
    // non-terminal auth method and must never send terminal methods there.
    let Some(node_bin) = resolve_cli_binary("node") else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_auth_test_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let script_path = temp_dir.join("mock_acp_auth.mjs");
    let mock_script = r#"
import readline from "node:readline";

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
let authCalls = [];

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);

  if (msg.method === "initialize") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        protocolVersion: 1,
        authMethods: [
          { id: "opencode-login", name: "OpenCode login", type: "terminal" },
          { id: "api-key-login", name: "API key login", type: "agent" }
        ]
      }
    });
  } else if (msg.method === "authenticate") {
    authCalls.push(msg.params?.methodId ?? "?");
    send({ jsonrpc: "2.0", id: msg.id, result: {} });
  } else if (msg.method === "session/new") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        sessionId: "acp_sess_auth",
        availableModels: [{ modelId: "m1", name: "M1" }]
      }
    });
  } else if (msg.method === "session/prompt") {
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_sess_auth",
        update: {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: `auth=${authCalls.join(",")}` }
        }
      }
    });
    send({ jsonrpc: "2.0", id: msg.id, result: { stopReason: "end_turn" } });
  }
});
"#;
    std::fs::write(&script_path, mock_script).unwrap();

    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let args = vec![script_path.to_string_lossy().to_string()];
    let client = AcpClient::spawn(
        "mock-acp-auth",
        &node_bin,
        &args,
        Some(&temp_dir),
        &BTreeMap::new(),
        Some(tx),
        None,
        temp_dir.clone(),
    )
    .await
    .unwrap();

    let init = client.initialize().await.unwrap();
    assert_eq!(init.auth_methods.len(), 2);
    let sess = client
        .session_new(&SessionNewParams::new(temp_dir.clone()))
        .await
        .unwrap();
    let outcome = client.prompt(&sess.session_id, "hello").await.unwrap();
    assert!(outcome.is_end_turn());

    client.set_event_sink(None);
    let mut chunks = String::new();
    while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
        if let ExternalAgentEvent::OutputChunk { text, .. } = ev {
            chunks.push_str(&text);
        }
    }
    assert!(
        chunks.contains("auth=api-key-login"),
        "non-terminal method must be authenticated during initialize: {chunks}"
    );
    assert!(
        !chunks.contains("opencode-login"),
        "terminal method must not be sent to authenticate: {chunks}"
    );

    client.terminate().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn acp_configure_session_errors_when_agent_rejects_explicit_model() {
    // Regression: an explicitly requested model rejected by both
    // session/set_config_option and session/set_model must fail the turn,
    // not silently continue on the session-default model. A requested
    // effort with no advertised effort config must warn, not skip silently.
    let Some(node_bin) = resolve_cli_binary("node") else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_model_test_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let script_path = temp_dir.join("mock_acp_model.mjs");
    let mock_script = r#"
import readline from "node:readline";

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);

  if (msg.method === "initialize") {
    send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: 1 } });
  } else if (msg.method === "session/new") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        sessionId: "acp_sess_reject",
        availableModels: [{ modelId: "default-model", name: "Default" }],
        configOptions: [
          {
            id: "model",
            category: "model",
            currentValue: "default-model",
            options: [{ value: "default-model", name: "Default" }]
          }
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
    send({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32001, message: "unknown model" }
    });
  }
});
"#;
    std::fs::write(&script_path, mock_script).unwrap();

    let args = vec![script_path.to_string_lossy().to_string()];
    let client = AcpClient::spawn(
        "mock-acp-model-reject",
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

    client.initialize().await.unwrap();
    let sess = client
        .session_new(&SessionNewParams::new(temp_dir.clone()))
        .await
        .unwrap();
    assert!(sess.effort_config_id.is_none());

    // Requested effort, but the agent advertises no effort config option.
    let warnings = client
        .configure_session(&sess, "auto", Some("high"))
        .await
        .unwrap();
    assert_eq!(warnings.len(), 1, "warnings: {warnings:?}");
    assert!(warnings[0].contains("high"), "warnings: {warnings:?}");
    assert!(
        warnings[0].contains("effort config"),
        "warnings: {warnings:?}"
    );

    // Explicit model rejected by both selection paths: hard error.
    let err = client
        .configure_session(&sess, "no-such-model", None)
        .await
        .unwrap_err();
    let message = err.to_string();
    assert!(message.contains("no-such-model"), "error: {message}");
    assert!(message.contains("session/set_model"), "error: {message}");

    client.terminate().await;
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

// ---------------------------------------------------------------------------
// Persistent ACP cache: reuse vs evict harness (audit MAJOR-2).
//
// These tests drive the real `ExternalAgentManager::run_bot_turn` fast path
// with a Node ACP mock (the same script pattern as the client tests above):
// the mock appends `start <pid>` to a spawn log on every launch, so process
// reuse and eviction are observable from the test side.
// ---------------------------------------------------------------------------

const MOCK_ACP_SPAWN_LOG: &str = "spawn.log";
const MOCK_ACP_FAIL_MARKER: &str = "fail-handshake";
const MOCK_ACP_METHOD_LOG: &str = "methods.log";
const MOCK_ACP_CAPS: &str = "caps.json";
const MOCK_ACP_SCRIPT: &str = r#"
import fs from "node:fs";
import readline from "node:readline";

const spawnLog = process.argv[2] ?? "";
const failMarker = process.argv[3] ?? "";
const methodLog = process.argv[4] ?? "";
const capsFile = process.argv[5] ?? "";
if (spawnLog) fs.appendFileSync(spawnLog, `start ${process.pid}\n`);
const failHandshake = failMarker ? fs.existsSync(failMarker) : false;

// Capabilities are fixed per process: tests write the caps file before the
// first spawn. An empty object advertises nothing (load/resume/close off).
let agentCapabilities = {};
if (capsFile) {
  try {
    agentCapabilities = JSON.parse(fs.readFileSync(capsFile, "utf8")) || {};
  } catch {
    agentCapabilities = {};
  }
}

// Each process mints its own session id on `session/new`
// (`sess_new_<pid>_<counter>`): the pid distinguishes mints from
// different processes, and the counter distinguishes successive mints
// within one process (the counter resets per process, so every
// process's first mint ends in `_1`). A test can therefore tell a
// preserved identity apart from a recreated one.
let sessionCounter = 0;
function mintSessionId() {
  sessionCounter += 1;
  return `sess_new_${process.pid}_${sessionCounter}`;
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });

function send(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  // Method log: one line per client -> agent request, so tests can prove
  // which lifecycle calls actually happened (session/new vs load vs resume
  // vs close) instead of inferring it from process counts alone.
  if (msg.method && methodLog) fs.appendFileSync(methodLog, `${msg.method}\n`);
  if (msg.id === undefined || msg.method === undefined) return;

  if (msg.method === "initialize") {
    if (failHandshake) {
      send({ jsonrpc: "2.0", id: msg.id, error: { code: -32603, message: "mock initialize refused" } });
      return;
    }
    send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: 1, agentCapabilities } });
  } else if (msg.method === "session/new") {
    send({ jsonrpc: "2.0", id: msg.id, result: { sessionId: mintSessionId() } });
  } else if (msg.method === "session/load") {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: { sessionId: msg.params?.sessionId ?? mintSessionId() }
    });
  } else if (msg.method === "session/resume") {
    // Test knob: `sessionCapabilities.resume.resumeFails` makes the mock
    // refuse resume, proving the fresh-spawn fallback to session/new. A
    // presence-only capability check still sees `resume` as advertised.
    const resumeCap = agentCapabilities?.sessionCapabilities?.resume;
    if (resumeCap && resumeCap.resumeFails === true) {
      send({
        jsonrpc: "2.0",
        id: msg.id,
        error: { code: -32002, message: "mock: unknown session after restart" }
      });
      return;
    }
    send({
      jsonrpc: "2.0",
      id: msg.id,
      result: { sessionId: msg.params?.sessionId ?? mintSessionId() }
    });
  } else if (msg.method === "session/close") {
    send({ jsonrpc: "2.0", id: msg.id, result: {} });
  } else if (msg.method === "session/prompt") {
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: msg.params?.sessionId ?? mintSessionId(),
        update: {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: "pong" }
        }
      }
    });
    send({ jsonrpc: "2.0", id: msg.id, result: { stopReason: "end_turn" } });
  } else {
    send({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32601, message: `mock: ${msg.method} unsupported` }
    });
  }
});
"#;

struct MockAcpFixture {
    script: PathBuf,
    spawn_log: PathBuf,
    fail_marker: PathBuf,
    method_log: PathBuf,
    caps_file: PathBuf,
}

impl MockAcpFixture {
    fn write(temp_dir: &Path) -> Self {
        let script = temp_dir.join("mock_acp_evict.mjs");
        std::fs::write(&script, MOCK_ACP_SCRIPT).unwrap();
        Self {
            script,
            spawn_log: temp_dir.join(MOCK_ACP_SPAWN_LOG),
            fail_marker: temp_dir.join(MOCK_ACP_FAIL_MARKER),
            method_log: temp_dir.join(MOCK_ACP_METHOD_LOG),
            caps_file: temp_dir.join(MOCK_ACP_CAPS),
        }
    }

    /// Advertise exactly the given `agentCapabilities` object. Must be
    /// written before the process spawns: the mock snapshots it at start.
    fn advertise(&self, capabilities: serde_json::Value) {
        std::fs::write(&self.caps_file, capabilities.to_string()).unwrap();
    }

    fn method_calls(&self, method: &str) -> usize {
        std::fs::read_to_string(&self.method_log)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.trim() == method)
            .count()
    }
}

/// Node is required for the ACP mock. A host without it must stay visible
/// in CI logs instead of silently passing: print a SKIP marker with the
/// test name and return without panicking.
fn require_node(test_name: &str) -> Option<PathBuf> {
    match resolve_cli_binary("node") {
        Some(bin) => Some(bin),
        None => {
            eprintln!("SKIP {test_name}: node not found on PATH; ACP mock not run");
            None
        }
    }
}

/// Seed the bot row before building the manager: `external_sessions.bot_id`
/// is a foreign key onto `bots(id)`, so without the row every
/// `upsert_external_session` is rejected and the load/resume capability
/// tests would observe no stored session at all. The generated id replaces
/// the fixture id on the caller's profile.
async fn mock_acp_manager_for_bot(
    temp_dir: &Path,
    mcp: Arc<McpManager>,
    bot: &mut BotProfile,
) -> ExternalAgentManager {
    let db = Db::open_in_memory().unwrap();
    let created = db
        .create_bot(CreateBotRequest {
            name: bot.name.clone(),
            role: Some(bot.role),
            provider: bot.provider,
            model: bot.model.clone(),
            base_url: bot.base_url.clone(),
            provider_config: bot.provider_config.clone(),
            system_prompt: bot.system_prompt.clone(),
            is_primary: Some(false),
            enabled_plugins: Some(Vec::new()),
            max_delegation_depth: Some(0),
            appearance: Some(Default::default()),
            computer: Some(bot.computer.clone()),
        })
        .await
        .unwrap();
    bot.id = created.id;
    let vault = Vault::open(temp_dir.join("vault.json"), Some("test-master-key")).unwrap();
    let (event_tx, _event_rx) = broadcast::channel::<EventEnvelope>(64);
    let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
    ExternalAgentManager::new(vault, gate, temp_dir, db).with_mcp_manager(mcp)
}

fn mock_acp_bot(
    node_bin: &Path,
    fixture: &MockAcpFixture,
    mode: ComputerMode,
    allowlist: &[&str],
) -> BotProfile {
    BotProfile {
        id: "bot_acp_evict".into(),
        name: "ACP evict fixture".into(),
        role: BotRole::Worker,
        provider: ProviderKind::AcpExternal,
        // "auto" makes configure_session skip the model request entirely.
        model: "auto".into(),
        base_url: None,
        provider_config: Some(ProviderConfig {
            acp_preset: Some(AcpPreset::Custom),
            acp_command: Some(node_bin.to_string_lossy().to_string()),
            acp_args: Some(vec![
                fixture.script.to_string_lossy().to_string(),
                fixture.spawn_log.to_string_lossy().to_string(),
                fixture.fail_marker.to_string_lossy().to_string(),
                fixture.method_log.to_string_lossy().to_string(),
                fixture.caps_file.to_string_lossy().to_string(),
            ]),
            ..Default::default()
        }),
        system_prompt: String::new(),
        is_primary: false,
        enabled_plugins: Vec::new(),
        max_delegation_depth: 0,
        appearance: Default::default(),
        computer: ComputerConfig {
            mode,
            mcp_servers: allowlist.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        },
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn mcp_server(id: &str, enabled: bool, env_value: &str) -> McpServerConfig {
    McpServerConfig {
        id: id.into(),
        name: format!("name-{id}"),
        // Never spawned here: the mock ACP agent ignores `mcpServers`,
        // and `enabled_configs` reports user intent regardless.
        command: "kumo-external-test-no-such-binary".into(),
        args: Vec::new(),
        env: BTreeMap::from([("KEY".to_string(), env_value.to_string())]),
        enabled,
    }
}

async fn run_turn_collecting(
    manager: &ExternalAgentManager,
    bot: &BotProfile,
    prompt: &str,
) -> Result<Vec<String>, String> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let result = manager.run_bot_turn(bot, &bot.id, prompt, tx).await;
    let mut chunks = Vec::new();
    while let Ok(Some(event)) = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await {
        if let ExternalAgentEvent::OutputChunk { text, .. } = event {
            chunks.push(text);
        }
    }
    result.map(|()| chunks).map_err(|err| err.to_string())
}

fn spawn_pids(spawn_log: &Path) -> Vec<u32> {
    std::fs::read_to_string(spawn_log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            line.strip_prefix("start ")
                .and_then(|pid| pid.trim().parse::<u32>().ok())
        })
        .collect()
}

/// OS-level liveness for a mock ACP child. The client keeps its own alive
/// flag private, so the harness proves process death through the OS.
fn process_is_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output();
        match output {
            Ok(output) => String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\"")),
            Err(_) => false,
        }
    }
}

async fn wait_until_dead(pid: u32, timeout: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if !process_is_alive(pid) {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn same_acp_client(a: &AcpClient, b: &AcpClient) -> bool {
    Arc::ptr_eq(&a.inner, &b.inner)
}

#[tokio::test]
async fn acp_fast_path_reuses_the_same_process_while_the_mcp_signature_matches() {
    let Some(node_bin) =
        require_node("acp_fast_path_reuses_the_same_process_while_the_mcp_signature_matches")
    else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_evict_reuse_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    // No capabilities advertised: load/resume/close must stay unused.
    fixture.advertise(json!({}));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    // Off + empty allowlist: the enabled general server still rides along,
    // so this fixture also proves the Major-3 general-server rule.
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        1,
        "one process after turn 1"
    );
    assert_eq!(
        fixture.method_calls("session/new"),
        1,
        "turn 1 creates exactly one session"
    );
    let first_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("turn 1 caches the live client");

    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_ok(), "turn 2: {second:?}");
    assert!(
        second.unwrap().join("").contains("pong"),
        "second prompt must run on the reused session"
    );
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        1,
        "matching signature must reuse the process instead of respawning"
    );
    let second_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("turn 2 re-caches the live client");
    assert!(
        same_acp_client(&first_client, &second_client),
        "both turns must be served by the same AcpClient"
    );

    // m6(b): the reused turn must not create or load a session. The mock's
    // method log is the ground truth: counts are unchanged by turn 2.
    assert_eq!(
        fixture.method_calls("session/new"),
        1,
        "reuse must not create a second session"
    );
    assert_eq!(
        fixture.method_calls("session/load"),
        0,
        "reuse must not load a session"
    );
    assert_eq!(fixture.method_calls("session/resume"), 0);
    assert_eq!(fixture.method_calls("session/close"), 0);
    assert_eq!(
        fixture.method_calls("session/prompt"),
        2,
        "two prompt turns"
    );

    second_client.terminate().await;
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn acp_signature_change_evicts_and_kills_the_old_process() {
    let Some(node_bin) = require_node("acp_signature_change_evicts_and_kills_the_old_process")
    else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_evict_env_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    // Capability-free agent: no resume (so the eviction branch runs), no
    // loadSession (so the fresh spawn must not session/load a stored id),
    // and no close (so eviction terminates only).
    fixture.advertise(json!({}));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    let pids = spawn_pids(&fixture.spawn_log);
    assert_eq!(pids.len(), 1);
    let old_pid = pids[0];
    let old_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("turn 1 caches the live client");

    // Editing the active server's env changes its signature summary.
    mcp.add_or_update_server(mcp_server("alpha", true, "v2"))
        .await;

    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_ok(), "turn 2: {second:?}");
    // m6(a): the second spawn really happened.
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        2,
        "a changed active list must spawn a fresh process"
    );
    // R2 capability gate: a stored session id exists, but the agent does
    // not advertise loadSession, so a new session must be created instead.
    assert_eq!(
        fixture.method_calls("initialize"),
        2,
        "both spawns handshake"
    );
    assert_eq!(
        fixture.method_calls("session/new"),
        2,
        "the fresh spawn creates a new session"
    );
    assert_eq!(
        fixture.method_calls("session/load"),
        0,
        "loadSession is unadvertised: session/load must not be called"
    );
    assert_eq!(
        fixture.method_calls("session/resume"),
        0,
        "resume is unadvertised: session/resume must not be called"
    );
    // m6(c): the agent does not advertise session/close, so the eviction
    // intent is terminate-only (the agent's stored history is left intact).
    assert_eq!(
        fixture.method_calls("session/close"),
        0,
        "close is unadvertised: eviction must terminate without session/close"
    );
    assert_eq!(fixture.method_calls("session/prompt"), 2);

    // The evicted process is gone: the cached client refuses requests and
    // the OS no longer reports the child pid.
    let prompt_err = old_client
        .prompt(&format!("sess_new_{old_pid}_1"), "again")
        .await
        .expect_err("the evicted client must be dead");
    assert!(
        prompt_err.to_string().contains("not running"),
        "evicted client error: {prompt_err}"
    );
    assert!(
        wait_until_dead(old_pid, Duration::from_secs(10)).await,
        "evicted child pid {old_pid} must die"
    );

    let new_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("the fresh process is cached again");
    assert!(!same_acp_client(&old_client, &new_client));
    new_client.terminate().await;
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn acp_failed_fresh_spawn_after_eviction_leaves_no_cached_process() {
    let Some(node_bin) =
        require_node("acp_failed_fresh_spawn_after_eviction_leaves_no_cached_process")
    else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_evict_fail_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    fixture.advertise(json!({}));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    let pids = spawn_pids(&fixture.spawn_log);
    assert_eq!(pids.len(), 1);
    let old_pid = pids[0];
    let old_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("turn 1 caches the live client");

    // Disabling the server changes the signature (evict) and the marker
    // makes the replacement handshake fail.
    mcp.add_or_update_server(mcp_server("alpha", false, "v1"))
        .await;
    std::fs::write(&fixture.fail_marker, "fail").unwrap();

    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_err(), "the refused handshake must fail the turn");
    assert!(
        manager.cached_acp_client_for_test(&bot.id).is_none(),
        "a failed fresh spawn must leave the cache empty"
    );
    // m6(a): the replacement spawn is real (its handshake is the failure).
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        2,
        "the failed replacement still counts as a second spawn"
    );
    assert_eq!(fixture.method_calls("initialize"), 2);
    assert_eq!(
        fixture.method_calls("session/new"),
        1,
        "the failed spawn dies before session/new"
    );
    assert_eq!(
        fixture.method_calls("session/load"),
        0,
        "loadSession is unadvertised even on the failed replacement"
    );
    assert_eq!(
        fixture.method_calls("session/close"),
        0,
        "close is unadvertised: eviction terminates only"
    );

    let prompt_err = old_client
        .prompt(&format!("sess_new_{old_pid}_1"), "again")
        .await
        .expect_err("the evicted client must be dead");
    assert!(prompt_err.to_string().contains("not running"));

    assert!(
        wait_until_dead(old_pid, Duration::from_secs(10)).await,
        "evicted child pid {old_pid} must die"
    );
    // The failed replacement process must not linger either, so every pid
    // the mock recorded is dead once the turn returned.
    for pid in spawn_pids(&fixture.spawn_log) {
        assert!(
            wait_until_dead(pid, Duration::from_secs(10)).await,
            "failed-handshake child pid {pid} must die"
        );
    }

    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn acp_signature_change_resumes_in_process_when_advertised() {
    // m4: with `sessionCapabilities.resume`, a changed MCP signature must
    // re-attach the same live process/session instead of evict+respawn. The
    // session keeps its context and no cold handshake is paid.
    let Some(node_bin) = require_node("acp_signature_change_resumes_in_process_when_advertised")
    else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_evict_resume_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    // Resume-capable agent; close is advertised too, to prove the resume
    // path does not close (the process stays alive and is reused).
    fixture.advertise(json!({
        "sessionCapabilities": { "resume": {}, "close": {} }
    }));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    assert_eq!(spawn_pids(&fixture.spawn_log).len(), 1);
    assert_eq!(fixture.method_calls("session/new"), 1);
    let first_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("turn 1 caches the live client");

    mcp.add_or_update_server(mcp_server("alpha", true, "v2"))
        .await;
    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_ok(), "turn 2: {second:?}");
    assert!(
        second.unwrap().join("").contains("pong"),
        "the resumed session must serve the second prompt"
    );
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        1,
        "resume must not spawn a replacement process"
    );
    let second_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("the resumed process stays cached");
    assert!(
        same_acp_client(&first_client, &second_client),
        "resume must keep the same AcpClient"
    );
    assert_eq!(
        fixture.method_calls("session/resume"),
        1,
        "the signature change must resume the live session"
    );
    assert_eq!(
        fixture.method_calls("session/new"),
        1,
        "resume must not create a second session"
    );
    assert_eq!(fixture.method_calls("session/load"), 0);
    assert_eq!(
        fixture.method_calls("session/close"),
        0,
        "a successful resume must not close the session"
    );
    assert_eq!(fixture.method_calls("initialize"), 1);
    assert_eq!(fixture.method_calls("session/prompt"), 2);

    second_client.terminate().await;
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn acp_eviction_closes_and_loads_when_capabilities_are_advertised() {
    // R2 positive path + m6(c) proof: with `loadSession` and
    // `sessionCapabilities.close` advertised, a signature change evicts,
    // closes the old session, and the fresh spawn re-loads the persisted
    // session id instead of starting a brand-new one.
    let Some(node_bin) =
        require_node("acp_eviction_closes_and_loads_when_capabilities_are_advertised")
    else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_evict_load_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    // No resume: force the eviction branch. Close advertised: eviction must
    // prove the capability-gated close really fires.
    fixture.advertise(json!({
        "loadSession": true,
        "sessionCapabilities": { "close": {} }
    }));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    assert_eq!(spawn_pids(&fixture.spawn_log).len(), 1);
    assert_eq!(fixture.method_calls("session/new"), 1);
    let old_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("turn 1 caches the live client");

    mcp.add_or_update_server(mcp_server("alpha", true, "v2"))
        .await;
    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_ok(), "turn 2: {second:?}");
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        2,
        "a resume-less agent must evict and respawn"
    );
    assert_eq!(fixture.method_calls("initialize"), 2);
    assert_eq!(
        fixture.method_calls("session/close"),
        1,
        "advertised close must be called once on the evicted session"
    );
    assert_eq!(
        fixture.method_calls("session/load"),
        1,
        "the fresh spawn must reload the stored session, not recreate it"
    );
    assert_eq!(
        fixture.method_calls("session/new"),
        1,
        "only turn 1 creates a session"
    );
    assert_eq!(fixture.method_calls("session/resume"), 0);
    assert_eq!(fixture.method_calls("session/prompt"), 2);

    let new_client = manager
        .cached_acp_client_for_test(&bot.id)
        .expect("the reloaded process is cached again");
    assert!(!same_acp_client(&old_client, &new_client));
    new_client.terminate().await;
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

/// Drives the same fresh-spawn bootstrap three ways: a resume-only agent, a
/// resume-only agent whose resume is refused, and an agent advertising both
/// `loadSession` and `sessionCapabilities.resume`. All three begin by
/// evicting the live process the way a daemon restart would (cache dropped,
/// `external_sessions` row kept), so the stored session id is the only
/// handle the new process has.
#[tokio::test]
async fn acp_fresh_spawn_resumes_the_stored_session_when_only_resume_is_advertised() {
    // R2 risk 1: a resume-only agent (no `loadSession`) used to throw the
    // stored session id away on every fresh spawn. The stash rebuilds
    // context from the last 8 messages only; `session/resume` is the
    // protocol-level re-attach and must be tried first.
    let Some(node_bin) =
        require_node("acp_fresh_spawn_resumes_the_stored_session_when_only_resume_is_advertised")
    else {
        return;
    };

    let temp_dir = std::env::temp_dir().join(format!(
        "kumo_acp_restart_resume_{}",
        Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    // Resume advertised, loadSession absent, close absent: the fresh spawn
    // has exactly one re-attach option.
    fixture.advertise(json!({ "sessionCapabilities": { "resume": {} } }));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    assert_eq!(fixture.method_calls("session/new"), 1);
    let stored = manager
        .db_for_test()
        .get_external_session(&bot.id)
        .await
        .unwrap()
        .expect("turn 1 persists the session binding");
    assert!(
        stored.session_id.starts_with("sess_new_"),
        "turn 1 mints a per-process session id, got: {}",
        stored.session_id
    );
    assert_ne!(stored.session_id, "sess_evict");

    manager.evict_acp_for_restart_for_test(&bot.id).await;
    assert!(
        manager.cached_acp_client_for_test(&bot.id).is_none(),
        "the restart stand-in must leave no live process"
    );

    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_ok(), "turn 2: {second:?}");
    assert!(
        second.unwrap().join("").contains("pong"),
        "the resumed session must serve the second prompt"
    );
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        2,
        "the second turn bootstraps a genuinely fresh process"
    );
    assert_eq!(
        fixture.method_calls("session/resume"),
        1,
        "resume-only agent: session/resume is the re-attach path"
    );
    assert_eq!(
        fixture.method_calls("session/new"),
        1,
        "a successful resume must not create a second session"
    );
    assert_eq!(
        fixture.method_calls("session/load"),
        0,
        "loadSession is not advertised, so it must never be called"
    );
    let after = manager
        .db_for_test()
        .get_external_session(&bot.id)
        .await
        .unwrap()
        .expect("a successful resume must not delete the binding row");
    assert_eq!(
        after.session_id, stored.session_id,
        "the stored session identity survives the resume"
    );

    if let Some(client) = manager.cached_acp_client_for_test(&bot.id) {
        client.terminate().await;
    }
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn acp_fresh_spawn_falls_back_to_session_new_when_resume_is_refused() {
    // The unverified assumption from R2: `session/resume` may only be valid
    // inside the process that created the session. An agent that advertises
    // it and then refuses it must degrade to *today's* behaviour
    // (`session/new`), never to a failed turn and never to a silent claim
    // that history was restored.
    let Some(node_bin) =
        require_node("acp_fresh_spawn_falls_back_to_session_new_when_resume_is_refused")
    else {
        return;
    };

    let temp_dir = std::env::temp_dir().join(format!(
        "kumo_acp_restart_refused_{}",
        Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    // `resumeFails` is a mock-only knob on the resume capability object:
    // presence still advertises the method, the handler answers -32002
    // ("unknown session after restart"), the real refusal shape.
    fixture.advertise(json!({ "sessionCapabilities": { "resume": { "resumeFails": true } } }));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    assert_eq!(fixture.method_calls("session/new"), 1);
    let stored = manager
        .db_for_test()
        .get_external_session(&bot.id)
        .await
        .unwrap()
        .expect("turn 1 persists the session binding");
    assert!(
        stored.session_id.starts_with("sess_new_"),
        "turn 1 mints a per-process session id, got: {}",
        stored.session_id
    );

    manager.evict_acp_for_restart_for_test(&bot.id).await;

    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_ok(), "turn 2: {second:?}");
    assert_eq!(
        spawn_pids(&fixture.spawn_log).len(),
        2,
        "a refused resume must not respawn a third process"
    );
    let pids = spawn_pids(&fixture.spawn_log);
    assert_ne!(
        pids[0], pids[1],
        "the fallback runs in a genuinely fresh process (different pid)"
    );
    assert_eq!(
        fixture.method_calls("session/resume"),
        1,
        "the probe is attempted exactly once"
    );
    assert_eq!(
        fixture.method_calls("session/new"),
        2,
        "the refused probe falls back to a new session"
    );
    assert_eq!(fixture.method_calls("session/load"), 0);
    assert_eq!(
        fixture.method_calls("session/prompt"),
        2,
        "the fallback still serves the turn"
    );
    let after = manager
        .db_for_test()
        .get_external_session(&bot.id)
        .await
        .unwrap()
        .expect("the fallback re-persists the binding");
    assert_ne!(
        after.session_id, stored.session_id,
        "the fallback session/new must mint a fresh identity (the old handle is gone)"
    );
    assert!(
        after.session_id.starts_with("sess_new_"),
        "the fallback points at the new process's minted id, got: {}",
        after.session_id
    );
    assert_ne!(after.session_id, "sess_evict");

    if let Some(client) = manager.cached_acp_client_for_test(&bot.id) {
        client.terminate().await;
    }
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn acp_fresh_spawn_prefers_session_load_when_both_lifecycle_calls_are_advertised() {
    // Ordering lock: `session/load` (which replays history as updates) stays
    // the first choice whenever it is advertised. The resume probe added for
    // risk 1 must never pre-empt it, and the existing eviction+load path
    // (no resume advertised) keeps working unchanged.
    let Some(node_bin) = require_node(
        "acp_fresh_spawn_prefers_session_load_when_both_lifecycle_calls_are_advertised",
    ) else {
        return;
    };

    let temp_dir =
        std::env::temp_dir().join(format!("kumo_acp_restart_load_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let fixture = MockAcpFixture::write(&temp_dir);
    fixture.advertise(json!({
        "loadSession": true,
        "sessionCapabilities": { "resume": {} }
    }));

    let mcp = Arc::new(McpManager::new());
    mcp.add_or_update_server(mcp_server("alpha", true, "v1"))
        .await;
    let mut bot = mock_acp_bot(&node_bin, &fixture, ComputerMode::Off, &[]);
    let manager = mock_acp_manager_for_bot(&temp_dir, mcp.clone(), &mut bot).await;

    let first = run_turn_collecting(&manager, &bot, "one").await;
    assert!(first.is_ok(), "turn 1: {first:?}");
    assert_eq!(fixture.method_calls("session/new"), 1);
    let stored = manager
        .db_for_test()
        .get_external_session(&bot.id)
        .await
        .unwrap()
        .expect("turn 1 persists the session binding");
    assert!(
        stored.session_id.starts_with("sess_new_"),
        "turn 1 mints a per-process session id, got: {}",
        stored.session_id
    );

    manager.evict_acp_for_restart_for_test(&bot.id).await;

    let second = run_turn_collecting(&manager, &bot, "two").await;
    assert!(second.is_ok(), "turn 2: {second:?}");
    assert_eq!(spawn_pids(&fixture.spawn_log).len(), 2);
    assert_eq!(
        fixture.method_calls("session/load"),
        1,
        "loadSession wins whenever it is advertised"
    );
    assert_eq!(
        fixture.method_calls("session/resume"),
        0,
        "resume must not pre-empt or trail a successful load"
    );
    assert_eq!(fixture.method_calls("session/new"), 1);
    let after = manager
        .db_for_test()
        .get_external_session(&bot.id)
        .await
        .unwrap()
        .expect("the loaded session stays bound");
    assert_eq!(
        after.session_id, stored.session_id,
        "the loaded session identity is preserved across the fresh spawn"
    );

    if let Some(client) = manager.cached_acp_client_for_test(&bot.id) {
        client.terminate().await;
    }
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&temp_dir);
}

fn external_permission_ctx(
    gate: ApprovalGate,
    db: Db,
    bot_id: &str,
    workspace: &Path,
) -> AcpPermissionContext {
    AcpPermissionContext {
        approval_gate: gate,
        bot_id: bot_id.to_string(),
        permission_level: ComputerPermissionLevel::AskAll,
        db,
        timeout: Duration::from_secs(10),
        workspace_root: workspace.to_path_buf(),
    }
}

fn external_permission_params(session_id: &str, title: &str) -> serde_json::Value {
    json!({
        "sessionId": session_id,
        "toolCall": { "toolCallId": "tc_1", "kind": "execute", "title": title },
        "options": [
            { "optionId": "allow_once", "kind": "allow_once", "name": "Allow" },
            { "optionId": "allow_always", "kind": "allow_always", "name": "Always" },
            { "optionId": "reject_once", "kind": "reject_once", "name": "Reject" }
        ]
    })
}

#[tokio::test]
async fn external_agent_approval_is_explicit_none_and_never_writes_a_policy() {
    // V4/F9: the external agent controls the payload, so its approval must
    // be created explicit-none. An "always" click is an allow-once here and
    // must leave the tool_policies table empty.
    let db = Db::open_in_memory().unwrap();
    let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(64);
    let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
    let bot_id = format!("bot_ext_{}", Uuid::new_v4().simple());
    let session_id = format!("sess_{}", Uuid::new_v4().simple());
    let perm_ctx = external_permission_ctx(gate.clone(), db.clone(), &bot_id, Path::new("."));

    let handler = tokio::spawn(async move {
        let cancel = Notify::new();
        handle_permission_request(
            external_permission_params(&session_id, "Run git push --force"),
            Some(perm_ctx),
            None,
            &cancel,
        )
        .await
    });

    let env = event_rx.recv().await.expect("approval requested");
    let approval = match env.kind {
        EventKind::ApprovalRequested { approval } => approval,
        other => panic!("unexpected event: {other:?}"),
    };
    let outcome = gate
        .decide_with_evidence(
            &approval.id,
            DecideApprovalRequest {
                decision: ApprovalDecision::Approve,
                decided_by: "test-user".into(),
                reason: Some("always-allow".into()),
                always: true,
            },
        )
        .await
        .unwrap();
    assert!(
        outcome.response.always,
        "the always transition must be audited"
    );
    assert_eq!(
        outcome.evidence,
        PolicyEvidence::ExplicitNone,
        "external-agent approvals carry no durable identity"
    );

    let result = handler.await.unwrap();
    assert_eq!(result["outcome"]["optionId"], json!("allow_always"));

    // No durable row for the kind bucket or the shell tool.
    assert!(
        db.find_tool_policy(Some(&bot_id), "execute")
            .await
            .unwrap()
            .is_none(),
        "external-agent always must not write a policy"
    );
    assert!(
        db.find_tool_policy(Some(&bot_id), "shell_exec")
            .await
            .unwrap()
            .is_none(),
        "external-agent always must not write a shell policy"
    );
}

#[tokio::test]
async fn session_allow_is_in_memory_and_stops_reasking_for_the_same_action() {
    let db = Db::open_in_memory().unwrap();
    let (event_tx, mut event_rx) = broadcast::channel::<EventEnvelope>(64);
    let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx);
    let bot_id = format!("bot_session_{}", Uuid::new_v4().simple());
    let session_id = format!("sess_{}", Uuid::new_v4().simple());
    let perm_ctx = external_permission_ctx(gate.clone(), db.clone(), &bot_id, Path::new("."));

    let first_params = external_permission_params(&session_id, "Run cargo test");
    let first_ctx = perm_ctx.clone();
    let first = tokio::spawn(async move {
        let cancel = Notify::new();
        handle_permission_request(first_params, Some(first_ctx), None, &cancel).await
    });

    let env = event_rx.recv().await.expect("first request must prompt");
    let approval = match env.kind {
        EventKind::ApprovalRequested { approval } => approval,
        other => panic!("unexpected event: {other:?}"),
    };
    gate.decide(
        &approval.id,
        DecideApprovalRequest {
            decision: ApprovalDecision::Approve,
            decided_by: "test-user".into(),
            reason: None,
            always: false,
        },
    )
    .await
    .unwrap();
    let first_result = first.await.unwrap();
    assert_eq!(first_result["outcome"]["optionId"], json!("allow_always"));
    let resolved = event_rx.recv().await.expect("approval resolved");
    assert!(matches!(resolved.kind, EventKind::ApprovalResolved { .. }));

    // Same bot + session + kind + title again: answered from process
    // memory, so no new approval row, no prompt, and still no policy.
    let second = handle_permission_request(
        external_permission_params(&session_id, "Run cargo test"),
        Some(perm_ctx.clone()),
        None,
        &Notify::new(),
    )
    .await;
    assert_eq!(second["outcome"]["optionId"], json!("allow_always"));
    assert!(
        matches!(
            event_rx.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ),
        "the repeat must not create another approval request"
    );
    assert!(
        db.find_tool_policy(Some(&bot_id), "execute")
            .await
            .unwrap()
            .is_none(),
        "the session grant must stay in memory"
    );

    // Exact-title matching: a different command in the same session still
    // prompts, then resolves through the gate.
    let other = tokio::spawn(async move {
        let cancel = Notify::new();
        handle_permission_request(
            external_permission_params(&session_id, "Run cargo build"),
            Some(perm_ctx),
            None,
            &cancel,
        )
        .await
    });
    let env = event_rx
        .recv()
        .await
        .expect("a different title must still prompt");
    let approval = match env.kind {
        EventKind::ApprovalRequested { approval } => approval,
        other => panic!("unexpected event: {other:?}"),
    };
    gate.decide(
        &approval.id,
        DecideApprovalRequest {
            decision: ApprovalDecision::Deny,
            decided_by: "test-user".into(),
            reason: None,
            always: false,
        },
    )
    .await
    .unwrap();
    let denied = other.await.unwrap();
    assert_eq!(denied["outcome"]["optionId"], json!("reject_once"));
}
