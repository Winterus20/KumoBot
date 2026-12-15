use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use kumod::{start_daemon, DaemonOptions};
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "kumod", version, about = "KumoBot 24/7 background daemon")]
struct KumodArgs {
    /// Optional subcommand. Without one, the daemon starts as before.
    #[command(subcommand)]
    command: Option<KumodCommand>,

    /// Interface/IP to bind HTTP + WebSocket server on.
    #[arg(long, env = "KUMO_HOST", default_value = "127.0.0.1")]
    host: String,

    /// Port to bind HTTP + WebSocket server on.
    #[arg(long, env = "KUMO_PORT", default_value_t = 8787)]
    port: u16,

    /// Directory for SQLite DB (`kumo.db`), encrypted Vault (`vault.json`), and keyfile.
    #[arg(long, env = "KUMO_DATA_DIR", default_value = "./data")]
    data_dir: PathBuf,

    /// Directory containing Luau plugin subdirectories (`<plugin_id>/kumo.toml`).
    #[arg(long, env = "KUMO_PLUGINS_DIR", default_value = "./plugins")]
    plugins_dir: PathBuf,

    /// Workspace root directory used by built-in file/shell tools.
    #[arg(long, env = "KUMO_WORKSPACE_DIR", default_value = ".")]
    workspace_dir: PathBuf,

    /// Maximum tool-call iterations the agent loop may take within a single turn
    /// before it stops with a loop-breaker error.
    #[arg(long, env = "KUMO_MAX_ITERATIONS", default_value_t = 25)]
    max_iterations: usize,

    /// Stop a turn after this many identical tool calls in a row.
    #[arg(long, env = "KUMO_MAX_IDENTICAL_TOOL_CALLS", default_value_t = 3)]
    max_identical_tool_calls: usize,

    /// Seconds a turn waits on the Approval Gate before failing.
    #[arg(long, env = "KUMO_APPROVAL_TIMEOUT_SECS", default_value_t = 300)]
    approval_timeout_secs: u64,

    /// Maximum completion tokens requested from the provider per response.
    #[arg(long, env = "KUMO_MAX_TOKENS", default_value_t = 4096)]
    max_tokens: u32,

    /// Wall-clock ceiling for one turn, in seconds.
    ///
    /// Recorded and logged today; the agent loop does not enforce it yet.
    #[arg(long, env = "KUMO_TURN_WALL_CLOCK_SECS", default_value_t = 900)]
    turn_wall_clock_secs: u64,

    /// Maximum concurrent in-flight HTTP requests (`0` disables the limit).
    #[arg(long, env = "KUMO_CONCURRENCY_LIMIT", default_value_t = 64)]
    concurrency_limit: usize,

    /// Additional CORS origin allowed to call the API, e.g. `https://kumo.example`.
    ///
    /// Repeatable (`--allowed-origin a --allowed-origin b`) and comma-separated
    /// (`--allowed-origin a,b`, also via `KUMO_ALLOWED_ORIGINS`). Loopback
    /// (`http://localhost:*`, `http://127.0.0.1:*`) and the Tauri shell
    /// (`tauri://localhost`) are always allowed.
    #[arg(
        long = "allowed-origin",
        value_name = "ORIGIN",
        env = "KUMO_ALLOWED_ORIGINS",
        value_delimiter = ',',
        action = clap::ArgAction::Append
    )]
    allowed_origin: Vec<String>,

    /// Seconds to wait for in-flight turns to finish while shutting down.
    #[arg(long, env = "KUMO_SHUTDOWN_GRACE_SECS", default_value_t = 10)]
    shutdown_grace_secs: u64,

    /// Advisory USD budget for the per-bot usage meter (never enforced or blocking).
    #[arg(long, env = "KUMO_USAGE_BUDGET_USD")]
    usage_budget_usd: Option<f64>,

    /// Advisory token budget for the per-bot usage meter (never enforced or blocking).
    #[arg(long, env = "KUMO_USAGE_BUDGET_TOKENS")]
    usage_budget_tokens: Option<u64>,

    /// Disable the advisory per-turn usage meter entirely.
    #[arg(long, env = "KUMO_NO_USAGE_METER")]
    no_usage_meter: bool,

    /// Skip the experimental Copilot subscription-quota probe.
    #[arg(long, env = "KUMO_NO_QUOTA_PROBE")]
    no_quota_probe: bool,

    /// Auto-approve builtin (bundled) plugins at startup without asking.
    /// Off by default: plugins stay pending until approved in the UI.
    #[arg(long, env = "KUMO_AUTO_APPROVE_PLUGINS")]
    auto_approve_plugins: bool,
}

#[derive(Debug, clap::Subcommand)]
enum KumodCommand {
    /// Relay proxy: speak MCP on stdio to an external agent, spawn the
    /// bot's `cua-driver mcp --direct` child, and filter/gate its tools.
    /// stdout is the protocol channel — tracing goes to stderr here.
    ComputerProxy(ComputerProxyArgs),
    /// System-wide takeover overlay: two no-activate topmost windows
    /// (Devral/Ajana-geri-ver pill + ×) for one bot's live computer
    /// session. Spawned by the daemon when a session starts; exits on
    /// its own when the session ends.
    ComputerOverlay(ComputerOverlayArgs),
}

/// Arguments of the `computer-proxy` relay subcommand (values are baked
/// into the MCP server config the external surface hands the agent).
#[derive(Debug, clap::Args)]
struct ComputerProxyArgs {
    /// Bot whose computer driver this relay serves.
    #[arg(long)]
    bot_id: String,

    /// Daemon data home (`--data-dir` of the running kumod): the pinned
    /// driver install and the bot's isolated driver home resolve under it.
    #[arg(long, value_name = "DIR")]
    home: PathBuf,

    /// Resolved cua-driver binary. When omitted, the relay resolves it
    /// under `--home` itself (pinned candidates → PATH, version-probed).
    #[arg(long, value_name = "PATH")]
    driver: Option<PathBuf>,

    /// Daemon Named-Pipe / UDS endpoint for unified IPC relay mode.
    #[arg(long)]
    pipe: Option<String>,

    /// Path to the daemon IPC nonce file (never passed via environment variables).
    #[arg(long, value_name = "PATH")]
    nonce_file: Option<PathBuf>,
}

/// Arguments of the `computer-overlay` subcommand (values are baked
/// into the child process the session manager spawns at session start).
#[derive(Debug, clap::Args)]
struct ComputerOverlayArgs {
    /// Bot whose live computer session the overlay controls.
    #[arg(long)]
    bot_id: String,

    /// Daemon API base the overlay polls/posts against
    /// (e.g. `http://127.0.0.1:8787`).
    #[arg(long, value_name = "URL")]
    api_base: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = KumodArgs::parse();

    // Relay mode first: stdout belongs to the MCP protocol, so the
    // subscriber must write to stderr (the daemon default is stdout).
    match args.command {
        Some(KumodCommand::ComputerProxy(proxy)) => {
            let filter =
                EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(std::io::stderr)
                .init();
            if let (Some(pipe), Some(nonce_file)) = (proxy.pipe.as_deref(), proxy.nonce_file.as_deref()) {
                return kumo_mcp::proxy::run_ipc_proxy(&proxy.bot_id, pipe, nonce_file)
                    .await
                    .map_err(|err| anyhow::anyhow!("{err}"));
            }
            return kumo_mcp::proxy::run_computer_proxy_stdio(
                &proxy.bot_id,
                &proxy.home,
                proxy.driver.as_deref(),
            )
            .await
            .map_err(|err| anyhow::anyhow!("{err}"));
        }
        Some(KumodCommand::ComputerOverlay(overlay)) => {
            // The overlay runs a blocking Win32 message loop on its
            // own thread (spawn_blocking); the async entry point only
            // awaits it, so the runtime never blocks a worker on GUI
            // work. Logging goes to stderr like the proxy mode.
            let filter =
                EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(std::io::stderr)
                .init();
            let result = tokio::task::spawn_blocking(move || {
                kumod::run_computer_overlay(overlay.bot_id, overlay.api_base)
            })
            .await;
            return match result {
                Ok(Ok(())) => Ok(()),
                Ok(Err(err)) => Err(anyhow::anyhow!("{err}")),
                Err(err) => Err(anyhow::anyhow!("computer overlay task failed: {err}")),
            };
        }
        None => {}
    }

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let opts = DaemonOptions {
        host: args.host,
        port: args.port,
        data_dir: args.data_dir,
        plugins_dir: args.plugins_dir,
        workspace_dir: args.workspace_dir,
        auto_approve_builtin_plugins: args.auto_approve_plugins,
        master_key: None,
        max_iterations: args.max_iterations,
        max_identical_tool_calls: args.max_identical_tool_calls,
        approval_timeout_secs: args.approval_timeout_secs,
        max_tokens: args.max_tokens,
        turn_wall_clock_secs: args.turn_wall_clock_secs,
        concurrency_limit: args.concurrency_limit,
        allowed_origins: args.allowed_origin,
        shutdown_grace_secs: args.shutdown_grace_secs,
        usage_budget_usd: args.usage_budget_usd,
        usage_budget_tokens: args.usage_budget_tokens,
        no_usage_meter: args.no_usage_meter,
        no_quota_probe: args.no_quota_probe,
    };

    let daemon = start_daemon(opts).await?;
    info!(addr = %daemon.addr, "kumod listening");

    tokio::signal::ctrl_c().await?;
    info!("received Ctrl-C shutdown signal; stopping kumod cleanly");
    daemon.shutdown().await?;
    info!("kumod stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn kumod_cli_flags_parse_defaults_and_overrides() {
        let default_args = KumodArgs::try_parse_from(["kumod"]).unwrap();
        assert_eq!(default_args.host, "127.0.0.1");
        assert_eq!(default_args.port, 8787);

        let custom = KumodArgs::try_parse_from([
            "kumod",
            "--host",
            "0.0.0.0",
            "--port",
            "9000",
            "--data-dir",
            "./var/data",
            "--plugins-dir",
            "./var/plugins",
        ])
        .unwrap();
        assert_eq!(custom.host, "0.0.0.0");
        assert_eq!(custom.port, 9000);
        assert_eq!(custom.data_dir, PathBuf::from("./var/data"));
        assert_eq!(custom.plugins_dir, PathBuf::from("./var/plugins"));
        // Usage-meter flags default to on/off as documented.
        assert!(default_args.usage_budget_usd.is_none());
        assert!(default_args.usage_budget_tokens.is_none());
        assert!(!default_args.no_usage_meter);
        assert!(!default_args.no_quota_probe);

        let metered = KumodArgs::try_parse_from([
            "kumod",
            "--usage-budget-usd",
            "2.5",
            "--usage-budget-tokens",
            "1000000",
            "--no-quota-probe",
        ])
        .unwrap();
        assert_eq!(metered.usage_budget_usd, Some(2.5));
        assert_eq!(metered.usage_budget_tokens, Some(1_000_000));
        assert!(!metered.no_usage_meter);
        assert!(metered.no_quota_probe);

        let disabled = KumodArgs::try_parse_from(["kumod", "--no-usage-meter"]).unwrap();
        assert!(disabled.no_usage_meter);
    }

    #[test]
    fn agent_loop_and_server_limits_default_to_documented_values() {
        let args = KumodArgs::try_parse_from(["kumod"]).unwrap();
        assert_eq!(args.max_iterations, 25);
        assert_eq!(args.max_identical_tool_calls, 3);
        assert_eq!(args.approval_timeout_secs, 300);
        assert_eq!(args.max_tokens, 4096);
        assert_eq!(args.turn_wall_clock_secs, 900);
        assert_eq!(args.concurrency_limit, 64);
        assert!(args.allowed_origin.is_empty());
        assert_eq!(args.shutdown_grace_secs, 10);
    }

    #[test]
    fn agent_loop_and_server_limit_flags_are_parsed() {
        let args = KumodArgs::try_parse_from([
            "kumod",
            "--max-iterations",
            "7",
            "--max-identical-tool-calls",
            "2",
            "--approval-timeout-secs",
            "45",
            "--max-tokens",
            "1234",
            "--turn-wall-clock-secs",
            "60",
            "--concurrency-limit",
            "12",
            "--allowed-origin",
            "https://kumo.example",
            "--allowed-origin",
            "https://second.example",
            "--shutdown-grace-secs",
            "3",
        ])
        .unwrap();
        assert_eq!(args.max_iterations, 7);
        assert_eq!(args.max_identical_tool_calls, 2);
        assert_eq!(args.approval_timeout_secs, 45);
        assert_eq!(args.max_tokens, 1234);
        assert_eq!(args.turn_wall_clock_secs, 60);
        assert_eq!(args.concurrency_limit, 12);
        assert_eq!(
            args.allowed_origin,
            vec![
                "https://kumo.example".to_string(),
                "https://second.example".to_string()
            ]
        );
        assert_eq!(args.shutdown_grace_secs, 3);
    }

    #[test]
    fn computer_proxy_subcommand_parses_and_bare_kumod_stays_daemon_mode() {
        let bare = KumodArgs::try_parse_from(["kumod"]).unwrap();
        assert!(bare.command.is_none(), "bare kumod starts the daemon");

        let relay = KumodArgs::try_parse_from([
            "kumod",
            "computer-proxy",
            "--bot-id",
            "bot_1234567890abcdef",
            "--home",
            "./var/data",
            "--driver",
            "/opt/cua-driver.exe",
        ])
        .unwrap();
        match relay.command {
            Some(KumodCommand::ComputerProxy(proxy)) => {
                assert_eq!(proxy.bot_id, "bot_1234567890abcdef");
                assert_eq!(proxy.home, PathBuf::from("./var/data"));
                assert_eq!(proxy.driver, Some(PathBuf::from("/opt/cua-driver.exe")));
            }
            other => panic!("expected computer-proxy subcommand, got {other:?}"),
        }

        let no_driver = KumodArgs::try_parse_from([
            "kumod",
            "computer-proxy",
            "--bot-id",
            "bot_x",
            "--home",
            "./data",
        ])
        .unwrap();
        match no_driver.command {
            Some(KumodCommand::ComputerProxy(proxy)) => {
                assert!(proxy.driver.is_none(), "driver resolves under home");
            }
            other => panic!("expected computer-proxy subcommand, got {other:?}"),
        }
    }

    #[test]
    fn computer_overlay_subcommand_parses() {
        let overlay = KumodArgs::try_parse_from([
            "kumod",
            "computer-overlay",
            "--bot-id",
            "bot_1234567890abcdef",
            "--api-base",
            "http://127.0.0.1:8787",
        ])
        .unwrap();
        match overlay.command {
            Some(KumodCommand::ComputerOverlay(args)) => {
                assert_eq!(args.bot_id, "bot_1234567890abcdef");
                assert_eq!(args.api_base, "http://127.0.0.1:8787");
            }
            other => panic!("expected computer-overlay subcommand, got {other:?}"),
        }
    }

    #[test]
    fn allowed_origin_accepts_comma_separated_values() {
        let args = KumodArgs::try_parse_from([
            "kumod",
            "--allowed-origin",
            "https://a.example,https://b.example",
        ])
        .unwrap();
        assert_eq!(
            args.allowed_origin,
            vec![
                "https://a.example".to_string(),
                "https://b.example".to_string()
            ]
        );
    }

    #[test]
    fn new_flags_are_documented_in_help() {
        // `--help` renders long help, which is where the flag docs live.
        let help = KumodArgs::command().render_long_help().to_string();
        for flag in [
            "--max-iterations",
            "--max-identical-tool-calls",
            "--approval-timeout-secs",
            "--max-tokens",
            "--turn-wall-clock-secs",
            "--concurrency-limit",
            "--allowed-origin",
            "--shutdown-grace-secs",
        ] {
            assert!(help.contains(flag), "`{flag}` missing from --help output");
        }
        // The repeatable origin flag must explain the built-in allowlist.
        assert!(
            help.contains("tauri://localhost"),
            "--allowed-origin help must document the built-in Tauri origin:\n{help}"
        );
        assert!(
            help.contains("KUMO_ALLOWED_ORIGINS"),
            "--allowed-origin help must document its env var:\n{help}"
        );
    }

    #[test]
    fn flags_map_onto_daemon_options() {
        let args = KumodArgs::try_parse_from([
            "kumod",
            "--max-iterations",
            "9",
            "--max-identical-tool-calls",
            "4",
            "--approval-timeout-secs",
            "11",
            "--max-tokens",
            "512",
            "--turn-wall-clock-secs",
            "120",
            "--concurrency-limit",
            "8",
            "--allowed-origin",
            "https://kumo.example",
        ])
        .unwrap();

        let opts = DaemonOptions {
            host: args.host,
            port: args.port,
            data_dir: args.data_dir,
            plugins_dir: args.plugins_dir,
            workspace_dir: args.workspace_dir,
            auto_approve_builtin_plugins: args.auto_approve_plugins,
            master_key: None,
            max_iterations: args.max_iterations,
            max_identical_tool_calls: args.max_identical_tool_calls,
            approval_timeout_secs: args.approval_timeout_secs,
            max_tokens: args.max_tokens,
            turn_wall_clock_secs: args.turn_wall_clock_secs,
            concurrency_limit: args.concurrency_limit,
            allowed_origins: args.allowed_origin,
            shutdown_grace_secs: args.shutdown_grace_secs,
            usage_budget_usd: args.usage_budget_usd,
            usage_budget_tokens: args.usage_budget_tokens,
            no_usage_meter: args.no_usage_meter,
            no_quota_probe: args.no_quota_probe,
        };

        assert_eq!(opts.max_iterations, 9);
        assert_eq!(opts.max_identical_tool_calls, 4);
        assert_eq!(opts.approval_timeout_secs, 11);
        assert_eq!(opts.max_tokens, 512);
        assert_eq!(opts.turn_wall_clock_secs, 120);
        assert_eq!(opts.concurrency_limit, 8);
        assert_eq!(
            opts.allowed_origins,
            vec!["https://kumo.example".to_string()]
        );
    }
}
