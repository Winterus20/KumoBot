use super::{build_acp_command, build_acp_command_with, plan_acp_command, spawn_acp_child};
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
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::broadcast;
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
    let only_cmdc = |name: &str| -> Option<PathBuf> {
        (name == "cmdc").then(|| PathBuf::from("/fake/cmdc"))
    };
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
        assert!(!name.starts_with("cmd."), "bare cmd must never resolve: {name}");
        assert!(!name.eq_ignore_ascii_case("cmd.exe"), "cmd.exe must never resolve");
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
            permission_level: kumo_proto::ComputerPermissionLevel::AskAll,
            flight: None,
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

    let temp_dir = std::env::temp_dir().join(format!("kumo_acp_auth_test_{}", Uuid::new_v4().simple()));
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

    let temp_dir = std::env::temp_dir().join(format!("kumo_acp_model_test_{}", Uuid::new_v4().simple()));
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
