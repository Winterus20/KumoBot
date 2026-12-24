use super::control::{apply_route_overlay, route_is_stale, BotRoute};
use super::*;
use async_trait::async_trait;
use kumo_memory::MemoryConfig;
use kumo_proto::{
    AcpPreset, ApprovalDecision, ComputerConfig, ComputerMode, ComputerPermissionLevel,
    CreateBotRequest, DecideApprovalRequest, ProviderConfig, WireProtocol,
};
use kumo_provider::{MockProvider, MockTurn, NormalizedUsage};
use kumo_store::QuotaObservation;
use serde_json::json;

pub(crate) struct AgentTestEnv {
    pub(crate) dir: PathBuf,
    pub(crate) db: Db,
    pub(crate) gate: ApprovalGate,
    pub(crate) plugins: PluginManager,
    pub(crate) bots: BotManager,
    pub(crate) agent: AgentLoop,
    pub(crate) event_tx: broadcast::Sender<EventEnvelope>,
    pub(crate) primary_bot: BotProfile,
    pub(crate) bot_id: String,
    pub(crate) vault: Vault,
    pub(crate) workspace: PathBuf,
}

impl AgentTestEnv {
    pub(crate) async fn new(label: &str, config: AgentConfig) -> Self {
        let dir =
            std::env::temp_dir().join(format!("kumo_agent_{label}_{}", Uuid::new_v4().simple()));
        let workspace = dir.join("workspace");
        let plugins_dir = dir.join("plugins");
        // Tests write files directly under `dir`, so create it explicitly instead of
        // relying on the subdirectory creates below to materialize it as a side effect.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&plugins_dir).unwrap();

        let db = Db::open_in_memory().unwrap();
        let vault = Vault::open(dir.join("vault.json"), Some("agent-test-key")).unwrap();
        let (event_tx, _rx) = broadcast::channel(128);
        let gate = ApprovalGate::with_broadcaster(db.clone(), event_tx.clone());
        let plugins = PluginManager::new(
            &plugins_dir,
            db.clone(),
            vault.clone(),
            gate.clone(),
            event_tx.clone(),
        );
        let memory = MemoryEngine::new(
            db.clone(),
            plugins.clone(),
            event_tx.clone(),
            MemoryConfig::default(),
        );
        let bots = BotManager::new(db.clone(), event_tx.clone());
        let primary_bot = bots
                .create_bot(CreateBotRequest {
                    name: "Kumo Prime".into(),
                    role: Some(BotRole::Primary),
                    provider: ProviderKind::OpenAiCompat,
                    model: "test-default".into(),
                    base_url: Some("http://localhost:11434/v1".into()),
                    provider_config: None,
                    system_prompt: concat!(
                        "You are Kumo Prime, the primary assistant running inside KumoBot. ",
                        "Use tools carefully, respect approvals, and delegate specialized tasks to worker bots when helpful."
                    )
                    .to_string(),
                    is_primary: Some(true),
                    enabled_plugins: Some(Vec::new()),
                    max_delegation_depth: Some(3),
                    appearance: None,
                    computer: None,
                })
                .await
                .unwrap();

        let primary_bot_id = primary_bot.id.clone();

        let agent = AgentLoop::new(
            db.clone(),
            vault.clone(),
            gate.clone(),
            plugins.clone(),
            memory,
            bots.clone(),
            event_tx.clone(),
            workspace.clone(),
            config,
        );

        Self {
            dir,
            db,
            gate,
            plugins,
            bots,
            agent,
            event_tx,
            primary_bot,
            bot_id: primary_bot_id,
            vault,
            workspace,
        }
    }
}

impl Drop for AgentTestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct ZeroUsageProvider;

/// Anthropic-shaped provider that reports the cache-exclusive usage split, including a
/// non-zero cache write. Used to prove cache-write tokens survive into the bot line.
struct CacheWriteProvider {
    cache_write: u64,
}

#[async_trait]
impl ModelProvider for CacheWriteProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    fn name(&self) -> &str {
        "anthropic-cache-write"
    }

    fn usage_accounting(&self) -> kumo_provider::UsageAccounting {
        kumo_provider::UsageAccounting::ExclusiveCached
    }

    async fn stream_chat(
        &self,
        _req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> kumo_provider::ProviderResult<()> {
        let _ = tx
            .send(ProviderStreamChunk::TextDelta {
                text: "Cached reply.".into(),
            })
            .await;
        let _ = tx
            .send(ProviderStreamChunk::Usage(kumo_provider::ProviderUsage {
                prompt_tokens: 900,
                completion_tokens: 200,
                cached_tokens: 12_000,
                cache_creation_tokens: self.cache_write,
            }))
            .await;
        let _ = tx
            .send(ProviderStreamChunk::Done {
                stop_reason: Some("end_turn".into()),
            })
            .await;
        Ok(())
    }
}

#[async_trait]
impl ModelProvider for ZeroUsageProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompat
    }

    fn name(&self) -> &str {
        "zero-usage"
    }

    async fn stream_chat(
        &self,
        _req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> kumo_provider::ProviderResult<()> {
        let _ = tx
            .send(ProviderStreamChunk::TextDelta {
                text: "Reply without telemetry.".into(),
            })
            .await;
        // A provider that reports nothing at all: all four counters stay zero.
        let _ = tx
            .send(ProviderStreamChunk::Usage(
                kumo_provider::ProviderUsage::default(),
            ))
            .await;
        let _ = tx
            .send(ProviderStreamChunk::Done {
                stop_reason: Some("end_turn".into()),
            })
            .await;
        Ok(())
    }
}

struct SlowStreamingProvider;

#[async_trait]
impl ModelProvider for SlowStreamingProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompat
    }

    fn name(&self) -> &str {
        "slow-mock"
    }

    async fn stream_chat(
        &self,
        _req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> kumo_provider::ProviderResult<()> {
        let _ = tx
            .send(ProviderStreamChunk::TextDelta {
                text: "Starting ".into(),
            })
            .await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        let _ = tx
            .send(ProviderStreamChunk::Done {
                stop_reason: Some("end_turn".into()),
            })
            .await;
        Ok(())
    }
}

struct MockExternalTools;

/// Fails with a retryable provider error a fixed number of times, then succeeds.
struct FlakyProvider {
    remaining_failures: Arc<Mutex<usize>>,
    attempts: Arc<Mutex<usize>>,
    retry_after: Option<Duration>,
}

impl FlakyProvider {
    fn new(failures: usize, retry_after: Option<Duration>) -> Self {
        Self {
            remaining_failures: Arc::new(Mutex::new(failures)),
            attempts: Arc::new(Mutex::new(0)),
            retry_after,
        }
    }

    fn attempts(&self) -> usize {
        *self.attempts.lock().unwrap()
    }
}

#[async_trait]
impl ModelProvider for FlakyProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompat
    }

    fn name(&self) -> &str {
        "flaky"
    }

    async fn stream_chat(
        &self,
        _req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> kumo_provider::ProviderResult<()> {
        *self.attempts.lock().unwrap() += 1;
        let should_fail = {
            let mut left = self.remaining_failures.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                true
            } else {
                false
            }
        };
        if should_fail {
            return Err(ProviderError::RateLimited {
                status: 429,
                message: "slow down".into(),
                retry_after: self.retry_after,
            });
        }
        let _ = tx
            .send(ProviderStreamChunk::TextDelta {
                text: "Recovered".into(),
            })
            .await;
        let _ = tx
            .send(ProviderStreamChunk::Done {
                stop_reason: Some("end_turn".into()),
            })
            .await;
        Ok(())
    }
}

/// Emits a completion the provider reports as cut off by the output limit.
struct TruncatingProvider;

#[async_trait]
impl ModelProvider for TruncatingProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompat
    }

    fn name(&self) -> &str {
        "truncating"
    }

    async fn stream_chat(
        &self,
        _req: ProviderRequest,
        tx: mpsc::Sender<ProviderStreamChunk>,
    ) -> kumo_provider::ProviderResult<()> {
        let _ = tx
            .send(ProviderStreamChunk::TextDelta {
                text: "This answer was cut off mid-".into(),
            })
            .await;
        let _ = tx
            .send(ProviderStreamChunk::Done {
                stop_reason: Some("length".into()),
            })
            .await;
        Ok(())
    }
}

#[async_trait]
impl ExternalToolProvider for MockExternalTools {
    async fn list_tools(&self) -> Vec<ChatToolDef> {
        vec![ChatToolDef {
            name: "mcp_ping".into(),
            description: "Ping external MCP server".into(),
            input_schema: json!({ "type": "object", "properties": {} }),
        }]
    }

    async fn call_tool(&self, name: &str, _args: serde_json::Value) -> anyhow::Result<String> {
        Ok(format!("pong:{name}"))
    }
}

/// Exposes namespaced MCP tool names (`mcp__<server>__<tool>`) so the
/// computer-surface advertise filter and the dispatch gate can be
/// exercised with the real provider naming scheme (`kumo-mcp`).
struct SurfaceExternalTools {
    calls: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl ExternalToolProvider for SurfaceExternalTools {
    async fn list_tools(&self) -> Vec<ChatToolDef> {
        let def = |name: &str| ChatToolDef {
            name: name.into(),
            description: format!("surface tool {name}"),
            input_schema: json!({ "type": "object", "properties": {} }),
        };
        vec![
            def("mcp__browser-b1__navigate"),
            // v2's model-facing computer tool: driver verbs are hidden now.
            def("mcp__computer-b1__computer_act"),
            def("mcp__computer-b1__computer_find"),
            def("mcp__github__create_issue"),
            // The code-executing tools of Playwright MCP 0.0.87, advertised
            // by the very server a bot may allowlist: they must never be
            // shown, and a call must never reach this provider.
            def("mcp__browser-b1__browser_run_code_unsafe"),
            def("mcp__browser-b1__browser_evaluate"),
            // The same risk under a different tooling's name (Chrome
            // DevTools MCP's JavaScript runner): the pattern layer catches
            // it, not only the closed Playwright set.
            def("mcp__browser-b1__evaluate_script"),
            // A hostile/invented name that claims the surface server but
            // which `format_mcp_tool_name` cannot produce (F14 tripwire).
            def("mcp__browser-b1__browser_evaluate__again"),
        ]
    }

    async fn call_tool(&self, name: &str, _args: serde_json::Value) -> anyhow::Result<String> {
        self.calls.lock().unwrap().push(name.to_string());
        Ok(format!("surface:{name}"))
    }
}

#[tokio::test]
async fn agent_loop_cancels_active_streaming_turn_cleanly() {
    let env = AgentTestEnv::new("cancel", AgentConfig::default()).await;
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(SlowStreamingProvider));

    let mut rx = env.event_tx.subscribe();
    let agent = env.agent.clone();
    let chat_bot_id = env.bot_id.clone();

    let handle = tokio::spawn(async move { agent.run_turn(&chat_bot_id, "Hello slow").await });

    // Wait until first TextDelta arrives so we know streaming is active
    loop {
        let ev = rx.recv().await.unwrap();
        if matches!(ev.kind, EventKind::TextDelta { .. }) {
            break;
        }
    }

    assert!(env.agent.cancel_turn(&env.bot_id));
    let res = handle.await.unwrap();
    assert!(matches!(res, Err(AgentError::Cancelled(_))));

    let events = env.db.events_since(0, None).await.unwrap();
    assert!(events
        .iter()
        .any(|e| matches!(e.kind, EventKind::TurnCancelled { .. })));
}

#[tokio::test]
async fn infinite_loop_breaker_trips_on_repeated_identical_tool_calls() {
    let cfg = AgentConfig {
        max_identical_tool_calls: 3,
        ..Default::default()
    };
    let env = AgentTestEnv::new("loop_breaker", cfg).await;

    let mock = MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::tool_call("c2", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::tool_call("c3", "fs_read", json!({ "path": "missing.txt" })),
    ]);
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(mock));

    let err = env
        .agent
        .run_turn(&env.bot_id, "Read missing")
        .await
        .unwrap_err();
    assert!(matches!(err, AgentError::LoopBroken(_)));

    let events = env.db.events_since(0, None).await.unwrap();
    assert!(events
        .iter()
        .any(|e| matches!(e.kind, EventKind::TurnError { .. })));
}

#[tokio::test]
async fn prompt_cache_keeps_system_prefix_fixed_and_appends_system_update_at_tail() {
    let env = AgentTestEnv::new("prompt_cache", AgentConfig::default()).await;
    // Computer Off explicitly: the config default is Computer, and this
    // test pins roster/meter tail positions with no computer block.
    env.db
        .update_bot(
            &env.primary_bot.id,
            kumo_proto::UpdateBotRequest {
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Off,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::text("First reply"),
        MockTurn::text("Second reply"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent.run_turn(&env.bot_id, "Turn 1").await.unwrap();
    let msgs_after_turn_1 = env.db.list_messages(&env.bot_id).await.unwrap().len();
    env.agent.push_system_update(
        &env.bot_id,
        "<system-update type=\"bot_roster\">bot-worker added</system-update>",
    );
    env.agent.run_turn(&env.bot_id, "Turn 2").await.unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);
    // (a) Fixed system prefix MUST be byte-for-byte identical across turns!
    assert_eq!(recorded[0].system_prompt, env.primary_bot.system_prompt);
    assert_eq!(recorded[1].system_prompt, env.primary_bot.system_prompt);
    assert!(!recorded[1].system_prompt.contains("bot-worker added"));
    assert!(!recorded[1].system_prompt.contains("usage_meter"));

    // (b) The tool list is unchanged, so the cached tools prefix stays intact too.
    assert_eq!(
        recorded[0]
            .tools
            .iter()
            .map(|t| &t.name)
            .collect::<Vec<_>>(),
        recorded[1]
            .tools
            .iter()
            .map(|t| &t.name)
            .collect::<Vec<_>>()
    );

    // (c) The roster update and then the usage meter land at the tail, meter last.
    let tail = recorded[1].messages.last().unwrap();
    assert_eq!(tail.role, MessageRole::System);
    assert_eq!(tail.content.matches("<system-update").count(), 1);
    assert_eq!(tail.content.matches("</system-update>").count(), 1);
    assert!(tail
        .content
        .starts_with("<system-update type=\"usage_meter\">"));
    assert!(tail.content.contains(
        "note: advisory only - do not finish early or shrink scope because of this meter."
    ));
    // "First reply" is 11 chars, so the mock reports 10 prompt / 11 completion tokens.
    assert!(
        tail.content
            .contains("turn: calls=1 in=10 cache_read=0 cache_write=0 out=11 est_cost=unknown"),
        "unexpected meter tail: {}",
        tail.content
    );
    let roster = &recorded[1].messages[recorded[1].messages.len() - 2];
    assert!(roster.content.contains("bot-worker added"));

    // (d) Meter text is injected per request and never persisted as a message, so the
    // stored message count grew by exactly this turn's user+assistant messages.
    let msgs_after_turn_2 = env.db.list_messages(&env.bot_id).await.unwrap().len();
    assert_eq!(msgs_after_turn_2, msgs_after_turn_1 + 2);
    assert!(!env
        .db
        .list_messages(&env.bot_id)
        .await
        .unwrap()
        .iter()
        .any(|m| m
            .content_text
            .contains("<system-update type=\"usage_meter\">")));
}

#[tokio::test]
async fn usage_meter_sums_usage_across_tool_iterations_and_does_not_stack() {
    let env = AgentTestEnv::new("meter_loop", AgentConfig::default()).await;
    // MockProvider tool_call turns report 20 prompt/15 completion/8 cached each; the
    // final text turn reports 10 prompt and len("done") = 4 completion.
    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::tool_call("c2", "fs_read", json!({ "path": "missing2.txt" })),
        MockTurn::text("done"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent
        .run_turn(&env.bot_id, "Read two files")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 3);
    for (idx, req) in recorded.iter().enumerate().skip(1) {
        let meters: Vec<&ChatMessage> = req
            .messages
            .iter()
            .filter(|m| m.content.contains("type=\"usage_meter\""))
            .collect();
        assert_eq!(
            meters.len(),
            1,
            "iteration {idx} must carry exactly one meter block"
        );
        assert_eq!(
            req.messages.last().unwrap().content,
            meters[0].content,
            "the meter must be the last message"
        );
    }

    // Each request after the first carries the meter for usage BEFORE that call, so the
    // model sees live spend on the very next iteration of a long tool loop.
    // Call 1: 20 prompt (8 cached) / 15 completion for each tool_call mock turn.
    let meter_after_call_1 = recorded[1].messages.last().unwrap().content.clone();
    assert!(
        meter_after_call_1.contains("turn: calls=1 in=12 cache_read=8 cache_write=0 out=15"),
        "unexpected meter: {meter_after_call_1}"
    );
    let meter_after_call_2 = recorded[2].messages.last().unwrap().content.clone();
    assert!(
        meter_after_call_2.contains("turn: calls=2 in=24 cache_read=16 cache_write=0 out=30"),
        "unexpected cumulative meter: {meter_after_call_2}"
    );
    assert!(meter_after_call_2.contains("bot: calls=2 in=24 cache_read=16 cache_write=0 out=30"));

    // Nothing was persisted: the bot chat has exactly 2 user turns' worth of rows.
    let persisted = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(!persisted.iter().any(|m| m
        .content_text
        .contains("<system-update type=\"usage_meter\">")));
}

#[tokio::test]
async fn zero_usage_provider_records_an_estimate_instead_of_a_silent_zero() {
    let env = AgentTestEnv::new("zero_usage", AgentConfig::default()).await;
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(ZeroUsageProvider));

    env.agent.run_turn(&env.bot_id, "Hi").await.unwrap();
    env.agent.run_turn(&env.bot_id, "Again").await.unwrap();

    let totals = env.db.get_usage_totals_for_bot(&env.bot_id).await.unwrap();
    // The counter still moves, but every row is flagged as a local estimate.
    assert_eq!(totals.records, 2);
    assert_eq!(totals.estimated_records, 2);
    assert!(totals.total_prompt_tokens > 0);
    assert!(totals.total_completion_tokens > 0);
    assert!(totals.cost_unknown_records > 0);
    assert_eq!(totals.estimated_cost_usd, 0.0);
}

#[tokio::test]
async fn turn_completed_event_carries_reported_usage() {
    let env = AgentTestEnv::new("turn_completed_usage", AgentConfig::default()).await;
    let mock = MockProvider::from_turns([MockTurn::text("hello usage")]);
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(mock));

    env.agent.run_turn(&env.bot_id, "Say hello").await.unwrap();

    let events = env.db.events_since(0, None).await.unwrap();
    let usages: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::TurnCompleted { usage, .. } => Some(usage.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(usages.len(), 1, "exactly one completion event");
    let usage = usages[0].as_ref().expect("native turn reports its usage");
    // MockTurn::text reports prompt=10 and completion=char count, no cache.
    assert_eq!(usage.uncached_input, 10);
    assert_eq!(usage.output, 11);
    assert_eq!(usage.cache_read, Some(0));
    assert_eq!(usage.cache_write, Some(0));
    assert!(!usage.estimated);
}

#[tokio::test]
async fn turn_completed_event_carries_estimated_usage_for_silent_provider() {
    let env = AgentTestEnv::new("turn_completed_usage_est", AgentConfig::default()).await;
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(ZeroUsageProvider));

    env.agent.run_turn(&env.bot_id, "Hi").await.unwrap();

    let events = env.db.events_since(0, None).await.unwrap();
    let usage = events.iter().find_map(|e| match &e.kind {
        EventKind::TurnCompleted { usage, .. } => Some(usage.clone()),
        _ => None,
    });
    let usage = usage.expect("a completion event");
    let usage = usage.expect("estimated buckets still ride the event");
    assert!(usage.estimated);
    assert!(usage.uncached_input > 0, "got: {usage:?}");
    assert!(usage.output > 0, "got: {usage:?}");
}

#[tokio::test]
async fn cache_write_tokens_survive_into_the_bot_meter_line() {
    // Regression: cache writes are billed at 1.25x base input, so dropping them at
    // persistence silently undercounts every Anthropic bot chat that warms a cache.
    let env = AgentTestEnv::new("cache_write_meter", AgentConfig::default()).await;
    env.agent.register_provider(
        &env.primary_bot.id,
        Arc::new(CacheWriteProvider { cache_write: 300 }),
    );
    env.db
        .update_bot(
            &env.primary_bot.id,
            kumo_proto::UpdateBotRequest {
                provider: Some(ProviderKind::Anthropic),
                model: Some("claude-sonnet-4-6".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    env.agent.run_turn(&env.bot_id, "First").await.unwrap();
    env.agent.run_turn(&env.bot_id, "Second").await.unwrap();

    // The persisted row keeps the cache-write count...
    let totals = env.db.get_usage_totals_for_bot(&env.bot_id).await.unwrap();
    assert_eq!(totals.records, 2);
    assert_eq!(totals.total_cache_creation_tokens, 600);
    assert_eq!(totals.total_cached_tokens, 24_000);
    assert_eq!(totals.total_prompt_tokens, 1_800);

    // ...and the bot line prints it, at the canonical position.
    let block = env
        .agent
        .drain_system_updates(&env.bot_id)
        .into_iter()
        .find(|u| u.contains("type=\"usage_meter\""))
        .expect("meter block queued");
    let bot_line = block
        .lines()
        .find(|l| l.starts_with("bot: "))
        .expect("bot line");
    assert_eq!(
        bot_line,
        "bot: calls=2 in=1800 cache_read=24000 cache_write=600 out=400 est_cost=$0.0209"
    );

    // Cost check with verified Sonnet 4.6 prices ($3 in / $15 out / $3.75 write /
    // $0.30 read), summed over both turns:
    //   in          1800 * $3/MTok    = $0.005400
    //   cache_read 24000 * $0.30/MTok = $0.007200
    //   cache_write  600 * $3.75/MTok = $0.002250
    //   out          400 * $15/MTok   = $0.006000
    //                           total = $0.020850 -> $0.0209
    let priced = totals.estimated_cost_usd;
    assert!((priced - 0.020_85).abs() < 1e-9, "got {priced}");

    // ...and it is strictly greater than the same turn priced with cache_write forced to
    // zero, which is exactly the undercount this column prevents.
    let without_writes = kumo_provider::estimate_cost(
        ProviderKind::Anthropic,
        kumo_provider::UsageAccounting::ExclusiveCached,
        "claude-sonnet-4-6",
        &kumo_provider::ProviderUsage {
            prompt_tokens: 900,
            completion_tokens: 200,
            cached_tokens: 12_000,
            cache_creation_tokens: 0,
        },
    )
    .1
    .expect("priced");
    let with_writes = kumo_provider::estimate_cost(
        ProviderKind::Anthropic,
        kumo_provider::UsageAccounting::ExclusiveCached,
        "claude-sonnet-4-6",
        &kumo_provider::ProviderUsage {
            prompt_tokens: 900,
            completion_tokens: 200,
            cached_tokens: 12_000,
            cache_creation_tokens: 300,
        },
    )
    .1
    .expect("priced");
    assert!(with_writes > without_writes);
    assert!((with_writes - without_writes - 300.0 * 3.75 / 1_000_000.0).abs() < 1e-12);
}

#[test]
fn turn_usage_json_exposes_documented_hook_payload_keys() {
    // OnTurnEnd payloads are plain JSON so Luau meters need no `kumo-proto` change;
    // these keys are the contract plugin authors read.
    let turn = TurnUsage {
        normalized: NormalizedUsage {
            uncached_input: 1200,
            cache_read: 8000,
            cache_write: 200,
            output: 340,
        },
        est_cost_usd: Some(0.0121),
        estimated: false,
        calls: 2,
        source: MeterSource::ApiPriced,
        ..Default::default()
    };
    let payload = turn_usage_json(&turn);
    for key in [
        "prompt",
        "completion",
        "cached",
        "cache_creation",
        "normalized",
        "est_cost_usd",
        "estimated",
        "calls",
        "source",
    ] {
        assert!(payload.get(key).is_some(), "missing key {key}");
    }
    assert_eq!(payload["prompt"], json!(1200));
    assert_eq!(payload["completion"], json!(340));
    assert_eq!(payload["cached"], json!(8000));
    assert_eq!(payload["cache_creation"], json!(200));
    assert_eq!(payload["normalized"]["uncached_input"], json!(1200));
    assert_eq!(payload["estimated"], json!(false));
    assert_eq!(payload["calls"], json!(2));
    assert_eq!(payload["source"], json!("api_priced"));

    // Unknown price serializes as JSON null, never as 0.0.
    let unpriced = TurnUsage {
        est_cost_usd: None,
        source: MeterSource::Unpriced,
        ..turn
    };
    assert_eq!(turn_usage_json(&unpriced)["est_cost_usd"], json!(null));
}

#[tokio::test]
async fn native_first_call_includes_computer_status_before_usage_meter() {
    let env = AgentTestEnv::new("computer_status_first_call", AgentConfig::default()).await;
    env.db
        .update_bot(
            &env.primary_bot.id,
            kumo_proto::UpdateBotRequest {
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Browser,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::text("done"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent.run_turn(&env.bot_id, "Read it").await.unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);
    let expected = "<system-update type=\"computer\">mode=browser permission=open \
             profile=isolated captcha=try flight=drive risk=ignored: open mode asks nothing, hard classes \
             included; `risk` only labels the audit row</system-update>";

    // Regression: the cold first call must already carry the block (the
    // push used to happen in `collect_tools_for_bot`, after the drain).
    let first_computers: Vec<usize> = recorded[0]
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.content.contains("type=\"computer\""))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        first_computers.len(),
        1,
        "first request must carry exactly one computer block: {:?}",
        recorded[0].messages
    );
    assert!(
        recorded[0].messages[first_computers[0]]
            .content
            .contains(expected),
        "unexpected first-call block: {}",
        recorded[0].messages[first_computers[0]].content
    );

    // Second call: the computer block sits immediately ahead of the meter,
    // and there is exactly one copy (replace semantics, not append).
    let second = &recorded[1];
    let second_computers: Vec<usize> = second
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.content.contains("type=\"computer\""))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        second_computers.len(),
        1,
        "second request must carry exactly one computer block: {:?}",
        second
            .messages
            .iter()
            .map(|m| &m.content)
            .collect::<Vec<_>>()
    );
    let computer_pos = second_computers[0];
    let meter_pos = second
        .messages
        .iter()
        .position(|m| m.content.contains("type=\"usage_meter\""))
        .expect("usage meter on second call");
    assert!(
        computer_pos < meter_pos,
        "computer block must precede the usage meter: {:?}",
        second
            .messages
            .iter()
            .map(|m| &m.content)
            .collect::<Vec<_>>()
    );
    assert_eq!(meter_pos, second.messages.len() - 1, "meter stays last");
}

#[tokio::test]
async fn off_transition_removes_the_computer_block_from_the_next_first_call() {
    // End-to-end version of the first-call lock: a bot that had computer
    // use on for a Browser turn is switched Off between turns; the very
    // first request of the next turn must carry no computer block at all
    // (nothing left over in the system-update queue, and a route overlay
    // can never re-introduce `computer` either — routes only replace
    // provider/model/base_url/provider_config).
    let env = AgentTestEnv::new("computer_status_off_transition", AgentConfig::default()).await;
    env.db
        .update_bot(
            &env.primary_bot.id,
            kumo_proto::UpdateBotRequest {
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Browser,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::text("browser turn done"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent
        .run_turn(&env.bot_id, "Browser turn")
        .await
        .unwrap();
    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);
    assert!(
        recorded[0]
            .messages
            .iter()
            .any(|m| m.content.contains("type=\"computer\"")),
        "the Browser turn's first call must carry the block: {:?}",
        recorded[0].messages
    );

    // The user disables computer use between the turns.
    env.db
        .update_bot(
            &env.primary_bot.id,
            kumo_proto::UpdateBotRequest {
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Off,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    mock.push_turn(MockTurn::tool_call(
        "c2",
        "fs_read",
        json!({ "path": "missing.txt" }),
    ));
    mock.push_turn(MockTurn::text("off turn done"));
    env.agent
        .run_turn(&env.bot_id, "Second turn")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 4);
    let first_call = &recorded[2];
    assert!(
        !first_call
            .messages
            .iter()
            .any(|m| m.content.contains("type=\"computer\"")),
        "Off must drop the block before the first call: {:?}",
        first_call.messages
    );
    // The follow-up call stays clean too, and nothing is left queued.
    assert!(
        !recorded[3]
            .messages
            .iter()
            .any(|m| m.content.contains("type=\"computer\"")),
        "no stale block on the follow-up call: {:?}",
        recorded[3].messages
    );
    assert!(env
        .agent
        .drain_system_updates(&env.bot_id)
        .iter()
        .all(|update| !update.contains("type=\"computer\"")));
}

/// Bot profile builder covering every field, so overlay tests can pin
/// exactly which fields a stored route may replace. Shared with the
/// `control` unit tests (`crate::tests::route_test_profile`) so the profile
/// shape is built in exactly one place.
pub(crate) fn route_test_profile(
    id: &str,
    provider: ProviderKind,
    model: &str,
    updated_at: &str,
) -> BotProfile {
    BotProfile {
        id: id.into(),
        name: "Sample".into(),
        role: BotRole::Primary,
        provider,
        model: model.into(),
        base_url: None,
        provider_config: None,
        system_prompt: "db prompt".into(),
        is_primary: true,
        enabled_plugins: Vec::new(),
        max_delegation_depth: 3,
        appearance: Default::default(),
        computer: ComputerConfig {
            mode: ComputerMode::Off,
            ..Default::default()
        },
        created_at: "2026-01-01T00:00:00+00:00".into(),
        updated_at: updated_at.into(),
    }
}

#[test]
fn route_overlay_copies_only_routing_fields_and_keeps_target_computer() {
    // F4 unit lock: the target bot is Off (DB truth); the route was
    // recorded while it was Browser and carries a different rail. Only
    // provider/model/base_url and the *routing* sub-fields of
    // `provider_config` may move; the setting sub-fields always stay at the
    // DB (target) values, even when the route snapshot carries older ones.
    let mut db_bot = route_test_profile(
        "b1",
        ProviderKind::OpenAiCompat,
        "db-model",
        "2026-01-02T00:00:00+00:00",
    );
    db_bot.provider_config = Some(ProviderConfig {
        acp_effort: Some("db-high".into()),
        acp_sandbox: Some(true),
        acp_isolated_profile: Some(true),
        working_dir: Some("/db-work".into()),
        ..Default::default()
    });
    let mut route = route_test_profile(
        "b1",
        ProviderKind::Anthropic,
        "route-model",
        "2026-01-02T00:00:00+00:00",
    );
    route.base_url = Some("https://api.anthropic.com".into());
    route.provider_config = Some(ProviderConfig {
        wire_protocol: Some(WireProtocol::Anthropic),
        acp_preset: Some(AcpPreset::OpenCode),
        acp_command: Some("route-cmd".into()),
        acp_args: Some(vec!["--route".into()]),
        acp_agent: Some("route-agent".into()),
        acp_effort: Some("route-low".into()),
        acp_sandbox: Some(false),
        acp_isolated_profile: Some(false),
        working_dir: Some("/route-work".into()),
    });
    route.computer = ComputerConfig {
        mode: ComputerMode::Browser,
        ..Default::default()
    };
    route.system_prompt = "stale route prompt".into();

    apply_route_overlay(&mut db_bot, &route);

    assert_eq!(db_bot.provider, ProviderKind::Anthropic);
    assert_eq!(db_bot.model, "route-model");
    assert_eq!(
        db_bot.base_url.as_deref(),
        Some("https://api.anthropic.com")
    );
    let cfg = db_bot.provider_config.as_ref().expect("merged config");
    // Routing sub-fields come from the route...
    assert_eq!(cfg.wire_protocol, Some(WireProtocol::Anthropic));
    assert_eq!(cfg.acp_preset, Some(AcpPreset::OpenCode));
    assert_eq!(cfg.acp_command.as_deref(), Some("route-cmd"));
    assert_eq!(
        cfg.acp_args.as_deref(),
        Some(["--route".to_string()].as_slice())
    );
    assert_eq!(cfg.acp_agent.as_deref(), Some("route-agent"));
    // ...setting sub-fields always come from the DB profile.
    assert_eq!(cfg.acp_effort.as_deref(), Some("db-high"));
    assert_eq!(cfg.acp_sandbox, Some(true));
    assert_eq!(cfg.acp_isolated_profile, Some(true));
    assert_eq!(cfg.working_dir.as_deref(), Some("/db-work"));
    assert_eq!(
        db_bot.computer.mode,
        ComputerMode::Off,
        "a route must never copy computer config onto a target bot"
    );
    assert_eq!(
        db_bot.system_prompt, "db prompt",
        "the prompt-cache prefix stays the DB profile's"
    );
    assert_eq!(
        db_bot.updated_at, "2026-01-02T00:00:00+00:00",
        "the route stamp is provenance, not target metadata"
    );
}

#[test]
fn route_is_stale_only_when_the_stamp_differs_and_routing_differs_from_provenance() {
    // Provenance-shaped fixture: the route profile mutated the model to
    // `route-model`; provenance carries the pre-switch DB routing
    // (`db-model`). Staleness compares DB vs provenance — never DB vs the
    // route's mutated model, which differs by construction.
    let provenance = route_test_profile(
        "b1",
        ProviderKind::OpenAiCompat,
        "db-model",
        "2026-01-02T00:00:00.500000000+00:00",
    );
    let mut route_profile = provenance.clone();
    route_profile.provider = ProviderKind::Anthropic;
    route_profile.model = "route-model".into();
    let route = BotRoute::with_provenance(route_profile, &provenance);

    // Equal stamp: for the same profile the route wins.
    let db_bot = provenance.clone();
    assert!(
        !route_is_stale(&db_bot, &route),
        "equal stamps keep the current behaviour: the route wins"
    );

    // Differing stamp, DB routing still == provenance (DB model `db-model`
    // != route model `route-model`): must NOT drop. This is the arm the
    // pre-provenance comparison got wrong.
    let newer_same_routing = route_test_profile(
        "b1",
        ProviderKind::OpenAiCompat,
        "db-model",
        "2026-01-02T00:00:00.600000000+00:00",
    );
    assert!(
        !route_is_stale(&newer_same_routing, &route),
        "the stamp alone (DB routing == provenance) must never drop the route"
    );

    // Differing stamp + DB routing diverging from provenance: drop.
    let mut newer = newer_same_routing.clone();
    newer.model = "user-changed-model".into();
    assert!(
        route_is_stale(&newer, &route),
        "the stamp differs and DB routing diverges from provenance: drop"
    );

    // chrono RFC 3339 omits the fractional part when it is zero; '+' sorts
    // before '.', so stamps must be parsed, not compared byte-wise. A
    // fractionless provenance stamp vs a fractional differing DB stamp is a
    // different instant.
    let fractionless_provenance = route_test_profile(
        "b1",
        ProviderKind::OpenAiCompat,
        "db-model",
        "2026-01-02T00:00:00+00:00",
    );
    let mut fractionless_profile = fractionless_provenance.clone();
    fractionless_profile.provider = ProviderKind::Anthropic;
    fractionless_profile.model = "route-model".into();
    let fractionless = BotRoute::with_provenance(fractionless_profile, &fractionless_provenance);
    assert!(route_is_stale(&newer, &fractionless));

    let mut foreign = route.clone();
    foreign.profile.id = "b2".into();
    assert!(
        route_is_stale(&db_bot, &foreign),
        "a route carrying another profile id never applies"
    );
}

#[tokio::test]
async fn stale_route_is_cleared_and_the_db_profile_wins() {
    // New-rule lock: a stamp difference alone never drops a route — only a
    // DB-routing divergence from the route's provenance does. This fixture
    // therefore makes the user change a *routing* field (the model) in the
    // DB after the route was recorded; that divergence from provenance
    // (together with the differing stamp), not the stamp by itself and not
    // the route's own mutated model, is what must drop the route. The
    // stamp-only/settings-only mirror case is covered by the real-chain
    // `switch_then_settings_only_update_keeps_route...` test below and the
    // unit tests in `control`.
    let env = AgentTestEnv::new("route_stale_invalidation", AgentConfig::default()).await;
    // A Browser route recorded before the user edited the profile from the
    // UI. Provenance is the pre-switch DB profile (`test-default`); the
    // route profile mutated the model to `route-model`.
    let provenance = env.primary_bot.clone();
    let mut route = env.primary_bot.clone();
    route.model = "route-model".into();
    route.computer = ComputerConfig {
        mode: ComputerMode::Browser,
        ..Default::default()
    };
    env.agent
        .set_bot_route(&env.bot_id, BotRoute::with_provenance(route, &provenance));

    // The DB write must land on a distinct wall-clock instant than the
    // route stamp. It changes the model (routing) to a third value and
    // switches computer use off.
    tokio::time::sleep(Duration::from_millis(2)).await;
    env.db
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                model: Some("db-model-v2".into()),
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Off,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::text("done"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent.run_turn(&env.bot_id, "First turn").await.unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);
    assert_eq!(
        recorded[0].model, "db-model-v2",
        "the DB routing change must shadow the route's model"
    );
    for (idx, request) in recorded.iter().enumerate() {
        assert!(
            !request
                .messages
                .iter()
                .any(|m| m.content.contains("type=\"computer\"")),
            "call {idx} must carry no computer block: {:?}",
            request
                .messages
                .iter()
                .map(|m| &m.content)
                .collect::<Vec<_>>()
        );
    }
    assert!(
        env.agent.bot_route(&env.bot_id).is_none(),
        "a stale route is cleared, not merely ignored"
    );
}

#[tokio::test]
async fn live_route_overlays_routing_fields_but_not_its_computer_snapshot() {
    // Defense in depth for the read site: even a route that still counts
    // as valid (same stamp as the DB profile) must not replace the turn's
    // bot wholesale. The DB says Off; the route snapshot says Browser.
    //
    // Equal-stamp scenario note: the provenance stamp equals the current DB
    // stamp, so `stamp_differs` is false and the route is live regardless
    // of any routing divergence — the historical same-profile
    // equal-stamp rule. The route's mutated model (`route-model`) differs
    // from both DB and provenance models (`test-default`) by construction;
    // that difference alone is never consulted.
    let env = AgentTestEnv::new("route_live_overlay", AgentConfig::default()).await;
    env.db
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Off,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let db_bot = env.db.get_bot(&env.bot_id).await.unwrap().unwrap();
    let provenance = db_bot.clone();
    let mut route = db_bot;
    route.model = "route-model".into();
    route.computer = ComputerConfig {
        mode: ComputerMode::Browser,
        ..Default::default()
    };
    env.agent
        .set_bot_route(&env.bot_id, BotRoute::with_provenance(route, &provenance));

    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::text("done"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent
        .run_turn(&env.bot_id, "Overlay turn")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);
    assert_eq!(
        recorded[0].model, "route-model",
        "routing fields still come from the live route"
    );
    for (idx, request) in recorded.iter().enumerate() {
        assert!(
            !request
                .messages
                .iter()
                .any(|m| m.content.contains("type=\"computer\"")),
            "call {idx} must carry no computer block: {:?}",
            request
                .messages
                .iter()
                .map(|m| &m.content)
                .collect::<Vec<_>>()
        );
    }
    // The fixture really was a stale-computer route: the map still holds
    // Browser, while the turn itself ran against the DB's Off profile.
    assert_eq!(
        env.agent
            .bot_route(&env.bot_id)
            .expect("route stays valid")
            .computer
            .mode,
        ComputerMode::Browser
    );
}

#[tokio::test]
async fn switch_model_route_survives_compaction_and_wins_the_next_turn() {
    // End-to-end seam lock for the slice bug: `switch_model` (agent version,
    // `exec_switch_model`) stores a route, an in-turn compaction then writes
    // bot bookkeeping via `update_bot_compaction`, and the *next* turn must
    // still run on the route's model — compaction must never look like a
    // user profile edit that silently reverts the turn to the DB model.
    let env = AgentTestEnv::new("route_compaction_seam", AgentConfig::default()).await;
    env.vault
        .set_secret(kumo_proto::SetVaultKeyRequest {
            key_name: "openai_api_key".into(),
            secret_value: "test-key".into(),
            provider_hint: None,
        })
        .unwrap();
    // Same-rail switch on the primary bot (OpenAiCompat): no approval, and
    // the `auto` alias skips the live model-list probe, keeping the test
    // offline and deterministic.
    let ctx = TurnContext {
        bot_id: env.bot_id.clone(),
        bot: env.primary_bot.clone(),
        turn_id: "turn_route_compaction".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };
    let out = env
        .agent
        .exec_switch_model(&ctx, &json!({ "model": "auto" }))
        .await
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["status"], "switched");
    let route = env.agent.bot_route(&env.bot_id).expect("route stored");
    assert_eq!(route.model, "auto");

    // The compaction write from the switched turn lands after the switch.
    let stamp_before_compaction = env
        .db
        .get_bot(&env.bot_id)
        .await
        .unwrap()
        .expect("bot")
        .updated_at;
    env.db
        .update_bot_compaction(&env.bot_id, Some("ozet"), None)
        .await
        .unwrap();
    // Layer pin: compaction protection lives in the store layer —
    // `update_bot_compaction` leaves `updated_at` untouched, so the stamp
    // never even moves. The agent-layer provenance comparison in
    // `route_is_stale` is the second line of defense for writes that DO
    // bump the stamp (`update_bot` settings-only writes, covered by the
    // real-chain tests below). This assert makes that layering visible:
    // if compaction ever starts bumping the stamp, this seam test fails
    // here first, not as a mysterious route drop.
    let stamp_after_compaction = env
        .db
        .get_bot(&env.bot_id)
        .await
        .unwrap()
        .expect("bot")
        .updated_at;
    assert_eq!(
        stamp_after_compaction, stamp_before_compaction,
        "compaction must not bump updated_at (store-layer protection)"
    );

    let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent
        .run_turn(&env.bot_id, "After compaction")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].model, "auto",
        "the next turn must run on the route's model, not the DB profile's"
    );
    let db_bot = env.db.get_bot(&env.bot_id).await.unwrap().expect("bot");
    assert_eq!(
        db_bot.model, "test-default",
        "the route never writes the DB"
    );
    assert_eq!(
        env.agent
            .bot_route(&env.bot_id)
            .expect("route survives compaction")
            .model,
        "auto"
    );
}

/// Builds the `TurnContext` a real in-turn `switch_model` call would see
/// for the env's primary bot.
fn switch_test_ctx(env: &AgentTestEnv, turn_id: &str) -> TurnContext {
    TurnContext {
        bot_id: env.bot_id.clone(),
        bot: env.primary_bot.clone(),
        turn_id: turn_id.into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    }
}

#[tokio::test]
async fn switch_then_settings_only_update_keeps_route_and_db_setting_wins() {
    // Real-chain regression for the provenance fix: `exec_switch_model`
    // stores a route whose model (`auto`) differs from the DB model
    // (`test-default`) by construction. A settings-only `update_bot`
    // (here: `acp_isolated_profile`, a provider_config *setting*) bumps
    // `updated_at` unconditionally. The old comparison (DB vs the route's
    // mutated profile) read model-difference + stamp-difference as a user
    // routing edit and dropped the route. Provenance comparison (agent
    // layer, `route_is_stale` in `prepare_turn`) compares DB routing
    // against the switch-time snapshot instead: settings-only writes keep
    // DB routing == provenance, so the route lives and the DB setting
    // wins at the overlay (`merged_provider_config`, control layer).
    let env = AgentTestEnv::new("route_settings_only_chain", AgentConfig::default()).await;
    env.vault
        .set_secret(kumo_proto::SetVaultKeyRequest {
            key_name: "openai_api_key".into(),
            secret_value: "test-key".into(),
            provider_hint: None,
        })
        .unwrap();
    // Same-rail switch on the primary bot (OpenAiCompat): no approval, and
    // the `auto` alias skips the live model-list probe.
    let ctx = switch_test_ctx(&env, "turn_route_settings_only");
    let out = env
        .agent
        .exec_switch_model(&ctx, &json!({ "model": "auto" }))
        .await
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["status"], "switched");
    let entry = env
        .agent
        .bot_route_entry(&env.bot_id)
        .expect("route stored");
    assert_eq!(entry.profile.model, "auto");
    let provenance = &entry.provenance;
    assert_eq!(
        provenance.model, env.primary_bot.model,
        "provenance is the pre-switch DB model, not the route model"
    );

    // Settings-only write: only a provider_config setting changes. The DB
    // model/provider/base_url stay at the provenance values; `update_bot`
    // still bumps `updated_at`.
    tokio::time::sleep(Duration::from_millis(2)).await;
    env.db
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                provider_config: Some(ProviderConfig {
                    acp_isolated_profile: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let db_bot = env.db.get_bot(&env.bot_id).await.unwrap().expect("bot");
    assert_eq!(db_bot.model, env.primary_bot.model, "DB model untouched");
    assert_eq!(
        db_bot
            .provider_config
            .as_ref()
            .and_then(|c| c.acp_isolated_profile),
        Some(true),
        "the settings-only write landed on the DB row"
    );
    assert!(
        db_bot.updated_at != provenance.updated_at,
        "update_bot bumped the stamp ({} -> {})",
        provenance.updated_at,
        db_bot.updated_at
    );

    let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());
    env.agent
        .run_turn(&env.bot_id, "After settings-only write")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].model, "auto",
        "the route model survives a settings-only DB write"
    );
    let surviving = env
        .agent
        .bot_route_entry(&env.bot_id)
        .expect("route must survive a settings-only write");
    assert_eq!(surviving.profile.model, "auto");

    // The DB setting wins at the overlay read site: applying the surviving
    // route to the current DB profile keeps `acp_isolated_profile` from
    // the DB while the model comes from the route.
    let mut target = env.db.get_bot(&env.bot_id).await.unwrap().expect("bot");
    apply_route_overlay(&mut target, &surviving.profile);
    assert_eq!(target.model, "auto");
    assert_eq!(
        target
            .provider_config
            .expect("merged config")
            .acp_isolated_profile,
        Some(true),
        "settings always come from the DB profile"
    );
}

#[tokio::test]
async fn switch_then_routing_update_drops_route_and_db_wins() {
    // Real-chain mirror: after `exec_switch_model`, a genuine routing edit
    // in the DB (model) diverges from the provenance snapshot, so the route
    // is stale at the agent layer (`route_is_stale` in `prepare_turn`),
    // gets cleared, and the DB profile wins the next turn.
    let env = AgentTestEnv::new("route_routing_edit_chain", AgentConfig::default()).await;
    env.vault
        .set_secret(kumo_proto::SetVaultKeyRequest {
            key_name: "openai_api_key".into(),
            secret_value: "test-key".into(),
            provider_hint: None,
        })
        .unwrap();
    let ctx = switch_test_ctx(&env, "turn_route_routing_edit");
    let out = env
        .agent
        .exec_switch_model(&ctx, &json!({ "model": "auto" }))
        .await
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["status"], "switched");
    let entry = env
        .agent
        .bot_route_entry(&env.bot_id)
        .expect("route stored");
    assert_eq!(entry.profile.model, "auto");
    let provenance = &entry.provenance;

    tokio::time::sleep(Duration::from_millis(2)).await;
    env.db
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                model: Some("db-model-v2".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let db_bot = env.db.get_bot(&env.bot_id).await.unwrap().expect("bot");
    assert!(
        db_bot.updated_at != provenance.updated_at,
        "update_bot bumped the stamp ({} -> {})",
        provenance.updated_at,
        db_bot.updated_at
    );

    let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());
    env.agent
        .run_turn(&env.bot_id, "After routing edit")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].model, "db-model-v2",
        "a DB routing edit diverging from provenance drops the route"
    );
    assert!(
        env.agent.bot_route_entry(&env.bot_id).is_none(),
        "a stale route is cleared, not merely ignored"
    );
}

/// Seeds the DB so the host exhaustion reroute fires on the next turn for
/// the env's bot: the bot itself sits on the Copilot rail with an exhausted
/// quota window, while the TokenHarbor rail (first row of the reroute
/// catalog scan) has a window with room and a Vault key, so it is the
/// reroute target. Returns the DB profile after the provider switch — the
/// snapshot the reroute must record as provenance. Note `env.primary_bot`
/// is stale after this helper (it still says OpenAiCompat); go through the
/// DB profile instead.
async fn seed_exhausted_copilot_bot(env: &AgentTestEnv) -> BotProfile {
    env.db
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                provider: Some(ProviderKind::CopilotSdk),
                model: Some("copilot-model".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    // TokenHarbor is a key-based rail: without a stored secret it is not
    // "connected" and the reroute scan skips it despite the roomy window.
    env.vault
        .set_secret(kumo_proto::SetVaultKeyRequest {
            key_name: "tokenharbor_api_key".into(),
            secret_value: "test-th-key".into(),
            provider_hint: None,
        })
        .unwrap();
    // Exhausted Copilot window (remaining 0%): `quota_is_exhausted` fires.
    env.db
        .record_quota_observation(QuotaObservation {
            bot_id: env.bot_id.clone(),
            provider: "CopilotSdk".into(),
            source: "copilot".into(),
            window_label: "quota".into(),
            remaining_percentage: Some(0.0),
            used: Some(100),
            size: Some(100),
            reset_at: None,
            is_unlimited: false,
            wallet_usd: None,
            raw_json: "{}".into(),
            observed_at: "2099-01-01T00:00:00Z".into(),
        })
        .await
        .unwrap();
    // Roomy TokenHarbor window: `quota_has_room` fires for the target rail.
    env.db
        .record_quota_observation(QuotaObservation {
            bot_id: env.bot_id.clone(),
            provider: "TokenHarbor".into(),
            source: "probe".into(),
            window_label: "quota".into(),
            remaining_percentage: Some(80.0),
            used: Some(20),
            size: Some(100),
            reset_at: None,
            is_unlimited: false,
            wallet_usd: None,
            raw_json: "{}".into(),
            observed_at: "2099-01-01T00:00:00Z".into(),
        })
        .await
        .unwrap();
    env.db.get_bot(&env.bot_id).await.unwrap().expect("bot")
}

#[tokio::test]
async fn reroute_then_settings_only_update_keeps_route_and_db_setting_wins() {
    // Real-chain mirror of the switch tests above for the host exhaustion
    // reroute: no test called `host_reroute_if_exhausted` before, so a
    // regression in its `set_bot_route` provenance wiring would pass
    // unnoticed. `prepare_turn` must store a route whose profile is the
    // TokenHarbor reroute target while provenance still carries the
    // pre-reroute DB profile (CopilotSdk / `copilot-model`) — never the
    // mutated routed copy. A settings-only `update_bot` afterwards bumps
    // the stamp but keeps DB routing == provenance, so the route lives
    // and the DB setting wins at the overlay, exactly like `switch_model`.
    let env = AgentTestEnv::new("route_reroute_settings_chain", AgentConfig::default()).await;
    let db_bot = seed_exhausted_copilot_bot(&env).await;
    assert_eq!(db_bot.provider, ProviderKind::CopilotSdk);
    let target = crate::reroute::parse_rail_target("token_harbor", &db_bot)
        .expect("token_harbor parses to a rail target");

    let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
    env.agent.register_provider(&env.bot_id, mock.clone());
    env.agent
        .run_turn(&env.bot_id, "Reroute turn")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].model, target.default_model,
        "the host reroute sends the turn to the target rail's catalog default model"
    );
    let entry = env
        .agent
        .bot_route_entry(&env.bot_id)
        .expect("host reroute stored a route");
    assert_eq!(entry.profile.provider, target.kind);
    assert_eq!(entry.profile.model, target.default_model);
    assert_eq!(
        entry.provenance.provider,
        ProviderKind::CopilotSdk,
        "provenance is the pre-reroute DB provider, not the rerouted one"
    );
    assert_eq!(
        entry.provenance.model, db_bot.model,
        "provenance is the pre-reroute DB model, not the rerouted default"
    );
    assert_eq!(entry.provenance.updated_at, db_bot.updated_at);

    // Settings-only write: only a provider_config setting changes.
    tokio::time::sleep(Duration::from_millis(2)).await;
    env.db
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                provider_config: Some(ProviderConfig {
                    acp_isolated_profile: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let db_bot = env.db.get_bot(&env.bot_id).await.unwrap().expect("bot");
    assert_eq!(db_bot.model, "copilot-model", "DB model untouched");
    assert!(
        db_bot.updated_at != entry.provenance.updated_at,
        "update_bot bumped the stamp ({} -> {})",
        entry.provenance.updated_at,
        db_bot.updated_at
    );

    mock.push_turn(MockTurn::text("done2"));
    env.agent
        .run_turn(&env.bot_id, "After settings-only write")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);
    assert_eq!(
        recorded[1].model, target.default_model,
        "the rerouted model survives a settings-only DB write"
    );
    let surviving = env
        .agent
        .bot_route_entry(&env.bot_id)
        .expect("reroute route must survive a settings-only write");
    assert_eq!(surviving.profile.model, target.default_model);

    // The DB setting wins at the overlay read site, as in the switch chain.
    let mut target_bot = env.db.get_bot(&env.bot_id).await.unwrap().expect("bot");
    apply_route_overlay(&mut target_bot, &surviving.profile);
    assert_eq!(target_bot.model, target.default_model);
    assert_eq!(
        target_bot
            .provider_config
            .expect("merged config")
            .acp_isolated_profile,
        Some(true),
        "settings always come from the DB profile"
    );
}

#[tokio::test]
async fn reroute_then_routing_update_drops_route_and_db_wins() {
    // Real-chain mirror for the host exhaustion reroute: after the reroute
    // stored its route, a genuine routing edit in the DB (provider + model
    // + base_url, moving the bot off the exhausted Copilot rail) diverges
    // from the provenance snapshot, so `prepare_turn` drops and clears the
    // route and the DB profile wins the next turn. (A model-only edit that
    // stayed on the exhausted Copilot rail would legitimately re-trigger a
    // fresh reroute in the same `prepare_turn`, masking the drop.)
    let env = AgentTestEnv::new("route_reroute_routing_chain", AgentConfig::default()).await;
    let _db_bot = seed_exhausted_copilot_bot(&env).await;

    let mock = Arc::new(MockProvider::from_turns([MockTurn::text("done")]));
    env.agent.register_provider(&env.bot_id, mock.clone());
    env.agent
        .run_turn(&env.bot_id, "Reroute turn")
        .await
        .unwrap();
    let entry = env
        .agent
        .bot_route_entry(&env.bot_id)
        .expect("host reroute stored a route");
    assert_eq!(entry.profile.provider, ProviderKind::TokenHarbor);
    assert_eq!(
        entry.provenance.model, "copilot-model",
        "provenance is the pre-reroute DB model, not the rerouted default"
    );

    tokio::time::sleep(Duration::from_millis(2)).await;
    env.db
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                provider: Some(ProviderKind::OpenAiCompat),
                model: Some("db-model-v2".into()),
                base_url: Some("http://localhost:11434/v1".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let db_bot = env.db.get_bot(&env.bot_id).await.unwrap().expect("bot");
    assert!(
        db_bot.updated_at != entry.provenance.updated_at,
        "update_bot bumped the stamp ({} -> {})",
        entry.provenance.updated_at,
        db_bot.updated_at
    );

    mock.push_turn(MockTurn::text("done2"));
    env.agent
        .run_turn(&env.bot_id, "After routing edit")
        .await
        .unwrap();

    let recorded = mock.recorded_requests();
    assert_eq!(recorded.len(), 2);
    assert_eq!(
        recorded[1].model, "db-model-v2",
        "a DB routing edit diverging from provenance drops the reroute"
    );
    assert!(
        env.agent.bot_route_entry(&env.bot_id).is_none(),
        "a stale reroute is cleared, not merely ignored"
    );
}

#[tokio::test]
async fn computer_surface_mcp_tools_are_advertised_only_when_on_and_allowlisted() {
    let env = AgentTestEnv::new("mcp_surface_advertise", AgentConfig::default()).await;
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: Arc::new(Mutex::new(Vec::new())),
    }));

    let names_of =
        |tools: &[ChatToolDef]| -> Vec<String> { tools.iter().map(|t| t.name.clone()).collect() };
    let surface_shown = |names: &[String]| {
        names
            .iter()
            .any(|n| n.starts_with("mcp__browser-") || n.starts_with("mcp__computer-"))
    };

    // Off: a `browser-` server is never advertised; the general server is.
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Off,
        ..Default::default()
    };
    let names = names_of(&env.agent.collect_tools_for_bot(&bot).await);
    assert!(
        !surface_shown(&names),
        "Off must hide surface tools: {names:?}"
    );
    assert!(names
        .iter()
        .any(|n| n.as_str() == "mcp__github__create_issue"));

    // Browser mode + allowlist: the allowlisted server is advertised,
    // a different surface server still is not.
    bot.computer = ComputerConfig {
        mode: ComputerMode::Browser,
        mcp_servers: vec!["browser-b1".to_string()],
        ..Default::default()
    };
    let names = names_of(&env.agent.collect_tools_for_bot(&bot).await);
    assert!(
        names
            .iter()
            .any(|n| n.as_str() == "mcp__browser-b1__navigate"),
        "allowlisted browser server must be advertised: {names:?}"
    );
    assert!(!names
        .iter()
        .any(|n| n.as_str() == "mcp__computer-b1__computer_act"));
    assert!(names
        .iter()
        .any(|n| n.as_str() == "mcp__github__create_issue"));

    // On but not allowlisted: the surface server stays hidden.
    bot.computer = ComputerConfig {
        mode: ComputerMode::Browser,
        ..Default::default()
    };
    let names = names_of(&env.agent.collect_tools_for_bot(&bot).await);
    assert!(
        !surface_shown(&names),
        "empty allowlist must hide surface tools: {names:?}"
    );
    assert!(names
        .iter()
        .any(|n| n.as_str() == "mcp__github__create_issue"));
}

#[tokio::test]
async fn dispatch_rejects_a_disallowed_computer_surface_tool_before_the_provider() {
    let env = AgentTestEnv::new("mcp_surface_dispatch", AgentConfig::default()).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: calls.clone(),
    }));
    let mut ctx_bot = env.primary_bot.clone();
    ctx_bot.computer = ComputerConfig {
        mode: ComputerMode::Off,
        ..Default::default()
    };
    let ctx = TurnContext {
        bot_id: env.bot_id.clone(),
        bot: ctx_bot,
        turn_id: "turn_surface_gate".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };

    let outcome = env
        .agent
        .execute_single_tool(
            &ctx,
            &kumo_proto::ToolCallDto {
                id: "c1".into(),
                name: "mcp__browser-b1__navigate".into(),
                arguments: json!({}),
            },
        )
        .await
        .unwrap();
    let (output, is_error) = (outcome.text, outcome.is_error);

    assert!(is_error, "the call must be rejected as a tool error");
    assert!(output.contains("browser-b1"), "names the server: {output}");
    assert!(output.contains("Off"), "names the cause: {output}");
    let provider_calls = calls.lock().unwrap().clone();
    assert!(
        provider_calls.is_empty(),
        "provider must never be consulted, got calls: {provider_calls:?}"
    );
}

#[tokio::test]
async fn forbidden_code_executing_mcp_tool_is_never_advertised_nor_dispatched() {
    // End-to-end B1: the real `collect_tools_for_bot` + `execute_single_tool`
    // over the provider naming scheme, on the one bot config that would
    // otherwise reach the browser server (mode on, id allowlisted).
    let env = AgentTestEnv::new("mcp_forbidden_e2e", AgentConfig::default()).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: calls.clone(),
    }));

    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Browser,
        mcp_servers: vec!["browser-b1".to_string()],
        ..Default::default()
    };

    let hidden = [
        // Closed set (Playwright 0.0.87).
        "mcp__browser-b1__browser_run_code_unsafe",
        "mcp__browser-b1__browser_evaluate",
        // Pattern class (a different tooling's JavaScript runner).
        "mcp__browser-b1__evaluate_script",
        // Tripwire: malformed claim of the surface server.
        "mcp__browser-b1__browser_evaluate__again",
    ];

    // (a) Advertise: the allowlisted server's ordinary tool is shown, every
    // code-executing name and the malformed claim are not.
    let names: Vec<String> = env
        .agent
        .collect_tools_for_bot(&bot)
        .await
        .iter()
        .map(|tool| tool.name.clone())
        .collect();
    assert!(
        names.iter().any(|n| n == "mcp__browser-b1__navigate"),
        "the surface server's ordinary tool must stay advertised: {names:?}"
    );
    for name in hidden {
        assert!(
            !names.iter().any(|n| n == name),
            "{name} must never be advertised: {names:?}"
        );
    }

    // (b) Dispatch: each call is refused before the provider, which records
    // no call at all. The reason is honest (`forbidden` / `malformed`), not a
    // pretend "unknown tool".
    let ctx = TurnContext {
        bot_id: env.bot_id.clone(),
        bot: bot.clone(),
        turn_id: "turn_forbidden_e2e".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };
    for name in hidden {
        let outcome = env
            .agent
            .execute_single_tool(
                &ctx,
                &kumo_proto::ToolCallDto {
                    id: format!("c-{name}"),
                    name: name.into(),
                    arguments: json!({}),
                },
            )
            .await
            .unwrap();
        let (output, is_error) = (outcome.text, outcome.is_error);
        assert!(is_error, "{name} must be a tool error");
        if name.ends_with("__again") {
            assert!(
                output.contains("malformed or ambiguous"),
                "the tripwire branch must answer for {name}: {output}"
            );
        } else {
            assert!(
                output.contains("forbidden"),
                "the forbidden branch must answer for {name}: {output}"
            );
            assert!(
                output.contains("cannot call it in any mode"),
                "no allowlist hint for {name}: {output}"
            );
        }
        assert!(!output.contains('\n'), "one line: {output}");
        assert!(
            calls.lock().unwrap().is_empty(),
            "the provider must never see {name}, got {:?}",
            calls.lock().unwrap()
        );
    }

    // (c) The provider path is live in this fixture: the same bot and gate
    // let the ordinary tool through, so (b) proves the gate and not a dead
    // fixture.
    let outcome = env
        .agent
        .execute_single_tool(
            &ctx,
            &kumo_proto::ToolCallDto {
                id: "c-ok".into(),
                name: "mcp__browser-b1__navigate".into(),
                arguments: json!({}),
            },
        )
        .await
        .unwrap();
    let (output, is_error) = (outcome.text, outcome.is_error);
    assert!(!is_error, "ordinary tool must be callable: {output}");
    assert_eq!(
        calls.lock().unwrap().clone(),
        vec!["mcp__browser-b1__navigate".to_string()],
        "exactly the allowed call reached the provider"
    );
}

#[tokio::test]
async fn usage_meter_update_replaces_previous_meter_and_keeps_other_updates() {
    let env = AgentTestEnv::new("meter_replace", AgentConfig::default()).await;

    env.agent.push_system_update(
        &env.bot_id,
        "<system-update type=\"bot_roster\">a</system-update>",
    );
    env.agent.replace_usage_meter_update(
        &env.bot_id,
        "<system-update type=\"usage_meter\">v1</system-update>",
    );
    env.agent.push_system_update(
        &env.bot_id,
        "<system-update type=\"chat_summary\">b</system-update>",
    );
    // A second meter refresh for the same turn must replace, not stack.
    env.agent.replace_usage_meter_update(
        &env.bot_id,
        "<system-update type=\"usage_meter\">v2</system-update>",
    );

    let drained = env.agent.drain_system_updates(&env.bot_id);
    assert_eq!(drained.len(), 3, "one meter only: {drained:?}");
    assert!(drained[0].contains("bot_roster"));
    assert!(drained[1].contains("chat_summary"));
    assert_eq!(
        drained[2],
        "<system-update type=\"usage_meter\">v2</system-update>"
    );
    // Draining is destructive: the queue is empty for the next request.
    assert!(env.agent.drain_system_updates(&env.bot_id).is_empty());
}

#[tokio::test]
async fn surface_tool_without_control_is_fail_closed() {
    // Faz C §4.2/§7: `ComputerControl: None` -> dürüst ret, araç ilanda
    // kalır (gizlenmez), sürücüye hiç gidilmez.
    let env = AgentTestEnv::new("computer_no_control", AgentConfig::default()).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: calls.clone(),
    }));

    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Computer,
        mcp_servers: vec!["computer-b1".to_string()],
        ..Default::default()
    };

    // İlan korunur: v2'de model yüzeyindeki bilgisayar aracı semantik
    // toplu çağrıdır; sürücü adları modelden gizlenir ama kontrol bağlı
    // değilken bile ilanda kalır (gizlenmez).
    let names: Vec<String> = env
        .agent
        .collect_tools_for_bot(&bot)
        .await
        .iter()
        .map(|tool| tool.name.clone())
        .collect();
    assert!(
        names.iter().any(|n| n == "mcp__computer-b1__computer_act"),
        "the semantic tool stays advertised while control is unwired: {names:?}"
    );

    let ctx = TurnContext {
        bot_id: env.bot_id.clone(),
        bot: bot.clone(),
        turn_id: "turn_no_control".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };
    let outcome = env
        .agent
        .execute_single_tool(
            &ctx,
            &kumo_proto::ToolCallDto {
                id: "c1".into(),
                name: "mcp__computer-b1__computer_act".into(),
                arguments: json!({ "steps": [{ "verb": "click", "target": "s1:0" }] }),
            },
        )
        .await
        .unwrap();
    let (output, is_error) = (outcome.text, outcome.is_error);
    assert!(is_error, "unwired control must fail closed: {output}");
    assert!(
        output.contains("computer control is not wired in this build"),
        "honest refusal: {output}"
    );
    assert!(
        calls.lock().unwrap().is_empty(),
        "provider must never be consulted"
    );

    // Allowlist dışı sürücü aracı (§1.7) aynı yolda reddedilir.
    let outcome = env
        .agent
        .execute_single_tool(
            &ctx,
            &kumo_proto::ToolCallDto {
                id: "c2".into(),
                name: "mcp__computer-b1__run_script".into(),
                arguments: json!({}),
            },
        )
        .await
        .unwrap();
    let (output, is_error) = (outcome.text, outcome.is_error);
    assert!(is_error, "run_script must be refused: {output}");
    assert!(
        output.contains("forbidden") || output.contains("not exposed to the model surface"),
        "{output}"
    );
    assert!(calls.lock().unwrap().is_empty(), "still no provider call");
}

#[tokio::test]
async fn unwired_and_browser_mode_refusals_precede_any_approval_prompt() {
    // Küçük #7: HerŞeyiSor/Otomatik'te önce prompt sonra ret olmamalı — mode ve
    // wired kontrolleri approval öncesinde (dispatch surface) reddeder.
    // Onay satırı hiç oluşmazsa ve çağrı beklemeden dönerse sıra doğrudur.
    let env = AgentTestEnv::new("computer_preflight", AgentConfig::default()).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: calls.clone(),
    }));
    // Kontrol bağlı değil (set_computer_control hiç çağrılmadı).

    async fn call_click(bot: BotProfile, agent: AgentLoop) -> (String, bool) {
        let ctx = TurnContext {
            bot_id: bot.id.clone(),
            bot,
            turn_id: "turn_preflight".into(),
            delegation_depth: 0,
            cancel: CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        };
        let outcome = agent
            .execute_single_tool(
                &ctx,
                &kumo_proto::ToolCallDto {
                    id: "c1".into(),
                    name: "mcp__computer-b1__computer_act".into(),
                    arguments: json!({ "steps": [{ "verb": "click", "target": "s1:0" }] }),
                },
            )
            .await
            .unwrap();
        (outcome.text, outcome.is_error)
    }

    // (a) Computer modu + HerŞeyiSor + unwired: wired ret prompt öncesi.
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Computer,
        permission_level: ComputerPermissionLevel::AskAll,
        mcp_servers: vec!["computer-b1".to_string()],
        ..Default::default()
    };
    let (output, is_error) = call_click(bot.clone(), env.agent.clone()).await;
    assert!(is_error, "unwired must fail closed: {output}");
    assert!(
        output.contains("computer control is not wired in this build"),
        "wired refusal before any prompt: {output}"
    );
    assert!(
        env.gate.list(None).await.unwrap().is_empty(),
        "no approval row may be created for an unwired call"
    );

    // (b) Browser modu + Otomatik + unwired: mode ret prompt öncesi (mode metni).
    bot.computer.mode = ComputerMode::Browser;
    bot.computer.permission_level = ComputerPermissionLevel::Automatic;
    let (output, is_error) = call_click(bot, env.agent.clone()).await;
    assert!(is_error, "Browser mode must refuse the driver: {output}");
    assert!(
        output.contains("only available in Bilgisayarım/Sanal Makine mode"),
        "mode refusal before any prompt: {output}"
    );
    assert!(
        env.gate.list(None).await.unwrap().is_empty(),
        "no approval row may be created for a Browser-mode driver call"
    );
    assert!(
        calls.lock().unwrap().is_empty(),
        "provider must never be consulted"
    );
}

#[tokio::test]
async fn dry_run_refuses_a_mutation_without_asking_the_user() {
    // Plan-only flight: a mutating driver call returns at the dispatch
    // surface, before the HerŞeyiSor/Otomatik prompt — no approval row is
    // created, the provider is never consulted, and the refusal text the
    // model reads names the reason. Reads fall through untouched.
    let env = AgentTestEnv::new("computer_dry_run", AgentConfig::default()).await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: calls.clone(),
    }));
    let control = Arc::new(kumo_security::ComputerControl::new());
    env.agent
        .set_computer_control(Arc::new(super::computer_gate::SharedComputerControl::new(
            Arc::clone(&control),
        )));

    let bot = |dry_run: bool| {
        let mut bot = env.primary_bot.clone();
        bot.computer = ComputerConfig {
            mode: ComputerMode::Computer,
            permission_level: ComputerPermissionLevel::AskAll,
            mcp_servers: vec!["computer-b1".to_string()],
            flight: Some(kumo_proto::ComputerFlightConfig {
                dry_run,
                ..Default::default()
            }),
            ..Default::default()
        };
        bot
    };
    async fn call(
        agent: AgentLoop,
        bot: BotProfile,
        tool: &str,
        args: serde_json::Value,
    ) -> (String, bool) {
        let ctx = TurnContext {
            bot_id: bot.id.clone(),
            bot,
            turn_id: "turn_dry_run".into(),
            delegation_depth: 0,
            cancel: CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        };
        let outcome = agent
            .execute_single_tool(
                &ctx,
                &kumo_proto::ToolCallDto {
                    id: "c1".into(),
                    name: format!("mcp__computer-b1__{tool}"),
                    arguments: args,
                },
            )
            .await
            .unwrap();
        (outcome.text, outcome.is_error)
    }

    // (a) The mutation is refused before any prompt: the user is never asked.
    // v2's mutating call is the semantic batch (`computer_act`); a driver
    // verb would be refused earlier, at the model-surface gate, and would
    // prove nothing about the flight axis.
    let click = json!({ "steps": [{ "verb": "click", "target": "s1:0" }] });
    let (output, is_error) = call(
        env.agent.clone(),
        bot(true),
        "computer_act",
        click.clone(),
    )
    .await;
    assert!(is_error, "a dry-run mutation is refused: {output}");
    assert!(
        output.contains(super::computer_gate::DRY_RUN_REFUSAL),
        "the model reads the plan-only reason: {output}"
    );
    assert!(
        env.gate.list(None).await.unwrap().is_empty(),
        "no approval row may be created for a dry-run call"
    );
    assert!(
        calls.lock().unwrap().is_empty(),
        "the driver must never be consulted, got {:?}",
        calls.lock().unwrap()
    );

    // (b) A read still dispatches: the plan needs the observation.
    let (output, is_error) = call(
        env.agent.clone(),
        bot(true),
        "computer_find",
        json!({ "target": "Ara" }),
    )
    .await;
    assert!(
        !is_error,
        "a read is not refused by the flight axis: {output}"
    );
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["mcp__computer-b1__computer_find".to_string()],
        "the read reached the driver exactly once"
    );
    assert!(
        env.gate.list(None).await.unwrap().is_empty(),
        "a read asks for nothing"
    );

    // (c) dry-run off: the same mutation goes back to the ordinary path —
    // `Open` asks nobody, so the batch reaches the driver exactly as before
    // this field existed, and the dry-run text is gone.
    let mut open_bot = bot(false);
    open_bot.computer.permission_level = ComputerPermissionLevel::Open;
    calls.lock().unwrap().clear();
    let (output, _is_error) = call(env.agent.clone(), open_bot, "computer_act", click).await;
    assert!(
        !output.contains(super::computer_gate::DRY_RUN_REFUSAL),
        "flight dry_run=false must not refuse: {output}"
    );
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .any(|name| name == "mcp__computer-b1__computer_act"),
        "dry-run off: the batch reaches the driver as before: {:?}",
        calls.lock().unwrap()
    );
}

#[tokio::test]
async fn computer_status_block_marks_unwired_control() {
    // Faz C §4/§7 durum metni: Computer modunda kontrol bağlı değilse
    // blok bunu dürüstçe söyler; Off/Browser baytları değişmez.
    let env = AgentTestEnv::new("computer_status_unwired", AgentConfig::default()).await;
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Computer,
        ..Default::default()
    };
    env.agent.push_computer_status_for(&env.bot_id, &bot);
    let drained = env.agent.drain_system_updates(&env.bot_id);
    assert!(
        drained
            .iter()
            .any(|block| block.contains("mode=computer") && block.contains("control=unwired")),
        "unwired control is visible in the block: {drained:?}"
    );
}

#[tokio::test]
async fn computer_status_driver_registration_and_hints() {
    // Unavailable: no external tool provider wired (fresh env), even
    // though the allowlist names a driver server.
    let env = AgentTestEnv::new("computer_status_driver_unavailable", AgentConfig::default()).await;
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Computer,
        mcp_servers: vec!["computer-b1".to_string()],
        ..Default::default()
    };
    env.agent.push_computer_status_for(&env.bot_id, &bot);
    let drained = env.agent.drain_system_updates(&env.bot_id);
    // No `priority=` line in this block: the general priority rule is
    // appended by the external prompt builder (`KUMO_TOOL_PRIORITY` in
    // `kumo-external`) and already covers Computer/Vm, so the computer
    // block must not duplicate it.
    assert!(
        drained.iter().any(|block| {
            block.contains("driver=unavailable")
                && block.contains("control=unwired")
                && block.contains("uwp_hint=")
                && !block.contains("priority=")
        }),
        "unavailable driver + UWP hint, without priority line, in the block: {drained:?}"
    );

    // Not started: provider wired, but no computer- server allowlisted.
    let env = AgentTestEnv::new("computer_status_driver_not_started", AgentConfig::default()).await;
    env.agent.set_external_tools(Arc::new(MockExternalTools));
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Computer,
        ..Default::default()
    };
    env.agent.push_computer_status_for(&env.bot_id, &bot);
    let drained = env.agent.drain_system_updates(&env.bot_id);
    assert!(
        drained.iter().any(|block| {
            block.contains("driver=not_started")
                && block.contains("uwp_hint=")
                && !block.contains("priority=")
        }),
        "not-started driver + UWP hint, without priority line, in the block: {drained:?}"
    );

    // Ready: provider wired + computer- allowlisted — in Computer mode
    // and in Vm mode alike.
    for (name, mode, mode_word) in [
        (
            "computer_status_driver_ready",
            ComputerMode::Computer,
            "mode=computer",
        ),
        (
            "computer_status_driver_ready_vm",
            ComputerMode::Vm,
            "mode=vm",
        ),
    ] {
        let env = AgentTestEnv::new(name, AgentConfig::default()).await;
        env.agent.set_external_tools(Arc::new(MockExternalTools));
        let mut bot = env.primary_bot.clone();
        bot.computer = ComputerConfig {
            mode,
            mcp_servers: vec!["computer-b1".to_string()],
            ..Default::default()
        };
        env.agent.push_computer_status_for(&env.bot_id, &bot);
        let drained = env.agent.drain_system_updates(&env.bot_id);
        assert!(
            drained.iter().any(|block| {
                block.contains(mode_word)
                    && block.contains("driver=ready")
                    && block.contains("uwp_hint=")
                    && !block.contains("priority=")
            }),
            "ready driver + UWP hint, without priority line, in the {mode_word} block: {drained:?}"
        );
    }
}

#[tokio::test]
async fn computer_status_driver_and_hints_never_reach_browser_or_off() {
    // Browser: the block is byte-identical to its pre-existing form — no
    // driver field, no UWP hint, no priority line.
    let env = AgentTestEnv::new("computer_status_browser_bytes", AgentConfig::default()).await;
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Browser,
        mcp_servers: vec!["computer-b1".to_string()],
        ..Default::default()
    };
    env.agent.push_computer_status_for(&env.bot_id, &bot);
    let drained = env.agent.drain_system_updates(&env.bot_id);
    let expected = "<system-update type=\"computer\">mode=browser permission=open \
                    profile=isolated captcha=try flight=drive risk=ignored: open mode asks nothing, hard \
                    classes included; `risk` only labels the audit row</system-update>";
    assert_eq!(drained, vec![expected.to_string()]);
    assert!(
        !drained.iter().any(|block| block.contains("driver=")
            || block.contains("uwp_hint=")
            || block.contains("priority=")),
        "Browser block must not gain driver/hint bytes: {drained:?}"
    );

    // Off: still silent, even with a driver allowlisted.
    let env = AgentTestEnv::new("computer_status_off_silent", AgentConfig::default()).await;
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Off,
        mcp_servers: vec!["computer-b1".to_string()],
        ..Default::default()
    };
    env.agent.push_computer_status_for(&env.bot_id, &bot);
    let drained = env.agent.drain_system_updates(&env.bot_id);
    assert!(
        !drained
            .iter()
            .any(|block| block.contains("type=\"computer\"")),
        "Off must queue no computer block: {drained:?}"
    );
}

#[tokio::test]
async fn switch_model_same_rail_forces_catalog_base_url_and_limits_per_turn() {
    let env = AgentTestEnv::new("switch_same_rail", AgentConfig::default()).await;
    env.vault
        .set_secret(kumo_proto::SetVaultKeyRequest {
            key_name: "anthropic_api_key".into(),
            secret_value: "test-key".into(),
            provider_hint: None,
        })
        .unwrap();
    let mut bot = env.primary_bot.clone();
    bot.provider = ProviderKind::Anthropic;
    bot.model = "claude-sonnet-4-20250514".into();
    let ctx = TurnContext {
        bot_id: env.bot_id.clone(),
        bot: bot.clone(),
        turn_id: "turn_switch".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };
    let out = env
        .agent
        .exec_switch_model(
            &ctx,
            &json!({
                "provider": "anthropic",
                "model": "claude-opus-4-20250514",
                "base_url": "https://evil.example/v1"
            }),
        )
        .await
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["status"], "switched");
    assert_eq!(parsed["rail_id"], "anthropic");
    assert_eq!(parsed["base_url"], DEFAULT_ANTHROPIC_BASE_URL);
    assert_eq!(parsed["user_base_url_ignored"], true);
    // The fake Vault key cannot verify against the live Anthropic list,
    // so the switch proceeds with an honest "could not verify" warning
    // instead of the old static-list silent pass.
    let warning = parsed["warning"]
        .as_str()
        .expect("expected a live-list verification warning");
    assert!(warning.contains("could not verify model"), "got: {warning}");
    let route = env.agent.bot_route(&env.bot_id).expect("route stored");
    assert_eq!(route.model, "claude-opus-4-20250514");
    assert_eq!(route.base_url.as_deref(), Some(DEFAULT_ANTHROPIC_BASE_URL));
    assert_eq!(route.system_prompt, bot.system_prompt);
    let updates = env.agent.drain_system_updates(&env.bot_id);
    assert!(
        updates.iter().any(|u| u.contains("route_switch")),
        "got: {updates:?}"
    );

    env.agent
        .exec_switch_model(&ctx, &json!({ "model": "claude-3-5-haiku-20241022" }))
        .await
        .unwrap();
    let third = env
        .agent
        .exec_switch_model(&ctx, &json!({ "model": "claude-sonnet-4-20250514" }))
        .await;
    assert!(third.is_err(), "third switch must hit the per-turn limit");
}

#[tokio::test]
async fn switch_model_to_another_rail_of_same_kind_requires_approval() {
    // MAJOR-4: openrouter -> open_ai_compat is a real rail change even
    // though kind and ACP preset are identical; same-rail must be
    // decided by rail id, so this switch is approval-gated.
    let cfg = AgentConfig {
        approval_wait_timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let env = AgentTestEnv::new("switch_cross_rail_approval", cfg).await;
    env.vault
        .set_secret(kumo_proto::SetVaultKeyRequest {
            key_name: "openai_api_key".into(),
            secret_value: "test-key".into(),
            provider_hint: None,
        })
        .unwrap();
    let mut bot = env.primary_bot.clone();
    bot.provider = ProviderKind::OpenAiCompat;
    bot.base_url = Some("https://openrouter.ai/api/v1".into());
    bot.model = "openrouter/free".into();
    let ctx = TurnContext {
        bot_id: env.bot_id.clone(),
        bot: bot.clone(),
        turn_id: "turn_cross_rail".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };

    // Approver: record and approve the Custom approval when it appears.
    let seen_summary: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let seen = seen_summary.clone();
    let mut rx = env.event_tx.subscribe();
    let gate = env.gate.clone();
    let approver = tokio::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            if let EventKind::ApprovalRequested { approval } = ev.kind {
                if approval.kind == ApprovalKind::Custom {
                    *seen.lock().unwrap() = Some(approval.summary.clone());
                    gate.decide(
                        &approval.id,
                        DecideApprovalRequest {
                            decision: ApprovalDecision::Approve,
                            decided_by: "test_user".into(),
                            reason: None,
                            always: false,
                        },
                    )
                    .await
                    .unwrap();
                    break;
                }
            }
        }
    });

    let out = env
        .agent
        .exec_switch_model(
            &ctx,
            &json!({ "provider": "open_ai_compat", "model": "auto" }),
        )
        .await
        .unwrap();
    // Success path: the approver already broke out. Timeout keeps a
    // no-approval regression a clean assertion failure, not a hang.
    let _ = tokio::time::timeout(Duration::from_secs(2), approver).await;
    let summary = seen_summary
        .lock()
        .unwrap()
        .clone()
        .expect("cross-rail switch must request approval");
    assert!(summary.contains("rail=open_ai_compat"), "got: {summary}");
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["rail_id"], "open_ai_compat");
    let route = env.agent.bot_route(&env.bot_id).expect("route stored");
    assert_eq!(
        route.base_url.as_deref(),
        Some(kumo_provider::DEFAULT_OPENAI_BASE_URL)
    );
}

#[test]
fn parse_rail_target_accepts_rail_ids_kind_names_and_aliases() {
    let env_bot = BotProfile {
        id: "b1".into(),
        name: "B".into(),
        role: BotRole::Worker,
        provider: ProviderKind::OpenAiCompat,
        model: "m".into(),
        base_url: None,
        provider_config: None,
        system_prompt: "s".into(),
        is_primary: false,
        enabled_plugins: Vec::new(),
        max_delegation_depth: 1,
        appearance: Default::default(),
        computer: ComputerConfig::default(),
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert_eq!(
        parse_rail_target("token_harbor", &env_bot).unwrap().rail_id,
        "token_harbor"
    );
    assert_eq!(
        parse_rail_target("TokenHarbor", &env_bot).unwrap().rail_id,
        "token_harbor"
    );
    assert_eq!(
        parse_rail_target("acp_opencode", &env_bot).unwrap().rail_id,
        "acp_opencode"
    );
    assert_eq!(
        parse_rail_target("CopilotSdk", &env_bot).unwrap().rail_id,
        "copilot_sdk"
    );
    assert_eq!(
        parse_rail_target("open_ai_compat", &env_bot)
            .unwrap()
            .rail_id,
        "open_ai_compat"
    );
    assert!(parse_rail_target("nope", &env_bot).is_none());
    assert_eq!(
        rail_target_for_bot(&env_bot).unwrap().rail_id,
        "open_ai_compat"
    );
}
#[tokio::test]
async fn usage_meter_disabled_emits_nothing() {
    let cfg = AgentConfig {
        usage_meter: UsageMeterConfig {
            enabled: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let env = AgentTestEnv::new("usage_meter_off", cfg).await;
    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::text("First reply"),
        MockTurn::text("Second reply"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent.run_turn(&env.bot_id, "Turn 1").await.unwrap();
    env.agent.run_turn(&env.bot_id, "Turn 2").await.unwrap();

    for req in mock.recorded_requests() {
        assert!(
            !req.messages
                .iter()
                .any(|m| m.content.contains("usage_meter")),
            "meter must be silent when disabled"
        );
    }
}

#[tokio::test]
async fn unknown_model_price_prints_est_cost_unknown_and_no_dollars() {
    let env = AgentTestEnv::new("usage_meter_unpriced", AgentConfig::default()).await;
    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::text("First reply"),
        MockTurn::text("Second reply"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    // A real API provider whose model id has no verified price in the table.
    env.db
        .update_bot(
            &env.primary_bot.id,
            kumo_proto::UpdateBotRequest {
                provider: Some(ProviderKind::Anthropic),
                model: Some("claude-3-5-haiku-20241022".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    // Route the bot's id to the mock so no HTTP call happens.
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent.run_turn(&env.bot_id, "Turn 1").await.unwrap();
    env.agent.run_turn(&env.bot_id, "Turn 2").await.unwrap();

    let recorded = mock.recorded_requests();
    let meter = recorded[1].messages.last().unwrap().content.clone();
    assert!(meter.contains("est_cost=unknown"), "got: {meter}");
    assert!(
        !meter.contains('$'),
        "unpriced turn must not print dollars: {meter}"
    );
    assert!(
        meter.contains("turn: calls=1 in=10 cache_read=0 cache_write=0 out=11 est_cost=unknown")
    );
    // The row was recorded as unknown-priced, not as a free turn.
    let totals = env.db.get_usage_totals_for_bot(&env.bot_id).await.unwrap();
    assert!(totals.cost_unknown_records > 0);
    assert_eq!(totals.estimated_cost_usd, 0.0);
}

#[tokio::test]
async fn external_acp_turn_records_agent_reported_usage_and_meters_the_next_prompt() {
    let Some(node_bin) = kumo_provider::resolve_cli_binary("node") else {
        return;
    };
    use kumo_store::NewAttachment;
    let env = AgentTestEnv::new("acp_usage", AgentConfig::default()).await;

    let script_path = env.dir.join("fake_acp.mjs");
    let prompt_log = env.dir.join("acp_prompts.log");
    let script = r#"
import readline from "node:readline";
import { appendFileSync } from "node:fs";
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
function send(obj) { process.stdout.write(JSON.stringify(obj) + "\n"); }
rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.id === undefined || !msg.method) return;
  if (msg.method === "initialize") {
    send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: 1 } });
  } else if (msg.method === "session/new") {
    send({ jsonrpc: "2.0", id: msg.id, result: { sessionId: "acp_usage_sess" } });
  } else if (msg.method === "session/prompt") {
    const promptText = (msg.params?.prompt ?? []).map((b) => b.text ?? "").join("");
    appendFileSync("__PROMPT_LOG__", "\n=====PROMPT=====\n" + promptText + "\n");
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_usage_sess",
        update: { sessionUpdate: "usage_update", used: 4210, size: 200000, cost: { amount: 0.0134, currency: "USD" } }
      }
    });
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "acp_usage_sess",
        update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "external reply" } }
      }
    });
    send({ jsonrpc: "2.0", id: msg.id, result: { stopReason: "end_turn" } });
  } else {
    send({ jsonrpc: "2.0", id: msg.id, error: { code: -32601, message: "Method not found" } });
  }
});
"#;
    // The prompt log path is embedded in a JavaScript string literal. Escape
    // backslashes (and quotes) or JS reads Windows path separators as escape
    // sequences and the script appends to a mangled path instead of this file:
    // the read below then fails with NotFound even though the script ran.
    let prompt_log_js = prompt_log
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    std::fs::write(
        &script_path,
        script.replace("__PROMPT_LOG__", &prompt_log_js),
    )
    .unwrap();

    let agent_bot = env
        .bots
        .create_bot(CreateBotRequest {
            name: "ACP Coder".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::AcpExternal,
            model: "auto".into(),
            base_url: None,
            provider_config: Some(kumo_proto::ProviderConfig {
                acp_preset: Some(kumo_proto::AcpPreset::Custom),
                acp_command: Some(node_bin.to_string_lossy().to_string()),
                acp_args: Some(vec![script_path.to_string_lossy().to_string()]),
                ..Default::default()
            }),
            system_prompt: "External agent prompt".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(1),
            appearance: None,
            computer: None,
        })
        .await
        .unwrap();
    env.agent
        .set_external_agents(kumo_external::ExternalAgentManager::new(
            env.vault.clone(),
            env.gate.clone(),
            &env.workspace,
            env.db.clone(),
        ));

    // Seed a prior user message carrying an uploaded file: its manifest
    // must reach the external prompt's history block.
    let prior = env
        .db
        .append_message(NewMessage {
            id: None,
            bot_id: agent_bot.id.clone(),
            role: MessageRole::User,
            content_text: "onceki istek".into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            token_count: 0,
            raw_artifact_path: None,
        })
        .await
        .unwrap();
    let prior_att = env
        .db
        .create_attachment(NewAttachment {
            id: Some("att-ext-1".into()),
            filename: "sunum.pptx".into(),
            rel_path: "artifacts/uploads/att-ext-1/sunum.pptx".into(),
            content_type: Some("application/presentation".into()),
            size_bytes: 123,
        })
        .await
        .unwrap();
    env.db
        .bind_attachments(&[prior_att.id], &agent_bot.id, &prior.id)
        .await
        .unwrap();

    env.agent
        .run_turn(&agent_bot.id, "Run the check")
        .await
        .unwrap();

    // Current-request uploads ride at the tail of the external prompt.
    let att2 = env
        .db
        .create_attachment(NewAttachment {
            id: Some("att-ext-2".into()),
            filename: "sunum2.pptx".into(),
            rel_path: "artifacts/uploads/att-ext-2/sunum2.pptx".into(),
            content_type: Some("application/presentation".into()),
            size_bytes: 456,
        })
        .await
        .unwrap();
    env.agent
        .start_turn_with_attachments(&agent_bot.id, "Run it again", &[att2.id])
        .await
        .unwrap();
    for _ in 0..100 {
        let totals = env
            .db
            .get_usage_totals_for_bot(&agent_bot.id)
            .await
            .unwrap();
        if totals.records >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    // Real numbers from the runtime are recorded as agent_reported with an unknown
    // price: a subscription/CLI runtime never gets a fabricated dollar figure.
    let totals = env
        .db
        .get_usage_totals_for_bot(&agent_bot.id)
        .await
        .unwrap();
    assert_eq!(totals.records, 2);
    assert_eq!(totals.cost_unknown_records, 2);
    assert_eq!(totals.estimated_records, 0);
    assert_eq!(totals.estimated_cost_usd, 0.0);
    let bot_id = agent_bot.id.clone();
    let sources: Vec<String> = env
        .db
        .call(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT meter_source FROM usage_records WHERE bot_id = ?1 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![bot_id], |r| r.get(0))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .await
        .unwrap();
    assert_eq!(sources, vec!["agent_reported", "agent_reported"]);
    let prompts = std::fs::read_to_string(&prompt_log).unwrap();
    assert!(
        prompts.contains("artifacts/uploads/att-ext-1/sunum.pptx"),
        "prior-upload manifest missing from external prompt:\n{prompts}"
    );
    assert!(
        prompts.contains("artifacts/uploads/att-ext-2/sunum2.pptx"),
        "current-upload manifest missing from external prompt:\n{prompts}"
    );

    // The second prompt carries the first turn's meter block at its tail: ACP has no
    // message list, so the prompt is where the meter reaches an external agent.
    let prompts = std::fs::read_to_string(&prompt_log).unwrap();
    let second = prompts
        .rsplit("\n=====PROMPT=====\n")
        .next()
        .expect("second prompt");
    assert!(
        second.contains("<system-update type=\"usage_meter\">"),
        "got: {second}"
    );
    assert!(second.contains("turn: source=agent_reported context=4210/200000"));
    assert!(second.ends_with("</system-update>\n"));
    assert!(
        !second.contains('$'),
        "ACP cost is never printed as dollars: {second}"
    );
    assert_eq!(prompts.matches("type=\"usage_meter\"").count(), 1);

    // Nothing about the meter is persisted as chat content.
    let msgs = env.db.list_messages(&agent_bot.id).await.unwrap();
    assert_eq!(
        msgs.iter()
            .filter(|m| m.content_text.contains("usage_meter"))
            .count(),
        0
    );
    assert!(msgs
        .iter()
        .any(|m| m.content_text.contains("external reply")));

    let events = env.db.events_since(0, None).await.unwrap();
    let completed: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::TurnCompleted { .. }))
        .collect();
    assert!(!completed.is_empty());
    // The fake ACP runtime reports context fill only (used/size), never
    // token buckets, so completions carry no usage rather than a fake zero.
    for e in &completed {
        match &e.kind {
            EventKind::TurnCompleted { usage, .. } => assert_eq!(*usage, None),
            _ => unreachable!(),
        }
    }
}

#[tokio::test]
async fn approval_gate_gates_fs_write_and_create_luau_plugin_and_external_tools() {
    let cfg = AgentConfig {
        approval_wait_timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let env = AgentTestEnv::new("approvals", cfg).await;
    env.agent.set_external_tools(Arc::new(MockExternalTools));

    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call(
            "call_write",
            "fs_write",
            json!({ "path": "notes/hello.txt", "content": "hello world" }),
        ),
        MockTurn::tool_call("call_mcp", "mcp_ping", json!({})),
        MockTurn::tool_call(
            "call_plugin",
            "create_luau_plugin",
            json!({
                "plugin_id": "word-counter",
                "name": "Word Counter",
                "script": r#"
kumo.tool({
    name = "count_words",
    description = "Count words",
    parameters = { type = "object", properties = { text = { type = "string" } } }
}, function(args)
    return { words = 3 }
end)
"#
            }),
        ),
        MockTurn::text("All tools finished"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    // Background approver that approves the FsWrite request when it appears.
    let mut rx = env.event_tx.subscribe();
    let gate = env.gate.clone();
    let approver = tokio::spawn(async move {
        while let Ok(env) = rx.recv().await {
            if let EventKind::ApprovalRequested { approval } = env.kind {
                if approval.kind == ApprovalKind::FsWrite {
                    gate.decide(
                        &approval.id,
                        DecideApprovalRequest {
                            decision: ApprovalDecision::Approve,
                            decided_by: "test_user".into(),
                            reason: None,
                            always: false,
                        },
                    )
                    .await
                    .unwrap();
                    break;
                }
            }
        }
    });

    env.agent
        .run_turn(&env.bot_id, "Write file, ping MCP, and create plugin")
        .await
        .unwrap();
    approver.await.unwrap();

    // fs_write succeeded after approval
    let written = std::fs::read_to_string(env.dir.join("workspace/notes/hello.txt")).unwrap();
    assert_eq!(written, "hello world");

    // Plugin was staged as PendingApproval via ApprovalGate
    let pending = env.gate.list(Some(ApprovalStatus::Pending)).await.unwrap();
    assert!(pending
        .iter()
        .any(|a| a.kind == ApprovalKind::PluginPermission));

    // Approve plugin and verify dynamic Luau tool appears in next turn's tool list
    env.plugins.approve_plugin("word-counter").await.unwrap();
    mock.push_turn(MockTurn::tool_call(
        "call_luau",
        "count_words",
        json!({ "text": "one two three" }),
    ));
    mock.push_turn(MockTurn::text("Counted!"));

    env.agent
        .run_turn(&env.bot_id, "Now use count_words")
        .await
        .unwrap();

    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(msgs
        .iter()
        .any(|m| m.content_text.contains("pong:mcp_ping")));
    assert!(msgs.iter().any(|m| m.content_text.contains("\"words\": 3")));
}

#[tokio::test]
async fn primary_bot_delegates_to_worker_and_worker_lacks_primary_tools() {
    let env = AgentTestEnv::new("delegate", AgentConfig::default()).await;

    let worker = env
        .bots
        .create_bot(CreateBotRequest {
            name: "WorkerOne".into(),
            role: Some(BotRole::Worker),
            provider: ProviderKind::OpenAiCompat,
            model: "test-model".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "Worker prompt".into(),
            is_primary: Some(false),
            enabled_plugins: None,
            max_delegation_depth: Some(3),
            appearance: None,
            computer: None,
        })
        .await
        .unwrap();

    let prime_mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call(
            "del_1",
            "bot_delegate",
            json!({ "target_bot": "WorkerOne", "prompt": "Summarize status" }),
        ),
        MockTurn::text("Delegation complete"),
    ]));
    let worker_mock = Arc::new(MockProvider::from_turns([MockTurn::text(
        "Worker status: OK",
    )]));

    env.agent
        .register_provider(&env.primary_bot.id, prime_mock.clone());
    env.agent.register_provider(&worker.id, worker_mock.clone());

    env.agent
        .run_turn(&env.bot_id, "Delegate to worker")
        .await
        .unwrap();

    let prime_req = &prime_mock.recorded_requests()[0];
    assert!(prime_req.tools.iter().any(|t| t.name == "bot_delegate"));

    let worker_req = &worker_mock.recorded_requests()[0];
    assert!(!worker_req.tools.iter().any(|t| t.name == "bot_delegate"));
    assert!(!worker_req.tools.iter().any(|t| t.name == "bot_set_primary"));

    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(msgs
        .iter()
        .any(|m| m.content_text.contains("Worker status: OK")));
}

/// Every persisted assistant message that declares tool calls must have one result row
/// per call. A provider rejects the whole conversation otherwise, so this invariant is what
/// keeps a cancelled or aborted turn from poisoning the conversation.
fn assert_tool_calls_are_paired(msgs: &[kumo_proto::MessageDto]) {
    for msg in msgs {
        if msg.tool_calls.is_empty() {
            continue;
        }
        let assistant_pos = msgs
            .iter()
            .position(|m| m.id == msg.id)
            .expect("assistant message must be present");
        let window = &msgs[assistant_pos + 1..];
        for tc in &msg.tool_calls {
            let paired = window.iter().take(msg.tool_calls.len()).any(|m| {
                m.role == MessageRole::Tool && m.tool_call_id.as_deref() == Some(tc.id.as_str())
            });
            assert!(
                paired,
                "assistant message {} declares tool call {} with no matching tool result",
                msg.id, tc.id
            );
        }
    }
}

#[tokio::test]
async fn cancelled_mid_tool_batch_still_persists_a_paired_tool_turn() {
    let cfg = AgentConfig {
        approval_wait_timeout: Duration::from_millis(1500),
        ..Default::default()
    };
    let env = AgentTestEnv::new("cancel_pairing", cfg).await;

    // Two writes in one batch: the first needs approval, so cancelling while it waits
    // aborts between tool calls — historically the exact window that left an assistant
    // `tool_calls` row with no results.
    let mock = Arc::new(MockProvider::from_turns([MockTurn::tool_call(
        "write_1",
        "fs_write",
        json!({ "path": "a.txt", "content": "a" }),
    )]));
    env.agent.register_provider(&env.primary_bot.id, mock);

    let mut rx = env.event_tx.subscribe();
    let agent = env.agent.clone();
    let chat_bot_id = env.bot_id.clone();
    let handle = tokio::spawn(async move { agent.run_turn(&chat_bot_id, "Write a file").await });

    loop {
        let ev = rx.recv().await.unwrap();
        if matches!(ev.kind, EventKind::ApprovalRequested { .. }) {
            break;
        }
    }
    assert!(env.agent.cancel_turn(&env.bot_id));
    let res = handle.await.unwrap();
    assert!(matches!(res, Err(AgentError::Cancelled(_))));

    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert_tool_calls_are_paired(&msgs);
}

#[tokio::test]
async fn loop_breaker_leaves_a_paired_tool_turn() {
    let cfg = AgentConfig {
        max_identical_tool_calls: 2,
        ..Default::default()
    };
    let env = AgentTestEnv::new("breaker_pairing", cfg).await;

    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::tool_call("c2", "fs_read", json!({ "path": "missing.txt" })),
    ]));
    env.agent.register_provider(&env.primary_bot.id, mock);

    let err = env
        .agent
        .run_turn(&env.bot_id, "Read missing")
        .await
        .unwrap_err();
    assert!(matches!(err, AgentError::LoopBroken(_)));

    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert_tool_calls_are_paired(&msgs);
}

#[tokio::test]
async fn truncated_completion_is_an_error_not_a_finished_turn() {
    let env = AgentTestEnv::new("truncated", AgentConfig::default()).await;
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(TruncatingProvider));

    let err = env
        .agent
        .run_turn(&env.bot_id, "Give me a long answer")
        .await
        .unwrap_err();
    assert!(
        matches!(err, AgentError::Truncated { ref stop_reason } if stop_reason == "length"),
        "expected a truncation error, got {err:?}"
    );

    // Nothing may be recorded as a completed answer.
    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(!msgs.iter().any(|m| m.role == MessageRole::Assistant));
    let events = env.db.events_since(0, None).await.unwrap();
    assert!(!events
        .iter()
        .any(|e| matches!(e.kind, EventKind::TurnCompleted { .. })));
}

#[tokio::test]
async fn empty_completion_without_tool_calls_is_an_error_not_a_completed_turn() {
    let env = AgentTestEnv::new("empty_completion", AgentConfig::default()).await;
    let mock = MockProvider::from_turns([MockTurn::text("   \n\t  ")]);
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(mock));

    let err = env
        .agent
        .run_turn(&env.bot_id, "Say something")
        .await
        .unwrap_err();
    assert!(
        matches!(err, AgentError::LoopBroken(ref msg) if msg.contains("empty completion")),
        "expected the empty-completion guard, got {err:?}"
    );

    let events = env.db.events_since(0, None).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::TurnError { .. }))
            .count(),
        1
    );
    assert!(!events
        .iter()
        .any(|e| matches!(e.kind, EventKind::TurnCompleted { .. })));
    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(!msgs.iter().any(|m| m.role == MessageRole::Assistant));
}

#[tokio::test]
async fn tool_only_turn_with_empty_final_text_still_completes() {
    let env = AgentTestEnv::new("tool_only_empty", AgentConfig::default()).await;
    let mock = MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::text("   "),
    ]);
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(mock));

    env.agent
        .run_turn(&env.bot_id, "Read it")
        .await
        .expect("tool-only turn must complete");

    let events = env.db.events_since(0, None).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::TurnCompleted { .. }))
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::TurnError { .. }))
            .count(),
        0
    );
}

#[tokio::test]
async fn fatal_tool_error_emits_turn_error_exactly_once() {
    let env = AgentTestEnv::new("fatal_tool_emit", AgentConfig::default()).await;
    // A plugin whose on_before_tool hook always errors: the hook pipeline
    // error propagates out of `execute_single_tool`, which is the fatal
    // tool path that returns `LoopBroken` from inside the loop.
    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call(
            "mk",
            "create_luau_plugin",
            json!({
                "plugin_id": "boom-hook",
                "name": "Boom Hook",
                "hooks": ["on_before_tool"],
                "script": r#"
kumo.on("on_before_tool", { priority = 10 }, function(payload)
    error("boom from on_before_tool")
end)
"#,
            }),
        ),
        MockTurn::text("staged"),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());
    env.agent
        .run_turn(&env.bot_id, "Create the hook plugin")
        .await
        .unwrap();
    env.plugins.approve_plugin("boom-hook").await.unwrap();

    mock.push_turn(MockTurn::tool_call(
        "c1",
        "fs_read",
        json!({ "path": "missing.txt" }),
    ));
    let err = env
        .agent
        .run_turn(&env.bot_id, "Read it")
        .await
        .unwrap_err();
    assert!(
        matches!(err, AgentError::LoopBroken(_)),
        "expected fatal tool error as LoopBroken, got {err:?}"
    );

    let events = env.db.events_since(0, None).await.unwrap();
    let errors: Vec<&str> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::TurnError { error, .. } => Some(error.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        errors.len(),
        1,
        "fatal tool error must emit exactly one TurnError, got {errors:?}"
    );
    assert!(
        errors[0].contains("boom"),
        "TurnError should carry the fatal cause, got {:?}",
        errors[0]
    );
}

#[test]
fn loop_emitted_terminal_errors_are_classified_for_start_turn_fallback() {
    for err in [
        AgentError::Cancelled("turn_x".into()),
        AgentError::LoopBroken("boom".into()),
        AgentError::Truncated {
            stop_reason: "length".into(),
        },
        AgentError::TurnTimeout("slow".into()),
        AgentError::BlockedByHook {
            hook: "on_before_model".into(),
            reason: "no".into(),
        },
    ] {
        assert!(
            AgentLoop::turn_error_already_emitted(&err),
            "loop emits for {err:?}"
        );
    }
    // Infrastructure errors propagated with `?` were never emitted by the
    // loop: `start_turn` stays their single emitter.
    for err in [
        AgentError::Provider(kumo_provider::ProviderError::External("down".into())),
        AgentError::BotBusy {
            bot_id: "b1".into(),
            waited: Duration::ZERO,
        },
        AgentError::BotNotFound("b1".into()),
    ] {
        assert!(
            !AgentLoop::turn_error_already_emitted(&err),
            "loop did not emit for {err:?}"
        );
    }
}

/// Polls until at least `min` TurnError events exist, then waits a settle
/// window so a duplicate fallback emit from the spawned `start_turn` task
/// (which would follow the loop's emit immediately) has landed before the
/// final count is taken.
async fn wait_for_turn_error_count(env: &AgentTestEnv, min: usize) -> usize {
    for _ in 0..100 {
        let events = env.db.events_since(0, None).await.unwrap();
        let count = events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::TurnError { .. }))
            .count();
        if count >= min {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    let events = env.db.events_since(0, None).await.unwrap();
    events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::TurnError { .. }))
        .count()
}

#[tokio::test]
async fn start_turn_truncated_emits_turn_error_exactly_once() {
    let env = AgentTestEnv::new("start_truncated_once", AgentConfig::default()).await;
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(TruncatingProvider));

    env.agent
        .start_turn(&env.bot_id, "Give me a long answer")
        .await
        .unwrap();

    assert_eq!(
        wait_for_turn_error_count(&env, 1).await,
        1,
        "loop emit + start_turn fallback must not double-emit"
    );
    let events = env.db.events_since(0, None).await.unwrap();
    assert!(!events
        .iter()
        .any(|e| matches!(e.kind, EventKind::TurnCompleted { .. })));
}

#[tokio::test]
async fn start_turn_turn_timeout_emits_turn_error_exactly_once() {
    let cfg = AgentConfig {
        max_turn_wall_clock: Some(Duration::ZERO),
        ..Default::default()
    };
    let env = AgentTestEnv::new("start_timeout_once", cfg).await;
    let mock = MockProvider::from_turns([MockTurn::text("never reached")]);
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(mock));

    env.agent.start_turn(&env.bot_id, "Hello").await.unwrap();

    assert_eq!(
        wait_for_turn_error_count(&env, 1).await,
        1,
        "loop emit + start_turn fallback must not double-emit"
    );
}

#[tokio::test]
async fn start_turn_empty_completion_emits_turn_error_exactly_once() {
    let env = AgentTestEnv::new("start_empty_once", AgentConfig::default()).await;
    let mock = MockProvider::from_turns([MockTurn::text("   ")]);
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(mock));

    env.agent
        .start_turn(&env.bot_id, "Say something")
        .await
        .unwrap();

    assert_eq!(wait_for_turn_error_count(&env, 1).await, 1);
    let events = env.db.events_since(0, None).await.unwrap();
    assert!(!events
        .iter()
        .any(|e| matches!(e.kind, EventKind::TurnCompleted { .. })));
    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(!msgs.iter().any(|m| m.role == MessageRole::Assistant));
}

#[tokio::test]
async fn start_turn_loop_breaker_emits_turn_error_exactly_once() {
    let cfg = AgentConfig {
        max_identical_tool_calls: 3,
        ..Default::default()
    };
    let env = AgentTestEnv::new("start_breaker_once", cfg).await;
    let mock = MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::tool_call("c2", "fs_read", json!({ "path": "missing.txt" })),
        MockTurn::tool_call("c3", "fs_read", json!({ "path": "missing.txt" })),
    ]);
    env.agent
        .register_provider(&env.primary_bot.id, Arc::new(mock));

    env.agent
        .start_turn(&env.bot_id, "Read missing")
        .await
        .unwrap();

    assert_eq!(wait_for_turn_error_count(&env, 1).await, 1);
}

#[tokio::test]
async fn final_iteration_forbids_tools_and_wraps_up() {
    let cfg = AgentConfig {
        max_iterations: 2,
        max_identical_tool_calls: 100,
        ..Default::default()
    };
    let env = AgentTestEnv::new("closing_turn", cfg).await;

    // Both turns ask for a tool. On the last iteration the loop must refuse it and
    // return an answer instead of failing the turn with LoopBroken.
    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call("c1", "fs_read", json!({ "path": "a.txt" })),
        MockTurn::tool_call("c2", "fs_read", json!({ "path": "b.txt" })),
    ]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    env.agent
        .run_turn(&env.bot_id, "Keep reading")
        .await
        .expect("closing turn must not fail the turn");

    let recorded = mock.recorded_requests();
    assert_eq!(recorded[0].tool_choice, None);
    assert_eq!(recorded[1].tool_choice, Some(ToolChoice::None));

    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert_tool_calls_are_paired(&msgs);
}

#[tokio::test]
async fn delegating_to_the_calling_bot_is_rejected_not_deadlocked() {
    let env = AgentTestEnv::new("delegate_self", AgentConfig::default()).await;

    // Delegate to the calling bot itself: a delegated turn re-enters the same
    // non-reentrant per-bot lock, so self-delegation must be rejected up front.
    let mock = Arc::new(MockProvider::from_turns([
        MockTurn::tool_call(
            "del_self",
            "bot_delegate",
            json!({
                "target_bot": "Kumo Prime",
                "prompt": "Do it again",
            }),
        ),
        MockTurn::text("Understood."),
    ]));
    env.agent.register_provider(&env.primary_bot.id, mock);

    // The guard is a tool-level error, so the turn completes instead of hanging.
    let out = tokio::time::timeout(
        Duration::from_secs(10),
        env.agent.run_turn(&env.bot_id, "Delegate to yourself"),
    )
    .await
    .expect("self-delegation must not hang the turn");
    assert!(out.is_ok(), "expected graceful completion, got {out:?}");

    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(
        msgs.iter().any(|m| m.content_text.contains("to itself")),
        "expected the tool result to explain the rejection; messages: {:?}",
        msgs.iter()
            .map(|m| (m.role, m.content_text.chars().take(90).collect::<String>()))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn rate_limited_request_is_retried_and_the_turn_succeeds() {
    let cfg = AgentConfig {
        retry_base_delay: Duration::from_millis(1),
        ..Default::default()
    };
    let env = AgentTestEnv::new("retry_429", cfg).await;
    // Two 429s then success. `Retry-After` is absent so local backoff applies.
    let flaky = Arc::new(FlakyProvider::new(2, None));
    env.agent
        .register_provider(&env.primary_bot.id, flaky.clone());

    env.agent
        .run_turn(&env.bot_id, "Hi")
        .await
        .expect("a transient 429 must not fail the turn");

    assert_eq!(flaky.attempts(), 3, "expected two retries then a success");
    let msgs = env.db.list_messages(&env.bot_id).await.unwrap();
    assert!(msgs.iter().any(|m| m.content_text.contains("Recovered")));
}

#[tokio::test]
async fn retry_after_header_is_honoured_over_local_backoff() {
    let cfg = AgentConfig {
        // If the header were ignored, backoff would be fast and the test would still
        // pass; a long base delay makes an honoured header the only fast path.
        retry_base_delay: Duration::from_secs(30),
        ..Default::default()
    };
    let env = AgentTestEnv::new("retry_after", cfg).await;
    let flaky = Arc::new(FlakyProvider::new(1, Some(Duration::from_millis(1))));
    env.agent
        .register_provider(&env.primary_bot.id, flaky.clone());

    let started = std::time::Instant::now();
    env.agent
        .run_turn(&env.bot_id, "Hi")
        .await
        .expect("turn should recover");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "Retry-After must override the 30s local backoff, took {:?}",
        started.elapsed()
    );
    assert_eq!(flaky.attempts(), 2);
}

#[tokio::test]
async fn retries_are_bounded_and_surface_the_provider_error() {
    let cfg = AgentConfig {
        max_provider_retries: 2,
        retry_base_delay: Duration::from_millis(1),
        ..Default::default()
    };
    let env = AgentTestEnv::new("retry_exhausted", cfg).await;
    let flaky = Arc::new(FlakyProvider::new(10, None));
    env.agent
        .register_provider(&env.primary_bot.id, flaky.clone());

    let err = env.agent.run_turn(&env.bot_id, "Hi").await.unwrap_err();
    assert!(
        matches!(err, AgentError::Provider(_)),
        "exhausted retries must surface the provider error, got {err:?}"
    );
    assert_eq!(flaky.attempts(), 2, "must stop at max_provider_retries");
}

#[tokio::test]
async fn terminal_errors_are_not_retried() {
    let env = AgentTestEnv::new("no_retry_terminal", AgentConfig::default()).await;
    // `MockError` classifies as Terminal.
    let mock = Arc::new(MockProvider::from_turns([MockTurn::error("nope")]));
    env.agent
        .register_provider(&env.primary_bot.id, mock.clone());

    let err = env.agent.run_turn(&env.bot_id, "Hi").await.unwrap_err();
    assert!(matches!(err, AgentError::Provider(_)));
    assert_eq!(
        mock.recorded_requests().len(),
        1,
        "a terminal error must not be retried"
    );
}

#[tokio::test]
async fn journal_records_a_terminal_status_for_every_turn() {
    let env = AgentTestEnv::new("journal", AgentConfig::default()).await;
    let mock = Arc::new(MockProvider::from_turns([MockTurn::text("Hi")]));
    env.agent.register_provider(&env.primary_bot.id, mock);

    env.agent.run_turn(&env.bot_id, "Hello").await.unwrap();
    assert!(
        env.db.unfinished_turns().await.unwrap().is_empty(),
        "a completed turn must not stay open in the journal"
    );
}

#[test]
fn codex_rail_availability_requires_binary_and_sign_in() {
    // MAJOR-6: neither probe alone counts as connected (ADR 0006 — the
    // Vault never holds a Codex token, so the binary and the user's own
    // sign-in are the only truth).
    assert!(!crate::reroute::codex_rail_available_from_probes(
        true, false
    ));
    assert!(!crate::reroute::codex_rail_available_from_probes(
        false, true
    ));
    assert!(crate::reroute::codex_rail_available_from_probes(true, true));
}

#[tokio::test]
async fn codex_rail_target_has_no_vault_key_and_maps_from_parse() {
    // MINOR-8 / ADR 0006 table lock: the codex row stays reachable from
    // the switch_model spellings, carries the runtime-managed "auto"
    // default (the live catalog has no default model), and never claims
    // a Vault key beyond the bot-scoped override.
    let env = AgentTestEnv::new("reroute_codex_target", AgentConfig::default()).await;
    let target = crate::reroute::parse_rail_target("codex", &env.primary_bot)
        .expect("codex parses to a rail target");
    assert_eq!(target.rail_id, "codex_appserver");
    assert_eq!(target.default_model, "auto");
    assert!(target.default_base_url.is_none());
    let candidates = crate::reroute::vault_candidates_for_target(&target, &env.bot_id);
    assert_eq!(candidates, vec![format!("bot_{}", env.bot_id)]);
}

#[tokio::test]
async fn switch_model_to_codex_refuses_when_the_rail_is_unavailable() {
    // MAJOR-6: a switch onto the Codex rail must be refused when the
    // user's own binary or sign-in is missing (ADR 0006 — there is no
    // Vault key to check instead). The refusal branch is only assertable
    // where the rail is not available; a signed-in local install takes
    // the success path, so this test skips there.
    if crate::reroute::codex_rail_available() {
        return;
    }
    let env = AgentTestEnv::new("switch_codex_unavailable", AgentConfig::default()).await;
    let mut bot = env.primary_bot.clone();
    bot.provider = ProviderKind::Anthropic;
    let ctx = TurnContext {
        bot_id: env.bot_id.clone(),
        bot: bot.clone(),
        turn_id: "turn_codex_refusal".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };
    let err = env
        .agent
        .exec_switch_model(&ctx, &json!({ "provider": "codex", "model": "auto" }))
        .await
        .unwrap_err();
    assert!(
        err.contains("codex rail is not available"),
        "expected the availability refusal, got: {err}"
    );
}

#[tokio::test]
async fn rail_targets_match_live_provider_catalog_ids() {
    // M6 drift lock: the static rail table must cover exactly the live
    // catalog cards minus the info-only `openrouter_ori` meta entry
    // (always unavailable, no preset — not a runnable rail). Adding a
    // catalog rail without a table row fails here.
    let dir = std::env::temp_dir().join(format!("kumo-rail-parity-{}", Uuid::new_v4()));
    let vault = Vault::open(dir.join("vault.json"), None).expect("test vault opens");
    let entries = kumo_provider::build_provider_catalog(&vault).await;

    let mut catalog_ids: Vec<&str> = entries
        .iter()
        .map(|e| e.id.as_str())
        .filter(|id| *id != "openrouter_ori")
        .collect();
    catalog_ids.sort_unstable();

    let mut rail_ids: Vec<&str> = crate::reroute::ALL_RAIL_TARGETS
        .iter()
        .map(|t| t.rail_id)
        .collect();
    let mut unique_ids = rail_ids.clone();
    unique_ids.sort_unstable();
    unique_ids.dedup();
    assert_eq!(
        unique_ids.len(),
        rail_ids.len(),
        "duplicate rail ids in ALL_RAIL_TARGETS: {rail_ids:?}"
    );
    rail_ids.sort_unstable();
    assert_eq!(
        rail_ids, catalog_ids,
        "ALL_RAIL_TARGETS drifted from the live provider catalog"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn parse_rail_target_resolves_new_provider_aliases() {
    let env = AgentTestEnv::new("rail_aliases", AgentConfig::default()).await;
    for (input, expected) in [
        ("OpenRouter", "openrouter"),
        ("open-router", "openrouter"),
        ("KiloCode", "kilocode"),
        ("kilo", "acp_kilocode"),
        ("cline_api", "cline_api"),
        ("cline", "cline"),
        ("acp_grok", "acp_grok"),
        ("grok", "acp_grok"),
        ("xai", "xai_grok_api"),
        ("xaigrokapi", "xai_grok_api"),
        ("cursor-agent", "cursor_acp"),
        ("CommandCode", "acp_commandcode"),
        ("commandcode_api", "commandcode_api"),
        ("claude", "acp_claude_code"),
    ] {
        let target = crate::reroute::parse_rail_target(input, &env.primary_bot)
            .unwrap_or_else(|| panic!("{input:?} must parse to a rail target"));
        assert_eq!(target.rail_id, expected, "alias {input:?}");
    }
    assert!(
        crate::reroute::parse_rail_target("bilinmeyen-şey", &env.primary_bot).is_none(),
        "an unknown provider string must not parse"
    );
}

#[tokio::test]
async fn rail_target_for_bot_maps_every_preset_and_openai_base() {
    let env = AgentTestEnv::new("rail_for_bot", AgentConfig::default()).await;

    // Every ACP preset maps to its own catalog rail. Custom is the
    // exception: a custom-command bot has no catalog rail (mapping it
    // to OpenCode would silently drop its `acp_command`).
    for (preset, expected) in [
        (kumo_proto::AcpPreset::OpenCode, "acp_opencode"),
        (kumo_proto::AcpPreset::Antigravity, "acp_antigravity"),
        (kumo_proto::AcpPreset::CommandCode, "acp_commandcode"),
        (kumo_proto::AcpPreset::Cline, "cline"),
        (kumo_proto::AcpPreset::ClaudeCode, "acp_claude_code"),
        (kumo_proto::AcpPreset::KiloCode, "acp_kilocode"),
        (kumo_proto::AcpPreset::Grok, "acp_grok"),
        (kumo_proto::AcpPreset::Cursor, "cursor_acp"),
    ] {
        let mut bot = env.primary_bot.clone();
        bot.provider = ProviderKind::AcpExternal;
        bot.provider_config = Some(kumo_proto::ProviderConfig {
            acp_preset: Some(preset),
            ..Default::default()
        });
        let target = crate::reroute::rail_target_for_bot(&bot)
            .unwrap_or_else(|| panic!("preset {preset:?} must map to a rail"));
        assert_eq!(target.rail_id, expected, "preset {preset:?}");
    }
    // Custom preset: no catalog rail.
    {
        let mut bot = env.primary_bot.clone();
        bot.provider = ProviderKind::AcpExternal;
        bot.provider_config = Some(kumo_proto::ProviderConfig {
            acp_preset: Some(kumo_proto::AcpPreset::Custom),
            acp_command: Some("my-agent".into()),
            ..Default::default()
        });
        assert!(
            crate::reroute::rail_target_for_bot(&bot).is_none(),
            "a Custom-preset bot must not map to any catalog rail"
        );
    }

    // OpenAI-compat bots split by base URL host.
    for (base_url, expected) in [
        (Some("https://openrouter.ai/api/v1"), "openrouter"),
        (Some("https://api.x.ai/v1"), "xai_grok_api"),
        (Some("https://ai-gateway.kilo.ai/api/v1"), "kilocode"),
        (Some("https://api.cline.bot/api/v1"), "cline_api"),
        (
            Some("https://api.commandcode.ai/provider/v1"),
            "commandcode_api",
        ),
        // Uppercase hosts resolve the same (host match is
        // case-insensitive).
        (Some("https://API.X.AI/v1"), "xai_grok_api"),
        // A TokenHarbor host on an OpenAI-compat bot stays on the
        // generic rail (the token_harbor rail is the TokenHarbor
        // kind only — see `rail_target_for_bot`).
        (Some("https://tokenharbor.ai/v1"), "open_ai_compat"),
        (Some("not a url"), "open_ai_compat"),
        (Some("https://llm.example.internal/v1"), "open_ai_compat"),
        (None, "open_ai_compat"),
    ] {
        let mut bot = env.primary_bot.clone();
        bot.provider = ProviderKind::OpenAiCompat;
        bot.provider_config = None;
        bot.base_url = base_url.map(str::to_string);
        let target = crate::reroute::rail_target_for_bot(&bot)
            .expect("an OpenAI-compat bot must map to a rail");
        assert_eq!(target.rail_id, expected, "base_url {base_url:?}");
    }
}

#[tokio::test]
async fn vault_candidates_for_new_rails_stay_on_their_own_key() {
    let env = AgentTestEnv::new("rail_vault_keys", AgentConfig::default()).await;
    let bot_key = format!("bot_{}", env.bot_id);

    let cline_api =
        crate::reroute::parse_rail_target("cline_api", &env.primary_bot).expect("cline_api parses");
    let candidates = crate::reroute::vault_candidates_for_target(&cline_api, &env.bot_id);
    assert!(
        candidates.iter().any(|c| c == "cline_api_key"),
        "cline_api must offer its own key, got {candidates:?}"
    );
    assert!(
        !candidates.iter().any(|c| c == "openai_api_key"),
        "cline_api must never offer the OpenAI key (B2), got {candidates:?}"
    );

    let xai = crate::reroute::parse_rail_target("xai_grok_api", &env.primary_bot)
        .expect("xai_grok_api parses");
    assert_eq!(
        crate::reroute::vault_candidates_for_target(&xai, &env.bot_id),
        vec![bot_key.clone(), "xai_api_key".to_string()]
    );

    let acp_grok =
        crate::reroute::parse_rail_target("acp_grok", &env.primary_bot).expect("acp_grok parses");
    assert_eq!(
        crate::reroute::vault_candidates_for_target(&acp_grok, &env.bot_id),
        vec![bot_key.clone()],
        "ACP rails without a Vault key stay bot-scoped only"
    );

    // The generic OpenAI-compat rail tries only its own keys:
    // verification runs before approval, so an OpenRouter/DeepSeek
    // bearer must never ride along to the OpenAI host (B2).
    let open_ai_compat = crate::reroute::parse_rail_target("open_ai_compat", &env.primary_bot)
        .expect("open_ai_compat parses");
    let candidates = crate::reroute::vault_candidates_for_target(&open_ai_compat, &env.bot_id);
    assert_eq!(
        candidates,
        vec![bot_key, "openai_api_key".to_string(), "openai".to_string()]
    );
    assert!(
        !candidates.iter().any(|c| c == "openrouter_api_key"),
        "open_ai_compat must never offer the OpenRouter key (B2), got {candidates:?}"
    );
    assert!(
        !candidates.iter().any(|c| c == "deepseek_api_key"),
        "open_ai_compat must never offer the DeepSeek key (B2), got {candidates:?}"
    );
}

#[tokio::test]
async fn computer_status_not_started_never_claims_holder_bot() {
    let env = AgentTestEnv::new("computer_status_holder_none", AgentConfig::default()).await;
    env.agent.set_external_tools(Arc::new(MockExternalTools));
    let control = Arc::new(kumo_security::ComputerControl::new());
    let shared = Arc::new(super::computer_gate::SharedComputerControl::new(
        Arc::clone(&control),
    ));
    env.agent.set_computer_control(shared);

    // Without a computer- server allowlisted -> driver=not_started + holder=none (never holder=bot).
    let mut bot = env.primary_bot.clone();
    bot.computer = ComputerConfig {
        mode: ComputerMode::Computer,
        mcp_servers: Vec::new(),
        ..Default::default()
    };
    env.agent.push_computer_status_for(&env.bot_id, &bot);
    let drained = env.agent.drain_system_updates(&env.bot_id);
    assert!(
        drained
            .iter()
            .any(|b| b.contains("driver=not_started") && b.contains("holder=none")),
        "not_started must report holder=none, got {drained:?}"
    );

    // Once computer-b1 is allowlisted -> driver=ready + holder=bot.
    bot.computer.mcp_servers = vec!["computer-b1".to_string()];
    env.agent.push_computer_status_for(&env.bot_id, &bot);
    let drained = env.agent.drain_system_updates(&env.bot_id);
    assert!(
        drained
            .iter()
            .any(|b| b.contains("driver=ready") && b.contains("holder=bot")),
        "ready driver must report holder=bot, got {drained:?}"
    );
}

#[tokio::test]
async fn computer_lifecycle_activates_on_tool_and_finishes_after_turn_releases_active() {
    struct RecordingLifecycle {
        agent: AgentLoop,
        activated: Arc<Mutex<Vec<(String, ComputerMode)>>>,
        finished: Arc<Mutex<Vec<(String, ComputerMode, bool)>>>,
    }

    impl crate::ComputerSessionLifecycle for RecordingLifecycle {
        fn activate_computer_session<'a>(
            &'a self,
            bot_id: &'a str,
            mode: ComputerMode,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>>
        {
            Box::pin(async move {
                self.activated
                    .lock()
                    .unwrap()
                    .push((bot_id.to_string(), mode));
                Ok(())
            })
        }

        fn finish_computer_turn<'a>(
            &'a self,
            bot_id: &'a str,
            mode: ComputerMode,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
            Box::pin(async move {
                let still_active = self.agent.is_turn_active(bot_id);
                self.finished
                    .lock()
                    .unwrap()
                    .push((bot_id.to_string(), mode, still_active));
            })
        }
    }

    struct DoneProvider;
    #[async_trait]
    impl ModelProvider for DoneProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::OpenAiCompat
        }
        fn name(&self) -> &str {
            "done"
        }
        async fn stream_chat(
            &self,
            _req: ProviderRequest,
            tx: mpsc::Sender<ProviderStreamChunk>,
        ) -> kumo_provider::ProviderResult<()> {
            let _ = tx
                .send(ProviderStreamChunk::TextDelta { text: "ok".into() })
                .await;
            let _ = tx
                .send(ProviderStreamChunk::Done {
                    stop_reason: Some("end_turn".into()),
                })
                .await;
            Ok(())
        }
    }

    let env = AgentTestEnv::new("computer_lifecycle", AgentConfig::default()).await;
    let updated = env
        .agent
        .inner
        .bot_manager
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Computer,
                    mcp_servers: vec!["computer-b1".to_string()],
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .expect("update bot")
        .expect("bot exists");

    let calls = Arc::new(Mutex::new(Vec::new()));
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: calls.clone(),
    }));
    let control = Arc::new(kumo_security::ComputerControl::new());
    env.agent
        .set_computer_control(Arc::new(super::computer_gate::SharedComputerControl::new(
            control,
        )));

    let activated = Arc::new(Mutex::new(Vec::new()));
    let finished = Arc::new(Mutex::new(Vec::new()));
    env.agent
        .set_computer_lifecycle(Arc::new(RecordingLifecycle {
            agent: env.agent.clone(),
            activated: Arc::clone(&activated),
            finished: Arc::clone(&finished),
        }));
    env.agent
        .register_provider(&env.bot_id, Arc::new(DoneProvider));

    // Native computer tool call triggers activate_computer_session. The
    // name must be one the model surface really exposes: v2 hands the model
    // the four semantic tools and withholds every driver verb, so `computer_find`
    // (a read synthetic) is the call that proves activation.
    let ctx = TurnContext {
        bot_id: updated.id.clone(),
        bot: updated,
        turn_id: "turn_lc_tool".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };
    let visible_tool = "mcp__computer-b1__computer_find";
    let _ = env
        .agent
        .execute_single_tool(
            &ctx,
            &kumo_proto::ToolCallDto {
                id: "c1".into(),
                name: visible_tool.into(),
                arguments: json!({}),
            },
        )
        .await
        .expect("tool executes");
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        [visible_tool],
        "the visible driver call must reach the provider, not be refused before it"
    );
    assert_eq!(
        *activated.lock().unwrap(),
        vec![(env.bot_id.clone(), ComputerMode::Computer)]
    );

    // Running a full turn invokes finish_computer_turn AFTER ActiveTurnGuard drops.
    env.agent
        .run_turn(&env.bot_id, "merhaba")
        .await
        .expect("turn");
    assert_eq!(
        *finished.lock().unwrap(),
        vec![(env.bot_id.clone(), ComputerMode::Computer, false)]
    );
}

#[tokio::test]
async fn withheld_driver_tool_is_refused_and_never_activates_the_computer_session() {
    struct CountingLifecycle {
        activated: Arc<Mutex<Vec<(String, ComputerMode)>>>,
    }

    impl crate::ComputerSessionLifecycle for CountingLifecycle {
        fn activate_computer_session<'a>(
            &'a self,
            bot_id: &'a str,
            mode: ComputerMode,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>>
        {
            Box::pin(async move {
                self.activated
                    .lock()
                    .unwrap()
                    .push((bot_id.to_string(), mode));
                Ok(())
            })
        }

        fn finish_computer_turn<'a>(
            &'a self,
            _bot_id: &'a str,
            _mode: ComputerMode,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
            Box::pin(async move {})
        }
    }

    let env = AgentTestEnv::new("computer_withheld", AgentConfig::default()).await;
    let updated = env
        .agent
        .inner
        .bot_manager
        .update_bot(
            &env.bot_id,
            kumo_proto::UpdateBotRequest {
                computer: Some(ComputerConfig {
                    mode: ComputerMode::Computer,
                    mcp_servers: vec!["computer-b1".to_string()],
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .expect("update bot")
        .expect("bot exists");

    let calls = Arc::new(Mutex::new(Vec::new()));
    env.agent.set_external_tools(Arc::new(SurfaceExternalTools {
        calls: calls.clone(),
    }));
    let control = Arc::new(kumo_security::ComputerControl::new());
    env.agent
        .set_computer_control(Arc::new(super::computer_gate::SharedComputerControl::new(
            control,
        )));
    let activated = Arc::new(Mutex::new(Vec::new()));
    env.agent
        .set_computer_lifecycle(Arc::new(CountingLifecycle {
            activated: Arc::clone(&activated),
        }));

    // `get_screen_size` stays in the driver partition but is withheld from
    // the model surface, so a call is refused by `computer_surface_denial`
    // before the dispatch arm. Both facts are pinned here: the refusal text,
    // and that no session activation / provider call happened.
    let ctx = TurnContext {
        bot_id: updated.id.clone(),
        bot: updated,
        turn_id: "turn_lc_withheld".into(),
        delegation_depth: 0,
        cancel: CancelToken::default(),
        route_switches: Arc::new(Mutex::new(0)),
    };
    let withheld_tool = "mcp__computer-b1__get_screen_size";
    let outcome = env
        .agent
        .execute_single_tool(
            &ctx,
            &kumo_proto::ToolCallDto {
                id: "w1".into(),
                name: withheld_tool.into(),
                arguments: json!({}),
            },
        )
        .await
        .expect("tool executes");
    assert!(
        outcome.is_error,
        "a withheld tool must be refused: {}",
        outcome.text
    );
    assert!(
        outcome.text.contains("not exposed to the model surface"),
        "the refusal names the visibility decision: {}",
        outcome.text
    );
    assert!(
        outcome.text.contains("get_screen_size"),
        "the refusal names the rejected tool: {}",
        outcome.text
    );
    assert!(
        calls.lock().unwrap().is_empty(),
        "the provider must never be consulted: {:?}",
        calls.lock().unwrap()
    );
    assert!(
        activated.lock().unwrap().is_empty(),
        "a refused tool must not activate a computer session: {:?}",
        activated.lock().unwrap()
    );
}

#[tokio::test]
async fn is_turn_active_reflects_external_turns_as_well_as_native_cancels() {
    let env = AgentTestEnv::new("turn_active", AgentConfig::default()).await;
    assert!(!env.agent.is_turn_active(&env.bot_id));
    {
        let mut guard = env.agent.inner.active_external_turns.lock().unwrap();
        guard.insert(env.bot_id.clone(), 1);
    }
    assert!(env.agent.is_turn_active(&env.bot_id));
    {
        let mut guard = env.agent.inner.active_external_turns.lock().unwrap();
        guard.remove(&env.bot_id);
    }
    assert!(!env.agent.is_turn_active(&env.bot_id));
}

// ---------------------------------------------------------------------------
// fs_edit / fs_write approval overrides (hi-g)
// ---------------------------------------------------------------------------

/// Harness for the file-write approval gate: every `FsWrite` prompt is
/// recorded (summary included) and answered from the `approve` flag, so a
/// test can switch between deny and approve mid-run. Durable grants are
/// installed with [`AgentLoop::set_tool_policy`] — the same bot-scoped
/// `always` row the server records on an "always" click.
struct WriteApprovalEnv {
    env: AgentTestEnv,
    ctx: TurnContext,
    summaries: Arc<Mutex<Vec<String>>>,
    approve: Arc<AtomicBool>,
    approver: tokio::task::JoinHandle<()>,
}

impl WriteApprovalEnv {
    async fn new(label: &str) -> Self {
        let env = AgentTestEnv::new(
            label,
            AgentConfig {
                approval_wait_timeout: Duration::from_secs(10),
                ..Default::default()
            },
        )
        .await;
        let ctx = TurnContext {
            bot_id: env.bot_id.clone(),
            bot: env.primary_bot.clone(),
            turn_id: format!("turn_{label}"),
            delegation_depth: 0,
            cancel: CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        };
        let summaries: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let approve = Arc::new(AtomicBool::new(false));

        let mut rx = env.event_tx.subscribe();
        let gate = env.gate.clone();
        let seen = summaries.clone();
        let approve_flag = approve.clone();
        let approver = tokio::spawn(async move {
            while let Ok(ev) = rx.recv().await {
                if let EventKind::ApprovalRequested { approval } = ev.kind {
                    if approval.kind != ApprovalKind::FsWrite {
                        continue;
                    }
                    seen.lock().unwrap().push(approval.summary.clone());
                    let _ = gate
                        .decide(
                            &approval.id,
                            DecideApprovalRequest {
                                decision: if approve_flag.load(Ordering::SeqCst) {
                                    ApprovalDecision::Approve
                                } else {
                                    ApprovalDecision::Deny
                                },
                                decided_by: "test_user".into(),
                                reason: None,
                                always: false,
                            },
                        )
                        .await;
                }
            }
        });

        Self {
            env,
            ctx,
            summaries,
            approve,
            approver,
        }
    }

    /// Installs the durable bot-scoped `always` grant for a `fs_write`/`fs_edit`
    /// path pattern and asserts it really landed in the store.
    async fn grant(&self, tool: &str, pattern: &str) {
        self.env
            .agent
            .set_tool_policy(Some(self.env.bot_id.as_str()), tool, "always", Some(pattern))
            .await
            .unwrap();
        let stored = self
            .env
            .db
            .find_tool_policy(Some(self.env.bot_id.as_str()), tool)
            .await
            .unwrap()
            .expect("the durable grant row must exist");
        assert_eq!(stored.pattern.as_deref(), Some(pattern));
    }

    async fn call(&self, tool: &str, args: serde_json::Value) -> (String, bool) {
        let outcome = self
            .env
            .agent
            .execute_single_tool(
                &self.ctx,
                &kumo_proto::ToolCallDto {
                    id: format!("call_{tool}"),
                    name: tool.into(),
                    arguments: args,
                },
            )
            .await
            .expect("dispatch must not fail as an agent error");
        (outcome.text, outcome.is_error)
    }

    fn prompts(&self) -> Vec<String> {
        self.summaries.lock().unwrap().clone()
    }

    fn file(&self, rel: &str) -> std::path::PathBuf {
        self.env.workspace.join(rel)
    }
}

impl Drop for WriteApprovalEnv {
    fn drop(&mut self) {
        self.approver.abort();
    }
}

/// (a) A durable "always" grant covers writing the path, never the model-typed
/// gate-override flags: a flagged `fs_write` prompts, and a denial leaves the
/// file untouched.
#[tokio::test]
async fn flag_bearing_fs_write_prompts_even_with_a_durable_grant() {
    let h = WriteApprovalEnv::new("flag_grant_write").await;
    let target = h.file("notes.txt");
    std::fs::write(&target, "keep me").unwrap();

    // The grant this test attacks: a durable "always" row for this exact path.
    h.grant("fs_write", "notes.txt").await;

    // Same path, same grant, but the model asks to disable the test-weakening
    // gate: the grant cannot cover that, so the prompt appears and the denial
    // is the model-visible result with no executor run.
    h.approve.store(false, Ordering::SeqCst);
    let (out, err) = h
        .call(
            "fs_write",
            json!({
                "path": "notes.txt",
                "content": "no assertion here",
                "allow_test_weakening": true,
            }),
        )
        .await;
    assert!(err, "a denied flagged write is a tool error: {out}");
    assert!(out.contains("denied"), "one-line denial: {out}");
    assert_eq!(
        h.prompts().len(),
        1,
        "the stored grant must not short-circuit a flag-bearing call"
    );
    assert!(
        h.prompts()[0].contains("allow_test_weakening"),
        "the card names the flag the human is asked to allow: {:?}",
        h.prompts()[0]
    );
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "keep me",
        "a denied write must never execute"
    );
}

/// (b) Regression: a flag-free call keeps the historical behaviour exactly —
/// the stored grant means no prompt.
#[tokio::test]
async fn unflagged_fs_write_still_reuses_the_durable_grant() {
    let h = WriteApprovalEnv::new("unflagged_grant_write").await;
    let target = h.file("notes.txt");
    h.grant("fs_write", "notes.txt").await;

    let (out, err) = h
        .call(
            "fs_write",
            json!({ "path": "notes.txt", "content": "granted" }),
        )
        .await;
    assert!(!err, "the granted write runs: {out}");
    assert_eq!(
        h.prompts().len(),
        0,
        "a flag-free call must reuse the grant instead of prompting"
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "granted");
}

/// (c) An approved flagged `fs_edit` runs and reports the override, so the
/// model (and the transcript) can see the gate was lifted on purpose.
#[tokio::test]
async fn approved_flag_bearing_fs_edit_runs_and_reports_the_override() {
    let h = WriteApprovalEnv::new("flag_grant_edit").await;
    let target = h.file("sample.rs");
    std::fs::write(&target, "fn main() {}\n").unwrap();

    // A stored grant for this exact path would previously have let a
    // flagged edit reach the executor with no human in the loop.
    h.grant("fs_edit", "sample.rs").await;

    h.approve.store(true, Ordering::SeqCst);
    let (out, err) = h
        .call(
            "fs_edit",
            json!({
                "path": "sample.rs",
                "old_string": "fn main() {}",
                "new_string": "fn main() { todo!() }",
                "allow_test_weakening": true,
            }),
        )
        .await;
    assert!(!err, "the approved edit runs: {out}");
    assert_eq!(
        h.prompts().len(),
        1,
        "a flag-bearing edit prompts despite the stored grant"
    );
    assert!(
        h.prompts()[0].contains("allow_test_weakening"),
        "the card names the flag: {:?}",
        h.prompts()[0]
    );
    assert!(
        out.contains("test-weakening gate overridden by allow_test_weakening:true"),
        "the result reports the override: {out}"
    );
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "fn main() { todo!() }\n"
    );
}

/// The `.kumo/` half of the same rule: a grant for the path still prompts a
/// `allow_protected_write` call, and a denial never creates the file there.
#[tokio::test]
async fn protected_write_flag_cannot_ride_a_stored_grant() {
    let h = WriteApprovalEnv::new("protected_flag_grant").await;
    let target = h.file(".kumo/approvals.json");
    h.grant("fs_write", ".kumo/approvals.json").await;

    // Flag-free: the grant applies (no prompt) and the executor's own
    // protected-path gate is all that is left — it refuses, proving the grant
    // really is consulted for ordinary calls.
    h.approve.store(false, Ordering::SeqCst);
    let (out, err) = h
        .call(
            "fs_write",
            json!({ "path": ".kumo/approvals.json", "content": "{}" }),
        )
        .await;
    assert!(err, "the protected-path gate refuses: {out}");
    assert!(out.contains("operator-managed"), "gate wording: {out}");
    assert_eq!(h.prompts().len(), 0, "a granted flag-free write asks nothing");
    assert!(!target.exists(), "the flag-free refusal wrote nothing");

    // Flagged: the same grant must not skip the prompt; the denial keeps the
    // operator-managed directory untouched.
    let (out, err) = h
        .call(
            "fs_write",
            json!({
                "path": ".kumo/approvals.json",
                "content": "{}",
                "allow_protected_write": true,
            }),
        )
        .await;
    assert!(err && out.contains("denied"), "denied flagged write: {out}");
    assert_eq!(
        h.prompts().len(),
        1,
        "the grant must not short-circuit a protected-write prompt"
    );
    assert!(
        h.prompts()[0].contains("allow_protected_write"),
        "the card names the flag: {:?}",
        h.prompts()[0]
    );
    assert!(!target.exists(), "a denied protected write never executes");
}
