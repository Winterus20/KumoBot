use super::*;
use crate::AppState;

use std::time::Instant;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json};
use kumo_proto::{
    ApprovalStatus, ComputerConfig, ComputerMode, ComputerTakeoverAction, ComputerTakeoverRequest,
    CreateBotRequest, DecideApprovalRequest, EventEnvelope, McpServerConfig, ProviderKind,
    ProviderTestRequest, RewindMode, RewindRequest, SendMessageRequest, SetVaultKeyRequest,
    UpdateBotRequest, UpdateMemoryPinRequest,
};
use serde_json::json;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use kumo_proto::{ApprovalDecision, BotRole, McpServerStatus, MessageRole};
use tokio::sync::broadcast;
use uuid::Uuid;

use kumo_agent::{AgentConfig, AgentLoop};
use kumo_bots::BotManager;
use kumo_external::ExternalAgentManager;
use kumo_hooks::PluginManager;
use kumo_mcp::McpManager;
use kumo_memory::{MemoryConfig, MemoryEngine};
use kumo_provider::{MockProvider, MockTurn, ProviderInstallManager, ProviderLoginManager};
use kumo_security::{ApprovalGate, Vault};
use kumo_store::{Db, ExternalSessionRecord, NewMemory, NewMessage};

use super::super::ServerLimits;

// Direct handler tests: the extractor wrappers (State/Path/Query/Json)
// are constructed the same way Axum constructs them during routing, and
// the state setup mirrors the router-level harness in server::tests.
struct TestState {
    state: AppState,
    temp_dir: PathBuf,
}

impl Drop for TestState {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

async fn setup_state() -> TestState {
    let temp_dir =
        std::env::temp_dir().join(format!("kumo_handlers_test_{}", Uuid::new_v4().simple()));
    let plugins_dir = temp_dir.join("plugins");
    std::fs::create_dir_all(&plugins_dir).unwrap();

    let db = Db::open_in_memory().unwrap();
    let vault = Vault::open(temp_dir.join("vault.json"), Some("test-master-key")).unwrap();
    let (event_tx, _) = broadcast::channel::<EventEnvelope>(128);
    let approval_gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
    let plugin_manager = PluginManager::new(
        &plugins_dir,
        db.clone(),
        vault.clone(),
        approval_gate.clone(),
        event_tx.clone(),
    );
    let memory = MemoryEngine::new(
        db.clone(),
        plugin_manager.clone(),
        event_tx.clone(),
        MemoryConfig::default(),
    );
    let bot_manager = BotManager::new(db.clone(), event_tx.clone());
    let primary = bot_manager
        .create_bot(CreateBotRequest {
            computer: None,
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
        .unwrap();

    let mcp_manager = McpManager::new();
    let external_agents =
        ExternalAgentManager::new(vault.clone(), approval_gate.clone(), &temp_dir, db.clone());
    let agent_loop = AgentLoop::new(
        db.clone(),
        vault.clone(),
        approval_gate.clone(),
        plugin_manager.clone(),
        memory.clone(),
        bot_manager.clone(),
        event_tx.clone(),
        &temp_dir,
        AgentConfig::default(),
    );
    agent_loop.set_external_tools(Arc::new(mcp_manager.clone()));
    agent_loop.set_external_agents(external_agents.clone());
    agent_loop.register_provider(
        &primary.id,
        Arc::new(MockProvider::from_turns(vec![MockTurn::text(
            "hello from test double",
        )])),
    );

    let computer_control = Arc::new(kumo_security::ComputerControl::new());
    let state = AppState {
        db,
        vault: vault.clone(),
        approval_gate,
        plugin_manager,
        memory,
        bot_manager,
        agent_loop,
        mcp_manager,
        external_agents,
        quota_prober: None,
        provider_login: ProviderLoginManager::new(vault),
        provider_install: ProviderInstallManager::new(),
        event_tx,
        started_at: Instant::now(),
        server_limits: ServerLimits::default(),
        computer_control: Some(computer_control.clone()),
        computer_sessions: crate::computer::ComputerSessionManager::new(Some(computer_control)),
        clocks_sink: Arc::new(kumo_computer::clocks::SixClocksSink::new(
            temp_dir.join("clocks"),
        )),
    };
    TestState { state, temp_dir }
}

fn test_create_bot_request(name: &str) -> CreateBotRequest {
    CreateBotRequest {
        computer: None,
        name: name.into(),
        role: Some(BotRole::Worker),
        provider: ProviderKind::OpenAiCompat,
        model: "test-v1".into(),
        base_url: None,
        provider_config: None,
        system_prompt: "test bot".into(),
        is_primary: Some(false),
        enabled_plugins: None,
        max_delegation_depth: Some(2),
        appearance: None,
    }
}

#[tokio::test]
async fn api_not_found_is_404_json_error() {
    let resp = api_not_found().await.into_response();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"], "API endpoint not found");
}

#[tokio::test]
async fn fresh_state_health_telemetry_and_events_clamping() {
    let h = setup_state().await;

    let Json(health) = get_health(State(h.state.clone())).await.unwrap();
    assert_eq!(health["status"], "ok");
    assert!(!health["version"].as_str().unwrap().is_empty());
    assert!(health["uptime_secs"].is_number());
    assert_eq!(health["active_bots"], 0);
    assert_eq!(health["active_plugins"], 0);
    assert_eq!(health["active_turns"], 0);
    assert_eq!(health["queued_turns"], 0);
    assert_eq!(health["journal_running_turns"], 0);
    assert!(health["active_turn_semantics"]
        .as_str()
        .unwrap()
        .contains("cancellation token"));

    let Json(telemetry) = get_telemetry(State(h.state.clone())).await.unwrap();
    assert_eq!(telemetry.total_prompt_tokens, 0);
    assert_eq!(telemetry.total_completion_tokens, 0);
    assert_eq!(telemetry.total_cached_tokens, 0);
    assert_eq!(telemetry.estimated_cost_usd, 0.0);
    assert!(telemetry.quota.is_none());
    assert!(telemetry.providers.is_empty());
    assert_eq!(telemetry.active_bots, 0);
    assert_eq!(telemetry.active_plugins, 0);

    let Json(events) = list_events(
        State(h.state.clone()),
        Query(EventsQuery {
            since: Some(-10),
            limit: Some(10_000),
        }),
    )
    .await
    .unwrap();
    // Fresh-state setup emits events (default primary), so instead of
    // assuming an empty journal, assert clamping matches since=0 exactly.
    let Json(events_from_zero) = list_events(
        State(h.state.clone()),
        Query(EventsQuery {
            since: Some(0),
            limit: Some(500),
        }),
    )
    .await
    .unwrap();
    assert_eq!(events.len(), events_from_zero.len());
    assert!(events
        .iter()
        .zip(events_from_zero.iter())
        .all(|(a, b)| a.event_id == b.event_id));
}

#[tokio::test]
async fn telemetry_breaks_down_usage_by_rail_with_windows_wallet_and_today() {
    use kumo_store::{QuotaObservation, UsageRecord};

    let h = setup_state().await;
    let usage = |provider: &str, cost_known: bool, estimated: bool| UsageRecord {
        bot_id: None,
        provider: provider.to_string(),
        model: "m1".to_string(),
        prompt_tokens: 100,
        completion_tokens: 10,
        cached_tokens: 0,
        cache_creation_tokens: 0,
        estimated_cost_usd: if cost_known { 0.5 } else { 0.0 },
        cost_known,
        usage_estimated: estimated,
        meter_source: "api_priced".to_string(),
    };
    h.state
        .db
        .record_usage(usage("CopilotSdk", true, false))
        .await
        .unwrap();
    h.state
        .db
        .record_usage(usage("TokenHarbor", false, true))
        .await
        .unwrap();
    let obs =
        |provider: &str, window: &str, remaining: Option<f64>, wallet: Option<f64>, at: &str| {
            QuotaObservation {
                bot_id: String::new(),
                provider: provider.to_string(),
                source: "probe".to_string(),
                window_label: window.to_string(),
                wallet_usd: wallet,
                remaining_percentage: remaining,
                used: None,
                size: None,
                reset_at: None,
                is_unlimited: false,
                raw_json: "{}".to_string(),
                observed_at: at.to_string(),
            }
        };
    h.state
        .db
        .record_quota_observation(obs(
            "TokenHarbor",
            "wallet",
            None,
            Some(12.34),
            "2026-12-09T00:00:00Z",
        ))
        .await
        .unwrap();
    h.state
        .db
        .record_quota_observation(obs(
            "token_harbor",
            "plan",
            Some(62.5),
            None,
            "2026-12-09T01:00:00Z",
        ))
        .await
        .unwrap();

    let Json(telemetry) = get_telemetry(State(h.state.clone())).await.unwrap();
    let by_rail = |rail: &str| {
        telemetry
            .providers
            .iter()
            .find(|p| p.rail_id == rail)
            .unwrap_or_else(|| panic!("missing rail {rail} in {:?}", telemetry.providers))
    };
    let tokenharbor = by_rail("token_harbor");
    assert_eq!(tokenharbor.wallet_usd, Some(12.34));
    assert_eq!(tokenharbor.estimated_cost_usd, None);
    assert!(tokenharbor.estimated);
    assert_eq!(tokenharbor.total_prompt_tokens, 100);
    let labels: Vec<&str> = tokenharbor
        .windows
        .iter()
        .map(|w| w.label.as_str())
        .collect();
    assert_eq!(labels, vec!["plan", "wallet"]);
    assert_eq!(
        tokenharbor.observed_at.as_deref(),
        Some("2026-12-09T01:00:00Z")
    );

    let copilot = by_rail("copilot_sdk");
    assert_eq!(copilot.estimated_cost_usd, Some(0.5));
    assert!(!copilot.estimated);
    assert_eq!(copilot.today_requests, Some(1));
    assert!(copilot.windows.is_empty());
}
#[tokio::test]
async fn create_bot_rejects_blank_name_with_400() {
    let h = setup_state().await;
    let err = match create_bot(State(h.state.clone()), Json(test_create_bot_request("   "))).await {
        Ok(_) => panic!("blank bot name must be rejected"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(
        err.message.contains("bot name cannot be empty"),
        "unexpected message: {}",
        err.message
    );
}

#[tokio::test]
async fn create_bot_roundtrips_list_update_primary_and_unknown_update_404() {
    let h = setup_state().await;

    let (status, Json(created)) = create_bot(
        State(h.state.clone()),
        Json(test_create_bot_request("Handler Bot")),
    )
    .await
    .unwrap();
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created.name, "Handler Bot");
    assert_eq!(created.provider, ProviderKind::OpenAiCompat);
    assert_eq!(created.model, "test-v1");
    assert!(!created.is_primary);

    let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
    assert_eq!(bots.len(), 2, "default primary plus the new worker");
    assert!(bots.iter().any(|bot| bot.id == created.id));

    let Json(updated) = update_bot(
        State(h.state.clone()),
        Path(created.id.clone()),
        Json(UpdateBotRequest {
            name: Some("Renamed Bot".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(updated.id, created.id);
    assert_eq!(updated.name, "Renamed Bot");

    let Json(primary) = set_primary_bot(State(h.state.clone()), Path(created.id.clone()))
        .await
        .unwrap();
    assert!(primary.is_primary);

    let err = match update_bot(
        State(h.state.clone()),
        Path("missing-bot".into()),
        Json(UpdateBotRequest {
            name: Some("Nobody".into()),
            ..Default::default()
        }),
    )
    .await
    {
        Ok(_) => panic!("updating a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(err.message.contains("missing-bot"), "{}", err.message);
}

#[tokio::test]
async fn bot_chat_unknown_bot_404_and_known_bot_roundtrip() {
    let h = setup_state().await;

    let err = match list_messages(
        State(h.state.clone()),
        Path("missing-bot".into()),
        Query(ListMessagesQuery::default()),
    )
    .await
    {
        Ok(_) => panic!("messages of a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(err.message.contains("missing-bot"), "{}", err.message);

    let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
    let bot_id = bots
        .iter()
        .find(|bot| bot.is_primary)
        .expect("default primary bot")
        .id
        .clone();

    let Json(messages) = list_messages(
        State(h.state.clone()),
        Path(bot_id.clone()),
        Query(ListMessagesQuery::default()),
    )
    .await
    .unwrap();
    assert!(messages.is_empty());

    let Json(cancelled) = cancel_bot(State(h.state.clone()), Path(bot_id.clone()))
        .await
        .unwrap();
    assert_eq!(cancelled.bot_id, bot_id);
    assert!(
        !cancelled.cancelled,
        "no turn is running for a fresh bot chat"
    );
}

#[tokio::test]
async fn unknown_bot_handlers_return_404() {
    let h = setup_state().await;

    let err = match list_messages(
        State(h.state.clone()),
        Path("missing-bot".into()),
        Query(ListMessagesQuery::default()),
    )
    .await
    {
        Ok(_) => panic!("messages of a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(err.message.contains("missing-bot"), "{}", err.message);

    let err = match cancel_bot(State(h.state.clone()), Path("missing-bot".into())).await {
        Ok(_) => panic!("cancelling a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(err.message.contains("missing-bot"), "{}", err.message);

    let err = match clear_bot(State(h.state.clone()), Path("missing-bot".into())).await {
        Ok(_) => panic!("clearing a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(err.message.contains("missing-bot"), "{}", err.message);
}

#[tokio::test]
async fn bot_chat_clear_flushes_archives_resets_and_memory_pin_roundtrip() {
    let h = setup_state().await;

    let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
    let bot_id = bots
        .iter()
        .find(|bot| bot.is_primary)
        .expect("default primary bot")
        .id
        .clone();

    let first = h
        .state
        .db
        .append_message(NewMessage {
            id: None,
            bot_id: bot_id.clone(),
            role: MessageRole::User,
            content_text: "Remember that production port is 8787".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 10,
            raw_artifact_path: None,
        })
        .await
        .unwrap();
    h.state
        .db
        .append_message(NewMessage {
            id: None,
            bot_id: bot_id.clone(),
            role: MessageRole::User,
            content_text: "side note Remember the deploy host is alpha".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 10,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    // Seed compaction state so clear must demonstrably reset it.
    h.state
        .db
        .update_bot_compaction(&bot_id, Some("# Chat Summary\nold"), Some(&first.id))
        .await
        .unwrap();

    let Json(cleared) = clear_bot(State(h.state.clone()), Path(bot_id.clone()))
        .await
        .unwrap();
    assert_eq!(cleared.bot_id, bot_id);
    assert!(cleared.archived_messages >= 1, "{cleared:?}");
    assert!(cleared.flushed_memories >= 1, "{cleared:?}");

    let Json(after_clear) = list_messages(
        State(h.state.clone()),
        Path(bot_id.clone()),
        Query(ListMessagesQuery::default()),
    )
    .await
    .unwrap();
    assert!(
        after_clear.is_empty(),
        "archived messages leave the full list"
    );

    let state = h
        .state
        .db
        .get_bot_compaction_state(&bot_id)
        .await
        .unwrap()
        .expect("bot compaction state row");
    assert_eq!(state.summary_markdown, None);
    assert_eq!(state.compacted_up_to_message_id, None);

    let mems = h.state.db.list_memories(&bot_id, None, 10).await.unwrap();
    // The seeded compaction cutoff hides the first message from the active
    // window, so the flushed fact comes from the still-active second message.
    assert!(
        mems.iter()
            .any(|m| m.scope == "chat_fact" && m.content.contains("alpha")),
        "flushed chat_fact memories missing alpha fact; got: {mems:?}"
    );

    let mem = h
        .state
        .db
        .add_memory(NewMemory {
            id: None,
            bot_id: bot_id.clone(),
            scope: "chat_fact".into(),
            kind: "fact".into(),
            content: "pin me".into(),
        })
        .await
        .unwrap();
    assert!(!mem.pinned);
    let Json(updated) = update_memory_pin(
        State(h.state.clone()),
        Path(mem.id.clone()),
        Json(UpdateMemoryPinRequest { pinned: true }),
    )
    .await
    .unwrap();
    assert!(updated.pinned);

    let Json(mems) = list_bot_memories(State(h.state.clone()), Path(bot_id.clone()))
        .await
        .unwrap();
    assert!(mems.iter().any(|m| m.id == mem.id && m.pinned));

    let err = match update_memory_pin(
        State(h.state.clone()),
        Path("missing-memory".into()),
        Json(UpdateMemoryPinRequest { pinned: true }),
    )
    .await
    {
        Ok(_) => panic!("pinning a missing memory must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);

    let err = match list_bot_memories(State(h.state.clone()), Path("missing-bot".into())).await {
        Ok(_) => panic!("memories of a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);

    let Json(deleted) = delete_archived_messages(State(h.state.clone()), Path(bot_id.clone()))
        .await
        .unwrap();
    assert!(deleted.deleted >= 1, "{deleted:?}");

    // Paged messages: latest page, then the page before its first row.
    for i in 0..3 {
        h.state
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: bot_id.clone(),
                role: MessageRole::User,
                content_text: format!("page message {i}"),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 5,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }
    let Json(page) = list_messages(
        State(h.state.clone()),
        Path(bot_id.clone()),
        Query(ListMessagesQuery {
            limit: Some(2),
            before: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(page.len(), 2);
    let Json(older) = list_messages(
        State(h.state.clone()),
        Path(bot_id.clone()),
        Query(ListMessagesQuery {
            limit: Some(2),
            before: Some(page[0].id.clone()),
        }),
    )
    .await
    .unwrap();
    assert_eq!(older.len(), 1);
    assert!(older[0].content_text.contains("page message 0"));
}

#[tokio::test]
async fn bot_chat_clear_invalidates_external_session() {
    let h = setup_state().await;

    let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
    let bot_id = bots
        .iter()
        .find(|bot| bot.is_primary)
        .expect("default primary bot")
        .id
        .clone();

    // Seed the persistent ACP external session binding for the bot, as a
    // completed ACP turn would have persisted it.
    h.state
        .db
        .upsert_external_session(&ExternalSessionRecord {
            bot_id: bot_id.clone(),
            preset: "opencode".into(),
            session_id: "ses_to_clear".into(),
            cwd: h.temp_dir.to_string_lossy().to_string(),
            model: "opencode/free".into(),
            effort: None,
            updated_at: String::new(),
        })
        .await
        .unwrap();
    assert_eq!(
        h.state
            .db
            .get_external_session(&bot_id)
            .await
            .unwrap()
            .map(|stored| stored.session_id),
        Some("ses_to_clear".to_string()),
        "seeded external session must be readable before clear"
    );

    let Json(cleared) = clear_bot(State(h.state.clone()), Path(bot_id.clone()))
        .await
        .unwrap();
    assert_eq!(cleared.bot_id, bot_id);

    assert_eq!(
        h.state.db.get_external_session(&bot_id).await.unwrap(),
        None,
        "chat clear must invalidate the stored external session"
    );
}

#[tokio::test]
async fn upload_then_send_binds_attachment_and_writes_file() {
    let h = setup_state().await;
    let bot_id = h.state.db.list_bots().await.unwrap()[0].id.clone();

    let mut headers = HeaderMap::new();
    headers.insert("x-upload-filename", "rapor.pdf".parse().unwrap());
    let uploaded = upload_attachment(State(h.state.clone()), headers, Body::from("PDF-BYTES"))
        .await
        .unwrap()
        .0;
    assert_eq!(uploaded.filename, "rapor.pdf");
    assert_eq!(uploaded.size_bytes, 9);
    assert!(uploaded.message_id.is_none());
    let abs = h.temp_dir.join(&uploaded.rel_path);
    assert_eq!(std::fs::read(&abs).unwrap(), b"PDF-BYTES");

    // File-only send (empty text) binds the upload to the user message.
    let ack = send_message(
        State(h.state.clone()),
        Path(bot_id.clone()),
        Json(SendMessageRequest {
            content: String::new(),
            attachment_ids: vec![uploaded.id.clone()],
        }),
    )
    .await
    .unwrap()
    .0;
    let msgs = h.state.db.list_active_messages(&bot_id).await.unwrap();
    let user = msgs
        .iter()
        .find(|m| m.id == ack.user_message_id)
        .expect("user msg");
    assert_eq!(user.attachments.len(), 1);
    assert_eq!(
        user.attachments[0].message_id.as_deref(),
        Some(ack.user_message_id.as_str())
    );

    // The model context carries the manifest with the workspace path.
    let ctx = h
        .state
        .memory
        .build_context(&bot_id, "", &[])
        .await
        .unwrap();
    let joined = ctx
        .messages
        .iter()
        .map(|m| m.content.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        joined.contains(&uploaded.rel_path),
        "manifest missing: {joined}"
    );

    // Traversal in the supplied name collapses to the base name.
    let mut headers = HeaderMap::new();
    headers.insert("x-upload-filename", "..%2F..%2Fevil.txt".parse().unwrap());
    let up2 = upload_attachment(State(h.state.clone()), headers, Body::from("x"))
        .await
        .unwrap()
        .0;
    assert_eq!(up2.filename, "evil.txt");
    assert!(h.temp_dir.join(&up2.rel_path).exists());

    // Orphan sweep removes only the still-unbound upload.
    assert_eq!(cleanup_unbound_uploads(&h.state).await, 1);
    assert!(!h.temp_dir.join(&up2.rel_path).exists());
    assert!(abs.exists());
}

#[tokio::test]
async fn send_message_rejects_empty_content_with_400() {
    let h = setup_state().await;
    let err = match send_message(
        State(h.state.clone()),
        Path("any-bot".into()),
        Json(SendMessageRequest {
            content: "   ".into(),
            attachment_ids: Vec::new(),
        }),
    )
    .await
    {
        Ok(_) => panic!("empty message content must be rejected"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(
        err.message
            .contains("message content cannot be empty without attachments"),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn vault_key_empty_secret_400_and_set_list_delete_roundtrip() {
    let h = setup_state().await;

    let err = match set_vault_key(
        State(h.state.clone()),
        Json(SetVaultKeyRequest {
            key_name: "handler_test_key".into(),
            secret_value: String::new(),
            provider_hint: None,
        }),
    )
    .await
    {
        Ok(_) => panic!("empty secret_value must be rejected"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(
        err.message.contains("secret_value cannot be empty"),
        "{}",
        err.message
    );

    let Json(entry) = set_vault_key(
        State(h.state.clone()),
        Json(SetVaultKeyRequest {
            key_name: "handler_test_key".into(),
            secret_value: "super-secret-value".into(),
            provider_hint: Some("handler-test".into()),
        }),
    )
    .await
    .unwrap();
    assert_eq!(entry.key_name, "handler_test_key");
    assert_eq!(entry.provider_hint.as_deref(), Some("handler-test"));
    assert_ne!(entry.masked_preview, "super-secret-value");
    assert!(!entry.masked_preview.contains("super-secret-value"));

    let Json(keys) = list_vault_keys(State(h.state.clone())).await.unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].key_name, "handler_test_key");

    let Json(deleted) = delete_vault_key(State(h.state.clone()), Path("handler_test_key".into()))
        .await
        .unwrap();
    assert_eq!(deleted.key_name, "handler_test_key");
    assert!(deleted.deleted);

    let Json(deleted_again) =
        delete_vault_key(State(h.state.clone()), Path("handler_test_key".into()))
            .await
            .unwrap();
    assert!(!deleted_again.deleted);

    let Json(keys) = list_vault_keys(State(h.state.clone())).await.unwrap();
    assert!(keys.is_empty());
}

#[tokio::test]
async fn mcp_upsert_empty_id_400_and_disabled_server_registers() {
    let h = setup_state().await;

    let err = match upsert_mcp_server(
        State(h.state.clone()),
        Json(McpServerConfig {
            id: "   ".into(),
            name: "Blank".into(),
            command: "unused".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: false,
        }),
    )
    .await
    {
        Ok(_) => panic!("blank MCP server id must be rejected"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(
        err.message.contains("MCP server id cannot be empty"),
        "{}",
        err.message
    );

    let Json(summary) = upsert_mcp_server(
        State(h.state.clone()),
        Json(McpServerConfig {
            id: "handler-test-mcp".into(),
            name: "Handler Test MCP".into(),
            command: "unused-disabled-command".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: false,
        }),
    )
    .await
    .unwrap();
    assert_eq!(summary.id, "handler-test-mcp");
    assert_eq!(summary.name, "Handler Test MCP");
    assert_eq!(summary.status, McpServerStatus::Disconnected);
    assert!(summary.tools.is_empty());

    let Json(servers) = list_mcp_servers(State(h.state.clone())).await.unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].id, "handler-test-mcp");
}

#[tokio::test]
async fn decide_approval_unknown_id_is_404() {
    let h = setup_state().await;
    let err = match decide_approval(
        State(h.state.clone()),
        Path("missing-approval".into()),
        Json(DecideApprovalRequest {
            decision: ApprovalDecision::Approve,
            decided_by: "handler-test".into(),
            reason: None,
            always: false,
        }),
    )
    .await
    {
        Ok(_) => panic!("deciding a missing approval must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(!err.message.is_empty());
}

#[tokio::test]
async fn empty_collections_on_fresh_state() {
    let h = setup_state().await;

    let Json(approvals) = list_approvals(
        State(h.state.clone()),
        Query(ApprovalsQuery { status: None }),
    )
    .await
    .unwrap();
    assert!(approvals.is_empty());

    let Json(pending) = list_approvals(
        State(h.state.clone()),
        Query(ApprovalsQuery {
            status: Some(ApprovalStatus::Pending),
        }),
    )
    .await
    .unwrap();
    assert!(pending.is_empty());

    let Json(plugins) = list_plugins(State(h.state.clone())).await.unwrap();
    assert!(plugins.is_empty());

    let Json(panels) = list_ui_panels(State(h.state.clone())).await.unwrap();
    assert!(panels.is_empty());

    let Json(logs) = list_plugin_logs(
        State(h.state.clone()),
        Query(PluginLogsQuery { plugin_id: None }),
    )
    .await
    .unwrap();
    assert!(logs.is_empty());
}

#[tokio::test]
async fn provider_test_missing_tokenharbor_key() {
    let h = setup_state().await;

    let Json(missing) = test_provider(
        State(h.state.clone()),
        Json(ProviderTestRequest {
            provider: ProviderKind::TokenHarbor,
            acp_preset: None,
            base_url: None,
            model: None,
            provider_config: None,
            bot_id: None,
        }),
    )
    .await
    .unwrap();
    assert!(!missing.ok);
    assert!(missing
        .error
        .as_deref()
        .unwrap_or("")
        .contains("tokenharbor_api_key"));
}

#[tokio::test]
async fn provider_install_and_login_reject_unsupported_rails() {
    let h = setup_state().await;

    let err = match install_provider(
        State(h.state.clone()),
        Json(serde_json::from_value(json!({ "rail_id": "token_harbor" })).unwrap()),
    )
    .await
    {
        Ok(_) => panic!("installing a rail without a CLI must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(
        err.message.contains("has no CLI dependency to install"),
        "{}",
        err.message
    );

    let err = match provider_login(
        State(h.state.clone()),
        Json(serde_json::from_value(json!({ "rail_id": "token_harbor" })).unwrap()),
    )
    .await
    {
        Ok(_) => panic!("login for a non-whitelisted rail must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(
        err.message
            .contains("does not support daemon-managed login"),
        "{}",
        err.message
    );

    let err = match provider_logout(
        State(h.state.clone()),
        Json(serde_json::from_value(json!({ "rail_id": "token_harbor" })).unwrap()),
    )
    .await
    {
        Ok(_) => panic!("logout for a non-whitelisted rail must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(
        err.message.contains("Sign-out is not available"),
        "{}",
        err.message
    );
}

// ---------------------------------------------------------------------------
// Computer allowlist write + takeover validation (contract §10.2)
// ---------------------------------------------------------------------------

fn computer_deps(state: &AppState) -> crate::computer::session::SessionDeps<'_> {
    crate::computer::session::SessionDeps {
        db: &state.db,
        event_tx: &state.event_tx,
        mcp: &state.mcp_manager,
        bot_manager: &state.bot_manager,
        agent: &state.agent_loop,
    }
}

/// Helper unit test (honest scope): drives `write_computer_allowlist_id`
/// directly and pins its idempotence. It does NOT drive `start` — the
/// manager calls this helper mid-start, but reaching that point needs a
/// fake cua-driver direct shim (clone registration + readiness probe),
/// which no test fixture provides; the HTTP-level start paths that are
/// reachable without one are covered in `server::tests`
/// (`start_without_driver_is_409_and_get_reports_reason`,
/// `start_with_mode_off_is_409`). Honest scope (#4): `start` Phase B/C,
/// the generation-discard commit, the ≈100 s concurrent-start poll
/// timeout and `stop`'s unlocked clone teardown are likewise outside
/// every test's reach for the same fixture reason.
#[tokio::test]
async fn allowlist_helper_writes_id_once_unit() {
    let h = setup_state().await;
    let bot = h
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(ComputerConfig {
                mode: ComputerMode::Computer,
                ..Default::default()
            }),
            ..test_create_bot_request("Allowlist Bot")
        })
        .await
        .unwrap();
    let server_id = kumo_mcp::computer_registration::computer_server_id(&bot.id);
    let deps = computer_deps(&h.state);

    // First write appends; the second write (a repeated `start`) is a no-op.
    crate::computer::session::write_computer_allowlist_id(&deps, &bot.id, &server_id)
        .await
        .unwrap();
    crate::computer::session::write_computer_allowlist_id(&deps, &bot.id, &server_id)
        .await
        .unwrap();

    let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
    assert_eq!(
        stored.computer.mcp_servers,
        vec![server_id],
        "exactly one allowlist entry after two writes"
    );
}

/// Helper unit test (honest scope): an unwritable allowlist (bot vanished)
/// fails the helper with the contract message. The manager maps exactly
/// this error to the start 409 `could not allowlist the driver server`
/// (see `ComputerSessionManager::start`); that HTTP mapping is NOT
/// exercised here because it needs a fake direct shim to reach the
/// allowlist step — no such fixture exists, so this test claims only the
/// helper error, not a 409.
#[tokio::test]
async fn allowlist_helper_missing_bot_errors_unit() {
    let h = setup_state().await;
    let deps = computer_deps(&h.state);
    let err = crate::computer::session::write_computer_allowlist_id(
        &deps,
        "no_such_bot",
        "computer-12345678",
    )
    .await
    .unwrap_err();
    assert!(err.contains("could not allowlist"), "{err}");
    assert!(err.contains("bot not found"), "{err}");
}

#[tokio::test]
async fn allowlist_helper_is_fail_closed_in_browser_mode() {
    // Browser mode has no computer driver surface: the helper must error
    // (fail-closed), never silently succeed without writing.
    let h = setup_state().await;
    let bot = h
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(ComputerConfig {
                mode: ComputerMode::Browser,
                ..Default::default()
            }),
            ..test_create_bot_request("Browser Allowlist Bot")
        })
        .await
        .unwrap();
    let deps = computer_deps(&h.state);
    let err =
        crate::computer::session::write_computer_allowlist_id(&deps, &bot.id, "computer-12345678")
            .await
            .unwrap_err();
    assert!(err.contains("browser"), "{err}");
    let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
    assert!(
        stored.computer.mcp_servers.is_empty(),
        "nothing was allowlisted in Browser mode"
    );
}

#[tokio::test]
async fn allowlist_helper_is_fail_closed_in_off_mode() {
    // #7: `Off` has no computer driver surface either — the helper must
    // fail closed there too, not only in `Browser` mode.
    let h = setup_state().await;
    let bot = h
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(ComputerConfig {
                mode: ComputerMode::Off,
                ..Default::default()
            }),
            ..test_create_bot_request("Off Allowlist Bot")
        })
        .await
        .unwrap();
    let deps = computer_deps(&h.state);
    let err =
        crate::computer::session::write_computer_allowlist_id(&deps, &bot.id, "computer-12345678")
            .await
            .unwrap_err();
    assert!(err.contains("off"), "{err}");
    let stored = h.state.bot_manager.get_bot(&bot.id).await.unwrap().unwrap();
    assert!(
        stored.computer.mcp_servers.is_empty(),
        "nothing was allowlisted in Off mode"
    );
}

#[tokio::test]
async fn takeover_with_blank_request_id_is_400() {
    let h = setup_state().await;
    let bot = h
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(ComputerConfig {
                mode: ComputerMode::Computer,
                ..Default::default()
            }),
            ..test_create_bot_request("Takeover Bot")
        })
        .await
        .unwrap();

    let err = computer_takeover(
        State(h.state.clone()),
        Path(bot.id.clone()),
        Json(ComputerTakeoverRequest {
            action: ComputerTakeoverAction::Take,
            request_id: "  ".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(err.message.contains("request_id"), "{}", err.message);
}

#[tokio::test]
async fn computer_session_of_fresh_bot_is_off_not_live() {
    let h = setup_state().await;
    let bot = h
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(ComputerConfig {
                mode: ComputerMode::Computer,
                ..Default::default()
            }),
            ..test_create_bot_request("Fresh Bot")
        })
        .await
        .unwrap();

    let Json(dto) = get_computer_session(State(h.state.clone()), Path(bot.id.clone()))
        .await
        .unwrap();
    assert_eq!(dto.state, kumo_proto::ComputerSessionState::Off);
    assert!(dto.frame.is_none(), "no frame without a session");
    assert_eq!(dto.holder, Some(kumo_proto::ComputerControlHolder::Bot));
}

#[tokio::test]
async fn gate_observation_binds_target_in_session_snapshot() {
    // End-to-end blocker chain at HTTP level: the agent gate's successful
    // read lands only in the shared lock (`note_observation`) plus its
    // ledger kind (from `list_apps`). A plain GET must then report the
    // bound target with its kind — previously the DTO never read the
    // observation, so `target` stayed `None` for the whole agent flow.
    let h = setup_state().await;
    let bot = h
        .state
        .bot_manager
        .create_bot(CreateBotRequest {
            computer: Some(ComputerConfig {
                mode: ComputerMode::Computer,
                ..Default::default()
            }),
            ..test_create_bot_request("Observed Bot")
        })
        .await
        .unwrap();

    let control = h
        .state
        .computer_control
        .clone()
        .expect("setup wires the shared computer control");
    let shared = std::sync::Arc::new(kumo_agent::computer_gate::SharedComputerControl::new(
        control.clone(),
    ));
    h.state.computer_sessions.set_shared_control(shared.clone());
    // #2: the window-less gate ledger kind is trusted only for the
    // already-bound window, so bind (42, 7) first (this also feeds the
    // ledger via the manager); the observation below is that same
    // window.
    h.state
        .computer_sessions
        .note_observation_target(&bot.id, 42, 7, kumo_proto::ComputerAppKind::Desktop)
        .await;
    control.note_observation(&bot.id, kumo_security::Observation::now(42, 7, 3));

    let Json(dto) = get_computer_session(State(h.state.clone()), Path(bot.id.clone()))
        .await
        .unwrap();
    let target = dto.target.expect("snapshot target bound from observation");
    assert_eq!((target.pid, target.window_id), (42, 7));
    assert_eq!(target.app_kind, kumo_proto::ComputerAppKind::Desktop);
}

#[tokio::test]
async fn rewind_messages_unknown_bot_is_404_and_conversation_truncates() {
    let h = setup_state().await;

    let err = match rewind_messages(
        State(h.state.clone()),
        Path(("missing-bot".to_string(), "missing-message".to_string())),
        Json(RewindRequest {
            mode: RewindMode::Conversation,
        }),
    )
    .await
    {
        Ok(_) => panic!("rewinding a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(err.message.contains("missing-bot"), "{}", err.message);

    let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
    let bot_id = bots
        .iter()
        .find(|bot| bot.is_primary)
        .expect("default primary bot")
        .id
        .clone();

    let mut message_ids = Vec::new();
    for (role, text) in [
        (MessageRole::User, "first prompt"),
        (MessageRole::Assistant, "first reply"),
        (MessageRole::User, "second prompt"),
        (MessageRole::Assistant, "second reply"),
    ] {
        let msg = h
            .state
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: bot_id.clone(),
                role,
                content_text: text.into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 5,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
        message_ids.push(msg.id);
    }
    let target_id = message_ids[2].clone();

    let Json(resp) = rewind_messages(
        State(h.state.clone()),
        Path((bot_id.clone(), target_id.clone())),
        Json(RewindRequest {
            mode: RewindMode::Conversation,
        }),
    )
    .await
    .unwrap();
    assert_eq!(resp.bot_id, bot_id);
    assert_eq!(resp.message_id, target_id);
    assert_eq!(resp.mode, RewindMode::Conversation);
    assert_eq!(resp.prompt, "second prompt");
    assert_eq!(resp.removed_messages, 2);
    assert_eq!(resp.restored_files, 0);
    assert_eq!(resp.deleted_files, 0);
    assert!(!resp.workspace_restored);
    assert!(resp.warning.is_none());

    let Json(remaining) = list_messages(
        State(h.state.clone()),
        Path(bot_id.clone()),
        Query(ListMessagesQuery::default()),
    )
    .await
    .unwrap();
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|m| m.content_text != "second prompt"));

    // A non-user message is a validation error, not a server failure.
    let err = match rewind_messages(
        State(h.state.clone()),
        Path((bot_id, message_ids[1].clone())),
        Json(RewindRequest {
            mode: RewindMode::Conversation,
        }),
    )
    .await
    {
        Ok(_) => panic!("rewinding to an assistant message must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST, "{}", err.message);
}

#[tokio::test]
async fn rewind_preview_reports_removed_messages_without_truncating() {
    let h = setup_state().await;

    let err = match rewind_preview(
        State(h.state.clone()),
        Path(("missing-bot".to_string(), "missing-message".to_string())),
    )
    .await
    {
        Ok(_) => panic!("previewing a missing bot must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::NOT_FOUND);
    assert!(err.message.contains("missing-bot"), "{}", err.message);

    let Json(bots) = list_bots(State(h.state.clone())).await.unwrap();
    let bot_id = bots
        .iter()
        .find(|bot| bot.is_primary)
        .expect("default primary bot")
        .id
        .clone();

    let mut message_ids = Vec::new();
    for (role, text) in [
        (MessageRole::User, "first prompt"),
        (MessageRole::Assistant, "first reply"),
        (MessageRole::User, "second prompt"),
        (MessageRole::Assistant, "second reply"),
    ] {
        let msg = h
            .state
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: bot_id.clone(),
                role,
                content_text: text.into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 5,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
        message_ids.push(msg.id);
    }
    let target_id = message_ids[2].clone();

    let Json(preview) = rewind_preview(
        State(h.state.clone()),
        Path((bot_id.clone(), target_id.clone())),
    )
    .await
    .unwrap();
    assert_eq!(preview.removed_messages, 2);
    assert!(preview.restored_files.is_empty(), "{preview:?}");
    assert!(preview.deleted_files.is_empty(), "{preview:?}");
    assert!(!preview.workspace_restored);
    assert_eq!(
        preview.warning.as_deref(),
        Some("Çalışma alanı anlık görüntüsü bulunamadı; yalnızca konuşma geri alındı.")
    );

    // Preview is read-only: every message must still be present.
    let Json(remaining) = list_messages(
        State(h.state.clone()),
        Path(bot_id.clone()),
        Query(ListMessagesQuery::default()),
    )
    .await
    .unwrap();
    assert_eq!(remaining.len(), 4);

    let err = match rewind_preview(
        State(h.state.clone()),
        Path((bot_id, message_ids[1].clone())),
    )
    .await
    {
        Ok(_) => panic!("previewing an assistant message must fail"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::BAD_REQUEST, "{}", err.message);
}
