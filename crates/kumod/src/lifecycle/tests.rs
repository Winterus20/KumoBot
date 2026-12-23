use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use kumo_proto::{
    BotProfile, BotRole, ComputerConfig, ComputerPermissionLevel, CreateBotRequest, ProviderKind,
};
use kumo_provider::{MockProvider, MockTurn, ProviderStreamChunk};

use super::*;

fn temp_root(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "kumod_test_{label}_{}_{}",
        std::process::id(),
        nanos
    ))
}

#[tokio::test]
async fn drain_returns_immediately_when_no_turns_are_active() {
    let outcome = drain_active_turns(|| 0, Duration::from_secs(5), Duration::from_millis(20)).await;
    assert!(outcome.drained);
    assert_eq!(outcome.remaining, 0);
    assert!(outcome.waited < Duration::from_millis(100));
}

#[tokio::test]
async fn drain_returns_as_soon_as_turns_finish() {
    let polls = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counter = polls.clone();
    let outcome = drain_active_turns(
        move || {
            // Reports two active turns for the first three polls, then zero.
            if counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 3 {
                2
            } else {
                0
            }
        },
        Duration::from_secs(10),
        Duration::from_millis(20),
    )
    .await;
    assert!(outcome.drained, "drain must succeed once turns finish");
    assert_eq!(outcome.remaining, 0);
    assert!(
        outcome.waited < Duration::from_secs(2),
        "drain must not wait for the full grace period: {:?}",
        outcome.waited
    );
}

#[tokio::test]
async fn stub_active_turn_does_not_block_shutdown_past_grace() {
    let grace = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let outcome = drain_active_turns(|| 1, grace, Duration::from_millis(25)).await;
    let elapsed = started.elapsed();

    assert!(!outcome.drained);
    assert_eq!(outcome.remaining, 1);
    assert!(
        elapsed >= grace,
        "drain must actually wait out the grace period, only waited {elapsed:?}"
    );
    assert!(
        elapsed < grace + Duration::from_secs(2),
        "drain must not block past the grace period, waited {elapsed:?}"
    );
}

async fn ensure_primary_bot(daemon: &RunningDaemon) -> BotProfile {
    if let Some(primary) = daemon.state.bot_manager.get_primary_bot().await.unwrap() {
        return primary;
    }
    daemon
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(ComputerConfig {
                permission_level: ComputerPermissionLevel::AskAll,
                ..Default::default()
            }),
            name: "Kumo Prime".to_string(),
            role: Some(BotRole::Primary),
            provider: ProviderKind::OpenAiCompat,
            model: "test-v1".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: "You are Kumo Prime, the primary assistant.".to_string(),
            is_primary: Some(true),
            enabled_plugins: Some(Vec::new()),
            max_delegation_depth: Some(3),
            appearance: None,
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn shutdown_is_bounded_even_with_a_live_turn_blocked_on_approval() {
    let root = temp_root("drain");
    let data_dir = root.join("data");
    let plugins_dir = root.join("plugins");
    std::fs::create_dir_all(&plugins_dir).unwrap();

    let daemon = start_daemon(DaemonOptions {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir,
        plugins_dir,
        workspace_dir: root.clone(),
        auto_approve_builtin_plugins: true,
        master_key: Some("kumod-test-master-key".to_string()),
        // A `shell_exec` tool call parks the turn on the Approval Gate for this long,
        // which is what keeps it "active" while shutdown runs.
        approval_timeout_secs: 60,
        shutdown_grace_secs: 1,
        ..DaemonOptions::default()
    })
    .await
    .expect("start_daemon");

    let primary = ensure_primary_bot(&daemon).await;
    daemon.state.agent_loop.register_provider(
        &primary.id,
        Arc::new(MockProvider::from_turns(vec![MockTurn {
            // A `shell_exec` tool call parks the turn on the Approval Gate until the
            // gate times out or is decided, so the turn stays active during shutdown.
            chunks: vec![
                ProviderStreamChunk::ToolCallDelta {
                    index: 0,
                    id: Some("call_shutdown_drain".to_string()),
                    name: Some("shell_exec".to_string()),
                    arguments_delta: "{\"command\":\"echo should-not-run\"}".to_string(),
                },
                ProviderStreamChunk::Done {
                    stop_reason: Some("tool_use".to_string()),
                },
            ],
            error: None,
        }])),
    );

    let ack = daemon
        .state
        .agent_loop
        .start_turn(&primary.id, "Run the shell tool")
        .await
        .expect("turn starts");
    assert!(ack.accepted);

    // The cancel token is registered before the turn task is spawned, so the turn
    // shows up as active immediately.
    let mut active = daemon.state.agent_loop.active_turn_count();
    for _ in 0..100 {
        if active > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        active = daemon.state.agent_loop.active_turn_count();
    }
    assert!(active > 0, "expected an active turn before shutdown");

    let started = std::time::Instant::now();
    let shutdown = tokio::time::timeout(Duration::from_secs(20), daemon.shutdown())
        .await
        .expect("shutdown must not hang on a blocked turn");
    let elapsed = started.elapsed();
    shutdown.expect("shutdown returns cleanly after the grace period");

    assert!(
        elapsed >= Duration::from_secs(1),
        "shutdown should have waited out the 1s grace period, took {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "shutdown must stay bounded, took {elapsed:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn format_unix_secs_rfc3339_matches_store_utc_offset_shape() {
    assert_eq!(
        background::format_unix_secs_rfc3339(0),
        "1970-01-01T00:00:00+00:00"
    );
    assert_eq!(
        background::format_unix_secs_rfc3339(1_709_164_800),
        "2024-02-29T00:00:00+00:00"
    );
    assert_eq!(
        background::format_unix_secs_rfc3339(1_772_323_200),
        "2026-03-01T00:00:00+00:00"
    );
}

#[tokio::test]
async fn retention_sweep_prunes_replay_and_sweeps_and_prunes_audit() {
    use kumo_store::{Db, NewComputerActionAudit, NewReplayEntry};

    let db = Db::open_in_memory().unwrap();
    let bot = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Sweep Bot".to_string(),
            role: Some(BotRole::Primary),
            provider: ProviderKind::OpenAiCompat,
            model: "test-v1".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: "Sweep Bot".to_string(),
            is_primary: Some(true),
            enabled_plugins: Some(Vec::new()),
            max_delegation_depth: Some(1),
            appearance: None,
        })
        .await
        .unwrap();

    for i in 0..205 {
        db.upsert_replay_entry(&NewReplayEntry {
            bot_id: bot.id.clone(),
            app_id: "app_test".to_string(),
            intent_norm: format!("intent_{i:03}"),
            tree_sig: "tree_1".to_string(),
            steps_json: "[]".to_string(),
        })
        .await
        .unwrap();
    }

    // Two old identical read_exempt rows (>24h ago, <30d ago) should compact to 1.
    let two_days_ago = background::format_unix_secs_rfc3339(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            - 2 * 24 * 3600,
    );
    let forty_days_ago = background::format_unix_secs_rfc3339(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            - 40 * 24 * 3600,
    );

    let mut ids_to_backdate = Vec::new();
    for _ in 0..2 {
        let row = db
            .insert_computer_action_audit(&NewComputerActionAudit {
                bot_id: bot.id.clone(),
                turn_id: "turn_1".to_string(),
                server_id: "browser-b1".to_string(),
                tool_name: "mcp__browser-b1__browser_read".to_string(),
                permission_level: "open".to_string(),
                decision: "auto_allow".to_string(),
                reason: "read_exempt".to_string(),
                risk: "low".to_string(),
                hard_class: None,
                profile_kind: "isolated".to_string(),
            })
            .await
            .unwrap();
        ids_to_backdate.push((row.id, two_days_ago.clone()));
    }
    let expired = db
        .insert_computer_action_audit(&NewComputerActionAudit {
            bot_id: bot.id.clone(),
            turn_id: "turn_old".to_string(),
            server_id: "browser-b1".to_string(),
            tool_name: "mcp__browser-b1__browser_click".to_string(),
            permission_level: "automatic".to_string(),
            decision: "auto_allow".to_string(),
            reason: "automatic_low_risk".to_string(),
            risk: "low".to_string(),
            hard_class: None,
            profile_kind: "isolated".to_string(),
        })
        .await
        .unwrap();
    ids_to_backdate.push((expired.id.clone(), forty_days_ago));

    db.call(move |conn| {
        for (id, ts) in ids_to_backdate {
            conn.execute(
                "UPDATE computer_action_audit SET created_at = ?2 WHERE id = ?1",
                [id.as_str(), ts.as_str()],
            )?;
        }
        Ok(())
    })
    .await
    .unwrap();

    background::run_retention_sweep(&db).await;

    assert_eq!(db.count_replay_entries(&bot.id).await.unwrap(), 200);
    let remaining_audit = db.list_computer_action_audit(Some(&bot.id), 50).await.unwrap();
    assert_eq!(remaining_audit.len(), 1);
    assert_eq!(remaining_audit[0].reason, "read_exempt");
}
