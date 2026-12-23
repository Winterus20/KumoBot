//! Daemon IPC handler contract tests: the flight-aware model surface, the
//! fail-closed `Vm`/`Off` modes, the flight gate's clocks rows, and the replay
//! decision's "hit executes the stored steps / miss falls through" shape.
//!
//! Everything here runs against an in-memory database and an empty MCP
//! registry: the assertions are about which surface is advertised and which
//! refusal is recorded, none of which needs a live driver.

use std::path::PathBuf;

use kumo_computer::clocks::SixClocksSink;
use kumo_computer::engine::{ComputerEngineHandler, ComputerToolCall};
use kumo_computer::flight::{flight_denial, flight_label};
use kumo_proto::{
    BotRole, ComputerConfig, ComputerFlightConfig, ComputerFlightMode, ComputerMode,
    ComputerPermissionLevel, CreateBotRequest, EventEnvelope, McpServerSummary, McpToolInfo,
    ProviderKind,
};
use kumo_security::{ApprovalGate, ComputerControl};
use kumo_store::Db;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use uuid::Uuid;

use super::{
    detect_hard_class, flight_gate_denial, flight_gate_verbs, model_surface_tools,
    model_tool_visible, DaemonComputerEngineHandler,
};
use crate::computer::replay_wire::{ReplayAttempt, MISS_PREDICATE};

const SEMANTIC_TOOLS: [&str; 4] = [
    "computer_act",
    "computer_find",
    "computer_check",
    "computer_say",
];

struct Harness {
    handler: DaemonComputerEngineHandler,
    db: Db,
    bot_id: String,
    clocks_dir: PathBuf,
    _root: PathBuf,
}

fn temp_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "kumo_ipc_{label}_{}_{}",
        std::process::id(),
        Uuid::new_v4().simple()
    ))
}

async fn harness(label: &str, mode: ComputerMode, flight: Option<ComputerFlightMode>) -> Harness {
    let root = temp_root(label);
    std::fs::create_dir_all(&root).unwrap();
    let db = Db::open_in_memory().unwrap();
    let (event_tx, _) = broadcast::channel::<EventEnvelope>(64);
    let approval_gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
    let bot_manager = kumo_bots::BotManager::new(db.clone(), event_tx.clone());
    let computer = ComputerConfig {
        mode,
        permission_level: ComputerPermissionLevel::Open,
        flight: flight.map(|mode| ComputerFlightConfig {
            dry_run: false,
            mode,
        }),
        ..ComputerConfig::default()
    };
    let bot = bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(computer),
            name: format!("Ipc {label}"),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-v1".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: "Test bot.".to_string(),
            is_primary: Some(false),
            enabled_plugins: Some(Vec::new()),
            max_delegation_depth: Some(1),
            appearance: None,
        })
        .await
        .unwrap();

    let clocks_dir = root.join("clocks");
    let handler = DaemonComputerEngineHandler::new(
        db.clone(),
        kumo_mcp::McpManager::new(),
        approval_gate,
        crate::computer::ComputerSessionManager::new(None),
        Some(std::sync::Arc::new(ComputerControl::new())),
        std::sync::Arc::new(SixClocksSink::new(clocks_dir.clone())),
        event_tx,
    );

    Harness {
        handler,
        db,
        bot_id: bot.id,
        clocks_dir,
        _root: root,
    }
}

impl Harness {
    /// Every clocks row written so far, parsed in file order.
    fn clocks_rows(&self) -> Vec<Value> {
        let mut rows = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.clocks_dir) else {
            return rows;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for line in text.lines().filter(|line| !line.trim().is_empty()) {
                rows.push(serde_json::from_str::<Value>(line).unwrap());
            }
        }
        rows
    }
}

fn tool_info(name: &str) -> McpToolInfo {
    McpToolInfo {
        server_id: "computer-test".to_string(),
        name: name.to_string(),
        description: Some(format!("{name} description")),
        input_schema: json!({ "type": "object" }),
    }
}

/// A driver-derived summary: the four semantic tools plus the driver names the
/// engine still serves internally.
fn computer_summary() -> McpServerSummary {
    let mut tools = Vec::new();
    for name in SEMANTIC_TOOLS {
        tools.push(tool_info(name));
    }
    for name in ["get_window_state", "click", "batch_actions"] {
        tools.push(tool_info(name));
    }
    McpServerSummary {
        id: "computer-test".to_string(),
        name: "computer-test".to_string(),
        status: kumo_proto::McpServerStatus::Connected,
        tools,
        error_message: None,
    }
}

fn names(tools: &[Value]) -> Vec<String> {
    tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_string))
        .collect()
}

fn semantic_names() -> Vec<String> {
    SEMANTIC_TOOLS.iter().map(|name| name.to_string()).collect()
}

fn flight(mode: ComputerFlightMode) -> ComputerFlightConfig {
    ComputerFlightConfig {
        dry_run: false,
        mode,
    }
}

#[test]
fn a_drive_computer_surface_advertises_the_four_semantic_tools() {
    let drive = flight(ComputerFlightMode::Drive);
    let tools = model_surface_tools("computer-test", Some(computer_summary()), Some(&drive));
    assert_eq!(
        names(&tools),
        semantic_names(),
        "the model sees the four semantic tools and no driver verb"
    );

    // Same verdict with no flight config at all (the legacy default is Drive).
    let tools = model_surface_tools("computer-test", Some(computer_summary()), None);
    assert_eq!(names(&tools), semantic_names());

    // Driver names and middleware synthetics stay off the model surface.
    assert!(!model_tool_visible("computer-test", "get_window_state", Some(&drive)));
    assert!(!model_tool_visible("computer-test", "click", Some(&drive)));
    assert!(!model_tool_visible("computer-test", "batch_actions", Some(&drive)));
    assert!(model_tool_visible("computer-test", "computer_act", Some(&drive)));
}

#[test]
fn a_guide_surface_hides_exactly_computer_act() {
    let guide = flight(ComputerFlightMode::Guide);
    let tools = model_surface_tools("computer-test", Some(computer_summary()), Some(&guide));
    assert_eq!(
        names(&tools),
        vec![
            "computer_find".to_string(),
            "computer_check".to_string(),
            "computer_say".to_string()
        ],
        "a guide-flight agent cannot mutate, so it never sees the mutating tool"
    );
    assert!(!model_tool_visible("computer-test", "computer_act", Some(&guide)));
    assert!(model_tool_visible("computer-test", "computer_find", Some(&guide)));
}

#[test]
fn missing_driver_summary_still_advertises_semantic_tools() {
    let drive = flight(ComputerFlightMode::Drive);
    let tools = model_surface_tools("computer-test", None, Some(&drive));
    assert_eq!(
        names(&tools),
        semantic_names(),
        "an unregistered or idle-evicted driver must not produce an empty tool surface"
    );

    let guide = flight(ComputerFlightMode::Guide);
    let guide_tools = model_surface_tools("computer-test", None, Some(&guide));
    assert_eq!(
        names(&guide_tools),
        vec![
            "computer_find".to_string(),
            "computer_check".to_string(),
            "computer_say".to_string(),
        ],
    );
}

#[test]
fn dry_run_and_background_keep_all_four_advertised() {
    for mode in [
        ComputerFlightMode::DryRun,
        ComputerFlightMode::Background,
    ] {
        let config = flight(mode);
        let tools = model_surface_tools("computer-test", Some(computer_summary()), Some(&config));
        assert_eq!(
            names(&tools),
            semantic_names(),
            "{mode:?} hides nothing: the refusal happens at call time"
        );
        let expected = match mode {
            ComputerFlightMode::DryRun => "dry_run",
            ComputerFlightMode::Background => "background",
            _ => unreachable!("only the two non-hiding flights are covered here"),
        };
        assert_eq!(flight_label(Some(&config)), expected);
    }
    assert_eq!(flight_label(None), "drive");
    assert_eq!(
        flight_label(Some(&flight(ComputerFlightMode::Drive))),
        "drive"
    );
    assert_eq!(
        flight_label(Some(&flight(ComputerFlightMode::Guide))),
        "guide"
    );
}

#[tokio::test]
async fn vm_and_off_modes_never_advertise_a_surface() {
    let vm = harness("vm", ComputerMode::Vm, None).await;
    let err = vm.handler.list_tools(&vm.bot_id).await.unwrap_err();
    assert!(
        err.contains("VM supervisor is not provisioned yet"),
        "Vm stays fail-closed: {err}"
    );
    let err = vm
        .handler
        .call_tool(ComputerToolCall {
            bot_id: vm.bot_id.clone(),
            tool_name: "computer_find".to_string(),
            arguments: json!({ "target": "Kaydet" }),
            action_id: None,
        })
        .await
        .unwrap_err();
    assert!(err.contains("VM supervisor is not provisioned yet"));

    let off = harness("off", ComputerMode::Off, None).await;
    assert_eq!(
        off.handler.list_tools(&off.bot_id).await.unwrap(),
        json!([]),
        "Off advertises nothing"
    );

    // Computer mode with no registered driver yet still advertises the four
    // semantic tools so ACP clients (e.g. antigravity-cli) do not cache an
    // empty schema directory for the entire session.
    let computer = harness("empty", ComputerMode::Computer, None).await;
    let computer_tools = computer
        .handler
        .list_tools(&computer.bot_id)
        .await
        .unwrap();
    let computer_names = names(computer_tools.as_array().expect("tools array"));
    assert_eq!(computer_names, semantic_names());
}

#[tokio::test]
async fn dry_run_refuses_a_mutating_batch_and_writes_its_clocks_row() {
    let dry = harness("dry", ComputerMode::Computer, Some(ComputerFlightMode::DryRun)).await;
    let result = dry
        .handler
        .call_tool(ComputerToolCall {
            bot_id: dry.bot_id.clone(),
            tool_name: "computer_act".to_string(),
            arguments: json!({
                "intent": "kaydet",
                "steps": [{ "verb": "click", "target": "Kaydet" }],
            }),
            action_id: Some("act_dry_1".to_string()),
        })
        .await
        .unwrap();

    assert!(result.is_error, "a refused batch is an error result");
    let text = result.content.to_string();
    assert!(text.contains("dry_run_refused"), "the stable code is kept: {text}");
    assert!(text.contains("click"), "the refused verb is named: {text}");
    assert!(!text.contains("was not approved"), "no approval card was shown");

    let rows = dry.clocks_rows();
    assert_eq!(rows.len(), 1, "exactly one clocks row: {rows:?}");
    assert_eq!(rows[0]["outcome"], json!("dry_run_refused"));
    assert_eq!(rows[0]["flight_mode"], json!("dry_run"));
    assert_eq!(rows[0]["action_id"], json!("act_dry_1"));
    assert_eq!(rows[0]["driver_wiring"], json!("named_pipe_rpc"));
    assert_eq!(rows[0]["approval_ms"], json!(0), "refused before approval");

    // A flight refusal writes no audit row: the single audit row belongs to a
    // call that actually reached the approval gate.
    assert!(dry
        .db
        .list_computer_action_audit(Some(&dry.bot_id), 10)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn guide_withholds_the_mutating_batch_but_allows_the_reads() {
    let guide = harness("guide", ComputerMode::Computer, Some(ComputerFlightMode::Guide)).await;
    let result = guide
        .handler
        .call_tool(ComputerToolCall {
            bot_id: guide.bot_id.clone(),
            tool_name: "computer_act".to_string(),
            arguments: json!({ "steps": [{ "verb": "click", "target": "Kaydet" }] }),
            action_id: None,
        })
        .await
        .unwrap();
    assert!(result.is_error);
    let text = result.content.to_string();
    assert!(
        text.contains("guide_mutation_withheld"),
        "Guide names its own code: {text}"
    );

    let rows = guide.clocks_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["outcome"], json!("guide_mutation_withheld"));
    assert_eq!(rows[0]["flight_mode"], json!("guide"));

    // The read semantic tools pass the same gate untouched.
    let config = flight(ComputerFlightMode::Guide);
    assert_eq!(flight_gate_denial(Some(&config), "computer_find", None), None);
    assert_eq!(flight_gate_denial(Some(&config), "computer_check", None), None);
    assert_eq!(flight_gate_denial(Some(&config), "computer_say", None), None);
}

#[tokio::test]
async fn background_refuses_a_foreground_verb_and_names_the_switch_to_drive() {
    let background = harness(
        "background",
        ComputerMode::Computer,
        Some(ComputerFlightMode::Background),
    )
    .await;
    let result = background
        .handler
        .call_tool(ComputerToolCall {
            bot_id: background.bot_id.clone(),
            tool_name: "computer_act".to_string(),
            arguments: json!({ "steps": [{ "verb": "click", "target": "Kaydet" }] }),
            action_id: None,
        })
        .await
        .unwrap();
    assert!(result.is_error);
    let text = result.content.to_string();
    assert!(
        text.contains("background_foreground_unavailable"),
        "the code is kept: {text}"
    );
    assert!(text.contains("Drive"), "the reason names the fix: {text}");

    let rows = background.clocks_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0]["outcome"],
        json!("background_foreground_unavailable")
    );
    assert_eq!(rows[0]["flight_mode"], json!("background"));

    // The verbs that never take the foreground still pass.
    let config = flight(ComputerFlightMode::Background);
    assert_eq!(flight_gate_denial(Some(&config), "computer_act", None), None);
    let scroll_only = json!({ "steps": [{ "verb": "scroll", "direction": "down" }] });
    let parsed = kumo_computer::parse_act_steps(&scroll_only).unwrap();
    assert_eq!(
        flight_gate_denial(Some(&config), "computer_act", Some(&parsed)),
        None,
        "a background-safe batch is not refused"
    );
}

#[test]
fn the_flight_gate_judges_the_batch_verb_by_verb() {
    let background = flight(ComputerFlightMode::Background);
    let mixed = json!({
        "steps": [
            { "verb": "scroll", "direction": "down" },
            { "verb": "type_text", "target": "s1:2", "text": "x" }
        ]
    });
    let parsed = kumo_computer::parse_act_steps(&mixed).unwrap();
    assert_eq!(
        flight_gate_verbs("computer_act", Some(&parsed)),
        vec!["scroll", "type_text"]
    );
    let reason = flight_gate_denial(Some(&background), "computer_act", Some(&parsed))
        .expect("one foreground verb refuses the batch");
    assert!(reason.contains("background_foreground_unavailable"));
    assert!(flight_denial(Some(&background), "type_text").is_some());

    // An unparsable batch is judged by the tool name, which is a mutation.
    let dry = flight(ComputerFlightMode::DryRun);
    assert!(
        flight_gate_denial(Some(&dry), "computer_act", None)
            .is_some_and(|reason| reason.contains("dry_run_refused"))
    );
    // With no flight config nothing is ever refused.
    assert_eq!(flight_gate_denial(None, "computer_act", Some(&parsed)), None);
}

#[test]
fn a_replay_hit_executes_the_stored_steps_and_a_miss_falls_through() {
    // A hit carries the rebuilt batch: it is the only thing dispatched, so a
    // hit spends zero planner steps.
    let hit = ReplayAttempt::Hit {
        steps: json!({ "steps": [{ "verb": "click", "target": "s7:1" }] }),
        entry_id: "rpl_1".to_string(),
    };
    assert!(hit.is_hit());
    let dispatched = hit.hit_steps().expect("a hit dispatches the stored steps");
    assert_eq!(
        dispatched["steps"].as_array().map(Vec::len),
        Some(1),
        "one stored step, one executed step, no planner output"
    );
    assert_eq!(hit.audit_reason("ask_all_action"), "ask_all_action+replay_hit");
    assert_eq!(hit.token(), "replay_hit");
    assert_eq!(hit.code(), None);

    // A miss carries nothing to execute: the normal call runs instead.
    let miss = ReplayAttempt::Miss(MISS_PREDICATE);
    assert!(!miss.is_hit());
    assert_eq!(miss.hit_steps(), None, "a stale picture is never clicked");
    assert_eq!(miss.code(), Some(MISS_PREDICATE));
    assert_eq!(miss.token(), "replay_miss");
    assert_eq!(
        miss.audit_reason("ask_all_action"),
        "ask_all_action+replay_miss"
    );

    // A skip keeps the documented reason exactly as it was.
    let skipped = ReplayAttempt::Skipped("cache_empty");
    assert!(!skipped.is_hit());
    assert_eq!(skipped.audit_reason("ask_all_action"), "ask_all_action");
    assert_eq!(skipped.code(), Some("cache_empty"));
}

#[test]
fn the_daemon_uses_the_crate_wide_replay_key_and_store_gate() {
    use crate::computer::replay_wire::stored_steps_json;
    use kumo_computer::resolve::ElementDescriptor;

    let elements = vec![ElementDescriptor {
        element_token: "s1:1".to_string(),
        role: "Button".to_string(),
        label: Some("Gönder".to_string()),
        index: 1,
        interactive: true,
        offscreen: false,
        password: false,
        hard_class: false,
    }];
    let step = kumo_computer::ActStep {
        verb: kumo_computer::StepVerb::Click,
        target: Some("s1:1".to_string()),
        text: None,
        keys: None,
        direction: None,
        repeat: 1,
        wait_ms: 0,
        risk: None,
    };
    assert!(
        stored_steps_json(std::slice::from_ref(&step), &elements, false).is_some(),
        "a plain click plan is storable"
    );
    // A hard-class plan is refused before it can ever be replayed.
    assert_eq!(
        stored_steps_json(std::slice::from_ref(&step), &elements, true),
        None,
        "verify_before_store refuses a hard-class plan"
    );
}

#[tokio::test]
async fn a_stored_plan_is_reused_only_over_the_picture_it_was_verified_on() {
    use crate::computer::replay_wire::{replay_steps_for_entry, ObservedTree};
    use kumo_computer::resolve::ElementDescriptor;

    fn element(token: &str, role: &str, label: &str, index: u64) -> ElementDescriptor {
        ElementDescriptor {
            element_token: token.to_string(),
            role: role.to_string(),
            label: Some(label.to_string()),
            index,
            interactive: true,
            offscreen: false,
            password: false,
            hard_class: false,
        }
    }

    let harness = harness("replay", ComputerMode::Computer, None).await;
    let stored_elements = vec![
        element("s1:1", "Button", "Kaydet", 1),
        element("s1:2", "Edit", "Ad", 2),
    ];
    let tree = ObservedTree {
        bot_id: harness.bot_id.clone(),
        app_id: "notepad".to_string(),
        tree_sig: kumo_computer::tree_signature(&stored_elements),
        elements: stored_elements.clone(),
    };
    let steps = vec![kumo_computer::ActStep {
        verb: kumo_computer::StepVerb::Click,
        target: Some("s1:1".to_string()),
        text: None,
        keys: None,
        direction: None,
        repeat: 1,
        wait_ms: 0,
        risk: None,
    }];

    // A verified plan lands in the v23 table, keyed by bot/app/intent/picture.
    harness
        .handler
        .store_replay(
            &json!({ "intent": "Kaydet" }),
            &steps,
            &tree,
            false,
        )
        .await;
    assert_eq!(
        harness
            .db
            .count_replay_entries(&harness.bot_id)
            .await
            .unwrap(),
        1
    );
    let stored = harness
        .db
        .lookup_replay_entry(&harness.bot_id, "notepad", "kaydet", &tree.tree_sig)
        .await
        .unwrap()
        .expect("the stored row is keyed by the live intent and picture");

    // Same picture, re-read later (new snapshot prefix): full hit, fresh token.
    let fresh_elements = vec![
        element("s7:1", "Button", "Kaydet", 1),
        element("s7:2", "Edit", "Ad", 2),
    ];
    let rebuilt = replay_steps_for_entry(&stored.steps_json, &fresh_elements, &stored.tree_sig)
        .expect("an identical picture verifies");
    assert_eq!(rebuilt.len(), steps.len(), "no step is planned, all are reused");
    assert_eq!(rebuilt[0]["target"], json!("s7:1"));

    // Drifted picture (another button): a miss, so the caller plans instead.
    let drifted = vec![
        element("s2:1", "Button", "İptal", 1),
        element("s2:2", "Edit", "Ad", 2),
    ];
    assert_eq!(
        replay_steps_for_entry(&stored.steps_json, &drifted, &stored.tree_sig),
        Err(MISS_PREDICATE)
    );

    // A hard-class plan never reaches the table, so it can never be replayed.
    harness
        .handler
        .store_replay(&json!({}), &steps, &tree, true)
        .await;
    assert_eq!(
        harness
            .db
            .count_replay_entries(&harness.bot_id)
            .await
            .unwrap(),
        1,
        "the refused plan did not add a row"
    );

    // A password target is refused the same way.
    let mut secret_tree = tree.clone();
    secret_tree.elements[0].password = true;
    harness
        .handler
        .store_replay(&json!({}), &steps, &secret_tree, false)
        .await;
    assert_eq!(
        harness
            .db
            .count_replay_entries(&harness.bot_id)
            .await
            .unwrap(),
        1,
        "a plan over a password field is never cached"
    );
}

#[test]
fn detect_hard_class_folds_turkish_and_uses_word_boundaries() {
    for (label, expected) in [
        ("ŞİFRE", "identity_change"),
        ("Şifre Gir", "identity_change"),
        ("PAROLA", "identity_change"),
        ("GÖNDER", "send"),
        ("Send Email", "send"),
        ("ÖDE", "pay"),
        ("pay_now", "pay"),
        ("YAYINLA", "publish"),
        ("PAYLAŞ", "share"),
        ("SİL", "delete"),
        ("SIL", "delete"),
    ] {
        assert_eq!(
            detect_hard_class("computer_act", &json!({ "target": label })),
            Some(expected),
            "expected hard class {expected} for {label:?}"
        );
    }

    // Substring false positives must not trigger hard class.
    for benign in ["silver", "payload", "display", "Silver Button", "display_name"] {
        assert_eq!(
            detect_hard_class("computer_act", &json!({ "target": benign })),
            None,
            "benign label {benign:?} must not trigger hard class"
        );
    }
}

#[tokio::test]
async fn takeover_park_cancels_on_shutdown_signal() {
    let mut h = harness("park_shutdown", ComputerMode::Computer, None).await;
    let cc = std::sync::Arc::new(ComputerControl::new());
    cc.take(&h.bot_id, "req_take");
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    h.handler = DaemonComputerEngineHandler::new(
        h.db.clone(),
        kumo_mcp::McpManager::new(),
        ApprovalGate::with_broadcaster(h.db.clone(), {
            let (tx, _) = broadcast::channel(8);
            tx
        }),
        crate::computer::ComputerSessionManager::new(Some(cc.clone())),
        Some(cc.clone()),
        std::sync::Arc::new(SixClocksSink::new(h.clocks_dir.clone())),
        {
            let (tx, _) = broadcast::channel(8);
            tx
        },
    )
    .with_shutdown(shutdown_rx);

    let handler = h.handler.clone();
    let bot_id = h.bot_id.clone();
    let task = tokio::spawn(async move {
        handler
            .call_tool(ComputerToolCall {
                bot_id,
                tool_name: "computer_act".to_string(),
                arguments: json!({ "steps": [{ "verb": "click", "target": "Kaydet" }] }),
                action_id: Some("act_park_shutdown".to_string()),
            })
            .await
    });

    // Wait briefly until the call enters the parked state, then fire shutdown.
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while cc.parked_calls(&h.bot_id) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("call must enter takeover park");

    shutdown_tx.send(true).unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .expect("parked call must cancel promptly on shutdown")
        .unwrap()
        .unwrap();
    assert!(result.is_error);
    assert!(result.content.to_string().contains("shutdown_cancelled"));
    assert_eq!(cc.parked_calls(&h.bot_id), 0);
}

#[tokio::test]
async fn takeover_park_cancels_on_control_stop() {
    let mut h = harness("park_stop", ComputerMode::Computer, None).await;
    let cc = std::sync::Arc::new(ComputerControl::new());
    cc.take(&h.bot_id, "req_take");
    h.handler = DaemonComputerEngineHandler::new(
        h.db.clone(),
        kumo_mcp::McpManager::new(),
        ApprovalGate::with_broadcaster(h.db.clone(), {
            let (tx, _) = broadcast::channel(8);
            tx
        }),
        crate::computer::ComputerSessionManager::new(Some(cc.clone())),
        Some(cc.clone()),
        std::sync::Arc::new(SixClocksSink::new(h.clocks_dir.clone())),
        {
            let (tx, _) = broadcast::channel(8);
            tx
        },
    );

    let handler = h.handler.clone();
    let bot_id = h.bot_id.clone();
    let task = tokio::spawn(async move {
        handler
            .call_tool(ComputerToolCall {
                bot_id,
                tool_name: "computer_act".to_string(),
                arguments: json!({ "steps": [{ "verb": "click", "target": "Kaydet" }] }),
                action_id: Some("act_park_stop".to_string()),
            })
            .await
    });

    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while cc.parked_calls(&h.bot_id) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("call must enter takeover park");

    cc.stop(&h.bot_id);
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .expect("parked call must cancel promptly on control stop")
        .unwrap()
        .unwrap();
    assert!(result.is_error);
    assert!(result.content.to_string().contains("takeover_stopped"));
    assert_eq!(cc.parked_calls(&h.bot_id), 0);
}

