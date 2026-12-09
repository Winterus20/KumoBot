use std::path::PathBuf;
use std::time::Duration;

use kumo_agent::AgentConfig;
use kumo_agent::usage_meter::UsageMeterConfig;
use kumo_server::ServerLimits;

/// Default grace period for in-flight turns during a graceful shutdown.
pub const DEFAULT_SHUTDOWN_GRACE_SECS: u64 = 10;

/// Configuration options for starting the `kumod` daemon.
#[derive(Debug, Clone)]
pub struct DaemonOptions {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub ui_dist: Option<PathBuf>,
    pub workspace_dir: PathBuf,
    pub auto_approve_builtin_plugins: bool,
    pub master_key: Option<String>,
    /// Maximum tool-call iterations the agent loop may take within one turn.
    pub max_iterations: usize,
    /// Trip the infinite-loop breaker after this many identical tool calls in a turn.
    pub max_identical_tool_calls: usize,
    /// How long a turn blocks on the Approval Gate before failing.
    pub approval_timeout_secs: u64,
    /// Per-response completion budget handed to the provider.
    pub max_tokens: u32,
    /// Wall-clock ceiling for one turn, enforced per iteration by `AgentLoop` and surfaced
    /// as `AgentError::TurnTimeout`.
    pub turn_wall_clock_secs: u64,
    /// Maximum concurrent in-flight HTTP requests (`0` disables the limit).
    pub concurrency_limit: usize,
    /// Extra CORS origins allowed on top of loopback and the Tauri shell.
    pub allowed_origins: Vec<String>,
    /// Bounded grace period for in-flight turns during shutdown.
    pub shutdown_grace_secs: u64,
    /// Advisory per-session USD budget printed in the usage meter (never enforced).
    pub usage_budget_usd: Option<f64>,
    /// Advisory per-session token budget printed in the usage meter (never enforced).
    pub usage_budget_tokens: Option<u64>,
    /// Disable the per-turn usage meter entirely.
    pub no_usage_meter: bool,
    /// Skip the experimental Copilot subscription-quota probe.
    pub no_quota_probe: bool,
}

impl Default for DaemonOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8787,
            data_dir: PathBuf::from("./data"),
            plugins_dir: PathBuf::from("./plugins"),
            ui_dist: Some(PathBuf::from("./apps/kumo-ui/dist")),
            workspace_dir: PathBuf::from("."),
            auto_approve_builtin_plugins: true,
            master_key: None,
            max_iterations: 25,
            max_identical_tool_calls: 3,
            approval_timeout_secs: 300,
            max_tokens: 4096,
            turn_wall_clock_secs: 900,
            concurrency_limit: 64,
            allowed_origins: Vec::new(),
            shutdown_grace_secs: DEFAULT_SHUTDOWN_GRACE_SECS,
            usage_budget_usd: None,
            usage_budget_tokens: None,
            no_usage_meter: false,
            no_quota_probe: false,
        }
    }
}

impl DaemonOptions {
    /// Builds the loop configuration field-by-field.
    ///
    /// `AgentConfig` is owned by the agent-loop work, so this sets only the
    /// fields that are already part of its public contract and falls back to
    /// `AgentConfig::default()` for the rest (e.g. `turn_lock_timeout`).
    pub(crate) fn agent_config(&self) -> AgentConfig {
        AgentConfig {
            max_iterations: self.max_iterations,
            max_identical_tool_calls: self.max_identical_tool_calls,
            approval_wait_timeout: Duration::from_secs(self.approval_timeout_secs),
            enable_prompt_cache: true,
            max_tokens: Some(self.max_tokens),
            temperature: None,
            max_turn_wall_clock: (self.turn_wall_clock_secs > 0)
                .then(|| Duration::from_secs(self.turn_wall_clock_secs)),
            usage_meter: UsageMeterConfig {
                enabled: !self.no_usage_meter,
                session_budget_usd: self.usage_budget_usd,
                session_budget_tokens: self.usage_budget_tokens,
            },
            probe_subscription_quota: !self.no_quota_probe,
            ..AgentConfig::default()
        }
    }

    pub(crate) fn server_limits(&self) -> ServerLimits {
        ServerLimits {
            concurrency_limit: self.concurrency_limit,
            ..ServerLimits::default()
        }
    }

    pub(crate) fn allowed_origins(&self) -> Vec<String> {
        self.allowed_origins
            .iter()
            .flat_map(|o| o.split(','))
            .map(str::trim)
            .filter(|o| !o.is_empty())
            .map(str::to_string)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_config_is_built_from_daemon_options() {
        let opts = DaemonOptions {
            max_iterations: 7,
            max_identical_tool_calls: 2,
            approval_timeout_secs: 45,
            max_tokens: 1234,
            ..DaemonOptions::default()
        };
        let cfg = opts.agent_config();
        assert_eq!(cfg.max_iterations, 7);
        assert_eq!(cfg.max_identical_tool_calls, 2);
        assert_eq!(cfg.approval_wait_timeout, Duration::from_secs(45));
        assert_eq!(cfg.max_tokens, Some(1234));
        assert!(cfg.enable_prompt_cache);
        // Untouched knobs keep the loop's own defaults.
        let default = AgentConfig::default();
        assert_eq!(cfg.temperature, default.temperature);
        assert_eq!(cfg.turn_lock_timeout, default.turn_lock_timeout);
    }

    #[test]
    fn daemon_options_defaults_match_documented_values() {
        let opts = DaemonOptions::default();
        assert_eq!(opts.max_iterations, 25);
        assert_eq!(opts.max_identical_tool_calls, 3);
        assert_eq!(opts.approval_timeout_secs, 300);
        assert_eq!(opts.max_tokens, 4096);
        assert_eq!(opts.turn_wall_clock_secs, 900);
        assert_eq!(opts.concurrency_limit, 64);
        assert!(opts.allowed_origins.is_empty());
        assert_eq!(opts.shutdown_grace_secs, DEFAULT_SHUTDOWN_GRACE_SECS);
    }

    #[test]
    fn allowed_origins_accepts_repeated_and_comma_separated_values() {
        let opts = DaemonOptions {
            allowed_origins: vec![
                "https://a.example".to_string(),
                " https://b.example , https://c.example ".to_string(),
                "  ".to_string(),
            ],
            ..DaemonOptions::default()
        };
        assert_eq!(
            opts.allowed_origins(),
            vec![
                "https://a.example".to_string(),
                "https://b.example".to_string(),
                "https://c.example".to_string(),
            ]
        );
    }
}
