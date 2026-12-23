mod client;
mod commands;
use anyhow::Result;
use clap::{Args, Parser, Subcommand, ValueEnum};
use client::KumoHttpClient;
use kumo_client::KumoApiClient;
use kumo_proto::{AcpPreset, BotRole, ComputerFlightMode, ProviderKind, WireProtocol};

#[derive(Debug, Parser)]
#[command(name = "kumo", version, about = "KumoBot CLI client for kumod")]
struct Cli {
    /// Base URL of the running kumod daemon.
    #[arg(
        long,
        env = "KUMO_URL",
        default_value = "http://127.0.0.1:8787",
        global = true
    )]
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
    /// Manage computer-use sessions, flight mode, and audit trail.
    Computer {
        #[command(subcommand)]
        action: ComputerCmd,
    },
    /// Show daemon health, telemetry, bots, plugins, and MCP servers.
    Status,
}

#[derive(Debug, Args)]
struct ChatArgs {
    /// Print existing bot messages before sending or entering REPL.
    #[arg(long)]
    history: bool,
    /// Bot ID or bot name to chat with (defaults to the Primary Bot, then the first bot).
    #[arg(long, short)]
    bot: Option<String>,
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
        /// Free-text audit note. Never authorizes a durable grant.
        #[arg(long)]
        reason: Option<String>,
        /// Request a durable "allow always" policy for this action. The
        /// server records it only when the request carries a trusted
        /// identity; otherwise the approval stands as allow-once.
        #[arg(long)]
        always: bool,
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
}

impl From<CliProviderKind> for ProviderKind {
    fn from(value: CliProviderKind) -> Self {
        match value {
            CliProviderKind::OpenAiCompat => ProviderKind::OpenAiCompat,
            CliProviderKind::Anthropic => ProviderKind::Anthropic,
            CliProviderKind::TokenHarbor => ProviderKind::TokenHarbor,
            CliProviderKind::AcpExternal => ProviderKind::AcpExternal,
            CliProviderKind::CopilotSdk => ProviderKind::CopilotSdk,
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

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliComputerFlightMode {
    #[value(name = "drive")]
    Drive,
    #[value(name = "background")]
    Background,
    #[value(name = "guide")]
    Guide,
    #[value(name = "dry_run")]
    DryRun,
}

impl From<CliComputerFlightMode> for ComputerFlightMode {
    fn from(value: CliComputerFlightMode) -> Self {
        match value {
            CliComputerFlightMode::Drive => ComputerFlightMode::Drive,
            CliComputerFlightMode::Background => ComputerFlightMode::Background,
            CliComputerFlightMode::Guide => ComputerFlightMode::Guide,
            CliComputerFlightMode::DryRun => ComputerFlightMode::DryRun,
        }
    }
}

#[derive(Debug, Subcommand)]
enum ComputerCmd {
    /// Show computer session status for a bot.
    Status {
        /// Bot ID or bot name (defaults to the Primary Bot, then the first bot).
        #[arg(long, short)]
        bot: Option<String>,
    },
    /// Start a bot's computer session (explicit user action).
    Start {
        /// Bot ID or bot name (defaults to the Primary Bot, then the first bot).
        #[arg(long, short)]
        bot: Option<String>,
    },
    /// Stop a bot's computer session (and cancel any running turn).
    Stop {
        /// Bot ID or bot name (defaults to the Primary Bot, then the first bot).
        #[arg(long, short)]
        bot: Option<String>,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Inspect or set a bot's computer flight mode.
    Flight {
        /// Bot ID or bot name (defaults to the Primary Bot, then the first bot).
        #[arg(long, short)]
        bot: Option<String>,
        /// New flight mode (drive, background, guide, dry_run). Omit to inspect.
        #[arg(value_enum)]
        mode: Option<CliComputerFlightMode>,
    },
    /// Show durable computer-action audit entries.
    Audit {
        /// Optional bot ID or bot name filter (omit for all bots).
        #[arg(long, short)]
        bot: Option<String>,
        /// Maximum number of entries to fetch (clamped to 1..=1000 by kumod).
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let client = KumoHttpClient::new(&cli.url)?;
    let api_client = KumoApiClient::new(&cli.url);
    run_command(&client, &api_client, cli.json, cli.command).await
}

async fn run_command(
    client: &KumoHttpClient,
    api_client: &KumoApiClient,
    as_json: bool,
    cmd: Commands,
) -> Result<()> {
    match cmd {
        Commands::Status => commands::handle_status(client, as_json).await,
        Commands::Chat(args) => commands::handle_chat(client, as_json, args).await,
        Commands::Approvals { action } => commands::handle_approvals(client, as_json, action).await,
        Commands::Plugins { action } => commands::handle_plugins(client, as_json, action).await,
        Commands::Bots { action } => commands::handle_bots(client, as_json, action).await,
        Commands::Vault { action } => commands::handle_vault(client, as_json, action).await,
        Commands::Providers { action } => commands::handle_providers(client, as_json, action).await,
        Commands::Computer { action } => {
            commands::handle_computer(api_client, as_json, action).await
        }
    }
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
        assert!(
            Cli::try_parse_from(["kumo", "chat", "--bot", "Coder", "--message", "hello"]).is_ok()
        );
        assert!(Cli::try_parse_from(["kumo", "chat", "-b", "bot_1"]).is_ok());
        // Removed bot-model flags must stay rejected.
        assert!(Cli::try_parse_from(["kumo", "chat", "--session", "sess_1"]).is_err());
        assert!(Cli::try_parse_from(["kumo", "chat", "-s", "sess_1"]).is_err());
        assert!(Cli::try_parse_from(["kumo", "chat", "--continue"]).is_err());
        assert!(Cli::try_parse_from(["kumo", "chat", "--title", "x"]).is_err());
        assert!(Cli::try_parse_from(["kumo", "providers", "list"]).is_ok());
        assert!(
            Cli::try_parse_from(["kumo", "providers", "test", "--provider", "token_harbor"])
                .is_ok()
        );
        assert!(Cli::try_parse_from([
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
        .is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "status"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "status", "--bot", "bot_1"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "start", "-b", "bot_1"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "stop", "--reason", "done"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "flight"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "flight", "background"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "flight", "dry_run"]).is_ok());
        assert!(Cli::try_parse_from(["kumo", "computer", "audit", "--limit", "10"]).is_ok());
    }
}
