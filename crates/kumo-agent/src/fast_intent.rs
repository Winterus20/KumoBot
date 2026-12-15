//! Slim unified instant-command runner backed by `kumo_computer::instant`.
//!
//! Runs before the external-provider split in `turn_loop.rs` so both Native and
//! ACP/Copilot/Codex bots execute deterministic single-intent commands in ~1 ms
//! with zero LLM calls, through the exact same `execute_single_tool_with_goal`,
//! `policy.rs`, `computer_gate.rs`, v22 audit, and `<untrusted_content>` path.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kumo_computer::instant::{
    format_instant_system_update, parse_instant_command, InstantCommand, ScrollDir,
};
use kumo_proto::{
    format_mcp_tool_name, BotProfile, ComputerMode, EventKind, MessageRole, ToolCallDto,
};
use kumo_store::NewMessage;
use serde_json::json;

use crate::computer_gate::{classify_form_target, ElementMeta, ObservationRecord, Sensitivity};
use crate::policy::hard_class_for_element_name;
use crate::{AgentLoop, AgentResult, TurnContext};
use kumo_provider::is_external_provider;

pub(crate) const FAST_CALL_PREFIX: &str = "fast_";
const RECALL_TTL: Duration = Duration::from_secs(120);
const MAX_LABEL_CHARS: usize = 48;

#[derive(Debug, Clone)]
struct LastCommand {
    command: InstantCommand,
    at: Instant,
}

/// In-memory per-bot slot holding the last repeatable instant command for `again`.
pub(crate) struct FastSlot {
    entries: Mutex<HashMap<String, LastCommand>>,
}

impl FastSlot {
    pub(crate) fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn remember(&self, bot_id: &str, command: InstantCommand, at: Instant) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        entries.insert(bot_id.to_string(), LastCommand { command, at });
    }

    fn recall(&self, bot_id: &str) -> Option<LastCommand> {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let last = entries.get(bot_id)?;
        if last.at.elapsed() > RECALL_TTL {
            entries.remove(bot_id);
            return None;
        }
        Some(last.clone())
    }
}

/// Outcome of attempting an instant command at turn entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FastStep {
    Acted {
        reply: String,
        is_error: bool,
        kind: &'static str,
    },
    NotApplicable,
}

fn command_kind(cmd: &InstantCommand) -> &'static str {
    match cmd {
        InstantCommand::Scroll { .. } => "scroll",
        InstantCommand::TabSwitch { .. } => "tab_switch",
        InstantCommand::PressKey { .. } => "press_key",
        InstantCommand::ClickExact { .. } => "click_exact",
        InstantCommand::Again => "again",
    }
}

fn fast_server(bot: &BotProfile) -> Option<String> {
    if bot.computer.mode != ComputerMode::Computer {
        return None;
    }
    if bot
        .computer
        .flight
        .as_ref()
        .is_some_and(|flight| flight.is_dry_run())
    {
        return None;
    }
    bot.computer
        .mcp_servers
        .iter()
        .map(|s| s.trim())
        .find(|s| s.starts_with("computer-"))
        .map(str::to_string)
}

fn fold_label(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The window an instant command may act on: the `(pid, window_id)` the last
/// observation bound. A zero id is not a window, so it is refused here the same
/// way the driver would.
fn bound_window_target(observation: &ObservationRecord) -> Option<(u32, i64)> {
    match (observation.pid, observation.window_id) {
        (Some(pid), Some(window_id)) if pid != 0 && window_id != 0 => Some((pid, window_id)),
        _ => None,
    }
}

fn token_is_current(observation: &ObservationRecord, token: &str) -> bool {
    let Some((snapshot, _)) = token.rsplit_once(':') else {
        return true;
    };
    if observation
        .invalidated_snapshot_ids
        .iter()
        .any(|inv| inv == snapshot)
    {
        return false;
    }
    observation
        .snapshot_id
        .as_deref()
        .is_none_or(|current| current == snapshot)
}

fn is_write_family_role(role: &str) -> bool {
    let role = role.to_ascii_uppercase();
    if role.contains("STATICTEXT") || role.contains("TEXTBLOCK") {
        return false;
    }
    [
        "EDIT", "TEXT", "DOCUMENT", "COMBO", "SEARCH", "FIELD", "TEXTAREA",
    ]
    .iter()
    .any(|needle| role.contains(needle))
}

fn resolve_click_exact<'a>(
    observation: &'a ObservationRecord,
    label: &str,
) -> Option<&'a ElementMeta> {
    let key = fold_label(label);
    if key.is_empty() {
        return None;
    }
    let mut matches = observation.elements.iter().filter(|el| {
        el.name
            .as_deref()
            .map(fold_label)
            .is_some_and(|n| !n.is_empty() && n == key)
    });
    let meta = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    if meta.is_password {
        return None;
    }
    if is_write_family_role(&meta.role) && classify_form_target(meta) == Sensitivity::Sensitive {
        return None;
    }
    let raw_label = meta.name.as_deref().map(str::trim).unwrap_or_default();
    if hard_class_for_element_name(raw_label).is_some() {
        return None;
    }
    if !token_is_current(observation, &meta.element_token) {
        return None;
    }
    Some(meta)
}

fn one_line(text: &str, cap: usize) -> String {
    text.chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .take(cap)
        .collect::<String>()
        .trim()
        .to_string()
}

fn build_reply(cmd: &InstantCommand, repeated: bool, is_error: bool, detail: &str) -> String {
    let reason = {
        let flat = one_line(detail, 200);
        if flat.is_empty() {
            "no reason given".to_string()
        } else {
            flat
        }
    };
    match cmd {
        InstantCommand::Scroll { direction, repeat } => {
            let dir = match direction {
                ScrollDir::Up => "up",
                ScrollDir::Down => "down",
            };
            if is_error {
                format!("Scroll {dir} ×{repeat} was not executed: {reason}")
            } else if repeated {
                format!("Scrolled {dir} ×{repeat} again.")
            } else {
                format!("Scrolled {dir} ×{repeat}.")
            }
        }
        InstantCommand::TabSwitch { next } => {
            let dir = if *next { "next" } else { "previous" };
            if is_error {
                format!("Switch to {dir} tab was not executed: {reason}")
            } else {
                format!("Switched to {dir} tab.")
            }
        }
        InstantCommand::PressKey { key } => {
            if is_error {
                format!("Press {key} was not executed: {reason}")
            } else {
                format!("Pressed {key}.")
            }
        }
        InstantCommand::ClickExact { label } => {
            let clean = one_line(label, MAX_LABEL_CHARS);
            if is_error {
                format!("Click \"{clean}\" was not executed: {reason}")
            } else {
                format!("Clicked \"{clean}\".")
            }
        }
        InstantCommand::Again => {
            if is_error {
                format!("Repeat was not executed: {reason}")
            } else {
                "Repeated last command.".to_string()
            }
        }
    }
}

impl AgentLoop {
    /// Attempts to execute `user_text` as a deterministic instant command.
    ///
    /// Returns [`FastStep::NotApplicable`] whenever the feature is disabled,
    /// the bot is not in live `ComputerMode::Computer` (including `Off`,
    /// `Browser`, `Vm`, or `dry_run`), the utterance does not parse as a
    /// single-intent command, or a `ClickExact` target is missing/ambiguous/sensitive.
    pub(crate) async fn fast_step(
        &self,
        ctx: &TurnContext,
        user_text: &str,
    ) -> AgentResult<FastStep> {
        if !self.inner.config.fast_intent {
            return Ok(FastStep::NotApplicable);
        }
        let Some(server) = fast_server(&ctx.bot) else {
            return Ok(FastStep::NotApplicable);
        };
        let Some(parsed) = parse_instant_command(user_text) else {
            return Ok(FastStep::NotApplicable);
        };
        let Some(control) = self.computer_control() else {
            return Ok(FastStep::NotApplicable);
        };
        if self
            .inner
            .external_tools
            .read()
            .map(|guard| guard.is_none())
            .unwrap_or(true)
        {
            return Ok(FastStep::NotApplicable);
        }

        let (resolved_cmd, repeated, remembered_at) = match parsed {
            InstantCommand::Again => {
                let Some(last) = self.inner.fast_slot.recall(&ctx.bot_id) else {
                    return Ok(FastStep::NotApplicable);
                };
                (last.command, true, last.at)
            }
            other => (other, false, Instant::now()),
        };

        // Every instant command targets the window the last observation bound,
        // exactly like a `computer_act` step: a scroll, hotkey or click without
        // `pid`/`window_id` could land in whatever window happened to have
        // focus (the Phase-0 `scroll` gap). With no bound window there is no
        // honest target, so the command fails with the stable
        // `need_target_window` code instead of letting the driver answer
        // "Missing required integer field pid".
        let observation = control.observation(&ctx.bot_id);
        let window = observation.as_ref().and_then(bound_window_target);
        let Some((pid, window_id)) = window else {
            let reply = build_reply(
                &resolved_cmd,
                repeated,
                true,
                "need_target_window: no target window is bound yet; read the screen first \
                 (a window read or computer_find) so the command knows which window it acts on",
            );
            let kind = command_kind(&resolved_cmd);
            tracing::debug!(
                bot_id = %ctx.bot_id,
                turn_id = %ctx.turn_id,
                kind,
                "instant command needs a bound target window"
            );
            return Ok(FastStep::Acted {
                reply,
                is_error: true,
                kind,
            });
        };

        let call_id = format!("{FAST_CALL_PREFIX}{}", uuid::Uuid::new_v4().simple());
        // The instant command executes the model-facing semantic tool, not a
        // driver verb: v2 withholds every driver name from the model surface,
        // and the surface gate refuses one before it can dispatch. One typed
        // step plus the observed window target is exactly what `computer_act`
        // carries, so the fast path keeps using the same gate, policy, audit
        // and post-read as the model's own batch.
        let tool_call = match &resolved_cmd {
            InstantCommand::Scroll { direction, repeat } => ToolCallDto {
                id: call_id,
                name: format_mcp_tool_name(&server, "computer_act"),
                arguments: json!({
                    "steps": [{
                        "verb": "scroll",
                        "direction": match direction {
                            ScrollDir::Up => "up",
                            ScrollDir::Down => "down",
                        },
                        "repeat": repeat,
                    }],
                    "pid": pid,
                    "window_id": window_id,
                }),
            },
            InstantCommand::TabSwitch { next } => ToolCallDto {
                id: call_id,
                name: format_mcp_tool_name(&server, "computer_act"),
                arguments: json!({
                    "steps": [{
                        "verb": "hotkey",
                        "keys": if *next { "ctrl+tab" } else { "ctrl+shift+tab" },
                    }],
                    "pid": pid,
                    "window_id": window_id,
                }),
            },
            InstantCommand::PressKey { key } => ToolCallDto {
                id: call_id,
                name: format_mcp_tool_name(&server, "computer_act"),
                arguments: json!({
                    "steps": [{ "verb": "press_key", "keys": key }],
                    "pid": pid,
                    "window_id": window_id,
                }),
            },
            InstantCommand::ClickExact { label } => {
                if control.needs_fresh_read(&ctx.bot_id) {
                    return Ok(FastStep::NotApplicable);
                }
                // Unreachable by the window check above (a window triple
                // implies an observation), kept so the function has no panic
                // path if that invariant ever changes.
                let Some(obs) = observation else {
                    return Ok(FastStep::NotApplicable);
                };
                let Some(meta) = resolve_click_exact(&obs, label) else {
                    return Ok(FastStep::NotApplicable);
                };
                ToolCallDto {
                    id: call_id,
                    name: format_mcp_tool_name(&server, "computer_act"),
                    arguments: json!({
                        "steps": [{ "verb": "click", "target": meta.element_token }],
                        "pid": pid,
                        "window_id": window_id,
                    }),
                }
            }
            InstantCommand::Again => return Ok(FastStep::NotApplicable),
        };

        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::ToolCallStart {
                turn_id: ctx.turn_id.clone(),
                tool_call: tool_call.clone(),
            },
        )
        .await;

        let outcome = self
            .execute_single_tool_with_goal(ctx, &tool_call, None)
            .await?;
        let is_error = outcome.is_error;
        let message = crate::turn_loop::tool_result_message(&ctx.bot_id, &tool_call, &outcome);
        let preview: String = message.content_text.chars().take(280).collect();

        self.inner
            .db
            .append_assistant_tool_turn(
                NewMessage {
                    id: None,
                    bot_id: ctx.bot_id.clone(),
                    role: MessageRole::Assistant,
                    content_text: String::new(),
                    tool_calls: vec![tool_call.clone()],
                    tool_call_id: None,
                    token_count: 0,
                    raw_artifact_path: None,
                },
                vec![message],
            )
            .await?;
        let _ = self
            .inner
            .memory
            .prune_oversized_tool_outputs(&ctx.bot_id)
            .await;

        self.emit_persisted_event(
            Some(&ctx.bot_id),
            &EventKind::ToolCallResult {
                turn_id: ctx.turn_id.clone(),
                tool_call_id: tool_call.id.clone(),
                tool_name: tool_call.name.clone(),
                output_preview: preview,
                is_error,
            },
        )
        .await;

        if !is_error
            && matches!(
                resolved_cmd,
                InstantCommand::Scroll { .. }
                    | InstantCommand::TabSwitch { .. }
                    | InstantCommand::PressKey { .. }
            )
        {
            self.inner
                .fast_slot
                .remember(&ctx.bot_id, resolved_cmd.clone(), remembered_at);
        }

        let reply = build_reply(&resolved_cmd, repeated, is_error, &outcome.text);
        if is_external_provider(ctx.bot.provider) {
            if let Some(hook) = self.on_instant_action() {
                hook(
                    &ctx.bot_id,
                    format_instant_system_update(&resolved_cmd, &reply),
                );
            }
        }

        let kind = command_kind(&resolved_cmd);
        tracing::debug!(
            bot_id = %ctx.bot_id,
            turn_id = %ctx.turn_id,
            kind,
            is_error,
            "instant command executed"
        );

        Ok(FastStep::Acted {
            reply,
            is_error,
            kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use kumo_bots::BotManager;
    use kumo_hooks::PluginManager;
    use kumo_memory::{MemoryConfig, MemoryEngine};
    use kumo_proto::{
        BotRole, ComputerConfig, ComputerFlightConfig, ComputerMode,
        ComputerPermissionLevel, CreateBotRequest, ProviderKind, UpdateBotRequest,
    };
    use kumo_provider::{ChatToolDef, ExternalToolProvider};
    use kumo_security::{ApprovalGate, Vault};
    use kumo_store::Db;
    use tokio::sync::broadcast;

    use crate::computer_gate::{
        ActionRecord, Clearance, ComputerAppKind, ComputerControlPort, ComputerHolder, ElementMeta,
        ObservationRecord,
    };
    use crate::AgentConfig;

    struct FakeTools {
        calls: Mutex<Vec<(String, serde_json::Value)>>,
    }

    impl FakeTools {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl ExternalToolProvider for FakeTools {
        async fn list_tools(&self) -> Vec<ChatToolDef> {
            vec![]
        }

        async fn call_tool(
            &self,
            name: &str,
            arguments: serde_json::Value,
        ) -> anyhow::Result<String> {
            self.calls
                .lock()
                .unwrap()
                .push((name.to_string(), arguments));
            Ok("ok".to_string())
        }
    }

    struct FakeControl {
        obs: Mutex<Option<ObservationRecord>>,
    }

    impl FakeControl {
        fn new(obs: Option<ObservationRecord>) -> Self {
            Self {
                obs: Mutex::new(obs),
            }
        }
    }

    impl ComputerControlPort for FakeControl {
        fn holder(&self, _bot_id: &str) -> ComputerHolder {
            ComputerHolder::Bot
        }
        fn epoch(&self, _bot_id: &str) -> u64 {
            1
        }
        fn needs_fresh_read(&self, _bot_id: &str) -> bool {
            false
        }
        fn parked_calls(&self, _bot_id: &str) -> u32 {
            0
        }
        fn park_started(&self, _bot_id: &str) {}
        fn park_ended(&self, _bot_id: &str) {}
        fn target_app_kind(&self, _bot_id: &str) -> ComputerAppKind {
            ComputerAppKind::Desktop
        }
        fn wait_until_free<'a>(
            &'a self,
            _bot_id: &'a str,
            _admitted_epoch: u64,
        ) -> Pin<Box<dyn Future<Output = Clearance> + Send + 'a>> {
            Box::pin(async { Clearance::Granted { epoch: 1 } })
        }
        fn note_observation(&self, _bot_id: &str, observation: ObservationRecord) {
            *self.obs.lock().unwrap() = Some(observation);
        }
        fn observation(&self, _bot_id: &str) -> Option<ObservationRecord> {
            self.obs.lock().unwrap().clone()
        }
        fn note_action(&self, _bot_id: &str, _action: ActionRecord) {}
        fn note_driver_ok(&self, _bot_id: &str) {}
    }

    async fn build_test_loop(
        provider: ProviderKind,
        mode: ComputerMode,
        flight: Option<ComputerFlightConfig>,
    ) -> (AgentLoop, BotProfile, Arc<FakeTools>, std::path::PathBuf) {
        let db = Db::open_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("kumo-fast-test-{}", uuid::Uuid::new_v4()));
        let plugins_dir = dir.join("plugins");
        let workspace = dir.join("workspace");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let vault = Vault::open(dir.join("vault.json"), Some("fast-intent-test-key")).unwrap();
        let (tx, _) = broadcast::channel(32);
        let gate = ApprovalGate::with_broadcaster(db.clone(), tx.clone());
        let plugins = PluginManager::new(
            &plugins_dir,
            db.clone(),
            vault.clone(),
            gate.clone(),
            tx.clone(),
        );
        let memory = MemoryEngine::new(
            db.clone(),
            plugins.clone(),
            tx.clone(),
            MemoryConfig::default(),
        );
        let bot_manager = BotManager::new(db.clone(), tx.clone());

        let created = bot_manager
            .create_bot(CreateBotRequest {
                name: "fast-bot".into(),
                role: Some(BotRole::Worker),
                provider,
                model: "test-model".into(),
                base_url: None,
                provider_config: None,
                system_prompt: "You are fast-bot.".into(),
                is_primary: Some(false),
                enabled_plugins: Some(Vec::new()),
                max_delegation_depth: Some(2),
                appearance: None,
                computer: Some(ComputerConfig {
                    mode,
                    permission_level: ComputerPermissionLevel::Open,
                    mcp_servers: vec!["computer-win".to_string()],
                    flight,
                    ..ComputerConfig::default()
                }),
            })
            .await
            .unwrap();
        let bot = bot_manager
            .update_bot(
                &created.id,
                UpdateBotRequest {
                    computer: Some(ComputerConfig {
                        mode,
                        permission_level: ComputerPermissionLevel::Open,
                        mcp_servers: vec!["computer-win".to_string()],
                        flight,
                        ..ComputerConfig::default()
                    }),
                    ..UpdateBotRequest::default()
                },
            )
            .await
            .unwrap()
            .unwrap();

        let agent = AgentLoop::new(
            db,
            vault,
            gate,
            plugins,
            memory,
            bot_manager,
            tx,
            workspace,
            AgentConfig::default(),
        );
        let tools = Arc::new(FakeTools::new());
        agent.set_external_tools(tools.clone());
        agent.set_computer_control(Arc::new(FakeControl::new(Some(ObservationRecord {
            pid: Some(42),
            window_id: Some(1001),
            snapshot_id: Some("snap1".to_string()),
            elements: vec![
                ElementMeta {
                    element_token: "snap1:btn_ok".to_string(),
                    role: "Button".to_string(),
                    name: Some("Apply".to_string()),
                    is_password: false,
                    value: None,
                },
                ElementMeta {
                    element_token: "snap1:btn_del".to_string(),
                    role: "Button".to_string(),
                    name: Some("Delete".to_string()),
                    is_password: false,
                    value: None,
                },
            ],
            ..ObservationRecord::default()
        }))));
        (agent, bot, tools, dir)
    }

    fn make_ctx(bot: BotProfile) -> TurnContext {
        TurnContext {
            bot_id: bot.id.clone(),
            bot,
            turn_id: "turn_1".to_string(),
            delegation_depth: 0,
            cancel: crate::CancelToken::default(),
            route_switches: Arc::new(Mutex::new(0)),
        }
    }

    #[tokio::test]
    async fn fast_step_runs_for_external_provider_and_fires_hook() {
        let (agent, bot, tools, dir) = build_test_loop(
            ProviderKind::CopilotSdk,
            ComputerMode::Computer,
            None,
        )
        .await;
        let captured: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = captured.clone();
        agent.set_on_instant_action(Arc::new(move |bot_id, update| {
            captured_clone
                .lock()
                .unwrap()
                .push((bot_id.to_string(), update));
        }));

        let ctx = make_ctx(bot.clone());
        let step = agent.fast_step(&ctx, "scroll down 2").await.unwrap();
        match step {
            FastStep::Acted {
                reply,
                is_error,
                kind,
            } => {
                assert!(!is_error);
                assert_eq!(kind, "scroll");
                assert!(reply.contains("Scrolled down"));
            }
            FastStep::NotApplicable => panic!("expected instant command to act"),
        }

        let recorded_calls = tools.calls.lock().unwrap();
        assert_eq!(
            recorded_calls.len(),
            2,
            "semantic batch + automatic computer_gate post-read"
        );
        assert_eq!(
            recorded_calls[0].0, "mcp__computer-win__computer_act",
            "the instant command rides the model-facing semantic tool"
        );
        assert_eq!(recorded_calls[1].0, "mcp__computer-win__get_window_state");
        let hooks = captured.lock().unwrap();
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0].0, bot.id);
        assert!(hooks[0]
            .1
            .contains("<system-update type=\"instant_action\">"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn instant_scroll_carries_the_observed_window_target() {
        // The instant path binds the window the last observation recorded:
        // without `pid`/`window_id` the driver could scroll any focused
        // window, which is the Phase-0 `scroll` gap.
        let (agent, bot, tools, dir) =
            build_test_loop(ProviderKind::Anthropic, ComputerMode::Computer, None).await;
        let step = agent
            .fast_step(&make_ctx(bot), "scroll down 2")
            .await
            .unwrap();
        assert!(
            matches!(step, FastStep::Acted { is_error: false, kind: "scroll", .. }),
            "the scroll must act: {step:?}"
        );

        let calls = tools.calls.lock().unwrap();
        let (name, args) = calls.first().expect("the driver must be called").clone();
        assert_eq!(name, "mcp__computer-win__computer_act");
        assert_eq!(
            args.get("pid").and_then(serde_json::Value::as_u64),
            Some(42),
            "the observed pid rides along: {args}"
        );
        assert_eq!(
            args.get("window_id").and_then(serde_json::Value::as_i64),
            Some(1001),
            "the observed window id rides along: {args}"
        );
        assert_eq!(
            args.pointer("/steps/0/verb").and_then(serde_json::Value::as_str),
            Some("scroll"),
            "the command is one typed step: {args}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn instant_command_without_a_bound_window_fails_with_need_target_window() {
        // No observation means no honest target. The fast step refuses with a
        // stable code instead of letting the driver answer "Missing required
        // integer field pid" — and the driver is never consulted.
        let (agent, bot, tools, dir) =
            build_test_loop(ProviderKind::Anthropic, ComputerMode::Computer, None).await;
        agent.set_computer_control(Arc::new(FakeControl::new(None)));

        let step = agent
            .fast_step(&make_ctx(bot), "scroll down 2")
            .await
            .unwrap();
        match step {
            FastStep::Acted {
                reply,
                is_error,
                kind,
            } => {
                assert!(is_error, "an unbound target is an honest failure: {reply}");
                assert_eq!(kind, "scroll");
                assert!(
                    reply.contains("need_target_window"),
                    "the stable code must be in the reply: {reply}"
                );
            }
            FastStep::NotApplicable => panic!("the command must not fall through to the model"),
        }
        assert!(
            tools.calls.lock().unwrap().is_empty(),
            "no driver call may be attempted without a target window"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn fast_step_skips_on_dry_run_and_vm() {
        let (agent_dry, bot_dry, _, dir_dry) = build_test_loop(
            ProviderKind::Anthropic,
            ComputerMode::Computer,
            Some(ComputerFlightConfig {
                dry_run: true,
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(
            agent_dry
                .fast_step(&make_ctx(bot_dry), "scroll down 2")
                .await
                .unwrap(),
            FastStep::NotApplicable
        );
        let _ = std::fs::remove_dir_all(&dir_dry);

        let (agent_vm, bot_vm, _, dir_vm) =
            build_test_loop(ProviderKind::Anthropic, ComputerMode::Vm, None).await;
        assert_eq!(
            agent_vm
                .fast_step(&make_ctx(bot_vm), "scroll down 2")
                .await
                .unwrap(),
            FastStep::NotApplicable
        );
        let _ = std::fs::remove_dir_all(&dir_vm);
    }

    #[tokio::test]
    async fn resolve_click_exact_blocks_hard_class_and_allows_safe_button() {
        let obs = ObservationRecord {
            snapshot_id: Some("s1".to_string()),
            elements: vec![
                ElementMeta {
                    element_token: "s1:1".to_string(),
                    role: "Button".to_string(),
                    name: Some("Apply".to_string()),
                    is_password: false,
                    value: None,
                },
                ElementMeta {
                    element_token: "s1:2".to_string(),
                    role: "Button".to_string(),
                    name: Some("Delete".to_string()),
                    is_password: false,
                    value: None,
                },
            ],
            ..ObservationRecord::default()
        };
        assert_eq!(
            resolve_click_exact(&obs, "Apply").map(|m| m.element_token.as_str()),
            Some("s1:1")
        );
        assert!(resolve_click_exact(&obs, "Delete").is_none());
    }

    #[tokio::test]
    async fn computer_gate_writes_six_clocks_jsonl_when_sink_attached() {
        let (agent, bot, _, dir) =
            build_test_loop(ProviderKind::Anthropic, ComputerMode::Computer, None).await;
        let clocks_dir =
            std::env::temp_dir().join(format!("kumo-six-clocks-test-{}", uuid::Uuid::new_v4()));
        agent.set_six_clocks(Arc::new(kumo_computer::clocks::SixClocksSink::new(
            &clocks_dir,
        )));

        let ctx = make_ctx(bot.clone());
        let step = agent.fast_step(&ctx, "scroll down 1").await.unwrap();
        assert!(matches!(step, FastStep::Acted { is_error: false, .. }));

        let filename = format!("clocks-{}.jsonl", chrono::Utc::now().format("%Y-%m-%d"));
        let content = std::fs::read_to_string(clocks_dir.join(&filename))
            .expect("six-clocks jsonl file should be written");
        let entry: kumo_computer::clocks::SixClocksEntry =
            serde_json::from_str(content.lines().next().unwrap())
                .expect("line should deserialize as SixClocksEntry");
        assert_eq!(entry.bot_id, bot.id);
        assert_eq!(entry.turn_id.as_deref(), Some("turn_1"));
        assert_eq!(entry.tool_name, "computer_act");
        assert_eq!(
            entry.driver_wiring,
            kumo_computer::clocks::DriverWiring::InProcess
        );
        assert!(entry.dispatch_ms.is_some());
        assert!(entry.total_ms.is_some());
        assert!(entry.transport_ms.is_none());
        let _ = std::fs::remove_dir_all(&clocks_dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
