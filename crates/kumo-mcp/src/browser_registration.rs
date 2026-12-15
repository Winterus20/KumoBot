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
//!   --user-data-dir=<profile dir> \
//!   --output-dir=<home>/computer/<bot_id>/browser-output \
//!   --image-responses=omit
//! ```
//!
//! Headed is the default: `--headless` is deliberately absent so the user can
//! watch (and take over) the browser. `--caps` is deliberately absent so the
//! default tool surface is used. `--isolated` is deliberately absent: it would
//! throw the profile away on every launch and break sign-in continuity.
//! The env map is empty: no secret ever reaches the browser process.
//!
//! `<home>` is the kumod data home (the directory that holds `kumo.db`); the
//! caller resolves it (`kumo-server::handlers::bots::resolve_data_home`) and
//! passes it in, so this module never guesses a path.
//!
//! # Three independent resolutions, all fail-closed
//!
//! All three live in the private `resolution` submodule and are re-exported
//! here, so the historical `browser_registration::<item>` paths keep working:
//!
//! 1. **Profile directory** — [`resolve_browser_profile`]. `Isolated` is the
//!    per-bot directory under `<home>/computer/<bot_id>/browser-profile`.
//!    `Real` is the user's actual Chrome user data dir, found per platform
//!    (or via [`CHROME_USER_DATA_DIR_ENV`]). A `Real` bot whose profile cannot
//!    be found is **refused**: there is no silent "oh well, isolate it" path,
//!    because the user asked for their own signed-in profile and a silent
//!    substitute would drive a fresh, empty browser while the UI still said
//!    "real". A profile *locked* by a running Chrome is likewise refused on
//!    Unix (where Chromium's `SingletonLock` file can be probed); on Windows
//!    there is no lock file, so registration is accepted with a WARN and a
//!    launch failure surfaces honestly on the first tool call.
//! 2. **Entry point** — [`resolve_playwright_mcp`], in this order:
//!    (a) [`BROWSER_MCP_ENV`] (absolute path to `cli.js` or the npm bin shim;
//!    authoritative when set; the deprecated `KUMO_BROWSER_MCP_CLI` is read
//!    only when the new name supplies nothing, with one WARN line. The
//!    operator-specified path is trusted as-is — it is not signature- or
//!    MANIFEST-verified; a sibling `MANIFEST.json` version is shown when
//!    present, and acceptance without one warns `unverified override`),
//!    (b) the pinned
//!    `<home>/tools/playwright-mcp-0.0.87/node_modules/@playwright/mcp/cli.js`
//!    (the pinned (b) path is exempt from MANIFEST verification),
//!    (c) MANIFEST-verified sibling `playwright-mcp-*` installs under
//!    `<home>/tools/` (newest version first; `<install>/MANIFEST.json` must
//!    exist and its `version` must equal the directory version, otherwise
//!    the install is rejected and the reason line says it could not be
//!    verified), (d) `PATH` (directories in PATH order; within one directory
//!    `mcp-server-playwright` before `playwright-mcp` — there is no name
//!    priority across directories). A `cli.js` is only usable when `node` is
//!    on `PATH`. Nothing found means **no clone** and one honest WARN line
//!    naming every place that was checked — no `npx` guess (this host has no
//!    `npm` on `PATH`), no spawn that fails later with an opaque handshake
//!    error.
//! 3. **Browser channel** — [`resolve_browser_channel`]. The default is the
//!    user's installed Google Chrome (`--browser=chrome`); a Playwright-managed
//!    Chromium (`--browser=chromium`) is selectable through
//!    [`BROWSER_CHANNEL_ENV`]. The channel is only registered when its binary
//!    is actually present, so "registered but the first browser call fails with
//!    `Chromium distribution 'chrome' is not found`" cannot happen.
//!
//! Nothing here installs anything — the Playwright MCP package (with its
//! `playwright`/`playwright-core` siblings in the same `node_modules`) is
//! installed out of band under `<home>/tools/playwright-mcp-<version>/`.

mod resolution;

pub use resolution::*;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use kumo_proto::{BrowserProfileKind, McpServerConfig, McpServerStatus};
use tracing::warn;

use super::McpManager;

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
pub(crate) fn browser_id_suffix(bot_id: &str) -> String {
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

// ---------------------------------------------------------------------------
// Clone template
// ---------------------------------------------------------------------------

/// The clone template for one bot. Pure: same inputs always yield the same
/// [`McpServerConfig`]; filesystem and environment access all happen in the
/// resolvers. `enabled` is the caller's verdict and only gates the spawn: a
/// clone that must not run is never registered as live.
pub fn clone_config_for(
    bot_id: &str,
    home: &Path,
    playwright: &PlaywrightMcp,
    profile: &BrowserProfilePlan,
    channel: BrowserChannel,
    enabled: bool,
) -> McpServerConfig {
    let mut args = playwright.leading_args();
    args.push(format!("--browser={}", channel.flag()));
    args.push(format!("--user-data-dir={}", profile.dir().display()));
    args.push(format!(
        "--output-dir={}",
        browser_output_dir(home, bot_id).display()
    ));
    args.push("--image-responses=omit".to_string());

    McpServerConfig {
        id: browser_server_id(bot_id),
        name: BROWSER_SERVER_NAME.to_string(),
        command: playwright.command(),
        args,
        env: BTreeMap::new(),
        enabled,
    }
}

/// Creates both per-bot browser directories (profile + output). Idempotent;
/// the profile directory is what keeps the bot signed in across restarts, so
/// it is created, never cleared.
pub fn ensure_clone_dirs(home: &Path, bot_id: &str) -> io::Result<()> {
    std::fs::create_dir_all(browser_profile_dir(home, bot_id))?;
    ensure_output_dir(home, bot_id)
}

/// Creates only the per-bot output dir: the `Real` profile already exists and
/// must never be created (or touched) by the daemon.
pub fn ensure_output_dir(home: &Path, bot_id: &str) -> io::Result<()> {
    std::fs::create_dir_all(browser_output_dir(home, bot_id))
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Outcome of [`ensure_browser_clone_for`], consumed by the bot handlers.
///
/// Only `Registered` / `AlreadyRegistered` carry a server id the handler may
/// add to `computer.mcp_servers`; every failure variant means "leave the bot
/// exactly as it was" (registration never fails a bot create/update) and
/// carries an honest `reason` for the WARN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserCloneOutcome {
    /// Config inserted into the manager now (handshake may still be pending
    /// or failed; the config is the user intent and is checked separately).
    Registered { server_id: String },
    /// A clone with this id is already tracked; nothing was touched, so a
    /// live headed browser keeps its state.
    AlreadyRegistered { server_id: String },
    /// A required component is missing, so nothing was registered: the
    /// Playwright MCP entry point, the browser binary, or a usable profile.
    ///
    /// The variant name predates the browser-binary and profile gates and is
    /// kept because `kumo-server` matches it; `reason` is the honest one-liner
    /// (`Playwright MCP not found; checked: ...`, `chrome browser not found;
    /// checked: ...`, `Chrome user data dir not found ...`).
    MissingCli { reason: String },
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

/// Registers the per-bot browser clone for the bot's configured profile kind.
///
/// Every gate fails closed with one honest WARN: a `Real` profile that cannot
/// be found (or, on Unix only, is locked by a running browser — Windows has
/// no lock file to probe, so registration is accepted with a WARN there), an
/// absent Playwright MCP entry point, or an absent browser binary. In all
/// three cases nothing is registered and nothing is allowlisted; the
/// caller's bot create/update still succeeds.
///
/// Idempotent by design: an existing clone entry (same [`browser_server_id`])
/// is left completely untouched (no respawn, no config rewrite) so a live
/// headed browser is never disturbed by an unrelated bot update.
pub async fn ensure_browser_clone_for(
    mcp: &McpManager,
    bot_id: &str,
    home: &Path,
    profile_kind: BrowserProfileKind,
) -> BrowserCloneOutcome {
    let profile = match resolve_browser_profile(home, bot_id, profile_kind) {
        Ok(profile) => profile,
        Err(err) => {
            let reason = err.reason();
            warn!(
                bot_id = %bot_id,
                profile_kind = ?profile_kind,
                reason = %reason,
                "browser profile unavailable; browser clone not registered"
            );
            return BrowserCloneOutcome::MissingCli { reason };
        }
    };

    let playwright = match resolve_playwright_mcp(home) {
        PlaywrightMcpLookup::Found(playwright) => playwright,
        PlaywrightMcpLookup::Missing { checked } => {
            let reason = playwright_mcp_missing_reason(&checked);
            warn!(
                bot_id = %bot_id,
                reason = %reason,
                "browser clone not registered"
            );
            return BrowserCloneOutcome::MissingCli { reason };
        }
    };

    let channel = match resolve_browser_channel() {
        Ok(channel) => channel,
        Err(err) => {
            let reason = err.reason();
            warn!(
                bot_id = %bot_id,
                reason = %reason,
                "browser binary unavailable; browser clone not registered"
            );
            return BrowserCloneOutcome::MissingCli { reason };
        }
    };

    ensure_browser_clone_with(mcp, bot_id, home, &profile, &playwright, channel).await
}

/// Creates the directories a clone needs for `profile`, per profile kind.
///
/// Shared by the registration body ([`ensure_browser_clone_with`]) and the
/// server's revive path (which resolves the same three inputs itself): the
/// `Isolated` profile dir is ours to create (reused, never cleared — it is
/// the sign-in continuity store) plus the output dir; a `Real` profile
/// belongs to the user, so only the output dir is created and the usual
/// real-profile WARN is emitted. On failure the returned path is the dir
/// that actually failed (for `Real`, the output dir).
pub fn ensure_dirs_for_profile(
    home: &Path,
    bot_id: &str,
    profile: &BrowserProfilePlan,
) -> Result<(), (PathBuf, io::Error)> {
    match profile {
        BrowserProfilePlan::Isolated(_) => {
            let profile_dir = browser_profile_dir(home, bot_id);
            std::fs::create_dir_all(&profile_dir).map_err(|err| (profile_dir, err))?;
            ensure_output_dir(home, bot_id).map_err(|err| (browser_output_dir(home, bot_id), err))
        }
        BrowserProfilePlan::Real(dir) => {
            warn!(
                bot_id = %bot_id,
                profile_dir = %dir.display(),
                "browser clone drives the user's real Chrome profile; a running Chrome may hold the lock and fail the launch"
            );
            ensure_output_dir(home, bot_id).map_err(|err| (browser_output_dir(home, bot_id), err))
        }
    }
}

/// Registration body with all three resolutions already made.
///
/// Split out so registration (idempotence, dir creation, handshake warning)
/// is testable without the live process environment. Directory creation goes
/// through [`ensure_dirs_for_profile`], the same helper the server's revive
/// path uses so the `Real`-profile WARN cannot diverge between the
/// two paths.
pub async fn ensure_browser_clone_with(
    mcp: &McpManager,
    bot_id: &str,
    home: &Path,
    profile: &BrowserProfilePlan,
    playwright: &PlaywrightMcp,
    channel: BrowserChannel,
) -> BrowserCloneOutcome {
    if let Err((path, err)) = ensure_dirs_for_profile(home, bot_id, profile) {
        warn!(
            bot_id = %bot_id,
            profile_kind = ?profile.kind(),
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

    let config = clone_config_for(bot_id, home, playwright, profile, channel, true);
    let summary = mcp.add_or_update_server(config).await;
    if summary.status == McpServerStatus::Error {
        // Non-fatal: the config is tracked (enabled, allowlistable) and the
        // manager retries nothing by itself; surface the cause once.
        warn!(
            bot_id = %bot_id,
            server_id = %server_id,
            origin = playwright.origin.slug(),
            channel = channel.slug(),
            error = ?summary.error_message,
            "browser clone registered but its MCP handshake failed"
        );
    }
    BrowserCloneOutcome::Registered { server_id }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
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

    fn resolved(program: PlaywrightMcpProgram) -> PlaywrightMcp {
        PlaywrightMcp {
            program,
            origin: PlaywrightMcpOrigin::Pinned,
        }
    }

    fn isolated_profile(home: &Path, bot_id: &str) -> BrowserProfilePlan {
        BrowserProfilePlan::Isolated(browser_profile_dir(home, bot_id))
    }

    /// `Visit` sink collecting every recorded field as `name=value`
    /// (copied from the resolution tests).
    struct CaptureVisitor(Vec<String>);

    impl tracing::field::Visit for CaptureVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push(format!("{}={value}", field.name()));
        }
    }

    /// Minimal subscriber capturing every event, for WARN-line assertions
    /// without a `tracing-subscriber` dependency or process-env mutation.
    struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for CaptureSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = CaptureVisitor(Vec::new());
            event.record(&mut visitor);
            if let Ok(mut events) = self.0.lock() {
                events.extend(visitor.0);
            }
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    /// Restores the prior value of every captured variable on drop, so a
    /// panicking test cannot leak its env mutations after drop (drop sonrası
    /// sızıntı olmaz; guard hayattayken paralel test set'li env'i görebilir).
    struct EnvGuard {
        saved: Vec<(String, Option<std::ffi::OsString>)>,
    }

    impl EnvGuard {
        /// Captures the current values of `keys`; mutate afterwards with
        /// `std::env::set_var` / `remove_var` while the guard is alive.
        fn capture(keys: &[&str]) -> Self {
            Self {
                saved: keys
                    .iter()
                    .map(|key| ((*key).to_string(), std::env::var_os(key)))
                    .collect(),
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (key, prior) in &self.saved {
                match prior {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    #[test]
    fn clone_id_and_display_name_are_the_contract() {
        let home = temp_home("id");
        let cli = pinned_browser_cli_path(&home);
        let config = clone_config_for(
            "bot_abc",
            &home,
            &resolved(PlaywrightMcpProgram::NodeCli(cli)),
            &isolated_profile(&home, "bot_abc"),
            BrowserChannel::Chrome,
            true,
        );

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
        let profile = isolated_profile(&home, "bot_xyz");

        let config = clone_config_for(
            "bot_xyz",
            &home,
            &resolved(PlaywrightMcpProgram::NodeCli(cli.clone())),
            &profile,
            BrowserChannel::Chrome,
            true,
        );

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
    fn clone_stays_headed_and_never_isolates_or_caps() {
        let home = temp_home("flags");
        let cli = pinned_browser_cli_path(&home);
        let config = clone_config_for(
            "bot_flags",
            &home,
            &resolved(PlaywrightMcpProgram::NodeCli(cli)),
            &isolated_profile(&home, "bot_flags"),
            BrowserChannel::Chrome,
            true,
        );

        for forbidden in ["--headless", "--caps", "--isolated"] {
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
        // `--isolated` would wipe the profile on every launch and lose the
        // sign-in state the profile dir exists for.
        assert!(!config.args.iter().any(|arg| arg.starts_with("--isolated")));
        assert_eq!(
            config.args[1], "--browser=chrome",
            "system Chrome by default"
        );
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

    #[tokio::test]
    async fn existing_cli_registers_once_and_is_then_left_untouched() {
        let home = temp_home("async_register");
        let mcp = McpManager::new();
        let cli = write_fake_cli(&home);
        let playwright = resolved(PlaywrightMcpProgram::NodeCli(cli));
        let profile = isolated_profile(&home, "bot_register");

        let first = ensure_browser_clone_with(
            &mcp,
            "bot_register",
            &home,
            &profile,
            &playwright,
            BrowserChannel::Chrome,
        )
        .await;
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

        let second = ensure_browser_clone_with(
            &mcp,
            "bot_register",
            &home,
            &profile,
            &playwright,
            BrowserChannel::Chrome,
        )
        .await;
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

    #[tokio::test]
    async fn profile_state_survives_a_daemon_restart() {
        // Continuity contract: the clone id, the `--user-data-dir` and the
        // files the browser keeps there are all identical before and after a
        // daemon restart (a fresh manager with an empty registry).
        let home = temp_home("continuity");
        let bot_id = "bot_restart";
        let cli = write_fake_cli(&home);
        let playwright = resolved(PlaywrightMcpProgram::NodeCli(cli.clone()));
        let profile = isolated_profile(&home, bot_id);

        let first_boot = McpManager::new();
        let outcome = ensure_browser_clone_with(
            &first_boot,
            bot_id,
            &home,
            &profile,
            &playwright,
            BrowserChannel::Chrome,
        )
        .await;
        assert_eq!(
            outcome.server_id(),
            Some(browser_server_id(bot_id).as_str())
        );
        first_boot.shutdown_all().await;

        // The browser has since signed in: Chromium writes cookies and the
        // local-state files into the persistent profile dir.
        let cookie_file = profile.dir().join("Default").join("Cookies");
        std::fs::create_dir_all(cookie_file.parent().unwrap()).unwrap();
        std::fs::write(&cookie_file, "signed-in-cookie-jar").unwrap();
        let local_state = profile.dir().join("Local State");
        std::fs::write(&local_state, "profile-marker").unwrap();

        let second_boot = McpManager::new();
        let outcome = ensure_browser_clone_with(
            &second_boot,
            bot_id,
            &home,
            &profile,
            &playwright,
            BrowserChannel::Chrome,
        )
        .await;
        assert_eq!(
            outcome,
            BrowserCloneOutcome::Registered {
                server_id: browser_server_id(bot_id)
            },
            "restart re-registers the same clone id"
        );

        assert_eq!(
            std::fs::read_to_string(&cookie_file).unwrap(),
            "signed-in-cookie-jar",
            "cookies must survive the restart"
        );
        assert_eq!(
            std::fs::read_to_string(&local_state).unwrap(),
            "profile-marker",
            "profile local state must survive the restart"
        );

        // The template a restart rebuilds points at the same directory, and
        // never at an isolated/temporary one.
        let rebuilt = clone_config_for(
            bot_id,
            &home,
            &playwright,
            &profile,
            BrowserChannel::Chrome,
            true,
        );
        assert_eq!(rebuilt.id, browser_server_id(bot_id));
        assert_eq!(
            rebuilt.args[2],
            format!("--user-data-dir={}", profile.dir().display())
        );
        assert_eq!(
            profile.dir(),
            browser_profile_dir(&home, bot_id).as_path(),
            "the profile path is deterministic per bot"
        );
        assert!(!rebuilt.args.iter().any(|arg| arg.contains("--isolated")));

        second_boot.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn real_profile_shares_the_users_dir_and_never_creates_it() {
        let home = temp_home("real_register");
        let mcp = McpManager::new();
        let cli = write_fake_cli(&home);
        let playwright = resolved(PlaywrightMcpProgram::NodeCli(cli));
        let real = home.join("chrome-user-data");
        std::fs::create_dir_all(&real).unwrap();
        let profile = BrowserProfilePlan::Real(real.clone());

        let outcome = ensure_browser_clone_with(
            &mcp,
            "bot_realreg",
            &home,
            &profile,
            &playwright,
            BrowserChannel::Chrome,
        )
        .await;
        assert_eq!(
            outcome.server_id(),
            Some(browser_server_id("bot_realreg").as_str())
        );

        let config = clone_config_for(
            "bot_realreg",
            &home,
            &playwright,
            &profile,
            BrowserChannel::Chrome,
            true,
        );
        assert!(config
            .args
            .iter()
            .any(|arg| arg == &format!("--user-data-dir={}", real.display())));
        assert_eq!(config.command, "node");
        // The output dir is per bot; the profile dir belongs to the user.
        assert!(browser_output_dir(&home, "bot_realreg").is_dir());
        assert_ne!(real, browser_profile_dir(&home, "bot_realreg"));

        mcp.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn unavailable_real_profile_registers_nothing() {
        let home = temp_home("real_fail");
        let mcp = McpManager::new();
        // Force the real-profile lookup onto a path that cannot exist, so the
        // fail-closed branch is exercised without depending on the host's
        // installed Chrome. This env var is read only by the profile resolver.
        // The guard restores the prior value even if the await below panics.
        let _guard = EnvGuard::capture(&[CHROME_USER_DATA_DIR_ENV]);
        let missing = home.join("no-chrome-here");
        std::env::set_var(CHROME_USER_DATA_DIR_ENV, &missing);

        let outcome =
            ensure_browser_clone_for(&mcp, "bot_realfail", &home, BrowserProfileKind::Real).await;

        let BrowserCloneOutcome::MissingCli { reason } = &outcome else {
            panic!("a missing real profile must fail closed, got {outcome:?}");
        };
        assert!(outcome.server_id().is_none());
        assert!(reason.contains("not found"), "{reason}");
        assert!(mcp.list_servers().await.is_empty(), "nothing registered");
        assert!(
            !browser_profile_dir(&home, "bot_realfail").exists(),
            "a failed real profile must never degrade to an isolated dir"
        );

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn clone_template_carries_the_resolved_chromium_channel() {
        // The server's revive path builds its config through
        // `clone_config_for` with the channel from `resolve_browser_channel`
        // (covered in the resolution tests): the template must carry that
        // channel verbatim, never a hardcoded Chrome.
        let home = temp_home("chromium_template");
        let cli = pinned_browser_cli_path(&home);
        let config = clone_config_for(
            "bot_revive",
            &home,
            &resolved(PlaywrightMcpProgram::NodeCli(cli)),
            &isolated_profile(&home, "bot_revive"),
            BrowserChannel::Chromium,
            true,
        );
        assert!(
            config.args.iter().any(|arg| arg == "--browser=chromium"),
            "the template carries the resolved channel: {:?}",
            config.args
        );
        assert!(
            !config.args.iter().any(|arg| arg == "--browser=chrome"),
            "the template must not hardcode Chrome: {:?}",
            config.args
        );
    }

    #[tokio::test]
    async fn real_profile_dir_error_points_at_the_output_dir() {
        // For a Real profile the daemon only creates the output dir, so a
        // directory failure must name that dir — not a synthetic path under
        // <home>/computer/<bot_id> and not the user's profile dir.
        let home = temp_home("real_dir_error");
        let mcp = McpManager::new();
        let cli = write_fake_cli(&home);
        let playwright = resolved(PlaywrightMcpProgram::NodeCli(cli));
        let real = home.join("chrome-user-data");
        std::fs::create_dir_all(&real).unwrap();
        let profile = BrowserProfilePlan::Real(real);
        // Block output-dir creation: a regular file where the per-bot
        // computer dir must be created.
        std::fs::create_dir_all(home.join("computer")).unwrap();
        std::fs::write(home.join("computer").join("bot_realdir"), "blocker").unwrap();

        let outcome = ensure_browser_clone_with(
            &mcp,
            "bot_realdir",
            &home,
            &profile,
            &playwright,
            BrowserChannel::Chrome,
        )
        .await;
        let BrowserCloneOutcome::DirError { path, .. } = &outcome else {
            panic!("a blocked output dir must be a DirError, got {outcome:?}");
        };
        assert_eq!(path, &browser_output_dir(&home, "bot_realdir"));
        assert!(outcome.server_id().is_none());
        assert!(mcp.list_servers().await.is_empty(), "nothing registered");

        mcp.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&home);
    }

    // Thread-local tracing subscriber: the WARN is emitted from the task's
    // polling thread, so the future must stay on this thread (a multi-thread
    // runtime can emit it on a worker where the capture is not installed).
    #[tokio::test(flavor = "current_thread")]
    async fn isolated_dir_error_points_at_profile_dir_and_warns_with_profile_kind() {
        // For an Isolated profile the daemon creates the profile dir first,
        // so a blocked profile dir must be named in the DirError and in the
        // WARN's `profile_kind` field.
        let home = temp_home("isolated_dir_error");
        let mcp = McpManager::new();
        let cli = write_fake_cli(&home);
        let playwright = resolved(PlaywrightMcpProgram::NodeCli(cli));
        let profile = isolated_profile(&home, "bot_isodir");
        // Block profile-dir creation: a regular file where the per-bot
        // computer dir must be created.
        std::fs::create_dir_all(home.join("computer")).unwrap();
        std::fs::write(home.join("computer").join("bot_isodir"), "blocker").unwrap();

        let events = Arc::new(Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(CaptureSubscriber(events.clone()));
        let outcome = ensure_browser_clone_with(
            &mcp,
            "bot_isodir",
            &home,
            &profile,
            &playwright,
            BrowserChannel::Chrome,
        )
        .await;
        drop(guard);
        let captured = events.lock().unwrap().clone();

        let BrowserCloneOutcome::DirError { path, .. } = &outcome else {
            panic!("a blocked profile dir must be a DirError, got {outcome:?}");
        };
        assert_eq!(path, &browser_profile_dir(&home, "bot_isodir"));
        assert!(outcome.server_id().is_none());
        assert!(mcp.list_servers().await.is_empty(), "nothing registered");
        assert!(
            captured
                .iter()
                .any(|event| event.contains("profile_kind=Isolated")),
            "the WARN must carry the profile_kind field: {captured:?}"
        );

        mcp.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A real MCP handshake with the installed package: `node <cli.js>` plus
    /// the clone's exact args must speak MCP and expose browser tools.
    ///
    /// `KUMO_DATA_HOME=<dir containing kumo.db> cargo test -p kumo-mcp --lib \
    ///   real_package_handshakes -- --ignored`
    #[tokio::test]
    #[ignore = "manual: needs a real <home>/tools/playwright-mcp-0.0.87 install"]
    async fn real_package_handshakes_with_the_clone_args() {
        let home = PathBuf::from(
            std::env::var("KUMO_DATA_HOME").expect("KUMO_DATA_HOME=<daemon data home>"),
        );
        let cli = pinned_browser_cli_path(&home);
        assert!(cli.is_file(), "pinned cli.js: {}", cli.display());

        let mcp = McpManager::with_timeout(std::time::Duration::from_secs(30));
        let temp = temp_home("real_handshake");
        let profile = BrowserProfilePlan::Isolated(browser_profile_dir(&temp, "bot_handshake"));
        let playwright = resolved(PlaywrightMcpProgram::NodeCli(cli));
        let channel = resolve_browser_channel().expect("system Chrome is installed");

        let outcome =
            ensure_browser_clone_with(&mcp, "bot_handshake", &temp, &profile, &playwright, channel)
                .await;
        assert_eq!(
            outcome.server_id(),
            Some(browser_server_id("bot_handshake").as_str())
        );

        let server_id = browser_server_id("bot_handshake");
        let summary = mcp.get_server(&server_id).await.expect("clone tracked");
        assert_eq!(
            summary.status,
            McpServerStatus::Connected,
            "handshake: {:?}",
            summary.error_message
        );
        assert!(
            summary
                .tools
                .iter()
                .any(|tool| tool.name.starts_with("browser_")),
            "browser tools exposed: {:?}",
            summary
                .tools
                .iter()
                .map(|tool| &tool.name)
                .collect::<Vec<_>>()
        );
        // The clone is headed: no browser window exists yet, the launch is
        // lazy on the first tool call.
        mcp.shutdown_all().await;
        let _ = std::fs::remove_dir_all(&temp);
    }
}
