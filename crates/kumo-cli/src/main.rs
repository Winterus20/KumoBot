mod client;

use std::io::{self, BufRead, Write};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use client::KumoHttpClient;
use kumo_proto::{
    AcpPreset, ApprovalDecision, BotRole, CreateBotRequest, CreateSessionRequest,
    DecideApprovalRequest, EventKind, ProviderConfig, ProviderKind, ProviderTestRequest,
    SendMessageRequest, SetVaultKeyRequest, WireProtocol,
};

#[derive(Debug, Parser)]
#[command(name = "kumo", version, about = "KumoBot CLI client for kumod")]
struct Cli {
    /// Base URL of the running kumod daemon.
    #[arg(long, env = "KUMO_URL", default_value = "http://127.0.0.1:8787", global = true)]
    url: String,

    /// Emit raw JSON instead of formatted tables/text.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Send a chat message or start an interactive chat REPL with a bot.
    Chat(ChatArgs),
    /// Inspect and decide pending approval gates.
    Approvals {
        #[command(subcommand)]
        action: ApprovalsCmd,
    },
    /// Manage embedded Luau plugins.
    Plugins {
        #[command(subcommand)]
        action: PluginsCmd,
    },
    /// Manage bot profiles and the Primary Bot assignment.
    Bots {
        #[command(subcommand)]
        action: BotsCmd,
    },
    /// Manage encrypted Vault secrets (write-only; never prints plaintext secrets).
    Vault {
        #[command(subcommand)]
        action: VaultCmd,
    },
    /// Inspect provider catalog, list models, and test connections.
    Providers {
        #[command(subcommand)]
        action: ProvidersCmd,
    },
    /// Show daemon health, telemetry, bots, plugins, and MCP servers.
    Status,
}

#[derive(Debug, Args)]
struct ChatArgs {
    /// Existing session ID to continue (creates a new session if omitted).
    #[arg(long, short)]
    session: Option<String>,
    /// Continue the most recently updated session instead of creating a new one.
    #[arg(long, conflicts_with = "session")]
    r#continue: bool,
    /// Print existing session messages before sending or entering REPL.
    #[arg(long)]
    history: bool,
    /// Target bot ID (defaults to the Primary Bot).
    #[arg(long, short)]
    bot: Option<String>,
    /// Optional title when creating a new session.
    #[arg(long)]
    title: Option<String>,
    /// Single message to send non-interactively; if omitted, enters interactive REPL.
    #[arg(long, short)]
    message: Option<String>,
}

#[derive(Debug, Subcommand)]
enum ApprovalsCmd {
    /// List approval requests.
    List {
        /// Optional status filter (pending, approved, denied, expired).
        #[arg(long)]
        status: Option<String>,
    },
    /// Approve a pending approval request (idempotent).
    Approve {
        id: String,
        #[arg(long, default_value = "kumo-cli")]
        by: String,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Deny a pending approval request (idempotent).
    Deny {
        id: String,
        #[arg(long, default_value = "kumo-cli")]
        by: String,
        #[arg(long)]
        reason: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum PluginsCmd {
    /// List discovered and loaded Luau plugins.
    List,
    /// Hot-reload a plugin from disk.
    Reload { id: String },
    /// Approve a plugin's requested permissions and activate it.
    Approve { id: String },
    /// Show recent plugin logs.
    Logs {
        #[arg(long)]
        plugin_id: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliProviderKind {
    #[value(name = "openai_compat")]
    OpenAiCompat,
    #[value(name = "anthropic")]
    Anthropic,
    #[value(name = "token_harbor")]
    TokenHarbor,
    #[value(name = "acp_external")]
    AcpExternal,
    #[value(name = "copilot_sdk")]
    CopilotSdk,
    #[value(name = "mock")]
    Mock,
}

impl From<CliProviderKind> for ProviderKind {
    fn from(value: CliProviderKind) -> Self {
        match value {
            CliProviderKind::OpenAiCompat => ProviderKind::OpenAiCompat,
            CliProviderKind::Anthropic => ProviderKind::Anthropic,
            CliProviderKind::TokenHarbor => ProviderKind::TokenHarbor,
            CliProviderKind::AcpExternal => ProviderKind::AcpExternal,
            CliProviderKind::CopilotSdk => ProviderKind::CopilotSdk,
            CliProviderKind::Mock => ProviderKind::Mock,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliAcpPreset {
    #[value(name = "opencode")]
    OpenCode,
    #[value(name = "antigravity")]
    Antigravity,
    #[value(name = "custom")]
    Custom,
}

impl From<CliAcpPreset> for AcpPreset {
    fn from(value: CliAcpPreset) -> Self {
        match value {
            CliAcpPreset::OpenCode => AcpPreset::OpenCode,
            CliAcpPreset::Antigravity => AcpPreset::Antigravity,
            CliAcpPreset::Custom => AcpPreset::Custom,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliWireProtocol {
    #[value(name = "open_ai")]
    OpenAi,
    #[value(name = "anthropic")]
    Anthropic,
}

impl From<CliWireProtocol> for WireProtocol {
    fn from(value: CliWireProtocol) -> Self {
        match value {
            CliWireProtocol::OpenAi => WireProtocol::OpenAi,
            CliWireProtocol::Anthropic => WireProtocol::Anthropic,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliBotRole {
    Primary,
    Worker,
}

impl From<CliBotRole> for BotRole {
    fn from(value: CliBotRole) -> Self {
        match value {
            CliBotRole::Primary => BotRole::Primary,
            CliBotRole::Worker => BotRole::Worker,
        }
    }
}

#[derive(Debug, Subcommand)]
enum BotsCmd {
    /// List configured bot profiles.
    List,
    /// Create a new bot profile.
    Create {
        #[arg(long)]
        name: String,
        #[arg(long, value_enum, default_value = "worker")]
        role: CliBotRole,
        #[arg(long, value_enum)]
        provider: CliProviderKind,
        #[arg(long)]
        model: String,
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long, value_enum)]
        acp_preset: Option<CliAcpPreset>,
        #[arg(long, value_enum)]
        wire_protocol: Option<CliWireProtocol>,
        #[arg(long)]
        working_dir: Option<String>,
        #[arg(long)]
        system_prompt: String,
        #[arg(long)]
        primary: bool,
        #[arg(long, default_value_t = 3)]
        max_delegation_depth: u32,
    },
    /// Promote an existing bot to Primary Bot.
    Primary { id: String },
}

#[derive(Debug, Subcommand)]
enum VaultCmd {
    /// List stored Vault keys (masked previews only).
    List,
    /// Store or update a secret in the Vault.
    Set {
        key_name: String,
        /// Secret value (if omitted, reads one line from stdin).
        secret_value: Option<String>,
        #[arg(long)]
        provider: Option<String>,
    },
    /// Delete a secret from the Vault.
    Delete { key_name: String },
}

#[derive(Debug, Subcommand)]
enum ProvidersCmd {
    /// List supported providers and local CLI/Vault availability.
    List,
    /// Fetch models for a provider.
    Models {
        #[arg(long, value_enum)]
        provider: CliProviderKind,
        #[arg(long, value_enum)]
        acp_preset: Option<CliAcpPreset>,
        #[arg(long)]
        base_url: Option<String>,
    },
    /// Test a provider connection / CLI handshake.
    Test {
        #[arg(long, value_enum)]
        provider: CliProviderKind,
        #[arg(long, value_enum)]
        acp_preset: Option<CliAcpPreset>,
        #[arg(long)]
        base_url: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let client = KumoHttpClient::new(&cli.url)?;
    run_command(&client, cli.json, cli.command).await
}

async fn run_command(client: &KumoHttpClient, as_json: bool, cmd: Commands) -> Result<()> {
    match cmd {
        Commands::Status => handle_status(client, as_json).await,
        Commands::Chat(args) => handle_chat(client, as_json, args).await,
        Commands::Approvals { action } => handle_approvals(client, as_json, action).await,
        Commands::Plugins { action } => handle_plugins(client, as_json, action).await,
        Commands::Bots { action } => handle_bots(client, as_json, action).await,
        Commands::Vault { action } => handle_vault(client, as_json, action).await,
        Commands::Providers { action } => handle_providers(client, as_json, action).await,
    }
}

async fn handle_status(client: &KumoHttpClient, as_json: bool) -> Result<()> {
    let health = client.health().await?;
    let telemetry = client.telemetry().await?;
    let bots = client.list_bots().await?;
    let plugins = client.list_plugins().await?;
    let mcp_servers = client.list_mcp_servers().await?;

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "health": health,
                "telemetry": telemetry,
                "bots": bots,
                "plugins": plugins,
                "mcp_servers": mcp_servers,
            }))?
        );
        return Ok(());
    }

    println!("kumod ({}) v{} — status: {}", client.base_url(), health.version, health.status);
    println!(
        "uptime: {}s | active_sessions: {} | active_plugins: {}",
        health.uptime_secs, health.active_sessions, health.active_plugins
    );
    println!(
        "tokens: prompt={} completion={} cached={} | est_cost=${:.4}",
        telemetry.total_prompt_tokens,
        telemetry.total_completion_tokens,
        telemetry.total_cached_tokens,
        telemetry.estimated_cost_usd
    );
    if telemetry.cost_unknown_records > 0 || telemetry.estimated_usage_records > 0 {
        println!(
            "usage_quality: unpriced_records={} estimated_records={}",
            telemetry.cost_unknown_records, telemetry.estimated_usage_records
        );
    }
    if let Some(quota) = &telemetry.quota {
        println!("{}", format_quota_line(quota));
    }
    println!(
        "bots: {} | plugins: {} | mcp_servers: {}",
        bots.len(),
        plugins.len(),
        mcp_servers.len()
    );
    Ok(())
}

/// Renders the subscription quota as its own line. Quota is a separate axis from token
/// spend, so it is never rendered as a dollar amount.
fn format_quota_line(quota: &kumo_proto::QuotaSummary) -> String {
    let remaining = if quota.is_unlimited {
        "unlimited".to_string()
    } else if let Some(pct) = quota.remaining_percentage {
        format!("{pct:.1}%")
    } else {
        "unknown".to_string()
    };
    let used = match (quota.used, quota.size) {
        (Some(used), Some(size)) => format!(" | used={used}/{size}"),
        (Some(used), None) => format!(" | used={used}"),
        _ => String::new(),
    };
    let reset = quota
        .reset_at
        .as_deref()
        .map(|r| format!(" | reset={}", r.split('T').next().unwrap_or(r)))
        .unwrap_or_default();
    format!(
        "quota ({}): remaining={remaining}{used}{reset}",
        quota.source
    )
}

async fn handle_chat(client: &KumoHttpClient, as_json: bool, args: ChatArgs) -> Result<()> {
    let session_id = match args.session {
        Some(id) => id,
        None if args.r#continue => {
            let sessions = client.list_sessions().await?;
            sessions
                .into_iter()
                .next()
                .map(|s| s.id)
                .ok_or_else(|| anyhow::anyhow!("no existing sessions found on daemon"))?
        }
        None => {
            let bot_id = match args.bot.clone() {
                Some(id) => id,
                None => {
                    let bots = client.list_bots().await?;
                    bots.iter()
                        .find(|b| b.is_primary)
                        .or_else(|| bots.first())
                        .map(|b| b.id.clone())
                        .ok_or_else(|| anyhow::anyhow!("no bots configured on daemon"))?
                }
            };
            let sess = client
                .create_session(&CreateSessionRequest {
                    bot_id,
                    title: args.title,
                })
                .await?;
            if !as_json {
                eprintln!("[session: {}]", sess.id);
            }
            sess.id
        }
    };

    if args.history {
        let msgs = client.list_messages(&session_id).await?;
        if as_json {
            println!("{}", serde_json::to_string_pretty(&msgs)?);
        } else {
            for m in msgs {
                println!("[{:?}] {}", m.role, m.content_text);
            }
        }
    }

    if let Some(message) = args.message {
        let mut cursor = latest_event_cursor(client).await.unwrap_or(0);
        let ack = client
            .send_message(
                &session_id,
                &SendMessageRequest {
                    content: message,
                    bot_id: args.bot,
                },
            )
            .await?;
        let final_ev = wait_for_turn_events(client, &session_id, &ack.turn_id, &mut cursor, !as_json).await?;
        if as_json {
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "ack": ack,
                "terminal_event": final_ev,
            }))?);
        } else {
            println!();
        }
        return Ok(());
    }

    println!("Interactive KumoBot chat (session {session_id}). Type /quit to exit, /cancel to abort turn.");
    let mut cursor = latest_event_cursor(client).await.unwrap_or(0);
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    loop {
        print!("you> ");
        stdout.flush()?;
        let mut line = String::new();
        let bytes = stdin.lock().read_line(&mut line)?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "/quit" || trimmed == "/exit" {
            break;
        }
        if trimmed == "/cancel" {
            let res = client.cancel_session(&session_id).await?;
            println!("[cancel: {}]", res.cancelled);
            continue;
        }

        let ack = client
            .send_message(
                &session_id,
                &SendMessageRequest {
                    content: trimmed.to_string(),
                    bot_id: args.bot.clone(),
                },
            )
            .await?;
        print!("bot> ");
        stdout.flush()?;
        let _ = wait_for_turn_events(client, &session_id, &ack.turn_id, &mut cursor, true).await?;
        println!();
    }

    Ok(())
}

async fn latest_event_cursor(client: &KumoHttpClient) -> Result<i64> {
    let events = client.list_events(0).await?;
    Ok(events.last().map(|e| e.event_id).unwrap_or(0))
}

async fn wait_for_turn_events(
    client: &KumoHttpClient,
    session_id: &str,
    turn_id: &str,
    cursor: &mut i64,
    stream_to_stdout: bool,
) -> Result<Option<kumo_proto::EventEnvelope>> {
    let mut printed_text = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);

    loop {
        let events = client.list_events(*cursor).await?;
        for ev in events {
            *cursor = (*cursor).max(ev.event_id);
            if ev.session_id.as_deref() != Some(session_id) {
                continue;
            }
            match &ev.kind {
                EventKind::TextDelta {
                    turn_id: ev_turn,
                    delta,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        print!("{delta}");
                        io::stdout().flush()?;
                        printed_text = true;
                    }
                }
                EventKind::ToolCallStart {
                    turn_id: ev_turn,
                    tool_call,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!("\n[tool start: {}]", tool_call.name);
                    }
                }
                EventKind::ToolCallResult {
                    turn_id: ev_turn,
                    tool_name,
                    is_error,
                    ..
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!("[tool done: {tool_name} (error={is_error})]");
                    }
                }
                EventKind::ApprovalRequested { approval } => {
                    if stream_to_stdout {
                        eprintln!(
                            "\n[approval required: {} — {} (use `kumo approvals approve {}`)]",
                            approval.id, approval.summary, approval.id
                        );
                    }
                }
                EventKind::TurnCompleted {
                    turn_id: ev_turn,
                    message,
                } if ev_turn == turn_id => {
                    if stream_to_stdout && !printed_text && !message.content_text.is_empty() {
                        print!("{}", message.content_text);
                        io::stdout().flush()?;
                    }
                    return Ok(Some(ev));
                }
                EventKind::TurnCancelled {
                    turn_id: ev_turn,
                    reason,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!(
                            "\n[turn cancelled: {}]",
                            reason.as_deref().unwrap_or("user requested")
                        );
                    }
                    return Ok(Some(ev));
                }
                EventKind::TurnError {
                    turn_id: ev_turn,
                    error,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!("\n[turn error: {error}]");
                    }
                    return Ok(Some(ev));
                }
                _ => {}
            }
        }

        if tokio::time::Instant::now() >= deadline {
            bail!("timed out waiting for turn '{turn_id}' completion");
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

async fn handle_approvals(
    client: &KumoHttpClient,
    as_json: bool,
    action: ApprovalsCmd,
) -> Result<()> {
    match action {
        ApprovalsCmd::List { status } => {
            let items = client.list_approvals(status.as_deref()).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&items)?);
                return Ok(());
            }
            if items.is_empty() {
                println!("No approvals found.");
                return Ok(());
            }
            for item in items {
                println!(
                    "{} | {:?} | {:?} | {}",
                    item.id, item.status, item.kind, item.summary
                );
            }
        }
        ApprovalsCmd::Approve { id, by, reason } => {
            let resp = client
                .decide_approval(
                    &id,
                    &DecideApprovalRequest {
                        decision: ApprovalDecision::Approve,
                        decided_by: by,
                        reason,
                    },
                )
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else {
                println!(
                    "{} -> {:?} (idempotent_replay={})",
                    resp.approval.id, resp.approval.status, resp.idempotent_replay
                );
            }
        }
        ApprovalsCmd::Deny { id, by, reason } => {
            let resp = client
                .decide_approval(
                    &id,
                    &DecideApprovalRequest {
                        decision: ApprovalDecision::Deny,
                        decided_by: by,
                        reason,
                    },
                )
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else {
                println!(
                    "{} -> {:?} (idempotent_replay={})",
                    resp.approval.id, resp.approval.status, resp.idempotent_replay
                );
            }
        }
    }
    Ok(())
}

async fn handle_plugins(client: &KumoHttpClient, as_json: bool, action: PluginsCmd) -> Result<()> {
    match action {
        PluginsCmd::List => {
            let items = client.list_plugins().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&items)?);
                return Ok(());
            }
            if items.is_empty() {
                println!("No plugins discovered.");
                return Ok(());
            }
            for p in items {
                println!(
                    "{} v{} | {:?} | tools={} panels={}",
                    p.id,
                    p.version,
                    p.status,
                    p.registered_tools.len(),
                    p.registered_panels.len()
                );
                if let Some(err) = p.error_message {
                    println!("  error: {err}");
                }
            }
        }
        PluginsCmd::Reload { id } => {
            let plugin = client.reload_plugin(&id).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&plugin)?);
            } else {
                println!("reloaded {} -> {:?}", plugin.id, plugin.status);
            }
        }
        PluginsCmd::Approve { id } => {
            let plugin = client.approve_plugin(&id).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&plugin)?);
            } else {
                println!("approved {} -> {:?}", plugin.id, plugin.status);
            }
        }
        PluginsCmd::Logs { plugin_id } => {
            let logs = client.list_plugin_logs(plugin_id.as_deref()).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&logs)?);
            } else {
                for entry in logs {
                    println!(
                        "[{}] {} [{}]: {}",
                        entry.created_at, entry.plugin_id, entry.level, entry.message
                    );
                }
            }
        }
    }
    Ok(())
}

async fn handle_bots(client: &KumoHttpClient, as_json: bool, action: BotsCmd) -> Result<()> {
    match action {
        BotsCmd::List => {
            let bots = client.list_bots().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&bots)?);
                return Ok(());
            }
            if bots.is_empty() {
                println!("No bots configured.");
                return Ok(());
            }
            for b in bots {
                let primary_tag = if b.is_primary { " [PRIMARY]" } else { "" };
                println!(
                    "{}{} | {} | {:?} | {:?}:{}",
                    b.id, primary_tag, b.name, b.role, b.provider, b.model
                );
            }
        }
        BotsCmd::Create {
            name,
            role,
            provider,
            model,
            base_url,
            acp_preset,
            wire_protocol,
            working_dir,
            system_prompt,
            primary,
            max_delegation_depth,
        } => {
            let provider_config = if acp_preset.is_some()
                || wire_protocol.is_some()
                || working_dir.is_some()
            {
                Some(ProviderConfig {
                    wire_protocol: wire_protocol.map(Into::into),
                    acp_preset: acp_preset.map(Into::into),
                    working_dir,
                    ..Default::default()
                })
            } else {
                None
            };
            let req = CreateBotRequest {
                name,
                role: Some(role.into()),
                provider: provider.into(),
                model,
                base_url,
                provider_config,
                system_prompt,
                is_primary: Some(primary),
                enabled_plugins: None,
                max_delegation_depth: Some(max_delegation_depth),
                appearance: None,
            };
            let created = client.create_bot(&req).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&created)?);
            } else {
                println!("created bot {} ({})", created.id, created.name);
            }
        }
        BotsCmd::Primary { id } => {
            let updated = client.set_primary_bot(&id).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!("primary bot set to {} ({})", updated.id, updated.name);
            }
        }
    }
    Ok(())
}

async fn handle_vault(client: &KumoHttpClient, as_json: bool, action: VaultCmd) -> Result<()> {
    match action {
        VaultCmd::List => {
            let keys = client.list_vault_keys().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&keys)?);
                return Ok(());
            }
            if keys.is_empty() {
                println!("Vault is empty.");
                return Ok(());
            }
            for k in keys {
                println!(
                    "{} | {} | provider={}",
                    k.key_name,
                    k.masked_preview,
                    k.provider_hint.as_deref().unwrap_or("-")
                );
            }
        }
        VaultCmd::Set {
            key_name,
            secret_value,
            provider,
        } => {
            let secret_value = match secret_value {
                Some(v) => v,
                None => {
                    eprint!("Enter secret value for '{key_name}': ");
                    io::stderr().flush()?;
                    let mut buf = String::new();
                    io::stdin()
                        .read_line(&mut buf)
                        .context("failed to read secret value from stdin")?;
                    let trimmed = buf.trim_end_matches(&['\r', '\n'][..]).to_string();
                    if trimmed.is_empty() {
                        bail!("secret value cannot be empty");
                    }
                    trimmed
                }
            };
            let entry = client
                .set_vault_key(&SetVaultKeyRequest {
                    key_name,
                    secret_value,
                    provider_hint: provider,
                })
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&entry)?);
            } else {
                println!("stored {} ({})", entry.key_name, entry.masked_preview);
            }
        }
        VaultCmd::Delete { key_name } => {
            let res = client.delete_vault_key(&key_name).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!("{} deleted={}", res.key_name, res.deleted);
            }
        }
    }
    Ok(())
}

async fn handle_providers(
    client: &KumoHttpClient,
    as_json: bool,
    action: ProvidersCmd,
) -> Result<()> {
    match action {
        ProvidersCmd::List => {
            let entries = client.list_providers().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&entries)?);
                return Ok(());
            }
            for e in entries {
                let status = if e.available { "READY" } else { "UNAVAILABLE" };
                println!(
                    "{} | {} | [{}] | {}",
                    e.id,
                    e.label,
                    status,
                    e.status_detail.as_deref().unwrap_or("")
                );
            }
        }
        ProvidersCmd::Models {
            provider,
            acp_preset,
            base_url,
        } => {
            let models = client
                .list_provider_models(
                    provider.into(),
                    acp_preset.map(Into::into),
                    base_url.as_deref(),
                )
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&models)?);
                return Ok(());
            }
            for m in models {
                let free = if m.is_free { " [FREE]" } else { "" };
                println!(
                    "{}{} | {}",
                    m.id,
                    free,
                    m.display_name.as_deref().unwrap_or("")
                );
            }
        }
        ProvidersCmd::Test {
            provider,
            acp_preset,
            base_url,
        } => {
            let resp = client
                .test_provider(&ProviderTestRequest {
                    provider: provider.into(),
                    acp_preset: acp_preset.map(Into::into),
                    base_url,
                    model: None,
                    provider_config: None,
                    bot_id: None,
                })
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else {
                println!(
                    "ok={} latency={}ms models={:?} detail={} error={}",
                    resp.ok,
                    resp.latency_ms,
                    resp.models_count,
                    resp.detail.as_deref().unwrap_or("-"),
                    resp.error.as_deref().unwrap_or("-"),
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_all_subcommands_and_url_flag() {
        let cli = Cli::try_parse_from([
            "kumo",
            "--url",
            "http://127.0.0.1:9999/",
            "bots",
            "create",
            "--name",
            "Coder",
            "--provider",
            "anthropic",
            "--model",
            "claude-sonnet-4-20250514",
            "--system-prompt",
            "You code cleanly.",
            "--primary",
        ])
        .expect("parse bots create");
        assert_eq!(
            client::normalize_base_url(&cli.url),
            "http://127.0.0.1:9999"
        );

        assert!(Cli::try_parse_from(["kumo", "status"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "approvals", "list", "--status", "pending"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "approvals", "approve", "apr_1"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "approvals", "deny", "apr_1"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "plugins", "list"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "plugins", "reload", "p1"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "plugins", "approve", "p1"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "bots", "list"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "bots", "primary", "bot_1"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "vault", "list"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "vault", "set", "openai_api_key", "sk-test"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "chat", "--message", "hello"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "providers", "list"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "kumo",
                "providers",
                "test",
                "--provider",
                "token_harbor"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "kumo",
                "bots",
                "create",
                "--name",
                "OC",
                "--provider",
                "acp_external",
                "--acp-preset",
                "opencode",
                "--model",
                "auto",
                "--system-prompt",
                "OpenCode worker"
            ])
            .is_ok()
        );
    }

    #[test]
    fn quota_line_renders_percentage_unlimited_and_reset_without_dollars() {
        let quota = kumo_proto::QuotaSummary {
            remaining_percentage: Some(62.5),
            used: Some(37_500),
            size: Some(100_000),
            reset_at: Some("2027-01-01T00:00:00Z".into()),
            is_unlimited: false,
            source: "copilot".into(),
        };
        let line = format_quota_line(&quota);
        assert_eq!(
            line,
            "quota (copilot): remaining=62.5% | used=37500/100000 | reset=2027-01-01"
        );
        assert!(!line.contains('$'));

        let unlimited = kumo_proto::QuotaSummary {
            remaining_percentage: Some(99.0),
            used: Some(3),
            size: None,
            reset_at: None,
            is_unlimited: true,
            source: "copilot".into(),
        };
        assert_eq!(
            format_quota_line(&unlimited),
            "quota (copilot): remaining=unlimited | used=3"
        );

        let unknown = kumo_proto::QuotaSummary {
            remaining_percentage: None,
            used: None,
            size: None,
            reset_at: None,
            is_unlimited: false,
            source: "acp".into(),
        };
        assert_eq!(format_quota_line(&unknown), "quota (acp): remaining=unknown");
    }
}
