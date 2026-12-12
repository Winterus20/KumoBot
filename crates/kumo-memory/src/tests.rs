use super::*;
use kumo_proto::{BotRole, CreateBotRequest, ProviderKind};
use std::path::PathBuf;
use uuid::Uuid;

use tokio::sync::broadcast;

use kumo_hooks::PluginManager;
use kumo_proto::{MessageDto, MessageRole, ToolCallDto};
use kumo_security::{ApprovalGate, Vault};
use kumo_store::{Db, NewMemory, NewMessage};

struct MemoryTestEnv {
    dir: PathBuf,
    db: Db,
    mgr: PluginManager,
    engine: MemoryEngine,
    bot_id: String,
}

impl MemoryTestEnv {
    async fn new(label: &str, cfg: MemoryConfig) -> Self {
        let dir =
            std::env::temp_dir().join(format!("kumo_mem_{label}_{}", Uuid::new_v4().simple()));
        let plugins_dir = dir.join("plugins");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        let db = Db::open_in_memory().unwrap();
        let vault = Vault::open(dir.join("vault.json"), Some("mem-test-key")).unwrap();
        let (tx, _rx) = broadcast::channel(64);
        let gate = ApprovalGate::with_broadcaster(db.clone(), tx.clone());
        let mgr = PluginManager::new(&plugins_dir, db.clone(), vault, gate, tx.clone());
        let engine = MemoryEngine::new(db.clone(), mgr.clone(), tx, cfg);

        let bot = db
            .create_bot(CreateBotRequest {
                computer: None,
                name: "MemBot".into(),
                role: Some(BotRole::Primary),
                provider: ProviderKind::OpenAiCompat,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "Fixed system".into(),
                is_primary: Some(true),
                enabled_plugins: None,
                max_delegation_depth: None,
                appearance: None,
            })
            .await
            .unwrap();

        Self {
            dir,
            db,
            mgr,
            engine,
            bot_id: bot.id,
        }
    }
}

impl Drop for MemoryTestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn early_pruning_preserves_raw_sqlite_text_and_recall_history_retrieves_it() {
    let cfg = MemoryConfig {
        tool_output_prune_chars: 100,
        tool_output_preview_chars: 30,
        ..Default::default()
    };
    let env = MemoryTestEnv::new("prune", cfg).await;

    let raw_output = format!(
        "DEPLOY_TARGET=vps-alpha-9988 {}",
        "log_line_padding ".repeat(20)
    );
    let tool_msg = env
        .db
        .append_message(NewMessage {
            id: None,
            bot_id: env.bot_id.clone(),
            role: MessageRole::Tool,
            content_text: raw_output.clone(),
            tool_calls: vec![],
            tool_call_id: Some("call_1".into()),
            token_count: 150,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let pruned = env
        .engine
        .prune_oversized_tool_outputs(&env.bot_id)
        .await
        .unwrap();
    assert_eq!(pruned, vec![tool_msg.id.clone()]);

    // Raw content_text in SQLite MUST remain intact!
    let stored = env.db.get_message(&tool_msg.id).await.unwrap().unwrap();
    assert!(stored.is_pruned);
    assert_eq!(stored.content_text, raw_output);

    // Built LLM context shows compact stub instead of the huge raw output
    let ctx = env
        .engine
        .build_context(&env.bot_id, "status", &[])
        .await
        .unwrap();
    assert_eq!(ctx.messages.len(), 1);
    assert!(ctx.messages[0].content.contains("[Tool output pruned"));
    assert!(!ctx.messages[0]
        .content
        .contains(&"log_line_padding ".repeat(10)));

    // FTS5 recall_history retrieves full unpruned raw output from SQLite
    let hits = env
        .engine
        .recall_history(&env.bot_id, "vps-alpha-9988", 5)
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].is_pruned);
    assert_eq!(hits[0].content, raw_output);
}

#[tokio::test]
async fn flush_bot_facts_inserts_once_and_dedups() {
    let env = MemoryTestEnv::new("flush", MemoryConfig::default()).await;
    env.db
        .append_message(NewMessage {
            id: None,
            bot_id: env.bot_id.clone(),
            role: MessageRole::User,
            content_text: "Remember the deploy host is alpha-777".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 10,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let inserted = env.engine.flush_bot_facts(&env.bot_id).await.unwrap();
    assert!(
        inserted >= 1,
        "expected at least one flushed fact, got {inserted}"
    );

    let again = env.engine.flush_bot_facts(&env.bot_id).await.unwrap();
    assert_eq!(again, 0, "exact-duplicate facts must not be inserted twice");

    let mems = env.db.list_memories(&env.bot_id, None, 10).await.unwrap();
    assert!(mems
        .iter()
        .any(|m| m.scope == "chat_fact" && m.content.contains("alpha-777")));
}

#[tokio::test]
async fn build_context_surfaces_pinned_first_vault_hits() {
    let env = MemoryTestEnv::new("vaultctx", MemoryConfig::default()).await;
    env.db
        .append_message(NewMessage {
            id: None,
            bot_id: env.bot_id.clone(),
            role: MessageRole::User,
            content_text: "vaultsecret zqxw12345 archived phrase".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 10,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let pinned = env
        .db
        .add_memory(NewMemory {
            id: None,
            bot_id: env.bot_id.clone(),
            scope: "chat_fact".into(),
            kind: "fact".into(),
            content: "always-surface-pinned-fact".into(),
        })
        .await
        .unwrap();
    let pinned = env
        .db
        .set_memory_pinned(&pinned.id, true)
        .await
        .unwrap()
        .expect("pinned memory row");
    assert!(pinned.pinned);

    // Archived rows leave the working window but stay reachable via vault search.
    let archived = env.db.archive_bot_messages(&env.bot_id).await.unwrap();
    assert_eq!(archived, 1);

    let built = env
        .engine
        .build_context(&env.bot_id, "zqxw12345", &[])
        .await
        .unwrap();
    assert_eq!(
        built.recalled_memories.first().map(|m| m.id.as_str()),
        Some(pinned.id.as_str()),
        "pinned memories must surface first: {:?}",
        built.recalled_memories
    );
    assert!(built
        .recalled_memories
        .iter()
        .any(|m| m.scope == "vault" && m.content.contains("zqxw12345")));
}

#[tokio::test]
async fn compaction_runs_before_hook_uses_fixed_template_and_advances_cursor() {
    let cfg = MemoryConfig {
        compact_after_messages: 4,
        keep_recent_messages: 2,
        ..Default::default()
    };
    let env = MemoryTestEnv::new("compact", cfg).await;

    for i in 0..6 {
        let role = if i % 2 == 0 {
            MessageRole::User
        } else {
            MessageRole::Assistant
        };
        let content = if i == 0 {
            "Remember that production port is 8787 and database is wal_mode_primary."
                .to_string()
        } else {
            format!("Turn message number {i}")
        };
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role,
                content_text: content,
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 25,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }

    let report = env
        .engine
        .maybe_compact(&env.bot_id)
        .await
        .unwrap()
        .expect("compaction should trigger");

    assert_eq!(report.compacted_message_count, 4);
    assert!(report.extracted_facts_count >= 1);
    assert!(report.summary_markdown.contains("# Chat Summary"));
    assert!(report.summary_markdown.contains("## Goals & Context"));
    assert!(report.summary_markdown.contains("## Key Decisions & Facts"));
    assert!(report
        .summary_markdown
        .contains("## Tool Activity & Artifacts"));
    assert!(report.summary_markdown.contains("## Open Threads"));

    let active_after = env.db.list_active_messages(&env.bot_id).await.unwrap();
    assert_eq!(active_after.len(), 2);

    let state = env
        .db
        .get_bot_compaction_state(&env.bot_id)
        .await
        .unwrap()
        .expect("bot compaction state");
    assert_eq!(
        state.compacted_up_to_message_id.as_deref(),
        Some(report.compacted_up_to_message_id.as_str())
    );

    // Old compacted message is still searchable via FTS5 recall_history!
    let hits = env
        .engine
        .recall_history(&env.bot_id, "wal_mode_primary", 5)
        .await
        .unwrap();
    assert!(!hits.is_empty());
    assert!(hits.iter().any(|h| h.content.contains("8787")));
}

#[tokio::test]
async fn on_before_compact_override_plugin_replaces_default_fact_extraction() {
    let cfg = MemoryConfig {
        compact_after_messages: 3,
        keep_recent_messages: 1,
        ..Default::default()
    };
    let env = MemoryTestEnv::new("compact_override", cfg).await;

    let pdir = env.dir.join("plugins").join("custom-compactor");
    std::fs::create_dir_all(&pdir).unwrap();
    std::fs::write(
        pdir.join("kumo.toml"),
        r#"
[plugin]
id = "custom-compactor"
name = "Custom Compactor"
version = "0.1.0"
entry = "init.luau"

[permissions]
override_hooks = ["on_before_compact"]
"#,
    )
    .unwrap();
    std::fs::write(
        pdir.join("init.luau"),
        r#"
kumo.on("on_before_compact", { override = true }, function(payload)
payload.extracted_facts = { "custom-luau-fact-only" }
return { action = "modify", payload = payload }
end)
"#,
    )
    .unwrap();

    env.mgr
        .load_or_reload_plugin("custom-compactor", true)
        .await
        .unwrap();

    for i in 0..4 {
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: format!("Remember default fact {i}"),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 10,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }

    let report = env
        .engine
        .maybe_compact(&env.bot_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(report.extracted_facts_count, 1);

    let memories = env.db.list_memories(&env.bot_id, None, 10).await.unwrap();
    assert_eq!(memories.len(), 1);
    assert_eq!(memories[0].content, "custom-luau-fact-only");
}

// ---------------------------------------------------------------- context budget

#[test]
fn budget_for_known_window_applies_ratio_then_reserve() {
    let cfg = MemoryConfig {
        context_budget_ratio: 0.70,
        reserve_output_tokens: 8_192,
        ..Default::default()
    };
    let budget = cfg.budget_for(Some(200_000));
    assert_eq!(budget.window, 200_000);
    assert_eq!(budget.reserve_output, 8_192);
    assert_eq!(budget.usable_input, 200_000u32 * 70 / 100 - 8_192);
    assert!(budget.is_known());
}

#[test]
fn budget_for_unknown_window_falls_back_to_legacy_token_threshold() {
    let cfg = MemoryConfig {
        compact_after_tokens: 9_000,
        ..Default::default()
    };
    let budget = cfg.budget_for(None);
    assert_eq!(budget.window, 0);
    assert_eq!(budget.usable_input, 9_000);
    assert!(!budget.is_known());

    // An explicit zero is "unknown" too, and the configured window wins over the fallback.
    assert_eq!(cfg.budget_for(Some(0)).usable_input, 9_000);
    let with_window = MemoryConfig {
        context_window: 1_000_000,
        ..cfg.clone()
    };
    assert_eq!(with_window.budget_for(None).window, 1_000_000);
}

#[test]
fn estimate_tokens_matches_chars_over_four() {
    assert_eq!(estimate_tokens(""), 1);
    assert_eq!(estimate_tokens("abcd"), 1);
    assert_eq!(estimate_tokens("abcde"), 2);
    assert_eq!(estimate_tokens(&"x".repeat(4_000)), 1_000);
}

// ------------------------------------------------------------- eviction boundaries

fn dto(id: &str, role: MessageRole, tool_calls: Vec<ToolCallDto>) -> MessageDto {
    MessageDto {
        id: id.to_string(),
        bot_id: "s".into(),
        role,
        content_text: format!("content {id}"),
        tool_calls,
        tool_call_id: None,
        token_count: 10,
        is_pruned: false,
        raw_artifact_path: None,
        attachments: Vec::new(),
        created_at: "2026-01-01T00:00:00Z".into(),
    }
}

fn call(id: &str) -> ToolCallDto {
    ToolCallDto {
        id: id.to_string(),
        name: "shell_exec".into(),
        arguments: serde_json::json!({ "cmd": "ls" }),
    }
}

#[test]
fn safe_compact_boundary_never_leaves_an_orphaned_tool_row_first() {
    // u0 a1 u2 a3(tool_calls: c3a,c3b) t3a t3b u4 a5 u6 a7
    //      0  1  2   3                    4   5   6  7  8  9
    let active = vec![
        dto("u0", MessageRole::User, vec![]),
        dto("a1", MessageRole::Assistant, vec![]),
        dto("u2", MessageRole::User, vec![]),
        dto("a3", MessageRole::Assistant, vec![call("c3a"), call("c3b")]),
        dto("t3a", MessageRole::Tool, vec![]),
        dto("t3b", MessageRole::Tool, vec![]),
        dto("u4", MessageRole::User, vec![]),
        dto("a5", MessageRole::Assistant, vec![]),
        dto("u6", MessageRole::User, vec![]),
        dto("a7", MessageRole::Assistant, vec![]),
    ];

    // keep = 6 requests a cut at index 4, which is inside the a3 tool group (4 = t3a).
    // The walk steps back past the tool rows and their owning assistant to the user turn
    // that opens the group, so no group is ever split.
    let cut = safe_compact_boundary(&active, 6, true);
    assert_eq!(cut, 2);
    assert_eq!(active[cut].role, MessageRole::User);
    assert_ne!(active[cut].role, MessageRole::Tool);

    // Every keep value must keep the surviving window free of an orphaned Tool row, and the
    // cut never moves forward past the requested boundary (it only ever compacts less).
    for keep in 0..active.len() {
        let cut = safe_compact_boundary(&active, keep, true);
        if cut == 0 {
            continue;
        }
        let requested = active
            .len()
            .saturating_sub(keep.min(active.len() - 1))
            .clamp(1, active.len() - 1);
        assert!(
            cut <= requested,
            "keep={keep}: cut {cut} must not compact more than the requested {requested}"
        );
        assert_ne!(
            active[cut].role,
            MessageRole::Tool,
            "keep={keep} cut={cut} left an orphaned Tool row first"
        );
    }

    // Requesting a cut that only leaves trailing tool rows has no clean boundary at or before
    // it, so the backward walk lands on the owning assistant.
    let cut = safe_compact_boundary(&active[..6], 1, true);
    assert_eq!(cut, 2);
    assert_ne!(active[cut].role, MessageRole::Tool);
}

#[test]
fn safe_compact_boundary_compacts_nothing_when_no_clean_boundary_exists() {
    let active = vec![
        dto("t0", MessageRole::Tool, vec![]),
        dto("t1", MessageRole::Tool, vec![]),
        dto("t2", MessageRole::Tool, vec![]),
    ];
    assert_eq!(safe_compact_boundary(&active, 0, false), 0);
    assert_eq!(safe_compact_boundary(&[], 3, true), 0);
    // Force-only path may scan forward and still finds nothing clean.
    assert_eq!(safe_compact_boundary(&active, 1, true), 0);

    // A one-message window has no compactable boundary at all (and must not underflow).
    let single = vec![dto("t0", MessageRole::Tool, vec![])];
    assert_eq!(safe_compact_boundary(&single, 0, true), 0);
    assert_eq!(safe_compact_boundary(&single, 5, true), 0);

    // Two messages: keep=0 asks for a cut at index 2, which is out of range for the survivor
    // set, so it clamps to 1 and keeps only the final message.
    let pair = vec![
        dto("u0", MessageRole::User, vec![]),
        dto("u1", MessageRole::User, vec![]),
    ];
    assert_eq!(safe_compact_boundary(&pair, 0, true), 1);
    assert_eq!(safe_compact_boundary(&pair, 1, true), 1);
}

fn working(
    id: &str,
    role: MessageRole,
    chars: usize,
    tool_calls: Vec<ToolCallDto>,
) -> WorkingMessage {
    let content = "x".repeat(chars);
    let tokens = message_tokens(&content, &tool_calls);
    WorkingMessage {
        id: id.to_string(),
        role,
        content,
        tool_calls,
        tool_call_id: None,
        tokens,
        elided: false,
    }
}

async fn engine_for_eviction(label: &str) -> MemoryTestEnv {
    MemoryTestEnv::new(label, MemoryConfig::default()).await
}

#[tokio::test]
async fn tier1_elision_keeps_most_recent_three_tool_results() {
    let env = engine_for_eviction("tier1").await;
    // One user turn with an assistant calling 6 tools, results of 4_000 chars each (~1_000
    // tokens). A 3_500-token budget forces tier 1 but not tier 2.
    let mut messages = vec![
        working("u0", MessageRole::User, 40, vec![]),
        working(
            "a0",
            MessageRole::Assistant,
            40,
            (0..6).map(|i| call(&format!("c{i}"))).collect(),
        ),
    ];
    for i in 0..6 {
        messages.push(working(&format!("t{i}"), MessageRole::Tool, 4_000, vec![]));
    }

    let report = env.engine.evict_to_budget(&mut messages, 3_500);

    assert!(report.evicted_tool_results > 0);
    assert_eq!(
        report.evicted_turns, 0,
        "tier 1 alone must satisfy the budget"
    );
    assert!(!report.needs_compaction);

    // The three most recent tool results (t3, t4, t5) stay byte-identical.
    for (idx, msg) in messages.iter().enumerate().skip(2) {
        let protected = idx >= 5;
        if protected {
            assert_eq!(
                msg.content,
                "x".repeat(4_000),
                "{} must not be elided",
                msg.id
            );
            assert!(!msg.elided);
        } else if msg.elided {
            assert!(
                msg.content.starts_with(PRUNED_STUB_PREFIX),
                "{} was elided but is not a stub",
                msg.id
            );
        }
    }
    // Elision always starts from the oldest tool result, never from the middle.
    let first_live = messages
        .iter()
        .skip(2)
        .position(|m| !m.elided)
        .map(|p| p + 2);
    if let Some(first_live) = first_live {
        assert!(
            messages[first_live..].iter().all(|m| !m.elided),
            "elision must be a prefix of the tool results"
        );
    }
    // Only tool results are ever elided; the assistant's tool_calls stay visible.
    assert!(messages[0..2].iter().all(|m| !m.elided));
    assert_eq!(messages[1].tool_calls.len(), 6);

    // Elision stops the moment the window fits: restoring the last elided result must push
    // it back over budget.
    let total: u32 = messages
        .iter()
        .map(|m| message_tokens(&m.content, &m.tool_calls))
        .sum();
    assert!(total <= 3_500, "elision must reach the budget, got {total}");
    let last_elided = messages
        .iter()
        .rposition(|m| m.elided)
        .expect("at least one result was elided");
    let restored = total
        + message_tokens(&"x".repeat(4_000), &messages[last_elided].tool_calls)
        - message_tokens(
            &messages[last_elided].content,
            &messages[last_elided].tool_calls,
        );
    assert!(
        restored > 3_500,
        "eliding one fewer result should still exceed the budget, got {restored}"
    );
}

#[tokio::test]
async fn tier2_drops_whole_turns_without_splitting_tool_groups() {
    let env = engine_for_eviction("tier2").await;
    // 4 turns. Turn 1 has a 2-call tool group; turns 2-4 are plain exchanges. A tiny budget
    // forces tier 2 after tier 1 has nothing left to elide.
    let mut messages = vec![working("u0", MessageRole::User, 400, vec![])];
    messages.push(working(
        "a0",
        MessageRole::Assistant,
        400,
        vec![call("c0a"), call("c0b")],
    ));
    messages.push(working("t0a", MessageRole::Tool, 400, vec![]));
    messages.push(working("t0b", MessageRole::Tool, 400, vec![]));
    for turn in 1..4 {
        messages.push(working(&format!("u{turn}"), MessageRole::User, 400, vec![]));
        messages.push(working(
            &format!("a{turn}"),
            MessageRole::Assistant,
            400,
            vec![],
        ));
    }

    let report = env.engine.evict_to_budget(&mut messages, 100);

    assert!(report.evicted_turns > 0);
    assert_ne!(
        messages.first().map(|m| m.role),
        Some(MessageRole::Tool),
        "the surviving window must not start with an orphaned Tool row"
    );
    // The assistant that owns the group and both of its tool rows survive or vanish together.
    let owns_group = messages.iter().any(|m| m.id == "a0");
    let has_first = messages.iter().any(|m| m.id == "t0a");
    let has_second = messages.iter().any(|m| m.id == "t0b");
    assert_eq!(
        owns_group, has_first,
        "tool group was split: assistant dropped but tool rows remained"
    );
    assert_eq!(has_first, has_second, "tool group lost one of its results");
    // Every remaining Tool row still belongs to a visible assistant call.
    for (idx, msg) in messages.iter().enumerate() {
        if msg.role == MessageRole::Tool {
            let owner = messages[..idx]
                .iter()
                .rev()
                .find(|m| m.role == MessageRole::Assistant && !m.tool_calls.is_empty());
            assert!(
                owner.is_some(),
                "Tool row {} survived without its owning assistant",
                msg.id
            );
        }
    }
}

// ------------------------------------------------------------- cache breakpoints

#[tokio::test]
async fn cache_breakpoint_is_single_and_never_on_a_system_update() {
    let env = MemoryTestEnv::new("cache_bp", MemoryConfig::default()).await;
    for (role, text) in [
        (MessageRole::User, "hello there"),
        (MessageRole::Assistant, "hi, how can I help?"),
        (MessageRole::User, "check the deploy"),
    ] {
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role,
                content_text: text.into(),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 8,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }

    let ctx = env
        .engine
        .build_context(
            &env.bot_id,
            "deploy status",
            &["bot-worker joined the roster".to_string()],
        )
        .await
        .unwrap();

    let marked: Vec<usize> = ctx
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.cache_control)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        marked.len(),
        1,
        "exactly one message may carry the breakpoint"
    );

    let idx = marked[0];
    assert_eq!(ctx.messages[idx].role, MessageRole::User);
    assert_eq!(ctx.messages[idx].content, "check the deploy");
    // The breakpoint sits *before* every `<system-update>` tail block.
    for (i, msg) in ctx.messages.iter().enumerate() {
        if msg.content.trim_start().starts_with("<system-update") {
            assert!(
                i > idx,
                "system-update at {i} must come after the breakpoint"
            );
            assert!(!msg.cache_control);
        }
    }
    assert!(ctx.messages.last().unwrap().content.contains("bot-worker"));
    assert!(ctx.estimated_tokens > 0);
    assert_eq!(ctx.evicted_tool_results, 0);
    assert_eq!(ctx.evicted_turns, 0);
}

#[tokio::test]
async fn cache_breakpoint_can_be_disabled() {
    let env = MemoryTestEnv::new(
        "cache_bp_off",
        MemoryConfig {
            enable_message_cache_breakpoint: false,
            ..Default::default()
        },
    )
    .await;
    env.db
        .append_message(NewMessage {
            id: None,
            bot_id: env.bot_id.clone(),
            role: MessageRole::User,
            content_text: "hello".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 2,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let ctx = env
        .engine
        .build_context(&env.bot_id, "hello", &[])
        .await
        .unwrap();
    assert!(ctx.messages.iter().all(|m| !m.cache_control));
}

#[tokio::test]
async fn cache_breakpoint_follows_the_tool_loop_and_skips_the_dynamic_tail() {
    let env = MemoryTestEnv::new("cache_bp_tools", MemoryConfig::default()).await;
    env.db
        .append_message(NewMessage {
            id: None,
            bot_id: env.bot_id.clone(),
            role: MessageRole::User,
            content_text: "read two files".into(),
            tool_calls: vec![],
            tool_call_id: None,
            token_count: 5,
            raw_artifact_path: None,
        })
        .await
        .unwrap();
    env.db
        .append_message(NewMessage {
            id: None,
            bot_id: env.bot_id.clone(),
            role: MessageRole::Assistant,
            content_text: String::new(),
            tool_calls: vec![call("call_a"), call("call_b")],
            tool_call_id: None,
            token_count: 5,
            raw_artifact_path: None,
        })
        .await
        .unwrap();
    for (idx, call_id) in ["call_a", "call_b"].iter().enumerate() {
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Tool,
                content_text: format!("result {idx}"),
                tool_calls: vec![],
                tool_call_id: Some((*call_id).into()),
                token_count: 5,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }

    let ctx = env
        .engine
        .build_context(&env.bot_id, "read two files", &[])
        .await
        .unwrap();

    let marked: Vec<usize> = ctx
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.cache_control)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(marked.len(), 1);
    // Mid tool-loop the stable tail is the last tool result, not the assistant call.
    assert_eq!(marked[0], ctx.messages.len() - 1);
    assert_eq!(ctx.messages[marked[0]].role, MessageRole::Tool);
    assert_eq!(ctx.messages[marked[0]].content, "result 1");
}

// ---------------------------------------------------------- tier 3: compaction

#[tokio::test]
async fn tier3_compacts_when_elision_and_dropping_cannot_fit_the_window() {
    let env = MemoryTestEnv::new(
        "tier3",
        MemoryConfig {
            keep_recent_messages: 2,
            tool_output_preview_chars: 20,
            ..Default::default()
        },
    )
    .await;

    // Four turns of plain dialogue where every message is far larger than the whole window.
    for turn in 0..4 {
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: format!("Remember goal {turn}: {}", "z".repeat(2_000)),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 600,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
        env.db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: "y".repeat(2_000),
                tool_calls: vec![],
                tool_call_id: None,
                token_count: 600,
                raw_artifact_path: None,
            })
            .await
            .unwrap();
    }

    // A 4k window with an 8k reserve yields a 1-token usable input: nothing can fit.
    let ctx = env
        .engine
        .build_context_with_window(&env.bot_id, "goal 3", &[], Some(4_000))
        .await
        .unwrap();

    let summary = ctx
        .summary_markdown
        .as_deref()
        .expect("tier 3 must have compacted and produced a summary");
    assert!(summary.contains("# Chat Summary"));

    // The summary is delivered as a tail block, after the cache-stable prefix.
    let tail = ctx.messages.last().unwrap();
    assert_eq!(tail.role, MessageRole::System);
    assert!(tail.content.starts_with("<system-update"));
    assert!(!tail.cache_control);
    assert!(
        ctx.messages
            .iter()
            .any(|m| m.content.contains("type=\"chat_summary\"")),
        "the fresh summary must reach the model as a tail block"
    );

    // Compaction happened, so the surviving window is a safe tail rather than a split group.
    assert_ne!(
        ctx.messages.first().map(|m| m.role),
        Some(MessageRole::Tool)
    );
    // The window is still over the (pathologically small) budget, and says so.
    assert!(ctx.needs_compaction);
}

// ------------------------------------------------------------ tool output offload

#[tokio::test]
async fn oversized_tool_output_is_offloaded_to_disk_and_stubbed_in_context() {
    let dir =
        std::env::temp_dir().join(format!("kumo_mem_offload_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = MemoryTestEnv::new(
        "offload",
        MemoryConfig {
            tool_output_max_tokens: 10,
            workspace_root: Some(dir.clone()),
            ..Default::default()
        },
    )
    .await;

    let raw = "T".repeat(4_000);
    let tool_msg = env
        .db
        .append_message(NewMessage {
            id: None,
            bot_id: env.bot_id.clone(),
            role: MessageRole::Tool,
            content_text: raw.clone(),
            tool_calls: vec![],
            tool_call_id: Some("call_big".into()),
            token_count: 1_000,
            raw_artifact_path: None,
        })
        .await
        .unwrap();

    let path = env
        .engine
        .offload_tool_output(&env.bot_id, &tool_msg.id, &raw)
        .await
        .unwrap();
    assert!(path.ends_with(&format!("{}.txt", tool_msg.id)));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);

    let ctx = env
        .engine
        .build_context(&env.bot_id, "status", &[])
        .await
        .unwrap();
    assert_eq!(ctx.messages.len(), 1);
    assert!(ctx.messages[0].content.starts_with(PRUNED_STUB_PREFIX));
    assert!(ctx.messages[0].content.contains(&path));

    // Raw text stays recoverable in SQLite, and the offload path is persisted.
    let stored = env.db.get_message(&tool_msg.id).await.unwrap().unwrap();
    assert_eq!(stored.content_text, raw);
    assert_eq!(stored.raw_artifact_path.as_deref(), Some(path.as_str()));

    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ recall ladder

#[test]
fn recall_ladder_prefers_full_query_then_longest_terms() {
    let ladder = recall_query_ladder("what did we deploy to production yesterday", 3);
    assert_eq!(ladder[0], "what did we deploy to production yesterday");
    assert_eq!(ladder[1], "production yesterday deploy");
    assert_eq!(ladder[2], "production yesterday");
    assert_eq!(ladder.len(), 3);

    // Short/noisy queries produce no narrower variants, and blanks produce nothing at all.
    assert_eq!(recall_query_ladder("deploy prod", 3), vec!["deploy prod"]);
    assert!(recall_query_ladder("   ", 3).is_empty());
}
