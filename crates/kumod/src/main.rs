use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use kumod::{DaemonOptions, start_daemon};
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "kumod", version, about = "KumoBot 24/7 background daemon")]
struct KumodArgs {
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

    /// Static frontend build directory (`apps/kumo-ui/dist`) served with SPA fallback.
    #[arg(long, env = "KUMO_UI_DIST", default_value = "./apps/kumo-ui/dist")]
    ui_dist: PathBuf,

    /// Workspace root directory used by built-in file/shell tools.
    #[arg(long, env = "KUMO_WORKSPACE_DIR", default_value = ".")]
    workspace_dir: PathBuf,

    /// Register deterministic MockProvider for offline testing without live LLM API keys.
    #[arg(long, env = "KUMO_MOCK_LLM")]
    mock_llm: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let args = KumodArgs::parse();
    let opts = DaemonOptions {
        host: args.host,
        port: args.port,
        data_dir: args.data_dir,
        plugins_dir: args.plugins_dir,
        ui_dist: Some(args.ui_dist),
        workspace_dir: args.workspace_dir,
        mock_llm: args.mock_llm,
        auto_approve_builtin_plugins: true,
        master_key: None,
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
    use super::*;

    #[test]
    fn kumod_cli_flags_parse_defaults_and_overrides() {
        let default_args = KumodArgs::try_parse_from(["kumod"]).unwrap();
        assert_eq!(default_args.host, "127.0.0.1");
        assert_eq!(default_args.port, 8787);
        assert!(!default_args.mock_llm);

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
            "--ui-dist",
            "./var/dist",
            "--mock-llm",
        ])
        .unwrap();
        assert_eq!(custom.host, "0.0.0.0");
        assert_eq!(custom.port, 9000);
        assert_eq!(custom.data_dir, PathBuf::from("./var/data"));
        assert_eq!(custom.plugins_dir, PathBuf::from("./var/plugins"));
        assert_eq!(custom.ui_dist, PathBuf::from("./var/dist"));
        assert!(custom.mock_llm);
    }
}
