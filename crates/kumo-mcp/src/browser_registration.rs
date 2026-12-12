//! Per-bot Playwright MCP clone registration (computer-use Wave 3).
//!
//! Each bot that has computer use switched on gets its own stdio MCP server,
//! `browser-<8-char suffix>` (see [`browser_server_id`]), so two bots never
//! share one browser profile or output directory. The id is deliberately short:
//! the exposed tool name is `mcp__<server_id>__<tool_name>` and the tool
//! registry rejects names longer than 64, so the clone id must leave room for
//! the longest Playwright tool. The template is the spike-verified Playwright
//! MCP invocation:
//!
//! ```text
//! node <cli.js> --browser=chrome \
//!   --user-data-dir=<home>/computer/<bot_id>/browser-profile \
//!   --output-dir=<home>/computer/<bot_id>/browser-output \
//!   --image-responses=omit
//! ```
//!
//! Headed is the default: `--headless` is deliberately absent so the user can
//! watch (and take over) the browser. `--caps` is deliberately absent so the
//! default tool surface is used. The env map is empty: no secret ever reaches
//! the browser process.
//!
//! `<home>` is the kumod data home (the directory that holds `kumo.db`); the
//! caller resolves it (see the bot handlers) and passes it in, so this module
//! never guesses a path. The CLI itself is pinned at
//! `<home>/tools/playwright-mcp-0.0.87/node_modules/@playwright/mcp/cli.js`
//! and can be overridden with `KUMO_BROWSER_MCP_CLI` (absolute path).
//!
//! Spike note (measured on the spike host): `node` v22.19.0 is on PATH, but
//! `npm` is not. Nothing here installs anything — a missing `cli.js` only
//! WARNs and leaves the bot without a clone (`enabled: false`, not registered,
//! not allowlisted); the Playwright MCP package is installed out of band
//! under `<home>/tools/`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use kumo_proto::{McpServerConfig, McpServerStatus};
use tracing::warn;

use super::McpManager;

/// Environment override for the Playwright MCP `cli.js` path (absolute).
pub const BROWSER_MCP_CLI_ENV: &str = "KUMO_BROWSER_MCP_CLI";

/// Pinned Playwright MCP package version under `<home>/tools/`.
pub const PINNED_PLAYWRIGHT_MCP_VERSION: &str = "0.0.87";

/// Prefix every per-bot browser clone id carries.
///
/// Both computer-surface predicate implementations key off this prefix: the
/// `kumo-agent` dispatch gate (`mcp_surface`) and
/// `kumo-mcp::is_computer_surface_server` (also consumed by `kumo-external`'s
/// ACP/Copilot scope). The prefix is therefore a cross-crate contract and
/// must not change without updating both predicate sites atomically. Only the
/// suffix is shortened.
pub const BROWSER_SERVER_ID_PREFIX: &str = "browser-";

/// Number of trailing alphanumeric bot-id characters embedded in the clone id.
///
/// Bot ids are `bot_<32 hex>` (`kumo-store`), so eight characters are the
/// last eight hex digits: 32 bits of suffix entropy, deterministic per bot.
const BROWSER_SERVER_ID_SUFFIX_LEN: usize = 8;

/// Display name shown in the MCP panel for every browser clone.
pub const BROWSER_SERVER_NAME: &str = "Browser (Playwright MCP)";

/// Executable that runs the Playwright MCP `cli.js`.
pub const BROWSER_MCP_COMMAND: &str = "node";

/// Short deterministic id for the bot's clone: `browser-` + the last eight
/// alphanumeric characters of `bot_id`.
///
/// For a real bot id (`bot_00112233445566778899aabbccddeeff`) this is
/// `browser-ccddeeff` (16 chars). The exposed tool name is
/// `mcp__<server_id>__<tool_name>`: 5 + 16 + 2 + 23 (`browser_take_screenshot`,
/// the longest Playwright tool) = 46, comfortably inside the tool registry's
/// 64-char limit (`kumo-agent::tools::registry`). Before this change
/// `browser-` + the full 36-char bot id produced 66-char names that the
/// registry dropped silently.
///
/// The suffix is derived from the bot id alone, so the same bot always yields
/// the same id and clone registration stays idempotent. It is filtered to
/// ASCII alphanumerics: underscores/hyphens in the id would otherwise allow a
/// `__` sequence, which is reserved as the MCP tool-name separator.
pub fn browser_server_id(bot_id: &str) -> String {
    format!("{BROWSER_SERVER_ID_PREFIX}{}", browser_id_suffix(bot_id))
}

/// Last [`BROWSER_SERVER_ID_SUFFIX_LEN`] ASCII alphanumerics of `bot_id`,
/// kept in order. A fully non-alphanumeric id falls back to `"0"` so the
/// clone id never degenerates to the bare prefix.
fn browser_id_suffix(bot_id: &str) -> String {
    let mut suffix: String = bot_id
        .chars()
        .rev()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(BROWSER_SERVER_ID_SUFFIX_LEN)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if suffix.is_empty() {
        suffix.push('0');
    }
    suffix
}

/// `<home>/computer/<bot_id>/browser-profile` (`--user-data-dir`).
pub fn browser_profile_dir(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join("browser-profile")
}

/// `<home>/computer/<bot_id>/browser-output` (`--output-dir`).
pub fn browser_output_dir(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join("browser-output")
}

/// Default pinned CLI path under the daemon data home.
pub fn pinned_browser_cli_path(home: &Path) -> PathBuf {
    home.join("tools")
        .join(format!("playwright-mcp-{PINNED_PLAYWRIGHT_MCP_VERSION}"))
        .join("node_modules")
        .join("@playwright")
        .join("mcp")
        .join("cli.js")
}

/// Resolves the CLI path: `KUMO_BROWSER_MCP_CLI` when set and non-empty,
/// otherwise the pinned path under `home`. Relative overrides are made
/// absolute against the daemon's cwd so the spawned `node` process never
/// depends on its own working directory.
pub fn browser_mcp_cli_path(home: &Path) -> PathBuf {
    let override_value = std::env::var(BROWSER_MCP_CLI_ENV).ok();
    absolute_path(&cli_path_for(home, override_value.as_deref()))
}

/// Pure half of [`browser_mcp_cli_path`]: override (if any) wins over the
/// pinned path. Empty/whitespace overrides count as unset.
fn cli_path_for(home: &Path, override_path: Option<&str>) -> PathBuf {
    match override_path
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(path) => PathBuf::from(path),
        None => pinned_browser_cli_path(home),
    }
}

/// Absolute form of `path`, or the input unchanged when the OS cannot
/// absolutize it (never fails the caller).
fn absolute_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The clone template for one bot. Pure: same inputs always yield the same
/// [`McpServerConfig`], no filesystem or environment access. `cli_exists`
/// is the caller's observation and only drives `enabled`: a clone whose CLI
/// is absent must never be registered or advertised.
pub fn clone_config_for_bot(
    bot_id: &str,
    home: &Path,
    cli_path: &Path,
    cli_exists: bool,
) -> McpServerConfig {
    McpServerConfig {
        id: browser_server_id(bot_id),
        name: BROWSER_SERVER_NAME.to_string(),
        command: BROWSER_MCP_COMMAND.to_string(),
        args: vec![
            cli_path.to_string_lossy().into_owned(),
            "--browser=chrome".to_string(),
            format!(
                "--user-data-dir={}",
                browser_profile_dir(home, bot_id).display()
            ),
            format!(
                "--output-dir={}",
                browser_output_dir(home, bot_id).display()
            ),
            "--image-responses=omit".to_string(),
        ],
        env: BTreeMap::new(),
        enabled: cli_exists,
    }
}

/// Creates both per-bot browser directories (profile + output). Idempotent;
/// the profile directory is what keeps the bot signed in across restarts.
pub fn ensure_clone_dirs(home: &Path, bot_id: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(browser_profile_dir(home, bot_id))?;
    std::fs::create_dir_all(browser_output_dir(home, bot_id))
}

/// Outcome of [`ensure_browser_clone`], consumed by the bot handlers.
///
/// Only `Registered` / `AlreadyRegistered` carry a server id the handler may
/// add to `computer.mcp_servers`; every failure variant means "leave the bot
/// exactly as it was" (registration never fails a bot create/update).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserCloneOutcome {
    /// Config inserted into the manager now (handshake may still be pending
    /// or failed; the config is the user intent and is checked separately).
    Registered { server_id: String },
    /// A clone with this id is already tracked; nothing was touched, so a
    /// live headed browser keeps its state.
    AlreadyRegistered { server_id: String },
    /// `cli.js` does not exist; nothing registered, nothing allowlisted.
    MissingCli { cli_path: PathBuf },
    /// The per-bot directories could not be created; nothing registered.
    DirError { path: PathBuf, error: String },
}

impl BrowserCloneOutcome {
    /// The clone id the handler may allowlist, or `None` on any failure.
    pub fn server_id(&self) -> Option<&str> {
        match self {
            Self::Registered { server_id } | Self::AlreadyRegistered { server_id } => {
                Some(server_id.as_str())
            }
            Self::MissingCli { .. } | Self::DirError { .. } => None,
        }
    }
}

/// Registers the per-bot browser clone if (and only if) it is not tracked yet.
///
/// Idempotent by design: an existing clone entry (same [`browser_server_id`])
/// is left completely untouched (no respawn, no config rewrite) so a live
/// headed browser is never disturbed by an unrelated bot update. Missing CLI
/// and directory failures only WARN; the caller's bot create/update proceeds.
pub async fn ensure_browser_clone(
    mcp: &McpManager,
    bot_id: &str,
    home: &Path,
) -> BrowserCloneOutcome {
    let cli_path = browser_mcp_cli_path(home);
    if !cli_path.is_file() {
        warn!(
            bot_id = %bot_id,
            cli_path = %cli_path.display(),
            "Playwright MCP cli.js is missing; browser clone not registered"
        );
        return BrowserCloneOutcome::MissingCli { cli_path };
    }

    if let Err(err) = ensure_clone_dirs(home, bot_id) {
        let path = home.join("computer").join(bot_id);
        warn!(
            bot_id = %bot_id,
            path = %path.display(),
            error = %err,
            "failed to create browser profile/output dirs; browser clone not registered"
        );
        return BrowserCloneOutcome::DirError {
            path,
            error: err.to_string(),
        };
    }

    let server_id = browser_server_id(bot_id);
    if mcp.get_server(&server_id).await.is_some() {
        return BrowserCloneOutcome::AlreadyRegistered { server_id };
    }

    let config = clone_config_for_bot(bot_id, home, &cli_path, true);
    let summary = mcp.add_or_update_server(config).await;
    if summary.status == McpServerStatus::Error {
        // Non-fatal: the config is tracked (enabled, allowlistable) and the
        // manager retries nothing by itself; surface the cause once.
        warn!(
            bot_id = %bot_id,
            server_id = %server_id,
            error = ?summary.error_message,
            "browser clone registered but its MCP handshake failed"
        );
    }
    BrowserCloneOutcome::Registered { server_id }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_home(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "kumo_browser_reg_{label}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    fn write_fake_cli(home: &Path) -> PathBuf {
        let cli = pinned_browser_cli_path(home);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, "// fake playwright mcp cli (never speaks MCP)\n").unwrap();
        cli
    }

    #[test]
    fn clone_id_and_display_name_are_the_contract() {
        let home = temp_home("id");
        let cli = pinned_browser_cli_path(&home);
        let config = clone_config_for_bot("bot_abc", &home, &cli, true);

        assert_eq!(config.id, "browser-botabc");
        assert_eq!(config.id, browser_server_id("bot_abc"));
        assert_eq!(config.name, "Browser (Playwright MCP)");
        assert_eq!(config.command, "node");
        assert!(config.enabled);
        assert!(config.env.is_empty(), "no secret may reach the browser");
    }

    #[test]
    fn clone_id_is_short_deterministic_and_fits_the_tool_name_limit() {
        // Real bot id shape: `bot_` + 32 hex (`kumo-store`).
        let bot_id = "bot_00112233445566778899aabbccddeeff";
        let id = browser_server_id(bot_id);
        assert_eq!(id, "browser-ccddeeff", "last eight hex digits");
        assert_eq!(id.len(), 16);
        assert_eq!(id, browser_server_id(bot_id), "same bot, same id");
        assert!(!id.contains("__"), "no reserved MCP separator: {id}");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
            "registry alphabet only: {id}"
        );

        // The exposed name must stay inside the registry's 64-char limit:
        // mcp__ (5) + id (16) + __ (2) + tool (23) = 46.
        let longest = crate::format_mcp_tool_name(&id, "browser_take_screenshot");
        assert_eq!(
            longest, "mcp__browser-ccddeeff__browser_take_screenshot",
            "id and tool are joined verbatim"
        );
        assert_eq!(longest.len(), 46);
        for tool in [
            "browser_navigate",
            "browser_evaluate",
            "browser_take_screenshot",
        ] {
            let name = crate::format_mcp_tool_name(&id, tool);
            assert!(
                name.len() <= 64,
                "{name} ({} chars) would be dropped by the registry",
                name.len()
            );
        }

        // Two bots that differ only in their last characters never collide,
        // and identical tails are the only way to share a clone id.
        let other = "bot_00112233445566778899aabbccddeefe";
        assert_ne!(browser_server_id(other), id);
        assert_eq!(
            browser_server_id("bot_ffffffffffffffffffffffffccddeeff"),
            id
        );
    }

    #[test]
    fn clone_id_suffix_never_forges_the_namespace_separator() {
        // Separators are dropped, not mapped, so `__` cannot be constructed
        // even from short or hostile ids.
        assert_eq!(browser_server_id("bot_a__b"), "browser-botab");
        assert_eq!(browser_server_id("__"), "browser-0");
        assert_eq!(browser_server_id("bot_ünïcode"), "browser-botncode");
        for id in [
            browser_server_id("bot_a__b"),
            browser_server_id("__"),
            browser_server_id("bot_ünïcode"),
        ] {
            assert!(!id.contains("__"), "{id} must not carry the separator");
        }
    }

    #[test]
    fn clone_args_are_byte_for_byte_the_spike_template() {
        let home = temp_home("args");
        let cli = pinned_browser_cli_path(&home);

        let config = clone_config_for_bot("bot_xyz", &home, &cli, true);

        assert_eq!(
            config.args,
            vec![
                cli.to_string_lossy().into_owned(),
                "--browser=chrome".to_string(),
                format!(
                    "--user-data-dir={}",
                    home.join("computer")
                        .join("bot_xyz")
                        .join("browser-profile")
                        .display()
                ),
                format!(
                    "--output-dir={}",
                    home.join("computer")
                        .join("bot_xyz")
                        .join("browser-output")
                        .display()
                ),
                "--image-responses=omit".to_string(),
            ]
        );
        assert_eq!(config.args.len(), 5, "exactly five args: no extras");
    }

    #[test]
    fn clone_stays_headed_and_default_caps() {
        let home = temp_home("flags");
        let cli = pinned_browser_cli_path(&home);
        let config = clone_config_for_bot("bot_flags", &home, &cli, true);

        for forbidden in ["--headless", "--caps"] {
            assert!(
                !config.args.iter().any(|arg| arg == forbidden),
                "clone must not pass {forbidden}"
            );
        }
        assert!(config
            .args
            .iter()
            .any(|arg| arg == "--image-responses=omit"));
        // Headed means no headless switch at all, not `--headless=false`.
        assert!(!config.args.iter().any(|arg| arg.starts_with("--headless")));
    }

    #[test]
    fn missing_cli_disables_the_clone_but_keeps_the_template() {
        let home = temp_home("missing");
        let cli = pinned_browser_cli_path(&home); // never written

        let config = clone_config_for_bot("bot_missing", &home, &cli, false);

        assert!(!config.enabled);
        // The template is unchanged so a later install can reuse it verbatim.
        assert_eq!(config.id, "browser-tmissing");
        assert_eq!(config.args.len(), 5);
        assert_eq!(config.args[0], cli.to_string_lossy().into_owned());
    }

    #[test]
    fn pinned_cli_path_lives_under_the_daemon_tools_dir() {
        let home = temp_home("pinned");
        let cli = pinned_browser_cli_path(&home);
        assert!(cli.starts_with(&home));
        assert!(cli.ends_with(
            Path::new("tools")
                .join(format!("playwright-mcp-{PINNED_PLAYWRIGHT_MCP_VERSION}"))
                .join("node_modules")
                .join("@playwright")
                .join("mcp")
                .join("cli.js")
        ));
    }

    #[test]
    fn env_override_wins_over_the_pinned_cli_path() {
        let home = temp_home("override");
        let override_path = "/custom/playwright/cli.js";
        assert_eq!(
            cli_path_for(&home, Some(override_path)),
            PathBuf::from(override_path)
        );
        // Empty / whitespace overrides count as unset.
        assert_eq!(
            cli_path_for(&home, Some("   ")),
            pinned_browser_cli_path(&home)
        );
        assert_eq!(cli_path_for(&home, None), pinned_browser_cli_path(&home));
    }

    #[test]
    fn dirs_match_the_computer_layout_and_are_idempotent() {
        let home = temp_home("dirs");
        ensure_clone_dirs(&home, "bot_dirs").unwrap();
        ensure_clone_dirs(&home, "bot_dirs").unwrap();

        assert!(browser_profile_dir(&home, "bot_dirs").is_dir());
        assert!(browser_output_dir(&home, "bot_dirs").is_dir());
        assert_eq!(
            browser_profile_dir(&home, "bot_dirs"),
            home.join("computer")
                .join("bot_dirs")
                .join("browser-profile")
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn two_bots_never_share_profile_or_output() {
        let home = temp_home("isolated");
        assert_ne!(
            browser_profile_dir(&home, "bot_a"),
            browser_profile_dir(&home, "bot_b")
        );
        assert_ne!(
            browser_output_dir(&home, "bot_a"),
            browser_output_dir(&home, "bot_b")
        );
    }

    #[tokio::test]
    async fn missing_cli_registers_nothing() {
        let home = temp_home("async_missing");
        let mcp = McpManager::new();
        // A developer's real override must not leak into this test.
        std::env::remove_var(BROWSER_MCP_CLI_ENV);

        let outcome = ensure_browser_clone(&mcp, "bot_missing", &home).await;

        assert_eq!(
            outcome,
            BrowserCloneOutcome::MissingCli {
                cli_path: pinned_browser_cli_path(&home)
            }
        );
        assert!(outcome.server_id().is_none());
        assert!(mcp.list_servers().await.is_empty());
    }

    #[tokio::test]
    async fn existing_cli_registers_once_and_is_then_left_untouched() {
        let home = temp_home("async_register");
        let mcp = McpManager::new();
        // A developer's real override must not leak into this test.
        std::env::remove_var(BROWSER_MCP_CLI_ENV);
        write_fake_cli(&home);

        let first = ensure_browser_clone(&mcp, "bot_register", &home).await;
        assert_eq!(
            first,
            BrowserCloneOutcome::Registered {
                server_id: "browser-register".to_string()
            },
            "first ensure inserts the clone"
        );
        assert_eq!(first.server_id(), Some("browser-register"));
        assert!(mcp.get_server("browser-register").await.is_some());
        assert!(browser_profile_dir(&home, "bot_register").is_dir());
        assert!(browser_output_dir(&home, "bot_register").is_dir());

        let second = ensure_browser_clone(&mcp, "bot_register", &home).await;
        assert_eq!(
            second,
            BrowserCloneOutcome::AlreadyRegistered {
                server_id: "browser-register".to_string()
            },
            "second ensure must not rewrite or respawn the clone"
        );
        assert_eq!(mcp.list_servers().await.len(), 1, "still exactly one clone");

        mcp.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&home);
    }
}
